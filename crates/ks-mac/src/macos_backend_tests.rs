//! `tests/test_macos_backend.py`: the decision half of the macOS backend over a fake of the system.

use std::sync::atomic::AtomicUsize;
use std::sync::Condvar;

use super::*;
use crate::macos_context::SelectionAfter;

const ABC: &str = "com.apple.keylayout.ABC";
const RUSSIAN: &str = "com.apple.keylayout.Russian";
const UKRAINIAN: &str = "com.apple.keylayout.Ukrainian";
const UKRAINIAN_PC: &str = "com.apple.keylayout.Ukrainian-PC";
const KEY_Z: u32 = 0x06;
const KEY_Q: u32 = 0x0C;

#[derive(Default)]
struct Board {
    changes: Mutex<i64>,
    contents: Mutex<Option<PasteboardContents>>,
    text: Mutex<String>,
    complete: bool,
    no_put: AtomicBool,
    no_write: AtomicBool,
    moved: AtomicBool,
    /// The plain text on the pasteboard, as `read_text` gives it.
    copied: Mutex<Option<String>>,
}

impl MacPasteboardAPI for Board {
    fn pasteboard_change_count(&self) -> i64 {
        *self.changes.lock().unwrap() + i64::from(self.moved.load(Ordering::SeqCst))
    }
    fn read_pasteboard(&self, _limit: usize) -> PasteboardContents {
        PasteboardContents { items: vec![vec![("public.utf8-plain-text".into(), b"mine".to_vec())]], complete: self.complete }
    }
    fn write_pasteboard(&self, contents: &PasteboardContents) -> bool {
        *self.contents.lock().unwrap() = Some(contents.clone());
        !self.no_write.load(Ordering::SeqCst)
    }
    fn put_text(&self, text: &str) -> Option<i64> {
        if self.no_put.load(Ordering::SeqCst) {
            return None;
        }
        *self.text.lock().unwrap() = text.to_owned();
        *self.changes.lock().unwrap() += 1;
        Some(*self.changes.lock().unwrap())
    }
    fn read_text(&self) -> Option<String> {
        self.copied.lock().unwrap().clone()
    }
}

struct FakeMac {
    /// The system's list; the user may change it while the program runs.
    sources: Mutex<Vec<String>>,
    /// How many times the list was read.
    listings: AtomicUsize,
    current: Mutex<String>,
    /// A switch the system accepts but never confirms.
    switch_ignored: AtomicBool,
    posted: Mutex<Vec<NativeInput>>,
    /// How many events of a post the system takes; None for all.
    take: Mutex<Option<usize>>,
    caps: AtomicBool,
    trusted: AtomicBool,
    window: AtomicU64,
    key_window: Mutex<KeyWindow>,
    tap: Mutex<Option<TapListener>>,
    tap_stopped: (Mutex<bool>, Condvar),
    tap_error: Mutex<Option<MacBackendError>>,
    enabled: AtomicUsize,
    board: Board,
    /// How many more posts the system takes; None for all.
    fails_after: Mutex<Option<usize>>,
    refuses_switch: AtomicBool,
    no_board: AtomicBool,
    /// Runs once after the next post, as the tap's answer to a key posted again does.
    after_post: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl FakeMac {
    fn new() -> Arc<FakeMac> {
        Arc::new(FakeMac {
            sources: Mutex::new(vec![ABC.into(), RUSSIAN.into()]),
            listings: AtomicUsize::new(0),
            current: Mutex::new(ABC.into()),
            switch_ignored: AtomicBool::new(false),
            posted: Mutex::new(Vec::new()),
            take: Mutex::new(None),
            caps: AtomicBool::new(false),
            trusted: AtomicBool::new(true),
            window: AtomicU64::new(10),
            key_window: Mutex::new(KeyWindow::Unknown),
            tap: Mutex::new(None),
            tap_stopped: (Mutex::new(false), Condvar::new()),
            tap_error: Mutex::new(None),
            enabled: AtomicUsize::new(0),
            board: Board { complete: true, ..Board::default() },
            fails_after: Mutex::new(None),
            refuses_switch: AtomicBool::new(false),
            no_board: AtomicBool::new(false),
            after_post: Mutex::new(None),
        })
    }

    fn posted(&self) -> Vec<NativeInput> {
        self.posted.lock().unwrap().clone()
    }
}

impl MacAPI for FakeMac {
    fn input_sources(&self) -> Result<Vec<String>, MacBackendError> {
        self.listings.fetch_add(1, Ordering::SeqCst);
        Ok(self.sources.lock().unwrap().clone())
    }
    fn current_input_source(&self) -> String {
        self.current.lock().unwrap().clone()
    }
    fn select_input_source(&self, identifier: &str) -> bool {
        // `TISSelectInputSource`: "the input source must be enabled".
        if self.refuses_switch.load(Ordering::SeqCst) || !self.sources.lock().unwrap().iter().any(|source| source == identifier) {
            return false;
        }
        if !self.switch_ignored.load(Ordering::SeqCst) {
            *self.current.lock().unwrap() = identifier.to_owned();
        }
        true
    }
    fn translate_key(&self, keycode: u32, state: u32, source: &str) -> String {
        let russian = source != ABC;
        let letter = match (keycode, russian) {
            (1, _) if source == UKRAINIAN || source == UKRAINIAN_PC => "і",
            (KEY_Z, false) => "z",
            (KEY_Z, true) => "я",
            (KEY_Q, false) => "q",
            (KEY_Q, true) => "й",
            (0x31, _) => " ",
            _ => return String::new(),
        };
        if state & (SHIFT_MASK | LOCK_MASK) != 0 { letter.to_uppercase() } else { letter.to_owned() }
    }
    fn post_inputs(&self, inputs: &[NativeInput]) -> usize {
        if let Some(left) = self.fails_after.lock().unwrap().as_mut() {
            if *left == 0 {
                return 0;
            }
            *left -= 1;
        }
        let count = self.take.lock().unwrap().map_or(inputs.len(), |limit| limit.min(inputs.len()));
        self.posted.lock().unwrap().extend_from_slice(&inputs[..count]);
        let after = self.after_post.lock().unwrap().take();
        if let Some(after) = after {
            after();
        }
        count
    }
    fn active_application(&self) -> String {
        "TextEdit".to_owned()
    }
    fn front_window(&self) -> (i64, i32) {
        let window = self.window.load(Ordering::SeqCst).bits::<i64>();
        (window, if window == 99 { 4242 } else { 1 })
    }
    fn key_window(&self, _process: i32) -> KeyWindow {
        *self.key_window.lock().unwrap()
    }
    fn current_process_id(&self) -> i32 {
        4242
    }
    fn input_anchor(&self) -> Option<ScreenAnchor> {
        None
    }
    fn caps_lock_enabled(&self) -> bool {
        self.caps.load(Ordering::SeqCst)
    }
    fn accessibility_trusted(&self, _prompt: bool) -> bool {
        self.trusted.load(Ordering::SeqCst)
    }
    fn open_accessibility_settings(&self) -> bool {
        true
    }
    fn layout_follows_window(&self) -> bool {
        false
    }
    fn run_event_tap(&self, listener: TapListener, ready: TapReady) -> Result<(), MacBackendError> {
        if let Some(error) = self.tap_error.lock().unwrap().clone() {
            return Err(error);
        }
        *self.tap.lock().unwrap() = Some(listener);
        ready();
        let (flag, signal) = &self.tap_stopped;
        let mut stopped = flag.lock().unwrap();
        while !*stopped {
            stopped = signal.wait(stopped).unwrap();
        }
        Ok(())
    }
    fn enable_event_tap(&self) {
        self.enabled.fetch_add(1, Ordering::SeqCst);
    }
    fn stop_event_tap(&self) {
        *self.tap_stopped.0.lock().unwrap() = true;
        self.tap_stopped.1.notify_all();
    }
    fn pasteboard(&self) -> Option<&dyn MacPasteboardAPI> {
        if self.no_board.load(Ordering::SeqCst) {
            return None;
        }
        Some(&self.board)
    }
}

/// A clock that moves only when slept on.
#[derive(Default)]
struct StepClock(Mutex<f64>);

impl Clock for StepClock {
    fn monotonic(&self) -> f64 {
        *self.0.lock().unwrap()
    }
    fn sleep(&self, seconds: f64) {
        *self.0.lock().unwrap() += seconds;
    }
}

fn backend(api: &Arc<FakeMac>) -> MacBackend {
    let parts = BackendParts { clock: Arc::new(StepClock::default()), ..BackendParts::default() };
    MacBackend::with_parts(api.clone(), parts)
}

fn collector() -> (KeyListener, Arc<Mutex<Vec<KeyEvent>>>) {
    let events = Arc::new(Mutex::new(Vec::new()));
    let sink = events.clone();
    (Arc::new(move |event| sink.lock().unwrap().push(event)), events)
}

fn native(pressed: bool, keycode: u32) -> NativeKeyEvent {
    NativeKeyEvent { pressed, keycode, timestamp: 5, ..NativeKeyEvent::default() }
}

/// A stroke of the engine: the key, its characters in both layouts, and the layout it was typed in.
fn stroke(keycode: u32, group: i32, state: u32) -> KeyEvent {
    let (english, russian) = match keycode {
        KEY_Z => ("z", "я"),
        KEY_Q => ("q", "й"),
        _ => (" ", " "),
    };
    let cased = |text: &str| if state & SHIFT_MASK != 0 { text.to_uppercase() } else { text.to_owned() };
    let characters = vec![cased(english), cased(russian)];
    KeyEvent {
        pressed: true,
        keycode,
        key_name: english.to_owned(),
        character: characters[group.to::<usize>()].clone(),
        characters,
        group,
        state,
        ..KeyEvent::default()
    }
}

fn injection(strokes: &[KeyEvent], target_group: i32) -> Injection<'_> {
    Injection { strokes, target_group, boundary: None, source_group: None, late: &[], trailing: &[], kept_tail: 0, erased: None, mode: "boundary" }
}

