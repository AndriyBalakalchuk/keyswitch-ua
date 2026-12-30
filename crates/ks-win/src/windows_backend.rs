//! Windows keyboard backend built around a small, testable native API.
//!
//! A private `_name` of the Python is `name` here, and methods live on the shared `Inner` that the hook thread also
//! holds. `switch_group_inner` and `inject_correction_inner` keep their underscore, because `switch_group` and `inject_correction`
//! exist beside them.
//!
//! Two threads run this code, and the Python's interpreter lock is gone, so each field says how it is shared:
//!
//! * The hook thread runs `handle_native` for every key of the system, and every key waits for its answer. It takes only
//!   small mutexes that are held for field copies, reads atomics, and makes short calls that read system state. It
//!   never sends input: `SendInput` makes the system call the hook, which would then wait for itself.
//! * The engine's worker types corrections. It holds `inject_lock` across `SendInput` and across its waits for a layout,
//!   and the hook never takes that lock. `hold` is taken by both, and never across `SendInput` or a wait.
//!
//! Whatever types keys holds `inject_lock`: a correction, a withheld Enter, the held keys typed again. A second thread
//! types too, the job the hook starts to give the keyboard back (`run_release_job`), and the lock keeps the keys of the
//! two together and in order; the engine begins its holds under it as well, so that the job never ends a hold the
//! engine has just begun. `stop` types without it, as it always did: it runs on the window's thread, which must not
//! stand still for as long as a worker holds the lock, through its waits for a layout and for a window to come to the
//! front. So do the mask key (`send_mask`) and the copy keys of a selection hotkey (`copied_selection`), which are no
//! part of any text.
//!
//! A panic cannot unwind into the system's call of the hook, so `call_listener` stops one there and lets the key pass.
//! Nothing on that path indexes or unwraps all the same: what the Python's callback would have raised lets the key pass.

