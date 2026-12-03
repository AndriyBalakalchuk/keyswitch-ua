//! The tables of word starts are kept for the models asked about last, one for each layout group. A program of its own:
//! the tables are kept for the whole program, and no other test asks about models in it.

use std::sync::Arc;

use ks_lang::constants::LAYOUT_GROUP_COUNT;
use ks_lang::short_words::word_starts;
use ks_lang::{DisabledSpellChecker, LanguageModel, WordTable};

fn model(word: &str) -> LanguageModel {
    LanguageModel::new("en_US", WordTable::from_pairs([(word, 5), ("hello", 5)]), "words", WordTable::default(), Box::new(DisabledSpellChecker))
}

#[test]
fn a_model_past_the_kept_ones_pushes_out_the_table_asked_about_longest_ago() {
    let models: Vec<LanguageModel> = (0..=LAYOUT_GROUP_COUNT).map(|index| model(&format!("word{index}"))).collect();
    let first = word_starts(&models[0]);
    assert!(Arc::ptr_eq(&first, &word_starts(&models[0])), "a kept table is not counted again");
    assert_eq!(first.items(), vec![("he", 1), ("wo", 1)]);
    for later in &models[1..] {
        assert_eq!(word_starts(later).items(), first.items());
    }
    let again = word_starts(&models[0]);
    assert!(!Arc::ptr_eq(&first, &again), "the first table was pushed out by the last model and is counted anew");
    assert_eq!(again.items(), first.items());
}
