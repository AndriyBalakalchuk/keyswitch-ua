//! The model editor and the fake clock a battery is typed over, and the models one replay shares between its engines.

use ks_cast::To as _;
use ks_backend::constants::FIELD_CONTEXT_MAX_CHARACTERS;
use ks_backend::{BackendError, BackendProbe, FieldContext, FieldReader, FieldRole, FocusInfo, InputBackend, RefusalReason, SelectedText, SelectionError, SelectionRefused, Injection, KeyEvent, KeyFilter, KeyListener};
use ks_config::config::SettingsStore;
use ks_config::history::HistoryStore;
use ks_config::logsetup;
use ks_context::input_context::{Clock, InputContext};
use ks_context::{ContextPolicy, VersionedPrefixModel};
use ks_engine::engine::{EngineCore, EngineParts, EngineResult};
use ks_lang::boundary_policy::BoundaryPolicy;
use ks_lang::detector::ProtectedTokens;
use ks_lang::early_switch::{PrefixIndex, PrefixLexicon};
use ks_lang::intent_model::{IntentModelStatus, LinearNgramModel};
use ks_lang::resources::SpellerFactory;
use ks_lang::{LanguageModel, Resources};
use serde_json::json;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

pub const PAUSE_KEYCODE: u32 = 127;
const PHYSICAL_KEY_KEYCODE_BASE: u32 = 20;
const FAKE_CLOCK_START_SECONDS: f64 = 1000.0;
const SIMULATED_KEY_HOLD_SECONDS: f64 = 0.05;
const SIMULATED_KEY_RELEASE_GAP_SECONDS: f64 = 0.03;
const MILLISECONDS_PER_SECOND: f64 = 1000.0;
/// Window read by `CaretReader` on each side of the caret: strictly wider than `FIELD_CONTEXT_MAX_CHARACTERS` so
/// `FieldContext::bounded` and word-boundary matching stay bit-exact without cloning the entire accumulated buffer.
const CARET_READ_WINDOW: usize = FIELD_CONTEXT_MAX_CHARACTERS + 64;

/// The tree that holds the packaged resources and the pinned lexicons: this workspace, or the one `KS_REPLAY_TREE` names.
pub fn reference_tree() -> PathBuf {
    std::env::var_os("KS_REPLAY_TREE").map_or_else(
        || {
            let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
            workspace.canonicalize().unwrap_or(workspace)
        },
        PathBuf::from,
    )
}

/// Exact US/RU key pairs shared by context training and physical replay.
#[derive(Debug, PartialEq, Eq)]
pub struct PhysicalKey {
    pub characters: [char; 2],
    pub shift: bool,
    pub keycode: u32,
}

impl PhysicalKey {
    pub fn strings(&self) -> Vec<String> {
        self.characters.iter().map(char::to_string).collect()
    }
}

pub static KEYS: LazyLock<Vec<PhysicalKey>> = LazyLock::new(|| {
    let rows = [
        (false, "`1234567890-=qwertyuiop[]\\asdfghjkl;'zxcvbnm,./ ", "ё1234567890-=йцукенгшщзхъ\\фывапролджэячсмитьбю. "),
        (true, "~!@#$%^&*()_+QWERTYUIOP{}|ASDFGHJKL:\"ZXCVBNM<>? ", "Ё!\"№;%:?*()_+ЙЦУКЕНГШЩЗХЪ/ФЫВАПРОЛДЖЭЯЧСМИТЬБЮ, "),
    ];
    let mut keys = Vec::new();
    for (shift, us, ru) in rows {
        for (index, (left, right)) in us.chars().zip(ru.chars()).enumerate() {
            keys.push(PhysicalKey { characters: [left, right], shift, keycode: index.to::<u32>() + PHYSICAL_KEY_KEYCODE_BASE });
        }
    }
    keys
});

static KEY_OF_CHAR: LazyLock<HashMap<char, usize>> = LazyLock::new(|| {
    let mut index = HashMap::with_capacity(KEYS.len() * 2);
    for (position, key) in KEYS.iter().enumerate() {
        for character in key.characters {
            index.entry(character).or_insert(position);
        }
    }
    index
});

static KEY_BY_GROUP: LazyLock<[HashMap<char, usize>; 2]> = LazyLock::new(|| {
    let mut maps = [HashMap::with_capacity(KEYS.len()), HashMap::with_capacity(KEYS.len())];
    for (position, key) in KEYS.iter().enumerate() {
        maps[0].entry(key.characters[0]).or_insert(position);
        maps[1].entry(key.characters[1]).or_insert(position);
    }
    maps
});

/// `key_of.get(char)`: the first key that types the character in either layout, as its place in `KEYS`.
pub fn key_of_char(character: char) -> Option<usize> {
    KEY_OF_CHAR.get(&character).copied()
}

