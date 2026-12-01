//! Small local, learned contextual action policy, separate from Layout Intent.
//!
//! The model is a four-class sparse softmax classifier. It receives the recent sentence, application/field evidence and
//! the existing detector's lexical evidence. The context action trainer produces feature3 weights, the one schema this
//! port reads (the Python still loads the context-v1 schemas 2, 5, 6 and 7 of old artifacts; no such artifact is
//! shipped, and `extract_context_features` is not ported). Probabilities are corpus scores, not a promise of
//! real-world correctness. Hard safety/explicit user intent live in the engine.
//!
//! `context_action_features` imports `ContextEvidence` and `term_bucket` from here and this module imports its
//! extractor; in Rust both are modules of one crate, so the cycle is only two `use` lines.

use ks_cast::To as _;
use crate::constants::{
    ACTION_FEATURE_CHARACTER_TEXT_FIELD_INDEX, ALNUM_FEATURE_PREFIX, BOUNDARY_MISSING_LETTERS, COMMON_FEATURE_PREFIX, CONTEXT_ACTION_FEATURE_VERSION,
    CONTEXT_DOUBTFUL_KEEP_PROBABILITY, CONTEXT_TERM_FREQUENCY_BUCKET_BOUNDS, CONTEXT_TYPO_MIN_CHARACTERS, CYRLETTER_FEATURE_PREFIX,
    DIGIT_DOT_FEATURE_PREFIX, KEPT_FEATURE_PREFIX, LETTER_FEATURE_PREFIX, MAX_CONTEXT_ACTION_MODEL_BYTES,
    MAX_CONTEXT_ACTION_MODEL_FEATURES, MAX_CONTEXT_ALNUM_FREQUENCY_BYTES, MAX_CONTEXT_CAPITALS_FREQUENCY_BYTES,
    MAX_CONTEXT_FEATURE_NAME_CHARACTERS, MAX_CONTEXT_MODEL_BYTES, MAX_CONTEXT_MODEL_VERSION_CHARACTERS, MAX_CONTEXT_SHORT_FREQUENCY_BYTES,
    MAX_CONTEXT_TERM_FREQUENCY_BYTES, MAX_CONTEXT_WEIGHT_MAGNITUDE, MAX_DOUBLE_CAPITALS_FREQUENCY_BYTES, MIN_CONTEXT_CONVERSION_THRESHOLD, RESUME_FEATURE_PREFIX,
    SHORT_FEATURE_PREFIX, UPPER_FEATURE_PREFIX, VARIABLE_FEATURE_PREFIX,
};
use crate::context_action_features::{extract_action_features_with, FeatureMap};
use crate::flat_table::{load_artifact, load_term_frequency, CountTable, CountTables, WeightSpec, WeightTable, ACTION_COUNT};
use ks_lang::tables::{WordList, WordTable};
use ks_lang::{py_sum, LanguageModel, LoadError, WordScore};
use ks_text::{pystr, ucd};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub use crate::input_context::FieldContext;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ContextAction {
    Keep,
    Convert,
    Wait,
    Suggest,
}

/// `ACTIONS`: the order of the four weights of a feature.
pub const ACTIONS: [ContextAction; ACTION_COUNT] = [ContextAction::Keep, ContextAction::Convert, ContextAction::Wait, ContextAction::Suggest];

impl ContextAction {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            ContextAction::Keep => "keep",
            ContextAction::Convert => "convert",
            ContextAction::Wait => "wait",
            ContextAction::Suggest => "suggest",
        }
    }
}

/// Where the text after the word came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AfterOrigin {
    None,
    Field,
    PlannedNextConversion,
    KeptNextWord,
}

impl AfterOrigin {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            AfterOrigin::None => "none",
            AfterOrigin::Field => "field",
            AfterOrigin::PlannedNextConversion => "planned_next_conversion",
            AfterOrigin::KeptNextWord => "kept_next_word",
        }
    }
}

/// How the text before a word was given: as the field holds it, or ending in the other reading of a waiting word the
/// engine asks the next word after (`engine.decide_after_waiting_word)`: a hypothesis, not text that was typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BeforeOrigin {
    Field,
    PlannedPreviousReading,
}

impl BeforeOrigin {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            BeforeOrigin::Field => "field",
            BeforeOrigin::PlannedPreviousReading => "planned_previous_reading",
        }
    }
}

/// Characters that mark a path, an address or an identifier inside a token.
pub const TECHNICAL_MARKS: &str = "_/@\\=<>";
/// Signs stripped off both ends of a token before its frequency is looked up, as when it was counted.
pub const TERM_EDGE_SIGNS: &str = ".,!?:;\"'()[]{}<>«»-";
/// The file names of the three count tables, in the `models` folder.
pub const TERM_FREQUENCY_FILE: &str = "context-term-frequency.json";
pub const ALNUM_FREQUENCY_FILE: &str = "context-alnum-frequency.json";
pub const SHORT_FREQUENCY_FILE: &str = "context-short-frequency.json";
/// The table of tokens spelled in capitals the upper-case head reads, in the `models` folder.
pub const CAPITALS_FREQUENCY_FILE: &str = "context-capitals-frequency.json";
/// The table of words Russian text writes with two capitals at their start on purpose (`ВКонтакте`), in the `models`
/// folder: the engine keeps such a word as typed where it fixes Shift held one letter too long. The context model does
/// not read it.
pub const DOUBLE_CAPITALS_FREQUENCY_FILE: &str = "double-capitals-frequency.json";
pub const ARTIFACT_FILE: &str = "context_policy_v1.json";
/// The schema of the frozen baseline model the sealed tests compare a candidate with.
pub const BASELINE_FEATURE_VERSION: i64 = 2;
pub const TERM_ALPHABETS: [&str; 4] = ["cyrillic", "english", "latin", "russian"];
pub const ALNUM_ALPHABETS: [&str; 2] = ["cyrillic", "latin"];
/// The section of the short-token table that counts the words of two or three letters, Cyrillic or Latin, right after a
/// word of Cyrillic letters on a line of Russian technical text: the common-reading head reads it. The short-token head
/// reads `cyrillic`.
pub const SHORT_AFTER_CYRILLIC: &str = "after_cyrillic";
pub const SHORT_ALPHABETS: [&str; 2] = [SHORT_AFTER_CYRILLIC, "cyrillic"];