use ks_cast::To as _;
use std::cell::Cell;
use std::collections::{BTreeSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread::{self, ThreadId};
use std::time::{Duration, Instant};

use ks_backend::constants::{
    ALT_MASK, COMPLETED_ACTION_EVENT_COUNT, CONTROL_MASK, LOCK_MASK, POINTER_EVENT_GROUP, SHIFT_MASK,
    SUPER_MASK, UNICODE_PACKET_KEY_NAME,
};
use ks_backend::selected_text::SOURCE_CLIPBOARD;
use ks_backend::{
    BackendError, BackendProbe, FocusInfo, HookGap, InputBackend, InputDelay, InputDelayReport, Injection, KeyDisposition,
    KeyEvent, KeyFilter, KeyListener, RefusalReason, ScreenAnchor, SelectedText, SelectionError, SelectionRefused,
};
use ks_config::config::SettingsStore;
use ks_config::constants::DEFAULT_REMOTE_KEY_INTERVAL_MS;
use ks_config::selection_commands::caret_steps;
use ks_text::pystr;
use ks_text::russian_text::{SECONDS, quantity};

use crate::constants::{
    SHORTCUT_KEY_UP_POLL_SECONDS, SHORTCUT_KEY_UP_WAIT_SECONDS,
    ALT_KEYS, CF_UNICODETEXT, CHROMIUM_WINDOW_CLASS, CLIPBOARD_SNAPSHOT_MAX_BYTES, CONSOLE_WINDOW_CLASSES, CONTROL_KEYS, DWORD_MASK,
    ENGINE_HOLD_MAX_MS, HELD_KEY_RETRY_POLL_SECONDS, HELD_KEY_RETRY_SECONDS, HOOK_SILENCE_MS, KEY_IN_FLIGHT_POLL_SECONDS, KEY_IN_FLIGHT_WAIT_SECONDS,
    KEYBOARD_LISTENER_START_TIMEOUT_SECONDS, KEYBOARD_LISTENER_STOP_TIMEOUT_SECONDS, LANG_ENGLISH, LANG_RUSSIAN, LANG_UKRAINIAN,
    LAYOUT_SWITCH_FAST_POLL_SECONDS, LAYOUT_SWITCH_FAST_POLL_WINDOW_SECONDS, LAYOUT_SWITCH_POLL_SECONDS, LOWORD_MASK, MILLISECONDS_PER_SECOND, MODIFIER_KEYS, MODIFIER_RECHECK_GAP_MS, REMOTE_INPUT_APPLICATIONS,
    REMOTE_KEY_INTERVAL_MAX_MS, TRANSLATIONS_KEPT_MAX,
    KEYPAD_SLASH_KEY_NAME, KEYS_TYPED_BY_VIRTUAL_KEY, PRIMARY_LANGID_MASK, SCAN_CODE_LEFT_SHIFT, SCAN_CODE_RIGHT_SHIFT, SELECTION_ACCESSIBILITY_POLL_SECONDS, SELECTION_ACCESSIBILITY_WAIT_SECONDS, SELECTION_CLIPBOARD_POLL_SECONDS, SELECTION_CLIPBOARD_TIMEOUT_SECONDS,
    SELECTION_COMMAND_MAX_CHARACTERS, SELECTION_PASTE_CONFIRM_SECONDS, SHELL_TRAY_WINDOW_CLASSES, SHIFT_KEYS, SLOW_INPUT_FIELD_CLASSES, SUPER_KEYS,
    UNOWNED_HOLD_MAX_MS, UNSEEN_INPUT_MIN_TIMES, VK_0, VK_9, VK_A, VK_BACK, VK_CAPITAL, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_F24,
    VK_HOME, VK_INSERT, VK_LAST, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_MENU_MASK, VK_NEXT, VK_OEM_1,
    VK_OEM_2, VK_OEM_3, VK_OEM_4, VK_OEM_5, VK_OEM_6, VK_OEM_7, VK_OEM_COMMA, VK_OEM_MINUS, VK_OEM_PERIOD, VK_OEM_PLUS,
    VK_PACKET, VK_PAUSE, VK_PRIOR, VK_RCONTROL, VK_RETURN, VK_RIGHT, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SCROLL, VK_SHIFT,
    VK_SPACE, VK_TAB, VK_UP, VK_V, VK_Z, WINDOWS_LAYOUT_SETTLE_SECONDS, WINDOWS_LAYOUT_SWITCH_TIMEOUT_SECONDS, WINDOWS_TYPED_EVENT_SETTLE_SECONDS,
    WINDOWS_TYPED_SETTLE_MAX_SECONDS, VK_KEY_SCAN_SHIFT, VK_KEY_SCAN_UNSHIFTED,
    WITHHELD_ACTION_MAX_MS, WORK_WINDOW_RETURN_TIMEOUT_SECONDS,
};
use crate::log;

const LOGGER: &str = "keyswitch.windows_backend";

/// The Python's `WindowsBackendError` and `WindowsLayoutSwitchUnconfirmed` are the two variants of `BackendError`.
pub type WindowsBackendError = BackendError;

fn failed(message: impl Into<String>) -> WindowsBackendError {
    BackendError::Failed(message.into())
}

fn refused(reason: RefusalReason) -> SelectionError {
    SelectionRefused::new(reason).into()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeKeyEvent {
    pub pressed: bool,
    pub virtual_key: u32,
    pub scan_code: u32,
    pub extended: bool,
    pub injected: bool,
    pub timestamp: i64,
    pub replayed: bool,
    /// Injected by another program; `injected` means `KeySwitch`'s own keys only.
    pub foreign: bool,
    /// A turn of the mouse wheel the mouse hook saw, no key.
    pub wheel: bool,
}

impl NativeKeyEvent {
    #[must_use]
    pub const fn new(pressed: bool, virtual_key: u32, scan_code: u32, extended: bool, injected: bool, timestamp: i64) -> Self {
        NativeKeyEvent { pressed, virtual_key, scan_code, extended, injected, timestamp, replayed: false, foreign: false, wheel: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeInput {
    pub pressed: bool,
    pub virtual_key: u32,
    pub scan_code: u32,
    pub extended: bool,
    pub synthetic: bool,
    pub replayed: bool,
    /// `scan_code` is a Unicode character (`KEYEVENTF_UNICODE`), not a key position.
    pub unicode: bool,
    /// A replay of a key another program injected.
    pub foreign: bool,
    /// The key is named by `virtual_key`, and `scan_code` only goes along with it (`KEYS_TYPED_BY_VIRTUAL_KEY`).
    pub by_virtual_key: bool,
}

impl NativeInput {
    #[must_use]
    pub const fn new(pressed: bool) -> Self {
        NativeInput {
            pressed,
            virtual_key: 0,
            scan_code: 0,
            extended: false,
            synthetic: true,
            replayed: false,
            unicode: false,
            foreign: false,
            by_virtual_key: false,
        }
    }

    #[must_use]
    pub const fn key(pressed: bool, virtual_key: u32) -> Self {
        NativeInput { virtual_key, ..NativeInput::new(pressed) }
    }

    #[must_use]
    pub const fn extended_key(pressed: bool, virtual_key: u32) -> Self {
        NativeInput { virtual_key, extended: true, ..NativeInput::new(pressed) }
    }

    #[must_use]
    pub const fn scan(pressed: bool, scan_code: u32) -> Self {
        NativeInput { scan_code, ..NativeInput::new(pressed) }
    }
}

/// Answers on the hook's thread whether the window must not get the key.
pub type HookListener = Arc<dyn Fn(NativeKeyEvent) -> bool + Send + Sync>;
/// Called on the hook's thread once the hooks are in place.
pub type HookReady = Box<dyn FnOnce() + Send>;

pub trait WindowsAPI: Send + Sync {
    fn loaded_layouts(&self) -> Result<Vec<i64>, WindowsBackendError>;
    fn foreground_layout(&self) -> i64;
    /// `foreground_layout`, `window` being the window in front `foreground_window` has just named: the hook asks for that
    /// window once a key and uses it for the layout too.
    fn foreground_layout_of(&self, window: i64) -> i64 {
        let _ = window;
        self.foreground_layout()
    }
    /// The layout of `window`, in front or not: the one of the thread its keys go to.
    fn window_layout(&self, window: i64) -> i64;
    fn request_layout(&self, layout: i64) -> bool;
    fn translate_key(&self, virtual_key: u32, scan_code: u32, state: u32, layout: i64) -> String;
    /// `VkKeyScanExW` and `MapVirtualKeyExW`: the key of `layout` that types `character`, as its virtual key, its scan code
    /// and the shift state of `VkKeyScanExW`'s high byte; None where the layout has no such key or the key no scan code.
    fn key_for_character(&self, character: char, layout: i64) -> Option<(u32, u32, u32)>;
    /// `SendInput`: how many events it took. Never called on the hook's thread.
    fn send_inputs(&self, inputs: &[NativeInput]) -> Result<usize, WindowsBackendError>;
    fn active_application(&self) -> String;
    fn foreground_window(&self) -> i64;
    fn focused_control(&self) -> i64;
    fn window_process_id(&self, window: i64) -> i64;
    fn current_process_id(&self) -> i64;
    fn input_anchor(&self) -> Option<ScreenAnchor>;
    fn activate_window(&self, window: i64) -> bool;
    fn keep_window_inactive(&self, window: i64) -> bool;
    fn caps_lock_enabled(&self) -> bool;
    /// `GetAsyncKeyState`: whether the key is down on the keyboard right now.
    fn key_down(&self, virtual_key: u32) -> bool;
    /// `GetAsyncKeyState`: whether the system has Ctrl, Alt or Win down right now, whatever the hook has seen.
    fn shortcut_key_down(&self) -> bool;
    /// `GetTickCount`: milliseconds since boot, the clock of a hook's key time.
    fn tick_count(&self) -> i64;
    /// `GetLastInputInfo`: the time of the newest key or pointer event of the session, on the clock of `tick_count`.
    fn last_input_time(&self) -> Result<i64, WindowsBackendError>;
    /// The times of the recent key and pointer events the hooks got, newest last, and of the hooks' start.
    fn hook_input_times(&self) -> Vec<i64>;
    /// Runs the hooks on this thread until `stop_keyboard_hook`.
    fn run_keyboard_hook(&self, listener: HookListener, ready: HookReady) -> Result<(), WindowsBackendError>;
    fn stop_keyboard_hook(&self);
    /// The clipboard calls, where this Windows has them (Python: `isinstance(api, WindowsSelectionAPI)`).
    fn selection_api(&self) -> Option<&dyn WindowsSelectionAPI>;
}

fn named_key(virtual_key: u32) -> Option<&'static str> {
    Some(match virtual_key {
        VK_BACK => "BackSpace",
        VK_TAB => "Tab",
        VK_RETURN => "Return",
        VK_SHIFT => "Shift_L",
        VK_CONTROL => "Control_L",
        VK_MENU => "Alt_L",
        VK_PAUSE => "Pause",
        VK_SCROLL => "Scroll_Lock",
        VK_CAPITAL => "Caps_Lock",
        VK_ESCAPE => "Escape",
        VK_SPACE => "space",
        VK_PRIOR => "Page_Up",
        VK_NEXT => "Page_Down",
        VK_END => "End",
        VK_HOME => "Home",
        VK_LEFT => "Left",
        VK_UP => "Up",
        VK_RIGHT => "Right",
        VK_DOWN => "Down",
        VK_INSERT => "Insert",
        VK_DELETE => "Delete",
        VK_LWIN => "Super_L",
        VK_RWIN => "Super_R",
        VK_LSHIFT => "Shift_L",
        VK_RSHIFT => "Shift_R",
        VK_LCONTROL => "Control_L",
        VK_RCONTROL => "Control_R",
        VK_LMENU => "Alt_L",
        VK_RMENU => "Alt_R",
        VK_OEM_1 => "semicolon",
        VK_OEM_PLUS => "equal",
        VK_OEM_COMMA => "comma",
        VK_OEM_MINUS => "minus",
        VK_OEM_PERIOD => "period",
        VK_OEM_2 => "slash",
        VK_OEM_3 => "grave",
        VK_OEM_4 => "bracketleft",
        VK_OEM_5 => "backslash",
        VK_OEM_6 => "bracketright",
        VK_OEM_7 => "apostrophe",
        VK_PACKET => UNICODE_PACKET_KEY_NAME,
        _ => return None,
    })
}

/// The clipboard as a selection hotkey found it: each format and its bytes, in the order they were offered.
///
/// `complete` is false when something on it cannot be kept as bytes and put back (a metafile, a private handle, a format
/// that would not render) or it holds more than the hotkeys keep: such a clipboard is not borrowed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardContents {
    pub formats: Vec<(u32, Vec<u8>)>,
    pub complete: bool,
}

/// What the selection hotkeys need of Windows besides typing: the window class and the clipboard.
///
/// Each clipboard call opens the clipboard once and closes it again; None (false for the write) says another program
/// has it open, and the backend asks again until its deadline.
pub trait WindowsSelectionAPI {
    fn window_class(&self, window: i64) -> String;
    /// Whether the thread of `window` shows a text caret: `GetGUIThreadInfo`'s hwndCaret, with a rcCaret that is not empty.
    fn text_caret(&self, window: i64) -> bool;
    fn clipboard_sequence(&self) -> i64;
    fn read_clipboard(&self, limit_bytes: usize) -> Option<ClipboardContents>;
    fn clipboard_text(&self, limit_characters: usize) -> Option<String>;
    fn write_clipboard(&self, contents: &ClipboardContents) -> Result<bool, WindowsBackendError>;
}

/// UI Automation as the selection hotkeys ask it (`windows_context::WindowsFieldReader`).
pub trait SelectionReader: Send {
    /// The selected text, None where UI Automation cannot say, or why the selection is not one to type over.
    fn read_selection(&self, window: i64) -> Result<Option<SelectedText>, SelectionError>;
    /// Whether the focused element of `window` is an edit field, which may still have no text pattern.
    fn focused_editable(&self, window: i64) -> Result<bool, SelectionError>;
}

pub type SelectionReaderFactory = Box<dyn Fn() -> Result<Box<dyn SelectionReader>, WindowsBackendError> + Send + Sync>;
/// Runs a short job off the hook's thread.
pub type JobStarter = Box<dyn Fn(Box<dyn FnOnce() + Send>) -> Result<(), WindowsBackendError> + Send + Sync>;

/// UI Automation, built on the engine worker that asks it (COM objects belong to their thread).
#[cfg(windows)]
#[cfg_attr(coverage_nightly, coverage(off))] // Only the native reader, checked on Windows by the live test.
fn uia_selection_reader() -> Result<Box<dyn SelectionReader>, WindowsBackendError> {
    match crate::windows_context::WindowsFieldReader::new() {
        Ok(reader) => Ok(Box::new(reader)),
        Err(failure) => Err(failed(failure.failure_name)),
    }
}

#[cfg(not(windows))]
fn uia_selection_reader() -> Result<Box<dyn SelectionReader>, WindowsBackendError> {
    Err(failed("UI Automation есть только в Windows"))
}

/// The clocks of the module: `time.monotonic`, `time.perf_counter` and `time.sleep`.
pub trait Clock: Send + Sync {
    fn monotonic(&self) -> f64;
    fn perf_counter(&self) -> f64;
    fn sleep(&self, seconds: f64);
}

pub struct SystemClock {
    started: Instant,
}

impl SystemClock {
    #[must_use]
    pub fn new() -> Self {
        SystemClock { started: Instant::now() }
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn monotonic(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    fn perf_counter(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    fn sleep(&self, seconds: f64) {
        thread::sleep(Duration::from_secs_f64(seconds));
    }
}

#[must_use]
pub fn primary_language(layout: i64) -> i64 {
    (layout & LOWORD_MASK) & PRIMARY_LANGID_MASK
}

/// Select all supported keyboard layouts (`us`, `ua`, `ru`) installed in Windows, preserving system order.
/// Requires at least two distinct supported layouts.
pub fn select_layouts(layouts: &[i64]) -> Result<Vec<(String, i64)>, WindowsBackendError> {
    let mut selected: Vec<(String, i64)> = Vec::new();
    for &layout in layouts {
        let code = match primary_language(layout) {
            LANG_ENGLISH => "us",
            LANG_UKRAINIAN => "ua",
            LANG_RUSSIAN => "ru",
            _ => continue,
        };
        if !selected.iter().any(|(existing, _)| existing == code) {
            selected.push((code.to_owned(), layout));
        }
    }
    if selected.len() < 2 {
        return Err(failed("У Windows мають бути встановлені принаймні дві підтримувані розкладки (EN, UA, RU)"));
    }
    Ok(selected)
}

pub fn key_name(virtual_key: u32) -> String {
    if let Some(name) = named_key(virtual_key) {
        return name.to_owned();
    }
    if (VK_0..=VK_9).contains(&virtual_key) || (VK_A..=VK_Z).contains(&virtual_key) {
        // The digits and capital letters of ASCII: the casefold of each is its lower case.
        return char::from_u32(virtual_key).map_or_else(String::new, |key| key.to_ascii_lowercase().to_string());
    }
    if (VK_F1..=VK_F24).contains(&virtual_key) {
        return format!("F{}", virtual_key - VK_F1 + 1);
    }
    format!("VK_{virtual_key:02X}")
}

/// Whether the keyboard has a key of this name: `name` is casefolded, as a hotkey of the settings holds it
/// (`Hotkey::problem`).
#[must_use]
pub fn key_name_exists(name: &str) -> bool {
    (0..=VK_LAST).any(|virtual_key| pystr::casefold(&key_name(virtual_key)) == name)
}

/// Whether `application`, the process name of a window as `active_application` gives it, is a client that sends the keys
/// typed into it on to another computer (`REMOTE_INPUT_APPLICATIONS`): its casefolded name contains one of the list, as
/// the name of a program the user excluded is matched.
#[must_use]
pub fn remote_input_application(application: &str) -> bool {
    let name = pystr::casefold(application);
    REMOTE_INPUT_APPLICATIONS.iter().any(|client| name.contains(client))
}

/// The events that type `character` as itself (`KEYEVENTF_UNICODE`), KeySwitch's own; None unless it is one UTF-16 unit,
/// which one event carries.
fn character_inputs(character: &str) -> Option<Vec<NativeInput>> {
    let mut units = character.encode_utf16();
    let (Some(unit), None) = (units.next(), units.next()) else {
        return None;
    };
    Some([true, false].map(|pressed| NativeInput { scan_code: u32::from(unit), unicode: true, ..NativeInput::new(pressed) }).to_vec())
}

/// A thread the system refused.
fn spawn_failed(error: std::io::Error) -> WindowsBackendError {
    failed(error.to_string())
}

/// A key time after another on the 32-bit tick clock, which wraps after 49.7 days.
fn later(time: i64, than: i64) -> bool {
    let distance = (time - than) & DWORD_MASK;
    0 < distance && distance <= DWORD_MASK >> 1
}

fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn valid_group(group: i32, count: usize) -> bool {
    usize::try_from(group).is_ok_and(|idx| idx < count)
}

/// A value the engine's thread sets now and then and the hook's thread copies at each key. The mutex is held only for
/// the copy of the handle; what the old value owned is released after it, so the hook never waits for that.
struct Slot<T>(Mutex<Option<T>>);

impl<T: Clone> Slot<T> {
    const fn new() -> Self {
        Slot(Mutex::new(None))
    }

    fn get(&self) -> Option<T> {
        lock(&self.0).clone()
    }

    fn set(&self, value: Option<T>) {
        let previous = std::mem::replace(&mut *lock(&self.0), value);
        drop(previous);
    }
}

/// A set of keys. Few are ever down together, so a short list is enough and, once it has grown, allocates no more.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct KeySet(Vec<u32>);

impl KeySet {
    fn contains(&self, key: u32) -> bool {
        self.0.contains(&key)
    }

    fn insert(&mut self, key: u32) {
        if !self.contains(key) {
            self.0.push(key);
        }
    }

    fn remove(&mut self, key: u32) -> bool {
        match self.0.iter().position(|&item| item == key) {
            Some(index) => {
                self.0.swap_remove(index);
                true
            }
            None => false,
        }
    }

    fn clear(&mut self) {
        self.0.clear();
    }

    fn intersects(&self, keys: &[u32]) -> bool {
        self.0.iter().any(|key| keys.contains(key))
    }
}

/// What only the hook's thread touches. The mutex exists because `handle_native` takes `&self`; nothing else ever holds
/// it, and it is never held across the filter, the listener or another lock's owner.
/// The characters of a key in a layout, by virtual key, scan code, modifiers and layout (`Inner::translated`).
type Translations = std::collections::HashMap<(u32, u32, u32, i64), String>;

#[derive(Default)]
struct HookState {
    pressed: KeySet,
    consumed_keys: KeySet,
    /// Key time and window in front at the last key typed on this keyboard.
    last_typed: (i64, i64),
}

/// While a correction is being injected the user's own keys are kept back here and typed again afterwards, so they can
/// neither land between the backspaces and the replacement nor be lost. Both threads take this mutex; it is held for
/// field copies and for the short calls of `hold_input` that read the focus, never across `SendInput` or a wait.
#[derive(Default)]
struct HoldState {
    holding: bool,
    /// When this hold began, on the clock of `tick_count` (`Inner::abandoned`).
    holding_since: i64,
    held: VecDeque<NativeKeyEvent>,
    /// The keys whose key-down this hold has kept back and whose key-up it has not: while one is typed again it is out
    /// of `held` and not yet in the hook's books of keys down.
    held_down: KeySet,
    hold_pointer_epoch: u64,
    hold_window: i64,
    deferred_action: Option<NativeKeyEvent>,
    /// When `deferred_action` was withheld, on the clock of `tick_count`.
    deferred_at: i64,
    action_prior_keys: KeySet,
    /// When the engine began this hold for a correction it has not let go of since, on the clock of `tick_count`; None
    /// for a hold the hook began (`Inner::engine_holds`).
    engine_hold_at: Option<i64>,
}

impl HoldState {
    /// Keeps a key of the user's back, to be typed again in its turn.
    fn keep(&mut self, event: NativeKeyEvent) {
        if event.pressed {
            self.held_down.insert(event.virtual_key);
        } else {
            self.held_down.remove(event.virtual_key);
        }
        self.held.push_back(event);
    }

    /// The hold is over: keys go to the window as they come.
    fn let_go(&mut self) {
        self.holding = false;
        self.held_down.clear();
        self.engine_hold_at = None;
    }
}

thread_local! {
    /// How many of the keys in flight (`Inner::keys_in_flight`) this thread is answering itself: more than none on the
    /// hook's thread, in the middle of an answer. That thread must never wait, least of all for the key it is answering,
    /// and `hold_input` looks here to know it.
    static ANSWERING: Cell<usize> = const { Cell::new(0) };
}

/// A key or a pointer press of the user's that the hook is answering: from before the hook looks at `holding` until the
/// engine's queue has it. `hold_input` waits for these (see there).
struct KeyInFlight<'a>(&'a AtomicUsize);

impl<'a> KeyInFlight<'a> {
    fn raise(count: &'a AtomicUsize) -> Self {
        count.fetch_add(1, Ordering::AcqRel);
        ANSWERING.set(ANSWERING.get() + 1);
        KeyInFlight(count)
    }
}

impl Drop for KeyInFlight<'_> {
    fn drop(&mut self) {
        ANSWERING.set(ANSWERING.get() - 1);
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

/// The job that gives the keyboard back (`Inner::run_release_job`), from the moment it is asked for. Dropped, it says
/// that no such job is under way any more: when it has done its work, when it could not be started, and when it failed
/// half-way. Left set by a job that failed, `release_job` kept every later job from starting, and the next Enter the
/// engine did not answer held the keyboard until the program was started again.
struct ReleaseJob(Arc<Inner>);

impl ReleaseJob {
    fn run(self) {
        self.0.run_release_job();
    }
}

impl Drop for ReleaseJob {
    fn drop(&mut self) {
        self.0.release_job.store(false, Ordering::Release);
    }
}

/// An input time the hooks have not got yet, the input times seen since it with no hook event between, and the last one
/// reported as passed them (`take_unseen_input`). Only the engine's thread asks.
#[derive(Default)]
struct UnseenState {
    unseen_input: Option<i64>,
    unseen_times: BTreeSet<i64>,
    unseen_reported: Option<i64>,
}

struct HookThread {
    id: ThreadId,
    /// Disconnects when the thread ends: `thread.join(timeout=...)`, which std's handle does not offer.
    finished: mpsc::Receiver<()>,
}

/// What the backend needs apart from the API; tests replace these.
pub struct BackendParts {
    pub clock: Arc<dyn Clock>,
    pub start_job: JobStarter,
    pub selection_reader_factory: SelectionReaderFactory,
    pub listener_start_timeout_seconds: f64,
}

impl Default for BackendParts {
    fn default() -> Self {
        BackendParts {
            clock: Arc::new(SystemClock::new()),
            start_job: Box::new(|job| {
                thread::Builder::new().spawn(job).map(drop).map_err(|error| failed(error.to_string()))
            }),
            selection_reader_factory: Box::new(uia_selection_reader),
            listener_start_timeout_seconds: KEYBOARD_LISTENER_START_TIMEOUT_SECONDS,
        }
    }
}

struct Inner {
    api: Arc<dyn WindowsAPI>,
    clock: Arc<dyn Clock>,
    /// Asked before the hook starts, so the hook's thread only ever reads the value.
    layouts: OnceLock<Vec<(String, i64)>>,
    listener: Slot<KeyListener>,
    key_filter: Slot<KeyFilter>,
    thread: Mutex<Option<HookThread>>,
    /// Atomic: set on the hook's thread, read on any.
    running: AtomicBool,
    start_error: Mutex<Option<WindowsBackendError>>,
    listener_start_timeout_seconds: f64,
    hook: Mutex<HookState>,
    /// Atomic: the hook's thread toggles it and the engine's thread reads it while it types.
    caps_lock: AtomicBool,
    /// Runs a short job off the hook's thread (`mask_menu)`: `SendInput` there would wait for the hook it is in.
    start_job: JobStarter,
    /// Atomic: the hook's thread counts pointer presses, the engine's thread compares the count.
    pointer_epoch: AtomicU64,
    /// The moment by which the window is taken to have read the keys this program typed last (`send_exact`), as the bits
    /// of a monotonic time: a layout is asked of the window only after it (`switch_group_inner`).
    typed_until: AtomicU64,
    hold: Mutex<HoldState>,
    /// Atomic: how many keys of the user's the hook is answering right now (`KeyInFlight`). The hook's thread counts, the
    /// engine's thread waits for none as it begins a hold.
    keys_in_flight: AtomicUsize,
    /// Atomic: the job that gives the keyboard back is asked for and has not ended (`start_release_job`). The hook's
    /// thread sets it, the end of the job clears it (`ReleaseJob`).
    release_job: AtomicBool,
    /// Held across `SendInput` and layout waits by whichever thread types, the engine's or that job's, and by the engine
    /// as it begins a hold. The hook's thread never takes it.
    inject_lock: Mutex<()>,
    input_delay: InputDelay,
    unseen: Mutex<UnseenState>,
    /// What `translate_key` answered for a key, modifiers and layout: the same arguments give the same characters (the
    /// translation keeps the keyboard state as it is), and every key the hook answers is translated twice. The hook's
    /// thread only.
    translations: Mutex<Translations>,
    /// UI Automation for the selection hotkeys, made on first use by the factory (`read_selection`). Engine's thread only.
    selection_reader: Mutex<Option<Box<dyn SelectionReader>>>,
    selection_reader_factory: SelectionReaderFactory,
    /// Atomic: the last window in front the user worked in (`note_work_window`), 0 before one. The hook's thread notes it
    /// at a pointer press, the engine's thread as it follows the focus, and the engine's thread reads it.
    work_window: AtomicI64,
    /// Atomic: the next layout switch was chosen in the tray menu (`aim_next_switch_at_work_window`). The window's thread
    /// sets it, the engine's thread takes it.
    menu_switch: AtomicBool,
    /// The settings the typing reads (`typing_pace`), set once the program has them (`WindowsBackend::use_settings`).
    settings: Slot<Arc<SettingsStore>>,
    /// Atomic: the last correction was typed key by key (`typing_pace`). The engine's thread sets it and reads it back.
    typed_key_by_key: AtomicBool,
}

/// Observe global Win32 keyboard events and inject physical corrections.
pub struct WindowsBackend {
    inner: Arc<Inner>,
}

impl WindowsBackend {
    /// The backend over `api`, or over the real Windows for None.
    pub fn new(api: Option<Arc<dyn WindowsAPI>>) -> Result<Self, WindowsBackendError> {
        match api {
            Some(api) => Ok(Self::with_api(api)),
            None => Self::native_api().map(Self::with_api),
        }
    }

    #[cfg(windows)]
    #[cfg_attr(windows, expect(clippy::unnecessary_wraps, reason = "other systems answer with the error"))]
    fn native_api() -> Result<Arc<dyn WindowsAPI>, WindowsBackendError> {
        Ok(Arc::new(crate::windows_native::NativeWindowsAPI::new()))
    }

    #[cfg(not(windows))]
    fn native_api() -> Result<Arc<dyn WindowsAPI>, WindowsBackendError> {
        Err(failed("Win32 backend доступен только в Windows"))
    }

    pub fn with_api(api: Arc<dyn WindowsAPI>) -> Self {
        Self::with_parts(api, BackendParts::default())
    }

    pub fn with_parts(api: Arc<dyn WindowsAPI>, parts: BackendParts) -> Self {
        WindowsBackend {
            inner: Arc::new(Inner {
                api,
                clock: parts.clock,
                layouts: OnceLock::new(),
                listener: Slot::new(),
                key_filter: Slot::new(),
                thread: Mutex::new(None),
                running: AtomicBool::new(false),
                start_error: Mutex::new(None),
                listener_start_timeout_seconds: parts.listener_start_timeout_seconds,
                hook: Mutex::new(HookState::default()),
                caps_lock: AtomicBool::new(false),
                start_job: parts.start_job,
                pointer_epoch: AtomicU64::new(0),
                typed_until: AtomicU64::new(0f64.to_bits()),
                hold: Mutex::new(HoldState::default()),
                keys_in_flight: AtomicUsize::new(0),
                release_job: AtomicBool::new(false),
                inject_lock: Mutex::new(()),
                input_delay: InputDelay::new(),
                unseen: Mutex::new(UnseenState::default()),
                selection_reader: Mutex::new(None),
                selection_reader_factory: parts.selection_reader_factory,
                translations: Mutex::new(Translations::new()),
                work_window: AtomicI64::new(0),
                menu_switch: AtomicBool::new(false),
                settings: Slot::new(),
                typed_key_by_key: AtomicBool::new(false),
            }),
        }
    }

    /// The settings the backend reads as it types (`applications.remote_key_interval_ms`); until they are given, it types
    /// as their defaults say.
    pub fn use_settings(&self, settings: Arc<SettingsStore>) {
        self.inner.settings.set(Some(settings));
    }

    #[must_use]
    pub fn running(&self) -> bool {
        self.inner.running.load(Ordering::Acquire)
    }

    pub fn layouts(&self) -> Result<Vec<(String, i64)>, WindowsBackendError> {
        self.inner.layouts()
    }

    /// The hook's answer for one key: whether the window must not get it.
    #[must_use]
    pub fn handle_native(&self, native: NativeKeyEvent) -> bool {
        self.inner.handle_native(native)
    }

    /// The modifiers and Caps Lock as the hook's thread keeps them.
    #[must_use]
    pub fn normalized_state(&self) -> u32 {
        self.inner.normalized_state()
    }

    /// `_listener` set without the hook, for what drives `handle_native` itself.
    pub fn set_listener(&self, listener: Option<KeyListener>) {
        self.inner.listener.set(listener);
    }

    /// The next `switch_group` is the tray menu's (true), or no longer is (false: the engine did not take it).
    ///
    /// Windows keeps a layout per thread, and the menu has taken the front from the window the user types in: KeySwitch's
    /// own window is there, or the shell's taskbar. That switch goes to the window the user worked in last, which comes
    /// back to the front for it (`return_to_work_window`). A switch for a key the user pressed stays where the keys go.
    pub fn aim_next_switch_at_work_window(&self, aimed: bool) {
        self.inner.menu_switch.store(aimed, Ordering::Release);
    }
}

impl InputBackend for WindowsBackend {
    fn start(&self, listener: KeyListener) -> Result<(), BackendError> {
        self.inner.start(listener)
    }

    /// Decide, inside the hook, which keys must not reach the window.
    fn set_key_filter(&self, predicate: Option<KeyFilter>) {
        self.inner.key_filter.set(predicate);
    }

    fn hold_input(&self) {
        self.inner.hold_input();
    }

    fn release_input(&self) -> Result<i32, BackendError> {
        self.inner.release_input()
    }

    fn complete_action(&self, deliver: bool) -> Result<i32, BackendError> {
        self.inner.complete_action(deliver)
    }

    fn stop(&self) {
        self.inner.stop();
    }

    fn close(&self) {
        self.inner.close();
    }

    fn current_group(&self) -> Result<i32, BackendError> {
        self.inner.current_group()
    }

    fn switch_group(&self, group: i32) -> Result<(), BackendError> {
        self.inner.switch_group(group)
    }

    fn layout_codes(&self) -> Vec<String> {
        self.inner.layouts().map_or_else(
            |_| vec!["us".to_owned(), "ua".to_owned()],
            |list| list.into_iter().map(|(code, _)| code).collect(),
        )
    }

    fn active_application(&self) -> String {
        self.inner.api.active_application()
    }

    fn types_again(&self, stroke: &KeyEvent) -> bool {
        stroke.keycode != 0
    }

    fn focused_window(&self) -> Option<FocusInfo> {
        self.inner.focused_window()
    }

    fn key_window(&self) -> Option<i64> {
        Some(self.inner.api.foreground_window())
    }

    fn probe(&self) -> BackendProbe {
        self.inner.probe()
    }

    fn inject_correction(&self, injection: Injection<'_>) -> Result<i32, BackendError> {
        self.inner.inject_correction(&injection)
    }

    fn typed_key_by_key(&self) -> bool {
        self.inner.typed_key_by_key.load(Ordering::Relaxed)
    }

    fn take_unseen_input(&self) -> Result<Option<i64>, BackendError> {
        self.inner.take_unseen_input()
    }

    fn take_input_delay(&self) -> Option<InputDelayReport> {
        Some(self.inner.input_delay.take())
    }

    fn take_hook_gap(&self) -> Option<HookGap> {
        self.inner.input_delay.take_gap()
    }

    fn supports_selection(&self) -> bool {
        true
    }

    fn read_selection(&self, application: &str, window: i64) -> Result<SelectedText, SelectionError> {
        self.inner.read_selection(application, window)
    }

    fn replace_selection(
        &self,
        selected: &SelectedText,
        replacement: &str,
        final_group: Option<i32>,
    ) -> Result<bool, SelectionError> {
        self.inner.replace_selection(selected, replacement, final_group)
    }

    fn input_anchor(&self) -> Option<ScreenAnchor> {
        self.inner.api.input_anchor()
    }

    fn restore_window(&self, window: Option<i64>) -> bool {
        window.is_some_and(|window| self.inner.api.activate_window(window))
    }

    fn keep_window_inactive(&self, window: i64) -> bool {
        self.inner.api.keep_window_inactive(window)
    }
}

impl Inner {
    fn layouts(&self) -> Result<Vec<(String, i64)>, WindowsBackendError> {
        if let Some(layouts) = self.layouts.get() {
            return Ok(layouts.clone());
        }
        let layouts = select_layouts(&self.api.loaded_layouts()?)?;
        Ok(self.layouts.get_or_init(|| layouts).clone())
    }

    fn probe(&self) -> BackendProbe {
        let answer = (|| -> Result<BackendProbe, WindowsBackendError> {
            let list = self.layouts()?;
            let group = self.group_for_layout(self.api.foreground_layout())?;
            let layout_names: Vec<String> = list.iter().map(|(_, hkl)| format!("{:08X}", hkl & DWORD_MASK)).collect();
            Ok(BackendProbe {
                available: true,
                session_type: "windows".to_owned(),
                display: "Win32 desktop".to_owned(),
                record_version: "WH_KEYBOARD_LL".to_owned(),
                xtest_version: "SendInput".to_owned(),
                xkb_version: format!("HKL {}", layout_names.join(",")),
                current_group: group,
                error: String::new(),
            })
        })();
        answer.unwrap_or_else(|error| BackendProbe {
            available: false,
            session_type: "windows".to_owned(),
            display: "Win32 desktop".to_owned(),
            record_version: "—".to_owned(),
            xtest_version: "—".to_owned(),
            xkb_version: "—".to_owned(),
            current_group: -1,
            error: error.to_string(),
        })
    }

    fn start(self: &Arc<Self>, listener: KeyListener) -> Result<(), WindowsBackendError> {
        if self.running.load(Ordering::Acquire) {
            return Ok(());
        }
        self.layouts()?;
        self.listener.set(Some(listener));
        self.caps_lock.store(self.api.caps_lock_enabled(), Ordering::Relaxed);
        *lock(&self.start_error) = None;
        let (ready_sender, ready) = mpsc::channel::<()>();
        let (finished_sender, finished) = mpsc::channel::<()>();
        let inner = Arc::clone(self);
        let handle = thread::Builder::new()
            .name("keyswitch-win32-hook".to_owned())
            .spawn(move || {
                // Dropped as the thread ends, whatever ended it.
                let _finished = finished_sender;
                inner.hook_loop(ready_sender);
            })
            .map_err(spawn_failed)?;
        *lock(&self.thread) = Some(HookThread { id: handle.thread().id(), finished });
        // Not joined: as a daemon thread of the Python, it ends with the process.
        drop(handle);
        let timeout = self.listener_start_timeout_seconds;
        if ready.recv_timeout(Duration::from_secs_f64(timeout)).is_err() {
            self.stop();
            return Err(failed(format!("Win32 hook не подтвердил запуск за {}", quantity(timeout, SECONDS))));
        }
        if let Some(error) = self.startup_error() {
            *lock(&self.thread) = None;
            return Err(failed(error.to_string()));
        }
        Ok(())
    }

    /// Read the error set by the hook thread after its ready signal.
    fn startup_error(&self) -> Option<WindowsBackendError> {
        lock(&self.start_error).clone()
    }

    fn hook_loop(self: &Arc<Self>, ready: mpsc::Sender<()>) {
        let handling = Arc::clone(self);
        let listener: HookListener = Arc::new(move |native| handling.handle_native(native));
        let marking = Arc::clone(self);
        let signal = ready.clone();
        let mark_ready: HookReady = Box::new(move || {
            marking.mark_ready();
            let _ = signal.send(());
        });
        if let Err(error) = self.api.run_keyboard_hook(listener, mark_ready) {
            *lock(&self.start_error) = Some(error);
            let _ = ready.send(());
        }
        self.running.store(false, Ordering::Release);
    }

    fn mark_ready(&self) {
        self.running.store(true, Ordering::Release);
    }

    fn stop(&self) {
        self.key_filter.set(None);
        // The Python's stop raises here and leaves the hook in place; the trait's stop has no error to give. Without
        // `inject_lock`: see the top of the file.
        if let Err(error) = self.complete_action_inner(false) {
            log::error(LOGGER, &error.to_string());
            return;
        }
        let hook_thread = lock(&self.thread).take();
        let Some(hook_thread) = hook_thread else {
            return;
        };
        self.api.stop_keyboard_hook();
        if hook_thread.id != thread::current().id() {
            // Disconnected or timed out: either way the wait is over, and the thread is left to end alone.
            let _ = hook_thread.finished.recv_timeout(Duration::from_secs_f64(KEYBOARD_LISTENER_STOP_TIMEOUT_SECONDS));
        }
        self.running.store(false, Ordering::Release);
    }

    fn close(&self) {
        self.stop();
        self.listener.set(None);
    }

    /// The layout group the engine and the keys are told of: the one of the window in front, or, while the shell's
    /// taskbar or the flyout of its hidden icons is there, the one of the window the user worked in last. A click on the
    /// tray icon brings the taskbar to the front, and where each window keeps its own layout, the taskbar's is not the
    /// one the user types with: the tray menu would offer the switch the user's window does not need. KeySwitch's own
    /// windows need no such care: the engine leaves their layout out by itself, except in its test field, which is typed
    /// in with its own.
    fn current_group(&self) -> Result<i32, WindowsBackendError> {
        let work_window = self.work_window.load(Ordering::Acquire);
        if work_window != 0 && self.is_shell_tray_window(self.api.foreground_window()) {
            return self.group_for_layout(self.api.window_layout(work_window));
        }
        self.group_for_layout(self.api.foreground_layout())
    }

    /// `current_group` for the hook, `foreground` being the window in front it has just asked for.
    fn group_in_front(&self, foreground: i64) -> Result<i32, WindowsBackendError> {
        let work_window = self.work_window.load(Ordering::Acquire);
        if work_window != 0 && self.is_shell_tray_window(foreground) {
            return self.group_for_layout(self.api.window_layout(work_window));
        }
        self.group_for_layout(self.api.foreground_layout_of(foreground))
    }

    /// `translate_key`, answered from what it answered before for the same arguments.
    fn translated(&self, virtual_key: u32, scan_code: u32, state: u32, layout: i64) -> String {
        let mut translations = lock(&self.translations);
        if let Some(characters) = translations.get(&(virtual_key, scan_code, state, layout)) {
            return characters.clone();
        }
        let characters = self.api.translate_key(virtual_key, scan_code, state, layout);
        if translations.len() >= TRANSLATIONS_KEPT_MAX {
            translations.clear();
        }
        translations.insert((virtual_key, scan_code, state, layout), characters.clone());
        characters
    }

    fn switch_group(&self, group: i32) -> Result<(), WindowsBackendError> {
        let from_menu = self.menu_switch.swap(false, Ordering::AcqRel);
        let count = self.layouts()?.len();
        if !valid_group(group, count) {
            return Err(failed(format!("Неизвестная группа раскладки {group}")));
        }
        let _inject_inner = lock(&self.inject_lock);
        if from_menu {
            self.return_to_work_window();
        }
        self.switch_group_inner(group).map(drop)
    }

    /// Whether `window` is the shell's taskbar or the flyout of its hidden icons, which a click on the tray icon brings to
    /// the front.
    fn is_shell_tray_window(&self, window: i64) -> bool {
        self.api.selection_api().is_some_and(|api| SHELL_TRAY_WINDOW_CLASSES.contains(&api.window_class(window).as_str()))
    }

    /// Whether the user works in `window`: a window of another program than this one, and not the shell's tray.
    fn is_work_window(&self, window: i64) -> bool {
        let process_id = self.api.window_process_id(window);
        process_id != 0 && process_id != self.api.current_process_id() && !self.is_shell_tray_window(window)
    }

    fn note_work_window(&self, window: i64) {
        if self.is_work_window(window) {
            self.work_window.store(window, Ordering::Release);
        }
    }

    /// A layout chosen in the tray menu is the layout of the window the user worked in last: when the window in front is
    /// KeySwitch's own or the shell's, that window comes back to the front, and the switch waits until it is there with
    /// its keyboard focus, so that the layout switched is the one the user goes on typing with. Without such a window,
    /// or when it does not come back in time, the switch goes to the window in front, as any switch does.
    fn return_to_work_window(&self) {
        if self.is_work_window(self.api.foreground_window()) {
            return;
        }
        let window = self.work_window.load(Ordering::Acquire);
        if window == 0 || !self.api.activate_window(window) {
            return;
        }
        let deadline = self.clock.monotonic() + WORK_WINDOW_RETURN_TIMEOUT_SECONDS;
        while (self.api.foreground_window() != window || self.api.focused_control() == 0) && self.clock.monotonic() < deadline {
            self.clock.sleep(LAYOUT_SWITCH_POLL_SECONDS);
        }
    }

    fn group_for_layout(&self, layout: i64) -> Result<i32, WindowsBackendError> {
        let list = self.layouts()?;
        if let Some(idx) = list.iter().position(|(_, hkl)| *hkl == layout) {
            return Ok(idx.to::<i32>());
        }
        let language = primary_language(layout);
        if let Some(idx) = list.iter().position(|(_, hkl)| primary_language(*hkl) == language) {
            return Ok(idx.to::<i32>());
        }
        Ok(-1)
    }

    fn focused_window(&self) -> Option<FocusInfo> {
        let window = self.api.foreground_window();
        if window == 0 {
            return None;
        }
        // The engine asks at each key and at each wake of its loop: the window the tray menu switches is followed here.
        self.note_work_window(window);
        let process_id = self.api.window_process_id(window);
        let own = process_id != 0 && process_id == self.api.current_process_id();
        let control = self.api.focused_control();
        Some(FocusInfo { window: if control != 0 { control } else { window }, own, isolated_layout: own })
    }

    /// The place typed keys go to: the focused control, or the window in front when it names none.
    fn input_place(&self) -> i64 {
        let control = self.api.focused_control();
        if control != 0 { control } else { self.api.foreground_window() }
    }

    /// Whether a pointer press or a change of focus came since the hold began. Called with the fields of the hold copied
    /// out of its mutex.
    fn input_place_changed(&self, hold_pointer_epoch: u64, hold_window: i64) -> bool {
        self.pointer_epoch.load(Ordering::Acquire) != hold_pointer_epoch || self.input_place() != hold_window
    }

    fn holding_place(&self) -> Option<(u64, i64)> {
        let hold = lock(&self.hold);
        hold.holding.then_some((hold.hold_pointer_epoch, hold.hold_window))
    }

    /// Whether the keys held for a correction were pressed for another place than the one in front now.
    fn typing_place_left(&self) -> bool {
        self.holding_place().is_some_and(|(hold_pointer_epoch, hold_window)| self.input_place_changed(hold_pointer_epoch, hold_window))
    }

    /// Ask the filter about a press, and hide the matching release.
    ///
    /// A window that saw no key-down must not receive the key-up either, so the release of a swallowed key is swallowed
    /// with it. KeySwitch's own keys never come here (`answer_native` passes them first).
    fn consumes(&self, event: &KeyEvent) -> KeyDisposition {
        {
            let mut hook = lock(&self.hook);
            if !event.pressed {
                return if hook.consumed_keys.remove(event.keycode) { KeyDisposition::Consume } else { KeyDisposition::Pass };
            }
            if hook.consumed_keys.contains(event.keycode) {
                return KeyDisposition::Consume;
            }
        }
        let Some(predicate) = self.key_filter.get() else {
            return KeyDisposition::Pass;
        };
        let decision = predicate(event);
        if decision != KeyDisposition::Pass {
            lock(&self.hook).consumed_keys.insert(event.keycode);
        }
        decision
    }

    /// Press the mask key (`VK_MENU_MASK`) while Alt or Win is held under a hotkey key the window does not get.
    ///
    /// Seeing Alt go down and up with no key between, a window opens its menu bar on the release (Win opens the Start
    /// menu): after Alt+Pause, Notepad of Windows 11 took the result of the selection hotkey into its menu and left the
    /// text as it was; with a window whose menu has access keys, the characters typed would have chosen menu items. The
    /// key goes off the hook's thread, before the release.
    fn mask_menu(&self) {
        let mask = [NativeInput::key(true, VK_MENU_MASK), NativeInput::key(false, VK_MENU_MASK)];
        let api = Arc::clone(&self.api);
        let started = (self.start_job)(Box::new(move || send_mask(api.as_ref(), &mask)));
        if let Err(error) = started {
            log::info_with_error(LOGGER, "Клавиша-маска для Alt не отправлена", &error);
        }
    }

    /// Keep the user's keys back until the next correction has landed.
    ///
    /// A key the hook is answering at this moment has passed its look at `holding` and is not in the engine's queue yet:
    /// it goes on to the window, and the engine, which takes the queue next, would not count it among the characters to
    /// delete. With one thread typing and another beginning holds, 290 keys of 20 000 holds came so; the correction then
    /// leaves the word's first letter and deletes that key's character instead. So the hold begins and then waits for
    /// the keys in flight to land, `KEY_IN_FLIGHT_WAIT_SECONDS` at most.
    ///
    /// The hold begins under `inject_lock`. The job that gives the keyboard back types the held keys under that lock and
    /// ends the hold (`run_release_job`). Begun while it typed, the engine's hold was ended under the engine: the keys
    /// the job typed after the engine had counted were not counted, and the correction deleted other characters, with
    /// no hold at all. Now the engine waits for the job to finish, and a job that comes later finds the hold marked as
    /// the engine's (`engine_hold_at`) and leaves the held keys to it.
    ///
    /// All of that is for the engine's thread. The hook begins its own holds with `hold_input_in`; called from inside
    /// the hook's answer all the same, this takes no lock a typing thread may hold and waits for nothing.
    fn hold_input(&self) {
        if ANSWERING.get() != 0 {
            self.hold_input_in(&mut lock(&self.hold));
            return;
        }
        {
            let _inject_inner = lock(&self.inject_lock);
            let mut hold = lock(&self.hold);
            self.hold_input_in(&mut hold);
            hold.engine_hold_at = Some(self.api.tick_count());
        }
        if self.key_in_flight() {
            let deadline = self.clock.monotonic() + KEY_IN_FLIGHT_WAIT_SECONDS;
            while self.key_in_flight() && self.clock.monotonic() < deadline {
                self.clock.sleep(KEY_IN_FLIGHT_POLL_SECONDS);
            }
        }
    }

    /// Whether the hook is answering a key of the user's.
    fn key_in_flight(&self) -> bool {
        self.keys_in_flight.load(Ordering::Acquire) != 0
    }

    /// Reads the focus under the mutex, as the Python does, so that the place and `holding` change together. Both calls
    /// read state of the system and return: they neither wait on another thread nor reach the hook.
    fn hold_input_in(&self, hold: &mut HoldState) {
        if !hold.holding {
            hold.hold_window = self.input_place();
            hold.hold_pointer_epoch = self.pointer_epoch.load(Ordering::Acquire);
            hold.holding_since = self.api.tick_count();
        }
        hold.holding = true;
    }

    /// Replay held events before allowing fresh physical input through.
    ///
    /// Replays have their own native marker: they reach the engine but must never enter this buffer again. Never hold the
    /// mutex across `SendInput`, which calls the hook synchronously on another thread.
    fn release_input(&self) -> Result<i32, WindowsBackendError> {
        let _inject_inner = lock(&self.inject_lock);
        // The engine lets go of its hold, also where the keys stay behind a withheld Enter: from here on they are no
        // longer the engine's to type (`engine_holds`).
        lock(&self.hold).engine_hold_at = None;
        self.release_input_inner()
    }

    /// `release_input` for a caller that holds `inject_lock`.
    fn release_input_inner(&self) -> Result<i32, WindowsBackendError> {
        if lock(&self.hold).deferred_action.is_some() {
            return Ok(0);
        }
        let mut count = 0;
        let mut give_up_at = None;
        // The keys this call has typed down again and not up.
        let mut down = KeySet::default();
        // Asked at the first key typed again: most calls find nothing held.
        let mut pace: Option<Option<f64>> = None;
        let outcome = loop {
            let item = {
                let mut guard = lock(&self.hold);
                let hold = &mut *guard;
                if hold.deferred_action.is_some() {
                    // A replayed second Enter starts the next transaction. Let its preceding key-ups reach the worker,
                    // retaining all following text until that action is completed.
                    let index = hold
                        .held
                        .iter()
                        .position(|item| !item.pressed && hold.action_prior_keys.contains(item.virtual_key));
                    match index.and_then(|index| hold.held.remove(index)) {
                        Some(item) => item,
                        None => break Ok(count),
                    }
                } else if let Some(item) = hold.held.pop_front() {
                    item
                } else {
                    hold.let_go();
                    break Ok(count);
                }
            };
            let packet = item.virtual_key == VK_PACKET;
            let sent = self.send_exact(&[NativeInput {
                pressed: item.pressed,
                virtual_key: if packet { 0 } else { item.virtual_key },
                scan_code: item.scan_code,
                extended: item.extended,
                synthetic: false,
                replayed: true,
                unicode: packet,
                foreign: item.foreign,
                // A held Pause typed again by its scan code was a Num Lock: the second press of a double Pause that fell
                // into the first conversion switched Num Lock and offered no rule.
                by_virtual_key: KEYS_TYPED_BY_VIRTUAL_KEY.contains(&item.virtual_key),
            }]);
            let Err(error) = sent else {
                count += 1;
                // The next refusal is a new one, with its own time: counted from the first refusal of the whole call,
                // a second one later in a long queue was given up at once.
                give_up_at = None;
                if item.pressed {
                    down.insert(item.virtual_key);
                } else {
                    down.remove(item.virtual_key);
                }
                // Into a window that sends the keys on to another computer the held keys follow the correction as its
                // own keys went, one after a pause; the user's keys pressed meanwhile join the queue behind them.
                if let Some(pause) = *pace.get_or_insert_with(|| self.typing_pace()) {
                    self.clock.sleep(pause);
                }
                continue;
            };
            // One key to a call: a call that failed typed nothing, so the key is still the next one to type and trying
            // again cannot type it twice. It is offered again for `HELD_KEY_RETRY_SECONDS`, the hold going on meanwhile.
            lock(&self.hold).held.push_front(item);
            let now = self.clock.monotonic();
            if now >= *give_up_at.get_or_insert(now + HELD_KEY_RETRY_SECONDS) {
                break Err(error);
            }
            self.clock.sleep(HELD_KEY_RETRY_POLL_SECONDS);
        };
        if outcome.is_err() {
            // What is down for the system: the keys typed down again above, and the keys down by the hook's books, read
            // before `hold` is taken so that the two mutexes are never held together.
            let books = lock(&self.hook).pressed.clone();
            for key in books.0 {
                down.insert(key);
            }
        }
        let mut hold = lock(&self.hold);
        if hold.deferred_action.is_some() {
            // The keys wait behind the withheld Enter, as they did.
            return outcome;
        }
        // An OS injection failure must never leave the keyboard captured.
        hold.let_go();
        if outcome.is_ok() {
            return outcome;
        }
        // Nor may the keys it did not take stay in the queue to be typed at the end of the next correction, minutes
        // later and in whatever window that is: what the system would not take now is given up, and the journal says so.
        // All but the key-ups of keys that are down for the system. A key-up types nothing, and without it the key
        // stays down: Ctrl+V held during a correction, Ctrl's key-down typed again and the rest refused, left Ctrl down
        // for every window, the next letters were shortcuts, and no correction was typed (`shortcut_modifier_down`)
        // until the user pressed Ctrl again. These key-ups stay at the head of the queue, and the next key of the
        // user's has them typed before it goes on (`answer_native`).
        let held = hold.held.len();
        hold.held.retain(|item| !item.pressed && down.contains(item.virtual_key));
        let owed = hold.held.len();
        drop(hold);
        log::error(
            LOGGER,
            &format!("SendInput не принял удержанные клавиши; не набрано заново событий: {}, отпусканий осталось набрать: {owed}", held - owed),
        );
        outcome
    }

    /// Deliver a withheld Enter/Tab once, before releasing subsequent input.
    fn complete_action(&self, deliver: bool) -> Result<i32, WindowsBackendError> {
        let _inject_inner = lock(&self.inject_lock);
        self.complete_action_inner(deliver)
    }

    /// `complete_action` for a caller that holds `inject_lock`.
    fn complete_action_inner(&self, deliver: bool) -> Result<i32, WindowsBackendError> {
        let (action, hold_pointer_epoch, hold_window) = {
            let hold = lock(&self.hold);
            (hold.deferred_action, hold.hold_pointer_epoch, hold.hold_window)
        };
        let Some(action) = action else {
            return Ok(0);
        };
        let delivered = if !deliver {
            Ok(())
        } else if self.input_place_changed(hold_pointer_epoch, hold_window) {
            Err(failed("Enter/Tab не передан: место ввода изменилось"))
        } else {
            self.send_exact(&[true, false].map(|pressed| NativeInput {
                virtual_key: action.virtual_key,
                scan_code: action.scan_code,
                extended: action.extended,
                ..NativeInput::new(pressed)
            }))
        };
        {
            let mut hold = lock(&self.hold);
            hold.deferred_action = None;
            hold.action_prior_keys.clear();
        }
        // In the Python this runs in a `finally`: its failure takes the place of the one above.
        self.release_input_inner()?;
        delivered?;
        Ok(if deliver { COMPLETED_ACTION_EVENT_COUNT } else { 0 })
    }

    /// Whether an Enter or Tab has been withheld for longer than the engine ever takes over one (`WITHHELD_ACTION_MAX_MS`).
    fn withheld_too_long(&self, hold: &HoldState) -> bool {
        hold.deferred_action.is_some() && (self.api.tick_count() - hold.deferred_at) & DWORD_MASK >= WITHHELD_ACTION_MAX_MS
    }

    /// Whether the engine began this hold for a correction it is still making: `hold_input` marks the hold, the engine's
    /// `release_input` and the end of the hold unmark it, and a mark older than `ENGINE_HOLD_MAX_MS` is one a failed
    /// engine left behind.
    fn engine_holds(&self, hold: &HoldState) -> bool {
        hold.engine_hold_at.is_some_and(|at| (self.api.tick_count() - at) & DWORD_MASK < ENGINE_HOLD_MAX_MS)
    }

    /// Whether nobody is left to end this hold: no Enter or Tab is withheld (`complete_action` ends that hold, or
    /// `withheld_too_long` does), no engine is typing a correction under it (`engine_holds`), and it has lasted longer
    /// than a hold with a job on its way does (`UNOWNED_HOLD_MAX_MS`). Two ways lead here. The job failed in the middle
    /// of a hold the hook had begun for it, or of a stale Enter's. Or an engine failed between `hold_input` and
    /// `release_input`, also after the job had given a stale Enter up and left the held keys to that engine. Nothing
    /// asked for the job in either state, and every key was kept until the program was started again.
    fn abandoned(&self, hold: &HoldState) -> bool {
        hold.holding
            && hold.deferred_action.is_none()
            && (self.api.tick_count() - hold.holding_since) & DWORD_MASK >= UNOWNED_HOLD_MAX_MS
            && !self.engine_holds(hold)
    }

    /// Start the job that gives the keyboard back (`run_release_job`); whether it was started. The hook's thread starts
    /// it and goes on: `SendInput` there would wait for the hook it is in.
    fn start_release_job(self: &Arc<Self>) -> bool {
        // One job at a time: it may wait for `inject_lock`, and every key pressed meanwhile would start another.
        if self.release_job.swap(true, Ordering::AcqRel) {
            return false;
        }
        let job = ReleaseJob(Arc::clone(self));
        let started = (self.start_job)(Box::new(move || job.run()));
        if let Err(error) = &started {
            // The next key of the user's asks again.
            log::info_with_error(LOGGER, "Удержанные клавиши не отпущены", error);
        }
        started.is_ok()
    }

    /// Give the keyboard back where nobody else will: give up an Enter or Tab withheld for too long, and type again, in
    /// order, the keys held behind it, behind key-ups the system did not take earlier (`release_input_inner`), or in a
    /// hold nobody is left to end (`abandoned`).
    ///
    /// Only `complete_action` ends the hold a withheld key begins, and the engine calls it only for a key it has taken
    /// as an action. With a hotkey set to Tab alone the hook kept Tab back and the engine took it for the hotkey: every
    /// key pressed after it stayed held, in every window, until the program was started again. Nothing may hold the
    /// keyboard for ever, whatever the engine does. The key itself is not delivered: the engine has not said that the
    /// correction before it is done, which is the condition of every delivery, and an Enter that sends a message seconds
    /// after it was pressed cannot be taken back, while one that did not go is pressed again.
    fn run_release_job(&self) {
        // An injection in progress ends first: the held keys must not land among its keys. The engine may also have
        // answered meanwhile.
        let _inject_inner = lock(&self.inject_lock);
        let (stale, engine_holds) = {
            let mut hold = lock(&self.hold);
            let stale = self.withheld_too_long(&hold);
            if stale {
                hold.deferred_action = None;
                hold.action_prior_keys.clear();
            }
            (stale, self.engine_holds(&hold))
        };
        if stale {
            let waited = quantity(WITHHELD_ACTION_MAX_MS.to::<f64>() / MILLISECONDS_PER_SECOND, SECONDS);
            log::error(LOGGER, &format!("Enter/Tab не дождался движка за {waited}: не передан"));
        }
        if engine_holds {
            // The engine has begun a correction since the job was asked for: it has counted the keys in its queue and
            // types the held ones itself as it lets go. Typed here, they landed after its count, and the hold it types
            // under was over.
            return;
        }
        if let Err(error) = self.release_input_inner() {
            log::error(LOGGER, &error.to_string());
        }
    }

    /// How long ago input the hooks never got was made, once that is certain; None otherwise.
    ///
    /// A program in front that reads the keyboard as raw input and has a keyboard hook of its own keeps every keyboard hook
    /// of the system silent, its own too, while `GetLastInputInfo` moves on with each key (Windows 10 19045 and 11 26200; raw
    /// input alone silences nothing): `KeySwitch` sees none of what is typed there. An input time no hook got is certain to
    /// have passed them once they got a later event, since they get events in order, or once `HOOK_SILENCE_MS` went by
    /// without one, and it counts only when `GetLastInputInfo` moved on `UNSEEN_INPUT_MIN_TIMES` times meanwhile: a lone input
    /// the hooks did not get between keys they got is no program keeping keys away.
    fn take_unseen_input(&self) -> Result<Option<i64>, WindowsBackendError> {
        let seen = self.api.hook_input_times();
        let last = self.api.last_input_time()?;
        let newest = seen.last().copied();
        let mut unseen = lock(&self.unseen);
        if let Some(waiting) = unseen.unseen_input
            && !seen.contains(&waiting)
        {
            if !seen.contains(&last) && newest.is_none_or(|newest| later(last, newest)) {
                unseen.unseen_times.insert(last);
            }
            let waited = (self.api.tick_count() - waiting) & DWORD_MASK;
            if newest.is_some_and(|newest| later(newest, waiting)) || waited >= HOOK_SILENCE_MS {
                unseen.unseen_input = None;
                if unseen.unseen_times.len() < UNSEEN_INPUT_MIN_TIMES {
                    return Ok(None);
                }
                unseen.unseen_reported = Some(waiting);
                return Ok(Some(waited));
            }
            return Ok(None);
        }
        let reported = unseen.unseen_reported;
        let missed = newest.is_some_and(|newest| {
            !seen.contains(&last) && later(last, newest) && reported.is_none_or(|reported| later(last, reported))
        });
        unseen.unseen_input = missed.then_some(last);
        unseen.unseen_times = BTreeSet::from([last]);
        Ok(None)
    }

    fn handle_native(self: &Arc<Self>, native: NativeKeyEvent) -> bool {
        if native.virtual_key == 0 || native.injected || native.replayed {
            return self.answer_native(native);
        }
        // A typed key: how long after its key time the hook ran, and how long the answer took. A key another program
        // injected (TeamViewer types what it receives on the computer it controls) was pressed at no time the hook can
        // know: only its answer is timed.
        let started = self.clock.perf_counter();
        let late = (self.api.tick_count() - native.timestamp) & DWORD_MASK;
        if !native.foreign && late <= DWORD_MASK >> 1 {
            // Noted before the key goes on: the engine must not act on the word as this key reaches it.
            self.input_delay.note_wait(late);
        }
        let answer = self.answer_native(native);
        let callback = (((self.clock.perf_counter() - started) * MILLISECONDS_PER_SECOND).round_ties_even()).to::<i64>();
        if native.foreign {
            self.input_delay.record_foreign(callback);
        } else if late <= DWORD_MASK >> 1 {
            // A key time ahead of the clock (a program stamping its own keys) says nothing.
            self.input_delay.record(late, callback);
        }
        answer
    }

    fn answer_native(self: &Arc<Self>, native: NativeKeyEvent) -> bool {
        // Whatever the user did counts as in flight until this answer is over (`hold_input`): a key until the engine's
        // queue has it or `held` does, a pointer press from before it moves `pointer_epoch`.
        let _in_flight = (!native.injected && !native.replayed).then(|| KeyInFlight::raise(&self.keys_in_flight));
        if native.wheel {
            // The view moves, not the caret, and no correction waits on it (pointer_epoch).
            if let Some(listener) = self.listener.get() {
                listener(KeyEvent::wheel(native.timestamp));
            }
            return false;
        }
        if native.virtual_key == 0 {
            self.pointer_epoch.fetch_add(1, Ordering::AcqRel);
            // A press on the tray icon reaches the hook while the window the user worked in is still in front.
            self.note_work_window(self.api.foreground_window());
            if let Some(listener) = self.listener.get() {
                listener(KeyEvent {
                    pressed: true,
                    key_name: "Pointer".to_owned(),
                    characters: vec![String::new(), String::new()],
                    group: POINTER_EVENT_GROUP,
                    timestamp: native.timestamp,
                    ..KeyEvent::default()
                });
            }
            return false;
        }
        if native.injected {
            // KeySwitch's own keys: the engine takes none of them (`enqueue`) and the filter passes them all (`consumes`),
            // while the window they are typed into gets each only once this hook has answered. The whole way below asked
            // the window, its layout and two translations of each for nothing, so the hook only keeps the books of the
            // keys down, as a correction's own Shift goes down and up in them; the mask key (`mask_menu`) and a character
            // typed as such hold no key down. Measured with a watching hook behind this one, an event of KeySwitch's own
            // reaches the next hook 0.50 ms after it is sent on a Windows 10 laptop (0.54 ms the whole way) and 2.7 ms in
            // a Windows 11 virtual machine (2.9 ms): most of that is Windows handing the event from process to process.
            if native.virtual_key != VK_MENU_MASK && native.virtual_key != VK_PACKET {
                self.track_key_state(native);
            }
            return false;
        }
        // A key-up of a key never seen going down (`orphan_release` below), not another program's, goes on to the window
        // and not to the engine: it is no key the user typed. Windows sends one of the left Ctrl (scan code 0x21D) to a
        // window as it takes the English layout; a probe hook on Windows 10 saw one each time a window took the English
        // layout (12 of 12) and none when it took the Russian one (0 of 12). The engine took it for a Ctrl typed: between
        // two taps of the layout switch key, the first of which switched from Russian, it ended the double tap, and the
        // second tap switched the layout back; in the queue when a double tap's conversion began, after the switch back
        // to English the double tap makes, it gave the conversion up as a modifier typed after the word.
        let mut unseen_release = false;
        if !native.replayed {
            let (consumed_scan_code, down) = {
                let hook = lock(&self.hook);
                (hook.consumed_keys.contains(native.scan_code), hook.pressed.contains(native.virtual_key))
            };
            let mut hold = lock(&self.hold);
            // Key-ups the system did not take wait at the head of `held` with no hold on (`release_input_inner`), and
            // this key is the first sign that the user is back. Behind a modifier's key-up it is kept: passed on, it
            // reached the window under a Ctrl that is down for the system alone. Behind a letter's key-up nothing is
            // kept, the letter being down changes no other key: kept all the same, every key typed while the system
            // went on refusing waited a quarter of a second for the job and was then given up, one after another.
            let owed = !hold.holding && !hold.held.is_empty();
            let behind = owed && hold.held.iter().any(|item| MODIFIER_KEYS.contains(&item.virtual_key));
            if behind {
                self.hold_input_in(&mut hold);
            }
            if owed || self.withheld_too_long(&hold) || self.abandoned(&hold) {
                // The job takes this mutex, and a job starter may run it at once, on this thread. This key is typed again
                // with the others if the job has not let the hold go by the lines below, and goes on as it is if it has.
                drop(hold);
                let started = self.start_release_job();
                hold = lock(&self.hold);
                if behind && !started && hold.engine_hold_at.is_none() {
                    // No job ends the hold begun above. The key goes on as it would have, and the next one asks again;
                    // unless the engine has begun a correction under this hold meanwhile, which then ends it.
                    hold.let_go();
                }
            }
            let prior_release = !native.pressed && hold.action_prior_keys.contains(native.virtual_key);
            let action_key = hold.deferred_action.is_some() && consumed_scan_code;
            // A key-up of a key never seen going down is no keystroke of the user's to keep back. Windows sends one of Ctrl
            // to the window whose layout a correction has just switched: kept back, it reached that window only after the
            // correction's keys, and a remote session (TeamViewer) then took the correction's capitals for Ctrl+Shift
            // shortcuts on the other computer, while the layout switched by hand, with nothing held, never did that.
            // A key whose key-down this hold has kept back was seen going down, also in the moment its key-down is out
            // of `held`, on its way through `SendInput`, and not in the hook's books yet: let through then, the key-up
            // reached the window before the key-down, and a Ctrl pressed during a correction stayed down for good.
            let orphan_release = !native.pressed && !down && !hold.held_down.contains(native.virtual_key);
            if hold.holding && !prior_release && !action_key && !orphan_release {
                hold.keep(native);
                return true;
            }
            unseen_release = orphan_release && !native.foreign;
        }
        // The window in front, asked once for this key: the check of the modifiers, the layout and the window the key goes
        // to all take it from here, where each of them asked again.
        let foreground = self.api.foreground_window();
        if native.virtual_key != VK_PACKET {
            // A packet is a character, not a key: nothing is held down by it.
            if !native.replayed && !native.foreign {
                self.recheck_modifiers(native, foreground);
            }
            self.track_key_state(native);
        }
        let state = self.normalized_state();
        // The layouts are known before the hook starts. Were they not, the Python's callback would raise, and the key
        // would pass; so it does here.
        let Ok(list) = self.layouts() else {
            return false;
        };
        let characters: Vec<String> = list
            .iter()
            .map(|(_, hkl)| self.translated(native.virtual_key, native.scan_code, state, *hkl))
            .collect();
        // The layouts were read just above and stay: an unknown layout is the group of none.
        let group = self.group_in_front(foreground).unwrap_or(-1);
        let character = usize::try_from(group).ok().and_then(|index| characters.get(index)).cloned().unwrap_or_default();
        let mut event = KeyEvent {
            pressed: native.pressed,
            keycode: native.scan_code,
            key_name: key_name(native.virtual_key),
            character,
            characters,
            group,
            state,
            timestamp: native.timestamp,
            // KeySwitch's own keys were answered above: none reaches the engine.
            synthetic: false,
            deferred: false,
            foreign: native.foreign,
            // The window this key is on its way to: the system has not queued it for a window yet. The window, not
            // the focused control: a key typed behind a Tab is seen here before the program has taken the Tab, and goes
            // to the next field. A key kept back comes here again when it is typed again, with the window of that
            // moment.
            window: foreground,
        };
        let repeated_answer = event.pressed && lock(&self.hook).consumed_keys.contains(event.keycode);
        let consumed = self.consumes(&event);
        if consumed != KeyDisposition::Pass && event.pressed && self.alt_or_super_down() {
            self.mask_menu();
        }
        if consumed == KeyDisposition::Defer {
            let prior_keys = lock(&self.hook).pressed.clone();
            // One step, where the Python has three: an engine's release_input cannot run between the hold and the action.
            let mut hold = lock(&self.hold);
            self.hold_input_in(&mut hold);
            hold.deferred_action = Some(native);
            hold.deferred_at = self.api.tick_count();
            hold.action_prior_keys = prior_keys;
            drop(hold);
            event.deferred = true;
        }
        if !repeated_answer && !unseen_release && let Some(listener) = self.listener.get() {
            listener(event);
        }
        consumed != KeyDisposition::Pass
    }

    fn alt_or_super_down(&self) -> bool {
        let hook = lock(&self.hook);
        hook.pressed.intersects(&ALT_KEYS) || hook.pressed.intersects(&SUPER_KEYS)
    }

    /// Whether a key that turns typed keys into shortcuts is down by the hook's books. Shift is none: a correction types
    /// its capitals with the Shift the user holds (`held_shift`).
    fn shortcut_modifier_down(&self) -> bool {
        self.alt_or_super_down() || lock(&self.hook).pressed.intersects(&CONTROL_KEYS)
    }

    /// Whether Ctrl, Alt and Win are up for the window as well as by the hook's books, a key-up on its way waited for.
    ///
    /// The engine hears of a key-up from inside the hook's answer, and the window gets it only after that answer and those
    /// of the other programs' hooks. A correction started by a double Ctrl or a hotkey with Ctrl could overtake it: the first
    /// Backspace then deleted a whole word, and the others took the word before.
    fn shortcut_keys_are_up(&self) -> bool {
        if self.shortcut_modifier_down() {
            return false;
        }
        let deadline = self.clock.monotonic() + SHORTCUT_KEY_UP_WAIT_SECONDS;
        while self.api.shortcut_key_down() {
            if self.clock.monotonic() >= deadline {
                return false;
            }
            self.clock.sleep(SHORTCUT_KEY_UP_POLL_SECONDS);
        }
        true
    }

    /// Forget a modifier whose release went where the hook does not reach.
    ///
    /// A UAC prompt, the Ctrl+Alt+Del screen or an elevated window takes the key-up of a modifier held when it appeared,
    /// and the hook never sees it: every later letter would carry Ctrl and pass for a shortcut until that key was pressed
    /// again. So when a key comes after a pause or in another window, each modifier still in the books is asked of the
    /// keyboard. Only then: the key being answered is not in the keyboard state yet, and asking at every key would race
    /// the user's own chord.
    fn recheck_modifiers(&self, native: NativeKeyEvent, window: i64) {
        let mut hook = lock(&self.hook);
        let (previous_time, previous_window) = hook.last_typed;
        hook.last_typed = (native.timestamp, window);
        let is_held = |key: u32| key != native.virtual_key && hook.pressed.contains(key);
        if !MODIFIER_KEYS.into_iter().any(is_held)
            || (window == previous_window && (native.timestamp - previous_time) & DWORD_MASK < MODIFIER_RECHECK_GAP_MS)
        {
            return;
        }
        let mut released = String::new();
        // MODIFIER_KEYS is in ascending order: the Python sorts the keys it names.
        for key in MODIFIER_KEYS {
            if key != native.virtual_key && hook.pressed.contains(key) && !self.api.key_down(key) {
                hook.pressed.remove(key);
                if !released.is_empty() {
                    released.push_str(", ");
                }
                released.push_str(&key_name(key));
            }
        }
        drop(hook);
        if !released.is_empty() {
            log::info(LOGGER, &format!("Отпускание модификаторов не дошло до перехватчика, они забыты: {released}"));
        }
    }

    fn track_key_state(&self, native: NativeKeyEvent) {
        let mut hook = lock(&self.hook);
        if native.pressed {
            if native.virtual_key == VK_CAPITAL && !hook.pressed.contains(native.virtual_key) {
                self.caps_lock.fetch_xor(true, Ordering::Relaxed);
            }
            hook.pressed.insert(native.virtual_key);
            return;
        }
        hook.pressed.remove(native.virtual_key);
        drop(hook);
        let mut hold = lock(&self.hold);
        if hold.action_prior_keys.contains(native.virtual_key)
            && hold.held.iter().any(|item| item.pressed && item.virtual_key == native.virtual_key)
        {
            // An auto-repeat after Enter belongs to the held next input. Its key-up also has to follow that replay.
            hold.keep(NativeKeyEvent { replayed: false, ..native });
        }
        hold.action_prior_keys.remove(native.virtual_key);
    }

    fn normalized_state(&self) -> u32 {
        let mut state = if self.caps_lock.load(Ordering::Relaxed) { LOCK_MASK } else { 0 };
        let hook = lock(&self.hook);
        if hook.pressed.intersects(&SHIFT_KEYS) {
            state |= SHIFT_MASK;
        }
        if hook.pressed.intersects(&CONTROL_KEYS) {
            state |= CONTROL_MASK;
        }
        if hook.pressed.intersects(&ALT_KEYS) {
            state |= ALT_MASK;
        }
        if hook.pressed.intersects(&SUPER_KEYS) {
            state |= SUPER_MASK;
        }
        state
    }

    /// Replace the word and return how many held keys were typed again.
    ///
    /// `late` are keys the user typed after the word but before this call: their characters already follow the word on
    /// screen, so they are deleted with it and typed again after the replacement, in the new layout. Keys arriving during
    /// the injection are held by the hook (see `hold_input`) and typed again last. The last `kept_tail` strokes are a word
    /// that stays as it was: they, the boundary and the late keys are typed in the source layout, and the layout stays
    /// there.
    fn inject_correction(&self, injection: &Injection<'_>) -> Result<i32, WindowsBackendError> {
        let result = self.inject_correction_inner(injection);
        // In the Python this runs in a `finally`: its failure takes the place of the outcome above.
        self.release_input()?;
        result
    }

    fn inject_correction_inner(&self, injection: &Injection<'_>) -> Result<i32, WindowsBackendError> {
        let Injection { strokes, target_group, boundary, source_group, late, trailing, kept_tail, erased, .. } = *injection;
        let layout_count = self.layouts()?.len();
        if !valid_group(target_group, layout_count) {
            return Err(failed(format!("Неизвестная группа раскладки {target_group}")));
        }
        let literal: Vec<&KeyEvent> = trailing.iter().chain(boundary).collect();
        let rendered_source_group =
            source_group.unwrap_or_else(|| strokes.first().map_or(target_group, |stroke| stroke.group));
        if !valid_group(rendered_source_group, layout_count) {
            return Err(failed(format!("Неизвестная исходная группа раскладки {rendered_source_group}")));
        }
        if kept_tail != 0 && (kept_tail >= strokes.len() || source_group.is_none()) {
            return Err(failed("Некорректная граница сохраняемого слова; замена отменена"));
        }
        // A key that came with no scan code (another program typed it by its virtual key alone, and
        // `detection.injected_input` took it for typing) cannot be typed again: the Backspaces would delete it and
        // nothing would take its place. The engine asks before it plans (`types_again`) and leaves such a word as typed;
        // this is the same answer for a key it could not ask about, one typed after the word.
        if strokes.iter().chain(late).chain(literal.iter().copied()).any(|stroke| stroke.keycode == 0) {
            return Err(failed("У клавиши нет скан-кода, набрать её заново нельзя; текст не изменён"));
        }
        let final_group = if kept_tail != 0 { rendered_source_group } else { target_group };
        let delete_count = erased.unwrap_or(strokes.len()) + literal.len() + late.len();
        let delete_inputs: Vec<Vec<NativeInput>> =
            (0..delete_count).map(|_| vec![NativeInput::key(true, VK_BACK), NativeInput::key(false, VK_BACK)]).collect();
        let (converted, kept) = strokes.split_at(strokes.len() - kept_tail);
        let replay_inputs = self.strokes_inputs(converted.iter(), true, Some(target_group));
        let kept_inputs = self.strokes_inputs(kept.iter(), true, Some(final_group));
        // Typed again as the user's own input: the engine must see these keys as the start of the next word, not as its
        // own injection.
        let late_inputs = self.strokes_inputs(late.iter(), false, Some(final_group));
        let literal_group = literal.first().map_or(rendered_source_group, |stroke| stroke.group);
        if !valid_group(literal_group, layout_count) || literal.iter().any(|stroke| stroke.group != literal_group) {
            return Err(failed("Некорректная раскладка пунктуации; замена отменена"));
        }
        let mut late_deleted = false;
        let mut late_typed = false;
        let mut failure: Option<WindowsBackendError> = None;
        // Into a window that sends the keys on to another computer, one key to a call (`typing_pace`).
        let pace = self.typing_pace();
        self.typed_key_by_key.store(pace.is_some(), Ordering::Relaxed);
        let held_count = {
            let _inject_inner = lock(&self.inject_lock);
            let typed = (|| -> Result<(), WindowsBackendError> {
                // Under Ctrl the Backspaces delete whole words and the letters are shortcuts ("Any keys that are already
                // pressed when the function is called might interfere with the events that this function generates",
                // SendInput, Microsoft Learn). The engine waits for every key to come up, but by its own books: a
                // modifier whose key-down the hook has passed on and the engine has not taken yet is down all the same.
                if !self.shortcut_keys_are_up() {
                    return Err(failed("Нажат Ctrl, Alt или Win; текст не изменён"));
                }
                // The layout is switched first so that the deletion and the replacement travel in one SendInput call:
                // Windows keeps the events of a single call together ("These events are not interspersed with other
                // keyboard or mouse input events", SendInput, Microsoft Learn), while between separate calls the hold
                // keeps only the user's keys back, not a click. A window that sends the keys on to another computer gets
                // them one key to a call all the same (`type_keys`), each call looking for such a click first.
                // Another window may have come to the front since the keys were held (an Enter kept back holds them for
                // as long as its key is down): its layout is not this correction's to switch. Looked at only after the
                // switch, the text was left alone and the layout of that window was changed all the same.
                if self.typing_place_left() {
                    return Err(failed("Место ввода изменилось до замены; текст не изменён"));
                }
                let switched = self.switch_group_inner(target_group)?;
                // The switch waits for the window to answer, and the place may change meanwhile.
                if self.typing_place_left() {
                    return Err(failed("Место ввода изменилось до замены; текст не изменён"));
                }
                if switched {
                    // The keys of the new layout wait for the window's text service (WINDOWS_LAYOUT_SETTLE_SECONDS), and the
                    // Backspaces wait with them, to go in the same call. Sent before the pause, they left the letters a call
                    // of their own 50 ms later, and Notepad of Windows 11 lost such letters: `нежный.` corrected at its
                    // boundary came out right in 17 of 40 tries and as nothing or a few of its letters in the others, and
                    // right in 40 of 40 in this order (a virtual machine, 28.11.2026). The user's keys are held meanwhile
                    // (hold_input); a click is not, so the place is looked at again before anything is typed.
                    self.clock.sleep(WINDOWS_LAYOUT_SETTLE_SECONDS);
                    if self.typing_place_left() {
                        return Err(failed("Место ввода изменилось до замены; текст не изменён"));
                    }
                }
                // The signs after the word keep their characters. Where the window has the pair's own layout for the target
                // and it types each of them on some key, they go by those keys with the rest, and the layout stays: `2ю`
                // typed for `2.` needs no switch at all, the full stop being a key of the Russian layout too. Typed in
                // their own layout and the layout taken back after them, Notepad of Windows 11 read some of them only
                // after the request back and typed them in the editor's layout: `версии 1ю5ю3` came out as `версии 1.5ю3`
                // and `пункт 2ю` stayed, in 4 of 20 tries (a virtual machine, 28.11.2026).
                let literal_keys = if kept_tail == 0 { self.literal_keys(&literal, target_group)? } else { None };
                let preserve_boundary_layout = kept_tail == 0 && literal_keys.is_none();
                let boundary_inputs = match &literal_keys {
                    Some(keys) => self.strokes_inputs(keys.iter(), true, None),
                    None => self.strokes_inputs(literal.iter().copied(), true, None),
                };
                // Where the field handles keys late, the one key whose character depends on Shift goes as that character
                // (`one_as_character`). Signs typed in their own layout, after a switch of their own, stay keys.
                let mut typed = [replay_inputs.clone(), kept_inputs.clone(), boundary_inputs];
                if self.slow_input_field() {
                    let boundary_keys = literal_keys.as_deref().unwrap_or_default();
                    self.one_as_character([(converted, Some(target_group)), (kept, Some(final_group)), (boundary_keys, None)], &mut typed);
                }
                let [replay_inputs, kept_inputs, boundary_inputs] = typed;
                // Where the signs are typed in their own layout, a plan that converts no key has no keys of the new layout
                // for the Backspaces to go with: they wait for the signs and go in their call. Sent before the switch,
                // they left the signs a call of their own, and Notepad of Windows 11 lost the first of them or all:
                // `пункт 2ю` came out as `пункт .` or `пункт ` (a virtual machine, 28.11.2026).
                let deletion_waits = replay_inputs.is_empty() && preserve_boundary_layout;
                let mut batch = delete_inputs.clone();
                if !deletion_waits {
                    batch.extend_from_slice(&replay_inputs);
                    if !preserve_boundary_layout && kept_tail == 0 {
                        batch.extend_from_slice(&boundary_inputs);
                    }
                    self.type_keys(&batch, pace)?;
                    late_deleted = true;
                    batch.clear();
                }
                if kept_tail != 0 {
                    // The kept word is typed in its own layout, and the text goes on there.
                    self.switch_group_inner(final_group)?;
                    self.clock.sleep(WINDOWS_LAYOUT_SETTLE_SECONDS);
                    let mut batch = kept_inputs.clone();
                    batch.extend_from_slice(&boundary_inputs);
                    self.type_keys(&batch, pace)?;
                } else if preserve_boundary_layout {
                    self.switch_group_inner(literal_group)?;
                    self.clock.sleep(WINDOWS_LAYOUT_SETTLE_SECONDS);
                    if deletion_waits && self.typing_place_left() {
                        // Nothing is typed: the layout is asked back for the text to go on in, unless another window is in
                        // front now, whose layout is not this correction's to change. Asked and not waited for: the focus
                        // a click moves may leave while the answer is awaited, and the wait would read the layout of
                        // another window with the keyboard held.
                        if self.holding_place().is_some_and(|(_, hold_window)| self.input_place() == hold_window) {
                            self.api.request_layout(self.layout_of_group(target_group)?);
                        }
                        return Err(failed("Место ввода изменилось до замены; текст не изменён"));
                    }
                    batch.extend_from_slice(&boundary_inputs);
                    self.type_keys(&batch, pace)?;
                    late_deleted = true;
                    self.switch_group_inner(target_group)?;
                    // The keys typed after the word and the user's keys held meanwhile are keys of the layout taken back:
                    // they wait for the window's text service as the letters of a new layout do.
                    self.clock.sleep(WINDOWS_LAYOUT_SETTLE_SECONDS);
                }
                // A partial send is not an all-or-nothing failure; retrying this whole batch could duplicate an already
                // delivered prefix.
                late_typed = true;
                self.type_keys(&late_inputs, pace)
            })();
            if let Err(error) = typed {
                failure = Some(error);
            }
            let restore: &[Vec<NativeInput>] = if late_deleted && !late_typed { &late_inputs } else { &[] };
            match self.type_keys(restore, pace).and_then(|()| self.release_input_inner()) {
                Ok(count) => count,
                Err(error) => {
                    // The primary failure explains more than a failed restore.
                    failure.get_or_insert(error);
                    0
                }
            }
        };
        match failure {
            Some(error) => Err(error),
            None => Ok(held_count),
        }
    }

    /// `literal` as keys of `group`'s layout that type the same characters, or None where they must be typed in their own
    /// layout. A key whose character `group`'s layout gives it already stays as it is (a digit, the space); another one is
    /// looked for in that layout (`key_in_layout`). Only while the window has the pair's own layout for `group`: a variant
    /// of the same language (another English layout, the Russian typewriter one) takes `group` as well
    /// (`group_for_layout`), and its keys are not the pair's.
    fn literal_keys(&self, literal: &[&KeyEvent], group: i32) -> Result<Option<Vec<KeyEvent>>, WindowsBackendError> {
        let layout = self.layout_of_group(group)?;
        let mut keys = Vec::with_capacity(literal.len());
        for &stroke in literal {
            if stroke.character_for(group) == stroke.character {
                keys.push(stroke.clone());
                continue;
            }
            if self.api.foreground_layout() != layout {
                return Ok(None);
            }
            let Some(key) = self.key_in_layout(stroke, group, layout) else {
                return Ok(None);
            };
            keys.push(key);
        }
        Ok(Some(keys))
    }

    /// A press of the key of `layout` (`group`'s) that types the character of `stroke`, or None. The layout names the key
    /// (`key_for_character`); it is taken only when nothing or Shift alone selects it, Ctrl and Alt making a shortcut of
    /// it, and when `layout`, asked with that Shift and the Caps Lock of now, types that very character with it: a dead
    /// key, which types nothing at once, and a key Caps Lock moves to another character are refused so.
    fn key_in_layout(&self, stroke: &KeyEvent, group: i32, layout: i64) -> Option<KeyEvent> {
        let mut characters = stroke.character.chars();
        let (Some(character), None) = (characters.next(), characters.next()) else {
            return None;
        };
        let (virtual_key, scan_code, shift_state) = self.api.key_for_character(character, layout)?;
        let shift = match shift_state {
            VK_KEY_SCAN_UNSHIFTED => 0,
            VK_KEY_SCAN_SHIFT => SHIFT_MASK,
            _ => return None,
        };
        let state = shift | if self.caps_lock.load(Ordering::Relaxed) { LOCK_MASK } else { 0 };
        if self.translated(virtual_key, scan_code, state, layout) != stroke.character {
            return None;
        }
        let count = self.layouts().map_or(2, |list| list.len());
        Some(KeyEvent {
            keycode: scan_code,
            key_name: String::new(),
            characters: vec![stroke.character.clone(); count],
            group,
            state,
            ..stroke.clone()
        })
    }

    /// The keys of `strokes`, each the events of one stroke (`stroke_inputs`).
    fn strokes_inputs<'a>(
        &self,
        strokes: impl Iterator<Item = &'a KeyEvent>,
        synthetic: bool,
        group: Option<i32>,
    ) -> Vec<Vec<NativeInput>> {
        let held = self.held_shift();
        strokes.map(|stroke| self.stroke_inputs(stroke, synthetic, group, held)).collect()
    }

    /// The pause after each key typed now, in seconds, or None to type in one burst. The window in front sends the keys
    /// typed into it on to another computer (`REMOTE_INPUT_APPLICATIONS`) and `applications.remote_key_interval_ms` is not
    /// 0: typed in one call, a correction reached a Linux desktop controlled through TeamViewer with letters lost and a later
    /// one repeated. A value of the setting past its range is taken as its nearest end, one that is no number as the default.
    fn typing_pace(&self) -> Option<f64> {
        let interval_ms = DEFAULT_REMOTE_KEY_INTERVAL_MS.clamp(0, REMOTE_KEY_INTERVAL_MAX_MS);
        if interval_ms == 0 || !remote_input_application(&self.api.active_application()) {
            return None;
        }
        Some(interval_ms.to::<f64>() / MILLISECONDS_PER_SECOND)
    }

    /// Types `keys`, each the events of one key: all in one `SendInput` call, or with `pace` one key to a call and that pause
    /// after each. Between two calls the hook keeps the user's keys back (`hold_input`), which a click is not: a press of
    /// the pointer or another place in front since the hold began stops the typing before the next key, which would land
    /// where the click put the caret.
    fn type_keys(&self, keys: &[Vec<NativeInput>], pace: Option<f64>) -> Result<(), WindowsBackendError> {
        let Some(pause) = pace else {
            return self.send_exact(&keys.concat());
        };
        for key in keys {
            if self.typing_place_left() {
                return Err(failed("Место ввода изменилось во время замены; набрана только её часть"));
            }
            self.send_exact(key)?;
            self.clock.sleep(pause);
        }
        Ok(())
    }

    /// The Shift the user holds now by the hook's books, as the scan code of its key. The key-up of a Shift let go while a
    /// correction is typed is held back with the other keys, so the books still show it down until it is typed again.
    fn held_shift(&self) -> Option<u32> {
        let hook = lock(&self.hook);
        if hook.pressed.contains(VK_RSHIFT) {
            Some(SCAN_CODE_RIGHT_SHIFT)
        } else if hook.pressed.contains(VK_LSHIFT) || hook.pressed.contains(VK_SHIFT) {
            Some(SCAN_CODE_LEFT_SHIFT)
        } else {
            None
        }
    }

    /// Whether `stroke` types its character in `rendered_group` with Shift down: as it was typed, a letter turned the other
    /// way where Caps Lock is not as it was then.
    fn shifted_for(&self, stroke: &KeyEvent, rendered_group: i32) -> bool {
        let mut shifted = stroke.shift();
        if pystr::isalpha(stroke.character_for(rendered_group)) {
            shifted ^= stroke.caps_lock() != self.caps_lock.load(Ordering::Relaxed);
        }
        shifted
    }

    /// The place of typing is a field whose text service handles the keys sent to it late (`SLOW_INPUT_FIELD_CLASSES`).
    fn slow_input_field(&self) -> bool {
        self.api
            .selection_api()
            .is_some_and(|clipboard| SLOW_INPUT_FIELD_CLASSES.contains(&clipboard.window_class(self.input_place()).as_str()))
    }

    /// In a field that handles keys late (`slow_input_field`), one key of a correction whose character depends on Shift is
    /// typed as that character (`KEYEVENTF_UNICODE`) in its place among the keys, `typed` holding the keys of `parts` in
    /// their order (each a part's strokes and the group they are typed in, None for each stroke's own). Notepad of
    /// Windows 11 with its spell check on, right after the user's typing, handles such a burst tens of milliseconds late,
    /// and reads Shift and a character's text when it does: `rfr,` came out as `как.` in 10 of 10 tries, KeySwitch's
    /// Shift up again by then, and a Shift held 60 ms turned the letters before it into capitals (`КАК,`). One character
    /// among keys came out right every time (`как,`, `Фыва`); two in one burst came out both as the second (`ЖыЖв` for
    /// `ФыЖв`), the `привет llllo` of 0.76.0 (a virtual machine, 29.11.2026). So only one, and a sign before a letter: a
    /// wrong sign is another character, a capital typed small is the word still. A key the user typed again stays a key,
    /// which the engine reads as typing.
    fn one_as_character(&self, parts: [(&[KeyEvent], Option<i32>); 3], typed: &mut [Vec<Vec<NativeInput>>; 3]) {
        let held = self.held_shift();
        let mut chosen: Option<(usize, usize, Vec<NativeInput>, bool)> = None;
        for (part, (strokes, group)) in parts.into_iter().enumerate() {
            for (index, stroke) in strokes.iter().enumerate() {
                let rendered_group = group.unwrap_or(stroke.group);
                if held.is_none() && !self.shifted_for(stroke, rendered_group) {
                    continue;
                }
                let character = stroke.character_for(rendered_group);
                let Some(inputs) = character_inputs(character) else {
                    continue;
                };
                let sign = !pystr::isalpha(character);
                match chosen {
                    Some((_, _, _, true)) => {}
                    Some(_) if !sign => {}
                    _ => chosen = Some((part, index, inputs, sign)),
                }
            }
        }
        if let Some((part, index, inputs, _)) = chosen {
            typed[part][index] = inputs;
        }
    }

    /// The keys of one stroke. A capital typed while the user still holds Shift takes that Shift; a Shift of KeySwitch's own
    /// pressed and let go around it reached the window as extra Shift presses and let the held one go for it, and through a
    /// remote session (TeamViewer) the editor on the other computer opened its command palette in the middle of the word.
    /// A small letter typed under the held Shift has that very key let go for it and pressed again after it.
    fn stroke_inputs(&self, stroke: &KeyEvent, synthetic: bool, group: Option<i32>, held: Option<u32>) -> Vec<NativeInput> {
        let marks = |input: NativeInput| NativeInput { synthetic, replayed: !synthetic, ..input };
        let mut result = Vec::with_capacity(4);
        let shifted = self.shifted_for(stroke, group.unwrap_or(stroke.group));
        // Around the key: the Shift pressed before it, and its state after it.
        let around = match (shifted, held) {
            (true, None) => Some((true, SCAN_CODE_LEFT_SHIFT)),
            (false, Some(scan_code)) => Some((false, scan_code)),
            _ => None,
        };
        if let Some((pressed, scan_code)) = around {
            result.push(marks(NativeInput::scan(pressed, scan_code)));
        }
        // The slash of the numeric keypad is typed again as that key: by the scan code alone it is the main slash key,
        // which types a full stop in the Russian layout, while the engine knows this key for a slash in both layouts.
        // Sent with the extended flag, the code arrives as the keypad's key (probe of `KEYS_TYPED_BY_VIRTUAL_KEY`).
        let extended = stroke.key_name == KEYPAD_SLASH_KEY_NAME;
        result.push(marks(NativeInput { extended, ..NativeInput::scan(true, stroke.keycode) }));
        result.push(marks(NativeInput { extended, ..NativeInput::scan(false, stroke.keycode) }));
        if let Some((pressed, scan_code)) = around {
            result.push(marks(NativeInput::scan(!pressed, scan_code)));
        }
        result
    }

    fn send_exact(&self, inputs: &[NativeInput]) -> Result<(), WindowsBackendError> {
        if inputs.is_empty() {
            return Ok(());
        }
        let sent = self.api.send_inputs(inputs)?;
        if sent != inputs.len() {
            return Err(failed(format!(
                "SendInput отправил {sent} из {} событий; результат текста неизвестен; возможно, целевое приложение запущено с правами администратора",
                inputs.len()
            )));
        }
        // The window has these keys in its queue now, not in its text yet (`typed_until`). Keys sent one batch after
        // another are read one after another: the allowance of each begins where the one before ends.
        let now = self.clock.monotonic();
        let pending = f64::from_bits(self.typed_until.load(Ordering::Relaxed)).max(now);
        let allowance = inputs.len().to::<f64>() * WINDOWS_TYPED_EVENT_SETTLE_SECONDS;
        self.typed_until.store((pending + allowance).min(now + WINDOWS_TYPED_SETTLE_MAX_SECONDS).to_bits(), Ordering::Relaxed);
        Ok(())
    }

    /// The selected text: through UI Automation where the field offers it, through the clipboard where it does not.
    ///
    /// A console keeps out of both: typing there goes to the command line rather than over the selection.
    fn read_selection(&self, _application: &str, window: i64) -> Result<SelectedText, SelectionError> {
        let foreground = self.api.foreground_window();
        let clipboard = self.api.selection_api();
        if let Some(clipboard) = clipboard
            && CONSOLE_WINDOW_CLASSES.contains(&clipboard.window_class(foreground).as_str())
        {
            return Err(refused(RefusalReason::Terminal));
        }
        let field = if window != 0 { window } else { foreground };
        let clipboard = {
            let mut slot = lock(&self.selection_reader);
            let reader = self.uia_reader(&mut slot);
            if let Some(selected) = Self::uia_selection(reader, field)? {
                return Ok(selected);
            }
            let Some(clipboard) = clipboard else {
                return Err(refused(RefusalReason::Unsupported));
            };
            // Copying a selection that is not in a field would type the result into whatever has the keys: a web page
            // takes letters for its own shortcuts. A text caret, or an edit field UI Automation names, says it is a field.
            let mut field_found = clipboard.text_caret(foreground) || Self::uia_editable(reader, field);
            if !field_found && clipboard.window_class(foreground) == CHROMIUM_WINDOW_CLASS {
                let deadline = self.clock.monotonic() + SELECTION_ACCESSIBILITY_WAIT_SECONDS;
                while !field_found && self.clock.monotonic() < deadline {
                    self.clock.sleep(SELECTION_ACCESSIBILITY_POLL_SECONDS);
                    if let Some(selected) = Self::uia_selection(reader, field)? {
                        return Ok(selected);
                    }
                    field_found = Self::uia_editable(reader, field);
                }
            }
            if !field_found {
                return Err(refused(RefusalReason::NoCaret));
            }
            clipboard
        };
        self.copied_selection(clipboard)
    }

    fn uia_reader<'a>(&self, slot: &'a mut Option<Box<dyn SelectionReader>>) -> Option<&'a dyn SelectionReader> {
        if slot.is_none() {
            if let Ok(reader) = (self.selection_reader_factory)() { *slot = Some(reader) } else {
                // Without UI Automation (a refused COM call) the clipboard is the way left.
                log::info(LOGGER, "UI Automation недоступна для чтения выделения, выделение копируется");
                return None;
            }
        }
        slot.as_deref()
    }

    fn uia_selection(reader: Option<&dyn SelectionReader>, window: i64) -> Result<Option<SelectedText>, SelectionRefused> {
        let Some(reader) = reader else {
            return Ok(None);
        };
        match reader.read_selection(window) {
            Ok(selected) => Ok(selected),
            // UI Automation that sees no selection is not the last word: VS Code (Monaco's hidden textarea) and Notepad of
            // Windows 11 show UI Automation none while the program copies one, as the macOS backend found with Cmd+C. The
            // copy decides, and it changes nothing where there is truly nothing selected.
            Err(SelectionError::Refused(refusal))
                if matches!(refusal.reason, RefusalReason::NoSelection | RefusalReason::Unsupported) =>
            {
                Ok(None)
            }
            Err(SelectionError::Refused(refusal)) => Err(refusal),
            // A provider that fails tells no more than one that is missing.
            Err(SelectionError::Failed(_)) => Ok(None),
        }
    }

    fn uia_editable(reader: Option<&dyn SelectionReader>, window: i64) -> bool {
        reader.is_some_and(|reader| reader.focused_editable(window).unwrap_or(false))
    }

    /// Ask the clipboard until it answers or `deadline` passes: another program may hold it open for a moment.
    fn clipboard_call<T>(
        &self,
        mut call: impl FnMut() -> Result<Option<T>, WindowsBackendError>,
        deadline: f64,
    ) -> Result<Option<T>, WindowsBackendError> {
        loop {
            let answer = call()?;
            if answer.is_some() || self.clock.monotonic() >= deadline {
                return Ok(answer);
            }
            self.clock.sleep(SELECTION_CLIPBOARD_POLL_SECONDS);
        }
    }

    /// Give the clipboard back: asks until `write_clipboard` takes it or a fresh deadline passes; whether it did.
    fn put_back_clipboard(
        &self,
        clipboard: &dyn WindowsSelectionAPI,
        saved: &ClipboardContents,
    ) -> Result<bool, WindowsBackendError> {
        let deadline = self.clock.monotonic() + SELECTION_CLIPBOARD_TIMEOUT_SECONDS;
        let answer = self.clipboard_call(|| Ok(clipboard.write_clipboard(saved)?.then_some(())), deadline)?;
        Ok(answer.is_some())
    }

    /// The clipboard as it is, for a hotkey to put back: refused when it is busy or cannot be kept.
    fn borrow_clipboard(
        &self,
        clipboard: &dyn WindowsSelectionAPI,
        deadline: f64,
    ) -> Result<ClipboardContents, SelectionError> {
        let saved = self.clipboard_call(|| Ok(clipboard.read_clipboard(CLIPBOARD_SNAPSHOT_MAX_BYTES)), deadline)?;
        let Some(saved) = saved else {
            return Err(refused(RefusalReason::ClipboardBusy));
        };
        if !saved.complete {
            return Err(refused(RefusalReason::ClipboardUnrestorable));
        }
        Ok(saved)
    }

    /// Copy the selection with Ctrl+Insert and give the clipboard back what it held.
    ///
    /// Ctrl+Insert is the copy of Windows besides Ctrl+C ("Ctrl+C (or Ctrl+Insert): Copy the selected item", Keyboard
    /// shortcuts in Windows, Microsoft Support), and unlike Ctrl+C it is no interrupt: in a terminal program the console
    /// classes do not catch (mintty, `PuTTY`, a remote session) Ctrl+C with nothing selected stops the running program. The
    /// user's clipboard is kept before the copy, and the copy is waited for by the clipboard's sequence number: no change
    /// in time means nothing was selected (or the program does not copy with Ctrl+Insert), and the clipboard is then
    /// untouched. A clipboard that cannot be put back as it was is not borrowed at all. One that could not be put back
    /// after the copy is an error the status line reports, since the user's data is no longer on it.
    fn copied_selection(&self, clipboard: &dyn WindowsSelectionAPI) -> Result<SelectedText, SelectionError> {
        let deadline = self.clock.monotonic() + SELECTION_CLIPBOARD_TIMEOUT_SECONDS;
        let saved = self.borrow_clipboard(clipboard, deadline)?;
        let before = clipboard.clipboard_sequence();
        // Insert is an extended key: without the flag it is the keypad's 0, which types a digit under Num Lock.
        self.send_exact(&[
            NativeInput::key(true, VK_CONTROL),
            NativeInput::extended_key(true, VK_INSERT),
            NativeInput::extended_key(false, VK_INSERT),
            NativeInput::key(false, VK_CONTROL),
        ])?;
        while clipboard.clipboard_sequence() == before {
            if self.clock.monotonic() >= deadline {
                return Err(refused(RefusalReason::NoSelection));
            }
            self.clock.sleep(SELECTION_CLIPBOARD_POLL_SECONDS);
        }
        let text = self.clipboard_call(|| Ok(clipboard.clipboard_text(SELECTION_COMMAND_MAX_CHARACTERS + 1)), deadline)?;
        if !self.put_back_clipboard(clipboard, &saved)? {
            return Err(failed("Буфер обмена не удалось вернуть: в нём осталось скопированное выделение").into());
        }
        let Some(text) = text else {
            return Err(refused(RefusalReason::ClipboardBusy));
        };
        Ok(SelectedText { text, source: SOURCE_CLIPBOARD.to_owned() })
    }

    /// Type `replacement` over the selection as Unicode characters, then select it again where that is exact.
    ///
    /// Characters typed with `KEYEVENTF_UNICODE` need no layout, so every character the selection may hold is typed as it
    /// is; the layout moves to `final_group` afterwards. Shift+Left selects the result back, so that another press of a
    /// selection hotkey acts on it. A field that loses characters typed in a row (`SLOW_INPUT_FIELD_CLASSES`) gets the result
    /// pasted instead, where UI Automation can show it selected (`pasted_selection`).
    fn replace_selection(
        &self,
        _selected: &SelectedText,
        replacement: &str,
        final_group: Option<i32>,
    ) -> Result<bool, SelectionError> {
        let clipboard = self.api.selection_api();
        let field = self.input_place();
        // A key a character: both halves of a surrogate pair go together.
        let mut typed: Vec<Vec<NativeInput>> = replacement
            .chars()
            .map(|character| {
                let mut buffer = [0; 2];
                character
                    .encode_utf16(&mut buffer)
                    .iter()
                    .flat_map(|&unit| {
                        [true, false].map(|pressed| NativeInput { scan_code: u32::from(unit), unicode: true, ..NativeInput::new(pressed) })
                    })
                    .collect()
            })
            .collect();
        let steps = caret_steps(replacement);
        let mut reselect = Vec::new();
        if let Some(steps) = steps {
            reselect.push(vec![NativeInput::key(true, VK_SHIFT)]);
            for _ in 0..steps {
                reselect.push(vec![NativeInput::extended_key(true, VK_LEFT), NativeInput::extended_key(false, VK_LEFT)]);
            }
            reselect.push(vec![NativeInput::key(false, VK_SHIFT)]);
        }
        let _inject_inner = lock(&self.inject_lock);
        if let Some((hold_pointer_epoch, hold_window)) = self.holding_place()
            && self.input_place_changed(hold_pointer_epoch, hold_window)
        {
            return Err(refused(RefusalReason::FocusChanged));
        }
        // A selection copied rather than read through UI Automation is pasted there too: typed, it loses characters just
        // the same; UI Automation then may not confirm it, and the clipboard comes back after the full wait.
        let pasted_into = clipboard.filter(|clipboard| {
            steps.is_some() && SLOW_INPUT_FIELD_CLASSES.contains(&clipboard.window_class(field).as_str())
        });
        let reselected = if let Some(clipboard) = pasted_into {
            self.pasted_selection(clipboard, field, replacement, &reselect.concat())?
        } else {
            // One SendInput call keeps the events together: the user's keys cannot land among them. A window that sends
            // the keys on to another computer gets one key to a call, as a correction does (`type_keys`).
            typed.extend(reselect);
            self.type_keys(&typed, self.typing_pace())?;
            steps.is_some()
        };
        if let Some(final_group) = final_group {
            self.switch_group_inner(final_group)?;
        }
        Ok(reselected)
    }

    /// Paste `replacement` with Ctrl+V and select it back, then give the clipboard back what it held.
    ///
    /// The field takes the text when it handles Ctrl+V, at a moment nobody announces: the user's clipboard comes back once
    /// UI Automation shows the result selected, or after `SELECTION_PASTE_CONFIRM_SECONDS`, and only while it still holds the
    /// replacement (anything copied meanwhile is the user's). The replacement and the restored data are both kept out of
    /// the clipboard history (`write_clipboard`). A clipboard that cannot be put back as it was is not borrowed at all, and
    /// one that could not be put back is an error the status line reports. Says whether the result was seen selected.
    fn pasted_selection(
        &self,
        clipboard: &dyn WindowsSelectionAPI,
        field: i64,
        replacement: &str,
        reselect: &[NativeInput],
    ) -> Result<bool, SelectionError> {
        let deadline = self.clock.monotonic() + SELECTION_CLIPBOARD_TIMEOUT_SECONDS;
        let saved = self.borrow_clipboard(clipboard, deadline)?;
        let mut text_bytes = Vec::with_capacity((replacement.len() + 1) * 2);
        for unit in replacement.encode_utf16().chain([0]) {
            text_bytes.extend_from_slice(&unit.to_le_bytes());
        }
        let ours = ClipboardContents { formats: vec![(CF_UNICODETEXT, text_bytes)], complete: true };
        if self.clipboard_call(|| Ok(clipboard.write_clipboard(&ours)?.then_some(())), deadline)?.is_none() {
            return Err(refused(RefusalReason::ClipboardBusy));
        }
        let sequence = clipboard.clipboard_sequence();
        let shown = (|| -> Result<bool, WindowsBackendError> {
            let mut batch = vec![
                NativeInput::key(true, VK_CONTROL),
                NativeInput::key(true, VK_V),
                NativeInput::key(false, VK_V),
                NativeInput::key(false, VK_CONTROL),
            ];
            batch.extend_from_slice(reselect);
            self.send_exact(&batch)?;
            let mut slot = lock(&self.selection_reader);
            let reader = self.uia_reader(&mut slot);
            let confirm = self.clock.monotonic() + SELECTION_PASTE_CONFIRM_SECONDS;
            let mut shown = false;
            while !shown && self.clock.monotonic() < confirm {
                self.clock.sleep(SELECTION_CLIPBOARD_POLL_SECONDS);
                let result = Self::uia_selection(reader, field).unwrap_or(None);
                shown = result.is_some_and(|result| result.text == replacement);
            }
            Ok(shown)
        })();
        // In the Python this runs in a `finally`: a failure here takes the place of one above.
        let restored = clipboard.clipboard_sequence() != sequence || self.put_back_clipboard(clipboard, &saved)?;
        let shown = shown?;
        if !restored {
            return Err(failed("Буфер обмена не удалось вернуть: в нём остался вставленный текст").into());
        }
        Ok(shown)
    }

    /// The pair's own layout for `group`.
    fn layout_of_group(&self, group: i32) -> Result<i64, WindowsBackendError> {
        let list = self.layouts()?;
        usize::try_from(group)
            .ok()
            .and_then(|idx| list.get(idx))
            .map(|(_, hkl)| *hkl)
            .ok_or_else(|| failed("layout group index out of range"))
    }

    /// Switch the window's layout to `group` and wait for it to say so; whether the layout changed.
    fn switch_group_inner(&self, group: i32) -> Result<bool, WindowsBackendError> {
        let layout = self.layout_of_group(group)?;
        if self.group_for_layout(self.api.foreground_layout())? == group {
            return Ok(false);
        }
        // Keys this program has just typed are read by the window after a request posted now: the layout would change
        // under them. A third Pause pressed right after a conversion switched the layout 12 ms after the word was typed
        // again, and `ghbdtn` came out as `ghивет` (Windows 10, a candidate of 0.72.0, 12.11.2026).
        let typed_until = f64::from_bits(self.typed_until.load(Ordering::Relaxed));
        if typed_until > 0.0 {
            let unread = typed_until - self.clock.monotonic();
            if unread > 0.0 {
                self.clock.sleep(unread);
            }
        }
        if !self.api.request_layout(layout) {
            return Err(failed("Окно отклонило запрос смены раскладки"));
        }
        let asked = self.clock.monotonic();
        let deadline = asked + WINDOWS_LAYOUT_SWITCH_TIMEOUT_SECONDS;
        loop {
            let now = self.clock.monotonic();
            if now >= deadline {
                break;
            }
            if self.group_for_layout(self.api.foreground_layout())? == group {
                return Ok(true);
            }
            let fast = now - asked < LAYOUT_SWITCH_FAST_POLL_WINDOW_SECONDS;
            self.clock.sleep(if fast { LAYOUT_SWITCH_FAST_POLL_SECONDS } else { LAYOUT_SWITCH_POLL_SECONDS });
        }
        Err(BackendError::LayoutSwitchUnconfirmed { message: unconfirmed_message(&self.api.active_application()), group })
    }
}

/// The error of a layout the window in front did not take, naming its program: the status line shows it, and a user's
/// picture of it says where to look.
fn unconfirmed_message(application: &str) -> String {
    if application.is_empty() {
        "Приложение не подтвердило смену раскладки".to_owned()
    } else {
        format!("Приложение {application} не подтвердило смену раскладки")
    }
}

fn send_mask(api: &dyn WindowsAPI, mask: &[NativeInput]) {
    if let Err(error) = api.send_inputs(mask) {
        // The menu may open on the release; nothing else depends on the mask.
        log::info_with_error(LOGGER, "Клавиша-маска для Alt не отправлена", &error);
    }
}

#[cfg(test)]
#[path = "windows_backend_tests.rs"]
mod tests;
