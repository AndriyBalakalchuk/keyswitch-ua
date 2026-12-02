//! Batteries replayed side by side in one process, as the field gate replays them by default: each from a fork of its own,
//! so that a rule one battery teaches the engine does not reach the battery replayed after it on the same worker. Before
//! the forks, the gate's answer depended on how the batteries fell to its workers (`--jobs`).
#![cfg(any(not(debug_assertions), coverage))]

use ks_replay::harness::Bundle;
use ks_replay::runner::{ReplayReport, replay_batteries, replay_with_bundle};
use ks_text::JsonOptions;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const FIRST: &str = "2026-01-01 10:00:00,000";

/// `руддщ` (the keys of `hello`) typed in the Russian layout at `time`: `intended` is the layout it was meant in, `shown`
/// the one it stood in.
fn word(time: &str, intended: u8, shown: u8) -> String {
    format!(r#"{{"group": 1, "original": "руддщ", "other": "hello", "t": "{time}", "intended_group": {intended}, "shown_group": {shown}}}"#)
}

/// Two batteries in a folder of their own. The teacher: the engine converts `руддщ` to `hello`, the person erases it and
/// types `руддщ` again as first typed, which makes a keep rule of it. The victim: `руддщ` typed alone, meant as `hello`.
struct Batteries {
    folder: PathBuf,
    teacher: (String, PathBuf),
    victim: (String, PathBuf),
}

fn batteries(name: &str) -> Batteries {
    let folder = std::env::temp_dir().join(format!("ks-battery-forks-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    let write = |name: &str, lines: &[String]| {
        let path = folder.join(format!("{name}.jsonl"));
        std::fs::write(&path, lines.join("\n")).expect("a battery");
        (name.to_owned(), path)
    };
    let erase = r#"["bs", 0], ["bs", 0], ["bs", 0], ["bs", 0], ["bs", 0], ["bs", 0]"#;
    let teacher = write("teacher", &[
        format!(r#"{{"app": "notes", "v": "0.76.1", "items": [{}]}}"#, word(FIRST, 0, 0)),
        format!(r#"{{"app": "notes", "v": "0.76.1", "opening": {{"previous": {{"t": "{FIRST}"}}, "edits": [{erase}]}}, "items": [{}]}}"#, word("2026-01-01 10:00:05,000", 1, 1)),
    ]);
    // A shorter file than the teacher's: the gate replays the larger battery first, so with one worker the victim comes
    // after the teacher.
    let victim = write("victim", &[format!(r#"{{"app": "chat", "v": "0.76.1", "items": [{}]}}"#, word("2026-01-01 11:00:00,000", 0, 0))]);
    Batteries { folder, teacher, victim }
}

fn rows(report: &ReplayReport) -> String {
    ks_text::json::dumps(&report.rows, &JsonOptions::default())
}

fn shown(report: &ReplayReport) -> Vec<&str> {
    report.rows.iter().map(|row| row.shown.as_str()).collect()
}

#[test]
fn a_rule_one_battery_teaches_does_not_reach_the_next() {
    let files = batteries("library");
    let shared = Bundle::load(None);
    let alone = |battery: &Path| {
        let mut bundle = shared.fork();
        let report = replay_with_bundle(&mut bundle, battery, None);
        bundle.clean();
        report
    };
    let (teacher, victim) = (alone(&files.teacher.1), alone(&files.victim.1));
    assert_eq!(shown(&teacher), ["hello", "руддщ"], "typed again as first typed, the word stays");
    assert_eq!(shown(&victim), ["hello"]);
    // On one engine folder the victim types with the teacher's rule: what each battery has to be kept from.
    let mut one = shared.fork();
    let _ = replay_with_bundle(&mut one, &files.teacher.1, None);
    assert_eq!(shown(&replay_with_bundle(&mut one, &files.victim.1, None)), ["руддщ"], "the rule kept the word");
    one.clean();
    // A report of each battery and no other, each as the battery replayed alone gave it.
    let wanted = vec![("teacher".to_owned(), rows(&teacher)), ("victim".to_owned(), rows(&victim))];
    for jobs in [1, 2] {
        for order in [[files.teacher.clone(), files.victim.clone()], [files.victim.clone(), files.teacher.clone()]] {
            let together: Vec<(String, String)> = replay_batteries(&shared, &order, jobs).iter().map(|(name, report)| (name.clone(), rows(report))).collect();
            assert_eq!(together, wanted, "jobs {jobs}");
        }
    }
    assert!(replay_batteries(&shared, &[], 4).is_empty(), "no battery, no report");
    shared.clean();
    let _ = std::fs::remove_dir_all(&files.folder);
}

fn said(output: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))
}

/// The gate over both batteries against the reports of a process per battery, as the release side is shot: in this process
/// it answers word for word as with a process per battery, whatever `--jobs`.
#[test]
fn the_gate_in_one_process_answers_as_a_process_per_battery() {
    let files = batteries("gate");
    let released = files.folder.join("released");
    std::fs::create_dir_all(&released).expect("a folder");
    let replay = PathBuf::from(env!("CARGO_BIN_EXE_ks-replay"));
    for (name, battery) in [&files.teacher, &files.victim] {
        let status = Command::new(&replay).arg(battery).arg(released.join(format!("{name}.json"))).output().expect("it runs");
        assert!(status.status.success(), "{}", said(&status));
    }
    let manifest = files.folder.join("manifest.json");
    std::fs::write(&manifest, r#"{"batteries": {"teacher": "teacher.jsonl", "victim": "victim.jsonl"}, "verdicts": "verdicts.json"}"#).expect("a manifest");
    std::fs::write(files.folder.join("verdicts.json"), b"{}").expect("no verdicts");
    let gate = |extra: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_field-gate")).arg("--root").arg(&files.folder).arg("--released").arg(&released).arg("--manifest").arg(&manifest).args(extra).output().expect("it runs")
    };
    let same = "rows=3, excluded=0, released_right=3, candidate_right=3, fixed=0, broken=0";
    for jobs in ["1", "2", "3"] {
        let answer = gate(&["--jobs", jobs]);
        assert!(answer.status.success() && said(&answer).contains(same), "--jobs {jobs}: {}", said(&answer));
    }
    let by_process = gate(&["--jobs", "1", "--replay", replay.to_str().expect("a path in UTF-8")]);
    assert!(by_process.status.success() && said(&by_process).contains(same), "{}", said(&by_process));
    // With Hunspell, where the machine has it: the words are the same, and the gate builds its models with the speller.
    let spelling = gate(&["--jobs", "1", "--speller"]);
    if ks_replay::harness::spellers_ready(&ks_hunspell::hunspell_speller(ks_config::history::data_dir())).is_ok() {
        assert!(spelling.status.success() && said(&spelling).contains(same), "{}", said(&spelling));
    } else {
        assert!(said(&spelling).contains("--speller: no Hunspell speller"), "{}", said(&spelling));
    }
    let _ = std::fs::remove_dir_all(&files.folder);
}