#[derive(Clone, Debug, PartialEq)]
pub struct ContextEvidence {
    pub original: String,
    pub alternative: String,
    pub source_group: i64,
    pub field: FieldContext,
    pub trigger: String,
    pub baseline_convert: bool,
    pub source_known: bool,
    pub target_known: bool,
    pub score_delta: f64,
    pub source_score: Option<WordScore>,
    pub target_score: Option<WordScore>,
    pub model_probability: Option<f64>,
    pub model_threshold: Option<f64>,
    pub literal_tail: String,
    pub ortho_score: Option<f64>,
    pub ortho_threshold: Option<f64>,
    /// The orthotactic model's log-probability a key of the reading its total judged (`OrthoScore::reading`, the end of
    /// the word counted as a key, as the model's plausibility feature counts it): in the channel of the layout the token
    /// was typed in, and in the other layout's channel. A word no lexicon knows in either reading is told apart by them
    /// as a person tells it by its letters (the feel head).
    pub ortho_typed_mean: Option<f64>,
    pub ortho_other_mean: Option<f64>,
    pub boundary_text: String,
    pub after_origin: AfterOrigin,
    pub before_origin: BeforeOrigin,
    pub source_identifier: bool,
    pub target_identifier: bool,
    /// Whether the token as typed is a Latin word one edit from an identifier of the index and no identifier itself
    /// (`one_edit_from_identifier`): a command mistyped, which stays as typed.
    pub source_near_identifier: bool,
    /// Whether the reading is no word itself but one typo away from one (`one_typo_from_word`).
    pub source_typo: bool,
    pub target_typo: bool,
    /// Whether the reading is a word that opens sentences of its language (`short_words.opens_sentences`).
    pub source_opening: bool,
    pub target_opening: bool,
    /// Whether letters were typed into the middle of a word whose other letters are all in the other layout
    /// (`engine.decide_inside_word)`: the question is then what the whole word is.
    pub inside: bool,
    /// A training frame whose token reads as uncounted in every term table, as a term no table holds does at serving
    /// (`context_action_features.own_bucket`); never set outside training.
    pub term_counts_dropped: bool,
}

impl ContextEvidence {
    /// The evidence with its defaults (`ContextEvidence(original, alternative, source_group, field)`).
    #[must_use]
    pub fn new(original: &str, alternative: &str, source_group: i64, field: FieldContext) -> Self {
        ContextEvidence {
            original: original.to_string(),
            alternative: alternative.to_string(),
            source_group,
            field,
            trigger: "space".to_string(),
            baseline_convert: false,
            source_known: false,
            target_known: false,
            score_delta: 0.0,
            source_score: None,
            target_score: None,
            model_probability: None,
            model_threshold: None,
            literal_tail: String::new(),
            ortho_score: None,
            ortho_threshold: None,
            ortho_typed_mean: None,
            ortho_other_mean: None,
            boundary_text: String::new(),
            after_origin: AfterOrigin::None,
            before_origin: BeforeOrigin::Field,
            source_identifier: false,
            target_identifier: false,
            source_near_identifier: false,
            source_typo: false,
            target_typo: false,
            source_opening: false,
            target_opening: false,
            inside: false,
            term_counts_dropped: false,
        }
        .finished()
    }