/// The first key that types `character` in `group` (`0` or `1`).
pub fn key_for_group(group: usize, character: char) -> Option<&'static PhysicalKey> {
    KEY_BY_GROUP.get(group).and_then(|map| map.get(&character)).map(|&position| &KEYS[position])
}

/// Outcome of checking the reopened prefix before the caret against a stream's first word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeptAlignment {
    Matched,
    Realigned,
    Mismatch,
}

struct EditorState {
    text: Vec<char>,
    caret: usize,
    group: i32,
    window: i64,
    application: String,
    enter: Option<KeyEvent>,
    delivered: Option<String>,
    corrections: Vec<Correction>,
    record_corrections: bool,
    serial: usize,
    failing: bool,
    panicking: bool,
    swallows: bool,
    selection: Option<String>,
    own: bool,
    key_window: Option<i64>,
    release_fails: bool,
    stall: Duration,
    unconfirmed: bool,
    both_shifts_taken: bool,
}

/// A correction the editor received: where it happened and what it did (`TracedEditor.corrections`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Correction {
    pub event: usize,
    pub before: String,
    pub after: String,
    pub source_group: i32,
    pub target_group: i32,
    pub actual_group: i32,
    pub caret_before: usize,
    pub caret_after: usize,
    /// What decided it, as the engine's plan names it (`early`, `pause`, `boundary`, …).
    pub kind: &'static str,
}

/// Whether the next editors keep the program's own hotkeys from the window, as a Mac does.
pub static SWALLOWS: AtomicBool = AtomicBool::new(false);

/// Model editing and submission before the passive observer sees a key.
pub struct Backend {
    state: Mutex<EditorState>,
}

