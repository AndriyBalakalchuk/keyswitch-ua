//! The two big tables of the context layer in compact front-coded form: names in sorted blocks of 32 (one-byte
//! alphabet coded for Cyrillic, UTF-8 for ASCII), and values in compact arrays beside them.
//!
//! `context_policy_v1.json` has ~124 000 feature names with four weights each and `context-term-frequency.json` has
//! 195 641 words; front-coding cuts key memory by 4-6x, eliminates hash sorting at startup, lets prefix scans run in
//! logarithmic time instead of scanning every entry, and keeps every lookup bit-exact to Python dicts.
//! The files are read through serde visitors, so no tree of `serde_json::Value` is built.

use ks_cast::To as _;
use crate::constants::{WEIGHT_STEPS_KEPT_APART, WEIGHT_STEPS_NEGATIVE_ZERO, WEIGHT_STEPS_PER_UNIT};
use ks_lang::tables::{CompactIter, CompactWords};
use ks_lang::LoadError;
use serde::de::{self, DeserializeSeed, IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer as _};
use sha2::{Digest, Sha256};
use std::fmt;
use std::path::Path;
use std::sync::Arc;

/// Sentinel count slot for word counts above `u16::MAX - 1`.
const COUNT_APART_SENTINEL: u16 = u16::MAX;
/// Number of weight rows per block offset in [`WeightValues`].
const WEIGHT_ROW_BLOCK: usize = 8;
/// Minimum signed 24-bit integer stored in 3 bytes inside [`WeightValues`].
const I24_MIN: i32 = -(1 << 23);
/// Maximum signed 24-bit integer stored in 3 bytes inside [`WeightValues`].
const I24_MAX: i32 = (1 << 23) - 1;
/// Encoded byte widths for the four 2-bit weight codes (`0`, `i16`, `i24`, `i32`).
const WEIGHT_CODE_BYTES: [u8; 4] = [0, 2, 3, 4];

/// Payload byte count (excluding the 1-byte tag itself) for a 4-weight row tag.
#[inline]
fn row_payload_bytes(tag: u8) -> usize {
    let t = usize::from(tag);
    usize::from(WEIGHT_CODE_BYTES[t & 3])
        + usize::from(WEIGHT_CODE_BYTES[(t >> 2) & 3])
        + usize::from(WEIGHT_CODE_BYTES[(t >> 4) & 3])
        + usize::from(WEIGHT_CODE_BYTES[(t >> 6) & 3])
}

/// Sorted front-coded index of unique names, optionally accelerated by an O(1) hash-to-block hint table.
#[derive(Default)]
pub struct NameIndex {
    words: CompactWords,
    hints: Option<Vec<u16>>,
}

impl NameIndex {
    /// How many names the table holds (`len(dict)`).
    #[must_use]
    pub fn len(&self) -> usize {
        self.words.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// The entry of a name, if the table holds it.
    #[must_use]
    pub fn find(&self, name: &str) -> Option<usize> {
        match &self.hints {
            Some(hints) => self.words.find_with_hints(name, hints),
            None => self.words.find(name),
        }
    }

    /// Whether any name in the table starts with `prefix`.
    #[must_use]
    pub fn has_prefix(&self, prefix: &str) -> bool {
        self.words.has_prefix(prefix)
    }

    /// `bisect_left`: first index whose name is `>= name`.
    #[must_use]
    pub fn lower_bound(&self, name: &str) -> usize {
        self.words.lower_bound(name)
    }

    /// The names the table holds, in sorted order.
    #[must_use]
    pub fn names(&self) -> CompactIter<'_> {
        self.words.iter()
    }

    /// Visit each `(index, name)` in sorted order without allocating a `String` per entry.
    pub fn for_each(&self, visitor: impl FnMut(usize, &str)) {
        self.words.for_each(visitor);
    }
}

/// Names in the order of the file, as they are read.
struct Names {
    arena: String,
    ends: Vec<u32>,
    strictly_sorted: bool,
}

impl Default for Names {
    fn default() -> Self {
        Names { arena: String::new(), ends: Vec::new(), strictly_sorted: true }
    }
}

impl Names {
    /// The files these tables come from are limited to far below 4 GiB, so the end of a name fits.
    fn push(&mut self, name: &str) {
        if self.strictly_sorted && !self.ends.is_empty() && self.name(self.ends.len() - 1) >= name {
            self.strictly_sorted = false;
        }
        self.arena.push_str(name);
        self.ends.push(self.arena.len().to::<u32>());
    }

    fn len(&self) -> usize {
        self.ends.len()
    }

    fn name(&self, entry: usize) -> &str {
        let start = if entry == 0 { 0 } else { (self.ends[entry - 1]).to::<usize>() };
        self.arena.get(start..self.ends[entry].to::<usize>()).unwrap_or_default()
    }

    /// The first sixteen bytes of a name as one number, big-endian and zero-padded: of two names, the one with the smaller
    /// number is the smaller name. Names of one number are compared whole.
    fn sort_key(&self, entry: usize) -> u128 {
        let bytes = self.name(entry).as_bytes();
        let mut head = [0_u8; 16];
        let length = bytes.len().min(head.len());
        head[..length].copy_from_slice(&bytes[..length]);
        u128::from_be_bytes(head)
    }

