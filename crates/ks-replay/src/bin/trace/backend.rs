//! The backend and the field reader of a trace: each call is checked against the next one the Python made, and answered
//! with what the Python got.

use ks_cast::To as _;
use ks_backend::input_delay::{HookGap, InputDelayReport};
use ks_backend::selected_text::{RefusalReason, SelectedText, SelectionError, SelectionRefused};
use ks_backend::{BackendError, BackendProbe, FieldContext, FieldReader, FieldRole, FocusInfo, Injection, InputBackend, KeyEvent, KeyFilter, KeyListener, ScreenAnchor};
use ks_context::context_model::ContextPrediction;
use ks_context::flat_table::WeightTable;
use ks_context::{BeforeOrigin, ContextAction, ContextEvidence, ContextModel, TermTables};
use ks_engine::engine::{QueueItem, Shared};
use ks_lang::WordScore;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

pub(crate) fn key_value(event: &KeyEvent) -> Value {
    json!({"$key": [event.pressed, event.keycode, event.key_name, event.character, event.characters, event.group, event.state,
                    event.timestamp, event.synthetic, event.deferred, event.foreign]})
}

pub(crate) fn key_from(value: &Value) -> Option<KeyEvent> {
    let fields = value.get("$key")?.as_array()?;
    Some(KeyEvent {
        pressed: fields[0].as_bool()?,
        keycode: u32::try_from(fields[1].as_i64()?).ok()?,
        key_name: fields[2].as_str()?.to_owned(),
        character: fields[3].as_str()?.to_owned(),
        characters: fields[4].as_array()?.iter().filter_map(|item| item.as_str().map(str::to_owned)).collect(),
        group: i32::try_from(fields[5].as_i64()?).ok()?,
        state: u32::try_from(fields[6].as_i64()?).ok()?,
        timestamp: fields[7].as_i64()?,
        synthetic: fields[8].as_bool()?,
        deferred: fields[9].as_bool()?,
        foreign: fields[10].as_bool()?,
        // A trace was recorded before a hook told the window of a key.
        window: 0,
    })
}

pub(crate) const REASONS: [RefusalReason; 20] = [
    RefusalReason::Disabled, RefusalReason::OwnWindow, RefusalReason::ExcludedApplication, RefusalReason::SensitiveField,
    RefusalReason::Unsupported, RefusalReason::NoSelection, RefusalReason::MultipleSelection, RefusalReason::ReadOnly,
    RefusalReason::TooLong, RefusalReason::LineBreaks, RefusalReason::Untypeable, RefusalReason::Terminal,
    RefusalReason::ClipboardBusy, RefusalReason::ClipboardUnrestorable, RefusalReason::NotSettable, RefusalReason::FocusChanged,
    RefusalReason::ReleaseTimeout, RefusalReason::NoLayout, RefusalReason::EmptyResult, RefusalReason::NoCaret,
];

/// What the entry in progress is answered from.
pub(crate) struct Tape {
    pub calls: Vec<Value>,
    pub at: usize,
    pub difference: Option<(String, String)>,
    pub status: String,
    pub clock: Arc<AtomicU64>,
    pub shared: Weak<Shared>,
    /// The last answer of each pure read.
    pub pure: Vec<(String, Value)>,
    /// The first answer of each pure read in the whole trace, for an engine that asks before the Python did.
    pub future: Vec<(String, Value)>,
    /// The entry in progress takes the press of a quote key (`quote_pressed`).
    pub quote_press: bool,
    /// The last read of the window in front found another window than the read before it: the Rust engine reads the
    /// layout of the window it has come to there (`EngineCore::adopt_window_layout`), and the Python did not.
    pub window_moved: bool,
    /// That read of the layout found none in a trace that never read a layout: the backend answers it as a layout that
    /// cannot be read (`current_group`).
    pub layout_unread: bool,
}

/// Whether the keys an entry takes hold the press of a quote key: there the Rust engine reads the field to see whether
/// the quote may begin a mention (`EngineCore::mention_place`), and the Python never did.
pub(crate) fn quote_pressed(keys: impl IntoIterator<Item = KeyEvent>) -> bool {
    keys.into_iter().any(|event| event.pressed && event.character == "\"")
}

impl Tape {
    pub(crate) fn new(clock: Arc<AtomicU64>, status: String) -> Tape {
        Tape { calls: Vec::new(), at: 0, difference: None, status, clock, shared: Weak::new(), pure: Vec::new(), future: Vec::new(), quote_press: false, window_moved: false, layout_unread: false }
    }

    /// Whether a read of the field the Rust engine makes now has none of the Python's to answer it: the press of a quote,
    /// and the Python's next call no read of the field. Answered with no field, the engine decides from the keys, as the
    /// Python did, and the rest of the trace is compared as before. The reads of the field at a quote are checked by the
    /// engine's own tests (`telegram_quotes`).
    pub(crate) fn unrecorded_quote_read(&self) -> bool {
        self.quote_press && !self.next_is(FIELD_READ)
    }

    /// Notes the first answer of each pure read in a list of entries.
    pub(crate) fn look_ahead(&mut self, calls: &[Value]) {
        for call in calls {
            let method = call["m"].as_str().unwrap_or("");
            if is_pure(method) && !self.future.iter().any(|(name, _)| name == method) {
                self.future.push((method.to_owned(), pure_answer(call)));
            }
        }
    }

    pub(crate) fn load(&mut self, calls: &[Value]) {
        self.calls = calls.to_vec();
        self.at = 0;
    }

    fn note(&mut self, cause: String, detail: String) {
        if self.difference.is_none() {
            self.difference = Some((cause, detail));
        }
    }

    /// Reader calls no reader trait has (`close`, the diagnostics) belong to the platform reader, which a trace does not run.
    fn skip_foreign(&mut self) {
        while self.reader_call() == Some(false) {
            self.at += 1;
        }
    }

    /// Whether the call at hand is the field reader's: Some(true) for a read of the field, Some(false) for another of its
    /// calls; None for one of the backend's, or for none left.
    fn reader_call(&self) -> Option<bool> {
        self.calls.get(self.at).and_then(|call| (call["o"] == "r").then(|| call["m"] == FIELD_READ))
    }