impl Backend {
    #[must_use]
    pub fn new(application: &str, group: i32, text: Vec<char>) -> Backend {
        let caret = text.len();
        Backend { state: Mutex::new(EditorState { text, caret, group, window: 1, application: application.to_owned(), enter: None, delivered: None, corrections: Vec::new(), record_corrections: true, serial: 0, failing: false, panicking: false, swallows: SWALLOWS.load(Ordering::Relaxed), selection: None, own: false, key_window: None, release_fails: false, stall: Duration::ZERO, unconfirmed: false, both_shifts_taken: false }) }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, EditorState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Control whether `inject_correction` snapshots the full buffer into `corrections`.
    pub fn set_record_corrections(&self, record: bool) {
        self.lock().record_corrections = record;
    }

    /// The corrections injected so far.
    pub fn corrections(&self) -> Vec<Correction> {
        self.lock().corrections.clone()
    }

    /// The number of the key being typed, which the next correction records.
    pub fn set_serial(&self, serial: usize) {
        self.lock().serial = serial;
    }

    pub fn text(&self) -> Vec<char> {
        self.lock().text.clone()
    }

    pub fn take_text(&self) -> Vec<char> {
        let mut state = self.lock();
        state.caret = 0;
        std::mem::take(&mut state.text)
    }

    pub fn set_text(&self, text: Vec<char>) {
        self.lock().text = text;
    }

    pub fn caret(&self) -> usize {
        self.lock().caret
    }

    pub fn set_caret(&self, caret: usize) {
        self.lock().caret = caret;
    }

    pub fn group(&self) -> i32 {
        self.lock().group
    }

    /// Another window, in the same program or another.
    pub fn focus(&self, window: i64, application: &str) {
        let mut state = self.lock();
        state.window = window;
        application.clone_into(&mut state.application);
    }

    /// The next question about the active program stops whoever asks, as an error nobody foresaw does.
    pub fn set_panicking(&self, panicking: bool) {
        self.lock().panicking = panicking;
    }

    /// What the window has selected; None for nothing.
    pub fn set_selection(&self, selection: Option<&str>) {
        self.lock().selection = selection.map(str::to_owned);
    }

    /// Asking for the layout takes this long, as with a window that hangs.
    pub fn set_stall(&self, stall: Duration) {
        self.lock().stall = stall;
    }

    /// The next release of the held input fails.
    pub fn set_release_failing(&self, failing: bool) {
        self.lock().release_fails = failing;
    }

    /// Whether the window in front is the program's own.
    pub fn set_own(&self, own: bool) {
        self.lock().own = own;
    }

    /// The window in front as the hook names it for a key, where it is not the window `focus` sets (Windows: the
    /// window, and `focus` sets the control that has the keyboard).
    pub fn set_key_window(&self, window: Option<i64>) {
        self.lock().key_window = window;
    }

    /// The next corrections and layout switches fail, as when a window closes under them.
    pub fn set_failing(&self, failing: bool) {
        self.lock().failing = failing;
    }

    pub fn set_group(&self, group: i32) {
        self.lock().group = group;
    }

    /// The next layout switches stay asked for and unconfirmed, as in a window slow to take them: the layout does not change.
    pub fn set_unconfirmed(&self, unconfirmed: bool) {
        self.lock().unconfirmed = unconfirmed;
    }

    /// The text selected in the window, as the last selection command left it.
    pub fn selection(&self) -> Option<String> {
        self.lock().selection.clone()
    }

    /// The keyboard settings of the system answer both Shifts themselves (`InputBackend::system_takes_both_shifts`).
    pub fn set_both_shifts_taken(&self, taken: bool) {
        self.lock().both_shifts_taken = taken;
    }

    /// `text[start:stop]`.
    pub fn slice(&self, start: usize, stop: usize) -> Vec<char> {
        self.lock().text.iter().skip(start).take(stop.saturating_sub(start)).copied().collect()
    }

    /// `text[start:stop]` directly as a `String` without allocating an intermediate `Vec<char>`.
    pub fn slice_string(&self, start: usize, stop: usize) -> String {
        self.lock().text.iter().skip(start).take(stop.saturating_sub(start)).copied().collect()
    }

    /// Length of `text[..caret - kept]` and whether it holds any alphabetic character, without cloning `text`.
    pub fn before_stats(&self, kept: usize) -> (usize, bool) {
        let state = self.lock();
        let end = state.caret.saturating_sub(kept);
        let has_alpha = state.text[..end].iter().any(|&character| ks_text::ucd::isalpha(character));
        (end, has_alpha)
    }

    /// Insert spaces around the caret in place when adjacent letters would merge with a new word; returns whether changed.
    pub fn separate_around_caret(&self, check_after: bool) -> bool {
        let mut state = self.lock();
        let caret = state.caret;
        let letter_before = caret != 0 && ks_text::ucd::isalpha(state.text[caret - 1]);
        let letter_after = check_after && caret < state.text.len() && ks_text::ucd::isalpha(state.text[caret]);
        if !letter_before && !letter_after {
            return false;
        }
        if letter_before && letter_after {
            state.text.splice(caret..caret, [' ', ' ']);
            state.caret = caret + 1;
        } else if letter_before {
            state.text.insert(caret, ' ');
            state.caret = caret + 1;
        } else {
            state.text.insert(caret, ' ');
        }
        true
    }

    /// Find the caret position nearest the end of `text` with `head` letters before it and `tail` after it.
    pub fn place_inside_word(&self, head: usize, tail: usize) -> Option<usize> {
        let state = self.lock();
        let text = &state.text;
        for position in (0..=text.len()).rev() {
            let (before, after) = text.split_at(position);
            if head != 0 && (before.len() < head || !before[before.len() - head..].iter().all(|&character| ks_text::ucd::isalpha(character))) {
                continue;
            }
            if before.len() > head && ks_text::ucd::isalpha(before[before.len() - head - 1]) {
                continue;
            }
            if tail != 0 && (after.len() < tail || !after[..tail].iter().all(|&character| ks_text::ucd::isalpha(character))) {
                continue;
            }
            if after.len() > tail && ks_text::ucd::isalpha(after[tail]) {
                continue;
            }
            return Some(position);
        }
        None
    }

    /// Verify or realign the `kept` characters before the caret against `first_chars` in place.
    pub fn realign_kept(&self, kept: usize, first_chars: &[char]) -> KeptAlignment {
        let mut state = self.lock();
        let caret = state.caret;
        if kept > first_chars.len() || caret < kept {
            return KeptAlignment::Mismatch;
        }
        let slice = &mut state.text[caret - kept..caret];
        let same_keys = slice.iter().zip(first_chars).all(|(&shown, &typed)| {
            let first = key_of_char(shown);
            first.is_some() && first == key_of_char(typed)
        });
        if !same_keys {
            return KeptAlignment::Mismatch;
        }
        if slice != &first_chars[..kept] {
            slice.copy_from_slice(&first_chars[..kept]);
            return KeptAlignment::Realigned;
        }
        KeptAlignment::Matched
    }

    pub fn insert_at_caret(&self, inserted: &str) {
        let mut state = self.lock();
        let caret = state.caret;
        if caret == state.text.len() {
            state.text.extend(inserted.chars());
            state.caret = state.text.len();
        } else {
            let added: Vec<char> = inserted.chars().collect();
            state.text.splice(caret..caret, added.iter().copied());
            state.caret += added.len();
        }
    }

    /// `complete_action` delivers this Return while it is watched: the replay reads the text it submits.
    pub fn watch_enter(&self, action: KeyEvent) {
        let mut state = self.lock();
        state.enter = Some(action);
        state.delivered = None;
    }

    pub fn stop_watching_enter(&self) -> Option<String> {
        let mut state = self.lock();
        state.enter = None;
        state.delivered.take()
    }

    fn type_into(state: &mut EditorState, event: &KeyEvent) {
        if !event.pressed {
            return;
        }
        match event.key_name.as_str() {
            "Return" | "KP_Enter" => {
                state.text.clear();
                state.caret = 0;
            }
            "Tab" | "ISO_Left_Tab" => {
                state.window += 1;
                state.text = "another field".chars().collect();
                state.caret = state.text.len();
            }
            "Left" => state.caret = state.caret.saturating_sub(1),
            "BackSpace" => {
                if state.caret != 0 {
                    let caret = state.caret;
                    state.text.remove(caret - 1);
                    state.caret -= 1;
                }
            }
            _ if !event.character.is_empty() => {
                let caret = state.caret;
                if caret == state.text.len() {
                    state.text.extend(event.character.chars());
                    state.caret = state.text.len();
                } else {
                    let added: Vec<char> = event.character.chars().collect();
                    state.text.splice(caret..caret, added.iter().copied());
                    state.caret += added.len();
                }
            }
            _ => {}
        }
    }

    pub fn type_key(&self, event: &KeyEvent) {
        Self::type_into(&mut self.lock(), event);
    }
}

impl InputBackend for Backend {
    fn start(&self, _listener: KeyListener) -> Result<(), BackendError> {
        if self.lock().failing {
            return Err(BackendError::Failed("no keyboard to listen to".to_owned()));
        }
        Ok(())
    }