    /// Build a sorted front-coded [`NameIndex`]. When the file's keys are already strictly sorted (true for
    /// `context_policy_v1.json` and `prefix_policy_v1.json`), returns `None` for the permutation so values need not be
    /// reordered or copied. A name given twice keeps its last value, as `dict` does.
    fn index(self, with_hints: bool) -> (NameIndex, Option<Vec<u32>>) {
        if self.strictly_sorted {
            let words = CompactWords::from_sorted((0..self.len()).map(|entry| self.name(entry)));
            drop(self);
            let hints = if with_hints { words.build_block_hints() } else { None };
            return (NameIndex { words, hints }, None);
        }
        // Sorted by the number of the first sixteen bytes, and only names of one number compared whole: the Russian term
        // table, 130 000 words in file order, took 200 ms of the start sorted by its names alone, and takes 35 ms so
        // (02.12.2026).
        let mut order: Vec<(u128, u32)> = (0..self.len()).map(|entry| (self.sort_key(entry), entry.to::<u32>())).collect();
        order.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| self.name(a.1.to::<usize>()).cmp(self.name(b.1.to::<usize>()))).then(a.1.cmp(&b.1)));
        let mut kept: Vec<u32> = Vec::with_capacity(order.len());
        for &(_, entry) in &order {
            match kept.last() {
                Some(&last) if self.name(last.to::<usize>()) == self.name(entry.to::<usize>()) => *kept.last_mut().expect("not empty") = entry,
                _ => kept.push(entry),
            }
        }
        drop(order);
        let words = CompactWords::from_sorted(kept.iter().map(|&entry| self.name(entry.to::<usize>())));
        drop(self);
        let hints = if with_hints { words.build_block_hints() } else { None };
        (NameIndex { words, hints }, Some(kept))
    }
}

// ---------------------------------------------------------------- counts

/// Compact `u32` word counts: 99.9%+ fit in `0..=65_534`, stored in `u16`, with rare larger counts in a sorted table.
#[derive(Default)]
struct CompactCounts {
    slots: Vec<u16>,
    apart: Vec<(u32, u32)>,
}

impl CompactCounts {
    fn push(&mut self, count: u32) {
        if count < u32::from(COUNT_APART_SENTINEL) {
            self.slots.push(count.to::<u16>());
        } else {
            self.apart.push((self.slots.len().to::<u32>(), count));
            self.slots.push(COUNT_APART_SENTINEL);
        }
    }

    fn reorder(&self, places: &[u32]) -> Self {
        let mut out = CompactCounts { slots: Vec::with_capacity(places.len()), apart: Vec::new() };
        for &place in places {
            out.push(self.get(place.to::<usize>()).to::<u32>());
        }
        out.apart.shrink_to_fit();
        out
    }

    fn shrink_to_fit(&mut self) {
        self.slots.shrink_to_fit();
        self.apart.shrink_to_fit();
    }

    fn get(&self, entry: usize) -> u64 {
        match self.slots[entry] {
            COUNT_APART_SENTINEL => {
                let at = self.apart.partition_point(|item| item.0.to::<usize>() < entry);
                u64::from(self.apart[at].1)
            }
            small => u64::from(small),
        }
    }
}

/// `dict[str, int]` of word counts.
#[derive(Default)]
pub struct CountTable {
    index: NameIndex,
    counts: CompactCounts,
}

impl CountTable {
    /// `table.get(word, 0)`.
    #[must_use]
    pub fn count(&self, word: &str) -> u64 {
        self.index.find(word).map_or(0, |entry| self.counts.get(entry))
    }

    /// `word in table`.
    #[must_use]
    pub fn contains(&self, word: &str) -> bool {
        self.index.find(word).is_some()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.index.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    /// Sum of counts of all words starting with `prefix`, using a logarithmic range seek.
    #[must_use]
    pub fn prefix_count_sum(&self, prefix: &str) -> u64 {
        let start = self.index.lower_bound(prefix);
        let mut cursor = self.index.words.cursor(start, self.len());
        let mut total = 0_u64;
        while let Some((entry, word)) = cursor.peek() {
            if !word.starts_with(prefix) {
                break;
            }
            total += self.counts.get(entry);
            cursor.advance();
        }
        total
    }

    /// Visit every `(word, count)` pair in sorted order without allocating a `String` per word.
    pub fn for_each(&self, mut visitor: impl FnMut(&str, u64)) {
        self.index.for_each(|entry, word| visitor(word, self.counts.get(entry)));
    }

    /// The words, in sorted order.
    #[must_use]
    pub fn words(&self) -> CompactIter<'_> {
        self.index.names()
    }
}

/// What a count table reader found wrong with a count.
struct CountsBuilder {
    names: Names,
    counts: CompactCounts,
    valid: bool,
}

struct NameSeed<'a>(&'a mut Names);

impl<'de> DeserializeSeed<'de> for NameSeed<'_> {
    type Value = ();

    fn deserialize<D: de::Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        struct NameVisitor<'a>(&'a mut Names);
        impl Visitor<'_> for NameVisitor<'_> {
            type Value = ();
            #[cfg_attr(coverage_nightly, coverage(off))] // The wording of a type error, which the program replaces with its own.
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a string")
            }
            fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
                self.0.push(value);
                Ok(())
            }
        }
        deserializer.deserialize_str(NameVisitor(self.0))
    }
}

/// A count: `type(count) is int and count > 0`; anything else is no count.
enum Count {
    Good(u32),
    Bad,
}

impl<'de> Deserialize<'de> for Count {
    fn deserialize<D: de::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct CountVisitor;
        impl<'de> Visitor<'de> for CountVisitor {
            type Value = Count;
            #[cfg_attr(coverage_nightly, coverage(off))] // The wording of a type error, which the program replaces with its own.
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a value")
            }
            fn visit_u64<E: de::Error>(self, value: u64) -> Result<Count, E> {
                Ok(u32::try_from(value).ok().filter(|&count| count > 0).map_or(Count::Bad, Count::Good))
            }
            fn visit_i64<E: de::Error>(self, value: i64) -> Result<Count, E> {
                Ok(u32::try_from(value).ok().filter(|&count| count > 0).map_or(Count::Bad, Count::Good))
            }
            fn visit_f64<E: de::Error>(self, _: f64) -> Result<Count, E> {
                Ok(Count::Bad)
            }
            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Count, E> {
                Ok(Count::Bad)
            }
            fn visit_str<E: de::Error>(self, _: &str) -> Result<Count, E> {
                Ok(Count::Bad)
            }
            fn visit_unit<E: de::Error>(self) -> Result<Count, E> {
                Ok(Count::Bad)
            }
            fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Count, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(Count::Bad)
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Count, A::Error> {
                while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(Count::Bad)
            }
        }
        deserializer.deserialize_any(CountVisitor)
    }
}