    /// `__post_init__`: replacing literal field contents must not retain a stale empty flag. A planned conversion is
    /// explicit and remains subject to validation. Call it again after changing `field` or `after_origin`.
    #[must_use]
    pub fn finished(mut self) -> Self {
        if matches!(self.after_origin, AfterOrigin::None | AfterOrigin::Field) {
            self.after_origin = if self.field.after.is_empty() { AfterOrigin::None } else { AfterOrigin::Field };
        }
        self
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ContextPrediction {
    pub action: ContextAction,
    pub probability: f64,
    pub probabilities: [f64; ACTION_COUNT],
    pub model_version: String,
    pub supported: bool,
}

#[must_use]
pub fn normalized(text: &str) -> String {
    ks_text::normalize::nfc(&pystr::casefold(text))
}

/// A reading that is no word of the lexicon but one typo away from one.
///
/// One letter extra, missing or wrong, or two neighbours swapped: `фпривет` is `привет` with a stray key in front. Only
/// the frequency lexicon is read, as for the boundary model's misspellings, so the check costs dictionary lookups and
/// no spell checker calls. Short readings are not checked: almost every short string has a neighbour in a lexicon this
/// large.
#[must_use]
pub fn one_typo_from_word(text: &str, model: &LanguageModel) -> bool {
    let word = LanguageModel::normalize(text);
    if pystr::len(&word) < CONTEXT_TYPO_MIN_CHARACTERS || word != pystr::casefold(text) || !pystr::isalpha(&word) || model.frequencies.get_or_zero(&word) != 0 {
        return false;
    }
    let letters = BOUNDARY_MISSING_LETTERS.iter().find(|entry| entry.0 == model.locale).map_or("", |entry| entry.1);
    let mut bounds: Vec<(usize, char)> = word.char_indices().collect();
    let count = bounds.len();
    bounds.push((word.len(), '\0'));
    let mut candidate = String::with_capacity(word.len() + 4);
    let words = model.frequencies.words();
    let mut insert_limit = bounds.len();
    for index in 0..count {
        let (start, current) = bounds[index];
        let next = bounds[index + 1].0;
        let head = word.get(..start).unwrap_or_default();
        // Every deletion, transposition, substitution, and insertion at or past `index` starts with `head`; if no
        // lexicon word starts with `head`, none of them can match.
        if index > 0 && !words.has_prefix(head) {
            insert_limit = index;
            break;
        }
        let tail = word.get(next..).unwrap_or_default();
        candidate.clear();
        candidate.push_str(head);
        candidate.push_str(tail);
        if model.frequencies.get_or_zero(&candidate) != 0 {
            return true;
        }
        if index + 1 < count {
            let first = bounds[index + 1].1;
            let after_swap = bounds[index + 2].0;
            candidate.clear();
            candidate.push_str(head);
            candidate.push(first);
            candidate.push(current);
            candidate.push_str(word.get(after_swap..).unwrap_or_default());
            if model.frequencies.get_or_zero(&candidate) != 0 {
                return true;
            }
        }
        for letter in letters.chars() {
            if letter != current {
                candidate.clear();
                candidate.push_str(head);
                candidate.push(letter);
                candidate.push_str(tail);
                if model.frequencies.get_or_zero(&candidate) != 0 {
                    return true;
                }
            }
        }
    }
    for &(split, _) in &bounds[..insert_limit] {
        let head = word.get(..split).unwrap_or_default();
        if split == word.len() && !words.has_prefix(head) {
            break;
        }
        let tail = word.get(split..).unwrap_or_default();
        for letter in letters.chars() {
            candidate.clear();
            candidate.push_str(head);
            candidate.push(letter);
            candidate.push_str(tail);
            if model.frequencies.get_or_zero(&candidate) != 0 {
                return true;
            }
        }
    }
    false
}

// ---------------------------------------------------------------- the count tables

/// The endings (or beginnings) of two and three letters of the words of Russian prose, with how many words have each.
#[derive(Default)]
pub struct AffixCounts {
    entries: Vec<(String, u32)>,
}

impl AffixCounts {
    #[must_use]
    pub fn get(&self, affix: &str) -> u64 {
        self.entries.binary_search_by(|entry| entry.0.as_str().cmp(affix)).map_or(0, |found| u64::from(self.entries[found].1))
    }

    fn build(table: &CountTable, ending: bool) -> Self {
        let mut counts: HashMap<String, u32> = HashMap::new();
        // Built on the first word that asks, which then waited for it: a text for every affix of every word was half a
        // million allocations. An affix is copied once, when it is first met; the letters' places reuse one buffer.
        let mut chars: Vec<(usize, char)> = Vec::new();
        table.for_each(|word, _| {
            chars.clear();
            chars.extend(word.char_indices());
            for size in crate::constants::TERM_HEAD_ENDING_LETTERS {
                if chars.len() > *size {
                    let affix = if ending { word.get(chars[chars.len() - size].0..).unwrap_or_default() } else { word.get(..chars[*size].0).unwrap_or_default() };
                    match counts.get_mut(affix) {
                        Some(count) => *count += 1,
                        None => drop(counts.insert(affix.to_owned(), 1)),
                    }
                }
            }
        });
        let mut entries: Vec<(String, u32)> = counts.into_iter().collect();
        entries.sort_unstable();
        AffixCounts { entries }
    }
}

/// The file of tokens spelled in capitals (`CAPITALS_FREQUENCY_FILE`), as `ks-train capitals` writes it: each source apart,
/// a token by its capital spelling. Its scope and its sources are read and set aside: they say where the counts come from.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct CapitalsFile {
    #[serde(rename = "scope")]
    _scope: String,
    #[serde(rename = "sources")]
    _sources: serde::de::IgnoredAny,
    minimum_count: u64,
    web_cyrillic: BTreeMap<String, u64>,
    web_latin: BTreeMap<String, u64>,
    technical_cyrillic: BTreeMap<String, u64>,
    technical_latin: BTreeMap<String, u64>,
    iso4217: Vec<String>,
    lexicon_capitals: Vec<String>,
}

/// How often a token is spelled in capitals: in Russian web and news text (the Leipzig word lists) and in Russian
/// technical text (ru.stackoverflow 2023), each for Cyrillic and Latin tokens apart; whether a Latin token is a currency
/// code of ISO 4217; whether the Russian lexicon writes a Cyrillic one in capitals. A token is looked up by its capital
/// spelling; one the file does not hold is counted nought times. The tokens lie in sorted tables of one arena each,
/// not in maps of `String`s: 14 000 tokens take a quarter of the memory so.
#[derive(Default)]
pub struct CapitalCounts {
    web: WordTable,
    technical: WordTable,
    currencies: WordList,
    lexicon: WordList,
}

impl CapitalCounts {
    /// How often Russian web and news text spells the token so.
    #[must_use]
    pub fn web(&self, capitals: &str) -> u64 {
        self.web.get(capitals).map_or(0, ks_cast::To::to::<u64>)
    }

    /// How often Russian technical text spells the token so.
    #[must_use]
    pub fn technical(&self, capitals: &str) -> u64 {
        self.technical.get(capitals).map_or(0, ks_cast::To::to::<u64>)
    }

    /// Whether the token is a currency code of ISO 4217.
    #[must_use]
    pub fn currency(&self, capitals: &str) -> bool {
        self.currencies.contains_sorted(capitals)
    }

    /// The currency codes of ISO 4217, in order.
    #[must_use]
    pub fn currencies(&self) -> Vec<&str> {
        self.currencies.iter().collect()
    }

    /// Whether the Russian lexicon writes the token in capitals.
    #[must_use]
    pub fn lexicon(&self, capitals: &str) -> bool {
        self.lexicon.contains_sorted(capitals)
    }