    fn set_key_filter(&self, _predicate: Option<KeyFilter>) {}

    fn hold_input(&self) {}

    fn release_input(&self) -> Result<i32, BackendError> {
        if self.lock().release_fails {
            return Err(BackendError::Failed("the input stayed held".to_owned()));
        }
        Ok(0)
    }

    fn complete_action(&self, deliver: bool) -> Result<i32, BackendError> {
        let mut state = self.lock();
        if deliver && let Some(action) = state.enter.clone() {
            state.delivered = Some(state.text.iter().collect());
            Self::type_into(&mut state, &KeyEvent { deferred: false, ..action });
        }
        Ok(0)
    }

    fn stop(&self) {}

    fn close(&self) {}

    fn current_group(&self) -> Result<i32, BackendError> {
        let stall = self.lock().stall;
        if !stall.is_zero() {
            std::thread::sleep(stall);
        }
        let state = self.lock();
        if state.failing {
            return Err(BackendError::Failed("the window is gone".to_owned()));
        }
        Ok(state.group)
    }

    fn switch_group(&self, group: i32) -> Result<(), BackendError> {
        let mut state = self.lock();
        if state.failing {
            return Err(BackendError::Failed("the window is gone".to_owned()));
        }
        if state.unconfirmed {
            return Err(BackendError::LayoutSwitchUnconfirmed { message: "the window did not confirm the layout".to_owned(), group });
        }
        state.group = group;
        Ok(())
    }

    fn swallows_hotkeys(&self) -> bool {
        self.lock().swallows
    }

    fn try_hold_input(&self) -> Result<(), BackendError> {
        if self.lock().failing {
            return Err(BackendError::Failed("the window is gone".to_owned()));
        }
        Ok(())
    }

    fn supports_selection(&self) -> bool {
        true
    }

    fn system_takes_both_shifts(&self) -> bool {
        self.lock().both_shifts_taken
    }

    fn read_selection(&self, _application: &str, _window: i64) -> Result<SelectedText, SelectionError> {
        match self.lock().selection.clone() {
            Some(text) => Ok(SelectedText { text, source: "clipboard".to_owned() }),
            None => Err(SelectionRefused::new(RefusalReason::NoSelection).into()),
        }
    }

    fn replace_selection(&self, _selected: &SelectedText, replacement: &str, final_group: Option<i32>) -> Result<bool, SelectionError> {
        let mut state = self.lock();
        if state.failing {
            return Err(SelectionError::Failed(BackendError::Failed("the window is gone".to_owned())));
        }
        state.selection = Some(replacement.to_owned());
        if let Some(group) = final_group {
            state.group = group;
        }
        Ok(true)
    }

    fn active_application(&self) -> String {
        let stall = self.lock().stall;
        if !stall.is_zero() {
            std::thread::sleep(stall);
        }
        let (application, panicking) = {
            let state = self.lock();
            (state.application.clone(), state.panicking)
        };
        assert!(!panicking, "the backend failed in a way nobody foresaw");
        application
    }

    fn focused_window(&self) -> Option<FocusInfo> {
        let state = self.lock();
        Some(FocusInfo { window: state.window, own: state.own, isolated_layout: false })
    }

