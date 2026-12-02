//! The tail and the boundary text enter the features only up to their limit, and a text past it says so.

use ks_backend::{FieldContext, FieldRole};
use ks_context::constants::ACTION_FEATURE_SHORT_TEXT_CHARACTERS;
use ks_context::context_action_features::extract_action_features;
use ks_context::context_model::{ContextEvidence, TermTables};
use std::collections::BTreeSet;
use std::path::PathBuf;

fn tables() -> TermTables {
    TermTables::load(&PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../resources/models"))).expect("the shipped tables")
}

fn names(tail: &str, boundary: &str, tables: &TermTables) -> BTreeSet<String> {
    let mut field = FieldContext::new("firefox", "1");
    field.role = FieldRole::Text;
    let mut item = ContextEvidence::new("ghbdtn", "привет", 0, field);
    tail.clone_into(&mut item.literal_tail);
    boundary.clone_into(&mut item.boundary_text);
    extract_action_features(&item, tables).expect("features").keys().cloned().collect()
}

/// The features that mark a text past its limit, in order.
fn overflows(names: &BTreeSet<String>) -> Vec<&str> {
    names.iter().map(String::as_str).filter(|name| name.ends_with(":overflow")).collect()
}

#[test]
fn a_text_past_its_limit_is_marked_and_cut() {
    let tables = tables();
    let fits = " ".repeat(ACTION_FEATURE_SHORT_TEXT_CHARACTERS);
    let past = " ".repeat(ACTION_FEATURE_SHORT_TEXT_CHARACTERS + 1);

    let at_limit = names(&fits, &fits, &tables);
    assert!(overflows(&at_limit).is_empty(), "{at_limit:?}");
    assert!(at_limit.contains("boundary:length"));

    let over = names(&past, &past, &tables);
    // Each mark alone and crossed with the start of the field.
    assert_eq!(overflows(&over), ["boundary:overflow", "start|boundary:overflow", "start|tail:overflow", "tail:overflow"]);
    assert!(over.contains("boundary:length"));

    let only_boundary = names("", &past, &tables);
    assert_eq!(overflows(&only_boundary), ["boundary:overflow", "start|boundary:overflow"]);
}