    /// The file read and checked: every token letters of one script in capitals, every count at least the file's
    /// minimum; a Latin token among the Cyrillic ones, or the other way round, is refused with the rest.
    pub fn load(path: &Path) -> Result<CapitalCounts, LoadError> {
        let invalid = || LoadError::value("invalid capitals frequency table");
        let length = std::fs::metadata(path).map_err(|error| LoadError::os(&error, path))?.len();
        if length > MAX_CONTEXT_CAPITALS_FREQUENCY_BYTES.to::<u64>() {
            return Err(LoadError::value("capitals frequency table is too large"));
        }
        let bytes = std::fs::read(path).map_err(|error| LoadError::os(&error, path))?;
        let file: CapitalsFile = ks_text::json::loads(&bytes).map_err(|error| LoadError { name: "JSONDecodeError", message: error.to_string() })?;
        let spelled = |token: &str, latin: bool| pystr::isalpha(token) && pystr::isupper(token) && (if latin { token.is_ascii() } else { !token.chars().any(|c| c.is_ascii()) });
        let (mut web, mut technical): (Vec<(&str, i64)>, Vec<(&str, i64)>) = (Vec::new(), Vec::new());
        for (table, latin, into_web) in [(&file.web_cyrillic, false, true), (&file.web_latin, true, true), (&file.technical_cyrillic, false, false), (&file.technical_latin, true, false)] {
            for (token, &count) in table {
                if !spelled(token, latin) || count < file.minimum_count.max(1) {
                    return Err(invalid());
                }
                let target = if into_web { &mut web } else { &mut technical };
                target.push((token, count.to::<i64>()));
            }
        }
        let (mut currencies, mut lexicon) = (WordList::new(), WordList::new());
        for (list, latin, target) in [(&file.iso4217, true, &mut currencies), (&file.lexicon_capitals, false, &mut lexicon)] {
            for token in list {
                if !spelled(token, latin) {
                    return Err(invalid());
                }
                target.push(token);
            }
        }
        // A token given twice keeps its last count, as the map it was inserted into did (`from_pairs`).
        Ok(CapitalCounts { web: WordTable::from_pairs(web), technical: WordTable::from_pairs(technical), currencies: currencies.sorted_unique(), lexicon: lexicon.sorted_unique() })
    }
}

/// The file of words written with two capitals at their start (`DOUBLE_CAPITALS_FREQUENCY_FILE`), as `ks-train capitals`
/// writes it: each word with its counts in the Leipzig word lists. Its scope and its sources are read and set aside.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct DoubleCapitalsFile {
    #[serde(rename = "scope")]
    _scope: String,
    #[serde(rename = "sources")]
    _sources: serde::de::IgnoredAny,
    minimum_count: u64,
    tokens: BTreeMap<String, WrittenCounts>,
}

/// How often the Leipzig word lists write a word as the table holds it, and with only its first letter a capital.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenCounts {
    written: u64,
    capitalised: u64,
}

/// The words Russian text writes with two capitals at their start on purpose: each written so at least the table's
/// minimum count of times and at least as often as with only its first letter a capital (`ВКонтакте` against
/// `Вконтакте`). Shift held one letter too long writes a word far less often so than with one capital (`ЧТо`, `КАк`),
/// and such a word is not in the table.
#[derive(Default)]
pub struct WrittenCapitals {
    words: WordList,
}

impl WrittenCapitals {
    /// Whether Russian text writes `word`, as it stands, with its two capitals on purpose.
    #[must_use]
    pub fn contains(&self, word: &str) -> bool {
        self.words.contains_sorted(word)
    }

    /// The file read and checked: every word letters of one script, written at least the file's minimum count of times
    /// and at least as often as with one capital; a word that is not is refused with the rest.
    pub fn load(path: &Path) -> Result<WrittenCapitals, LoadError> {
        let length = std::fs::metadata(path).map_err(|error| LoadError::os(&error, path))?.len();
        if length > MAX_DOUBLE_CAPITALS_FREQUENCY_BYTES.to::<u64>() {
            return Err(LoadError::value("double capitals frequency table is too large"));
        }
        let bytes = std::fs::read(path).map_err(|error| LoadError::os(&error, path))?;
        let file: DoubleCapitalsFile = ks_text::json::loads(&bytes).map_err(|error| LoadError { name: "JSONDecodeError", message: error.to_string() })?;
        let mut words = WordList::new();
        for (word, counts) in &file.tokens {
            let one_script = word.is_ascii() || !word.chars().any(|character| character.is_ascii());
            if !(pystr::isalpha(word) && one_script) || counts.written < file.minimum_count.max(1) || counts.written < counts.capitalised {
                return Err(LoadError::value("invalid double capitals frequency table"));
            }
            words.push(word);
        }
        // The words come sorted and once each, as the keys of the map they were read into.
        Ok(WrittenCapitals { words })
    }
}

/// How often plain words occur (schemas 7 and 3), read as a model that counts them loads: `latin` and `cyrillic` count
/// words inside Russian text, `english` and `russian` words in text of their own language. The letters-and-digits,
/// short-token and capitals tables are read on first use, as the Python reads them.
pub struct TermTables {
    dir: PathBuf,
    term: CountTables,
    alnum: OnceLock<Result<CountTables, LoadError>>,
    short: OnceLock<Result<CountTables, LoadError>>,
    capitals: OnceLock<Result<CapitalCounts, LoadError>>,
    written: OnceLock<Result<WrittenCapitals, LoadError>>,
    endings: OnceLock<AffixCounts>,
    starts: OnceLock<AffixCounts>,
}

impl TermTables {
    /// `term_frequency()`: read at once, before the keyboard hook starts.
    pub fn load(models_dir: &Path) -> Result<TermTables, LoadError> {
        let term = load_term_frequency(&models_dir.join(TERM_FREQUENCY_FILE), &TERM_ALPHABETS, MAX_CONTEXT_TERM_FREQUENCY_BYTES)?;
        Ok(TermTables {
            dir: models_dir.to_path_buf(),
            term,
            alnum: OnceLock::new(),
            short: OnceLock::new(),
            capitals: OnceLock::new(),
            written: OnceLock::new(),
            endings: OnceLock::new(),
            starts: OnceLock::new(),
        })
    }