#[test]
fn a_modifier_is_down_by_its_own_side_bit_where_the_event_has_one() {
    let both_shifts = EVENT_FLAG_DEVICE_LEFT_SHIFT_BIT | EVENT_FLAG_DEVICE_RIGHT_SHIFT_BIT;
    assert!(modifier_pressed(MAC_VK_SHIFT, both_shifts));
    // The left Shift went up while the right one is held: the shared bit is still set, the left bit is not.
    assert!(!modifier_pressed(MAC_VK_SHIFT, EVENT_FLAG_SHIFT | EVENT_FLAG_DEVICE_RIGHT_SHIFT_BIT));
    assert!(modifier_pressed(MAC_VK_RIGHT_SHIFT, EVENT_FLAG_SHIFT | EVENT_FLAG_DEVICE_RIGHT_SHIFT_BIT));
    // No side bits at all: the shared bit decides.
    assert!(modifier_pressed(MAC_VK_COMMAND, EVENT_FLAG_COMMAND));
    assert!(!modifier_pressed(MAC_VK_COMMAND, 0));
    // Caps Lock is never a held key, whatever its flag says.
    assert!(!modifier_pressed(MAC_VK_CAPS_LOCK, crate::constants::EVENT_FLAG_ALPHA_SHIFT));
}

const EVENT_FLAG_DEVICE_LEFT_SHIFT_BIT: u64 = EVENT_FLAG_DEVICE_LEFT_SHIFT;
const EVENT_FLAG_DEVICE_RIGHT_SHIFT_BIT: u64 = crate::constants::EVENT_FLAG_DEVICE_RIGHT_SHIFT;

#[test]
fn the_layouts_are_chosen_by_what_a_key_types() {
    let translate = |keycode: u32, _: u32, source: &str| match (source, keycode) {
        ("us" | "british", MAC_SCRIPT_PROBE_KEYCODE) => "q".to_owned(),
        ("ua-pc", MAC_SCRIPT_PROBE_KEYCODE) => "й".to_owned(),
        ("ua-pc", 1) => "і".to_owned(),
        ("ru-win", MAC_SCRIPT_PROBE_KEYCODE) => "й".to_owned(),
        ("ru-win", 1) => "ы".to_owned(),
        _ => String::new(),
    };
    let sources: Vec<String> = ["emoji", "british", "us", "ua-pc", "ru-win", "british"].iter().map(|s| (*s).to_owned()).collect();
    assert_eq!(
        select_sources(&sources, &translate),
        Ok(vec![
            ("us".to_owned(), "british".to_owned()),
            ("ua".to_owned(), "ua-pc".to_owned()),
            ("ru".to_owned(), "ru-win".to_owned()),
        ])
    );
    let no_second: Vec<String> = vec!["us".to_owned()];
    assert!(select_sources(&no_second, &translate).is_err());
}

#[test]
fn a_layout_replaced_while_the_program_runs_is_found_again() {
    let api = FakeMac::new();
    *api.sources.lock().unwrap() = vec![ABC.into(), UKRAINIAN.into(), RUSSIAN.into()];
    let mac = backend(&api);
    mac.sources().unwrap();
    // Ukrainian – PC takes the place of Ukrainian, at another place of the list: the switch goes to the same language.
    *api.sources.lock().unwrap() = vec![ABC.into(), RUSSIAN.into(), UKRAINIAN_PC.into()];
    assert_eq!(mac.inner.switch_group_confirmed(1), Ok(()));
    assert_eq!(*api.current.lock().unwrap(), UKRAINIAN_PC);
    assert_eq!(mac.layout_codes(), ["us", "ru", "ua"]);
    assert_eq!(mac.current_group(), Ok(2));
    // Taken away with none in its place: the switch fails, and the next one knows the layouts there are.
    *api.sources.lock().unwrap() = vec![ABC.into(), RUSSIAN.into()];
    assert!(mac.switch_group(2).is_err());
    assert_eq!(mac.layout_codes(), ["us", "ru"]);
    // One macOS refuses all the same is an error.
    api.refuses_switch.store(true, Ordering::SeqCst);
    assert!(mac.switch_group(1).is_err());
}

#[test]
fn a_layout_added_while_the_program_runs_joins_the_list_when_it_is_picked() {
    let api = FakeMac::new();
    let mac = backend(&api);
    assert_eq!(mac.current_group(), Ok(0));
    api.sources.lock().unwrap().push(UKRAINIAN.into());
    UKRAINIAN.clone_into(&mut api.current.lock().unwrap());
    assert_eq!(mac.current_group(), Ok(2));
    assert_eq!(mac.layout_codes(), ["us", "ru", "ua"]);
    // An input method is no layout of the list: it is looked for once, not at every key.
    let before = api.listings.load(Ordering::SeqCst);
    "com.apple.inputmethod.Kotoeri".clone_into(&mut api.current.lock().unwrap());
    for _ in 0..5 {
        assert_eq!(mac.current_group(), Ok(0));
    }
    assert_eq!(api.listings.load(Ordering::SeqCst), before + 1);
    // With one layout left there is nothing to switch between, and the list known stands.
    *api.sources.lock().unwrap() = vec![ABC.into()];
    "com.apple.keylayout.French".clone_into(&mut api.current.lock().unwrap());
    assert_eq!(mac.current_group(), Ok(0));
    assert_eq!(mac.layout_codes().len(), 3);
}

