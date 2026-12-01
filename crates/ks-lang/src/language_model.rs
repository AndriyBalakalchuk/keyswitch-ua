//! Offline lexical and character language models for short EN/RU tokens.
//!
//! The Python keeps the lexicon in a dict and the gram counts in `Counter`s of strings. Here a lexicon is a sorted
//! `WordTable` and the gram counts are sorted arrays of integers: a gram's characters, translated to one byte each
//! over the alphabet of the lexicon, read as one key. Lookups answer what the dicts answer. Nothing outside iterates
//! the gram counts, and what iterates the frequencies at run time only counts or looks up, so insertion order is not kept.
//!
//! `@lru_cache` of `score` is not carried over: it is a pure function, cheap here, and the cache held up to 65 536 scores.

use ks_cast::To as _;
use crate::constants::{LANGUAGE_MODEL_UNSEEN_GRAM_VOCABULARY, LANGUAGE_MODEL_GRAM_SMOOTHING, LANGUAGE_MODEL_NGRAM_ORDERS, LANGUAGE_MODEL_MIN_WORD_CHARACTERS, PACKED_GRAM_LAST_CODE, LANGUAGE_MODEL_MAX_GRAM_WEIGHT, LANGUAGE_MODEL_DEFAULT_NGRAM_MEAN, LANGUAGE_MODEL_MIN_NGRAM_DEVIATION, LANGUAGE_MODEL_CALIBRATION_WORD_LIMIT, LANGUAGE_MODEL_CALIBRATION_MIN_CHARACTERS, SYNTHETIC_FREQUENCY_FLOOR, SYNTHETIC_FREQUENCY_DIVISOR, ARPA_BIGRAM_SECTION, LANGUAGE_MODEL_TRIGRAM_ORDER, LANGUAGE_MODEL_EMPTY_TOKEN_SCORE, LANGUAGE_MODEL_DELETION_POSITIONS, LANGUAGE_MODEL_DELETION_MIN_CHARACTERS, LANGUAGE_MODEL_NATURALNESS_MIN, LANGUAGE_MODEL_NATURALNESS_MAX, LANGUAGE_MODEL_EXACT_WORD_BASE_SCORE, LANGUAGE_MODEL_POPULARITY_WEIGHT, LANGUAGE_MODEL_SPELL_KNOWN_SCORE, LANGUAGE_MODEL_KNOWN_WORD_NATURALNESS_FLOOR, LANGUAGE_MODEL_NATURALNESS_WEIGHT, LANGUAGE_MODEL_INVALID_RATIO_WEIGHT};
use crate::pysum::py_sum;
use crate::spellcheck::{split_path_list, DisabledSpellChecker, SpellChecker};
use crate::tables::{TableBuilder, WordList, WordTable};
use ks_text::{fmean, max_by_key_first, pstdev, py_int, py_round, pystr, ucd};
use std::borrow::Cow;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The two roots after the packaged one, as in `MODEL_ROOTS`.
pub const SYSTEM_MODEL_ROOTS: [&str; 2] = ["/usr/share/onboard/models", "/usr/local/share/onboard/models"];

/// `model_roots()` from the value of `KEYSWITCH_MODEL_PATH`: the override, then `models` of the resources folder of
/// the install, then the system roots.
pub fn model_roots_from(model_path: Option<&str>, resource_dir: &Path) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = split_path_list(model_path.unwrap_or("")).map(PathBuf::from).collect();
    roots.push(resource_dir.join("models"));
    roots.extend(SYSTEM_MODEL_ROOTS.iter().map(PathBuf::from));
    roots
}

/// `model_roots()`.
#[must_use]
pub fn model_roots(resource_dir: &Path) -> Vec<PathBuf> {
    let value = std::env::var_os("KEYSWITCH_MODEL_PATH").map(|value| value.to_string_lossy().into_owned());
    model_roots_from(value.as_deref(), resource_dir)
}

/// `LOCALE_FALLBACKS.get(locale, ())`.
#[must_use]
pub fn locale_fallbacks(locale: &str) -> &'static [&'static str] {
    match locale {
        "en_US" => &[
            "hello", "world", "please", "thanks", "thank", "good", "morning", "evening", "today", "tomorrow", "keyboard", "layout", "switch",
            "application", "program", "settings", "language", "english", "test", "text", "word", "ubuntu", "computer", "message", "correct",
            "wrong", "github", "docker", "linux", "python", "terminal", "browser", "email",
        ],
        "ru_RU" => &[
            "привет", "пока", "спасибо", "пожалуйста", "хорошо", "здравствуйте", "сегодня", "завтра", "клавиатура", "раскладка", "переключить",
            "приложение", "программа", "настройки", "язык", "русский", "тест", "текст", "слово", "убунту", "компьютер", "сообщение", "исправить",
            "ошибка", "работает", "работа", "можно", "нужно", "когда", "будет", "очень", "этот", "эта", "это", "мой", "моя", "для", "как", "что",
        ],
        _ => &[],
    }
}

const EMERGENCY_SOURCE: &str = "встроенный аварийный словарь";

/// Evidence that a decoded token belongs to one language.
#[derive(Clone, Debug, PartialEq)]
pub struct WordScore {
    pub value: f64,
    pub known: bool,
    pub frequency: i64,
    pub gram_ratio: f64,
    pub exact: bool,
    pub spell_known: bool,
    pub ngram_score: f64,
    pub invalid_ratio: f64,
    pub raw_ngram_score: f64,
}

/// The multiplicative hash of the counting maps: the keys are integers, and millions of them are counted at start-up.
#[derive(Default)]
struct MixHasher(u64);

impl Hasher for MixHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    fn write_u32(&mut self, value: u32) {
        let mixed = u64::from(value).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        self.0 = mixed ^ (mixed >> 29);
    }
    fn write_u128(&mut self, value: u128) {
        let mixed = (value.to::<u64>() ^ (value >> 64).to::<u64>().rotate_left(23)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        self.0 = mixed ^ (mixed >> 29);
    }
}

/// A gram read as one integer. `u32` holds four one-byte codes of an alphabet of at most 255 characters; a lexicon
/// with more distinct letters falls back to raw code points, 21 bits each, in a `u128`.
trait GramKey: Copy + Eq + Hash + Ord {
    const ZERO: Self;
    fn pushed(self, code: u32) -> Self;
    fn into_keys(keys: Vec<Self>) -> GramKeys;
}

impl GramKey for u32 {
    const ZERO: Self = 0;
    fn pushed(self, code: u32) -> Self {
        (self << 8) | code
    }
    fn into_keys(keys: Vec<Self>) -> GramKeys {
        GramKeys::Narrow(keys)
    }
}