    /// `term_frequency()[alphabet]`.
    pub fn term(&self, alphabet: &str) -> &CountTable {
        self.term.alphabet(alphabet)
    }

    /// `_alnum_frequency()`; a table that does not load is a `ValueError` where the Python reads it.
    pub fn alnum(&self) -> Result<&CountTables, LoadError> {
        self.alnum
            .get_or_init(|| load_term_frequency(&self.dir.join(ALNUM_FREQUENCY_FILE), &ALNUM_ALPHABETS, MAX_CONTEXT_ALNUM_FREQUENCY_BYTES))
            .as_ref()
            .map_err(Clone::clone)
    }

    /// `_short_frequency()`.
    pub fn short(&self) -> Result<&CountTables, LoadError> {
        self.short
            .get_or_init(|| load_term_frequency(&self.dir.join(SHORT_FREQUENCY_FILE), &SHORT_ALPHABETS, MAX_CONTEXT_SHORT_FREQUENCY_BYTES))
            .as_ref()
            .map_err(Clone::clone)
    }

    /// The capitals table (`CAPITALS_FREQUENCY_FILE`), read on the first token in capitals the upper-case head is asked about.
    pub fn capitals(&self) -> Result<&CapitalCounts, LoadError> {
        self.capitals.get_or_init(|| CapitalCounts::load(&self.dir.join(CAPITALS_FREQUENCY_FILE))).as_ref().map_err(Clone::clone)
    }

    /// The table of words written with two capitals at their start on purpose (`DOUBLE_CAPITALS_FREQUENCY_FILE`), read on
    /// the first word whose case the engine would fix: a program that never fixes one never reads it.
    pub fn written_capitals(&self) -> Result<&WrittenCapitals, LoadError> {
        self.written.get_or_init(|| WrittenCapitals::load(&self.dir.join(DOUBLE_CAPITALS_FREQUENCY_FILE))).as_ref().map_err(Clone::clone)
    }

    /// `_russian_endings()`: built on the first term the head is asked about.
    pub fn russian_endings(&self) -> &AffixCounts {
        self.endings.get_or_init(|| AffixCounts::build(self.term("russian"), true))
    }

    /// `_russian_starts()`.
    pub fn russian_starts(&self) -> &AffixCounts {
        self.starts.get_or_init(|| AffixCounts::build(self.term("russian"), false))
    }

}

/// `bisect.bisect_right(CONTEXT_TERM_FREQUENCY_BUCKET_BOUNDS, count)`.
#[must_use]
pub fn bucket_of(count: u64) -> usize {
    CONTEXT_TERM_FREQUENCY_BUCKET_BOUNDS.partition_point(|&bound| bound.to::<u64>() <= count)
}

const BUCKET_NAMES: [&str; 6] = ["0", "1", "2", "3", "4", "5"];

/// The bucket of how often a plain word occurs in the text one table counts; `na` for anything else.
pub fn term_bucket(text: &str, alphabet: &str, tables: &TermTables) -> &'static str {
    let core = pystr::casefold_cow(pystr::strip_chars(text, TERM_EDGE_SIGNS));
    if core.is_empty() || !pystr::isalpha(&core) {
        return "na";
    }
    BUCKET_NAMES[bucket_of(tables.term(alphabet).count(&core))]
}

/// `softmax`: the sum of the exponentials is Python's `sum`.
#[must_use]
pub fn softmax(scores: &[f64]) -> [f64; ACTION_COUNT] {
    let maximum = ks_text::max_first(scores.iter().copied()).expect("four scores");
    let mut values = [0.0_f64; ACTION_COUNT];
    for (slot, &value) in values.iter_mut().zip(scores) {
        *slot = (value - maximum).exp();
    }
    let total = py_sum(values.iter().copied());
    for slot in &mut values {
        *slot /= total;
    }
    values
}

/// The index of the first greatest probability: `max(range(4), key=probabilities.__getitem__)`.
#[must_use]
pub fn first_greatest(probabilities: &[f64; ACTION_COUNT]) -> usize {
    let mut best = 0;
    for index in 1..ACTION_COUNT {
        if probabilities[index] > probabilities[best] {
            best = index;
        }
    }
    best
}

#[derive(Clone)]
pub struct ContextModel {
    pub weights: WeightTable,
    pub version: String,
    pub conversion_threshold: f64,
    pub feature_version: i64,
    /// Whether the single-letter head has weights here: its class is the one place a verdict on a letter is the
    /// model's own opinion (`context_policy`).
    pub answers_letters: bool,
    /// Whether the variable head has weights here: a letter after a word of Cyrillic letters is its class.
    pub answers_variables: bool,
    /// Whether the letters-and-digits head has weights here: a token of letters and digits in both readings is its class.
    pub answers_alnum: bool,
    /// Whether the resume head has weights here: a short word right after Latin text, asked again once its next word is
    /// planned for conversion, is its class, and the engine takes such a word along in the middle of a line on its
    /// verdict (`engine.take_along`).
    pub answers_resume: bool,
    /// Whether the Cyrillic-letter head has weights here: a Latin letter whose Cyrillic reading is a Russian word of one
    /// letter, after Russian text, is its class.
    pub answers_cyrletter: bool,
    /// Whether the digit-dot head has weights here: digits with one `ю` or more between them typed in the Russian layout
    /// (`2ю`, `1ю5ю3`) are its class.
    pub answers_digit_dot: bool,
    pub tables: std::sync::Arc<TermTables>,
    /// Answers in place of the weights: a replay asks the model's questions of a recorded run.
    pub answer: Option<PredictAnswer>,
}

