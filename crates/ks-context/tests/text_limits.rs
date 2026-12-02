//! The tail and the boundary text enter the features only up to their limit, and a text past it says so.

use ks_backend::{FieldContext, FieldRole};
use ks_context::constants::ACTION_FEATURE_SHORT_TEXT_CHARACTERS;
use ks_context::context_action_features::extract_action_features;
use ks_context::context_model::{ContextEvidence, TermTables};
use std::path::PathBuf;

fn tables() -> TermTables {
    TermTables::load(&PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../resources/models"))).expect("the shipped tables")
}

fn names(tail: &str, boundary: &str, tables: &TermTables) -> Vec<String> {
    let mut field = FieldContext::new("firefox", "1");
    field.role = FieldRole::Text;
    let mut item = ContextEvidence::new("ghbdtn", "привет", 0, field);
    tail.clone_into(&mut item.literal_tail);
    boundary.clone_into(&mut item.boundary_text);
    extract_action_features(&item, tables).expect("features").keys().cloned().collect()
}

#[test]
fn a_text_past_its_limit_is_marked_and_cut() {
    let tables = tables();
    let fits = " ".repeat(ACTION_FEATURE_SHORT_TEXT_CHARACTERS);
    let past = " ".repeat(ACTION_FEATURE_SHORT_TEXT_CHARACTERS + 1);

    let at_limit = names(&fits, &fits, &tables);
    assert!(!at_limit.iter().any(|name| name.ends_with(":overflow")));
    assert!(at_limit.iter().any(|name| name == "boundary:length"));

    let over = names(&past, &past, &tables);
    assert!(over.iter().any(|name| name == "tail:overflow"));
    assert!(over.iter().any(|name| name == "boundary:overflow"));
    assert!(over.iter().any(|name| name == "boundary:length"));

    let only_boundary = names("", &past, &tables);
    assert!(only_boundary.iter().any(|name| name == "boundary:overflow"));
    assert!(!only_boundary.iter().any(|name| name == "tail:overflow"));
}