/// One alphabet of a counts file: an object of word to count, or something else (`Bad`).
struct Counts(Option<(CountTable, bool)>);

impl<'de> Deserialize<'de> for Counts {
    fn deserialize<D: de::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct CountsVisitor;
        impl<'de> Visitor<'de> for CountsVisitor {
            type Value = Counts;
            #[cfg_attr(coverage_nightly, coverage(off))] // The wording of a type error, which the program replaces with its own.
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("an object of counts")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Counts, A::Error> {
                let mut builder = CountsBuilder { names: Names::default(), counts: CompactCounts::default(), valid: true };
                while map.next_key_seed(NameSeed(&mut builder.names))?.is_some() {
                    match map.next_value::<Count>()? {
                        Count::Good(count) => builder.counts.push(count),
                        Count::Bad => {
                            builder.valid = false;
                            builder.counts.push(0);
                        }
                    }
                }
                let (index, places) = builder.names.index(false);
                let mut counts = match places {
                    Some(places) => builder.counts.reorder(&places),
                    None => builder.counts,
                };
                counts.shrink_to_fit();
                Ok(Counts(Some((CountTable { index, counts }, builder.valid))))
            }
            fn visit_unit<E: de::Error>(self) -> Result<Counts, E> {
                Ok(Counts(None))
            }
            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Counts, E> {
                Ok(Counts(None))
            }
            fn visit_i64<E: de::Error>(self, _: i64) -> Result<Counts, E> {
                Ok(Counts(None))
            }
            fn visit_u64<E: de::Error>(self, _: u64) -> Result<Counts, E> {
                Ok(Counts(None))
            }
            fn visit_f64<E: de::Error>(self, _: f64) -> Result<Counts, E> {
                Ok(Counts(None))
            }
            fn visit_str<E: de::Error>(self, _: &str) -> Result<Counts, E> {
                Ok(Counts(None))
            }
            fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Counts, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(Counts(None))
            }
        }
        deserializer.deserialize_any(CountsVisitor)
    }
}

/// The count tables of a file, by alphabet.
pub struct CountTables {
    tables: Vec<(String, CountTable)>,
}

impl CountTables {
    /// The table of an alphabet (`table[alphabet]`); every alphabet the file was checked for is there.
    #[must_use]
    pub fn alphabet(&self, name: &str) -> &CountTable {
        static EMPTY: std::sync::OnceLock<CountTable> = std::sync::OnceLock::new();
        self.tables.iter().find(|entry| entry.0 == name).map_or_else(|| EMPTY.get_or_init(CountTable::default), |entry| &entry.1)
    }
}

struct TablesVisitor;

impl<'de> Visitor<'de> for TablesVisitor {
    type Value = Option<Vec<(String, Counts)>>;
    #[cfg_attr(coverage_nightly, coverage(off))] // The wording of a type error, which the program replaces with its own.
    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an object")
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut tables: Vec<(String, Counts)> = Vec::new();
        while let Some(key) = map.next_key::<String>()? {
            let counts = map.next_value::<Counts>()?;
            match tables.iter_mut().find(|entry| entry.0 == key) {
                Some(entry) => entry.1 = counts,
                None => tables.push((key, counts)),
            }
        }
        Ok(Some(tables))
    }
    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(None)
    }
    fn visit_bool<E: de::Error>(self, _: bool) -> Result<Self::Value, E> {
        Ok(None)
    }
    fn visit_i64<E: de::Error>(self, _: i64) -> Result<Self::Value, E> {
        Ok(None)
    }
    fn visit_u64<E: de::Error>(self, _: u64) -> Result<Self::Value, E> {
        Ok(None)
    }
    fn visit_f64<E: de::Error>(self, _: f64) -> Result<Self::Value, E> {
        Ok(None)
    }
    fn visit_str<E: de::Error>(self, _: &str) -> Result<Self::Value, E> {
        Ok(None)
    }
    fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        while seq.next_element::<IgnoredAny>()?.is_some() {}
        Ok(None)
    }
}

/// The readers of this module take any value where they expect one, so what stops them is the text not being JSON.
fn json_error(error: &serde_json::Error) -> LoadError {
    LoadError { name: "JSONDecodeError", message: error.to_string() }
}

/// The whole file, refused before it is read when its length is above `limit`. Parsed from memory, the JSON reads about
/// five times faster than through a reader; the bytes are dropped as soon as the table is built.
/// Opens a JSON file verified to be at most `limit` bytes, returning a buffered reader positioned past any UTF-8 BOM.
fn open_json_reader(path: &Path, limit: usize, too_large: &str) -> Result<(std::io::BufReader<std::fs::File>, u64), LoadError> {
    use std::io::BufRead as _;
    let file = std::fs::File::open(path).map_err(|error| LoadError::os(&error, path))?;
    let length = file.metadata().map_err(|error| LoadError::os(&error, path))?.len();
    if length > limit.to::<u64>() {
        return Err(LoadError::value(too_large));
    }
    let mut reader = std::io::BufReader::with_capacity(64 * 1024, file);
    if reader.fill_buf().map_err(|error| LoadError::os(&error, path))?.starts_with(UTF8_BOM) {
        reader.consume(UTF8_BOM.len());
    }
    Ok((reader, length))
}