/// What stands in for `predict` when the answers come from elsewhere.
pub type PredictAnswer = std::sync::Arc<dyn Fn(&ContextEvidence) -> ContextPrediction + Send + Sync>;

impl ContextModel {
    pub fn new(weights: WeightTable, version: &str, conversion_threshold: f64, tables: std::sync::Arc<TermTables>) -> Self {
        let answers = |prefix: &str| weights.has_prefix(prefix);
        let flags = (
            answers(LETTER_FEATURE_PREFIX),
            answers(VARIABLE_FEATURE_PREFIX),
            answers(ALNUM_FEATURE_PREFIX),
            answers(RESUME_FEATURE_PREFIX),
            answers(CYRLETTER_FEATURE_PREFIX),
            answers(DIGIT_DOT_FEATURE_PREFIX),
        );
        ContextModel {
            weights,
            version: version.to_string(),
            conversion_threshold,
            feature_version: CONTEXT_ACTION_FEATURE_VERSION.to::<i64>(),
            answers_letters: flags.0,
            answers_variables: flags.1,
            answers_alnum: flags.2,
            answers_resume: flags.3,
            answers_cyrletter: flags.4,
            answers_digit_dot: flags.5,
            tables,
            answer: None,
        }
    }

    /// `ContextModel.load(path)`: `models_dir` holds the artifact and the count tables.
    pub fn load(models_dir: &Path) -> Result<ContextModel, LoadError> {
        Self::load_artifact(&models_dir.join(ARTIFACT_FILE), models_dir)
    }

    pub fn load_artifact(path: &Path, models_dir: &Path) -> Result<ContextModel, LoadError> {
        let spec = WeightSpec {
            max_entries: MAX_CONTEXT_ACTION_MODEL_FEATURES,
            max_name_characters: MAX_CONTEXT_FEATURE_NAME_CHARACTERS,
            name_required: false,
            max_magnitude: Some(MAX_CONTEXT_WEIGHT_MAGNITUDE.to::<f64>()),
            entry_error: "invalid context feature",
            weight_error: "invalid context weight",
            table_error: "invalid context weights",
        };
        let (loaded_artifact, loaded_tables) = std::thread::scope(|scope| {
            let tables_handle = scope.spawn(|| TermTables::load(models_dir));
            let artifact_result = load_artifact(path, MAX_CONTEXT_ACTION_MODEL_BYTES, "context model is too large", &spec);
            let tables_result = tables_handle.join().expect("term tables loader thread did not panic");
            (artifact_result, tables_result)
        });
        let (artifact, length) = loaded_artifact?;
        let artifact = artifact.ok_or_else(|| LoadError::value("context model must be an object"))?;
        let payload = &artifact.payload;
        // An action model (schema 3) is written one feature to a line and may be larger; every other schema keeps its limit.
        let feature_version = integer(payload.get("feature_version"));
        if length > MAX_CONTEXT_MODEL_BYTES.to::<u64>() && feature_version != Some(CONTEXT_ACTION_FEATURE_VERSION.to::<i64>()) {
            return Err(LoadError::value("context model is too large"));
        }
        let actions_match = payload.get("actions").and_then(Value::as_array).is_some_and(|actions| {
            actions.len() == ACTIONS.len() && actions.iter().zip(ACTIONS).all(|(found, wanted)| found.as_str() == Some(wanted.as_str()))
        });
        // Schema 2 is the frozen baseline the sealed tests compare a candidate with; no such model is shipped.
        if !matches!(feature_version, Some(version) if version == CONTEXT_ACTION_FEATURE_VERSION.to::<i64>() || version == BASELINE_FEATURE_VERSION) || !actions_match {
            return Err(LoadError::value("incompatible context model"));
        }
        let feature_version = feature_version.expect("checked above");
        // The model is not whole without the table of how often each reading occurs. It is read here, before the keyboard
        // hook starts, and not on the first word typed.
        let tables = loaded_tables?;
        let weights = artifact.weights.ok_or_else(|| LoadError::value(spec.table_error))?;
        // Up to six feature spaces, each with its own budget in the recipe (MAX_CONTEXT_ACTION_MODEL_FEATURES).
        if weights.entries == 0 || weights.entries > spec.max_entries {
            return Err(LoadError::value(spec.table_error));
        }
        if feature_version == BASELINE_FEATURE_VERSION && weights.entries > crate::constants::MAX_CONTEXT_MODEL_FEATURES {
            return Err(LoadError::value(spec.table_error));
        }
        if let Some(message) = weights.refusal {
            return Err(LoadError::value(message));
        }
        if payload.get("weights_sha256").and_then(Value::as_str) != Some(weights.digest.as_str()) {
            return Err(LoadError::value("context model checksum mismatch"));
        }
        let version = payload.get("version").and_then(Value::as_str);
        let version = match version {
            Some(version) if version.starts_with(if feature_version == BASELINE_FEATURE_VERSION { "context-v1-" } else { "context-v3-" }) && pystr::len(version) <= MAX_CONTEXT_MODEL_VERSION_CHARACTERS => version,
            _ => return Err(LoadError::value("invalid context version")),
        };
        let threshold = match payload.get("conversion_threshold") {
            Some(Value::Number(number)) => number.as_f64(),
            _ => None,
        };
        let threshold = match threshold {
            Some(threshold) if (MIN_CONTEXT_CONVERSION_THRESHOLD..=1.0).contains(&threshold) => threshold,
            _ => return Err(LoadError::value("unsafe context threshold")),
        };
        let table = weights.table;
        if table.has_prefix(SHORT_FEATURE_PREFIX) || table.has_prefix(COMMON_FEATURE_PREFIX) {
            // The short-token and common-reading heads ask their table about many a short word typed after text: it is
            // read here, before the keyboard hook starts, as the term table is.
            tables.short()?;
        }
        if table.has_prefix(UPPER_FEATURE_PREFIX) {
            // The upper-case head asks its table about every token in capitals: read before the hook starts too.
            tables.capitals()?;
        }
        let mut model = ContextModel::new(table, version, threshold, std::sync::Arc::new(tables));
        model.feature_version = feature_version;
        Ok(model)
    }