#[test]
fn a_modifier_let_go_after_an_arrow_takes_no_fn_along() {
    let arrow = EVENT_FLAG_SECONDARY_FN | EVENT_FLAG_NUMERIC_PAD;
    // The release was made while the arrow's Fn was still among the flags of the session.
    assert_eq!(NativeInput::new(false, MAC_VK_SHIFT).flags(arrow | EVENT_FLAG_COMMAND), EVENT_FLAG_COMMAND);
    assert_eq!(NativeInput::new(false, MAC_VK_COMMAND).flags(arrow), 0);
    // The arrow itself keeps its own, and every key the flags of Shift and Command it goes out with.
    let back = NativeInput { shift: true, ..NativeInput::new(false, MAC_VK_LEFT_ARROW) };
    assert_eq!(back.flags(arrow), arrow | EVENT_FLAG_SHIFT | EVENT_FLAG_DEVICE_LEFT_SHIFT);
    assert_eq!(NativeInput::new(true, MAC_VK_SHIFT).flags(arrow), arrow);
    let paste = NativeInput { command: true, ..NativeInput::new(true, MAC_VK_ANSI_V) };
    assert_eq!(paste.flags(0), EVENT_FLAG_COMMAND | EVENT_FLAG_DEVICE_LEFT_COMMAND);
}

#[test]
fn keys_are_named_by_position_then_by_their_english_letter() {
    assert_eq!(key_name(MAC_VK_RETURN, ""), "Return");
    assert_eq!(key_name(MAC_VK_RIGHT_OPTION, "x"), "Alt_R");
    assert_eq!(key_name(KEY_Z, "Z"), "z");
    assert_eq!(key_name(0x2B, ","), "VK_2B");
    assert_eq!(key_name(0x7F, ""), "VK_7F");
    assert_eq!(key_name(0x2B, "я"), "VK_2B");
    // The function keys by their own names, as on the other systems: `F13` in a hotkey is this key.
    assert_eq!((key_name(MAC_VK_F1, ""), key_name(MAC_VK_F13, ""), key_name(MAC_VK_F20, "")), ("F1".to_owned(), "F13".to_owned(), "F20".to_owned()));
    assert!(key_name_exists("f13") && key_name_exists("k") && key_name_exists("7") && key_name_exists("page_up") && key_name_exists("vk_2b"));
    assert!(!key_name_exists("левый ctrl") && !key_name_exists("pause") && !key_name_exists("я") && !key_name_exists("kk"));
    assert!(!key_name_exists("vk_zz") && !key_name_exists("vk_2") && !key_name_exists("-") && !key_name_exists(""));
}

#[test]
fn the_probe_reports_the_permission_before_anything_else() {
    let api = FakeMac::new();
    api.trusted.store(false, Ordering::SeqCst);
    let probe = backend(&api).probe();
    assert!(!probe.available);
    assert_eq!((probe.error.as_str(), probe.current_group), (PERMISSION_MISSING_MESSAGE, -1));
    api.trusted.store(true, Ordering::SeqCst);
    *api.current.lock().unwrap() = RUSSIAN.to_owned();
    let probe = backend(&api).probe();
    assert!(probe.available);
    assert_eq!((probe.xkb_version.as_str(), probe.current_group, probe.record_version.as_str()), (format!("{ABC},{RUSSIAN}").as_str(), 1, "CGEventTap"));
}

#[test]
fn a_key_reaches_the_engine_with_both_layouts_and_the_modifiers_held() {
    let api = FakeMac::new();
    let backend = backend(&api);
    let (listener, events) = collector();
    backend.set_listener(Some(listener));
    assert!(!backend.handle_native(native(true, MAC_VK_SHIFT)));
    assert!(!backend.handle_native(native(true, KEY_Z)));
    let events = events.lock().unwrap();
    let key = &events[1];
    assert_eq!((key.key_name.as_str(), key.character.as_str(), key.group), ("z", "Z", 0));
    assert_eq!(key.characters, vec!["Z".to_owned(), "Я".to_owned()]);
    assert_eq!(key.state, SHIFT_MASK);
    assert!(!key.synthetic);
}

#[test]
fn a_name_does_not_follow_the_modifiers() {
    let api = FakeMac::new();
    let backend = backend(&api);
    let (listener, events) = collector();
    backend.set_listener(Some(listener));
    let _ = backend.handle_native(native(true, MAC_VK_CONTROL));
    let _ = backend.handle_native(native(true, KEY_Z));
    assert_eq!(events.lock().unwrap()[1].key_name, "z");
}

#[test]
fn the_state_carries_caps_lock_and_a_released_modifier_is_forgotten() {
    let api = FakeMac::new();
    let backend = backend(&api);
    api.caps.store(true, Ordering::SeqCst);
    let _ = backend.handle_native(native(true, MAC_VK_OPTION));
    assert_eq!(backend.inner.normalized_state(), LOCK_MASK | ALT_MASK);
    let _ = backend.handle_native(native(false, MAC_VK_OPTION));
    assert_eq!(backend.inner.normalized_state(), LOCK_MASK);
}

#[test]
fn a_pointer_press_is_an_event_of_its_own() {
    let api = FakeMac::new();
    let backend = backend(&api);
    let (listener, events) = collector();
    backend.set_listener(Some(listener));
    assert!(!backend.handle_native(NativeKeyEvent { pointer: true, pressed: true, timestamp: 9, ..NativeKeyEvent::default() }));
    let events = events.lock().unwrap();
    assert_eq!((events[0].key_name.as_str(), events[0].group, events[0].timestamp), ("Pointer", POINTER_EVENT_GROUP, 9));
    assert_eq!(backend.inner.pointer_epoch.load(Ordering::SeqCst), 1);
}

#[test]
fn a_scroll_is_reported_as_a_turn_and_moves_no_pointer_epoch() {
    let api = FakeMac::new();
    let backend = backend(&api);
    let scroll = NativeKeyEvent { event_type: EVENT_SCROLL_WHEEL, timestamp: 9, ..NativeKeyEvent::default() };
    // No listener yet: the turn goes nowhere.
    assert!(!backend.handle_native(scroll));
    let (listener, events) = collector();
    backend.set_listener(Some(listener));
    assert!(!backend.handle_native(scroll));
    let events = events.lock().unwrap();
    assert_eq!((events[0].key_name.as_str(), events[0].pressed, events[0].group, events[0].timestamp), ("Wheel", false, POINTER_EVENT_GROUP, 9));
    assert_eq!(backend.inner.pointer_epoch.load(Ordering::SeqCst), 0);
}

#[test]
fn a_tap_the_system_switched_off_is_switched_on_again() {
    let api = FakeMac::new();
    let backend = backend(&api);
    let swallowed = backend.handle_native(NativeKeyEvent { event_type: EVENT_TAP_DISABLED_BY_TIMEOUT, ..NativeKeyEvent::default() });
    assert!(!swallowed);
    assert_eq!((api.enabled.load(Ordering::SeqCst), backend.tap_revivals()), (1, 1));
}

#[test]
fn a_filtered_key_is_withheld_and_so_is_its_release() {
    let api = FakeMac::new();
    let backend = backend(&api);
    let (listener, events) = collector();
    backend.set_listener(Some(listener));
    backend.set_key_filter(Some(Arc::new(|event: &KeyEvent| if event.keycode == KEY_Z { KeyDisposition::Consume } else { KeyDisposition::Pass })));
    assert!(backend.handle_native(native(true, KEY_Z)));
    // The auto-repeat is withheld too, and the engine hears of it once.
    assert!(backend.handle_native(native(true, KEY_Z)));
    assert!(backend.handle_native(native(false, KEY_Z)));
    assert!(!backend.handle_native(native(false, KEY_Z)));
    assert!(!backend.handle_native(native(true, KEY_Q)));
    assert_eq!(events.lock().unwrap().len(), 4);
}