/// `context_model.load_term_frequency(path, alphabets, maximum)`: the counts of each alphabet, checked like the
/// artifact. A count above 2^32 - 1 is refused with the others that are no counts.
pub fn load_term_frequency(path: &Path, alphabets: &[&str], limit: usize) -> Result<CountTables, LoadError> {
    let (reader, _) = open_json_reader(path, limit, "term frequency table is too large")?;
    let mut deserializer = serde_json::Deserializer::from_reader(reader);
    let parsed = deserializer.deserialize_any(TablesVisitor).map_err(|error| json_error(&error))?;
    deserializer.end().map_err(|error| json_error(&error))?;
    let invalid = || LoadError::value("invalid term frequency table");
    let mut tables = parsed.ok_or_else(invalid)?;
    // `sorted(payload) != list(alphabets)`: the alphabets are given in sorted order.
    let mut found: Vec<&str> = tables.iter().map(|entry| entry.0.as_str()).collect();
    found.sort_unstable();
    if found != alphabets {
        return Err(invalid());
    }
    let mut result = Vec::with_capacity(tables.len());
    for (alphabet, counts) in tables.drain(..) {
        match counts.0 {
            Some((table, true)) => result.push((alphabet, table)),
            _ => return Err(invalid()),
        }
    }
    Ok(CountTables { tables: result })
}

// ---------------------------------------------------------------- weights

/// What the loader of a weight table checks of each entry; the context model and the prefix model differ in it.
pub struct WeightSpec {
    pub max_entries: usize,
    pub max_name_characters: usize,
    /// The prefix model refuses an empty name.
    pub name_required: bool,
    /// The context model refuses a weight above this magnitude.
    pub max_magnitude: Option<f64>,
    pub entry_error: &'static str,
    pub weight_error: &'static str,
    pub table_error: &'static str,
}

/// The weights of a table in the order of the index, stored row-by-row as whole numbers of steps
/// (`WEIGHT_STEPS_PER_UNIT`) using a 1-byte tag (2 bits per action: `00` = `+0.0`, `01` = `i16`, `10` = `i24`,
/// `11` = `i32` / sentinel) with a block offset every [`WEIGHT_ROW_BLOCK`] rows. Every weight answers the exact float
/// parsed from the file, bit for bit.
#[derive(Default)]
struct WeightValues {
    row_blocks: Vec<u32>,
    data: Vec<u8>,
    /// The weights kept apart, `(position, weight)` by flat position (`ACTION_COUNT * entry + action`).
    apart: Vec<(u32, f64)>,
    rows: usize,
}

impl WeightValues {
    fn quantize(value: f64, position: usize, apart: &mut Vec<(u32, f64)>) -> i32 {
        if value.to_bits() == (-0.0_f64).to_bits() {
            return WEIGHT_STEPS_NEGATIVE_ZERO;
        }
        let scaled = (value * WEIGHT_STEPS_PER_UNIT).round();
        let fits = scaled > f64::from(WEIGHT_STEPS_KEPT_APART) && scaled <= f64::from(i32::MAX);
        if fits && (scaled / WEIGHT_STEPS_PER_UNIT).to_bits() == value.to_bits() {
            scaled.to::<i32>()
        } else {
            apart.push((position.to::<u32>(), value));
            WEIGHT_STEPS_KEPT_APART
        }
    }

    fn push_row(&mut self, row: [f64; ACTION_COUNT]) {
        let entry = self.rows;
        if entry.is_multiple_of(WEIGHT_ROW_BLOCK) {
            self.row_blocks.push(self.data.len().to::<u32>());
        }
        let tag_at = self.data.len();
        self.data.push(0);
        let mut tag = 0_u8;
        for (action, value) in row.into_iter().enumerate() {
            let code = if value.to_bits() == 0 {
                0_u8
            } else {
                let step = Self::quantize(value, ACTION_COUNT * entry + action, &mut self.apart);
                if let Ok(small) = i16::try_from(step) {
                    self.data.extend_from_slice(&small.to_le_bytes());
                    1_u8
                } else if (I24_MIN..=I24_MAX).contains(&step) {
                    let bytes = step.to_le_bytes();
                    self.data.extend_from_slice(&bytes[..3]);
                    2_u8
                } else {
                    self.data.extend_from_slice(&step.to_le_bytes());
                    3_u8
                }
            };
            tag |= code << (action * 2);
        }
        self.data[tag_at] = tag;
        self.rows += 1;
    }

    fn reorder(&self, places: &[u32]) -> Self {
        let mut out = WeightValues::default();
        for &place in places {
            out.push_row(self.get_row(place.to::<usize>()));
        }
        out.shrink_to_fit();
        out
    }

    fn shrink_to_fit(&mut self) {
        self.row_blocks.shrink_to_fit();
        self.data.shrink_to_fit();
        self.apart.shrink_to_fit();
    }

    fn get_row(&self, entry: usize) -> [f64; ACTION_COUNT] {
        let block = entry / WEIGHT_ROW_BLOCK;
        let offset = entry % WEIGHT_ROW_BLOCK;
        let mut at = self.row_blocks[block].to::<usize>();
        for _ in 0..offset {
            let tag = self.data[at];
            at += 1 + row_payload_bytes(tag);
        }
        let tag = self.data[at];
        at += 1;
        let mut out = [0.0_f64; ACTION_COUNT];
        for (action, slot) in out.iter_mut().enumerate() {
            let code = (tag >> (action * 2)) & 0b11;
            *slot = match code {
                0 => continue,
                1 => {
                    let step = i16::from_le_bytes([self.data[at], self.data[at + 1]]);
                    at += 2;
                    f64::from(step) / WEIGHT_STEPS_PER_UNIT
                }
                2 => {
                    let step = i32::from_le_bytes([0, self.data[at], self.data[at + 1], self.data[at + 2]]) >> 8;
                    at += 3;
                    f64::from(step) / WEIGHT_STEPS_PER_UNIT
                }
                _ => {
                    let step = i32::from_le_bytes([self.data[at], self.data[at + 1], self.data[at + 2], self.data[at + 3]]);
                    at += 4;
                    match step {
                        WEIGHT_STEPS_NEGATIVE_ZERO => -0.0,
                        WEIGHT_STEPS_KEPT_APART => {
                            let position = ACTION_COUNT * entry + action;
                            let found = self.apart.partition_point(|item| item.0.to::<usize>() < position);
                            self.apart[found].1
                        }
                        steps => f64::from(steps) / WEIGHT_STEPS_PER_UNIT,
                    }
                }
            };
        }
        out
    }
}