impl GramKey for u128 {
    const ZERO: Self = 0;
    fn pushed(self, code: u32) -> Self {
        (self << 21) | u128::from(code)
    }
    fn into_keys(keys: Vec<Self>) -> GramKeys {
        GramKeys::Wide(keys)
    }
}

enum GramKeys {
    Narrow(Vec<u32>),
    /// 4-gram keys over a small alphabet (`base <= 64`): two leading codes index `starts`, and the two trailing 6-bit
    /// codes are packed into 12 bits (1.5 bytes per entry).
    Bucketed12 { base: usize, starts: Vec<u32>, keys: Vec<u8> },
    Wide(Vec<u128>),
}

/// Maximum `alphabet.len() + 1` whose 4-gram trailing codes pack into 12 bits (`2 * 6`).
const GRAM_BUCKETED12_MAX_BASE: usize = 64;
/// Minimum 4-gram count before bucketed 12-bit packing beats flat `Vec<u32>`.
const GRAM_BUCKETED12_MIN_ENTRIES: usize = 1024;
/// First code point covered by the direct Cyrillic lookup table in [`GramCounts`].
const GRAM_CYRILLIC_LUT_BASE: usize = 0x0400;
/// Length of the direct Cyrillic lookup table in [`GramCounts`].
const GRAM_CYRILLIC_LUT_LEN: usize = 96;
/// Stack buffer width for padded character codes in [`LanguageModel::raw_ngram_score_with_trigram_ratio`].
const GRAM_STACK_CODES: usize = 64;

/// Sentinel count slot for gram counts above `u16::MAX - 1`.
const GRAM_COUNT_APART: u16 = u16::MAX;
/// Upper code-point bound handled by the fast stack bitset in `GramCounts::build`.
const GRAM_FAST_BITSET_LIMIT: usize = 0x8000;

#[inline]
fn pack12_get(bytes: &[u8], index: usize) -> u16 {
    let base = (index / 2) * 3;
    if index.is_multiple_of(2) {
        (u16::from(bytes[base]) << 4) | (u16::from(bytes[base + 1]) >> 4)
    } else {
        (u16::from(bytes[base + 1] & 0x0F) << 8) | u16::from(bytes[base + 2])
    }
}

/// One `Counter` of grams of an order: sorted keys and compact counts (`u16` plus rare `u32` overflow).
struct GramCounter {
    keys: GramKeys,
    counts: Vec<u16>,
    apart: Vec<(u32, u32)>,
    total: u64,
    /// `total + alpha * vocabulary` of `raw_ngram_score`.
    denominator: f64,
}

impl GramCounter {
    fn new<K: GramKey>(counted: HashMap<K, u32, BuildHasherDefault<MixHasher>>, order: usize, base: Option<usize>) -> Self {
        let mut entries: Vec<(K, u32)> = counted.into_iter().collect();
        entries.sort_unstable();
        let total: u64 = entries.iter().map(|entry| u64::from(entry.1)).sum();
        let vocabulary = entries.len() + LANGUAGE_MODEL_UNSEEN_GRAM_VOCABULARY;
        let mut counts = Vec::with_capacity(entries.len());
        let mut apart = Vec::new();
        for (index, &(_, count)) in entries.iter().enumerate() {
            if count < u32::from(GRAM_COUNT_APART) {
                counts.push(count.to::<u16>());
            } else {
                counts.push(GRAM_COUNT_APART);
                apart.push((index.to::<u32>(), count));
            }
        }
        apart.shrink_to_fit();
        let raw_keys = K::into_keys(entries.into_iter().map(|entry| entry.0).collect());
        let keys = match (raw_keys, order, base) {
            (GramKeys::Narrow(narrow), 4, Some(base)) if base <= GRAM_BUCKETED12_MAX_BASE && narrow.len() >= GRAM_BUCKETED12_MIN_ENTRIES => {
                let buckets = base * base;
                let mut starts = vec![0_u32; buckets + 1];
                let mut packed = vec![0_u8; (narrow.len() * 3).div_ceil(2)];
                for (pos, key) in narrow.into_iter().enumerate() {
                    let c0 = ((key >> 24) & 0xFF).to::<usize>();
                    let c1 = ((key >> 16) & 0xFF).to::<usize>();
                    let c2 = ((key >> 8) & 0x3F).to::<u16>();
                    let c3 = (key & 0x3F).to::<u16>();
                    starts[c0 * base + c1 + 1] += 1;
                    let code12 = (c2 << 6) | c3;
                    let at = (pos / 2) * 3;
                    if pos.is_multiple_of(2) {
                        packed[at] = (code12 >> 4).to::<u8>();
                        packed[at + 1] = ((code12 & 0x0F) << 4).to::<u8>();
                    } else {
                        packed[at + 1] |= (code12 >> 8).to::<u8>();
                        packed[at + 2] = (code12 & 0xFF).to::<u8>();
                    }
                }
                for bucket in 0..buckets {
                    starts[bucket + 1] += starts[bucket];
                }
                GramKeys::Bucketed12 { base, starts, keys: packed }
            }
            (other, _, _) => other,
        };
        GramCounter {
            keys,
            counts,
            apart,
            total,
            denominator: total.to::<f64>() + LANGUAGE_MODEL_GRAM_SMOOTHING * vocabulary.to::<f64>(),
        }
    }

    fn len(&self) -> usize {
        self.counts.len()
    }

    /// `counter.get(gram, 0)` of the gram with these codes.
    fn get(&self, codes: &[u32]) -> u32 {
        let found = match &self.keys {
            GramKeys::Narrow(keys) => {
                if codes.contains(&0) {
                    return 0;
                }
                keys.binary_search(&codes.iter().fold(0u32, |key, &code| key.pushed(code)))
            }
            GramKeys::Bucketed12 { base, starts, keys } => {
                if codes.contains(&0) {
                    return 0;
                }
                let bucket = codes[0].to::<usize>() * *base + codes[1].to::<usize>();
                let target = ((codes[2].to::<u16>()) << 6) | codes[3].to::<u16>();
                let (mut low, mut high) = (starts[bucket].to::<usize>(), starts[bucket + 1].to::<usize>());
                let mut result = Err(low);
                while low < high {
                    let middle = usize::midpoint(low, high);
                    match pack12_get(keys, middle).cmp(&target) {
                        std::cmp::Ordering::Less => low = middle + 1,
                        std::cmp::Ordering::Greater => high = middle,
                        std::cmp::Ordering::Equal => {
                            result = Ok(middle);
                            break;
                        }
                    }
                }
                result
            }
            GramKeys::Wide(keys) => keys.binary_search(&codes.iter().fold(0u128, |key, &code| key.pushed(code))),
        };
        found.map_or(0, |index| match self.counts[index] {
            GRAM_COUNT_APART => {
                let at = self.apart.partition_point(|entry| entry.0.to::<usize>() < index);
                self.apart[at].1
            }
            small => u32::from(small),
        })
    }
}

