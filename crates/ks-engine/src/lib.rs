//! Lightweight manual-only layout conversion engine.
//!
//! Tracks the current/last typed word in memory (never persisted or logged) and converts either:
//! - the last typed word to the next layout in the installed cycle (`EN -> UA -> RU -> EN`), or
//! - all currently selected text to the next layout in the cycle.
//!
//! Triggered by double-tapping Shift (default) or a user-configured trigger/hotkey.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
#![forbid(unsafe_code)]

pub mod hotkey;

use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ks_backend::constants::{POINTER_KEY_NAME, WHEEL_KEY_NAME};
use ks_backend::{BackendError, FieldReader, FieldRole, InputBackend, Injection, KeyDisposition, KeyEvent, SelectionError};
use ks_cast::To as _;
use ks_config::config::{SettingsData, SettingsStore, Unsubscribe};
use ks_config::constants::{
    BASIC_MULTILINGUAL_PLANE_MAX_CODEPOINT, MAX_WORD_STROKES, MODE_CUSTOM, MODE_DOUBLE_CTRL, MODE_DOUBLE_SHIFT,
    MODE_DOUBLE_SHIFT_L, MODE_DOUBLE_SHIFT_R,
};
use ks_config::indicator::next_layout_group;
use ks_config::logsetup;
use ks_config::selection_commands::{checked_selection, plan_selection_layout};
use ks_text::pystr;

pub use hotkey::{Hotkey, HotkeyProblem};

const LOGGER: &str = "keyswitch.engine";
/// Maximum hold duration (seconds) for a single modifier press to count as a lone tap.
const LONE_TAP_MAX_SECONDS: f64 = 0.35;
/// Maximum interval (seconds) between two lone modifier taps to fire double-tap conversion.
const DOUBLE_TAP_WINDOW_SECONDS: f64 = 0.45;
/// Maximum wait (seconds) for custom hotkey keys to be released before injecting text.
const RELEASE_WAIT_TIMEOUT_SECONDS: f64 = 1.5;
/// Worker poll timeout when waiting for pending custom hotkey release.
const PENDING_POLL_MS: u64 = 25;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Public snapshot of engine state for the tray icon and settings window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineSnapshot {
    pub enabled: bool,
    pub current_group: i64,
    pub layout_codes: Vec<String>,
    pub running: bool,
}

impl Default for EngineSnapshot {
    fn default() -> Self {
        EngineSnapshot {
            enabled: true,
            current_group: 0,
            layout_codes: vec!["us".to_owned(), "ua".to_owned()],
            running: false,
        }
    }
}

pub type SnapshotCallback = Arc<dyn Fn(EngineSnapshot) + Send + Sync>;

/// Filter state shared atomically between the engine worker and the OS keyboard hook thread.
struct FilterState {
    enabled: AtomicBool,
    custom_hotkey: Mutex<Option<Hotkey>>,
}

impl FilterState {
    fn new(settings: &SettingsData) -> Self {
        FilterState {
            enabled: AtomicBool::new(settings.enabled),
            custom_hotkey: Mutex::new(parse_custom_hotkey(settings)),
        }
    }

    fn sync(&self, settings: &SettingsData) {
        self.enabled.store(settings.enabled, Ordering::SeqCst);
        *lock(&self.custom_hotkey) = parse_custom_hotkey(settings);
    }

    fn disposition(&self, event: &KeyEvent) -> KeyDisposition {
        if !self.enabled.load(Ordering::SeqCst) || event.synthetic || !event.pressed {
            return KeyDisposition::Pass;
        }
        let matches = lock(&self.custom_hotkey).as_ref().is_some_and(|hk| hk.matches(event));
        if matches { KeyDisposition::Consume } else { KeyDisposition::Pass }
    }
}

fn parse_custom_hotkey(settings: &SettingsData) -> Option<Hotkey> {
    if settings.convert_mode == MODE_CUSTOM {
        Hotkey::parse(&settings.convert_hotkey).ok()
    } else {
        None
    }
}

enum WorkItem {
    Key(KeyEvent),
    SettingsChanged(SettingsData),
    SwitchLayout,
    Stop,
}

struct Inbox {
    queue: Mutex<VecDeque<WorkItem>>,
    wake: Condvar,
}

impl Inbox {
    fn new() -> Self {
        Inbox { queue: Mutex::new(VecDeque::new()), wake: Condvar::new() }
    }

    fn push(&self, item: WorkItem) {
        lock(&self.queue).push_back(item);
        self.wake.notify_one();
    }