/// A press names the window in front as the tap answers it, as `focused_window` names it. A release, one of KeySwitch's
/// own keys, a click and a turn of the wheel name none.
#[test]
fn a_press_names_the_window_in_front() {
    let api = FakeMac::new();
    let backend = backend(&api);
    let (listener, events) = collector();
    backend.set_listener(Some(listener));
    let last = || events.lock().unwrap().last().cloned().unwrap();
    assert!(!backend.handle_native(native(true, KEY_Z)));
    assert_eq!((last().window, backend.focused_window().unwrap().window), (10, 10));
    api.window.store(99, Ordering::SeqCst);
    assert!(!backend.handle_native(native(false, KEY_Z)));
    assert_eq!(last().window, 0);
    assert!(!backend.handle_native(native(true, KEY_Z)));
    assert_eq!(last().window, 99);
    assert!(!backend.handle_native(NativeKeyEvent { injected: true, ..native(true, KEY_Z) }));
    assert!(last().synthetic && last().window == 0);
    assert!(!backend.handle_native(NativeKeyEvent { pointer: true, ..native(true, 0) }));
    assert_eq!((last().key_name.as_str(), last().window), (POINTER_KEY_NAME, 0));
    assert!(!backend.handle_native(NativeKeyEvent { event_type: EVENT_SCROLL_WHEEL, ..native(false, 0) }));
    assert_eq!(last().window, 0);
}

#[test]
fn the_backends_own_keys_are_never_filtered() {
    let api = FakeMac::new();
    let backend = backend(&api);
    backend.set_key_filter(Some(Arc::new(|_: &KeyEvent| KeyDisposition::Consume)));
    assert!(!backend.handle_native(NativeKeyEvent { injected: true, ..native(true, KEY_Z) }));
}

#[test]
fn keys_typed_during_a_correction_are_held_and_posted_again_as_replays() {
    let api = FakeMac::new();
    let backend = backend(&api);
    let (listener, events) = collector();
    backend.set_listener(Some(listener));
    backend.hold_input();
    assert!(backend.handle_native(native(true, KEY_Q)));
    assert!(backend.handle_native(native(false, KEY_Q)));
    assert!(events.lock().unwrap().is_empty());
    assert_eq!(backend.release_input(), Ok(2));
    assert_eq!(api.posted(), vec![NativeInput { replayed: true, ..NativeInput::new(true, KEY_Q) }, NativeInput { replayed: true, ..NativeInput::new(false, KEY_Q) }]);
    // Released: the next key goes through.
    assert!(!backend.handle_native(native(true, KEY_Q)));
}

#[test]
fn a_replayed_key_is_never_held() {
    let api = FakeMac::new();
    let backend = backend(&api);
    backend.hold_input();
    assert!(!backend.handle_native(NativeKeyEvent { replayed: true, ..native(true, KEY_Q) }));
}

#[test]
fn a_failed_repost_still_ends_the_hold() {
    let api = FakeMac::new();
    let backend = backend(&api);
    backend.hold_input();
    let _ = backend.handle_native(native(true, KEY_Q));
    *api.take.lock().unwrap() = Some(0);
    assert!(backend.release_input().is_err());
    assert!(!backend.handle_native(native(true, KEY_Q)));
}

#[test]
fn a_withheld_enter_is_delivered_once_and_the_text_behind_it_follows() {
    let api = FakeMac::new();
    let backend = backend(&api);
    let (listener, events) = collector();
    backend.set_listener(Some(listener));
    backend.set_key_filter(Some(Arc::new(|event: &KeyEvent| if event.keycode == MAC_VK_RETURN { KeyDisposition::Defer } else { KeyDisposition::Pass })));
    assert!(backend.handle_native(native(true, MAC_VK_RETURN)));
    assert!(events.lock().unwrap()[0].deferred);
    // Typed while the Enter waits: held, not lost.
    assert!(backend.handle_native(native(true, KEY_Z)));
    assert_eq!(backend.release_input(), Ok(0));
    assert_eq!(backend.complete_action(true), Ok(COMPLETED_ACTION_EVENT_COUNT));
    assert_eq!(
        api.posted(),
        vec![
            NativeInput::new(true, MAC_VK_RETURN),
            NativeInput::new(false, MAC_VK_RETURN),
            NativeInput { replayed: true, ..NativeInput::new(true, KEY_Z) },
        ]
    );
}

#[test]
fn a_withheld_enter_is_dropped_when_the_place_of_input_changed() {
    let api = FakeMac::new();
    let backend = backend(&api);
    backend.set_key_filter(Some(Arc::new(|event: &KeyEvent| if event.keycode == MAC_VK_RETURN { KeyDisposition::Defer } else { KeyDisposition::Pass })));
    let _ = backend.handle_native(native(true, MAC_VK_RETURN));
    api.window.store(11, Ordering::SeqCst);
    assert!(backend.complete_action(true).is_err());
    assert!(api.posted().is_empty());
    // Forgotten: the keyboard is free again.
    assert!(!backend.handle_native(native(true, KEY_Q)));
}

#[test]
fn a_correction_deletes_the_word_switches_the_layout_and_types_it_again() {
    let api = FakeMac::new();
    let backend = backend(&api);
    let strokes = [stroke(KEY_Z, 0, 0), stroke(KEY_Q, 0, 0)];
    let boundary = stroke(0x31, 0, 0);
    let held = backend.inject_correction(Injection { boundary: Some(&boundary), ..injection(&strokes, 1) });
    assert_eq!(held, Ok(0));
    assert_eq!(api.current_input_source(), RUSSIAN);
    let posted = api.posted();
    let keys: Vec<(bool, u32)> = posted.iter().map(|input| (input.pressed, input.keycode)).collect();
    // Three backspaces (two letters and the boundary), the two letters, the boundary.
    let expected: Vec<(bool, u32)> = [MAC_VK_BACKSPACE; 3]
        .iter()
        .flat_map(|key| [(true, *key), (false, *key)])
        .chain([(true, KEY_Z), (false, KEY_Z), (true, KEY_Q), (false, KEY_Q), (true, 0x31), (false, 0x31)])
        .collect();
    assert_eq!(keys, expected);
    assert!(posted.iter().all(|input| !input.replayed));
}

#[test]
fn a_capital_is_typed_with_the_shift_flag_on_the_key_itself() {
    let api = FakeMac::new();
    let backend = backend(&api);
    let strokes = [stroke(KEY_Z, 0, SHIFT_MASK)];
    backend.inject_correction(injection(&strokes, 1)).unwrap();
    let posted = api.posted();
    let tail = &posted[2..];
    assert_eq!(
        tail,
        &[
            NativeInput::new(true, MAC_VK_SHIFT),
            NativeInput { shift: true, ..NativeInput::new(true, KEY_Z) },
            NativeInput { shift: true, ..NativeInput::new(false, KEY_Z) },
            NativeInput::new(false, MAC_VK_SHIFT),
        ]
    );
}

