//! A change of the settings that reaches an engine already gone: the engine listens to the settings through a weak
//! reference, and a change sent to every listener of the moment still reaches its listener after the last holder of the
//! engine let go of it, before the engine's going takes the listener off. Such a change does nothing.
#![cfg(any(not(debug_assertions), coverage))]

use std::sync::{Arc, Mutex};

use ks_config::config::{ChangeCallback, SettingsStore};
use ks_config::constants::DETECTION_CONTEXT_READ_FIELD;
use ks_config::history::HistoryStore;
use ks_config::learning::LearningStore;
use ks_engine::engine::KeySwitchEngine;
use ks_replay::harness::{Backend, FakeClock, UnreadField, reference_tree};

#[test]
fn a_change_that_reaches_the_engine_after_it_is_gone_does_nothing() {
    let settings = Arc::new(SettingsStore::new(None));
    // A listener of the settings before the engine's: told of the change first, it lets go of the engine, whose listener
    // is told of the same change after it.
    let engine: Arc<Mutex<Option<KeySwitchEngine>>> = Arc::default();
    let holder = engine.clone();
    let dropping: ChangeCallback = Arc::new(move |_| drop(holder.lock().expect("not poisoned").take()));
    let _listening = settings.subscribe_changes(dropping);
    let resources = ks_lang::Resources::new(reference_tree().join("resources"));
    let clock = FakeClock::new();
    let built = KeySwitchEngine::new(
        settings.clone(),
        Arc::new(HistoryStore::new(None, 10)),
        Arc::new(Backend::new("app", 0, Vec::new())),
        Some(Arc::new(LearningStore::new(None, None).expect("rules in memory"))),
        "test",
        Some(Arc::new(UnreadField)),
        None,
        &resources,
        clock.read(),
    )
    .expect("the engine starts");
    *engine.lock().expect("not poisoned") = Some(built);
    // The value shipped is on: the change is turning it off.
    settings.write(DETECTION_CONTEXT_READ_FIELD, false, false).expect("in memory");
    assert!(engine.lock().expect("not poisoned").is_none(), "the engine is gone");
    // The engine took its listener with it: a later change reaches only the first listener.
    settings.write(DETECTION_CONTEXT_READ_FIELD, true, false).expect("in memory");
}