    fn pop(&self, timeout: Option<Duration>) -> Option<WorkItem> {
        let mut queue = lock(&self.queue);
        if let Some(item) = queue.pop_front() {
            return Some(item);
        }
        if let Some(dur) = timeout {
            let (mut guard, _) = self.wake.wait_timeout(queue, dur).unwrap_or_else(PoisonError::into_inner);
            guard.pop_front()
        } else {
            while queue.is_empty() {
                queue = self.wake.wait(queue).unwrap_or_else(PoisonError::into_inner);
            }
            queue.pop_front()
        }
    }
}

#[derive(Clone, Debug)]
struct CommittedWord {
    strokes: Vec<KeyEvent>,
    boundary: KeyEvent,
    source_group: i64,
}

#[derive(Clone, Debug)]
struct PendingTap {
    key_name: String,
    pressed_at: f64,
    tainted: bool,
}

#[derive(Clone, Debug)]
struct LastTap {
    released_at: f64,
}

struct SharedState {
    snapshot: Mutex<EngineSnapshot>,
    callbacks: Mutex<Vec<SnapshotCallback>>,
}

impl SharedState {
    fn new(enabled: bool, layout_codes: Vec<String>) -> Self {
        SharedState {
            snapshot: Mutex::new(EngineSnapshot { enabled, current_group: 0, layout_codes, running: false }),
            callbacks: Mutex::new(Vec::new()),
        }
    }

    fn snapshot(&self) -> EngineSnapshot {
        lock(&self.snapshot).clone()
    }

    fn update(&self, mutate: impl FnOnce(&mut EngineSnapshot)) {
        let updated = {
            let mut guard = lock(&self.snapshot);
            let before = guard.clone();
            mutate(&mut guard);
            if *guard == before {
                return;
            }
            guard.clone()
        };
        let callbacks = lock(&self.callbacks).clone();
        for cb in callbacks {
            cb(updated.clone());
        }
    }
}

/// Public handle to the running manual conversion engine.
pub struct KeySwitchEngine {
    settings: Arc<SettingsStore>,
    backend: Arc<dyn InputBackend>,
    sensitive_reader: Option<Arc<dyn FieldReader>>,
    filter: Arc<FilterState>,
    inbox: Arc<Inbox>,
    shared: Arc<SharedState>,
    worker: Mutex<Option<JoinHandle<()>>>,
    unsubscribe: Mutex<Option<Unsubscribe>>,
}

impl KeySwitchEngine {
    #[must_use]
    pub fn new(
        settings: Arc<SettingsStore>,
        backend: Arc<dyn InputBackend>,
        sensitive_reader: Option<Arc<dyn FieldReader>>,
    ) -> Self {
        let initial = settings.snapshot();
        let layout_codes = backend.layout_codes();
        KeySwitchEngine {
            filter: Arc::new(FilterState::new(&initial)),
            inbox: Arc::new(Inbox::new()),
            shared: Arc::new(SharedState::new(initial.enabled, layout_codes)),
            settings,
            backend,
            sensitive_reader,
            worker: Mutex::new(None),
            unsubscribe: Mutex::new(None),
        }
    }

    /// Subscribe to engine state changes (enabled, current layout group, running).
    pub fn on_state_change(&self, callback: SnapshotCallback) {
        lock(&self.shared.callbacks).push(callback);
    }

    #[must_use]
    pub fn snapshot(&self) -> EngineSnapshot {
        self.shared.snapshot()
    }

    /// Start watching the keyboard and running the worker thread.
    pub fn start(&self) -> Result<(), BackendError> {
        if lock(&self.worker).is_some() {
            return Ok(());
        }
        let initial_settings = self.settings.snapshot();
        self.filter.sync(&initial_settings);

        let initial_group = self.backend.current_group().map_or(0, i64::from);
        let layout_codes = self.backend.layout_codes();
        self.shared.update(|snap| {
            snap.enabled = initial_settings.enabled;
            snap.current_group = initial_group;
            snap.layout_codes = layout_codes;
            snap.running = true;
        });

        let filter = Arc::clone(&self.filter);
        self.backend.set_key_filter(Some(Arc::new(move |event| filter.disposition(event))));

        let inbox_for_settings = Arc::clone(&self.inbox);
        let filter_for_settings = Arc::clone(&self.filter);
        let unsub = self.settings.subscribe(Arc::new(move |data| {
            filter_for_settings.sync(data);
            inbox_for_settings.push(WorkItem::SettingsChanged(data.clone()));
        }));
        *lock(&self.unsubscribe) = Some(unsub);

        let inbox_for_worker = Arc::clone(&self.inbox);
        let backend_for_worker = Arc::clone(&self.backend);
        let reader_for_worker = self.sensitive_reader.clone();
        let shared_for_worker = Arc::clone(&self.shared);
        let handle = thread::Builder::new()
            .name("ks-engine".to_owned())
            .spawn(move || {
                let mut core = EngineCore::new(initial_settings, backend_for_worker, reader_for_worker, shared_for_worker);
                core.run(&inbox_for_worker);
            })
            .map_err(|err| BackendError::Failed(format!("failed to start engine thread: {err}")))?;
        *lock(&self.worker) = Some(handle);

        let inbox_for_keys = Arc::clone(&self.inbox);
        if let Err(err) = self.backend.start(Arc::new(move |event| {
            inbox_for_keys.push(WorkItem::Key(event));
        })) {
            self.stop();
            return Err(err);
        }
        Ok(())
    }