#[test]
fn caps_lock_flips_what_the_shift_means_for_a_letter() {
    let api = FakeMac::new();
    api.caps.store(true, Ordering::SeqCst);
    let backend = backend(&api);
    // Typed with Caps Lock off and no Shift: with it on, the same key needs Shift to stay lower case... and a stroke that
    // was typed under Caps Lock needs none.
    let lower = stroke(KEY_Z, 0, 0);
    let under_caps = stroke(KEY_Z, 0, LOCK_MASK);
    let strokes = [lower, under_caps];
    backend.inject_correction(injection(&strokes, 1)).unwrap();
    let shifts: Vec<bool> = api.posted()[4..].iter().filter(|input| input.keycode == KEY_Z && input.pressed).map(|input| input.shift).collect();
    assert_eq!(shifts, vec![true, false]);
}

#[test]
fn a_typo_correction_erases_the_length_it_names() {
    let api = FakeMac::new();
    let backend = backend(&api);
    let strokes = [stroke(KEY_Z, 0, 0)];
    backend.inject_correction(Injection { erased: Some(3), ..injection(&strokes, 0) }).unwrap();
    let backspaces = api.posted().iter().filter(|input| input.keycode == MAC_VK_BACKSPACE && input.pressed).count();
    assert_eq!(backspaces, 3);
}

#[test]
fn keys_typed_after_the_word_are_typed_again_as_the_users_own() {
    let api = FakeMac::new();
    let backend = backend(&api);
    let strokes = [stroke(KEY_Z, 0, 0)];
    let late = [stroke(KEY_Q, 0, 0)];
    backend.inject_correction(Injection { late: &late, ..injection(&strokes, 1) }).unwrap();
    let posted = api.posted();
    let last = posted.last().unwrap();
    assert_eq!((last.keycode, last.replayed), (KEY_Q, true));
    let backspaces = posted.iter().filter(|input| input.keycode == MAC_VK_BACKSPACE && input.pressed).count();
    assert_eq!(backspaces, 2);
}

#[test]
fn a_kept_word_is_typed_in_its_own_layout_and_the_layout_stays_there() {
    let api = FakeMac::new();
    let backend = backend(&api);
    let strokes = [stroke(KEY_Z, 0, 0), stroke(KEY_Q, 0, 0)];
    backend.inject_correction(Injection { kept_tail: 1, source_group: Some(0), ..injection(&strokes, 1) }).unwrap();
    assert_eq!(api.current_input_source(), ABC);
    let mut bad = injection(&strokes, 1);
    bad.kept_tail = 1;
    assert!(backend.inject_correction(bad).is_err());
}

#[test]
fn bad_arguments_change_nothing() {
    let api = FakeMac::new();
    let backend = backend(&api);
    let strokes = [stroke(KEY_Z, 0, 0)];
    assert!(backend.inject_correction(injection(&strokes, 5)).is_err());
    assert!(backend.inject_correction(Injection { source_group: Some(7), ..injection(&strokes, 1) }).is_err());
    assert!(api.posted().is_empty());
}

#[test]
fn a_post_the_system_cut_short_is_an_error_naming_the_count() {
    let api = FakeMac::new();
    let backend = backend(&api);
    *api.take.lock().unwrap() = Some(1);
    let strokes = [stroke(KEY_Z, 0, 0)];
    let error = backend.inject_correction(injection(&strokes, 1)).unwrap_err();
    assert!(error.to_string().starts_with("macOS приняла 1 из "), "{error}");
}

#[test]
fn a_layout_the_system_never_confirms_is_reported_as_unconfirmed() {
    let api = FakeMac::new();
    api.switch_ignored.store(true, Ordering::SeqCst);
    let backend = backend(&api);
    let strokes = [stroke(KEY_Z, 0, 0)];
    let error = backend.inject_correction(injection(&strokes, 1)).unwrap_err();
    assert!(matches!(error, BackendError::LayoutSwitchUnconfirmed { group: 1, .. }), "{error:?}");
    assert!(api.posted().is_empty());
}

#[test]
fn the_place_of_input_must_not_change_between_the_hold_and_the_replacement() {
    let api = FakeMac::new();
    let backend = backend(&api);
    backend.hold_input();
    api.window.store(11, Ordering::SeqCst);
    let strokes = [stroke(KEY_Z, 0, 0)];
    let error = backend.inject_correction(injection(&strokes, 0)).unwrap_err();
    assert_eq!(error.to_string(), "Место ввода изменилось до замены; текст не изменён");
    // The hold ended with the failed correction.
    assert!(!backend.handle_native(native(true, KEY_Q)));
}

#[test]
fn the_group_follows_the_current_input_source() {
    let api = FakeMac::new();
    let backend = backend(&api);
    assert_eq!(backend.current_group(), Ok(0));
    backend.switch_group(1).unwrap();
    assert_eq!(backend.current_group(), Ok(1));
    *api.current.lock().unwrap() = "com.apple.keylayout.Other".to_owned();
    assert_eq!(backend.current_group(), Ok(0));
    assert!(backend.switch_group(2).is_err());
}

#[test]
fn the_focused_window_knows_whether_it_is_ours() {
    let api = FakeMac::new();
    let backend = backend(&api);
    assert_eq!(backend.focused_window(), Some(FocusInfo { window: 10, own: false, isolated_layout: false }));
    api.window.store(99, Ordering::SeqCst);
    assert!(backend.focused_window().unwrap().own);
    api.window.store(0, Ordering::SeqCst);
    assert_eq!(backend.focused_window(), None);
}

/// A browser's suggestions open above its window while the address is typed; the keys still go to the window below.
#[test]
fn a_popup_above_the_window_does_not_take_the_focus() {
    let api = FakeMac::new();
    let backend = backend(&api);
    let window = || backend.focused_window().unwrap().window;
    let answer = |answer| *api.key_window.lock().unwrap() = answer;
    answer(KeyWindow::Known(500));
    assert_eq!(window(), 500);
    api.window.store(11, Ordering::SeqCst);
    assert_eq!(window(), 500, "a popup on top is not another place");
    answer(KeyWindow::Busy);
    assert_eq!(window(), 500, "no answer is not another window");
    answer(KeyWindow::Known(501));
    assert_eq!(window(), 501);
    // A program that names no window is known by the topmost one, and nothing old is kept for it.
    answer(KeyWindow::Unknown);
    assert_eq!(window(), 11);
    answer(KeyWindow::Busy);
    assert_eq!(window(), 11);
    // Our own window is never asked about.
    answer(KeyWindow::Known(502));
    api.window.store(99, Ordering::SeqCst);
    assert_eq!(window(), 99);
}

#[test]
fn the_tap_starts_delivers_and_stops() {
    let api = FakeMac::new();
    let backend = backend(&api);
    let (listener, events) = collector();
    backend.start(listener).unwrap();
    assert!(backend.running());
    let tap = api.tap.lock().unwrap().clone().unwrap();
    assert!(!tap(native(true, KEY_Q)));
    assert_eq!(events.lock().unwrap().len(), 1);
    backend.stop();
    assert!(!backend.running());
}

#[test]
fn a_tap_that_cannot_start_is_an_error_and_not_running() {
    let api = FakeMac::new();
    *api.tap_error.lock().unwrap() = Some(failed("macOS отказала в перехвате клавиатуры"));
    let backend = backend(&api);
    let (listener, _events) = collector();
    assert_eq!(backend.start(listener), Err(failed("macOS отказала в перехвате клавиатуры")));
    assert!(!backend.running());
}

#[test]
fn the_permission_is_asked_for_and_its_pane_opened_while_it_is_missing() {
    let api = FakeMac::new();
    api.trusted.store(false, Ordering::SeqCst);
    let backend = backend(&api);
    assert!(!backend.permission_granted());
    assert!(!backend.request_permission());
    assert!(backend.open_permission_settings());
    api.trusted.store(true, Ordering::SeqCst);
    assert!(backend.request_permission());
}

