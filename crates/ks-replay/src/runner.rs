//! Typed in-process field battery replay, shared by `ks-replay` and `field-gate`.
use crate::harness::{key_for_group, Bundle, CaretReader, KeptAlignment, PhysicalKey, Session, UnreadField, KEYS, PAUSE_KEYCODE};
use ks_backend::constants::SHIFT_MASK;
use ks_backend::KeyEvent;
use ks_cast::To as _;
use ks_engine::engine::Update;
use ks_text::json::{loads, Kept};
use serde::de::{Deserializer, IgnoredAny, SeqAccess, Visitor};
use serde::ser::{SerializeMap, SerializeTuple};
use serde::{Deserialize, Serialize, Serializer};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

const DEFAULT_PAUSE_DELAY_SECONDS: f64 = 0.7;
// The field reader reads up to about 512 characters before the caret: a count from 500 on may be cut.
const ANCHOR_LIMIT: i64 = 500;
// The release from which a word begun after a Backspace into text no word holds reads the field.
const INSIDE_READ_SINCE: [i64; 3] = [0, 46, 0];

/// `collections.Counter`, in the order of first counting.
#[derive(Default)]
pub struct Counts(Vec<(String, i64)>);

impl Counts {
    fn add(&mut self, key: &str) {
        if let Some((_, count)) = self.0.iter_mut().find(|(name, _)| name == key) {
            *count += 1;
        } else {
            self.0.push((key.to_owned(), 1));
        }
    }
}

impl Serialize for Counts {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (key, count) in &self.0 {
            map.serialize_entry(key, count)?;
        }
        map.end()
    }
}

/// A JSON value coerced as Python's `int(...)` where batteries hold integers or flags.
#[derive(Clone, Copy, Default)]
struct FlexInt(i64);

impl<'de> Deserialize<'de> for FlexInt {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct IntVisitor;
        impl Visitor<'_> for IntVisitor {
            type Value = FlexInt;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an integer, bool or null")
            }
            fn visit_bool<E: serde::de::Error>(self, v: bool) -> Result<Self::Value, E> {
                Ok(FlexInt(i64::from(v)))
            }
            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<Self::Value, E> {
                Ok(FlexInt(v))
            }
            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<Self::Value, E> {
                Ok(FlexInt(i64::try_from(v).unwrap_or(0)))
            }
            fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Ok(FlexInt(0))
            }
            fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<Self::Value, E> {
                Ok(FlexInt(0))
            }
            fn visit_none<E: serde::de::Error>(self) -> Result<Self::Value, E> {
                Ok(FlexInt(0))
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
                Ok(FlexInt(0))
            }
        }
        deserializer.deserialize_any(IntVisitor)
    }
}

/// Python `bool(value)` on optional battery flags.
#[derive(Clone, Copy, Default)]
struct Truthy(bool);

impl<'de> Deserialize<'de> for Truthy {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct TruthyVisitor;
        impl<'de> Visitor<'de> for TruthyVisitor {
            type Value = Truthy;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("any JSON value")
            }
            fn visit_bool<E: serde::de::Error>(self, v: bool) -> Result<Self::Value, E> {
                Ok(Truthy(v))
            }
            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<Self::Value, E> {
                Ok(Truthy(v != 0))
            }
            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<Self::Value, E> {
                Ok(Truthy(v != 0))
            }
            fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<Self::Value, E> {
                Ok(Truthy(v != 0.0))
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Self::Value, E> {
                Ok(Truthy(!v.is_empty()))
            }
            fn visit_none<E: serde::de::Error>(self) -> Result<Self::Value, E> {
                Ok(Truthy(false))
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
                Ok(Truthy(false))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut any = false;
                while seq.next_element::<IgnoredAny>()?.is_some() {
                    any = true;
                }
                Ok(Truthy(any))
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut any = false;
                while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {
                    any = true;
                }
                Ok(Truthy(any))
            }
        }
        deserializer.deserialize_any(TruthyVisitor)
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum EditArg {
    Bool(bool),
    Int(i64),
    Str(String),
    Other(IgnoredAny),
}

impl EditArg {
    fn as_int(&self) -> i64 {
        match self {
            EditArg::Bool(flag) => i64::from(*flag),
            EditArg::Int(value) => *value,
            EditArg::Str(_) | EditArg::Other(_) => 0,
        }
    }

    fn as_i64(&self) -> Option<i64> {
        match self {
            EditArg::Int(value) => Some(*value),
            EditArg::Bool(_) | EditArg::Str(_) | EditArg::Other(_) => None,
        }
    }

