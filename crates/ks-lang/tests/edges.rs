//! What the language files and the decisions meet outside the shipped data.
#![expect(clippy::unwrap_used, reason = "a test stops on what it did not expect")]
#![expect(clippy::disallowed_types, clippy::disallowed_macros, clippy::disallowed_methods, reason = "temporary: these tests still build and read their JSON as untyped trees; step 7 of the strict-json plan types them and removes this")]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ks_lang::detector::{DecideOptions, LanguageDetector, LanguageScorer, ProtectedTokens};
use ks_lang::early_switch::{EarlySwitchPolicy, PrefixIndex, PrefixLexicon, PrefixScorer, early_switch_decision};
use ks_lang::language_model::WordScore;
use ks_lang::lexicon_supplement::supplement_words;
use ks_lang::ortho_model::{FEATURES, OrthoEvidence, OrthoModel};
use ks_lang::packed_grams::PackedGrams;
use ks_lang::short_words::trusted_short_word_decision;
use ks_lang::tables::WordTable;
use ks_lang::word_decision::opening_letter_decision;
use ks_lang::Resources;

fn folder(name: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let path = std::env::temp_dir().join(format!("ks-lang-edges-{name}-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn resources() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../resources"))
}

fn supplement_of(root: &Path, text: &str) -> Result<usize, String> {
    std::fs::write(root.join("lexicon-supplement-ru_RU.json"), text).unwrap();
    supplement_words(root, "ru_RU").map(|words| words.iter().count()).map_err(|error| error.message)
}