    /// Stop the backend and engine worker thread.
    pub fn stop(&self) {
        if let Some(unsub) = lock(&self.unsubscribe).take() {
            unsub();
        }
        self.backend.set_key_filter(None);
        self.backend.stop();
        self.inbox.push(WorkItem::Stop);
        if let Some(handle) = lock(&self.worker).take() {
            let _ = handle.join();
        }
        self.shared.update(|snap| snap.running = false);
    }

    pub fn set_enabled(&self, enabled: bool) {
        let _ = self.settings.update(|s| s.enabled = enabled);
    }

    pub fn toggle_enabled(&self) -> bool {
        let next = !self.settings.snapshot().enabled;
        self.set_enabled(next);
        next
    }

    pub fn switch_layout(&self) {
        self.inbox.push(WorkItem::SwitchLayout);
    }
}

/// Core single-threaded manual conversion state machine (also directly testable without threads).
pub(crate) struct EngineCore {
    settings: SettingsData,
    custom_hotkey: Option<Hotkey>,
    backend: Arc<dyn InputBackend>,
    sensitive_reader: Option<Arc<dyn FieldReader>>,
    shared: Arc<SharedState>,
    started: Instant,
    clock_override: Option<f64>,
    strokes: Vec<KeyEvent>,
    source_group: i64,
    last_committed: Option<CommittedWord>,
    last_committed_stale: bool,
    pressed_keys: HashSet<u32>,
    modifier_keys: HashSet<u32>,
    pending_tap: Option<PendingTap>,
    last_tap: Option<LastTap>,
    pending_custom_deadline: Option<f64>,
    focus_window: i64,
    current_group: i64,
}

impl EngineCore {
    #[must_use]
    pub(crate) fn new(
        settings: SettingsData,
        backend: Arc<dyn InputBackend>,
        sensitive_reader: Option<Arc<dyn FieldReader>>,
        shared: Arc<SharedState>,
    ) -> Self {
        let custom_hotkey = parse_custom_hotkey(&settings);
        let current_group = backend.current_group().map_or(0, i64::from);
        EngineCore {
            settings,
            custom_hotkey,
            backend,
            sensitive_reader,
            shared,
            started: Instant::now(),
            clock_override: None,
            strokes: Vec::new(),
            source_group: current_group,
            last_committed: None,
            last_committed_stale: true,
            pressed_keys: HashSet::new(),
            modifier_keys: HashSet::new(),
            pending_tap: None,
            last_tap: None,
            pending_custom_deadline: None,
            focus_window: 0,
            current_group,
        }
    }

    fn now(&self) -> f64 {
        self.clock_override.unwrap_or_else(|| self.started.elapsed().as_secs_f64())
    }

    fn run(&mut self, inbox: &Inbox) {
        loop {
            let timeout = if self.pending_custom_deadline.is_some() {
                Some(Duration::from_millis(PENDING_POLL_MS))
            } else {
                None
            };
            match inbox.pop(timeout) {
                Some(WorkItem::Key(event)) => self.handle_key(event),
                Some(WorkItem::SettingsChanged(data)) => self.apply_settings(data),
                Some(WorkItem::SwitchLayout) => self.switch_layout_cyclic(),
                Some(WorkItem::Stop) => break,
                None => self.check_pending_custom(),
            }
        }
    }

    fn apply_settings(&mut self, data: SettingsData) {
        self.custom_hotkey = parse_custom_hotkey(&data);
        self.settings = data;
        self.pending_tap = None;
        self.last_tap = None;
        self.pending_custom_deadline = None;
        let enabled = self.settings.enabled;
        self.shared.update(|snap| snap.enabled = enabled);
    }