/// Direct ASCII/Cyrillic code table for [`GramCounts`].
struct GramLut {
    ascii: [u8; 128],
    cyrillic: [u8; GRAM_CYRILLIC_LUT_LEN],
    all_in_lut: bool,
    start_code: u32,
    end_code: u32,
}

impl GramLut {
    fn from_alphabet(chars: &[char]) -> Self {
        let mut ascii = [0_u8; 128];
        let mut cyrillic = [0_u8; GRAM_CYRILLIC_LUT_LEN];
        let mut all_in_lut = true;
        for (index, &c) in chars.iter().enumerate() {
            let code = (index + 1).to::<u8>();
            let cp = c.to::<usize>();
            if cp < ascii.len() {
                ascii[cp] = code;
            } else if (GRAM_CYRILLIC_LUT_BASE..GRAM_CYRILLIC_LUT_BASE + GRAM_CYRILLIC_LUT_LEN).contains(&cp) {
                cyrillic[cp - GRAM_CYRILLIC_LUT_BASE] = code;
            } else {
                all_in_lut = false;
            }
        }
        let start_code = u32::from(ascii[usize::from(b'^')]);
        let end_code = u32::from(ascii[usize::from(b'$')]);
        GramLut { ascii, cyrillic, all_in_lut, start_code, end_code }
    }

    #[inline]
    fn encode(&self, chars: &[char], c: char) -> u32 {
        let cp = c.to::<usize>();
        if cp < self.ascii.len() {
            u32::from(self.ascii[cp])
        } else if (GRAM_CYRILLIC_LUT_BASE..GRAM_CYRILLIC_LUT_BASE + GRAM_CYRILLIC_LUT_LEN).contains(&cp) {
            u32::from(self.cyrillic[cp - GRAM_CYRILLIC_LUT_BASE])
        } else if self.all_in_lut {
            0
        } else {
            chars.binary_search(&c).map_or(0, |index| index.to::<u32>() + 1)
        }
    }
}

/// `gram_counts`: the counters of the orders 2, 3 and 4 and the alphabet their narrow keys are written in.
struct GramCounts {
    /// Sorted; a character's code is its position plus one. `None` where the keys hold code points.
    alphabet: Option<Vec<char>>,
    lut: Option<Box<GramLut>>,
    counters: [GramCounter; 3],
}

fn order_slot(order: usize) -> usize {
    order - LANGUAGE_MODEL_NGRAM_ORDERS[0]
}

impl GramCounts {
    /// `_build_gram_counts`.
    fn build(frequencies: &WordTable) -> Self {
        let eligible = |word: &str| pystr::len(word) >= LANGUAGE_MODEL_MIN_WORD_CHARACTERS && pystr::isalpha(word);
        let mut fast = [0u64; GRAM_FAST_BITSET_LIMIT / 64];
        let mut high: Vec<char> = Vec::new();
        let mut mark = |c: char| {
            let cp = c.to::<usize>();
            if cp < GRAM_FAST_BITSET_LIMIT {
                fast[cp / 64] |= 1_u64 << (cp % 64);
            } else {
                high.push(c);
            }
        };
        mark('^');
        mark('$');
        frequencies.for_each(|word, _| {
            if eligible(word) {
                word.chars().for_each(&mut mark);
            }
        });
        let mut alphabet: Vec<char> = Vec::new();
        for (word_idx, &bits) in fast.iter().enumerate() {
            let mut remaining = bits;
            while remaining != 0 {
                let bit = remaining.trailing_zeros().to::<usize>();
                alphabet.push(char::from_u32((word_idx * 64 + bit).to::<u32>()).expect("marked from char"));
                remaining &= remaining - 1;
            }
        }
        if !high.is_empty() {
            high.sort_unstable();
            high.dedup();
            alphabet.extend(high);
        }
        if alphabet.len() <= PACKED_GRAM_LAST_CODE { Self::counted::<u32>(frequencies, Some(alphabet)) } else { Self::counted::<u128>(frequencies, None) }
    }

    fn counted<K: GramKey>(frequencies: &WordTable, alphabet: Option<Vec<char>>) -> Self {
        let fast_lut: Vec<u32> = match alphabet.as_deref() {
            Some(chars) => {
                let max_bmp = chars.iter().copied().filter(|&c| c.to::<usize>() < GRAM_FAST_BITSET_LIMIT).map(ks_cast::To::to::<usize>).max().unwrap_or(0);
                let mut lut = vec![0_u32; max_bmp + 1];
                for (index, &c) in chars.iter().enumerate() {
                    let cp = c.to::<usize>();
                    if cp < lut.len() {
                        lut[cp] = index.to::<u32>() + 1;
                    }
                }
                lut
            }
            None => Vec::new(),
        };
        let encode = |c: char| -> u32 {
            let cp = c.to::<usize>();
            if cp < fast_lut.len() {
                fast_lut[cp]
            } else {
                encode_with(alphabet.as_deref(), c)
            }
        };
        let mut maps: [HashMap<K, u32, BuildHasherDefault<MixHasher>>; 3] = Default::default();
        let mut codes: Vec<u32> = Vec::new();
        let start_code = encode('^');
        let end_code = encode('$');
        frequencies.for_each(|word, frequency| {
            if pystr::len(word) < LANGUAGE_MODEL_MIN_WORD_CHARACTERS || !pystr::isalpha(word) {
                return;
            }
            // The source counts are highly skewed. Logarithmic weighting keeps frequent words important without
            // erasing legitimate rare forms.
            let log = frequency.max(1).to::<f64>().log2();
            let weight = ((log.to::<i64>() + 1).clamp(1, LANGUAGE_MODEL_MAX_GRAM_WEIGHT)).to::<u32>();
            codes.clear();
            codes.push(start_code);
            codes.extend(word.chars().map(&encode));
            codes.push(end_code);
            for (slot, &order) in LANGUAGE_MODEL_NGRAM_ORDERS.iter().enumerate() {
                for window in codes.windows(order) {
                    let key = window.iter().fold(K::ZERO, |key, &code| key.pushed(code));
                    let count = maps[slot].entry(key).or_insert(0);
                    *count = count.saturating_add(weight);
                }
            }
        });
        let [second, third, fourth] = maps;
        let base = alphabet.as_ref().map(|chars| chars.len() + 1);
        let counters = [
            GramCounter::new(second, LANGUAGE_MODEL_NGRAM_ORDERS[0], base),
            GramCounter::new(third, LANGUAGE_MODEL_NGRAM_ORDERS[1], base),
            GramCounter::new(fourth, LANGUAGE_MODEL_NGRAM_ORDERS[2], base),
        ];
        let lut = alphabet.as_deref().map(|chars| Box::new(GramLut::from_alphabet(chars)));
        GramCounts { alphabet, lut, counters }
    }