#[test]
fn a_supplement_holds_only_sorted_strings() {
    let root = folder("supplement");
    assert_eq!(supplement_of(&root, r#"{"schema_version": 1, "locale": "ru_RU", "words": ["абв", "абг"]}"#), Ok(2));
    for element in ["true", "1", "-1", "1.5", "null", "[1]", r#"{"a": 1}"#] {
        let text = format!(r#"{{"schema_version": 1, "locale": "ru_RU", "words": ["абв", {element}]}}"#);
        assert!(supplement_of(&root, &text).is_err(), "{element}");
    }
    assert!(supplement_of(&root, r#"{"schema_version": 1, "locale": "ru_RU", "words": ["абг", "абв"]}"#).is_err());
    let large = " ".repeat(8 * 1024 * 1024 + 1);
    assert!(supplement_of(&root, &large).is_err());
    // A byte that is no UTF-8 in a field nobody reads is the file's error too, before its JSON is judged.
    let path = root.join("lexicon-supplement-ru_RU.json");
    std::fs::write(&path, b"{\"schema_version\": 1, \"locale\": \"ru_RU\", \"words\": [], \"note\": \"\xff\"}").unwrap();
    assert_eq!(supplement_words(&root, "ru_RU").map(|words| words.len()).map_err(|error| error.name), Err("UnicodeDecodeError"));
    std::fs::write(&path, b"{\"schema_version\": 1, \"note\": \"\xff\", ").unwrap();
    assert_eq!(supplement_words(&root, "ru_RU").map(|words| words.len()).map_err(|error| error.name), Err("UnicodeDecodeError"));
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn an_orthotactic_file_past_its_limit_is_unavailable() {
    let root = folder("ortho");
    let path = root.join("ortho.json");
    std::fs::write(&path, " ".repeat(24 * 1024 * 1024 + 1)).unwrap();
    assert!(OrthoModel::try_load(&path, None).0.is_none());
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn what_is_read_once_is_kept_and_a_lexicon_that_is_gone_knows_nothing() {
    let shipped = Resources::new(resources());
    let model = shipped.engine_language_model("en_US").unwrap();
    for lexicon in [PrefixLexicon::Plain, PrefixLexicon::Held] {
        let first = shipped.prefix_index(&model, lexicon);
        let second = shipped.prefix_index(&model, lexicon);
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(PrefixLexicon::named(lexicon.name()), Some(lexicon));
    }
    assert_eq!(PrefixLexicon::named("every"), None);
    // Another model of the same lexicon file holds other words: its held index is its own, its plain one is shared.
    let other = shipped.language_model("en_US", ["zzyzxword"]);
    assert!(!Arc::ptr_eq(&shipped.prefix_index(&model, PrefixLexicon::Held), &shipped.prefix_index(&other, PrefixLexicon::Held)));
    assert!(Arc::ptr_eq(&shipped.prefix_index(&model, PrefixLexicon::Plain), &shipped.prefix_index(&other, PrefixLexicon::Plain)));
    assert_eq!(shipped.prefix_index(&other, PrefixLexicon::Held).len(), shipped.prefix_index(&other, PrefixLexicon::Plain).len() + 1);
    // A model of the emergency words alone was read from no folder: its plain lexicon is those words again.
    let emergency = ks_lang::LanguageModel::load("en_US", std::iter::empty::<&str>(), &[], ks_lang::LanguageModel::disabled_speller());
    assert!(emergency.lexicon_roots().is_empty());
    assert_eq!(shipped.prefix_index(&emergency, PrefixLexicon::Plain).len(), emergency.frequencies.len());
    let empty = folder("no-resources");
    let nothing = Resources::new(empty.clone());
    assert!(!(nothing.packaged_identifier())("htop"));
    std::fs::remove_dir_all(&empty).unwrap();
}

/// A language model that answers what the test tells it to.
struct Scripted(WordScore);

impl LanguageScorer for Scripted {
    fn score(&self, _word: &str) -> WordScore {
        self.0.clone()
    }
    fn context_score(&self, _previous: &str, _word: &str) -> f64 {
        0.0
    }
    fn best_single_deletion(&self, _word: &str) -> WordScore {
        self.0.clone()
    }
}

impl PrefixScorer for Scripted {
    fn score(&self, _word: &str) -> WordScore {
        self.0.clone()
    }
}

fn scored(known: bool, exact: bool, spell_known: bool, ngram_score: f64, value: f64) -> WordScore {
    WordScore { value, known, exact, spell_known, ngram_score, frequency: 1, gram_ratio: 0.5, invalid_ratio: 0.5, raw_ngram_score: ngram_score }
}

fn detector(source: WordScore, target: WordScore) -> LanguageDetector {
    let models: Vec<(i64, Arc<dyn LanguageScorer>)> = vec![(0, Arc::new(Scripted(source))), (1, Arc::new(Scripted(target)))];
    LanguageDetector::new(models, None, Arc::new(ProtectedTokens::default())).unwrap()
}

#[test]
fn a_rare_form_needs_context_to_convert() {
    let rare = detector(scored(false, false, false, -9.0, -9.0), scored(true, false, true, -99.0, 9.0));
    let decision = rare.decide("ghbdtn", &[(1, "привет".to_owned())], 0, &DecideOptions::default()).unwrap();
    assert!(!decision.should_convert);
    assert!(decision.reason.contains("редкая"), "{}", decision.reason);
    let with_context = rare.decide("ghbdtn", &[(1, "привет".to_owned())], 0, &DecideOptions { context_group: Some(1), ..DecideOptions::default() }).unwrap();
    assert!(with_context.reason.contains("морфологическим") || with_context.reason.contains("перевес"), "{}", with_context.reason);
}

#[test]
fn a_target_with_no_model_is_passed_over() {
    let plain = detector(scored(false, false, false, -9.0, -9.0), scored(true, true, false, 0.0, 9.0));
    assert!(trusted_short_word_decision(&plain, "d", &[(5, "в".to_owned())], 0, &[], &[], false, None).unwrap().is_none());
    assert!(opening_letter_decision(&plain, "d", &[(5, "в".to_owned())], 0, None, &[], &[], false, &[]).unwrap().is_none());
    assert!(opening_letter_decision(&plain, "d", &[(0, "в".to_owned())], 0, None, &[], &[], false, &[]).unwrap().is_none());
}

#[test]
fn an_early_switch_refuses_what_looks_like_an_abbreviation_or_a_word_of_the_source() {
    let frequencies = Arc::new(WordTable::from_pairs([("hello", 5), ("привет", 5)]));
    let index = PrefixIndex::new(["hello"], frequencies.clone());
    let other = PrefixIndex::new(["привет"], frequencies);
    let unknown = Scripted(scored(false, false, false, -9.0, -9.0));
    let known = Scripted(scored(true, true, false, 0.0, 9.0));
    let indexes: [(i64, &PrefixIndex); 2] = [(0, &index), (1, &other)];
    let decide = |source: &Scripted, original: &str, replacement: &str| {
        let scorers: [(i64, &dyn PrefixScorer); 2] = [(0, source), (1, &unknown)];
        early_switch_decision(&indexes, &scorers, original, &[(1, replacement)], 0, &EarlySwitchPolicy::default())
    };
    assert!(decide(&unknown, "ghbd", "ПрИв").reason.contains("сокращение"));
    assert!(decide(&known, "ghbd", "прив").reason.contains("словом исходного"));
}

#[test]
fn a_dictionary_with_no_words_adds_none_to_the_index() {
    let root = folder("empty-dictionary");
    let empty = root.join("empty.dic");
    std::fs::write(&empty, "0\n").unwrap();
    let index = PrefixIndex::from_lexicon(Arc::new(WordTable::default()), &format!("Hunspell: {}", empty.display()));
    assert_eq!(index.completions("a").completions, 0);
    std::fs::remove_dir_all(root).unwrap();
}

/// The shipped artifact with one thing changed, as a file.
fn ortho_with(root: &Path, change: impl FnOnce(&mut serde_json::Value)) -> (Option<OrthoModel>, String) {
    let mut artifact: serde_json::Value = serde_json::from_slice(&std::fs::read(resources().join("models/ortho_v1.json")).unwrap()).unwrap();
    change(&mut artifact);
    let path = root.join("ortho.json");
    std::fs::write(&path, serde_json::to_vec(&artifact).unwrap()).unwrap();
    OrthoModel::try_load(&path, None)
}

#[test]
fn an_orthotactic_artifact_carries_both_scripts_and_only_those() {
    let root = folder("ortho-scripts");
    let refused = |change: fn(&mut serde_json::Value)| ortho_with(&root, change).0.is_none();
    assert!(refused(|artifact| {
        artifact["models"].as_object_mut().unwrap().remove("en");
    }));
    assert!(refused(|artifact| {
        let en = artifact["models"]["en"].clone();
        artifact["models"]["de"] = en;
    }));
    assert!(refused(|artifact| {
        let en = artifact["models"]["en"].clone();
        artifact["source_models"] = serde_json::json!({"de": en});
    }));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_gated_feature_counts_only_for_a_reading_that_is_noise() {
    let root = folder("ortho-gated");
    let (model, status) = ortho_with(&root, |artifact| {
        artifact["schema_version"] = serde_json::json!(ks_lang::constants::ORTHO_PLAUSIBILITY_ARTIFACT_SCHEMA_VERSION);
        artifact["gated_features"] = serde_json::json!(["ident"]);
        artifact["target_centres"] = artifact["feature_centres"].clone();
        for script in ["en", "ru"] {
            for name in FEATURES {
                if artifact["features"][script].get(name).is_none() {
                    artifact["features"][script][name] = serde_json::json!(0);
                }
            }
        }
    });
    let model = model.unwrap_or_else(|| panic!("{status}"));
    let known = |_: &str, _: &str| false;
    for keys in ["ghbdtn", "hello", "the", "qqqqq", "zxcvb", "world", "привет"] {
        for source_script in ["en", "ru"] {
            let score = model.score(&OrthoEvidence { keys, shape: "lower", source_script }, Some(&known));
            assert!(score.total.is_finite());
        }
    }
    // A shape nobody knows reads as lower case.
    let plain = model.score(&OrthoEvidence { keys: "ghbdtn", shape: "lower", source_script: "en" }, Some(&known));
    let strange = model.score(&OrthoEvidence { keys: "ghbdtn", shape: "strange", source_script: "en" }, Some(&known));
    assert_eq!(plain, strange);
    std::fs::remove_dir_all(root).unwrap();
}

/// A table that gives every gram many times packs each of them once, with the value given last.
///
/// The tests reach the path of a repeated gram once, in a table of four names, while the loop around it runs hundreds
/// of millions of times in every test that loads a model, on many threads at once. The coverage report counts that path
/// as the difference of two counters of the loop, and counters are not raised atomically: one lost update in a run of
/// 12.11.2026 left the difference at nothing, and the gate failed on a line the tests had run. Here the path is taken
/// a hundred thousand times.
#[test]
fn a_gram_given_many_times_is_packed_once_with_its_last_value() {
    let letters: Vec<char> = ('a'..='z').chain('а'..='я').chain("-'0123456789".chars()).collect();
    let grams: Vec<String> = letters.iter().flat_map(|first| letters.iter().map(move |second| format!("{first}{second}"))).collect();
    let rounds = 24;
    let mut table: Vec<(&str, f64)> = Vec::with_capacity(grams.len() * rounds);
    for round in 0..rounds {
        table.extend(grams.iter().enumerate().map(|(index, gram)| (gram.as_str(), -f64::from(u32::try_from(index * rounds + round).unwrap()))));
    }
    assert!(table.len() > 100_000);
    let packed = PackedGrams::pack(&table).unwrap();
    assert_eq!(packed.len(), grams.len());
    for (index, gram) in grams.iter().enumerate() {
        assert_eq!(packed.get(gram), Some(-f64::from(u32::try_from(index * rounds + rounds - 1).unwrap())), "{gram}");
    }
}

/// The same for grams of the longest key, whose bytes leave no room for a place in many entries: the sort keeps the
/// places beside the keys, and a repeated gram, met there once in the tests of a run of 25.11.2026, is taken many times.
#[test]
fn a_long_gram_given_many_times_is_packed_once_with_its_last_value() {
    let letters: Vec<char> = ('a'..='z').collect();
    // More grams than the least table that is packed at all.
    let grams: Vec<String> = (0..5_000_usize).map(|number| (0..7).map(|place| letters[(number / 26_usize.pow(place)) % 26]).collect()).collect();
    assert!(grams.iter().all(|gram| gram.chars().count() == 7));
    let rounds = 24;
    let mut table: Vec<(&str, f64)> = Vec::with_capacity(grams.len() * rounds);
    for round in 0..rounds {
        table.extend(grams.iter().enumerate().map(|(index, gram)| (gram.as_str(), -f64::from(u32::try_from(index * rounds + round).unwrap()))));
    }
    // More entries than the eight bits a key of seven letters leaves for a place.
    assert!(table.len() >> 8 > 0);
    let packed = PackedGrams::pack(&table).unwrap();
    assert_eq!(packed.len(), grams.len());
    for (index, gram) in grams.iter().enumerate() {
        assert_eq!(packed.get(gram), Some(-f64::from(u32::try_from(index * rounds + rounds - 1).unwrap())), "{gram}");
    }
}