/// `dict[str, tuple[float, float, float, float]]`: the weights of four actions per feature name.
#[derive(Clone, Default)]
pub struct WeightTable {
    index: Arc<NameIndex>,
    values: Arc<WeightValues>,
}

impl WeightTable {
    /// A table with no features: a model whose answers come from elsewhere.
    #[must_use]
    pub fn empty() -> WeightTable {
        WeightTable { index: Arc::new(NameIndex::default()), values: Arc::new(WeightValues::default()) }
    }
}

pub const ACTION_COUNT: usize = 4;

impl WeightTable {
    /// `weights.get(name)`.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<[f64; ACTION_COUNT]> {
        self.index.find(name).map(|entry| self.values.get_row(entry))
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.index.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    /// Whether any feature name in the table starts with `prefix`.
    #[must_use]
    pub fn has_prefix(&self, prefix: &str) -> bool {
        self.index.has_prefix(prefix)
    }

    /// The names, in sorted order.
    #[must_use]
    pub fn names(&self) -> CompactIter<'_> {
        self.index.names()
    }

    /// A table from given entries (the constructor tests use).
    pub fn from_entries<'a>(entries: impl IntoIterator<Item = (&'a str, [f64; ACTION_COUNT])>) -> Self {
        let mut names = Names::default();
        let mut values = WeightValues::default();
        for (name, weights) in entries {
            names.push(name);
            values.push_row(weights);
        }
        let (index, places) = names.index(true);
        let mut values = match places {
            Some(places) => values.reorder(&places),
            None => values,
        };
        values.shrink_to_fit();
        WeightTable { index: Arc::new(index), values: Arc::new(values) }
    }
}

/// One weight as the JSON wrote it: an int prints without a point in the checksum.
#[derive(Clone, Copy)]
struct Weight {
    value: f64,
    integer: bool,
    valid: bool,
}

impl<'de> Deserialize<'de> for Weight {
    fn deserialize<D: de::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct WeightVisitor;
        impl<'de> Visitor<'de> for WeightVisitor {
            type Value = Weight;
            #[cfg_attr(coverage_nightly, coverage(off))] // The wording of a type error, which the program replaces with its own.
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a value")
            }
            fn visit_u64<E: de::Error>(self, value: u64) -> Result<Weight, E> {
                Ok(Weight { value: value.to::<f64>(), integer: true, valid: true })
            }
            fn visit_i64<E: de::Error>(self, value: i64) -> Result<Weight, E> {
                Ok(Weight { value: value.to::<f64>(), integer: true, valid: true })
            }
            fn visit_f64<E: de::Error>(self, value: f64) -> Result<Weight, E> {
                Ok(Weight { value, integer: false, valid: true })
            }
            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Weight, E> {
                Ok(Weight { value: 0.0, integer: false, valid: false })
            }
            fn visit_str<E: de::Error>(self, _: &str) -> Result<Weight, E> {
                Ok(Weight { value: 0.0, integer: false, valid: false })
            }
            fn visit_unit<E: de::Error>(self) -> Result<Weight, E> {
                Ok(Weight { value: 0.0, integer: false, valid: false })
            }
            fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Weight, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(Weight { value: 0.0, integer: false, valid: false })
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Weight, A::Error> {
                while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(Weight { value: 0.0, integer: false, valid: false })
            }
        }
        deserializer.deserialize_any(WeightVisitor)
    }
}

/// The value of one feature name: a list of weights or something else.
struct Entry {
    weights: [Weight; ACTION_COUNT],
    /// How many items the list had; `None` when it was no list.
    items: Option<usize>,
}

impl<'de> Deserialize<'de> for Entry {
    fn deserialize<D: de::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct EntryVisitor;
        const NONE: Weight = Weight { value: 0.0, integer: false, valid: false };
        impl<'de> Visitor<'de> for EntryVisitor {
            type Value = Entry;
            #[cfg_attr(coverage_nightly, coverage(off))] // The wording of a type error, which the program replaces with its own.
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a value")
            }
            fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Entry, A::Error> {
                let mut weights = [NONE; ACTION_COUNT];
                let mut items = 0;
                while let Some(weight) = seq.next_element::<Weight>()? {
                    if items < ACTION_COUNT {
                        weights[items] = weight;
                    }
                    items += 1;
                }
                Ok(Entry { weights, items: Some(items) })
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Entry, A::Error> {
                while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(Entry { weights: [NONE; ACTION_COUNT], items: None })
            }
            fn visit_unit<E: de::Error>(self) -> Result<Entry, E> {
                Ok(Entry { weights: [NONE; ACTION_COUNT], items: None })
            }
            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Entry, E> {
                Ok(Entry { weights: [NONE; ACTION_COUNT], items: None })
            }
            fn visit_i64<E: de::Error>(self, _: i64) -> Result<Entry, E> {
                Ok(Entry { weights: [NONE; ACTION_COUNT], items: None })
            }
            fn visit_u64<E: de::Error>(self, _: u64) -> Result<Entry, E> {
                Ok(Entry { weights: [NONE; ACTION_COUNT], items: None })
            }
            fn visit_f64<E: de::Error>(self, _: f64) -> Result<Entry, E> {
                Ok(Entry { weights: [NONE; ACTION_COUNT], items: None })
            }
            fn visit_str<E: de::Error>(self, _: &str) -> Result<Entry, E> {
                Ok(Entry { weights: [NONE; ACTION_COUNT], items: None })
            }
        }
        deserializer.deserialize_any(EntryVisitor)
    }
}