    #[inline]
    fn encode_char(&self, c: char) -> u32 {
        match (&self.alphabet, &self.lut) {
            (Some(chars), Some(lut)) => lut.encode(chars, c),
            _ => c.to::<u32>(),
        }
    }

    fn with_padded_codes<R>(&self, normalized: &str, f: impl FnOnce(&[u32]) -> R) -> R {
        let (start_code, end_code) = match &self.lut {
            Some(lut) => (lut.start_code, lut.end_code),
            None => ('^'.to::<u32>(), '$'.to::<u32>()),
        };
        if normalized.len() + 2 <= GRAM_STACK_CODES {
            let mut stack = [0_u32; GRAM_STACK_CODES];
            stack[0] = start_code;
            let mut len = 1;
            for c in normalized.chars() {
                stack[len] = self.encode_char(c);
                len += 1;
            }
            stack[len] = end_code;
            len += 1;
            return f(&stack[..len]);
        }
        let mut codes = Vec::with_capacity(normalized.len() + 2);
        codes.push(start_code);
        codes.extend(normalized.chars().map(|c| self.encode_char(c)));
        codes.push(end_code);
        f(&codes)
    }
}

fn encode_with(alphabet: Option<&[char]>, c: char) -> u32 {
    match alphabet {
        Some(alphabet) => alphabet.binary_search(&c).map_or(0, |index| index.to::<u32>() + 1),
        None => c.to::<u32>(),
    }
}

/// The key of a bigram in its table: normalised words hold letters, `'` and `-` only.
fn bigram_key(left: &str, right: &str) -> String {
    let mut key = String::with_capacity(left.len() + right.len() + 1);
    key.push_str(left);
    key.push('\0');
    key.push_str(right);
    key
}

/// `dict[tuple[str, str], int]` as a table, for `LanguageModel::new`.
pub fn bigram_table<L: AsRef<str>, R: AsRef<str>, I: IntoIterator<Item = (L, R, i64)>>(pairs: I) -> WordTable {
    WordTable::from_pairs(pairs.into_iter().map(|(left, right, count)| (bigram_key(left.as_ref(), right.as_ref()), count)))
}

/// The lines a file read in text mode yields: `\n`, `\r\n` and a lone `\r` end a line, nothing else does.
fn universal_lines(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        if let Some(end) = rest.find(['\n', '\r']) {
            let line = rest.get(..end).unwrap_or_default();
            let skip = if rest.get(end..).unwrap_or_default().starts_with("\r\n") { 2 } else { 1 };
            rest = rest.get(end + skip..).unwrap_or_default();
            Some(line)
        } else {
            let line = rest;
            rest = "";
            Some(line)
        }
    })
}

/// A count as the tables hold it: the frozen files have small ones, and Python's are unbounded.
fn count_value(count: i128) -> i64 {
    i64::try_from(count).unwrap_or(if count < 0 { i64::MIN } else { i64::MAX })
}

/// What a language model is built from: the lexicon, its bigrams and where they came from.
pub struct LexiconTables {
    pub frequencies: WordTable,
    pub bigrams: WordTable,
    pub source: String,
}

/// Frequency lexicon + Hunspell morphology + smoothed character n-grams.
pub struct LanguageModel {
    pub locale: String,
    pub frequencies: Arc<WordTable>,
    /// Keys are `left\0right`; ask `bigram`.
    pub bigrams: WordTable,
    pub maximum: i64,
    pub maximum_bigram: i64,
    pub speller: Box<dyn SpellChecker>,
    pub source: String,
    gram_counts: GramCounts,
    pub ngram_mean: f64,
    pub ngram_deviation: f64,
}

impl LanguageModel {
    /// `LanguageModel(locale, frequencies, source, bigrams)`. `enable_spellcheck=False` is `DisabledSpellChecker`.
    pub fn new(locale: &str, frequencies: impl Into<Arc<WordTable>>, source: &str, bigrams: WordTable, speller: Box<dyn SpellChecker>) -> Self {
        let frequencies: Arc<WordTable> = frequencies.into();
        let maximum = frequencies.max_value().unwrap_or(1);
        let maximum_bigram = bigrams.max_value().unwrap_or(1);
        let source = if speller.available() { format!("{source}; Hunspell: {}", speller.source()) } else { source.to_string() };
        let mut model = LanguageModel {
            locale: locale.to_string(),
            maximum,
            maximum_bigram,
            speller,
            source,
            gram_counts: GramCounts::build(&frequencies),
            frequencies,
            bigrams,
            ngram_mean: LANGUAGE_MODEL_DEFAULT_NGRAM_MEAN,
            ngram_deviation: 1.0,
        };
        let calibration = model.calibration();
        if !calibration.is_empty() {
            model.ngram_mean = fmean(&calibration).unwrap_or(LANGUAGE_MODEL_DEFAULT_NGRAM_MEAN);
        }
        if calibration.len() > 1 {
            model.ngram_deviation = pstdev(&calibration).unwrap_or(1.0);
        }
        if model.ngram_deviation < LANGUAGE_MODEL_MIN_NGRAM_DEVIATION {
            model.ngram_deviation = 1.0;
        }
        model
    }

    /// The raw scores of the most frequent words, most frequent first and then by word.
    fn calibration(&self) -> Vec<f64> {
        let mut order: Vec<u32> = (0..self.frequencies.len().to::<u32>()).collect();
        let limit = LANGUAGE_MODEL_CALIBRATION_WORD_LIMIT;
        let cmp = |a: &u32, b: &u32| {
            self.frequencies.value_at(b.to::<usize>()).cmp(&self.frequencies.value_at(a.to::<usize>())).then_with(|| a.cmp(b))
        };
        if order.len() > limit {
            order.select_nth_unstable_by(limit, cmp);
            order.truncate(limit);
        }
        order.sort_unstable_by(cmp);
        let mut word = String::new();
        let mut scores = Vec::with_capacity(order.len());
        for &index in &order {
            self.frequencies.words().get_into(index.to::<usize>(), &mut word);
            if pystr::len(&word) >= LANGUAGE_MODEL_CALIBRATION_MIN_CHARACTERS && pystr::isalpha(&word) {
                scores.push(self.raw_ngram_score_normalized(&word));
            }
        }
        scores
    }