    fn clear_word(&mut self, mark_committed_stale: bool) {
        self.strokes.clear();
        if mark_committed_stale {
            self.last_committed_stale = true;
        }
    }

    fn clear_tap(&mut self) {
        if let Some(pending) = self.pending_tap.as_mut() {
            pending.tainted = true;
        }
        self.last_tap = None;
    }

    fn is_configured_tap_key(&self, key_name: &str) -> bool {
        match self.settings.convert_mode.as_str() {
            MODE_DOUBLE_SHIFT => matches!(key_name, "Shift_L" | "Shift_R"),
            MODE_DOUBLE_SHIFT_L => key_name == "Shift_L",
            MODE_DOUBLE_SHIFT_R => key_name == "Shift_R",
            MODE_DOUBLE_CTRL => matches!(key_name, "Control_L" | "Control_R"),
            _ => false,
        }
    }

    fn other_modifier_held_for_tap(&self, event: &KeyEvent) -> bool {
        match self.settings.convert_mode.as_str() {
            MODE_DOUBLE_SHIFT | MODE_DOUBLE_SHIFT_L | MODE_DOUBLE_SHIFT_R => {
                event.control() || event.alt() || event.super_key()
            }
            MODE_DOUBLE_CTRL => event.shift() || event.alt() || event.super_key(),
            _ => true,
        }
    }

    fn sync_focus_and_group(&mut self, event: &KeyEvent) {
        if let Some(focus) = self.backend.focused_window()
            && focus.window != 0
            && focus.window != self.focus_window
        {
            self.focus_window = focus.window;
            self.clear_word(true);
            self.clear_tap();
        }
        if event.group >= 0 {
            let group = i64::from(event.group);
            if group != self.current_group {
                self.current_group = group;
                let codes = self.backend.layout_codes();
                self.shared.update(|snap| {
                    snap.current_group = group;
                    snap.layout_codes = codes;
                });
            }
        }
    }

    /// Handle one keyboard/pointer/wheel event from the backend.
    pub(crate) fn handle_key(&mut self, event: KeyEvent) {
        if event.synthetic {
            return;
        }

        if event.key_name == WHEEL_KEY_NAME {
            self.clear_tap();
            return;
        }
        if event.key_name == POINTER_KEY_NAME {
            self.clear_word(true);
            self.clear_tap();
            return;
        }

        self.sync_focus_and_group(&event);

        let is_mod = is_modifier_key_name(&event.key_name);
        if event.pressed {
            if is_mod {
                self.modifier_keys.insert(event.keycode);
            } else {
                self.pressed_keys.insert(event.keycode);
            }
        } else {
            self.modifier_keys.remove(&event.keycode);
            self.pressed_keys.remove(&event.keycode);
        }

        // Wait for all keys/modifiers to release before firing a scheduled custom hotkey.
        if self.pending_custom_deadline.is_some() {
            self.check_pending_custom();
            if self.pending_custom_deadline.is_some() {
                return;
            }
        }

        if !self.settings.enabled {
            self.clear_word(true);
            self.clear_tap();
            return;
        }

        // 1. Custom hotkey trigger mode
        if self.settings.convert_mode == MODE_CUSTOM
            && let Some(ref hotkey) = self.custom_hotkey
            && hotkey.matches(&event)
        {
            self.pending_custom_deadline = Some(self.now() + RELEASE_WAIT_TIMEOUT_SECONDS);
            return;
        }

        // 2. Double-tap modifier trigger mode (single tap never switches layout)
        if self.is_configured_tap_key(&event.key_name) {
            self.handle_tap_key(&event);
            return;
        }

        if is_mod {
            if event.pressed {
                self.clear_tap();
            }
            return;
        }

        // Non-modifier key press or release: any press taints an in-flight lone tap.
        if !event.pressed {
            return;
        }
        self.clear_tap();

        // Non-Shift modifier shortcuts (Ctrl+C, Cmd+A, Alt+Tab, etc.) invalidate the tracked word.
        if event.control() || event.alt() || event.super_key() {
            self.clear_word(true);
            return;
        }

        if is_navigation_or_cancel_key(&event.key_name) {
            self.clear_word(true);
            return;
        }

        if event.key_name == "BackSpace" {
            if self.strokes.is_empty() {
                self.last_committed_stale = true;
            } else {
                self.strokes.pop();
            }
            return;
        }

        if is_boundary_key(&event) {
            if self.strokes.is_empty() {
                self.last_committed_stale = true;
            } else {
                let committed_strokes = std::mem::take(&mut self.strokes);
                self.last_committed = Some(CommittedWord {
                    strokes: committed_strokes,
                    boundary: event,
                    source_group: self.source_group,
                });
                self.last_committed_stale = false;
            }
            return;
        }

        if is_trackable_character(&event) && self.backend.types_again(&event) {
            if self.strokes.is_empty() {
                self.source_group = i64::from(event.group.max(0));
            }
            if self.strokes.len() < MAX_WORD_STROKES {
                self.strokes.push(event);
            } else {
                self.clear_word(true);
            }
        }
    }

