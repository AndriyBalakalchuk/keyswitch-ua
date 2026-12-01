//! The field replay gate: every stream of a battery typed through the engine over a model editor, every word written to
//! the report, and the report compared row by row with the reference the Python engine left.
//!
//!     ks-replay <battery.jsonl> <report.json> [--limit N] [--compare <reference.json>] [--speller]
//!
//! `--speller` spell-checks with the Hunspell dictionaries the installed program uses; without them the replay stops.
//! `FIELD_DEBUG=1` writes the engine's technical log to `<report>.log`, to be set beside the Python's at the first
//! difference. The clock is one and fake: the engine's and the observed text's alike, as `time.monotonic` is patched on the
//! module both read it from.
#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
#![forbid(unsafe_code)]
#![expect(clippy::disallowed_types, clippy::disallowed_methods, reason = "temporary: this crate still handles its JSON as untyped trees; step 3 of the strict-json plan types them and removes this")]

use ks_replay::harness::Bundle;
use ks_replay::runner::replay_with_bundle;
use ks_text::{Indent, JsonOptions};
use serde_json::Value;
use std::path::{Path, PathBuf};

fn replay(battery: &Path, report: &Path, limit: Option<usize>, speller: bool) {
    let debug_log = (std::env::var("FIELD_DEBUG").as_deref() == Ok("1")).then(|| PathBuf::from(format!("{}.log", report.display())));
    let mut bundle = if speller {
        // The speller the program starts with: Hunspell over the dictionary folders of its data folder and the system's.
        match Bundle::with_speller(debug_log.as_deref(), &ks_hunspell::hunspell_speller(ks_config::history::data_dir())) {
            Ok(bundle) => bundle,
            Err(error) => {
                eprintln!("ks-replay --speller: {error}");
                std::process::exit(2);
            }
        }
    } else {
        Bundle::load(debug_log.as_deref())
    };
    let document = replay_with_bundle(&mut bundle, battery, limit);
    bundle.clean();
    let options = JsonOptions { ensure_ascii: false, indent: Some(Indent::Spaces(1)), separators: None, sort_keys: false };
    std::fs::write(report, ks_text::json::dumps(&document, &options)).expect("the report is writable");
    println!("{}", ks_text::json::dumps(&document.counts, &JsonOptions { ensure_ascii: false, ..JsonOptions::default() }));
}

/// The differences of a report from the reference, row by row; the first few name their stream and word.
fn compare(report: &Path, reference: &Path) -> bool {
    let read = |path: &Path| -> Value { serde_json::from_slice(&std::fs::read(path).expect("a report to compare")).expect("a report holds JSON") };
    let (ours, theirs) = (read(report), read(reference));
    let empty = Vec::new();
    let rows = |document: &'_ Value, key: &str| -> usize { document[key].as_array().map_or(0, Vec::len) };
    let (our_rows, their_rows) = (ours["rows"].as_array().unwrap_or(&empty), theirs["rows"].as_array().unwrap_or(&empty));
    let differing: Vec<(&Value, &Value)> = our_rows.iter().zip(their_rows).filter(|(a, b)| a != b).collect();
    println!(
        "rows {} vs {}, differing {}; errors {} vs {} {}; counts {}; openings {}",
        our_rows.len(), their_rows.len(), differing.len(), rows(&ours, "errors"), rows(&theirs, "errors"),
        if ours["errors"] == theirs["errors"] { "equal" } else { "DIFFER" },
        if ours["counts"] == theirs["counts"] { "equal" } else { "DIFFER" },
        if ours["openings"] == theirs["openings"] { "equal" } else { "DIFFER" },
    );
    for (ours, theirs) in differing.iter().take(8) {
        println!("  stream {} index {}: ours {} | python {}", ours[0], ours[1], ours, theirs);
    }
    if ours["counts"] != theirs["counts"]
        && let (Some(a), Some(b)) = (ours["counts"].as_object(), theirs["counts"].as_object())
    {
        for key in a.keys().chain(b.keys().filter(|key| !a.contains_key(*key))) {
            if a.get(key) != b.get(key) {
                println!("  count {key}: ours {} | python {}", a.get(key).unwrap_or(&Value::Null), b.get(key).unwrap_or(&Value::Null));
            }
        }
    }
    differing.is_empty() && our_rows.len() == their_rows.len() && ours["errors"] == theirs["errors"]
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let option = |name: &str| arguments.iter().position(|argument| argument == name).and_then(|index| arguments.get(index + 1)).cloned();
    let (Some(battery), Some(report)) = (arguments.first(), arguments.get(1)) else {
        eprintln!("ks-replay <battery.jsonl> <report.json> [--limit N] [--compare <reference.json>] [--speller]");
        std::process::exit(2);
    };
    let speller = arguments.iter().any(|argument| argument == "--speller");
    replay(Path::new(battery), Path::new(report), option("--limit").and_then(|limit| limit.parse().ok()), speller);
    if let Some(reference) = option("--compare")
        && !compare(Path::new(report), Path::new(&reference))
    {
        std::process::exit(1);
    }
}