    fn as_str(&self) -> &str {
        match self {
            EditArg::Str(text) => text,
            EditArg::Bool(_) | EditArg::Int(_) | EditArg::Other(_) => "",
        }
    }
}

enum Edit {
    Bs { tracked: i64, level: Option<i64> },
    Reopen(i64),
    Discard(String),
    Inside { head: usize, tail: usize },
    Delete,
    Other,
}

impl<'de> Deserialize<'de> for Edit {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct EditVisitor;
        impl<'de> Visitor<'de> for EditVisitor {
            type Value = Edit;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an edit array")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let kind = seq.next_element::<EditArg>()?.unwrap_or(EditArg::Other(IgnoredAny));
                let first = seq.next_element::<EditArg>()?.unwrap_or(EditArg::Other(IgnoredAny));
                let second = seq.next_element::<EditArg>()?.unwrap_or(EditArg::Other(IgnoredAny));
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(match kind.as_str() {
                    "bs" => Edit::Bs { tracked: first.as_int(), level: second.as_i64().filter(|level| *level > 0) },
                    "reopen" => Edit::Reopen(first.as_int()),
                    "discard" => Edit::Discard(first.as_str().to_owned()),
                    "inside" => Edit::Inside { head: first.as_int().to::<usize>(), tail: second.as_int().to::<usize>() },
                    "delete" => Edit::Delete,
                    _ => Edit::Other,
                })
            }
        }
        deserializer.deserialize_seq(EditVisitor)
    }
}

#[derive(Deserialize)]
struct OpeningDecision {
    #[serde(default)]
    before: Option<FlexInt>,
    #[serde(default)]
    role: Option<String>,
}

#[derive(Deserialize)]
struct OpeningPrevious {
    #[serde(default)]
    t: Option<String>,
    #[serde(default)]
    before: Option<i64>,
    #[serde(default)]
    role: Option<String>,
}

#[derive(Default, Deserialize)]
struct Opening {
    #[serde(default)]
    decision: Option<OpeningDecision>,
    #[serde(default)]
    previous: Option<OpeningPrevious>,
    #[serde(default)]
    edits: Vec<Edit>,
}

#[derive(Clone, Deserialize)]
struct BatteryItem {
    #[serde(default)]
    group: FlexInt,
    #[serde(default)]
    original: String,
    #[serde(default)]
    other: String,
    #[serde(default)]
    t: String,
    #[serde(default)]
    trigger: Option<String>,
    #[serde(default)]
    excluded: Truthy,
    #[serde(default)]
    labelled_by_user: Truthy,
    #[serde(default)]
    lexical_label: Truthy,
    #[serde(default)]
    pause_word_group: Option<FlexInt>,
    #[serde(default)]
    intended_group: FlexInt,
    #[serde(default)]
    shown_group: FlexInt,
    #[serde(default)]
    manual_before: Option<FlexInt>,
    #[serde(default)]
    manual_kind: Option<String>,
    #[serde(default)]
    manual_wait_s: Option<f64>,
    #[serde(default)]
    events: Vec<String>,
    #[serde(default)]
    engine_convert: Option<Kept>,
    #[serde(default)]
    engine_reason: Option<Kept>,
}

impl BatteryItem {
    fn reading(&self, target_group: i64) -> &str {
        if target_group == self.group.0 { &self.original } else { &self.other }
    }
}

#[derive(Deserialize)]
struct BatteryStream {
    #[serde(default)]
    app: String,
    #[serde(default)]
    v: String,
    #[serde(default)]
    closed_by: Option<String>,
    #[serde(default)]
    closing_gap_s: Option<f64>,
    #[serde(default)]
    opening: Option<Opening>,
    items: Vec<BatteryItem>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OpenMode {
    Fresh,
    Carry,
    Restore,
    UnknownText,
}

impl OpenMode {
    const fn as_str(self) -> &'static str {
        match self {
            OpenMode::Fresh => "fresh",
            OpenMode::Carry => "carry",
            OpenMode::Restore => "restore",
            OpenMode::UnknownText => "unknown_text",
        }
    }
}

/// One replayed word row, serialized as the 10-element tuple `[stream, index, t, typed, other, intended, shown, user, version, waits]`.
#[derive(Clone, Debug)]
pub struct ReplayRow {
    pub stream: i64,
    pub index: i64,
    pub time: String,
    pub typed: String,
    pub other: String,
    pub intended: String,
    pub shown: String,
    pub owner_labelled: bool,
    pub version: String,
    pub waits: bool,
}

impl Serialize for ReplayRow {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut tuple = serializer.serialize_tuple(10)?;
        tuple.serialize_element(&self.stream)?;
        tuple.serialize_element(&self.index)?;
        tuple.serialize_element(&self.time)?;
        tuple.serialize_element(&self.typed)?;
        tuple.serialize_element(&self.other)?;
        tuple.serialize_element(&self.intended)?;
        tuple.serialize_element(&self.shown)?;
        tuple.serialize_element(&self.owner_labelled)?;
        tuple.serialize_element(&self.version)?;
        tuple.serialize_element(&self.waits)?;
        tuple.end()
    }
}

#[derive(Serialize)]
struct EarlyFieldEngine {
    events: Vec<String>,
}