    fn handle_tap_key(&mut self, event: &KeyEvent) {
        let now = self.now();
        if event.pressed {
            if !self.pressed_keys.is_empty() || self.other_modifier_held_for_tap(event) {
                self.clear_tap();
                return;
            }
            if let Some(existing) = self.pending_tap.as_ref() {
                // Pressing the opposite Shift while one Shift is already held is a chord, not a lone tap.
                if existing.key_name != event.key_name {
                    self.clear_tap();
                }
                return;
            }
            self.pending_tap = Some(PendingTap {
                key_name: event.key_name.clone(),
                pressed_at: now,
                tainted: false,
            });
            return;
        }

        // Key released
        let Some(pending) = self.pending_tap.take() else {
            return;
        };
        if pending.key_name != event.key_name
            || pending.tainted
            || !self.pressed_keys.is_empty()
            || !self.modifier_keys.is_empty()
            || now - pending.pressed_at > LONE_TAP_MAX_SECONDS
        {
            self.last_tap = None;
            return;
        }

        if let Some(previous) = self.last_tap.take()
            && now - previous.released_at <= DOUBLE_TAP_WINDOW_SECONDS
        {
            self.perform_conversion();
            return;
        }

        self.last_tap = Some(LastTap { released_at: now });
    }

    fn check_pending_custom(&mut self) {
        let Some(deadline) = self.pending_custom_deadline else {
            return;
        };
        if self.now() >= deadline {
            self.pending_custom_deadline = None;
            return;
        }
        if self.pressed_keys.is_empty() && self.modifier_keys.is_empty() {
            self.pending_custom_deadline = None;
            self.perform_conversion();
        }
    }

    fn application_excluded(&self, app: &str) -> bool {
        if app.is_empty() {
            return false;
        }
        let lowered = pystr::casefold(app);
        self.settings.excluded_applications.iter().any(|entry| {
            let needle = pystr::casefold(entry.trim());
            !needle.is_empty() && lowered.contains(&needle)
        })
    }

    fn is_sensitive_field(&self, app: &str, window: i64) -> bool {
        let Some(reader) = self.sensitive_reader.as_ref() else {
            return false;
        };
        reader.read(app, window).is_some_and(|ctx| ctx.sensitive || ctx.role == FieldRole::Password)
    }

    fn perform_conversion(&mut self) {
        if !self.settings.enabled {
            return;
        }
        let focus = self.backend.focused_window();
        if focus.is_some_and(|info| info.own) {
            return;
        }
        let app = self.backend.active_application();
        if self.application_excluded(&app) {
            return;
        }
        let window = focus.map_or(0, |info| info.window);
        if self.is_sensitive_field(&app, window) {
            return;
        }

        let layout_codes = self.backend.layout_codes();
        if layout_codes.len() < 2 {
            return;
        }

        // Convert active or freshly committed word if present; otherwise convert selected text.
        if !self.strokes.is_empty() {
            let strokes = self.strokes.clone();
            let source_group = self.source_group;
            if let Some(target_group) = self.convert_word(&strokes, None, source_group, layout_codes.len()) {
                self.source_group = target_group;
                self.update_group(target_group, layout_codes);
            }
            return;
        }

        if let Some(committed) = self.last_committed.clone().filter(|_| !self.last_committed_stale) {
            if let Some(target_group) =
                self.convert_word(&committed.strokes, Some(&committed.boundary), committed.source_group, layout_codes.len())
            {
                self.last_committed = Some(CommittedWord {
                    strokes: committed.strokes,
                    boundary: committed.boundary,
                    source_group: target_group,
                });
                self.last_committed_stale = false;
                self.update_group(target_group, layout_codes);
            }
            return;
        }

        self.convert_selection(&app, window, &layout_codes);
    }