    /// `ContextModel.try_load()`: the model and its version, or nothing and why.
    #[must_use]
    pub fn try_load(models_dir: &Path) -> (Option<ContextModel>, String) {
        match Self::load(models_dir) {
            Ok(model) => {
                let version = model.version.clone();
                (Some(model), version)
            }
            Err(error) => (None, error.to_string()),
        }
    }

    /// Use the same language-support gate during calibration and inference.
    #[must_use]
    pub fn supports_features(&self, features: &FeatureMap) -> bool {
        if self.feature_version == BASELINE_FEATURE_VERSION {
            return features.keys().any(|name| (name.starts_with("pair:") || name.starts_with("before:word:") || name.starts_with("after:word:") || name.starts_with("app:")) && self.weights.get(name).is_some());
        }
        let text = ACTION_FEATURE_CHARACTER_TEXT_FIELD_INDEX;
        // The kept-neighbour question names its letters under its own prefix, and the single-letter head once more under
        // its own: the kept-neighbour frames hold no word of one letter, so only the head knows the letters of `b` before
        // a kept `redis`. In the digit-dot head's class a reading with no letter has none to know: `2.`, the other
        // reading of `2ю`, left the head's every conversion a suggestion (candidate v81 e5). Elsewhere a reading with no
        // letter stays unsupported: let through, `,` and `.` typed as meant became `б` and `ю` (candidate v81 e6).
        let signs_only = features.keys().any(|name| name.starts_with(DIGIT_DOT_FEATURE_PREFIX));
        ["source", "target"].iter().all(|label| {
            let mut lettered = features.keys().filter(|name| {
                let bare = name.strip_prefix(LETTER_FEATURE_PREFIX).unwrap_or(name);
                let bare = bare.strip_prefix(KEPT_FEATURE_PREFIX).unwrap_or(bare);
                bare.strip_prefix(label).is_some_and(|rest| rest.starts_with(":char:"))
                    && bare.splitn(text + 1, ':').nth(text).is_some_and(|gram| gram.chars().any(ucd::isalpha))
            });
            if signs_only {
                // `(signs_only and not names) or any(name in weights)`: no name at all, or one the weights hold.
                let first = lettered.next();
                first.is_none() || std::iter::once(first).flatten().chain(lettered).any(|name| self.weights.get(name).is_some())
            } else {
                lettered.any(|name| self.weights.get(name).is_some())
            }
        })
    }


    fn unsupported(&self) -> ContextPrediction {
        ContextPrediction { action: ContextAction::Suggest, probability: 0.0, probabilities: [0.0, 0.0, 0.0, 1.0], model_version: self.version.clone(), supported: false }
    }

    /// The frozen baseline of the sealed tests answers on features of its own, with no check beyond its threshold.
    fn predict_baseline(&self, item: &ContextEvidence) -> ContextPrediction {
        let features = crate::context_action_features::extract_baseline_features(item);
        let mut scores = [0.0_f64; ACTION_COUNT];
        for (name, &value) in &features {
            if let Some(weights) = self.weights.get(name) {
                for (index, &weight) in weights.iter().enumerate() {
                    scores[index] += weight * value;
                }
            }
        }
        let probabilities = softmax(&scores);
        let selected = first_greatest(&probabilities);
        let mut action = ACTIONS[selected];
        if action == ContextAction::Convert && probabilities[selected] < self.conversion_threshold {
            action = ContextAction::Suggest;
        }
        ContextPrediction { action, probability: probabilities[selected], probabilities, model_version: self.version.clone(), supported: self.supports_features(&features) }
    }

    #[must_use]
    pub fn predict(&self, item: &ContextEvidence) -> ContextPrediction {
        if let Some(answer) = &self.answer {
            return answer(item);
        }
        if self.feature_version == BASELINE_FEATURE_VERSION {
            return self.predict_baseline(item);
        }
        let text_field = ACTION_FEATURE_CHARACTER_TEXT_FIELD_INDEX;
        let Ok((scores, supported)) = extract_action_features_with(item, &self.tables, |features| {
            let mut scores = [0.0_f64; ACTION_COUNT];
            let mut signs_only = false;
            let mut saw_lettered = [false; 2];
            let mut has_weight = [false; 2];
            for (name, value) in features.iter() {
                if name.starts_with(DIGIT_DOT_FEATURE_PREFIX) {
                    signs_only = true;
                }
                let found = self.weights.get(name);
                if let Some(weights) = found {
                    for (index, &weight) in weights.iter().enumerate() {
                        scores[index] += weight * value;
                    }
                }
                let bare = name.strip_prefix(LETTER_FEATURE_PREFIX).unwrap_or(name);
                let bare = bare.strip_prefix(KEPT_FEATURE_PREFIX).unwrap_or(bare);
                let side = if bare.starts_with("source:char:") {
                    Some(0usize)
                } else if bare.starts_with("target:char:") {
                    Some(1usize)
                } else {
                    None
                };
                if let Some(side) = side
                    && (!saw_lettered[side] || !has_weight[side])
                    && bare.splitn(text_field + 1, ':').nth(text_field).is_some_and(|gram| gram.chars().any(ucd::isalpha))
                {
                    saw_lettered[side] = true;
                    if found.is_some() {
                        has_weight[side] = true;
                    }
                }
            }
            let supported = (0..2).all(|side| has_weight[side] || (signs_only && !saw_lettered[side]));
            (scores, supported)
        }) else {
            return self.unsupported();
        };
        self.finish_prediction(&scores, supported)
    }

