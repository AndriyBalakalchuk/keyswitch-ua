//! The model editor and the bundle of the replays asked directly in the places the batteries do not reach: a caret between
//! two letters or at the start, a window that answers slowly, and a prefix model that reads term lists.
use ks_backend::InputBackend as _;
use ks_context::flat_table::WeightTable;
use ks_context::prefix_model::PrefixModel;
use ks_context::VersionedPrefixModel;
use ks_replay::harness::{Backend, Bundle};
use std::sync::Arc;
use std::time::Duration;

fn editor(text: &str, caret: usize) -> Backend {
    let backend = Backend::new("app", 0, text.chars().collect());
    backend.set_caret(caret);
    backend
}

#[test]
fn a_caret_between_two_letters_gets_a_space_on_each_side() {
    let backend = editor("abcd", 2);
    assert!(backend.separate_around_caret(true));
    assert_eq!((backend.text().iter().collect::<String>().as_str(), backend.caret()), ("ab  cd", 3));
}

#[test]
fn a_caret_at_the_start_has_no_letter_before_it() {
    // Only a letter after the caret: one space goes in before it, and the caret stays at the start.
    let backend = editor("abc", 0);
    assert!(backend.separate_around_caret(true));
    assert_eq!((backend.text().iter().collect::<String>().as_str(), backend.caret()), (" abc", 0));
    // The text after the caret is not asked: nothing at the start of the text to separate.
    let unasked = editor("abc", 0);
    assert!(!unasked.separate_around_caret(false));
    assert_eq!(unasked.text().iter().collect::<String>(), "abc");
}

#[test]
fn a_caret_after_a_letter_and_before_a_space_gets_one_space_before_it() {
    let backend = editor("ab ", 2);
    assert!(backend.separate_around_caret(true));
    assert_eq!((backend.text().iter().collect::<String>().as_str(), backend.caret()), ("ab  ", 3));
    // At the end of the text there is nothing after the caret to read.
    let at_end = editor("ab", 2);
    assert!(at_end.separate_around_caret(true));
    assert_eq!((at_end.text().iter().collect::<String>().as_str(), at_end.caret()), ("ab ", 3));
}

#[test]
fn a_window_that_answers_slowly_still_answers_its_layout_and_its_application() {
    let backend = Backend::new("app", 1, Vec::new());
    assert_eq!(backend.current_group().ok(), Some(1), "no stall asked for: it answers at once");
    backend.set_stall(Duration::from_millis(2));
    assert_eq!(backend.current_group().ok(), Some(1));
    // The engine that hangs in the backend (`deferred.rs`) now hangs in the layout of the first window it takes, before
    // it asks for the application: the application's stall is asked here.
    assert_eq!(backend.active_application(), "app");
    backend.set_failing(true);
    assert!(backend.current_group().is_err());
}

/// A prefix model of schema four: it answers only beside the term lists, which `needs_terms` says.
fn schema_four() -> Arc<VersionedPrefixModel> {
    let model = PrefixModel { weights: WeightTable::from_entries(vec![("bias", [0.0, 5.43, 0.0, 0.0])]), version: "prefix-v4-000000000000".to_owned(), conversion_threshold: 0.99 };
    Arc::new(VersionedPrefixModel { model, feature_version: 4, thresholds: None, lexicon: None })
}

#[test]
fn a_prefix_model_of_schema_four_has_its_term_lists_built_once_and_shared_by_the_forks() {
    let mut bundle = Bundle::load(None);
    bundle.set_prefix_model(Some(schema_four()));
    // The lists were built by the setting, before any engine of the forks: every engine takes the same ones.
    let mut first = bundle.fork();
    let mut second = bundle.fork();
    let one = first.session("Editor", 0, Vec::new());
    let two = second.session("Editor", 0, Vec::new());
    let own = bundle.session("Editor", 0, Vec::new());
    let (a, b, c) = (one.core.prefix_terms().expect("lists"), two.core.prefix_terms().expect("lists"), own.core.prefix_terms().expect("lists"));
    assert!(Arc::ptr_eq(&a, &b) && Arc::ptr_eq(&a, &c));
    assert!(a.len()[0] > 1000);
    first.give_back(one);
    second.give_back(two);
    bundle.give_back(own);
    first.clean();
    second.clean();
    bundle.clean();
}