    /// The reads of the field the Python made and the Rust engine did not: a read of the field changes nothing, and the
    /// Rust engine reads the field less often (the later letters of a word take the field an early switch read at an
    /// earlier letter of it). A read the Rust engine makes is still answered in its place, and one the Python never made
    /// is a difference. The time a fake moved while it answered passes as it did.
    fn skip_field_reads(&mut self) {
        while self.at_field_read() {
            let call = self.calls[self.at].clone();
            self.follow_clock(&call);
            self.at += 1;
            self.skip_foreign();
        }
    }

    fn at_field_read(&self) -> bool {
        self.reader_call() == Some(true)
    }

    /// Remembers a pure read's answer; a changed one the Rust engine would not have looked at is a difference.
    fn pass_pure(&mut self) {
        let call = self.calls[self.at].clone();
        let method = call["m"].as_str().unwrap_or("").to_owned();
        let answer = pure_answer(&call);
        if let Some(known) = self.pure.iter().find(|(name, _)| *name == method)
            && known.1 != answer
            && self.difference.is_none()
        {
            self.note(format!("{method} changed and the Rust engine did not read it"), format!("was {}; now {}", compact(&known.1), compact(&answer)));
        }
        self.remember(&method, answer);
        self.follow_clock(&call);
        self.at += 1;
    }

    /// A fake may move the test's clock while it answers.
    fn follow_clock(&self, call: &Value) {
        if let Some(clock) = call.get("c").and_then(Value::as_f64) {
            self.clock.store(clock.to_bits(), Ordering::Relaxed);
        }
    }

    fn remember(&mut self, method: &str, answer: Value) {
        match self.pure.iter_mut().find(|(name, _)| name == method) {
            Some(known) => known.1 = answer,
            None => self.pure.push((method.to_owned(), answer)),
        }
    }

    /// The Python calls the Rust engine did not make, when the entry is over.
    pub(crate) fn leftover(&mut self) -> Option<String> {
        self.skip_foreign();
        while self.calls.get(self.at).is_some_and(|call| is_pure(call["m"].as_str().unwrap_or(""))) || self.at_field_read() {
            if self.at_field_read() {
                self.skip_field_reads();
            } else {
                self.pass_pure();
                self.skip_foreign();
            }
        }
        let call = self.calls.get(self.at)?;
        Some(format!("{} {}", call["m"].as_str().unwrap_or("?"), compact(&call["a"])))
    }

    fn take(&mut self, origin: &str, method: &str, args: Value) -> Option<Value> {
        if self.difference.is_some() {
            return None;
        }
        self.skip_foreign();
        if is_pure(method) {
            // A pure read has no effect: what counts is the answer, not how many times either engine asked.
            let after_move = method == LAYOUT_READ && std::mem::take(&mut self.window_moved);
            let mut ahead = self.at;
            while self.calls.get(ahead).is_some_and(|call| call["m"] != method && is_pure(call["m"].as_str().unwrap_or(""))) {
                ahead += 1;
            }
            if self.calls.get(ahead).is_none_or(|call| call["m"] != method) {
                let known = self.pure.iter().find(|(name, _)| name == method).map(|(_, answer)| answer.clone());
                return if let Some(answer) = known.or_else(|| self.first_read(method)) {
                    Some(answer)
                } else if after_move {
                    // The layout of the window the engine has come to, in a trace that never read a layout: answered as a
                    // layout that cannot be read (`current_group`), the look takes nothing, and the layout comes from the
                    // key as it did in the Python. The look itself is checked by the engine's own tests (`guards.rs`).
                    self.layout_unread = true;
                    None
                } else {
                    self.note(format!("{method} read where the Python never read it"), String::new());
                    None
                };
            }
            while self.at < ahead {
                self.pass_pure();
            }
            let call = self.calls[self.at].clone();
            let answer = pure_answer(&call);
            if method == WINDOW_READ {
                self.window_moved = self.pure.iter().any(|(name, known)| name == method && *known != answer);
            }
            self.remember(method, answer);
            self.follow_clock(&call);
            self.at += 1;
            return Some(call);
        }
        let field_read = origin == "r" && method == FIELD_READ;
        loop {
            while self.calls.get(self.at).is_some_and(|call| is_pure(call["m"].as_str().unwrap_or(""))) {
                self.pass_pure();
                self.skip_foreign();
                if self.difference.is_some() {
                    return None;
                }
            }
            if field_read || !self.at_field_read() {
                break;
            }
            self.skip_field_reads();
        }
        let Some(call) = self.calls.get(self.at).cloned() else {
            self.note(format!("extra call {method}"), format!("the Rust engine called {method} {}, the Python made no more calls", compact(&args)));
            return None;
        };
        if call["m"] != method || call["o"] != origin {
            self.note(
                format!("call {} expected, {method} made", call["m"].as_str().unwrap_or("?")),
                format!("python {} {}; rust {method} {}", call["m"].as_str().unwrap_or("?"), compact(&call["a"]), compact(&args)),
            );
            return None;
        }
        let mut recorded = call["a"].clone();
        if method == "inject_correction" {
            // The arguments the Python leaves at their defaults.
            for (name, default) in [("source_group", json!(null)), ("late", json!([])), ("trailing", json!([])), ("kept_tail", json!(0)), ("erased", json!(null))] {
                if recorded.get(name).is_none() {
                    recorded[name] = default;
                }
            }
        }
        if let Some((path, a, b)) = super::compare::first_difference(&recorded, &args, "") {
            self.note(format!("arguments of {method}{}", super::run::general(&path)), format!("at {path}: python {}; rust {}; whole call: python {}; rust {}", compact(&a), compact(&b), compact(&recorded), compact(&args)));
            return None;
        }
        self.at += 1;
        self.follow_clock(&call);
        if let Some(status) = call.get("status").and_then(Value::as_str) {
            status.clone_into(&mut self.status);
        }
        Some(call)
    }