#[derive(Serialize)]
struct BoundaryFieldEngine {
    convert: Option<Kept>,
    reason: Option<Kept>,
    events: Vec<String>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum ErrorFieldEngine {
    Early(EarlyFieldEngine),
    Boundary(BoundaryFieldEngine),
}

#[derive(Serialize)]
pub struct ReplayError {
    stream: usize,
    app: String,
    v: String,
    t: String,
    outcome: &'static str,
    label: &'static str,
    typed: String,
    intended: String,
    shown: String,
    field_engine: ErrorFieldEngine,
    context: Vec<String>,
}

#[derive(Serialize)]
pub struct OpeningRecord(usize, &'static str, Option<i64>, usize, bool, usize, i32, i32);

/// Full output of replaying one field battery.
#[derive(Serialize)]
pub struct ReplayReport {
    pub counts: Counts,
    pub errors: Vec<ReplayError>,
    pub rows: Vec<ReplayRow>,
    pub openings: Vec<OpeningRecord>,
}

fn vkey(version: &str) -> Vec<i64> {
    let parts: Option<Vec<i64>> = version.split('.').map(|part| ks_text::py_int(part).map(ks_cast::To::to::<i64>)).collect();
    parts.unwrap_or_else(|| vec![0])
}

/// One field of one application: an editor and the engine typing into it, alive while the log shows typing going on in it.
struct Field {
    app: String,
    last_t: Option<String>,
    submitted: Option<String>,
    last_item: Option<BatteryItem>,
    last_span: Option<i64>,
    last_wrong: Option<(usize, usize, String)>,
    session: Session,
}

/// The log's edits between the previous word and the stream's first word: the letters of the first word the reopened word
/// already holds, and whether the caret moved (a click, navigation, a shortcut, a focus change).
fn apply_edits(field: &mut Field, edits: &[Edit], first: &BatteryItem, previous: Option<&BatteryItem>, counts: &mut Counts) -> (usize, bool) {
    let mut reopened: i64 = 0;
    let mut countdown: i64 = 0;
    let mut beyond = false;
    let mut moved = false;
    let mut lowest: Option<i64> = None;
    let corrected = previous.is_some_and(|previous| previous.events.iter().any(|event| event.starts_with("auto:")));
    let mut first_bs = true;
    let previous_original = previous.map_or("", |previous| previous.original.as_str());
    for edit in edits {
        match edit {
            Edit::Bs { tracked, level } => {
                let tracked = *tracked;
                let opening_bs = first_bs;
                first_bs = false;
                if let (Some(level), Some(low)) = (*level, lowest)
                    && level >= low
                {
                    continue;
                }
                if level.is_some() {
                    lowest = *level;
                }
                if countdown != 0 && tracked == countdown {
                    countdown -= 1;
                } else if tracked != 0 && opening_bs && corrected && tracked == ks_text::pystr::len(previous_original).to::<i64>() {
                    reopened = tracked;
                    countdown = tracked - 1;
                } else if tracked != 0 {
                    continue;
                } else if reopened != 0 {
                    beyond = true;
                }
                field.session.tap_named("BackSpace");
            }
            Edit::Reopen(count) => {
                reopened = *count;
                countdown = reopened;
                beyond = false;
            }
            Edit::Discard(raw) => {
                let text = if let Some(previous) = previous
                    && matches!(previous.trigger.as_deref(), Some("pause"))
                    && raw.starts_with(previous_original)
                {
                    raw.get(previous_original.len()..).unwrap_or_default()
                } else {
                    raw.as_str()
                };
                field.session.backend.insert_at_caret(text);
                field.session.pointer();
                reopened = 0;
                countdown = 0;
                moved = true;
            }
            Edit::Inside { head, tail } => {
                let position = field.session.backend.place_inside_word(*head, *tail);
                match position {
                    None => {
                        counts.add("opening:inside_unplaced");
                        moved = true;
                    }
                    Some(position) => {
                        field.session.backend.set_caret(position);
                        moved = false;
                    }
                }
                field.session.pointer();
                reopened = 0;
                countdown = 0;
            }
            Edit::Delete => field.session.tap_named("Delete"),
            Edit::Other => {
                field.session.pointer();
                reopened = 0;
                countdown = 0;
                moved = true;
            }
        }
    }
    let mut kept = if reopened != 0 && !beyond { countdown.to::<usize>() } else { 0 };
    if kept != 0 {
        let first_chars: Vec<char> = first.original.chars().collect();
        match field.session.backend.realign_kept(kept, &first_chars) {
            KeptAlignment::Matched => {}
            KeptAlignment::Realigned => counts.add("opening:kept_realigned"),
            KeptAlignment::Mismatch => {
                counts.add("opening:kept_mismatch");
                kept = 0;
            }
        }
    }
    (kept, moved)
}

/// Send the message: Return as the engine sees it (a deferred action), the text it submits.
fn finish_with_enter(session: &mut Session) -> String {
    let backend = session.backend.clone();
    let action = KeyEvent {
        pressed: true,
        keycode: 36,
        key_name: "Return".to_owned(),
        character: "\n".to_owned(),
        characters: vec!["\n".to_owned(), "\n".to_owned()],
        group: backend.group(),
        deferred: true,
        ..KeyEvent::default()
    };
    backend.watch_enter(action.clone());
    session.handle(action.clone());
    session.handle(KeyEvent { pressed: false, ..action });
    let delivered = backend.stop_watching_enter();
    delivered.unwrap_or_else(|| backend.text().iter().collect())
}

fn keys_of(item: &BatteryItem) -> Vec<&'static PhysicalKey> {
    let group = item.group.0.to::<usize>();
    item.original
        .chars()
        .map(|character| key_for_group(group, character).expect("every key of a battery is on the keyboard"))
        .collect()
}

/// Replay every stream of `battery` using `bundle`, returning the complete typed report without touching disk.
pub fn replay_with_bundle(bundle: &mut Bundle, battery: &Path, limit: Option<usize>) -> ReplayReport {
    let content = std::fs::read_to_string(battery).expect("the battery is readable");
    let mut streams: Vec<BatteryStream> = content
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| loads::<BatteryStream>(line.as_bytes()).expect("a line of the battery"))
        .collect();
    if let Some(limit) = limit.filter(|limit| *limit != 0) {
        streams.truncate(limit);
    }
    drop(content);
    let mut counts = Counts::default();
    let mut errors: Vec<ReplayError> = Vec::new();
    let mut rows: Vec<ReplayRow> = Vec::new();
    let mut openings: Vec<OpeningRecord> = Vec::new();
    let mut field: Option<Field> = None;
    let mut memory: HashMap<String, Vec<char>> = HashMap::new();
    let space = KEYS.iter().find(|key| key.characters[0] == ' ').expect("a space bar");
    for (number, stream) in streams.iter().enumerate() {
        let items = &stream.items;
        let first = &items[0];
        let app = &stream.app;
        let first_group = first.group.0.to::<i32>();
        let opening = stream.opening.as_ref();
        let decision = opening.and_then(|opening| opening.decision.as_ref());
        let opening_previous = opening.and_then(|opening| opening.previous.as_ref());
        let previous = opening_previous.and_then(|previous| previous.t.as_deref());
        let logged_before: Option<i64> = decision.map(|decision| decision.before.map_or(0, |value| value.0));
        let adjacent = field.as_ref().is_some_and(|field| field.app == *app && field.last_t.as_deref() == previous);
        let mode = if logged_before == Some(0) || (logged_before.is_none() && !adjacent) {
            OpenMode::Fresh
        } else if adjacent {
            OpenMode::Carry
        } else if field.as_ref().is_some_and(|field| field.app == *app) || memory.contains_key(app) {
            OpenMode::Restore
        } else {
            OpenMode::UnknownText
        };
        if mode != OpenMode::Carry {
            if let Some(old) = field.take() {
                let remembered = match old.submitted {
                    Some(submitted) => {
                        let mut chars: Vec<char> = submitted.chars().collect();
                        chars.push('\n');
                        chars
                    }
                    None => old.session.backend.take_text(),
                };
                memory.insert(old.app, remembered);
                bundle.give_back(old.session);
            }
            let text = if mode == OpenMode::Restore { memory[app].clone() } else { Vec::new() };
            field = Some(Field {
                app: app.clone(),
                last_t: None,
                submitted: None,
                last_item: None,
                last_span: None,
                last_wrong: None,
                session: {
                    let mut session = bundle.session(app, first_group, text);
                    session.backend.set_record_corrections(false);
                    session.recovers = true;
                    session
                },
            });
        } else if let Some(submitted) = field.as_mut().and_then(|field| field.submitted.take()) {
            let mut text: Vec<char> = submitted.chars().collect();
            text.push('\n');
            let backend = &field.as_ref().expect("carried").session.backend;
            let caret = text.len();
            backend.set_text(text);
            backend.set_caret(caret);
        }
        let field_ref = field.as_mut().expect("a field for every stream");
        let unread = decision.is_some_and(|decision| matches!(decision.role.as_deref(), Some("unknown")));
        field_ref.session.core.context_policy.reader =
            Some(if unread { Arc::new(UnreadField) } else { Arc::new(CaretReader { backend: field_ref.session.backend.clone() }) });
        counts.add(if unread { "opening:unread" } else { "opening:read" });
        let mut kept = 0;
        if mode == OpenMode::Carry
            && let Some((start, length, intended)) = field_ref.last_wrong.clone()
        {
            let group = field_ref.session.backend.group();
            field_ref.session.tap(KeyEvent {
                pressed: true,
                keycode: PAUSE_KEYCODE,
                key_name: "Pause".to_owned(),
                characters: vec![String::new(), String::new()],
                group,
                ..KeyEvent::default()
            });
            field_ref.session.idle(0.3);
            let fixed = field_ref.session.backend.slice(start, start + length) == intended.chars().collect::<Vec<_>>();
            counts.add(if fixed { "opening:owner_fix" } else { "opening:owner_fix_failed" });
            let by_hand = field_ref.last_item.as_ref().is_some_and(|item| item.events.iter().any(|event| event.starts_with("manual:")));
            field_ref.session.book_last_correction(by_hand);
        }
        if matches!(mode, OpenMode::Carry | OpenMode::Restore) {
            let edits: &[Edit] = opening.map_or(&[], |opening| opening.edits.as_slice());
            let mut prior = opening_previous.and_then(|previous| previous.before);
            let previous_role = opening_previous.and_then(|previous| previous.role.as_deref());
            let decision_role = decision.and_then(|decision| decision.role.as_deref());
            if previous_role != decision_role {
                prior = None;
            }
            let only_backspaces = edits.iter().all(|edit| matches!(edit, Edit::Bs { .. } | Edit::Reopen(_)));
            let anchor_target = match (mode == OpenMode::Carry, only_backspaces, field_ref.last_span, prior, logged_before) {
                (true, true, Some(last_span), Some(prior), Some(logged)) if prior < ANCHOR_LIMIT && 0 < logged && logged < ANCHOR_LIMIT => {
                    Some(last_span + logged - prior)
                }
                _ => None,
            };
            let pre_text = anchor_target.map(|_| field_ref.session.backend.text());
            let last_item = field_ref.last_item.clone();
            let (found, moved) = apply_edits(field_ref, edits, first, if mode == OpenMode::Carry { last_item.as_ref() } else { None }, &mut counts);
            kept = found;
            let backend = field_ref.session.backend.clone();
            let has_inside = edits.iter().any(|edit| matches!(edit, Edit::Inside { .. }));
            if let (0, Some(target), Some(pre_text)) = (kept, anchor_target, pre_text) {
                let caret = backend.caret().to::<i64>();
                if 0 <= target && target != caret {
                    let target = target.to::<usize>();
                    let mut head: Vec<char> = if target <= pre_text.len() {
                        pre_text[..target].to_vec()
                    } else {
                        let mut head = pre_text;
                        head.resize(target, ' ');
                        head
                    };
                    let length = head.len();
                    head.extend_from_slice(&backend.text()[backend.caret()..]);
                    backend.set_text(head);
                    backend.set_caret(length);
                    counts.add("opening:anchored");
                } else if target == caret {
                    counts.add("opening:anchor_agrees");
                }
            } else if moved && kept == 0 && backend.separate_around_caret(true) {
                counts.add("opening:separated");
            }
            if kept == 0
                && !has_inside
                && vkey(&stream.v) >= INSIDE_READ_SINCE.to_vec()
                && matches!(decision_role, Some("text" | "search"))
                && backend.separate_around_caret(false)
            {
                counts.add("opening:separated_by_log");
            }
        }
        let carried_group = field_ref.session.backend.group();
        if carried_group != first_group {
            field_ref.session.backend.set_group(first_group);
            field_ref.session.core.update(Update { current_group: Some(i64::from(first_group)), ..Update::default() });
            counts.add("opening:layout_as_logged");
        }
        if kept != 0 && (carried_group != first_group || field_ref.session.core.strokes.len() != kept) {
            let first_keys = keys_of(first);
            field_ref.session.core.strokes = first_keys[..kept]
                .iter()
                .map(|key| {
                    let character = key.characters[first_group.to::<usize>()].to_string();
                    Arc::new(KeyEvent {
                        pressed: true,
                        keycode: key.keycode,
                        key_name: character.clone(),
                        character,
                        characters: key.strings(),
                        group: first_group,
                        state: if key.shift { SHIFT_MASK } else { 0 },
                        ..KeyEvent::default()
                    })
                })
                .collect();
            field_ref.session.core.source_group = i64::from(first_group);
        }
        counts.add(&format!("opening:{}", mode.as_str()));
        let backend = field_ref.session.backend.clone();
        let session = &mut field_ref.session;
        let (before_len, before_has_alpha) = backend.before_stats(kept);
        openings.push(OpeningRecord(number, mode.as_str(), logged_before, before_len, before_has_alpha, kept, carried_group, first_group));
        let mut spans: Vec<(usize, usize, usize, i32)> = Vec::new();
        let mut open_word: Option<(usize, Vec<&'static PhysicalKey>)> = None;
        let mut at_pause: HashMap<usize, String> = HashMap::new();
        let closed_by_enter = matches!(stream.closed_by.as_deref(), Some("enter"));
        for (index, item) in items.iter().enumerate() {
            let manual_before = item.manual_before.map(|value| value.0).filter(|group| *group == 0 || *group == 1);
            if let Some(manual_before) = manual_before {
                if i64::from(backend.group()) == manual_before {
                    session.select_layout((1 - manual_before).to::<i32>());
                }
                if matches!(item.manual_kind.as_deref(), Some("pause")) {
                    if let Some(wait) = item.manual_wait_s.filter(|&wait| wait != 0.0) {
                        session.idle(wait);
                    }
                    session.core.switch_layout_only(i64::from(PAUSE_KEYCODE));
                } else {
                    session.select_layout(manual_before.to::<i32>());
                }
            }
            let typed_group = backend.group();
            let keys = keys_of(item);
            let skip;
            let start;
            if let Some((word_start, earlier)) = open_word.take() {
                start = word_start;
                let shared = earlier
                    .iter()
                    .zip(&keys)
                    .position(|(a, b)| (a.keycode, a.shift) != (b.keycode, b.shift))
                    .unwrap_or(earlier.len().min(keys.len()));
                for _ in 0..earlier.len() - shared {
                    session.tap_named("BackSpace");
                }
                skip = shared;
                counts.add("pause_word:continued");
            } else {
                skip = if index == 0 { kept } else { 0 };
                start = backend.caret() - skip;
            }
            for key in &keys[skip..] {
                let group = backend.group();
                let observed = key.characters[group.to::<usize>()].to_string();
                session.tap(KeyEvent {
                    pressed: true,
                    keycode: key.keycode,
                    key_name: observed.clone(),
                    character: observed,
                    characters: key.strings(),
                    group,
                    state: if key.shift { SHIFT_MASK } else { 0 },
                    ..KeyEvent::default()
                });
            }
            spans.push((start, keys.len(), index, typed_group));
            if matches!(item.trigger.as_deref(), Some("pause")) {
                session.idle(2.0);
                at_pause.insert(index, backend.slice_string(start, start + keys.len()));
                if index + 1 != items.len() {
                    open_word = Some((start, keys));
                }
                continue;
            }
            let enter_last = closed_by_enter && index + 1 == items.len() && matches!(item.trigger.as_deref(), Some("enter"));
            if !enter_last {
                let group = backend.group();
                session.tap(KeyEvent {
                    pressed: true,
                    keycode: space.keycode,
                    key_name: "space".to_owned(),
                    character: " ".to_owned(),
                    characters: space.strings(),
                    group,
                    ..KeyEvent::default()
                });
            }
        }
        let last = items.last().expect("a stream holds items");
        let mut submitted = None;
        if closed_by_enter && matches!(last.trigger.as_deref(), Some("enter")) {
            submitted = Some(finish_with_enter(session));
        } else if stream.closing_gap_s.is_none_or(|gap| gap >= DEFAULT_PAUSE_DELAY_SECONDS) {
            session.idle(2.0);
        }
        let submitted_chars: Option<Vec<char>> = submitted.as_ref().map(|submitted| submitted.chars().collect());
        field_ref.last_t = Some(last.t.clone());
        field_ref.submitted = submitted;
        let &(last_start, last_length, last_index, _) = spans.last().expect("a span per item");
        let last_item = &items[last_index];
        field_ref.last_item = Some(last_item.clone());
        field_ref.last_span = Some(last_start.to::<i64>());
        field_ref.last_wrong = None;
        let window = |start: usize, length: usize| -> String {
            match &submitted_chars {
                Some(chars) => chars.iter().skip(start).take(length).collect(),
                None => backend.slice_string(start, start + length),
            }
        };
        let last_stood = last_item.reading(last_item.shown_group.0);
        if submitted_chars.is_none() && !last_item.excluded.0 && window(last_start, last_length) != last_stood {
            field_ref.last_wrong = Some((last_start, last_length, last_stood.to_owned()));
        }
        let executed = std::mem::take(session.core.executed.as_mut().expect("the replay records corrections"));
        for plan in &executed {
            counts.add(&format!("exec:{}:{}", plan.mode, if plan.automatic { "auto" } else { "manual" }));
        }
        let early_words: HashSet<&str> = executed.iter().filter(|plan| matches!(plan.mode, "early")).map(|plan| plan.original.as_str()).collect();
        let context = |items: &[BatteryItem]| -> Vec<String> { items.iter().map(|item| item.reading(item.intended_group.0).to_owned()).take(20).collect() };
        for &(start, length, index, typed_group) in &spans {
            let item = &items[index];
            let typed_reading = item.reading(i64::from(typed_group));
            if item.excluded.0 {
                continue;
            }
            if early_words.iter().any(|prefix| typed_reading.starts_with(prefix)) {
                let shown_now = window(start, length);
                let intended_now = item.reading(item.intended_group.0);
                counts.add("early:word");
                let early_outcome = if shown_now == intended_now {
                    "early:right"
                } else if shown_now == typed_reading {
                    "early:reverted_wrong"
                } else {
                    "early:wrong"
                };
                counts.add(early_outcome);
                if !matches!(early_outcome, "early:right") {
                    errors.push(ReplayError {
                        stream: number,
                        app: stream.app.clone(),
                        v: stream.v.clone(),
                        t: item.t.clone(),
                        outcome: early_outcome,
                        label: if item.labelled_by_user.0 { "user" } else { "implicit" },
                        typed: typed_reading.to_owned(),
                        intended: intended_now.to_owned(),
                        shown: shown_now,
                        field_engine: ErrorFieldEngine::Early(EarlyFieldEngine { events: item.events.clone() }),
                        context: context(items),
                    });
                }
            }
        }
        for (index, &(start, length, item_index, typed_group)) in spans.iter().enumerate() {
            let item = &items[item_index];
            if item.excluded.0 {
                counts.add("excluded");
                continue;
            }
            let shown = at_pause.get(&index).cloned().unwrap_or_else(|| window(start, length));
            let waits = item.pause_word_group.is_some();
            let group = item.pause_word_group.unwrap_or(item.intended_group).0;
            let intended = item.reading(group);
            let typed_reading = item.reading(i64::from(typed_group));
            let other_reading = if typed_reading == item.original { item.other.as_str() } else { item.original.as_str() };
            rows.push(ReplayRow {
                stream: number.to::<i64>(),
                index: index.to::<i64>(),
                time: item.t.clone(),
                typed: typed_reading.to_owned(),
                other: other_reading.to_owned(),
                intended: intended.to_owned(),
                shown: shown.clone(),
                owner_labelled: item.labelled_by_user.0,
                version: stream.v.clone(),
                waits,
            });
            let should_convert = typed_reading != intended;
            let outcome = if shown == intended {
                if should_convert { "right_converted" } else { "right_kept" }
            } else if waits && shown == typed_reading {
                "right_waited"
            } else if shown == typed_reading {
                "miss"
            } else if !should_convert {
                "false_conversion"
            } else {
                "wrong_other"
            };
            let weight = if item.labelled_by_user.0 {
                "user"
            } else if item.lexical_label.0 {
                "lexical"
            } else {
                "implicit"
            };
            counts.add(outcome);
            counts.add(&format!("{outcome}:{weight}"));
            if matches!(outcome, "miss" | "false_conversion" | "wrong_other") {
                errors.push(ReplayError {
                    stream: number,
                    app: stream.app.clone(),
                    v: stream.v.clone(),
                    t: item.t.clone(),
                    outcome,
                    label: weight,
                    typed: typed_reading.to_owned(),
                    intended: intended.to_owned(),
                    shown,
                    field_engine: ErrorFieldEngine::Boundary(BoundaryFieldEngine {
                        convert: item.engine_convert.clone(),
                        reason: item.engine_reason.clone(),
                        events: item.events.clone(),
                    }),
                    context: context(items),
                });
            }
        }
    }
    if let Some(old) = field.take() {
        bundle.give_back(old.session);
    }
    ReplayReport { counts, errors, rows, openings }
}

/// Every battery replayed over the models `shared` holds, on `jobs` worker threads, in the order given. Each battery starts
/// from a fork of its own, as a process of its own did: an engine keeps the rules it learns in its folder
/// (`learning.json`), and a battery replayed after another on the same worker would type with the rules that one taught.
#[must_use]
pub fn replay_batteries(shared: &Bundle, batteries: &[(String, PathBuf)], jobs: usize) -> BTreeMap<String, ReplayReport> {
    let next = AtomicUsize::new(0);
    let reports = Mutex::new(BTreeMap::new());
    std::thread::scope(|scope| {
        for _ in 0..jobs.clamp(1, batteries.len().max(1)) {
            let worker = shared.fork();
            let (next, reports) = (&next, &reports);
            scope.spawn(move || {
                while let Some((name, battery)) = batteries.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let mut fresh = worker.fork();
                    let report = replay_with_bundle(&mut fresh, battery, None);
                    fresh.clean();
                    reports.lock().unwrap_or_else(PoisonError::into_inner).insert(name.clone(), report);
                }
                worker.clean();
            });
        }
    });
    reports.into_inner().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;
    use serde::de::value::{BytesDeserializer, Error as ValueError};