    fn convert_word(
        &mut self,
        strokes: &[KeyEvent],
        boundary: Option<&KeyEvent>,
        source_group: i64,
        layout_count: usize,
    ) -> Option<i64> {
        let target_group = pick_next_word_group(strokes, source_group, layout_count)?;
        let injection = Injection {
            strokes,
            target_group: target_group.to::<i32>(),
            boundary,
            source_group: Some(source_group.to::<i32>()),
            late: &[],
            trailing: &[],
            kept_tail: 0,
            erased: None,
            mode: "manual",
        };
        match self.backend.inject_correction(injection) {
            Ok(_) => Some(target_group),
            Err(err) => {
                logsetup::warning(LOGGER, &format!("word conversion failed: {err}"));
                None
            }
        }
    }

    fn convert_selection(&mut self, app: &str, window: i64, layout_codes: &[String]) {
        if !self.backend.supports_selection() {
            return;
        }
        let selected = match self.backend.read_selection(app, window) {
            Ok(selected) => selected,
            Err(SelectionError::Refused(refused)) => {
                logsetup::info(LOGGER, &format!("selection refused: {}", refused.reason.as_str()));
                return;
            }
            Err(SelectionError::Failed(err)) => {
                logsetup::warning(LOGGER, &format!("selection read failed: {err}"));
                return;
            }
        };
        let text = match checked_selection(&selected.text) {
            Ok(text) => text,
            Err(refused) => {
                logsetup::info(LOGGER, &format!("selection refused: {}", refused.reason.as_str()));
                return;
            }
        };
        let current_group = self.backend.current_group().map_or(self.current_group, i64::from);
        let Ok(plan) = plan_selection_layout(text, current_group, layout_codes) else {
            return;
        };
        if !plan.changes(text) {
            return;
        }
        let target_i32 = plan.target_group.map(ks_cast::To::to::<i32>);
        match self.backend.replace_selection(&selected, &plan.replacement, target_i32) {
            Ok(_) => {
                if let Some(target) = plan.target_group {
                    self.update_group(target, layout_codes.to_vec());
                }
            }
            Err(SelectionError::Refused(refused)) => {
                logsetup::info(LOGGER, &format!("selection replace refused: {}", refused.reason.as_str()));
            }
            Err(SelectionError::Failed(err)) => {
                logsetup::warning(LOGGER, &format!("selection replace failed: {err}"));
            }
        }
    }

    fn switch_layout_cyclic(&mut self) {
        let layout_codes = self.backend.layout_codes();
        let current = self.backend.current_group().map_or(self.current_group, i64::from);
        let Some(target) = next_layout_group(current, layout_codes.len()) else {
            return;
        };
        if let Err(err) = self.backend.switch_group(target.to::<i32>()) {
            logsetup::warning(LOGGER, &format!("layout switch failed: {err}"));
            return;
        }
        self.update_group(target, layout_codes);
    }

    fn update_group(&mut self, group: i64, layout_codes: Vec<String>) {
        self.current_group = group;
        self.shared.update(|snap| {
            snap.current_group = group;
            snap.layout_codes = layout_codes;
        });
    }
}

fn text_for_group(strokes: &[KeyEvent], group: i64) -> String {
    let g = group.to::<i32>();
    strokes.iter().map(|s| s.character_for(g)).collect()
}

/// Picks the next layout group in the cycle that changes the word text (skipping identical intermediate layouts
/// such as `ua -> ru` for words without layout-specific letters), falling back to the immediate next group.
fn pick_next_word_group(strokes: &[KeyEvent], source_group: i64, layout_count: usize) -> Option<i64> {
    if layout_count < 2 {
        return None;
    }
    let src_idx = usize::try_from(source_group).ok().filter(|&i| i < layout_count).unwrap_or(0);
    let current_text = text_for_group(strokes, src_idx.to::<i64>());
    let mut fallback: Option<i64> = None;
    for offset in 1..layout_count {
        let candidate = ((src_idx + offset) % layout_count).to::<i64>();
        if fallback.is_none() {
            fallback = Some(candidate);
        }
        if text_for_group(strokes, candidate) != current_text {
            return Some(candidate);
        }
    }
    fallback
}

fn is_modifier_key_name(name: &str) -> bool {
    matches!(
        name,
        "Shift_L" | "Shift_R" | "Control_L" | "Control_R" | "Alt_L" | "Alt_R" | "Super_L" | "Super_R" | "Meta_L" | "Meta_R" | "Caps_Lock" | "ISO_Level3_Shift"
    )
}

fn is_navigation_or_cancel_key(name: &str) -> bool {
    matches!(
        name,
        "Left" | "Right" | "Up" | "Down" | "Home" | "End" | "Page_Up" | "Page_Down" | "Escape" | "Delete" | "Insert"
    )
}