/// The `weights` member of an artifact, parsed and checked entry by entry.
pub struct Weights {
    pub table: WeightTable,
    /// `sha256(json.dumps(weights, sort_keys=True, separators=(",", ":"), ensure_ascii=False))`, hex.
    pub digest: String,
    /// The first entry the spec refused, with its message: raised once the whole file has parsed and the count is right.
    pub refusal: Option<&'static str>,
    /// `len(weights)` of the object, duplicates folded.
    pub entries: usize,
}

struct WeightsSeed<'a>(&'a WeightSpec);

impl<'de> DeserializeSeed<'de> for WeightsSeed<'_> {
    type Value = Option<Weights>;

    fn deserialize<D: de::Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        struct WeightsVisitor<'a>(&'a WeightSpec);
        impl<'de> Visitor<'de> for WeightsVisitor<'_> {
            type Value = Option<Weights>;
            #[cfg_attr(coverage_nightly, coverage(off))] // The wording of a type error, which the program replaces with its own.
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("an object of weights")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let spec = self.0;
                let mut names = Names::default();
                let mut values = WeightValues::default();
                let mut integers: Vec<u8> = Vec::new();
                let mut refusal: Option<&'static str> = None;
                let mut hasher = Sha256::new();
                let mut text = String::with_capacity(1 << 16);
                text.push('{');
                while map.next_key_seed(NameSeed(&mut names))?.is_some() {
                    let item = map.next_value::<Entry>()?;
                    let entry = names.len() - 1;
                    let name = names.name(entry);
                    if refusal.is_none() {
                        let bad_name = (spec.name_required && name.is_empty()) || ks_text::pystr::len(name) > spec.max_name_characters;
                        if bad_name || item.items != Some(ACTION_COUNT) {
                            refusal = Some(spec.entry_error);
                        } else if item.weights.iter().any(|weight| {
                            !weight.valid || spec.max_magnitude.is_some_and(|bound| weight.value.abs() > bound)
                        }) {
                            refusal = Some(spec.weight_error);
                        }
                    }
                    let mut mask = 0_u8;
                    let mut row = [0.0_f64; ACTION_COUNT];
                    for (position, weight) in item.weights.iter().enumerate() {
                        row[position] = weight.value;
                        if weight.integer {
                            mask |= 1 << position;
                        }
                    }
                    if names.strictly_sorted {
                        push_checksum_entry(&mut hasher, &mut text, entry, name, &row, mask);
                    }
                    values.push_row(row);
                    integers.push(mask);
                }
                let strictly_sorted = names.strictly_sorted;
                let (index, places) = names.index(true);
                let (mut values, digest) = if strictly_sorted {
                    drop(integers);
                    (values, finish_checksum(hasher, text))
                } else {
                    let places = places.expect("unsorted input produces a permutation");
                    let reordered_values = values.reorder(&places);
                    drop(values);
                    let reordered_integers: Vec<u8> = places.iter().map(|&place| integers[place.to::<usize>()]).collect();
                    drop(integers);
                    let digest = checksum(&index, &reordered_values, &reordered_integers);
                    (reordered_values, digest)
                };
                values.shrink_to_fit();
                let table = WeightTable { index: Arc::new(index), values: Arc::new(values) };
                let entries = table.len();
                Ok(Some(Weights { table, digest, refusal, entries }))
            }
            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_i64<E: de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_u64<E: de::Error>(self, _: u64) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_f64<E: de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_str<E: de::Error>(self, _: &str) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(None)
            }
        }
        deserializer.deserialize_any(WeightsVisitor(self.0))
    }
}

/// Push `json.dumps(name, ensure_ascii=False)` directly into `out` without allocating a temporary `String` when no
/// character needs escaping (nearly every feature name).
fn push_json_key(out: &mut String, name: &str) {
    if name.bytes().all(|b| b >= 0x20 && b != b'"' && b != b'\\') {
        out.push('"');
        out.push_str(name);
        out.push('"');
    } else {
        out.push_str(&ks_text::pyjson::json_string(name, false));
    }
}

/// Append one sorted weight entry to the streaming SHA-256 buffer, flushing whenever the buffer grows past 32 KiB.
fn push_checksum_entry(hasher: &mut Sha256, text: &mut String, entry: usize, name: &str, row: &[f64; ACTION_COUNT], integer_mask: u8) {
    use std::fmt::Write as _;
    if entry > 0 {
        text.push(',');
    }
    push_json_key(text, name);
    text.push_str(":[");
    for (action, &value) in row.iter().enumerate() {
        if action > 0 {
            text.push(',');
        }
        if integer_mask & (1 << action) != 0 {
            write!(text, "{}", value.to::<i64>()).expect("a String takes any text");
        } else {
            ks_text::push_float_repr(text, value);
        }
    }
    text.push(']');
    if text.len() > 1 << 15 {
        hasher.update(text.as_bytes());
        text.clear();
    }
}

fn finish_checksum(mut hasher: Sha256, mut text: String) -> String {
    text.push('}');
    hasher.update(text.as_bytes());
    hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The checksum of the weights as the artifacts state it: the JSON text of the object with sorted keys, no spaces and
/// no escaping of non-ASCII letters. `index` is already strictly sorted, so no sort pass is needed.
fn checksum(index: &NameIndex, values: &WeightValues, integers: &[u8]) -> String {
    let mut hasher = Sha256::new();
    let mut text = String::with_capacity(1 << 16);
    text.push('{');
    index.for_each(|entry, name| {
        let row = values.get_row(entry);
        push_checksum_entry(&mut hasher, &mut text, entry, name, &row, integers[entry]);
    });
    finish_checksum(hasher, text)
}

/// An artifact: the members the loaders read, and the weights.
pub struct Artifact {
    pub payload: serde_json::Map<String, serde_json::Value>,
    pub weights: Option<Weights>,
}

struct ArtifactSeed<'a>(&'a WeightSpec);