    /// The folder the lexicon of this model was read from, as the roots `load_tables` reads that lexicon again from;
    /// none for a model of the emergency words alone. `source` names the lexicon file first (`; Hunspell: …` after it).
    #[must_use]
    pub fn lexicon_roots(&self) -> Vec<PathBuf> {
        let lexicon = Path::new(pystr::strip(self.source.split(';').next().unwrap_or_default()));
        lexicon.parent().filter(|_| lexicon.is_file()).map(Path::to_path_buf).into_iter().collect()
    }

    /// `LanguageModel.load(locale, extra_words)` over given roots, without the Python's cache (see `Resources`).
    pub fn load<S: AsRef<str>, I: IntoIterator<Item = S>>(locale: &str, extra_words: I, roots: &[PathBuf], speller: Box<dyn SpellChecker>) -> Self {
        let tables = Self::load_tables(locale, extra_words, roots);
        LanguageModel::new(locale, tables.frequencies, &tables.source, tables.bigrams, speller)
    }

    /// What `_load_cached` reads and adds, before the model is built on it: a prefix index needs no more than this.
    pub fn load_tables<S: AsRef<str>, I: IntoIterator<Item = S>>(locale: &str, extra_words: I, roots: &[PathBuf]) -> LexiconTables {
        Self::load_tables_with_plain(locale, extra_words, roots).0
    }

    /// Like [`Self::load_tables`], also returning the plain table (lexicon file plus fallback words, before `extra_words`)
    /// so `Resources` does not have to parse the ARPA file a second time for a plain prefix index.
    pub(crate) fn load_tables_with_plain<S: AsRef<str>, I: IntoIterator<Item = S>>(locale: &str, extra_words: I, roots: &[PathBuf]) -> (LexiconTables, WordTable) {
        let mut normalized_extra = WordList::new();
        for word in extra_words {
            let first = Self::normalize_cow(word.as_ref());
            if !first.is_empty() {
                // Casefolding twice is not always the same as once, so re-normalize when the first pass changed text.
                let second = match &first {
                    Cow::Borrowed(same) => Cow::Borrowed(*same),
                    Cow::Owned(changed) => Self::normalize_cow(changed),
                };
                normalized_extra.push(&second);
            }
        }
        let normalized_extra = normalized_extra.sorted_unique();
        Self::load_tables_with_sorted_extra(locale, &normalized_extra, roots)
    }

    /// Variant taking an already-validated sorted-unique normalized [`WordList`] (such as a packaged supplement),
    /// avoiding a duplicate 4 MiB copy of the word list during startup.
    pub(crate) fn load_tables_with_sorted_extra(locale: &str, normalized_extra: &WordList, roots: &[PathBuf]) -> (LexiconTables, WordTable) {
        let path = roots.iter().map(|root| root.join(format!("{locale}.lm"))).find(|path| path.is_file());
        let (base_frequencies, bigrams, source) = match path {
            Some(path) => {
                let (frequencies, bigrams) = Self::read_arpa(&path);
                (frequencies, bigrams, path.display().to_string())
            }
            None => (WordTable::default(), WordTable::default(), EMERGENCY_SOURCE.to_string()),
        };
        let synthetic_frequency =
            base_frequencies.max_value().unwrap_or(SYNTHETIC_FREQUENCY_FLOOR).div_euclid(SYNTHETIC_FREQUENCY_DIVISOR).max(SYNTHETIC_FREQUENCY_FLOOR);
        let mut fallbacks = WordList::new();
        for word in locale_fallbacks(locale) {
            let normalized = Self::normalize_cow(word);
            fallbacks.push(&normalized);
        }
        let fallbacks = fallbacks.sorted_unique();
        let plain = base_frequencies.with_floor(&fallbacks, synthetic_frequency);
        drop(base_frequencies);
        drop(fallbacks);
        let frequencies = if normalized_extra.is_empty() {
            plain.clone()
        } else {
            plain.with_floor(normalized_extra, synthetic_frequency)
        };
        (LexiconTables { frequencies, bigrams, source }, plain)
    }

    /// The same model without Hunspell: `enable_spellcheck=False`.
    #[must_use]
    pub fn disabled_speller() -> Box<dyn SpellChecker> {
        Box::new(DisabledSpellChecker)
    }