    /// The answer of the scores; scores that are no numbers are no answer.
    #[must_use]
    pub fn prediction_of(&self, scores: &[f64; ACTION_COUNT], features: &FeatureMap) -> ContextPrediction {
        self.finish_prediction(scores, self.supports_features(features))
    }

    fn finish_prediction(&self, scores: &[f64; ACTION_COUNT], supported: bool) -> ContextPrediction {
        if !scores.iter().all(|score| score.is_finite()) {
            return self.unsupported();
        }
        let probabilities = softmax(scores);
        let selected = first_greatest(&probabilities);
        let mut action = ACTIONS[selected];
        if action == ContextAction::Convert && probabilities[selected] < self.conversion_threshold {
            action = ContextAction::Suggest;
        }
        if action == ContextAction::Keep && probabilities[1] >= CONTEXT_DOUBTFUL_KEEP_PROBABILITY {
            // A keep the model is unsure of, as sure as not of the other layout, is a suggestion too: nothing is
            // converted, and at a space the engine waits for the next word and asks again with it, the question the
            // model is trained on (the kept-neighbour question). `зк` after `принимай ` was kept at p=0.51 against 0.49
            // for `pr` and stayed; asked beside `и` the same model converts it at p=1.00.
            action = ContextAction::Suggest;
        }
        if !supported && matches!(action, ContextAction::Keep | ContextAction::Convert) {
            action = ContextAction::Suggest;
        }
        ContextPrediction { action, probability: probabilities[selected], probabilities, model_version: self.version.clone(), supported }
    }
}

fn integer(value: Option<&Value>) -> Option<i64> {
    match value {
        Some(Value::Number(number)) => number.as_i64(),
        _ => None,
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn prediction_of_and_supports_features_cover_all_paths() {
        let models_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/models");
        let tables = std::sync::Arc::new(TermTables::load(&models_dir).unwrap());
        let weights = WeightTable::from_entries([
            ("pair:a", [1.0, 0.0, 0.0, 0.0]),
            ("before:word:b", [1.0, 0.0, 0.0, 0.0]),
            ("after:word:c", [1.0, 0.0, 0.0, 0.0]),
            ("app:x", [1.0, 0.0, 0.0, 0.0]),
            ("source:char:0:1:a", [1.0, 0.0, 0.0, 0.0]),
            ("target:char:1:1:b", [1.0, 0.0, 0.0, 0.0]),
        ]);
        // v1 baseline support check.
        let mut v1 = ContextModel::new(weights.clone(), "context-v1-000000000000", 0.9, tables.clone());
        v1.feature_version = BASELINE_FEATURE_VERSION;
        for name in ["pair:a", "before:word:b", "after:word:c", "app:x"] {
            let mut f1 = FeatureMap::new();
            f1.insert(name.to_owned(), 1.0);
            assert!(v1.supports_features(&f1), "{name}");
        }
        assert!(!v1.supports_features(&FeatureMap::new()));
        // v3 regular & digit-dot signs_only support checks + NaN score handling.
        let v3 = ContextModel::new(weights, "context-v3-000000000000", 0.9, tables);
        let mut f3 = FeatureMap::new();
        f3.insert("source:char:0:1:a".to_owned(), 1.0);
        f3.insert("target:char:1:1:b".to_owned(), 1.0);
        assert!(v3.supports_features(&f3));
        assert!(v3.prediction_of(&[1.0, 0.0, 0.0, 0.0], &f3).supported);
        assert!(!v3.prediction_of(&[f64::NAN, 0.0, 0.0, 0.0], &f3).supported);
        let mut f_dd = FeatureMap::new();
        f_dd.insert(format!("{DIGIT_DOT_FEATURE_PREFIX}bias"), 1.0);
        f_dd.insert("source:char:0:1:a".to_owned(), 1.0);
        assert!(v3.supports_features(&f_dd));
        f_dd.insert("target:char:1:1:z".to_owned(), 1.0);
        assert!(!v3.supports_features(&f_dd));
        let (missing, _) = ContextModel::try_load(Path::new("/nonexistent-ks-context-models"));
        assert!(missing.is_none());
        // Direct `predict()` covering `DIGIT_DOT_FEATURE_PREFIX` (`signs_only`) path in arena loop.
        let mut dd_ev = ContextEvidence::new("2ю", "2.", 1, FieldContext::new("app", "1"));
        dd_ev.trigger = "space".to_owned();
        let _ = v3.predict(&dd_ev);
        // `one_typo_from_word` covering deletion, transposition, substitution, insertion, prefix-prune, and guards.
        let freqs = WordTable::from_pairs([("abcdefg", 100), ("planet", 100), ("world", 100)]);
        let lm = LanguageModel::new("en_US", freqs, "test", WordTable::default(), LanguageModel::disabled_speller());
        assert!(one_typo_from_word("planetz", &lm)); // deletion
        assert!(one_typo_from_word("palnet", &lm)); // transposition
        assert!(one_typo_from_word("plxnet", &lm)); // substitution
        assert!(one_typo_from_word("plane", &lm)); // trailing insertion (at end, len >= 5)
        assert!(one_typo_from_word("lanet", &lm)); // leading insertion (len >= 5)
        assert!(!one_typo_from_word("plzzz", &lm)); // prefix-prune break in loop 1
        assert!(!one_typo_from_word("abcdz", &lm)); // loop 2 trailing `split == word.len()` prune break
        assert!(!one_typo_from_word("abcde", &lm)); // loop 2 trailing `split == word.len()` continues (prefix of abcdefg)
        assert!(!one_typo_from_word("planet", &lm)); // already known
        assert!(!one_typo_from_word("pla'n", &lm)); // non-alpha kept by normalize
        assert!(!one_typo_from_word("Planet!", &lm)); // normalized differs from casefold
        assert!(!one_typo_from_word("hi", &lm)); // below CONTEXT_TYPO_MIN_CHARACTERS
    }
}