/// A selection the test scripts: what `replace` answers and what the keyboard then sees.
struct FakeSelection {
    replace: Mutex<Option<Result<SelectionAfter, SelectionError>>>,
    caret: Option<(i64, i64)>,
    /// What the tree refuses the read with; None reads `ghbdtn`.
    read_refusal: Option<RefusalReason>,
}

impl SelectionAccess for FakeSelection {
    fn read(&self) -> Result<SelectedText, SelectionError> {
        if let Some(reason) = self.read_refusal {
            return Err(refused(reason));
        }
        Ok(SelectedText { text: "ghbdtn".to_owned(), source: "ax".to_owned() })
    }
    fn selected_range(&self, _selected: &str) -> Result<Option<(i64, i64)>, SelectionError> {
        Ok(Some((0, 6)))
    }
    fn caret_range(&self) -> Option<(i64, i64)> {
        self.caret
    }
    fn replace(&self, _selected: &str, _replacement: &str) -> Result<SelectionAfter, SelectionError> {
        self.replace.lock().unwrap().take().unwrap()
    }
}

fn selecting(api: &Arc<FakeMac>, replace: Result<SelectionAfter, SelectionError>, caret: Option<(i64, i64)>) -> MacBackend {
    let cell = Mutex::new(Some((replace, caret)));
    let factory: SelectionAccessFactory = Box::new(move || {
        let (replace, caret) = cell.lock().unwrap().take().unwrap();
        Box::new(FakeSelection { replace: Mutex::new(Some(replace)), caret, read_refusal: None })
    });
    let parts = BackendParts { clock: Arc::new(StepClock::default()), selection_access_factory: factory, ..BackendParts::default() };
    MacBackend::with_parts(api.clone(), parts)
}

/// A field whose tree refuses the read for `reason`, so that the selection is copied.
fn copying(api: &Arc<FakeMac>, reason: RefusalReason) -> MacBackend {
    let factory: SelectionAccessFactory = Box::new(move || {
        Box::new(FakeSelection { replace: Mutex::new(Some(Err(refused(RefusalReason::NotSettable)))), caret: None, read_refusal: Some(reason) })
    });
    let parts = BackendParts { clock: Arc::new(StepClock::default()), selection_access_factory: factory, ..BackendParts::default() };
    MacBackend::with_parts(api.clone(), parts)
}

/// The program answers the next post (the Cmd+C) by putting `text` on the pasteboard.
fn copies(api: &Arc<FakeMac>, text: &str) {
    let fake = api.clone();
    let text = text.to_owned();
    *api.after_post.lock().unwrap() = Some(Box::new(move || {
        *fake.board.changes.lock().unwrap() += 1;
        *fake.board.copied.lock().unwrap() = Some(text);
    }));
}

fn chord(keycode: u32) -> Vec<NativeInput> {
    vec![
        NativeInput::new(true, MAC_VK_COMMAND),
        NativeInput { command: true, ..NativeInput::new(true, keycode) },
        NativeInput { command: true, ..NativeInput::new(false, keycode) },
        NativeInput::new(false, MAC_VK_COMMAND),
    ]
}

fn selected() -> SelectedText {
    SelectedText { text: "ghbdtn".to_owned(), source: "ax".to_owned() }
}

#[test]
fn a_selection_the_field_keeps_selected_needs_no_keys() {
    let api = FakeMac::new();
    let backend = selecting(&api, Ok(SelectionAfter::Kept), None);
    assert_eq!(backend.read_selection("TextEdit", 10).unwrap().text, "ghbdtn");
    assert_eq!(backend.replace_selection(&selected(), "привет", Some(1)), Ok(true));
    assert!(api.posted().is_empty());
    assert_eq!(api.current_input_source(), RUSSIAN);
}

#[test]
fn a_caret_left_after_the_replacement_is_selected_back_with_shift_and_left() {
    let api = FakeMac::new();
    let backend = selecting(&api, Ok(SelectionAfter::CaretAfter), None);
    assert_eq!(backend.replace_selection(&selected(), "ab", None), Ok(true));
    let posted = api.posted();
    assert_eq!(posted.len(), 2 + 4);
    assert_eq!((posted[0], posted[5]), (NativeInput::new(true, MAC_VK_SHIFT), NativeInput::new(false, MAC_VK_SHIFT)));
    assert!(posted[1..5].iter().all(|input| input.keycode == MAC_VK_LEFT_ARROW && input.shift));
}

#[test]
fn a_replacement_that_cannot_be_counted_in_steps_is_left_unselected() {
    let api = FakeMac::new();
    let backend = selecting(&api, Ok(SelectionAfter::CaretAfter), None);
    assert_eq!(backend.replace_selection(&selected(), "a😀", None), Ok(false));
    assert!(api.posted().is_empty());
}

#[test]
fn a_field_that_cannot_be_written_gets_a_paste_and_gives_the_pasteboard_back() {
    let api = FakeMac::new();
    let refusal = Err(SelectionError::Refused(SelectionRefused::new(RefusalReason::NotSettable)));
    let backend = selecting(&api, refusal, Some((0, 0)));
    assert_eq!(backend.replace_selection(&selected(), "привет", None), Ok(false));
    assert_eq!(
        api.posted(),
        vec![
            NativeInput::new(true, MAC_VK_COMMAND),
            NativeInput { command: true, ..NativeInput::new(true, MAC_VK_ANSI_V) },
            NativeInput { command: true, ..NativeInput::new(false, MAC_VK_ANSI_V) },
            NativeInput::new(false, MAC_VK_COMMAND),
        ]
    );
    assert_eq!(*api.board.text.lock().unwrap(), "привет");
    assert_eq!(api.board.contents.lock().unwrap().as_ref().unwrap().items[0][0].1, b"mine".to_vec());
}

#[test]
fn a_pasteboard_that_cannot_be_given_back_is_not_borrowed() {
    let api = FakeMac::new();
    let mut fake = Arc::try_unwrap(api).ok().unwrap();
    fake.board.complete = false;
    let api = Arc::new(fake);
    let refusal = Err(SelectionError::Refused(SelectionRefused::new(RefusalReason::NotSettable)));
    let backend = selecting(&api, refusal, None);
    assert_eq!(backend.replace_selection(&selected(), "x", None), Err(refused(RefusalReason::ClipboardUnrestorable)));
    assert!(api.posted().is_empty());
}

#[test]
fn other_refusals_pass_through_untouched() {
    let api = FakeMac::new();
    let backend = selecting(&api, Err(refused(RefusalReason::FocusChanged)), None);
    assert_eq!(backend.replace_selection(&selected(), "x", None), Err(refused(RefusalReason::FocusChanged)));
}

#[test]
fn the_real_clock_moves_and_sleeps() {
    let clock = SystemClock::default();
    let first = clock.monotonic();
    clock.sleep(0.001);
    assert!(clock.monotonic() > first);
}

#[test]
fn a_mac_answers_for_itself() {
    let api = FakeMac::new();
    let mac = backend(&api);
    assert!(mac.swallows_hotkeys());
    assert!(mac.supports_selection());
    assert_eq!(mac.active_application(), api.active_application());
    let _ = mac.input_anchor();
    assert!(!mac.restore_window(None));
    assert!(!mac.keep_window_inactive(1));
    assert!(mac.sources().is_ok());
    let dynamic: Arc<dyn MacAPI> = api;
    assert!(MacBackend::new(Some(dynamic)).is_ok());
}