impl<'de> DeserializeSeed<'de> for ArtifactSeed<'_> {
    type Value = Option<Artifact>;

    fn deserialize<D: de::Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        struct ArtifactVisitor<'a>(&'a WeightSpec);
        impl<'de> Visitor<'de> for ArtifactVisitor<'_> {
            type Value = Option<Artifact>;
            #[cfg_attr(coverage_nightly, coverage(off))] // The wording of a type error, which the program replaces with its own.
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("an object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut payload = serde_json::Map::new();
                let mut weights = None;
                while let Some(key) = map.next_key::<String>()? {
                    if key == "weights" {
                        // A repeated key keeps its last value, as `dict` does.
                        payload.remove("weights");
                        payload.insert(key, serde_json::Value::Null);
                        weights = map.next_value_seed(WeightsSeed(self.0))?;
                    } else {
                        let value = map.next_value::<serde_json::Value>()?;
                        payload.insert(key, value);
                    }
                }
                Ok(Some(Artifact { payload, weights }))
            }
            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_i64<E: de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_u64<E: de::Error>(self, _: u64) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_f64<E: de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_str<E: de::Error>(self, _: &str) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(None)
            }
        }
        deserializer.deserialize_any(ArtifactVisitor(self.0))
    }
}

/// Reads an artifact file of at most `limit` bytes: `None` where the JSON is no object. The size check is the file's
/// length, made before it is read.
const UTF8_BOM: &[u8] = b"\xef\xbb\xbf";