    /// A deserializer that hands its visitor `None`, as a format with optional values does and JSON never does.
    struct NoneDeserializer;

    impl<'de> Deserializer<'de> for NoneDeserializer {
        type Error = ValueError;

        fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
            visitor.visit_none()
        }

        serde::forward_to_deserialize_any! {
            bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf option unit unit_struct
            newtype_struct seq tuple tuple_struct map struct enum identifier ignored_any
        }
    }

    fn int(text: &str) -> i64 {
        loads::<FlexInt>(text).expect("a value that reads as an integer").0
    }

    fn flag(text: &str) -> bool {
        loads::<Truthy>(text).expect("a value that reads as a flag").0
    }

    fn edit(text: &str) -> Edit {
        loads::<Edit>(text).expect("an edit")
    }

    #[test]
    fn an_integer_is_read_as_python_int_reads_it() {
        assert_eq!(int("7"), 7);
        assert_eq!(int("-7"), -7);
        assert_eq!(int("true"), 1);
        assert_eq!(int("false"), 0);
        // What `int(...)` would not take, or what is beyond a signed 64-bit integer, is zero.
        assert_eq!(int("18446744073709551615"), 0);
        assert_eq!(int("2.5"), 0);
        assert_eq!(int(r#""12""#), 0);
        assert_eq!(int("null"), 0);
        assert_eq!(FlexInt::deserialize(NoneDeserializer).expect("none").0, 0);
    }

    #[test]
    fn a_list_or_an_object_is_no_integer() {
        for text in ["[1]", r#"{"a": 1}"#] {
            let message = loads::<FlexInt>(text).err().expect("a refusal").to_string();
            assert!(message.contains("an integer, bool or null"), "{message}");
        }
    }

    #[test]
    fn a_flag_is_read_as_python_bool_reads_it() {
        assert!(flag("true") && !flag("false"));
        assert!(flag("3") && flag("-3") && !flag("0"));
        assert!(flag("18446744073709551615"));
        assert!(flag("0.5") && !flag("0.0"));
        assert!(flag(r#""x""#) && !flag(r#""""#));
        assert!(!flag("null"));
        assert!(!Truthy::deserialize(NoneDeserializer).expect("none").0);
        assert!(flag("[0]") && !flag("[]"));
        assert!(flag(r#"{"a": 0}"#) && !flag("{}"));
    }

    #[test]
    fn a_flag_names_what_it_cannot_read() {
        let bytes = BytesDeserializer::<ValueError>::new(b"x");
        let message = Truthy::deserialize(bytes).err().expect("a refusal").to_string();
        assert!(message.contains("any JSON value"), "{message}");
        // A list or an object that breaks off in the middle is refused, not read as a flag.
        assert!(loads::<Truthy>("[1 2]").is_err());
        assert!(loads::<Truthy>(r#"{"a": 1 "b": 2}"#).is_err());
    }

    #[test]
    fn a_backspace_carries_how_many_letters_it_tracked_and_a_level() {
        assert!(matches!(edit(r#"["bs", 3, 2]"#), Edit::Bs { tracked: 3, level: Some(2) }));
        // A flag counts as 0 or 1; a level of zero or less, or of another type, is none.
        assert!(matches!(edit(r#"["bs", true, 0]"#), Edit::Bs { tracked: 1, level: None }));
        assert!(matches!(edit(r#"["bs", false, true]"#), Edit::Bs { tracked: 0, level: None }));
        // What is no integer is 0, and what is missing is none.
        assert!(matches!(edit(r#"["bs", "x", "y"]"#), Edit::Bs { tracked: 0, level: None }));
        assert!(matches!(edit(r#"["bs", 4.5, [1], 9]"#), Edit::Bs { tracked: 0, level: None }));
        assert!(matches!(edit(r#"["bs", {"a": 1}]"#), Edit::Bs { tracked: 0, level: None }));
        assert!(matches!(edit(r#"["bs"]"#), Edit::Bs { tracked: 0, level: None }));
        // Whatever follows the three places is skipped.
        assert!(matches!(edit(r#"["bs", 5, 1, 2, [3], {"a": 4}]"#), Edit::Bs { tracked: 5, level: Some(1) }));
    }

    #[test]
    fn the_other_kinds_of_edit_are_read_by_their_name() {
        assert!(matches!(edit(r#"["reopen", 4]"#), Edit::Reopen(4)));
        assert!(matches!(edit(r#"["reopen", true]"#), Edit::Reopen(1)));
        assert!(matches!(edit(r#"["reopen", "4"]"#), Edit::Reopen(0)));
        assert!(matches!(edit(r#"["discard", "abc"]"#), Edit::Discard(text) if text == "abc"));
        assert!(matches!(edit(r#"["discard", 5]"#), Edit::Discard(text) if text.is_empty()));
        assert!(matches!(edit(r#"["inside", 2, 3]"#), Edit::Inside { head: 2, tail: 3 }));
        assert!(matches!(edit(r#"["delete"]"#), Edit::Delete));
    }

    #[test]
    fn an_edit_of_no_known_kind_is_another_edit() {
        for text in ["[]", r#"["click"]"#, "[7, 1]", "[[1], 2]", r#"[{"a": 1}]"#, "[null]", "[2.5]", "[true]", "[18446744073709551615]"] {
            assert!(matches!(edit(text), Edit::Other), "{text}");
        }
    }

    #[test]
    fn an_edit_that_is_no_list_or_breaks_off_is_refused() {
        let message = loads::<Edit>("1").err().expect("a refusal").to_string();
        assert!(message.contains("an edit array"), "{message}");
        // Broken off in the kind, in the first place, in the second, and in what follows them.
        for text in ["[1 2]", r#"["bs" 1]"#, r#"["bs", 1 2]"#, r#"["bs", 1, 2 3]"#, r#"["bs", 1, 2, 3 4]"#] {
            assert!(loads::<Edit>(text).is_err(), "{text}");
        }
    }
}