    /// Whether the next call the Python made, past its pure reads, is this one: a test may give its fake the method
    /// after the engine was built.
    pub(crate) fn next_is(&self, method: &str) -> bool {
        self.calls[self.at.min(self.calls.len())..]
            .iter()
            .find(|call| !is_pure(call["m"].as_str().unwrap_or("")) && (call["o"] != "r" || call["m"] == "read"))
            .is_some_and(|call| call["m"] == method)
    }

    fn first_read(&self, method: &str) -> Option<Value> {
        self.future.iter().find(|(name, _)| name == method).map(|(_, answer)| answer.clone())
    }
}

const PURE_READS: [&str; 3] = ["active_application", WINDOW_READ, LAYOUT_READ];

/// The backend's read of the window in front, as a trace names its method.
const WINDOW_READ: &str = "focused_window";

/// The backend's read of the layout, as a trace names its method.
const LAYOUT_READ: &str = "current_group";

/// The field reader's read of the field, as a trace names its method.
const FIELD_READ: &str = "read";

fn is_pure(method: &str) -> bool {
    PURE_READS.contains(&method)
}

/// A recorded read with only what the engine gets from it.
fn pure_answer(call: &Value) -> Value {
    match call.get("x") {
        Some(error) => json!({"x": error}),
        None => json!({"r": call["r"]}),
    }
}