#[cfg(not(target_os = "macos"))]
#[test]
fn without_the_system_access_nothing_can_be_read_of_a_selection() {
    use crate::macos_context::{AccessibilityAPI as _, SelectionAccessibilityAPI as _};
    let access = default_selection_access();
    assert!(access.read().is_err());
    assert!(access.replace("a", "b").is_err());
    assert_eq!(access.caret_range(), None);
    let none = NoAccessibility;
    assert_eq!(none.focused_element(), 0);
    assert_eq!(none.string_attribute(0, "x"), None);
    assert_eq!(none.range_attribute(0, "x"), None);
    none.release(0);
    assert!(!none.attribute_settable(0, "x"));
    assert!(!none.set_string_attribute(0, "x", "y"));
}

/// A small generator with a fixed start: the walk is the same on every run.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit.to::<u64>()).to::<usize>()
    }
    fn of<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
    fn one_in(&mut self, odds: usize) -> bool {
        self.below(odds) == 0
    }
}

const WALK_KEYS: [u32; 12] = [KEY_Z, KEY_Q, MAC_VK_SHIFT, MAC_VK_CONTROL, MAC_VK_COMMAND, MAC_VK_OPTION, MAC_VK_CAPS_LOCK, 36, 48, 51, 49, 999];

fn walk_stroke(dice: &mut Dice) -> KeyEvent {
    let code = *dice.of(&[KEY_Z, KEY_Q, 49]);
    let mut made = stroke(code, *dice.of(&[0, 1]), *dice.of(&[0, 0, SHIFT_MASK]));
    made.group = *dice.of(&[0, 0, 1, 1, 1, -1, 5]);
    made
}

#[test]
fn a_long_walk_through_the_backend_stops_nowhere() {
    for seed in 1..=300_u64 {
        let mut dice = Dice(0x9e37_79b9_7f4a_7c15 ^ seed.wrapping_mul(0xbf58_476d_1ce4_e5b9));
        let api = FakeMac::new();
        let mac = backend(&api);
        for _ in 0..60 {
            let code = *dice.of(&WALK_KEYS);
            match dice.below(30) {
                0..=11 => {
                    let _ = mac.handle_native(native(true, code));
                    let _ = mac.handle_native(native(false, code));
                }
                12..=14 => {
                    let _ = mac.handle_native(native(true, code));
                }
                15 => {
                    let _ = mac.handle_native(NativeKeyEvent { injected: true, ..native(dice.one_in(2), code) });
                }
                16 => {
                    let _ = mac.handle_native(NativeKeyEvent { replayed: true, ..native(dice.one_in(2), code) });
                }
                17 => {
                    let _ = mac.handle_native(NativeKeyEvent { pointer: true, ..native(true, 0) });
                }
                18..=19 => mac.hold_input(),
                20 => {
                    let _ = mac.release_input();
                }
                21 => {
                    let _ = mac.complete_action(dice.one_in(2));
                }
                22 => {
                    let strokes: Vec<KeyEvent> = (0..dice.below(4)).map(|_| walk_stroke(&mut dice)).collect();
                    let trailing: Vec<KeyEvent> = (0..dice.below(2)).map(|_| walk_stroke(&mut dice)).collect();
                    let late: Vec<KeyEvent> = (0..dice.below(2)).map(|_| walk_stroke(&mut dice)).collect();
                    let boundary = dice.one_in(2).then(|| walk_stroke(&mut dice));
                    let _ = mac.inject_correction(Injection {
                        strokes: &strokes,
                        target_group: *dice.of(&[0, 1, -1, 7]),
                        boundary: boundary.as_ref(),
                        source_group: *dice.of(&[None, None, Some(0), Some(1), Some(-1), Some(9)]),
                        late: &late,
                        trailing: &trailing,
                        kept_tail: *dice.of(&[0, 0, 1, 9]),
                        erased: *dice.of(&[None, None, Some(1)]),
                        mode: "boundary",
                    });
                }
                23 => match dice.below(4) {
                    0 => mac.set_key_filter(Some(Arc::new(|event: &KeyEvent| if event.key_name == " " { KeyDisposition::Defer } else { KeyDisposition::Pass }))),
                    1 => mac.set_key_filter(Some(Arc::new(|_: &KeyEvent| KeyDisposition::Consume))),
                    2 => mac.set_key_filter(Some(Arc::new(|_: &KeyEvent| KeyDisposition::Defer))),
                    _ => mac.set_key_filter(None),
                },
                24 => api.window.store(*dice.of(&[0, 1, 2]), Ordering::SeqCst),
                25 => api.caps.store(dice.one_in(2), Ordering::SeqCst),
                26 => {
                    *api.take.lock().unwrap() = *dice.of(&[None, None, Some(0), Some(1)]);
                    api.switch_ignored.store(dice.one_in(40), Ordering::SeqCst);
                }
                27 => {
                    let _ = mac.switch_group(*dice.of(&[0, 1, -1, 9]));
                }
                _ => {
                    let _ = (mac.current_group(), mac.active_application(), mac.focused_window(), mac.probe(), mac.input_anchor());
                }
            }
        }
        let _ = mac.complete_action(false);
        let _ = mac.release_input();
    }
}

#[test]
fn starting_twice_is_starting_once_and_a_refused_thread_stops_it() {
    let api = FakeMac::new();
    let backend = backend(&api);
    let (listener, _) = collector();
    backend.inner.running.store(true, Ordering::Release);
    assert_eq!(backend.start(listener), Ok(()));
    assert!(backend.inner.spawn_failed(&std::io::Error::other("no threads")).to_string().contains("no threads"));
    assert!(!backend.inner.running.load(Ordering::Acquire));
    api.refuses_switch.store(true, Ordering::SeqCst);
    assert!(backend.switch_group(1).is_err());
}

#[test]
fn the_stop_of_a_tap_that_never_had_a_thread_or_is_its_own_thread_waits_for_nothing() {
    let api = FakeMac::new();
    let backend = backend(&api);
    backend.inner.running.store(true, Ordering::Release);
    backend.stop();
    assert!(!backend.inner.running.load(Ordering::Acquire));
    let (finished_sender, finished) = mpsc::channel::<()>();
    backend.inner.running.store(true, Ordering::Release);
    *lock(&backend.inner.thread) = Some(TapThread { id: thread::current().id(), finished });
    backend.stop();
    drop(finished_sender);
}

#[test]
fn a_tap_switched_off_by_the_person_is_switched_on_again_too() {
    let api = FakeMac::new();
    let backend = backend(&api);
    let mut event = native(true, KEY_Z);
    event.event_type = EVENT_TAP_DISABLED_BY_USER_INPUT;
    assert!(!backend.handle_native(event));
    assert_eq!(api.enabled.load(Ordering::SeqCst), 1);
}

#[test]
fn with_no_layouts_a_key_passes() {
    let api = FakeMac::new();
    api.sources.lock().unwrap().clear();
    let backend = backend(&api);
    assert!(!backend.handle_native(native(true, KEY_Z)));
}

#[test]
fn a_second_enter_posted_again_lets_only_the_key_ups_before_it_through() {
    let api = FakeMac::new();
    let backend = backend(&api);
    {
        let mut hold = lock(&backend.inner.hold);
        hold.holding = true;
        hold.held.push_back(native(true, MAC_VK_RETURN));
        hold.held.push_back(native(true, KEY_Q));
        hold.held.push_back(native(false, KEY_Z));
    }
    // The tap answers the Enter posted again by holding it back, with `z` still down from before it.
    let inner = backend.inner.clone();
    *api.after_post.lock().unwrap() = Some(Box::new(move || {
        let mut hold = lock(&inner.hold);
        hold.deferred_action = Some(native(true, MAC_VK_RETURN));
        hold.action_prior_keys = vec![KEY_Z];
    }));
    assert_eq!(backend.release_input(), Ok(2));
    let posted: Vec<(bool, u32)> = api.posted().iter().map(|input| (input.pressed, input.keycode)).collect();
    assert_eq!(posted, [(true, MAC_VK_RETURN), (false, KEY_Z)]);
    let hold = lock(&backend.inner.hold);
    assert!(hold.holding);
    assert_eq!(hold.held.len(), 1);
}