pub fn load_artifact(path: &Path, limit: usize, too_large: &str, spec: &WeightSpec) -> Result<(Option<Artifact>, u64), LoadError> {
    let (reader, length) = open_json_reader(path, limit, too_large)?;
    let mut deserializer = serde_json::Deserializer::from_reader(reader);
    let artifact = ArtifactSeed(spec).deserialize(&mut deserializer).map_err(|error| json_error(&error))?;
    deserializer.end().map_err(|error| json_error(&error))?;
    Ok((artifact, length))
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    fn file(name: &str, text: &str) -> std::path::PathBuf {
        let folder = std::env::temp_dir().join(format!("ks-flat-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("table.json");
        std::fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn term_tables_accept_only_their_shape() {
        let good = file("good", r#"{"cyrillic": {"да": 2, "дом": 70000, "дома": 5, "кошка": 1}, "latin": {"the": 3, "the": 4}}"#);
        let tables = load_term_frequency(&good, &["cyrillic", "latin"], 1000).unwrap();
        let latin = tables.alphabet("latin");
        assert_eq!((latin.count("the"), latin.contains("the"), latin.len(), latin.is_empty()), (4, true, 1, false));
        assert_eq!(latin.words().collect::<Vec<_>>(), ["the"]);
        let cyr = tables.alphabet("cyrillic");
        assert_eq!(cyr.count("дом"), 70_000);
        assert_eq!(cyr.prefix_count_sum("до"), 70_005);
        assert_eq!(cyr.prefix_count_sum("я"), 0);
        assert!(tables.alphabet("nothing").is_empty());
        assert!(load_term_frequency(&good, &["latin"], 1000).is_err());
        let twice = file("twice", r#"{"latin": {"a": 1}, "latin": {"b": 2}}"#);
        assert!(load_term_frequency(&twice, &["latin"], 1000).is_ok_and(|tables| tables.alphabet("latin").contains("b")));
        assert!(load_term_frequency(&good, &["cyrillic", "latin"], 5).is_err());
        let values = ["1", "0", "-1", "1.5", "true", "\"x\"", "null", "[1, 2]", "{\"a\": 1, \"b\": 2}", "99999999999"];
        for value in values {
            let path = file("count", &format!(r#"{{"latin": {{"a": {value}}}}}"#));
            let _ = load_term_frequency(&path, &["latin"], 1000);
            let path = file("alphabet", &format!(r#"{{"latin": {value}}}"#));
            assert_eq!(load_term_frequency(&path, &["latin"], 1000).is_ok(), value.starts_with('{'), "{value}");
            let path = file("top", value);
            assert!(load_term_frequency(&path, &["latin"], 1000).is_err(), "{value}");
        }
    }

    #[test]
    fn a_weight_artifact_accepts_only_its_shape() {
        let spec = WeightSpec { max_entries: 2, max_name_characters: 5, name_required: true, max_magnitude: Some(10.0), entry_error: "entry", weight_error: "weight", table_error: "table" };
        let load = |text: &str| {
            let path = file("artifact", text);
            load_artifact(&path, 10_000, "too large", &spec)
        };
        let weights = |name: &str, value: &str| format!(r#"{{"weights": {{"{name}": [{value}, 0, 0, 0]}}}}"#);
        assert!(load(&weights("a", "1.5")).is_ok());
        assert!(load(&weights("a\\\"b", "1.5")).is_ok());
        for bad in [weights("", "1"), weights("toolongname", "1"), weights("a", "99"), weights("a", "\"x\""), weights("a", "null"), weights("a", "true"), weights("a", "[1]"), weights("a", "{\"b\": 1}")] {
            let _ = load(&bad);
        }
        for shape in ["1", "null", "true", "\"x\"", "[1]", "1.5", "-1"] {
            let _ = load(shape);
            let _ = load(&format!(r#"{{"weights": {shape}}}"#));
            let _ = load(&format!(r#"{{"weights": {{"a": {shape}}}}}"#));
            let _ = load(&format!(r#"{{"weights": {{"a": [{shape}, {shape}, {shape}, {shape}, {shape}]}}}}"#));
        }
        let _ = load(r#"{"weights": {"a": [0, 0, 0, 0], "b": [0, 0, 0, 0], "c": [0, 0, 0, 0]}}"#);
        let _ = load(r#"{"weights": {"a": [0, 0, 0]}, "other": {"x": [1, {"y": 2}]}}"#);
        let _ = load("\u{feff}{}");
        assert!(load_artifact(Path::new("/nonexistent/x"), 10, "too large", &spec).is_err());
        assert!(load(&"x".repeat(20_000)).is_err());
        assert!(WeightTable::empty().is_empty());
    }

    #[test]
    fn a_name_given_twice_keeps_its_last_value() {
        let table = WeightTable::from_entries([("a", [1.0, 2.0, 3.0, 4.0]), ("b", [0.0; 4]), ("a", [5.0, 6.0, 7.0, 8.0])]);
        assert_eq!(table.len(), 2);
        assert_eq!(table.get("a"), Some([5.0, 6.0, 7.0, 8.0]));
        assert_eq!(table.get("b"), Some([0.0; 4]));
        assert_eq!(table.get("c"), None);
        assert!(table.has_prefix("a") && !table.has_prefix("z"));
        let sorted = WeightTable::from_entries([("a", [1.0; 4]), ("b", [2.0; 4])]);
        assert_eq!(sorted.get("b"), Some([2.0; 4]));
    }

    #[test]
    fn a_weight_answers_the_float_it_was_given_bit_for_bit() {
        // Zero, i16 steps, i24 steps, i32 steps, negative zero, out-of-range, non-step floats, and >16 rows so block
        // skipping and multiple row_blocks are exercised.
        let rows: [[f64; ACTION_COUNT]; 18] = [
            [0.0, 1.5e-8, -1.5e-8, 0.005_123_456],
            [-0.005_123_456, 0.968_489_788, -0.0, 10.561_457_417],
            [1e-10, 2.147_483_647, -2.147_483_646, -2.147_483_647],
            [0.1 + 0.2, 0.0, -0.000_032_768, 0.000_032_767],
            [0.008_388_607, -0.008_388_608, 0.008_388_608, -0.008_388_609],
            [0.0; ACTION_COUNT],
            [1e-9, -1e-9, 2e-9, -2e-9],
            [0.1, -0.1, 0.2, -0.2],
            [1.0, -1.0, 0.5, -0.5],
            [0.001, 0.002, 0.003, 0.004],
            [0.0, 0.0, 0.0, 1.234_567_89],
            [-1.234_567_89, 0.0, 0.0, 0.0],
            [0.0, -0.0, 0.0, -0.0],
            [1e-5, -1e-5, 1e-4, -1e-4],
            [0.000_000_001, 0.000_000_002, 0.000_000_003, 0.000_000_004],
            [2.0, -2.0, 0.000_1, -0.000_1],
            [0.0, 0.000_02, -0.004, 1.5],
            [-0.0, 1e-11, 0.0, 0.000_01],
        ];
        let mut values = WeightValues::default();
        for row in rows {
            values.push_row(row);
        }
        assert_eq!(values.apart.len(), 5);
        for (entry, expected) in rows.iter().enumerate() {
            let got = values.get_row(entry);
            for action in 0..ACTION_COUNT {
                assert_eq!(got[action].to_bits(), expected[action].to_bits(), "row {entry} action {action}");
            }
        }
    }

    #[test]
    fn the_checksum_is_that_of_the_sorted_compact_json() {
        // json.dumps({"b": [0, 0.5, 1e-05, -2.0], "a": [1, 1, 1, 1]}, sort_keys=True, separators=(",", ":"))
        let spec = WeightSpec { max_entries: 10, max_name_characters: 10, name_required: false, max_magnitude: None, entry_error: "e", weight_error: "w", table_error: "t" };
        let text = r#"{"a":[1,1,1,1],"b":[0,0.5,1e-05,-2.0]}"#;
        let wanted: String = Sha256::digest(text.as_bytes()).iter().map(|byte| format!("{byte:02x}")).collect();
        // Both unsorted (reordered + checksum) and sorted (streaming checksum) paths must match bit for bit.
        let unsorted_path = file("unsorted", r#"{"weights": {"b": [0, 0.5, 1e-05, -2.0], "a": [1, 1, 1, 1]}}"#);
        let unsorted = load_artifact(&unsorted_path, 10_000, "big", &spec).unwrap().0.unwrap().weights.unwrap();
        assert_eq!(unsorted.digest, wanted);
        let sorted_path = file("sorted", r#"{"weights": {"a": [1, 1, 1, 1], "b": [0, 0.5, 1e-05, -2.0]}}"#);
        let sorted = load_artifact(&sorted_path, 10_000, "big", &spec).unwrap().0.unwrap().weights.unwrap();
        assert_eq!(sorted.digest, wanted);
        // Escaped feature keys (control char, quote, backslash) + WeightTable::names iterator.
        for key in ["k\x01", "k\"", "k\\"] {
            let mut escaped = Names::default();
            escaped.push(key);
            let (esc_idx, _) = escaped.index(false);
            let mut esc_vals = WeightValues::default();
            esc_vals.push_row([1.0, 0.0, 0.0, 0.0]);
            let esc_digest = checksum(&esc_idx, &esc_vals, &[0b1111]);
            let esc_text = format!("{{{}:[1,0,0,0]}}", ks_text::pyjson::json_string(key, false));
            let esc_wanted: String = Sha256::digest(esc_text.as_bytes()).iter().map(|byte| format!("{byte:02x}")).collect();
            assert_eq!(esc_digest, esc_wanted);
        }
        let table = WeightTable::from_entries([("b", [1.0; 4]), ("a", [2.0; 4])]);
        assert_eq!(table.names().collect::<Vec<_>>(), ["a", "b"]);
    }
}