    fn key_window(&self) -> Option<i64> {
        self.lock().key_window
    }

    fn probe(&self) -> BackendProbe {
        BackendProbe { available: true, session_type: "x11".to_owned(), current_group: self.group(), ..BackendProbe::default() }
    }

    fn inject_correction(&self, injection: Injection<'_>) -> Result<i32, BackendError> {
        let mut state = self.lock();
        if state.failing {
            return Err(BackendError::Failed("the window is gone".to_owned()));
        }
        let record = state.record_corrections;
        let (initial_text, initial_group, initial_caret) = if record {
            (state.text.iter().collect(), state.group, state.caret)
        } else {
            (String::new(), state.group, state.caret)
        };
        let word = injection.strokes;
        let count = word.len() + injection.trailing.len() + usize::from(injection.boundary.is_some()) + injection.late.len();
        if state.caret < count {
            return Err(BackendError::Failed("Correction attempted to erase text outside the word".to_owned()));
        }
        let start = state.caret - count;
        // The kept tail and the keys after it are typed in the layout the tail was typed in.
        let final_group = if injection.kept_tail == 0 {
            injection.target_group
        } else {
            injection.source_group.unwrap_or_else(|| word[0].group)
        };
        let mut replacement = String::with_capacity(count * 2);
        for (index, stroke) in word.iter().enumerate() {
            let group = if index >= word.len() - injection.kept_tail { final_group } else { injection.target_group };
            replacement.push_str(stroke.character_for(group));
        }
        for stroke in injection.trailing {
            replacement.push_str(&stroke.character);
        }
        if let Some(boundary) = injection.boundary {
            replacement.push_str(&boundary.character);
        }
        for stroke in injection.late {
            replacement.push_str(stroke.character_for(final_group));
        }
        let caret = state.caret;
        if caret == state.text.len() {
            state.text.truncate(start);
            state.text.extend(replacement.chars());
            state.caret = state.text.len();
        } else {
            let added: Vec<char> = replacement.chars().collect();
            state.text.splice(start..caret, added.iter().copied());
            state.caret = start + added.len();
        }
        state.group = final_group;
        if record {
            let (event, after, actual_group, caret_after) = (state.serial, state.text.iter().collect(), state.group, state.caret);
            state.corrections.push(Correction {
                event,
                before: initial_text,
                after,
                source_group: initial_group,
                target_group: injection.target_group,
                actual_group,
                caret_before: initial_caret,
                caret_after,
                kind: injection.mode,
            });
        }
        Ok(0)
    }

    fn erases_any_length(&self) -> bool {
        false
    }
}

/// The field as UI Automation reads it: the text before and after the caret.
pub struct CaretReader {
    pub backend: Arc<Backend>,
}

impl FieldReader for CaretReader {
    fn read(&self, application: &str, _window: i64) -> Option<FieldContext> {
        let state = self.backend.lock();
        let mut field = FieldContext::new(application, "1");
        let before_start = state.caret.saturating_sub(CARET_READ_WINDOW);
        let after_end = state.caret.saturating_add(CARET_READ_WINDOW).min(state.text.len());
        field.before = state.text[before_start..state.caret].iter().collect();
        field.after = state.text[state.caret..after_end].iter().collect();
        field.role = FieldRole::Text;
        "uia".clone_into(&mut field.source);
        Some(field)
    }

    fn sensitive(&self, _application: &str, _window: i64) -> Option<bool> {
        Some(false)
    }

    fn status(&self) -> String {
        "available".to_owned()
    }
}

/// A field no reader can read (the log's role `unknown`): the engine keeps to the keys it observed.
pub struct UnreadField;

impl FieldReader for UnreadField {
    fn read(&self, _application: &str, _window: i64) -> Option<FieldContext> {
        None
    }

    fn status(&self) -> String {
        "unavailable".to_owned()
    }
}

/// `_Clock`: the seconds as a shared atomic, read by the engine and by the text it observes.
#[derive(Clone)]
pub struct FakeClock(Arc<AtomicU64>);

impl FakeClock {
    #[must_use]
    pub fn new() -> FakeClock {
        FakeClock(Arc::new(AtomicU64::new(FAKE_CLOCK_START_SECONDS.to_bits())))
    }

    #[must_use]
    pub fn now(&self) -> f64 {
        f64::from_bits(self.0.load(Ordering::Relaxed))
    }

    pub fn advance(&self, seconds: f64) {
        self.0.store((self.now() + seconds).to_bits(), Ordering::Relaxed);
    }