    /// Fast borrowing path for [`Self::normalize`]: avoids allocating when `word` is already lowercase ASCII/Cyrillic
    /// letters, apostrophes or hyphens (true for every packaged Russian supplement form and most ARPA words).
    fn normalize_cow(word: &str) -> Cow<'_, str> {
        let already = word.chars().all(|c| c.is_ascii_lowercase() || ('а'..='я').contains(&c) || c == 'ё' || c == '\'' || c == '-');
        if already {
            Cow::Borrowed(word)
        } else {
            Cow::Owned(Self::normalize(word))
        }
    }

    #[must_use]
    pub fn normalize(word: &str) -> String {
        pystr::casefold(word).chars().filter(|&c| ucd::isalpha(c) || c == '\'' || c == '-').collect()
    }

    /// `read_arpa`: the unigrams and bigrams of an ARPA file; both empty when it cannot be read.
    pub fn read_arpa(path: &Path) -> (WordTable, WordTable) {
        use std::io::BufRead as _;
        let Ok(file) = std::fs::File::open(path) else {
            return (WordTable::default(), WordTable::default());
        };
        let mut reader = std::io::BufReader::with_capacity(64 * 1024, file);
        let mut raw_line = Vec::new();
        let (mut unigrams, mut bigrams) = (TableBuilder::new(), TableBuilder::new());
        let mut section = 0;
        loop {
            raw_line.clear();
            let Ok(bytes) = reader.read_until(b'\n', &mut raw_line) else {
                return (WordTable::default(), WordTable::default());
            };
            if bytes == 0 {
                break;
            }
            let text = String::from_utf8_lossy(&raw_line);
            for line in universal_lines(&text) {
                if line == r"\1-grams:" {
                    section = 1;
                    continue;
                }
                if line == r"\2-grams:" {
                    section = ARPA_BIGRAM_SECTION;
                    continue;
                }
                if line.starts_with('\\') {
                    section = 0;
                    continue;
                }
                if section == 0 || line.is_empty() {
                    continue;
                }
                let Some((count_text, payload)) = line.split_once(' ') else {
                    continue;
                };
                if payload.starts_with('<') {
                    continue;
                }
                let Some(count) = py_int(count_text).map(count_value) else {
                    continue;
                };
                if section == 1 {
                    let token = Self::normalize_cow(payload);
                    if pystr::len(&token) >= LANGUAGE_MODEL_MIN_WORD_CHARACTERS {
                        unigrams.push(&token, count);
                    }
                } else {
                    // Section zero was skipped above and section one was handled by the preceding branch, so only
                    // bigrams remain here.
                    let Some((left, right)) = payload.split_once(' ') else {
                        continue;
                    };
                    let (left, right) = (Self::normalize_cow(left), Self::normalize_cow(right));
                    if !left.is_empty() && !right.is_empty() {
                        bigrams.push(&bigram_key(&left, &right), count);
                    }
                }
            }
        }
        (unigrams.finish(i64::saturating_add), bigrams.finish(i64::saturating_add))
    }

    /// `self.bigrams.get((left, right), 0)`.
    #[must_use]
    pub fn bigram(&self, left: &str, right: &str) -> i64 {
        self.bigrams.get_or_zero(&bigram_key(left, right))
    }

    /// `len(gram_counts[order])`, `_gram_totals[order]`.
    #[must_use]
    pub fn gram_size(&self, order: usize) -> (usize, u64) {
        let counter = &self.gram_counts.counters[order_slot(order)];
        (counter.len(), counter.total)
    }

    /// `gram_counts[order].get(gram, 0)`; the gram must have `order` characters.
    #[must_use]
    pub fn gram_count(&self, order: usize, gram: &str) -> u32 {
        let codes: Vec<u32> = gram.chars().map(|c| encode_with(self.gram_counts.alphabet.as_deref(), c)).collect();
        self.gram_counts.counters[order_slot(order)].get(&codes)
    }

    /// `gram in self._grams`.
    #[must_use]
    pub fn has_gram(&self, gram: &str) -> bool {
        pystr::len(gram) == LANGUAGE_MODEL_TRIGRAM_ORDER && self.gram_count(LANGUAGE_MODEL_TRIGRAM_ORDER, gram) != 0
    }

    fn raw_ngram_score_with_trigram_ratio(&self, normalized: &str) -> (f64, f64) {
        self.gram_counts.with_padded_codes(normalized, |codes| {
            let mut order_scores = [0.0; 3];
            let mut scored = 0;
            let mut trigram_ratio = 0.0;
            for (slot, &order) in LANGUAGE_MODEL_NGRAM_ORDERS.iter().enumerate() {
                // A token too short for an order has no grams of it, and the order is left out.
                if codes.len() < order {
                    continue;
                }
                let counter = &self.gram_counts.counters[slot];
                let grams = codes.windows(order);
                let count = grams.len();
                if order == LANGUAGE_MODEL_TRIGRAM_ORDER {
                    let mut hits = 0usize;
                    order_scores[scored] = py_sum(grams.map(|gram| {
                        let freq = counter.get(gram);
                        if freq != 0 {
                            hits += 1;
                        }
                        ((f64::from(freq) + LANGUAGE_MODEL_GRAM_SMOOTHING) / counter.denominator).ln()
                    })) / count.to::<f64>();
                    trigram_ratio = hits.to::<f64>() / count.to::<f64>();
                } else {
                    order_scores[scored] = py_sum(grams.map(|gram| ((f64::from(counter.get(gram)) + LANGUAGE_MODEL_GRAM_SMOOTHING) / counter.denominator).ln())) / count.to::<f64>();
                }
                scored += 1;
            }
            (fmean(&order_scores[..scored]).unwrap_or(LANGUAGE_MODEL_EMPTY_TOKEN_SCORE), trigram_ratio)
        })
    }

    fn raw_ngram_score_normalized(&self, normalized: &str) -> f64 {
        self.raw_ngram_score_with_trigram_ratio(normalized).0
    }

    #[must_use]
    pub fn raw_ngram_score(&self, word: &str) -> f64 {
        let normalized = Self::normalize_cow(word);
        if normalized.is_empty() {
            return LANGUAGE_MODEL_EMPTY_TOKEN_SCORE;
        }
        self.raw_ngram_score_normalized(&normalized)
    }

    #[must_use]
    pub fn ngram_score(&self, word: &str) -> f64 {
        (self.raw_ngram_score(word) - self.ngram_mean) / self.ngram_deviation
    }

    #[must_use]
    pub fn context_score(&self, previous_word: &str, word: &str) -> f64 {
        let frequency = self.bigram(&Self::normalize_cow(previous_word), &Self::normalize_cow(word));
        if frequency == 0 {
            return 0.0;
        }
        frequency.to::<f64>().ln_1p() / self.maximum_bigram.to::<f64>().ln_1p()
    }

    /// Return the strongest score after dropping one likely typo character (`limit` at its default: no caller changes it).
    #[must_use]
    pub fn best_single_deletion(&self, word: &str) -> WordScore {
        let chars: Vec<char> = word.chars().collect();
        let (length, limit) = (chars.len(), LANGUAGE_MODEL_DELETION_POSITIONS);
        if length < LANGUAGE_MODEL_DELETION_MIN_CHARACTERS {
            return self.score("");
        }
        let mut indices: Vec<usize> = (0..length).collect();
        if length > limit {
            indices = (0..limit).map(|index| (py_round((index * (length - 1)).to::<f64>() / (limit - 1).to::<f64>())).to::<usize>()).collect();
            indices.dedup();
        }
        let scores = indices.into_iter().map(|index| {
            let shorter: String = chars.iter().enumerate().filter(|(position, _)| *position != index).map(|(_, &c)| c).collect();
            self.score(&shorter)
        });
        max_by_key_first(scores, |item| item.value).unwrap_or_else(|| self.score(""))
    }

    /// Whether `word` is known to this model (exact frequency entry or spell checker), identical to `score(word).known`
    /// without computing character n-gram scores.
    #[must_use]
    pub fn is_known(&self, word: &str) -> bool {
        let normalized = Self::normalize_cow(word);
        if normalized.is_empty() {
            return false;
        }
        let lexical_eligible = word.chars().all(|c| ucd::isalpha(c) || c == '\'' || c == '-');
        if !lexical_eligible {
            return false;
        }
        self.frequencies.get_or_zero(&normalized) != 0 || (pystr::isalpha(&normalized) && self.speller.check(&normalized))
    }

    /// Score a token.
    #[must_use]
    pub fn score(&self, word: &str) -> WordScore {
        let normalized = Self::normalize_cow(word);
        if normalized.is_empty() {
            return WordScore {
                value: LANGUAGE_MODEL_EMPTY_TOKEN_SCORE,
                known: false,
                frequency: 0,
                gram_ratio: 0.0,
                exact: false,
                spell_known: false,
                ngram_score: LANGUAGE_MODEL_NATURALNESS_MIN,
                invalid_ratio: 1.0,
                raw_ngram_score: LANGUAGE_MODEL_NATURALNESS_MIN,
            };
        }
        let lexical_eligible = word.chars().all(|c| ucd::isalpha(c) || c == '\'' || c == '-');
        let frequency = if lexical_eligible { self.frequencies.get_or_zero(&normalized) } else { 0 };
        let exact = frequency != 0;
        let spell_known = lexical_eligible && pystr::isalpha(&normalized) && self.speller.check(&normalized);
        let known = exact || spell_known;
        let (raw_score, ratio) = self.raw_ngram_score_with_trigram_ratio(&normalized);
        let invalid_ratio = 1.0 - ratio;
        let score = (raw_score - self.ngram_mean) / self.ngram_deviation;
        let limited = score.min(LANGUAGE_MODEL_NATURALNESS_MAX);
        let raw_naturalness = if limited > LANGUAGE_MODEL_NATURALNESS_MIN { limited } else { LANGUAGE_MODEL_NATURALNESS_MIN };
        let mut naturalness = raw_naturalness;
        let mut lexical = 0.0;
        if exact {
            let popularity = frequency.to::<f64>().ln_1p() / self.maximum.to::<f64>().ln_1p();
            lexical = LANGUAGE_MODEL_EXACT_WORD_BASE_SCORE + LANGUAGE_MODEL_POPULARITY_WEIGHT * popularity;
        } else if spell_known {
            lexical = LANGUAGE_MODEL_SPELL_KNOWN_SCORE;
        }
        if known && LANGUAGE_MODEL_KNOWN_WORD_NATURALNESS_FLOOR > naturalness {
            naturalness = LANGUAGE_MODEL_KNOWN_WORD_NATURALNESS_FLOOR;
        }
        let value = lexical + LANGUAGE_MODEL_NATURALNESS_WEIGHT * naturalness - LANGUAGE_MODEL_INVALID_RATIO_WEIGHT * invalid_ratio;
        WordScore { value, known, frequency, gram_ratio: ratio, exact, spell_known, ngram_score: naturalness, invalid_ratio, raw_ngram_score: raw_naturalness }
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn a_lexicon_of_more_letters_than_the_packed_keys_hold_and_the_sizes_of_its_grams() {
        let words: Vec<(String, i64)> = (0x4e00..0x4e00 + 300_u32).map(|code| (format!("{0}{0}{0}", char::from_u32(code).unwrap()), 5)).collect();
        let frequencies = WordTable::from_pairs(words.iter().map(|(word, count)| (word.as_str(), *count)));
        let model = LanguageModel::new("en_US", frequencies, "test", WordTable::default(), LanguageModel::disabled_speller());
        assert!(model.gram_size(2).0 > 0);
        assert!(model.gram_size(2).1 > 0);
        let known = format!("{0}{0}{0}", '\u{4e00}');
        assert!(model.raw_ngram_score(&known) > f64::NEG_INFINITY);
        assert!(model.score(&known).gram_ratio > 0.0);
        assert!(model.score("\u{4e00}a\u{4e01}").gram_ratio >= 0.0);
    }

    #[test]
    fn a_word_or_pair_of_nothing_but_signs_is_left_out() {
        let folder = std::env::temp_dir().join(format!("ks-lang-arpa-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("signs.lm");
        std::fs::write(&path, "\\1-grams:\n-1 hello\n\\2-grams:\n-1 !!! hello\n-1 hello !!!\n-1 hello world\n").unwrap();
        let (unigrams, bigrams) = LanguageModel::read_arpa(&path);
        assert!(unigrams.get("hello").is_some());
        assert_eq!(bigrams.len(), 1);
        let tables = LanguageModel::load_tables("en_US", ["!!!", "word"], std::slice::from_ref(&folder));
        assert!(tables.frequencies.get("word").is_some());
        assert!(tables.frequencies.get("!!!").is_none());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn the_most_natural_of_words_is_held_at_the_ceiling() {
        let words: Vec<(String, i64)> = vec![("aaaa".to_owned(), i64::MAX / 4), ("bbbb".to_owned(), 1)];
        let frequencies = WordTable::from_pairs(words.iter().map(|(word, count)| (word.as_str(), *count)));
        let model = LanguageModel::new("en_US", frequencies, "test", WordTable::default(), LanguageModel::disabled_speller());
        assert!(model.score("aaaaaaaa").ngram_score <= LANGUAGE_MODEL_NATURALNESS_MAX);
    }
    use crate::spellcheck::FnSpellChecker;

    #[test]
    fn a_table_with_a_very_large_alphabet_and_the_hashes_of_its_keys() {
        let words: Vec<(String, i64)> = (0x4e00..0x4e00 + 300_u32).map(|code| (char::from_u32(code).unwrap().to_string(), 5)).collect();
        let frequencies = WordTable::from_pairs(words.iter().map(|(word, count)| (word.as_str(), *count)));
        let model = LanguageModel::new("en_US", frequencies, "test", WordTable::default(), LanguageModel::disabled_speller());
        assert!(model.raw_ngram_score("\u{4e00}") > f64::NEG_INFINITY);
        let mut hasher = MixHasher(0);
        hasher.write(b"ab");
        let first = hasher.finish();
        hasher.write_u128(1);
        assert_ne!(first, hasher.finish());
    }

    #[test]
    fn counts_outside_the_range_and_models_with_nothing_to_measure() {
        assert_eq!((count_value(-1), count_value(i128::MIN), count_value(i128::MAX)), (-1, i64::MIN, i64::MAX));
        let empty = LanguageModel::new("en_US", WordTable::default(), "test", WordTable::default(), LanguageModel::disabled_speller());
        assert_eq!(empty.ngram_deviation.to_bits(), 1.0_f64.to_bits());
        let one = LanguageModel::new("en_US", WordTable::from_pairs([("a", 5)]), "test", WordTable::default(), LanguageModel::disabled_speller());
        assert_eq!(one.ngram_deviation.to_bits(), 1.0_f64.to_bits());
        let equal = LanguageModel::new("en_US", WordTable::from_pairs([("a", 5), ("b", 5)]), "test", WordTable::default(), LanguageModel::disabled_speller());
        assert_eq!(equal.ngram_deviation.to_bits(), 1.0_f64.to_bits());
        assert!(!tiny().has_gram("ab"));
    }

    #[test]
    fn an_arpa_file_that_is_gone_or_names_no_word() {
        let (unigrams, bigrams) = LanguageModel::read_arpa(Path::new("/nonexistent.arpa"));
        assert!(unigrams.is_empty() && bigrams.is_empty());
        let file = std::env::temp_dir().join(format!("ks-arpa-{}.arpa", std::process::id()));
        std::fs::write(&file, "\\\\data\\\\\n\\\\1-grams:\n-1 a\n\\\\2-grams:\n-1 1 b\n-1 a 2\n-1 a b\n").unwrap();
        let (_, bigrams) = LanguageModel::read_arpa(&file);
        assert!(bigrams.len() <= 1);
        std::fs::remove_file(file).unwrap();
        let tables = LanguageModel::load_tables("en_US", ["123"], &[]);
        assert!(!tables.frequencies.is_empty());
    }

    fn tiny() -> LanguageModel {
        let frequencies = WordTable::from_pairs([("hello", 1000), ("help", 500), ("world", 2000), ("it's", 7), ("a", 9)]);
        let bigrams = bigram_table([("hello", "world", 9), ("help", "me", 3)]);
        LanguageModel::new("en_US", frequencies, "test", bigrams, LanguageModel::disabled_speller())
    }

    #[test]
    fn normalizes_like_python() {
        assert_eq!(LanguageModel::normalize("Straße-1'x"), "strasse-'x");
        assert_eq!(LanguageModel::normalize("123"), "");
        assert_eq!(LanguageModel::normalize("ПРИВЕТ"), "привет");
    }

    #[test]
    fn universal_newlines() {
        let lines: Vec<&str> = universal_lines("a\r\nb\rc\n\nd").collect();
        assert_eq!(lines, ["a", "b", "c", "", "d"]);
        assert_eq!(universal_lines("").count(), 0);
        assert_eq!(universal_lines("a\u{2028}b\x0c").count(), 1);
    }

    #[test]
    #[expect(clippy::float_cmp, reason = "the exact double is the meaning here, as it is in the Python this was checked against")]
    fn scores_a_small_lexicon() {
        let model = tiny();
        assert_eq!(model.maximum, 2000);
        assert_eq!(model.source, "test");
        let empty = model.score("123");
        assert_eq!((empty.value, empty.known, empty.ngram_score, empty.invalid_ratio), (-30.0, false, -15.0, 1.0));
        let hello = model.score("Hello");
        assert!(hello.exact && hello.known && hello.frequency == 1000 && hello.gram_ratio == 1.0);
        let symbol = model.score("hello1");
        assert_eq!(symbol.frequency, 0);
        assert!(model.has_gram("^he") && !model.has_gram("xyz"));
        assert_eq!(model.gram_count(2, "he"), 10 + 9);
        assert!(model.context_score("Hello", "WORLD") > 0.99);
        assert_eq!(model.context_score("world", "hello"), 0.0);
        assert_eq!(model.best_single_deletion("hi").value, -30.0);
        assert_eq!(model.best_single_deletion("hellno").frequency, 1000);
        assert_eq!(model.score("x").raw_ngram_score, model.ngram_score("x").clamp(-15.0, 4.0));
    }

    #[test]
    fn the_speller_counts_for_alphabetic_forms_only() {
        let frequencies = WordTable::from_pairs([("hello", 1000), ("world", 2000), ("again", 300)]);
        let speller = FnSpellChecker::new("/d.dic", |word: &str| word == "hellos" || word == "a-b");
        let model = LanguageModel::new("en_US", frequencies, "test", WordTable::default(), Box::new(speller));
        assert_eq!(model.source, "test; Hunspell: /d.dic");
        let known = model.score("HELLOS");
        assert!(known.spell_known && known.known && !known.exact);
        assert!(!model.score("a-b").spell_known);
    }

    #[test]
    fn no_file_leaves_the_fallback_words() {
        let tables = LanguageModel::load_tables("ru_RU", ["Абв", "12"], &[PathBuf::from("/nonexistent-ks-lang")]);
        assert_eq!(tables.source, EMERGENCY_SOURCE);
        assert_eq!(tables.frequencies.get("абв"), Some(SYNTHETIC_FREQUENCY_FLOOR));
        assert_eq!(tables.frequencies.get("привет"), Some(SYNTHETIC_FREQUENCY_FLOOR));
        assert_eq!(tables.frequencies.len(), locale_fallbacks("ru_RU").len() + 1);
        assert!(LanguageModel::load_tables("de_DE", [""; 0], &[]).frequencies.is_empty());
    }

    #[test]
    fn reads_an_arpa_file() {
        let path = std::env::temp_dir().join(format!("ks-lang-arpa-{}.lm", std::process::id()));
        std::fs::write(&path, "\\data\\\r\nngram 1=3\n\n\\1-grams:\n5 AB\n3 ab\n1 <s>\nx yz\n٣ cd\n7 e\n9\n\\2-grams:\n2 AB cd\n1 <s> ab\n4 ab\n\\end\\\n9 zz\n".as_bytes()).unwrap();
        let (unigrams, bigrams) = LanguageModel::read_arpa(&path);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(unigrams.iter().collect::<Vec<_>>(), [("ab".to_owned(), 8), ("cd".to_owned(), 3)]);
        assert_eq!(bigrams.get(&bigram_key("ab", "cd")), Some(2));
        assert_eq!(bigrams.len(), 1);
    }

    #[test]
    fn roots_put_the_override_first() {
        let roots = model_roots_from(Some(if cfg!(windows) { "a;;b" } else { "a::b" }), Path::new("res"));
        assert_eq!(roots[..3], [PathBuf::from("a"), PathBuf::from("b"), Path::new("res").join("models")]);
        assert_eq!(roots.len(), 5);
    }

    #[test]
    fn gram_counter_handles_non_bmp_alphabetic_words() {
        let word = "\u{10428}\u{10429}ab";
        let freqs = WordTable::from_pairs([(word, 10), ("abcd", 20)]);
        let model = LanguageModel::new("test", freqs, "test", WordTable::default(), LanguageModel::disabled_speller());
        assert!(model.score(word).known);
        // Long word (> GRAM_STACK_CODES = 64 bytes) exercises heap fallback in `with_padded_codes`.
        let long_word = "а".repeat(40);
        let _ = model.score(&long_word);
        // Directory path triggers `read_until` error path in `read_arpa`.
        let (u, b) = LanguageModel::read_arpa(&std::env::temp_dir());
        assert!(u.is_empty() && b.is_empty());
        // Alphabet of > 64 chars (base > GRAM_BUCKETED12_MAX_BASE) keeps Narrow 4-grams unbucketed.
        let wide_words: Vec<String> = (0x0100_u32..0x0145_u32).filter_map(char::from_u32).map(|c| format!("{c}abc")).collect();
        let wide_freqs = WordTable::from_pairs(wide_words.iter().map(|w| (w.as_str(), 10)));
        let wide_model = LanguageModel::new("test", wide_freqs, "test", WordTable::default(), LanguageModel::disabled_speller());
        assert!(wide_model.score(&wide_words[0]).known);
    }
}