fn is_boundary_key(event: &KeyEvent) -> bool {
    matches!(event.key_name.as_str(), "space" | "Return" | "KP_Enter" | "Tab" | "ISO_Left_Tab")
        || event.character == " "
        || event.character == "\t"
        || event.character == "\r"
        || event.character == "\n"
}

fn is_trackable_character(event: &KeyEvent) -> bool {
    let mut chars = event.character.chars();
    let Some(ch) = chars.next() else {
        return false;
    };
    if chars.next().is_some() {
        return false;
    }
    !ch.is_control() && ch.to::<u32>() <= BASIC_MULTILINGUAL_PLANE_MAX_CODEPOINT
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;
    use ks_backend::{BackendProbe, FocusInfo, KeyFilter, KeyListener, SelectedText};
    use ks_backend::constants::CONTROL_MASK;

    struct FakeBackend {
        layouts: Vec<String>,
        current: Mutex<i32>,
        app: Mutex<String>,
        injections: Mutex<Vec<(Vec<String>, i32)>>,
        selected: Mutex<Option<String>>,
        replaced: Mutex<Vec<(String, Option<i32>)>>,
    }

    impl FakeBackend {
        fn new(layouts: &[&str]) -> Self {
            FakeBackend {
                layouts: layouts.iter().map(|s| (*s).to_owned()).collect(),
                current: Mutex::new(0),
                app: Mutex::new("notes".to_owned()),
                injections: Mutex::new(Vec::new()),
                selected: Mutex::new(None),
                replaced: Mutex::new(Vec::new()),
            }
        }
    }

    impl InputBackend for FakeBackend {
        fn start(&self, _listener: KeyListener) -> Result<(), BackendError> {
            Ok(())
        }
        fn set_key_filter(&self, _predicate: Option<KeyFilter>) {}
        fn hold_input(&self) {}
        fn release_input(&self) -> Result<i32, BackendError> {
            Ok(0)
        }
        fn complete_action(&self, _deliver: bool) -> Result<i32, BackendError> {
            Ok(0)
        }
        fn stop(&self) {}
        fn close(&self) {}
        fn current_group(&self) -> Result<i32, BackendError> {
            Ok(*lock(&self.current))
        }
        fn switch_group(&self, group: i32) -> Result<(), BackendError> {
            *lock(&self.current) = group;
            Ok(())
        }
        fn layout_codes(&self) -> Vec<String> {
            self.layouts.clone()
        }
        fn active_application(&self) -> String {
            lock(&self.app).clone()
        }
        fn focused_window(&self) -> Option<FocusInfo> {
            Some(FocusInfo { window: 1, own: false, isolated_layout: false })
        }
        fn probe(&self) -> BackendProbe {
            BackendProbe::default()
        }
        fn inject_correction(&self, injection: Injection<'_>) -> Result<i32, BackendError> {
            let text: Vec<String> = injection.strokes.iter().map(|s| s.character_for(injection.target_group).to_owned()).collect();
            lock(&self.injections).push((text, injection.target_group));
            *lock(&self.current) = injection.target_group;
            Ok(injection.strokes.len().to::<i32>())
        }
        fn supports_selection(&self) -> bool {
            true
        }
        fn read_selection(&self, _app: &str, _window: i64) -> Result<SelectedText, SelectionError> {
            match lock(&self.selected).clone() {
                Some(text) => Ok(SelectedText { text, source: "test".to_owned() }),
                None => Err(SelectionError::Refused(ks_backend::SelectionRefused::new(ks_backend::RefusalReason::NoSelection))),
            }
        }
        fn replace_selection(&self, _selected: &SelectedText, replacement: &str, final_group: Option<i32>) -> Result<bool, SelectionError> {
            lock(&self.replaced).push((replacement.to_owned(), final_group));
            *lock(&self.selected) = Some(replacement.to_owned());
            if let Some(group) = final_group {
                *lock(&self.current) = group;
            }
            Ok(true)
        }
    }

    fn key(name: &str, ch: &str, chars: [&str; 3], group: i32, pressed: bool, keycode: u32) -> KeyEvent {
        KeyEvent {
            pressed,
            keycode,
            key_name: name.to_owned(),
            character: ch.to_owned(),
            characters: chars.iter().map(|s| (*s).to_owned()).collect(),
            group,
            ..KeyEvent::default()
        }
    }

    fn tap_shift(core: &mut EngineCore, t: f64) {
        core.clock_override = Some(t);
        core.handle_key(KeyEvent { pressed: true, keycode: 50, key_name: "Shift_L".to_owned(), ..KeyEvent::default() });
        core.clock_override = Some(t + 0.05);
        core.handle_key(KeyEvent { pressed: false, keycode: 50, key_name: "Shift_L".to_owned(), ..KeyEvent::default() });
    }

    #[test]
    fn double_shift_cycles_word_across_en_ua_ru_and_single_shift_does_nothing() {
        let backend = Arc::new(FakeBackend::new(&["us", "ua", "ru"]));
        let shared = Arc::new(SharedState::new(true, backend.layout_codes()));
        let mut core = EngineCore::new(SettingsData::default(), backend.clone(), None, shared);

        // Type "s" (US='s', UA='і', RU='ы')
        core.clock_override = Some(1.0);
        core.handle_key(key("s", "s", ["s", "і", "ы"], 0, true, 1));
        core.handle_key(key("s", "s", ["s", "і", "ы"], 0, false, 1));

        // Single Shift does nothing
        tap_shift(&mut core, 1.2);
        assert!(lock(&backend.injections).is_empty());
        assert_eq!(*lock(&backend.current), 0);

        // Wait past double-tap window, then double Shift -> converts US -> UA
        tap_shift(&mut core, 2.0);
        tap_shift(&mut core, 2.2);
        assert_eq!(lock(&backend.injections).last().unwrap(), &(vec!["і".to_owned()], 1));

        // Double Shift again -> converts UA -> RU
        tap_shift(&mut core, 3.0);
        tap_shift(&mut core, 3.2);
        assert_eq!(lock(&backend.injections).last().unwrap(), &(vec!["ы".to_owned()], 2));

        // Double Shift again -> converts RU -> US
        tap_shift(&mut core, 4.0);
        tap_shift(&mut core, 4.2);
        assert_eq!(lock(&backend.injections).last().unwrap(), &(vec!["s".to_owned()], 0));
    }

    #[test]
    fn double_shift_converts_selected_text_cyclically() {
        let backend = Arc::new(FakeBackend::new(&["us", "ua", "ru"]));
        *lock(&backend.selected) = Some("ghbdsn".to_owned());
        let shared = Arc::new(SharedState::new(true, backend.layout_codes()));
        let mut core = EngineCore::new(SettingsData::default(), backend.clone(), None, shared);

        tap_shift(&mut core, 1.0);
        tap_shift(&mut core, 1.15);
        assert_eq!(lock(&backend.replaced).last().unwrap(), &("привіт".to_owned(), Some(1)));

        tap_shift(&mut core, 2.0);
        tap_shift(&mut core, 2.15);
        assert_eq!(lock(&backend.replaced).last().unwrap(), &("привыт".to_owned(), Some(2)));

        tap_shift(&mut core, 3.0);
        tap_shift(&mut core, 3.15);
        assert_eq!(lock(&backend.replaced).last().unwrap(), &("ghbdsn".to_owned(), Some(0)));
    }

    #[test]
    fn respects_excluded_applications_and_ctrl_shift_chord() {
        let backend = Arc::new(FakeBackend::new(&["us", "ua", "ru"]));
        *lock(&backend.app) = "1Password".to_owned();
        let shared = Arc::new(SharedState::new(true, backend.layout_codes()));
        let mut core = EngineCore::new(SettingsData::default(), backend.clone(), None, shared);

        core.clock_override = Some(1.0);
        core.handle_key(key("s", "s", ["s", "і", "ы"], 0, true, 1));
        core.handle_key(key("s", "s", ["s", "і", "ы"], 0, false, 1));
        tap_shift(&mut core, 1.2);
        tap_shift(&mut core, 1.35);
        assert!(lock(&backend.injections).is_empty(), "excluded app must not convert");

        // Switch to non-excluded app, press Ctrl+Shift twice -> must NOT trigger
        *lock(&backend.app) = "notes".to_owned();
        for t in [2.0, 2.2] {
            core.clock_override = Some(t);
            core.handle_key(KeyEvent { pressed: true, keycode: 50, key_name: "Shift_L".to_owned(), state: CONTROL_MASK, ..KeyEvent::default() });
            core.clock_override = Some(t + 0.05);
            core.handle_key(KeyEvent { pressed: false, keycode: 50, key_name: "Shift_L".to_owned(), state: CONTROL_MASK, ..KeyEvent::default() });
        }
        assert!(lock(&backend.injections).is_empty(), "Ctrl+Shift must not trigger double-Shift");
    }
}