    #[must_use]
    pub fn read(&self) -> Clock {
        let clock = self.clone();
        Arc::new(move || clock.now())
    }
}

impl Default for FakeClock {
    fn default() -> Self {
        Self::new()
    }
}

/// `_Session`: the keys of one field on the fake clock, and the five timers the harness pumps.
pub struct Session {
    pub core: EngineCore,
    pub backend: Arc<Backend>,
    clock: FakeClock,
    /// A failure of the engine goes to its recovery, as in the running program; a replay stops on one.
    pub recovers: bool,
}

impl Session {
    fn settled(&mut self, result: EngineResult<()>) {
        if self.recovers {
            if let Err(error) = result {
                self.core.recover_from_error(&error);
            }
        } else {
            result.expect("the engine does not fail in a replay");
        }
    }

    fn timers(&mut self) {
        self.core.expire_behind_late();
        let result = self.core.expire_deferred_action();
        self.settled(result);
        self.core.expire_manual_correction();
        let result = self.core.poll_current_group();
        self.settled(result);
        let result = self.core.maybe_correct_after_pause(None);
        self.settled(result);
        self.core.expire_learning_prompt(None);
    }

    pub fn idle(&mut self, seconds: f64) {
        self.clock.advance(seconds);
        self.timers();
    }

    /// Time passes and the worker's timers have not run yet: a key may come before them.
    pub fn advance(&self, seconds: f64) {
        self.clock.advance(seconds);
    }

    pub fn select_layout(&mut self, group: i32) {
        self.backend.set_group(group);
        let result = self.core.poll_current_group();
        self.settled(result);
    }

    pub fn handle(&mut self, event: KeyEvent) {
        let result = self.core.handle_inner(Arc::new(event));
        self.settled(result);
    }

    fn stamp(&self) -> i64 {
        (ks_text::py_round(self.clock.now() * MILLISECONDS_PER_SECOND)).to::<i64>()
    }

    pub fn tap(&mut self, event: KeyEvent) {
        self.clock.advance(SIMULATED_KEY_HOLD_SECONDS);
        let pressed = KeyEvent { timestamp: self.stamp(), ..event };
        self.backend.type_key(&pressed);
        self.handle(pressed.clone());
        self.clock.advance(SIMULATED_KEY_RELEASE_GAP_SECONDS);
        let released = KeyEvent { pressed: false, timestamp: self.stamp(), ..pressed };
        self.backend.type_key(&released);
        self.handle(released);
        self.timers();
    }

    pub fn tap_named(&mut self, name: &str) {
        let group = self.backend.group();
        self.tap(KeyEvent {
            pressed: true,
            key_name: name.to_owned(),
            characters: vec![String::new(), String::new()],
            group,
            ..KeyEvent::default()
        });
    }

    pub fn pointer(&mut self) {
        let group = self.backend.group();
        self.handle(KeyEvent {
            pressed: true,
            key_name: "Pointer".to_owned(),
            characters: vec![String::new(), String::new()],
            group,
            ..KeyEvent::default()
        });
    }

    /// The last correction booked as the engine's own unless the user's own action made it (`by_hand`). A replay types
    /// with the conversion hotkey the reading the log shows on screen, which the engine may have made, and a word the
    /// hotkey left counts as the user's when they go back into it (`EngineCore::left_by_hand`).
    pub fn book_last_correction(&mut self, by_hand: bool) {
        if by_hand {
            return;
        }
        if let Some(made) = self.core.last_correction.take() {
            self.core.last_correction = Some(made.replaced_with(|plan| plan.automatic = true));
        }
    }
}

/// The locales of a replay, in the order of their layouts.
const LOCALES: [&str; 2] = ["en_US", "ru_RU"];

/// Whether `spellers` gives every locale of a replay a speller that works; the error names the first locale without one.
pub fn spellers_ready(spellers: &SpellerFactory) -> Result<(), String> {
    match LOCALES.iter().find(|locale| !spellers(locale).available()) {
        Some(locale) => Err(format!("no Hunspell speller for {locale}: the library or its {locale} dictionary is not installed")),
        None => Ok(()),
    }
}

fn reference_models_parallel(resources: &Arc<Resources>, spellers: Option<&SpellerFactory>) -> Vec<Arc<LanguageModel>> {
    let roots = vec![reference_tree().join("model/intent_v1/sources")];
    std::thread::scope(|scope| {
        let handles: Vec<_> = LOCALES
            .iter()
            .map(|&locale| {
                let resources = resources.clone();
                let roots = roots.clone();
                scope.spawn(move || {
                    let words = resources.supplement_words(locale).expect("the packaged supplement");
                    let speller = spellers.map_or_else(LanguageModel::disabled_speller, |spellers| spellers(locale));
                    Arc::new(LanguageModel::load(locale, words.iter(), &roots, speller))
                })
            })
            .collect();
        handles.into_iter().map(|handle| handle.join().expect("language model loader did not panic")).collect()
    })
}

/// What the Python's patches hand every engine of a replay: one set of models, one context policy going from engine to
/// engine as the one model object does.
pub struct Bundle {
    resources: Arc<Resources>,
    models: Vec<Arc<LanguageModel>>,
    intent_model: Option<Arc<LinearNgramModel>>,
    intent_model_status: IntentModelStatus,
    protected_tokens: Arc<ProtectedTokens>,
    boundary_model: Option<Arc<BoundaryPolicy>>,
    prefix_model: Option<Arc<VersionedPrefixModel>>,
    prefix_indexes: Vec<Arc<PrefixIndex>>,
    /// The term lists a prefix model of schema four reads, as the first engine that needed them built them: every later
    /// engine takes them, as one program builds them once.
    prefix_terms: Option<Arc<ks_context::prefix_terms::PrefixTerms>>,
    context_policy: Option<ContextPolicy>,
    root: PathBuf,
    debug: bool,
}

impl Bundle {
    #[must_use]
    pub fn load(debug_log: Option<&Path>) -> Bundle {
        Self::open(debug_log, None).expect("the models load without a speller")
    }