#[test]
fn a_post_that_fails_at_any_step_of_a_correction_is_an_error_and_ends_the_hold() {
    let strokes = [stroke(KEY_Z, 0, 0), stroke(KEY_Z, 0, 0)];
    let late = [stroke(KEY_Q, 0, 0)];
    let boundary = stroke(KEY_Q, 0, 0);
    for fails_after in 0..8 {
        for (keep, with_boundary) in [(0, false), (1, false), (0, true)] {
            let api = FakeMac::new();
            let backend = backend(&api);
            let (listener, _) = collector();
            backend.set_listener(Some(listener));
            backend.hold_input();
            // A key held for later: its post is the last thing a correction does.
            assert!(backend.handle_native(native(true, KEY_Q)));
            *api.fails_after.lock().unwrap() = Some(fails_after);
            let answer = backend.inject_correction(Injection { late: &late, kept_tail: keep, boundary: with_boundary.then_some(&boundary), ..injection(&strokes, 1) });
            assert!(answer.is_ok() || fails_after < 8, "{fails_after} {keep} {with_boundary}");
            if fails_after == 0 {
                assert!(answer.is_err());
            }
            assert!(!lock(&backend.inner.hold).holding);
        }
    }
}

#[test]
fn a_selection_is_not_replaced_after_the_input_moved() {
    let api = FakeMac::new();
    let backend = selecting(&api, Ok(SelectionAfter::Kept), None);
    backend.hold_input();
    api.window.store(11, Ordering::SeqCst);
    assert_eq!(
        backend.replace_selection(&selected(), "привет", None),
        Err(SelectionError::Refused(SelectionRefused::new(RefusalReason::FocusChanged)))
    );
    let _ = backend.release_input();
}

#[test]
fn a_paste_says_what_kept_the_pasteboard_from_coming_back() {
    let refused_field = || Err(SelectionError::Refused(SelectionRefused::new(RefusalReason::NotSettable)));
    // No pasteboard at all.
    let api = FakeMac::new();
    api.no_board.store(true, Ordering::SeqCst);
    assert!(selecting(&api, refused_field(), Some((0, 0))).replace_selection(&selected(), "привет", None).is_err());
    // The system took no text.
    let api = FakeMac::new();
    api.board.no_put.store(true, Ordering::SeqCst);
    assert!(selecting(&api, refused_field(), Some((0, 0))).replace_selection(&selected(), "привет", None).is_err());
    assert!(api.posted().is_empty());
    // The keys did not go.
    let api = FakeMac::new();
    *api.take.lock().unwrap() = Some(0);
    assert!(selecting(&api, refused_field(), Some((0, 0))).replace_selection(&selected(), "привет", None).is_err());
    // Something else was copied meanwhile: that is the person's, and it stays.
    let api = FakeMac::new();
    api.board.moved.store(true, Ordering::SeqCst);
    assert!(selecting(&api, refused_field(), Some((0, 0))).replace_selection(&selected(), "привет", None).is_ok());
    assert!(api.board.contents.lock().unwrap().is_none());
    // It could not be put back.
    let api = FakeMac::new();
    api.board.no_write.store(true, Ordering::SeqCst);
    assert!(selecting(&api, refused_field(), Some((0, 0))).replace_selection(&selected(), "привет", None).is_err());
}

#[test]
fn a_selection_the_tree_does_not_tell_is_copied_and_the_pasteboard_given_back() {
    for reason in [RefusalReason::Unsupported, RefusalReason::NoSelection] {
        let api = FakeMac::new();
        let backend = copying(&api, reason);
        copies(&api, "ghbdtn");
        let selected = backend.read_selection("Google Chrome", 10).unwrap();
        assert_eq!(selected, SelectedText { text: "ghbdtn".to_owned(), source: SOURCE_CLIPBOARD.to_owned() });
        assert_eq!(api.posted(), chord(MAC_VK_ANSI_C));
        assert_eq!(api.board.contents.lock().unwrap().as_ref().unwrap().items[0][0].1, b"mine".to_vec());
    }
}

#[test]
fn a_copy_that_changes_nothing_means_no_selection_and_leaves_the_pasteboard_alone() {
    let api = FakeMac::new();
    let backend = copying(&api, RefusalReason::Unsupported);
    assert_eq!(backend.read_selection("Slack", 10), Err(refused(RefusalReason::NoSelection)));
    assert_eq!(api.posted(), chord(MAC_VK_ANSI_C));
    assert!(api.board.contents.lock().unwrap().is_none());
}

#[test]
fn a_copy_is_not_tried_where_it_would_do_harm_or_cannot_be_undone() {
    // A secure field stays as the tree says.
    let api = FakeMac::new();
    assert_eq!(copying(&api, RefusalReason::SensitiveField).read_selection("Safari", 10), Err(refused(RefusalReason::SensitiveField)));
    // A terminal would get the paste on its command line.
    for terminal in ["Terminal", "iTerm2", "Термінал"] {
        assert_eq!(copying(&api, RefusalReason::Unsupported).read_selection(terminal, 10), Err(refused(RefusalReason::Terminal)));
    }
    // A pasteboard that could not be put back as it was.
    let mut fake = Arc::try_unwrap(FakeMac::new()).ok().unwrap();
    fake.board.complete = false;
    let incomplete = Arc::new(fake);
    assert_eq!(copying(&incomplete, RefusalReason::Unsupported).read_selection("Slack", 10), Err(refused(RefusalReason::ClipboardUnrestorable)));
    // No pasteboard: the tree's own refusal.
    let boardless = FakeMac::new();
    boardless.no_board.store(true, Ordering::SeqCst);
    assert_eq!(copying(&boardless, RefusalReason::NoSelection).read_selection("Slack", 10), Err(refused(RefusalReason::NoSelection)));
    assert!(api.posted().is_empty() && incomplete.posted().is_empty() && boardless.posted().is_empty());
}

#[test]
fn a_copy_whose_pasteboard_cannot_come_back_is_an_error() {
    let api = FakeMac::new();
    api.board.no_write.store(true, Ordering::SeqCst);
    let backend = copying(&api, RefusalReason::Unsupported);
    copies(&api, "ghbdtn");
    assert!(matches!(backend.read_selection("Slack", 10), Err(SelectionError::Failed(_))));
}

#[test]
fn a_copied_selection_is_pasted_over_and_selected_back() {
    let api = FakeMac::new();
    let backend = copying(&api, RefusalReason::Unsupported);
    let copied = SelectedText { text: "ghbdtn".to_owned(), source: SOURCE_CLIPBOARD.to_owned() };
    assert_eq!(backend.replace_selection(&copied, "привет", Some(1)), Ok(true));
    let posted = api.posted();
    assert_eq!(posted[..4], chord(MAC_VK_ANSI_V)[..]);
    assert_eq!(posted.len(), 4 + 2 + 2 * 6);
    assert!(posted[5..posted.len() - 1].iter().all(|input| input.keycode == MAC_VK_LEFT_ARROW && input.shift));
    assert_eq!(*api.board.text.lock().unwrap(), "привет");
    assert_eq!(api.board.contents.lock().unwrap().as_ref().unwrap().items[0][0].1, b"mine".to_vec());
    assert_eq!(api.current_input_source(), RUSSIAN);
}