pub(crate) fn compact(value: &Value) -> String {
    let text = value.to_string();
    if text.chars().count() > 600 { format!("{}…", text.chars().take(600).collect::<String>()) } else { text }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Capabilities {
    pub take_unseen_input: bool,
    pub take_input_delay: bool,
    pub take_hook_gap: bool,
    pub input_anchor: bool,
    pub restore_window: bool,
    pub keep_window_inactive: bool,
    pub selection: bool,
    pub erases_any_length: bool,
    pub swallows_hotkeys: bool,
}

pub(crate) struct TraceBackend {
    pub tape: Arc<Mutex<Tape>>,
    pub capabilities: Capabilities,
}

fn error_of(call: &Value) -> Option<BackendError> {
    let error = call.get("x")?;
    let message = error["message"].as_str().unwrap_or("").to_owned();
    Some(match (error["type"].as_str(), error.get("group").and_then(Value::as_i64)) {
        (Some("LayoutSwitchUnconfirmed"), Some(group)) => BackendError::LayoutSwitchUnconfirmed { message, group: group.to::<i32>() },
        _ => BackendError::Failed(message),
    })
}

fn selection_error_of(call: &Value) -> Option<SelectionError> {
    let error = call.get("x")?;
    if let Some(reason) = error.get("reason").and_then(Value::as_str)
        && let Some(reason) = REASONS.iter().find(|item| item.as_str() == reason)
    {
        return Some(SelectionRefused::new(*reason).into());
    }
    error_of(call).map(SelectionError::Failed)
}

impl TraceBackend {
    fn lock(&self) -> MutexGuard<'_, Tape> {
        self.tape.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The next call, with what the fake backend did to the engine while the engine waited for it.
    fn call(&self, method: &str, args: Value) -> Option<Value> {
        let (call, shared) = {
            let mut tape = self.lock();
            (tape.take("b", method, args), tape.shared.upgrade())
        };
        let call = call?;
        if let (Some(during), Some(shared)) = (call.get("d").and_then(Value::as_array), shared) {
            for what in during {
                if let Some(event) = what.get("enqueue").and_then(key_from) {
                    shared.enqueue(event);
                } else if let Some(event) = what.get("put").and_then(key_from) {
                    shared.put_nowait(QueueItem::Key(Arc::new(event)));
                } else if let Some(event) = what.get("consumes").and_then(key_from) {
                    let answer = super::compare::disposition_value(shared.consumes_key(&event));
                    if what["r"] != answer {
                        self.lock().note("consumes_key during a call".to_owned(), format!("python {}; rust {answer}", compact(&what["r"])));
                    }
                }
            }
        }
        Some(call)
    }

    fn int_answer(&self, method: &str, args: Value) -> Result<i32, BackendError> {
        let Some(call) = self.call(method, args) else { return Ok(0) };
        if let Some(error) = error_of(&call) {
            return Err(error);
        }
        Ok((call["r"].as_i64().unwrap_or(0)).to::<i32>())
    }

    /// A call the Python may raise from while the trait says it cannot: the difference is the port's.
    fn no_failure(&self, method: &str, call: &Value) {
        if let Some(error) = call.get("x") {
            self.lock().note(format!("{method} cannot fail in the port"), compact(error));
        }
    }
}

fn keys_value(keys: &[KeyEvent]) -> Value {
    Value::Array(keys.iter().map(key_value).collect())
}

impl InputBackend for TraceBackend {
    fn start(&self, _listener: KeyListener) -> Result<(), BackendError> {
        let Some(call) = self.call("start", json!([{"$callable": "enqueue"}])) else { return Ok(()) };
        error_of(&call).map_or(Ok(()), Err)
    }

    fn set_key_filter(&self, predicate: Option<KeyFilter>) {
        let args = if predicate.is_some() { json!([{"$callable": "consumes_key"}]) } else { json!([null]) };
        self.call("set_key_filter", args);
    }

    fn hold_input(&self) {
        if let Some(call) = self.call("hold_input", json!([])) {
            self.no_failure("hold_input", &call);
        }
    }

    fn try_hold_input(&self) -> Result<(), BackendError> {
        let Some(call) = self.call("hold_input", json!([])) else { return Ok(()) };
        error_of(&call).map_or(Ok(()), Err)
    }

    fn release_input(&self) -> Result<i32, BackendError> {
        self.int_answer("release_input", json!([]))
    }

    fn complete_action(&self, deliver: bool) -> Result<i32, BackendError> {
        self.int_answer("complete_action", json!([deliver]))
    }

    fn stop(&self) {
        if let Some(call) = self.call("stop", json!([])) {
            self.no_failure("stop", &call);
        }
    }

    fn close(&self) {
        if let Some(call) = self.call("close", json!([])) {
            self.no_failure("close", &call);
        }
    }

    fn current_group(&self) -> Result<i32, BackendError> {
        let answer = self.int_answer(LAYOUT_READ, json!([]));
        if std::mem::take(&mut self.lock().layout_unread) {
            return Err(BackendError::Failed("the trace read no layout".to_owned()));
        }
        answer
    }

    fn switch_group(&self, group: i32) -> Result<(), BackendError> {
        let Some(call) = self.call("switch_group", json!([group])) else { return Ok(()) };
        error_of(&call).map_or(Ok(()), Err)
    }

    fn active_application(&self) -> String {
        let Some(call) = self.call("active_application", json!([])) else { return String::new() };
        self.no_failure("active_application", &call);
        call["r"].as_str().unwrap_or("").to_owned()
    }

    fn focused_window(&self) -> Option<FocusInfo> {
        let call = self.call("focused_window", json!([]))?;
        self.no_failure("focused_window", &call);
        let answer = &call["r"];
        Some(FocusInfo {
            window: answer.get("window")?.as_i64()?,
            own: answer["own"].as_bool().unwrap_or(false),
            isolated_layout: answer["isolated_layout"].as_bool().unwrap_or(false),
        })
    }

    fn probe(&self) -> BackendProbe {
        let Some(call) = self.call("probe", json!([])) else { return BackendProbe::default() };
        let answer = &call["r"];
        let text = |name: &str| answer[name].as_str().unwrap_or("").to_owned();
        BackendProbe {
            available: answer["available"].as_bool().unwrap_or(false),
            session_type: text("session_type"),
            display: text("display"),
            record_version: text("record_version"),
            xtest_version: text("xtest_version"),
            xkb_version: text("xkb_version"),
            current_group: (answer["current_group"].as_i64().unwrap_or(0)).to::<i32>(),
            error: text("error"),
        }
    }

    fn inject_correction(&self, injection: Injection<'_>) -> Result<i32, BackendError> {
        let args = json!({
            "strokes": keys_value(injection.strokes),
            "target_group": injection.target_group,
            "boundary": injection.boundary.map(key_value),
            "source_group": injection.source_group,
            "late": keys_value(injection.late),
            "trailing": keys_value(injection.trailing),
            "kept_tail": injection.kept_tail,
            "erased": injection.erased,
        });
        self.int_answer("inject_correction", args)
    }

    fn erases_any_length(&self) -> bool {
        self.capabilities.erases_any_length
    }

    fn swallows_hotkeys(&self) -> bool {
        self.capabilities.swallows_hotkeys
    }

    fn take_unseen_input(&self) -> Result<Option<i64>, BackendError> {
        if !self.capabilities.take_unseen_input && !self.lock().next_is("take_unseen_input") {
            return Ok(None);
        }
        let Some(call) = self.call("take_unseen_input", json!([])) else { return Ok(None) };
        if let Some(error) = error_of(&call) {
            return Err(error);
        }
        Ok(call["r"].as_i64())
    }

    fn take_input_delay(&self) -> Option<InputDelayReport> {
        if !self.capabilities.take_input_delay && !self.lock().next_is("take_input_delay") {
            return None;
        }
        let call = self.call("take_input_delay", json!([]))?;
        let answer = &call["r"];
        answer.get("keys")?;
        let number = |name: &str| answer[name].as_i64().unwrap_or(0);
        Some(InputDelayReport {
            keys: number("keys"),
            late_keys: number("late_keys"),
            worst_late_ms: number("worst_late_ms"),
            slow_callbacks: number("slow_callbacks"),
            worst_callback_ms: number("worst_callback_ms"),
            unstamped_keys: number("unstamped_keys"),
            foreign_keys: number("foreign_keys"),
        })
    }

    fn take_hook_gap(&self) -> Option<HookGap> {
        if !self.capabilities.take_hook_gap && !self.lock().next_is("take_hook_gap") {
            return None;
        }
        let call = self.call("take_hook_gap", json!([]))?;
        let answer = &call["r"];
        Some(HookGap { late_ms: answer.get("late_ms")?.as_i64()?, callback_ms: answer["callback_ms"].as_i64().unwrap_or(0) })
    }

    fn supports_selection(&self) -> bool {
        self.capabilities.selection
    }

    fn read_selection(&self, application: &str, window: i64) -> Result<SelectedText, SelectionError> {
        let Some(call) = self.call("read_selection", json!([application, window])) else {
            return Err(SelectionRefused::new(RefusalReason::Unsupported).into());
        };
        if let Some(error) = selection_error_of(&call) {
            return Err(error);
        }
        let answer = &call["r"];
        Ok(SelectedText { text: answer["text"].as_str().unwrap_or("").to_owned(), source: answer["source"].as_str().unwrap_or("").to_owned() })
    }

    fn replace_selection(&self, selected: &SelectedText, replacement: &str, final_group: Option<i32>) -> Result<bool, SelectionError> {
        let args = json!([{"$dc": "SelectedText", "text": selected.text, "source": selected.source}, replacement, final_group]);
        let Some(call) = self.call("replace_selection", args) else { return Ok(false) };
        if let Some(error) = selection_error_of(&call) {
            return Err(error);
        }
        Ok(call["r"].as_bool().unwrap_or(false))
    }

    fn input_anchor(&self) -> Option<ScreenAnchor> {
        if !self.capabilities.input_anchor && !self.lock().next_is("input_anchor") {
            return None;
        }
        let call = self.call("input_anchor", json!([]))?;
        let answer = &call["r"];
        Some(ScreenAnchor { x: (answer.get("x")?.as_i64()?).to::<i32>(), y: (answer["y"].as_i64().unwrap_or(0)).to::<i32>(), window: answer["window"].as_i64() })
    }

    fn restore_window(&self, window: Option<i64>) -> bool {
        if !self.capabilities.restore_window && !self.lock().next_is("restore_window") {
            return false;
        }
        self.call("restore_window", json!([window])).is_some_and(|call| call["r"].as_bool().unwrap_or(false))
    }

    fn keep_window_inactive(&self, window: i64) -> bool {
        if !self.capabilities.keep_window_inactive && !self.lock().next_is("keep_window_inactive") {
            return false;
        }
        self.call("keep_window_inactive", json!([window])).is_some_and(|call| call["r"].as_bool().unwrap_or(false))
    }
}

pub(crate) struct TraceReader {
    pub tape: Arc<Mutex<Tape>>,
}

fn word_score_value(score: Option<&WordScore>) -> Value {
    score.map_or(Value::Null, |score| {
        json!({"$dc": "WordScore", "value": score.value, "known": score.known, "frequency": score.frequency, "gram_ratio": score.gram_ratio,
               "exact": score.exact, "spell_known": score.spell_known, "ngram_score": score.ngram_score, "invalid_ratio": score.invalid_ratio,
               "raw_ngram_score": score.raw_ngram_score})
    })
}

pub(crate) fn field_value(field: &FieldContext) -> Value {
    json!({"$dc": "FieldContext", "application": field.application, "field_id": field.field_id, "before": field.before, "after": field.after,
           "role": field.role.as_str(), "selection": field.selection, "sensitive": field.sensitive, "source": field.source})
}

fn evidence_value(item: &ContextEvidence) -> Value {
    json!([{"$dc": "ContextEvidence", "original": item.original, "alternative": item.alternative, "source_group": item.source_group,
            "field": field_value(&item.field), "trigger": item.trigger, "baseline_convert": item.baseline_convert,
            "source_known": item.source_known, "target_known": item.target_known, "score_delta": item.score_delta,
            "source_score": word_score_value(item.source_score.as_ref()), "target_score": word_score_value(item.target_score.as_ref()),
            "model_probability": item.model_probability, "model_threshold": item.model_threshold, "literal_tail": item.literal_tail,
            "ortho_score": item.ortho_score, "ortho_threshold": item.ortho_threshold, "boundary_text": item.boundary_text,
            "after_origin": item.after_origin.as_str(), "before_origin": if item.before_origin == BeforeOrigin::Field { "field" } else { "planned_previous_reading" },
            "source_identifier": item.source_identifier, "target_identifier": item.target_identifier, "source_typo": item.source_typo,
            "target_typo": item.target_typo, "source_opening": item.source_opening, "target_opening": item.target_opening,
            "inside": item.inside, "term_counts_dropped": item.term_counts_dropped}])
}

/// A context model that asks the tape: the evidence is compared with what the Python's model was asked.
pub(crate) fn answering_model(tape: Arc<Mutex<Tape>>, attributes: &Value, tables: Arc<TermTables>) -> ContextModel {
    let mut model = ContextModel::new(WeightTable::empty(), attributes["version"].as_str().unwrap_or(""), attributes["conversion_threshold"].as_f64().unwrap_or(0.5), tables);
    let flag = |name: &str| attributes[name].as_bool().unwrap_or(false);
    model.feature_version = attributes["feature_version"].as_i64().unwrap_or(0);
    model.answers_letters = flag("answers_letters");
    model.answers_variables = flag("answers_variables");
    model.answers_alnum = flag("answers_alnum");
    model.answers_resume = flag("answers_resume");
    model.answers_cyrletter = flag("answers_cyrletter");
    model.answers_digit_dot = flag("answers_digit_dot");
    let version = model.version.clone();
    model.answer = Some(Arc::new(move |item: &ContextEvidence| {
        let call = tape.lock().unwrap_or_else(PoisonError::into_inner).take("m", "predict", evidence_value(item));
        let unsupported = || ContextPrediction { action: ContextAction::Suggest, probability: 0.0, probabilities: [0.0, 0.0, 0.0, 1.0], model_version: version.clone(), supported: false };
        let Some(call) = call else { return unsupported() };
        let answer = &call["r"];
        let action = match answer["action"].as_str() {
            Some("keep") => ContextAction::Keep,
            Some("convert") => ContextAction::Convert,
            Some("wait") => ContextAction::Wait,
            _ => ContextAction::Suggest,
        };
        let mut probabilities = [0.0; 4];
        for (slot, value) in probabilities.iter_mut().zip(answer["probabilities"].as_array().map_or(&[][..], Vec::as_slice)) {
            *slot = value.as_f64().unwrap_or(0.0);
        }
        ContextPrediction {
            action,
            probability: answer["probability"].as_f64().unwrap_or(0.0),
            probabilities,
            model_version: answer["model_version"].as_str().unwrap_or("").to_owned(),
            supported: answer["supported"].as_bool().unwrap_or(false),
        }
    }));
    model
}

pub(crate) fn role_from(name: &str) -> FieldRole {
    match name {
        "text" => FieldRole::Text,
        "code" => FieldRole::Code,
        "search" => FieldRole::Search,
        "terminal" => FieldRole::Terminal,
        "password" => FieldRole::Password,
        _ => FieldRole::Unknown,
    }
}

impl FieldReader for TraceReader {
    fn read(&self, application: &str, window: i64) -> Option<FieldContext> {
        let mut tape = self.tape.lock().unwrap_or_else(PoisonError::into_inner);
        if tape.unrecorded_quote_read() {
            return None;
        }
        let call = tape.take("r", "read", json!([application, window]))?;
        if call.get("x").is_some() {
            tape.note("reader raises in the Python".to_owned(), compact(&call["x"]));
            return None;
        }
        let answer = &call["r"];
        let text = |name: &str| answer[name].as_str().unwrap_or("").to_owned();
        answer.get("application")?;
        Some(FieldContext {
            application: text("application"),
            field_id: text("field_id"),
            before: text("before"),
            after: text("after"),
            role: role_from(answer["role"].as_str().unwrap_or("unknown")),
            selection: answer["selection"].as_bool().unwrap_or(false),
            sensitive: answer["sensitive"].as_bool().unwrap_or(false),
            source: text("source"),
        })
    }

    fn status(&self) -> String {
        self.tape.lock().unwrap_or_else(PoisonError::into_inner).status.clone()
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;
    use ks_backend::KeyDisposition;
    use ks_context::{AfterOrigin, BeforeOrigin};

    fn tape(calls: &Value) -> Arc<Mutex<Tape>> {
        let mut tape = Tape::new(Arc::new(AtomicU64::new(0)), "available".to_owned());
        tape.load(calls.as_array().expect("calls"));
        Arc::new(Mutex::new(tape))
    }

    fn backend(calls: &Value, capabilities: Capabilities) -> TraceBackend {
        TraceBackend { tape: tape(calls), capabilities }
    }

    fn noted(tape: &Arc<Mutex<Tape>>) -> Option<String> {
        tape.lock().expect("not poisoned").difference.clone().map(|(cause, _)| cause)
    }

    fn key(name: &str) -> KeyEvent {
        KeyEvent { pressed: true, key_name: name.to_owned(), character: name.to_owned(), characters: vec![name.to_owned(), name.to_owned()], ..KeyEvent::default() }
    }

    fn all() -> Capabilities {
        Capabilities {
            take_unseen_input: true,
            take_input_delay: true,
            take_hook_gap: true,
            input_anchor: true,
            restore_window: true,
            keep_window_inactive: true,
            selection: true,
            erases_any_length: true,
            swallows_hotkeys: true,
        }
    }

    #[test]
    fn the_first_difference_is_the_one_kept() {
        let tape = tape(&json!([]));
        let mut held = tape.lock().expect("not poisoned");
        held.note("first".to_owned(), String::new());
        held.note("second".to_owned(), String::new());
        assert_eq!(held.difference.as_ref().map(|(cause, _)| cause.as_str()), Some("first"));
    }

    #[test]
    fn a_pure_read_that_changed_unread_is_a_difference_and_only_the_first_counts() {
        let calls = json!([
            {"o": "b", "m": "focused_window", "r": {"window": 1}},
            {"o": "b", "m": "focused_window", "r": {"window": 2}, "c": 12.5},
            {"o": "b", "m": "focused_window", "r": {"window": 3}},
        ]);
        let tape = tape(&calls);
        assert_eq!(tape.lock().expect("not poisoned").leftover(), None);
        assert_eq!(noted(&tape).as_deref(), Some("focused_window changed and the Rust engine did not read it"));
        assert_eq!(f64::from_bits(tape.lock().expect("not poisoned").clock.load(Ordering::Relaxed)), 12.5, "a fake moved the clock");
        // A call of another kind behind the reads stops the engine there.
        let tape = self::tape(&json!([{"o": "b", "m": "focused_window", "r": 1}, {"o": "b", "m": "focused_window", "r": 2}, {"o": "b", "m": "stop", "a": []}]));
        assert!(TraceBackend { tape: tape.clone(), capabilities: all() }.call("stop", json!([])).is_none());
    }

    #[test]
    fn the_calls_left_over_name_the_first_one() {
        let tape = tape(&json!([{"o": "r", "m": "diagnostics"}, {"o": "b", "m": "stop", "a": []}]));
        assert_eq!(tape.lock().expect("not poisoned").leftover().as_deref(), Some("stop []"));
    }

    #[test]
    fn reads_of_the_field_the_rust_engine_did_not_make_are_passed() {
        // Reads of the field between pure reads, a call and a read after it: the Rust engine makes the call alone.
        let calls = json!([
            {"o": "r", "m": "read", "a": ["app", 1], "r": null, "c": 5.0},
            {"o": "b", "m": "focused_window", "r": 1},
            {"o": "r", "m": "read", "a": ["app", 1], "r": null},
            {"o": "b", "m": "stop", "a": []},
            {"o": "b", "m": "focused_window", "r": 1},
            {"o": "r", "m": "read", "a": ["app", 1], "r": null},
        ]);
        let tape = tape(&calls);
        assert!(tape.lock().expect("not poisoned").take("b", "stop", json!([])).is_some());
        assert_eq!(noted(&tape), None);
        assert_eq!(tape.lock().expect("not poisoned").leftover(), None);
        // A read the Rust engine makes is answered in its place, and one where the Python made a call is a difference.
        let tape = self::tape(&json!([{"o": "r", "m": "read", "a": ["app", 1], "r": null}, {"o": "b", "m": "stop", "a": []}]));
        assert!(tape.lock().expect("not poisoned").take("r", "read", json!(["app", 1])).is_some());
        assert!(tape.lock().expect("not poisoned").take("r", "read", json!(["app", 1])).is_none());
        assert_eq!(noted(&tape).as_deref(), Some("call stop expected, read made"));
    }

    #[test]
    fn a_read_the_python_never_made_is_answered_from_later_or_is_a_difference() {
        let tape = tape(&json!([]));
        assert!(tape.lock().expect("not poisoned").take("b", "current_group", json!([])).is_none());
        assert_eq!(noted(&tape).as_deref(), Some("current_group read where the Python never read it"));
        // Once a difference is found, nothing more is answered.
        assert!(tape.lock().expect("not poisoned").take("b", "stop", json!([])).is_none());
        let tape = self::tape(&json!([]));
        tape.lock().expect("not poisoned").look_ahead(&[json!({"o": "b", "m": "current_group", "r": 1}), json!({"o": "b", "m": "current_group", "r": 0})]);
        assert_eq!(tape.lock().expect("not poisoned").take("b", "current_group", json!([])), Some(json!({"r": 1})));
        assert_eq!(noted(&tape), None);
        // The layout of the window the engine has just come to, in a trace that read none, cannot be read; a read of the
        // window that finds the same window is no move, and a layout read after it is a difference as ever.
        let windows = json!([
            {"o": "b", "m": "focused_window", "r": {"window": 1}},
            {"o": "b", "m": "focused_window", "r": {"window": 2}},
            {"o": "b", "m": "focused_window", "r": {"window": 2}},
        ]);
        let backend = backend(&windows, all());
        assert_eq!(backend.focused_window().map(|focus| focus.window), Some(1));
        assert_eq!(backend.focused_window().map(|focus| focus.window), Some(2));
        assert!(backend.current_group().is_err(), "the layout of the window the engine came to");
        assert_eq!(noted(&backend.tape), None);
        assert_eq!(backend.focused_window().map(|focus| focus.window), Some(2));
        assert_eq!(backend.current_group().ok(), Some(0));
        assert_eq!(noted(&backend.tape).as_deref(), Some("current_group read where the Python never read it"));
    }

    #[test]
    fn a_call_is_checked_for_its_name_its_origin_and_its_arguments() {
        let cases = [
            (json!([]), "extra call switch_group"),
            (json!([{"o": "b", "m": "stop", "a": []}]), "call stop expected, switch_group made"),
            (json!([{"o": "m", "m": "switch_group", "a": [1]}]), "call switch_group expected, switch_group made"),
            (json!([{"o": "b", "m": "switch_group", "a": [0]}]), "arguments of switch_group"),
        ];
        for (calls, cause) in cases {
            let tape = tape(&calls);
            assert!(tape.lock().expect("not poisoned").take("b", "switch_group", json!([1])).is_none());
            assert_eq!(noted(&tape).as_deref(), Some(cause));
        }
    }

    #[test]
    fn the_next_call_past_the_reads_is_found() {
        let tape = tape(&json!([{"o": "b", "m": "focused_window"}, {"o": "r", "m": "diagnostics"}, {"o": "b", "m": "restore_window"}]));
        assert!(tape.lock().expect("not poisoned").next_is("restore_window"));
        assert!(!tape.lock().expect("not poisoned").next_is("input_anchor"));
    }

    #[test]
    fn a_selection_error_names_its_reason_or_the_failure() {
        let refused = selection_error_of(&json!({"x": {"reason": "no_selection", "message": "m"}}));
        assert!(matches!(refused, Some(SelectionError::Refused(_))));
        for error in [json!({"message": "m"}), json!({"reason": "no such reason", "message": "m"})] {
            assert!(matches!(selection_error_of(&json!({"x": error})), Some(SelectionError::Failed(_))));
        }
        assert!(selection_error_of(&json!({"r": 1})).is_none());
    }

    #[test]
    fn each_call_of_the_backend_answers_from_the_trace_raises_its_error_or_gives_up() {
        let failed = json!({"type": "BackendError", "message": "gone"});
        // Nothing recorded: every call is a difference, answered with the port's default.
        let none = backend(&json!([]), all());
        let listener: KeyListener = Arc::new(|_event| {});
        assert!(none.start(listener.clone()).is_ok());
        none.tape.lock().expect("not poisoned").difference = None;
        none.set_key_filter(None);
        none.hold_input();
        assert!(none.try_hold_input().is_ok());
        assert_eq!(none.release_input().ok(), Some(0));
        none.stop();
        none.close();
        assert!(none.switch_group(1).is_ok());
        assert_eq!(none.active_application(), "");
        assert!(none.focused_window().is_none());
        assert_eq!(none.probe().current_group, BackendProbe::default().current_group);
        assert_eq!(none.take_unseen_input().ok(), Some(None));
        assert!(none.take_input_delay().is_none());
        assert!(none.take_hook_gap().is_none());
        let selected = SelectedText { text: "a".to_owned(), source: "clipboard".to_owned() };
        assert!(matches!(none.read_selection("app", 1), Err(SelectionError::Refused(_))));
        assert_eq!(none.replace_selection(&selected, "b", None).ok(), Some(false));
        assert!(none.input_anchor().is_none());
        assert!(!none.restore_window(Some(1)));
        assert!(!none.keep_window_inactive(1));
        assert!(none.erases_any_length() && none.swallows_hotkeys() && none.supports_selection());
        // Each recorded with the answer the Python got.
        let filter: KeyFilter = Arc::new(|_event| KeyDisposition::Pass);
        let calls = json!([
            {"o": "b", "m": "start", "a": [{"$callable": "enqueue"}]},
            {"o": "b", "m": "start", "a": [{"$callable": "enqueue"}], "x": failed},
            {"o": "b", "m": "set_key_filter", "a": [{"$callable": "consumes_key"}]},
            {"o": "b", "m": "set_key_filter", "a": [null]},
            {"o": "b", "m": "hold_input", "a": []},
            {"o": "b", "m": "stop", "a": []},
            {"o": "b", "m": "close", "a": []},
            {"o": "b", "m": "probe", "a": [], "r": {"available": true, "session_type": "x11", "current_group": 1}},
            {"o": "b", "m": "take_unseen_input", "a": [], "r": 3},
            {"o": "b", "m": "take_unseen_input", "a": [], "x": failed},
            {"o": "b", "m": "take_input_delay", "a": [], "r": {"keys": 2}},
            {"o": "b", "m": "input_anchor", "a": [], "r": {"x": 5, "y": 6, "window": 7}},
            {"o": "b", "m": "restore_window", "a": [1], "r": true},
            {"o": "b", "m": "keep_window_inactive", "a": [1], "r": true},
        ]);
        let recorded = backend(&calls, all());
        assert!(recorded.start(listener.clone()).is_ok());
        assert!(recorded.start(listener).is_err());
        recorded.set_key_filter(Some(filter));
        recorded.set_key_filter(None);
        recorded.hold_input();
        recorded.stop();
        recorded.close();
        let probe = recorded.probe();
        assert!(probe.available && probe.session_type == "x11" && probe.current_group == 1);
        assert_eq!(recorded.take_unseen_input().ok(), Some(Some(3)));
        assert!(recorded.take_unseen_input().is_err());
        assert_eq!(recorded.take_input_delay().map(|report| report.keys), Some(2));
        assert_eq!(recorded.input_anchor().map(|anchor| (anchor.x, anchor.y, anchor.window)), Some((5, 6, Some(7))));
        assert!(recorded.restore_window(Some(1)));
        assert!(recorded.keep_window_inactive(1));
        assert_eq!(noted(&recorded.tape), None);
        assert_eq!(recorded.tape.lock().expect("not poisoned").leftover(), None);
    }

    #[test]
    fn a_call_the_port_cannot_fail_is_a_difference_when_the_python_raised() {
        let failed = json!({"type": "BackendError", "message": "gone"});
        for method in ["hold_input", "stop", "close", "active_application", "focused_window"] {
            let recorded = backend(&json!([{"o": "b", "m": method, "a": [], "x": failed, "r": {"window": 1}}]), all());
            match method {
                "hold_input" => recorded.hold_input(),
                "stop" => recorded.stop(),
                "close" => recorded.close(),
                "active_application" => assert_eq!(recorded.active_application(), ""),
                _ => assert!(recorded.focused_window().is_some()),
            }
            assert_eq!(noted(&recorded.tape), Some(format!("{method} cannot fail in the port")));
        }
    }

    #[test]
    fn a_capability_the_backend_lacks_is_asked_only_when_the_python_asked_it() {
        let lacking = Capabilities::default();
        let asked = |method: &str, answer: Value| backend(&json!([{"o": "b", "m": method, "a": [], "r": answer}]), lacking);
        let anchor = asked("input_anchor", json!({"x": 1}));
        assert_eq!(anchor.input_anchor().map(|anchor| (anchor.x, anchor.y, anchor.window)), Some((1, 0, None)));
        let restore = backend(&json!([{"o": "b", "m": "restore_window", "a": [null], "r": true}]), lacking);
        assert!(restore.restore_window(None));
        let inactive = backend(&json!([{"o": "b", "m": "keep_window_inactive", "a": [2], "r": false}]), lacking);
        assert!(!inactive.keep_window_inactive(2));
        let unseen = asked("take_unseen_input", Value::Null);
        assert_eq!(unseen.take_unseen_input().ok(), Some(None));
        let quiet = backend(&json!([]), lacking);
        assert!(quiet.input_anchor().is_none() && !quiet.restore_window(None) && !quiet.keep_window_inactive(1));
        assert_eq!(noted(&quiet.tape), None);
    }

    #[test]
    fn what_the_fake_backend_did_during_a_call_reaches_the_engine() {
        let mut bundle = ks_replay::harness::Bundle::load(None);
        let session = bundle.session("app", 0, Vec::new());
        let pressed = key_value(&key("a"));
        let calls = json!([
            {"o": "b", "m": "stop", "a": [], "d": [
                {"enqueue": pressed}, {"put": pressed}, {"consumes": pressed, "r": "no such answer"}, {"other": 1},
            ]},
        ]);
        let recorded = backend(&calls, all());
        recorded.tape.lock().expect("not poisoned").shared = Arc::downgrade(&session.core.shared);
        recorded.stop();
        assert_eq!(noted(&recorded.tape).as_deref(), Some("consumes_key during a call"));
        assert!(session.core.shared.qsize() >= 1, "the key put on the queue");
        bundle.give_back(session);
        bundle.clean();
    }

    #[test]
    fn the_field_reader_answers_from_the_trace() {
        let reader = TraceReader { tape: tape(&json!([
            {"o": "r", "m": "read", "a": ["app", 1], "x": {"message": "broken"}},
        ])) };
        assert!(reader.read("app", 1).is_none());
        assert_eq!(noted(&reader.tape).as_deref(), Some("reader raises in the Python"));
        assert_eq!(reader.status(), "available");
        for (name, role) in [("text", FieldRole::Text), ("code", FieldRole::Code), ("search", FieldRole::Search), ("terminal", FieldRole::Terminal), ("password", FieldRole::Password), ("other", FieldRole::Unknown)] {
            assert_eq!(role_from(name), role);
        }
    }

    #[test]
    fn a_read_at_a_quote_the_python_never_made_finds_no_field() {
        let quote = |pressed: bool, character: &str| KeyEvent { pressed, character: character.to_owned(), ..KeyEvent::default() };
        assert!(quote_pressed([quote(false, "a"), quote(true, "\"")]));
        assert!(!quote_pressed([quote(false, "\"")]) && !quote_pressed([quote(true, "a")]) && !quote_pressed([]));
        // At the press of a quote, the Python's next call no read of the field: no field, and no difference.
        let reader = TraceReader { tape: tape(&json!([{"o": "b", "m": "stop", "a": []}])) };
        reader.tape.lock().expect("not poisoned").quote_press = true;
        assert!(reader.read("app", 1).is_none());
        assert_eq!(noted(&reader.tape), None);
        // A read of the Python's next answers, as anywhere.
        let reader = TraceReader { tape: tape(&json!([{"o": "r", "m": "read", "a": ["app", 1], "r": {"application": "app", "before": "a"}}])) };
        reader.tape.lock().expect("not poisoned").quote_press = true;
        assert_eq!(reader.read("app", 1).map(|field| field.before).as_deref(), Some("a"));
        // Anywhere else a read the Python never made is a difference.
        let reader = TraceReader { tape: tape(&json!([{"o": "b", "m": "stop", "a": []}])) };
        assert!(reader.read("app", 1).is_none());
        assert_eq!(noted(&reader.tape).as_deref(), Some("call stop expected, read made"));
    }

    #[test]
    fn the_answering_model_asks_the_trace_or_supports_nothing() {
        let tables = Arc::new(TermTables::load(&ks_replay::harness::reference_tree().join("resources/models")).expect("the term tables"));
        let calls = json!([
            {"o": "m", "m": "predict", "a": null, "r": {"action": "keep", "probabilities": [0.5, 0.5], "supported": true}},
        ]);
        let tape = tape(&calls);
        let model = answering_model(tape.clone(), &json!({"version": "v", "answers_letters": true}), tables);
        let answer = model.answer.clone().expect("an answer");
        let mut evidence = ContextEvidence::new("ghbdtn", "привет", 0, FieldContext::new("app", "1"));
        evidence.after_origin = AfterOrigin::Field;
        evidence.before_origin = BeforeOrigin::PlannedPreviousReading;
        // The arguments differ from the recorded ones: a difference, and nothing supported.
        let first = answer(&evidence);
        assert!(!first.supported);
        assert!(noted(&tape).is_some_and(|cause| cause.starts_with("arguments of predict")));
        assert!(model.answers_letters);
    }
}