    /// `Bundle::load` with the speller the installed program spell-checks with: `ks_hunspell::hunspell_speller` over its
    /// data folder, as the program starts. An error names the locale that has no speller.
    #[must_use = "a replay asked to spell-check stops when it cannot"]
    pub fn with_speller(debug_log: Option<&Path>, spellers: &SpellerFactory) -> Result<Bundle, String> {
        Self::open(debug_log, Some(spellers))
    }

    fn next_root() -> PathBuf {
        // Each its own: the tests of one program run side by side, and each cleans up after itself.
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!("ks-replay-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&root).expect("a folder for the stores");
        root
    }

    fn open(debug_log: Option<&Path>, spellers: Option<&SpellerFactory>) -> Result<Bundle, String> {
        let resources = Resources::new(reference_tree().join("resources"));
        if let Some(spellers) = spellers {
            spellers_ready(spellers)?;
        }
        let models_dir = resources.resource_dir().join("models");
        let (models, intent, context_loaded, prefix_model, protected_tokens, boundary_model) = std::thread::scope(|scope| {
            let intent_h = scope.spawn(|| resources.intent_model());
            let context_h = scope.spawn(|| ks_context::context_model::ContextModel::try_load(&models_dir));
            let prefix_h = scope.spawn(|| VersionedPrefixModel::default_model(&models_dir).map(Arc::new));
            let protected_h = scope.spawn(|| resources.protected_tokens());
            let boundary_h = scope.spawn(|| resources.boundary_policy());
            let models = reference_models_parallel(&resources, spellers);
            (
                models,
                intent_h.join().expect("intent loader did not panic"),
                context_h.join().expect("context loader did not panic"),
                prefix_h.join().expect("prefix loader did not panic"),
                protected_h.join().expect("protected loader did not panic"),
                boundary_h.join().expect("boundary loader did not panic"),
            )
        });
        let (intent_model, intent_model_status) = intent;
        let known = EngineCore::known_of(&models);
        // The index the program gives the installed prefix model (`Resources::prefix_index`), so that the barrier types as
        // users' program does.
        let lexicon = prefix_model.as_ref().map_or(PrefixLexicon::Plain, |model| model.prefix_lexicon());
        let (ortho, prefix_indexes) = std::thread::scope(|scope| {
            let indexes_h = scope.spawn(|| models.iter().map(|model| resources.prefix_index(model, lexicon)).collect::<Vec<_>>());
            let ortho = ContextPolicy::load_ortho(&resources, known);
            (ortho, indexes_h.join().expect("prefix index loader did not panic"))
        });
        let context_policy = ContextPolicy::with_models(&resources, None, ortho, context_loaded, Some(Arc::new(|| 0.0)));
        let root = Self::next_root();
        let debug = debug_log.is_some();
        if let Some(path) = debug_log {
            let _ = std::fs::remove_file(path);
            let handler = logsetup::RotatingFileHandler::new(path, 1 << 40, 0).expect("the debug log");
            logsetup::install_handler(&handler);
            logsetup::set_root_level(logsetup::Level::Info);
        }
        let mut bundle = Bundle {
            protected_tokens,
            boundary_model,
            intent_model,
            intent_model_status,
            prefix_model,
            prefix_indexes,
            prefix_terms: None,
            models,
            context_policy: Some(context_policy),
            resources,
            root,
            debug,
        };
        bundle.warm_prefix_terms();
        Ok(bundle)
    }

    /// A sibling bundle sharing every loaded model and table for another worker thread.
    #[must_use]
    pub fn fork(&self) -> Bundle {
        let context_policy = self.context_policy.as_ref().expect("one engine at a time").fork(Some(Arc::new(|| 0.0)));
        Bundle {
            resources: self.resources.clone(),
            models: self.models.clone(),
            intent_model: self.intent_model.clone(),
            intent_model_status: self.intent_model_status.clone(),
            protected_tokens: self.protected_tokens.clone(),
            boundary_model: self.boundary_model.clone(),
            prefix_model: self.prefix_model.clone(),
            prefix_indexes: self.prefix_indexes.clone(),
            prefix_terms: self.prefix_terms.clone(),
            context_policy: Some(context_policy),
            root: Self::next_root(),
            debug: self.debug,
        }
    }

    /// The language models every engine of this replay shares.
    #[must_use]
    pub fn models(&self) -> &[Arc<LanguageModel>] {
        &self.models
    }

    /// Another prefix model for the engines built after this: a replay of a candidate, or a test of a schema.
    pub fn set_prefix_model(&mut self, model: Option<Arc<VersionedPrefixModel>>) {
        self.prefix_model = model;
        self.warm_prefix_terms();
    }

    /// A prefix model of schema four reads term lists: one engine builds them now, so that every fork of this bundle, and
    /// every engine after, takes the same lists instead of building its own. Other schemas read none.
    fn warm_prefix_terms(&mut self) {
        if self.prefix_model.as_ref().is_some_and(|model| model.needs_terms()) {
            let warm = self.session("", 0, Vec::new());
            self.give_back(warm);
        }
    }

    /// `Field(app, group, text)`: a new engine and a new clock over the shared models.
    pub fn session(&mut self, application: &str, group: i32, text: Vec<char>) -> Session {
        let backend = Arc::new(Backend::new(application, group, text));
        let clock = FakeClock::new();
        let reader: Arc<dyn FieldReader> = Arc::new(CaretReader { backend: backend.clone() });
        // The gate compares the layout decision: the typo correction is measured apart.
        let core = self.core_over(backend.clone(), Some(reader), &clock, false);
        Session { core, backend, clock, recovers: false }
    }

    /// A new engine over the shared models and a window of the caller's own: what `session` builds over the model
    /// editor. The settings are the ones the program ships with, but for the typo correction, which is `typos`: it is set
    /// before the engine is built, since an engine that corrects typos reads their lists as it is built, and a replay
    /// builds an engine for every stream. `take_back` returns the policy for the next engine.
    pub fn core_over(&mut self, backend: Arc<dyn InputBackend>, reader: Option<Arc<dyn FieldReader>>, clock: &FakeClock, typos: bool) -> EngineCore {
        let settings = Arc::new(SettingsStore::new(Some(self.root.join("settings.json"))));
        for (key, value) in [
            ("detection.correct_typos", typos),
            ("general.keep_history", typos || self.debug),
            ("diagnostics.technical_logging", self.debug),
        ] {
            settings.set(key, json!(value), false).expect("in memory");
        }
        let mut context_policy = self.context_policy.take().expect("one engine at a time");
        context_policy.stream = InputContext::with_clock(clock.read());
        context_policy.reader = reader;
        let history = Arc::new(HistoryStore::new(Some(self.root.join("history.jsonl")), 200));
        let mut core = EngineCore::from_parts(EngineParts {
            settings,
            history,
            backend,
            learning: None,
            backend_label: "X11 RECORD + XTEST".to_owned(),
            models: self.models.clone(),
            intent_model: self.intent_model.clone(),
            intent_model_status: self.intent_model_status.clone(),
            protected_tokens: self.protected_tokens.clone(),
            context_policy,
            boundary_model: self.boundary_model.clone(),
            prefix_model: self.prefix_model.clone(),
            prefix_indexes: self.prefix_indexes.clone(),
            prefix_terms: self.prefix_terms.clone(),
            resource_dir: self.resources.resource_dir().to_path_buf(),
            clock: clock.read(),
            platform_reader: None,
        })
        .expect("an engine over the shared models");
        if self.prefix_terms.is_none() && self.prefix_model.as_ref().is_some_and(|model| model.needs_terms()) {
            self.prefix_terms = core.prefix_terms();
        }
        core.executed = Some(Vec::new());
        core
    }

    /// `field.close()`: the policy goes on to the next engine.
    pub fn give_back(&mut self, session: Session) {
        self.take_back(session.core);
    }

    /// `give_back` for an engine `core_over` built.
    pub fn take_back(&mut self, core: EngineCore) {
        self.context_policy = Some(core.context_policy);
        let _ = std::fs::remove_file(self.root.join("history.jsonl"));
    }

    pub fn clean(&self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}
