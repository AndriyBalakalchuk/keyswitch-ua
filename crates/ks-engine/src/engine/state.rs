//! What resets or watches the engine's state: the timers of a held Enter and a manual correction, clearing the word,
//! the settings, the focus and the layout.

use super::logging::technical_event;
use super::*;
use ks_config::settings_diagnostics::setting_change;
use ks_config::pycompat::truthy;
use std::sync::atomic::Ordering;

impl EngineCore {
    pub fn complete_deferred_action(&mut self, deliver: bool, reason: &str) {
        let action = self.deferred_action.take();
        self.action_deadline = 0.0;
        self.actions_completed += 1;
        match self.backend.complete_action(deliver) {
            Ok(_) => {
                technical_event!(
                    self.shared, if deliver { "action_delivered" } else { "action_cancelled" },
                    "key_name": action.as_ref().map_or("unknown", |action| action.key_name.as_str()), "reason": reason,
                    "text_verified": false,
                );
                if deliver {
                    // The window has the Enter now, as it has one the hook let through (`handle_key`): what was typed
                    // before it says nothing of the token typed after it. Left set, a key the engine does not follow
                    // (F5) or a caret move before the Enter kept the first word of the next line as typed.
                    self.untracked_token = false;
                    self.caret_moved = false;
                } else {
                    self.shared.update(Update { last_action: Some("Enter/Tab не передан · проверьте текст и нажмите ещё раз".to_owned()), ..Update::default() });
                }
            }
            Err(error) => {
                technical_event!(self.shared, "action_failed", "reason": reason, "error": error.to_string(), "text_verified": false);
                self.shared.update(Update {
                    last_error: Some(error.to_string()),
                    last_action: Some("Ошибка Enter/Tab · проверьте приложение".to_owned()),
                    ..Update::default()
                });
            }
        }
    }

    /// The Enter or Tab kept back for a correction goes on to its window when that correction is refused before
    /// KeySwitch has typed anything: the field could not be read, never showed the word, or holds text that cannot be
    /// typed again.
    ///
    /// The text stands as the user typed it, and the key is theirs to press. Dropped, the Enter did nothing the user
    /// could see: the word stayed as typed, the message stayed unsent, and a second Enter sent it uncorrected, so the
    /// drop saved nothing and cost a keystroke (a review of the Windows hook, 11.11.2026). An Enter is still dropped
    /// when a correction failed after it began to type, when the hook lost keys, and when the window in front changed:
    /// there the text is not known to be what the user saw as they pressed it.
    pub fn action_goes_on(&mut self, reason: &str) {
        if self.deferred_action.is_some() {
            self.complete_deferred_action(true, reason);
        }
    }

    /// Enter waited for every key to come up. Decide what a key that never did means.
    ///
    /// A press whose release was lost holds the action hostage: the engine forgets such
    /// a press only after three seconds, while the action gives up after two, so an
    /// Enter waiting behind an unrelated stuck key was dropped a second before the
    /// engine would have freed it - and a dropped Enter is a keystroke that vanishes
    /// with nothing on screen to explain it. A key already held when the Enter arrived
    /// and still held at the deadline is not coming up; it is forgotten and the action
    /// goes through. The action's own key is never forgotten that way: a release nobody
    /// saw is a press nobody finished, and that case keeps the cautious answer.
    pub fn expire_deferred_action(&mut self) -> EngineResult<()> {
        let Some(action) = self.deferred_action.clone() else {
            return Ok(());
        };
        if self.monotonic() < self.action_deadline {
            return Ok(());
        }
        let now = self.monotonic();
        self.prune_stale_presses(now, now - (self.action_deadline - ACTION_TIMEOUT_SECONDS), Some(action.keycode));
        if !self.pressed.is_empty() || !self.modifier_keycodes.is_empty() {
            // Either the Enter itself was never seen to come up, or a key pressed after
            // it is still down. Both keep the cautious answer.
            self.clear_word(None, "action_release_timeout");
            return Ok(());
        }
        self.maybe_execute_pending(&action)
    }

    /// The keys that waited for letters a correction types again are queued now: the correction failed, the letters did
    /// not all come back in time, or the engine starts over after an error. Nothing happens when the letters came and
    /// the keys followed them. A letter still owed stands before those keys in the window whenever it comes.
    pub fn release_behind_late(&mut self, reason: &str) {
        self.behind_late_until = None;
        if let Some(owed) = self.shared.release_behind() {
            technical_event!(self.shared, "keys_behind_late_released", "reason": reason, "letters_owed": owed);
            self.late_letters_owed = owed;
            self.late_letters_owed_until = self.monotonic() + LATE_KEYS_OWED_SECONDS;
        }
    }

    pub fn expire_behind_late(&mut self) {
        let Some(until) = self.behind_late_until else {
            return;
        };
        if !self.shared.waits_behind() {
            self.behind_late_until = None;
        } else if self.monotonic() >= until {
            self.release_behind_late("timeout");
        }
    }

    /// Whether the key just pressed is a letter a correction typed again that came back too late (`release_behind_late`):
    /// the Enter that stood behind it has gone on, and the letter is of the line before that Enter.
    pub fn owed_late_letter(&mut self) -> bool {
        if self.late_letters_owed == 0 {
            return false;
        }
        if self.monotonic() >= self.late_letters_owed_until {
            self.late_letters_owed = 0;
            return false;
        }
        self.late_letters_owed -= 1;
        true
    }

    pub fn expire_manual_correction(&mut self) {
        if self.pending.as_ref().is_some_and(|pending| !pending.automatic)
            && self.manual_release_deadline > 0.0
            && self.monotonic() >= self.manual_release_deadline
        {
            technical_event!(
                self.shared, "manual_conversion_timeout", "reason": "key_release_not_observed",
                "pressed_keycodes": sorted_keycodes(&self.pressed),
                "modifier_keycodes": sorted_keycodes(&self.modifier_keycodes),
            );
            // A timeout is not proof that a physical key is up. Do not inject,
            // switch layout or turn this uncertain attempt into learning.
            self.clear_word(Some("Замена отменена: не получено отпускание клавиш · проверьте текст"), "manual_release_timeout");
        }
        self.expire_selection_command();
    }

    /// `expire_learning_prompt`, the fifth timer of the harness and the sixth of the live loop.
    pub fn expire_learning_prompt(&self, now: Option<f64>) -> bool {
        self.shared.expire_learning_prompt(now)
    }

    pub fn clear_word(&mut self, action: Option<&str>, reason: &str) {
        self.personal_word_settled(reason == "action_completed");
        self.context_policy.stream.clear();
        if let Some(waiting) = self.field_wait.take() {
            // A click, a caret move, Backspace or another window: the word may no longer stand where it was typed.
            technical_event!(
                self.shared, "field_wait_dropped", "mode": waiting.plan.mode,
                "reason": if reason.is_empty() { "word_cleared" } else { reason },
            );
        }
        // After a click, a caret move or another window nothing is known to
        // stand before the next key.
        self.last_key_character = String::new();
        self.mention_erased = false;
        self.position_unknown = true;
        self.insertion = None;
        self.cancel_context_wait(if reason.is_empty() { "word_cleared" } else { reason });
        if self.deferred_action.is_some() {
            self.complete_deferred_action(false, reason);
        }
        self.log_word_discarded(reason);
        self.log_pending_dropped(reason);
        self.shared.dismiss_learning_prompt(None, "word_cleared");
        if self.early_switch_origin.is_some() && !self.strokes.is_empty() {
            // The rewritten prefix stays on screen: record it so that the
            // history lists it and the undo hotkey can still revert it.
            let application = self.backend.active_application();
            self.finish_early_switch(self.strokes.clone(), None, &application, self.source_group, Vec::new());
            self.last_committed_stale = true;
        }
        self.early_switch_undone = false;
        if self.manual_layout_word {
            self.manual_layout_group = None;
            self.manual_layout_word = false;
        }
        self.strokes = Vec::new();
        self.symbol_strokes = Vec::new();
        // A shown "@" followed by the arrow keys, a click or Enter was the member
        // list at work: it stays on screen and is no longer tracked. The log
        // counts what came after it, a paste among the rest.
        if self.mention_shown.take().is_some() {
            technical_event!(self.shared, "mention_head_left", "reason": reason);
        }
        self.source_group = -1;
        self.early_switch_origin = None;
        self.early_switch_at = None;
        self.reset_pause_correction();
        self.pending = None;
        self.learning_prompt_after = None;
        self.manual_release_deadline = 0.0;
        self.last_committed_stale = true;
        // Last: finishing an early switch above remembers a correction, and with it a fresh start of what follows it. The
        // place of a correction erased into is left too: the next word is typed somewhere else, or after an Enter.
        self.forget_text_after_correction();
        self.typo_erased = None;
        self.layout_erased = None;
        self.shared.update(Update { current_word: Some(String::new()), last_action: action.map(str::to_owned), ..Update::default() });
    }

    pub fn settings_changed(&mut self, path: &str, value: &Value) {
        if matches!(path, "*" | "enabled" | "detection.context_aware" | "detection.context_policy" | "detection.context_read_field" | "exclusions.applications") {
            self.context_policy.stream.clear();
            self.cancel_context_wait("settings_changed");
            self.shared.set_sensitive_context_window(None);
            // The list of excluded programs may have changed: the next key says anew whether the one in front is on it.
            self.shared.set_front_excluded(false);
        }
        self.shared.refresh_hook_settings();
        if path == "*" {
            self.shared.dismiss_learning_prompt(None, "settings_reloaded");
            self.shared.update(Update { enabled: Some(self.flag("enabled", true)), ..Update::default() });
            self.manual_layout_group = None;
        } else if path == "enabled" {
            self.shared.update(Update { enabled: Some(truthy(value)), ..Update::default() });
        } else if path == "detection.respect_manual_layout" && !truthy(value) {
            self.manual_layout_group = None;
        } else if path == "detection.learning" && !truthy(value) {
            self.shared.dismiss_learning_prompt(None, "learning_disabled");
        }
        if self.shared.technical_logging()
            && let Some(change) = setting_change(&self.settings, path, value)
        {
            let mut payload = serde_json::Map::new();
            payload.insert("schema".into(), serde_json::json!(1));
            payload.insert("event".into(), serde_json::json!("setting_changed"));
            payload.extend(change.into_tree());
            self.shared.emit_technical(payload);
        }
        if path == "diagnostics.technical_logging" && truthy(value) {
            self.technical_session_event("technical_logging_enabled");
        }
    }

    /// The program in front, as every pressed key asks for it, with a word for the hook on whether the user excluded it:
    /// the hook leaves that program its Enter and Tab (`Shared::consumes_key`) and cannot ask for the program itself
    /// while the system waits for its answer. Another window in front or another list takes the word back until the
    /// next key (`focus_changed`, `settings_changed`).
    pub fn front_application(&self) -> String {
        let application = self.backend.active_application();
        self.shared.set_front_excluded(self.shared.application_listed(&application));
        application
    }

    /// Notice the user moving to another window.
    pub fn track_focus(&mut self) -> FocusChange {
        self.track_focus_for("window")
    }

    /// `track_focus` for a look of `source`: the layout of the window the engine has come to is logged as that look's.
    fn track_focus_for(&mut self, source: &str) -> FocusChange {
        let focus = self.shared.focused_window().filter(|focus| focus.window != 0);
        self.window_in_front = focus.as_ref().map_or(0, |focus| focus.window);
        let Some(focus) = focus else {
            return FocusChange { changed: false, ignore_layout: false };
        };
        if focus.own && !self.shared.test_field_focused() {
            return FocusChange { changed: false, ignore_layout: focus.isolated_layout };
        }
        let previous = self.shared.focus_window();
        self.shared.set_focus_window(focus.window);
        match previous {
            Some(previous) if previous != focus.window => {
                self.focus_changed(previous, focus.window);
                self.adopt_window_layout(source);
                FocusChange { changed: true, ignore_layout: false }
            }
            _ => {
                // The first window the engine notes after its start: the layout read at the start may be of KeySwitch's
                // own window. A layout picked before any window was noted (a replay's first move) is the user's.
                if previous.is_none() && std::mem::take(&mut self.start_layout_unconfirmed) {
                    self.adopt_window_layout(source);
                }
                FocusChange { changed: false, ignore_layout: false }
            }
        }
    }

    /// Take the layout of the window the engine has just come to as that window's own: Windows and macOS keep one per
    /// window. The look that tells of the move is often not the one that sees the layout (a click, a key of another
    /// program, a correction's own check; then the poll or the next key), and the layout seen later was booked as one
    /// the user picked by hand: the words typed next were left as typed. A layout picked after this protects as ever.
    fn adopt_window_layout(&mut self, source: &str) {
        if let Ok(group) = self.backend.current_group() {
            self.observe_group_after(i64::from(group), source, FocusChange { changed: true, ignore_layout: false });
        }
    }

    /// Whether the hook saw this key on its way to another window than the one `track_focus` has just found in front
    /// (`KeyEvent::window`). The engine takes a key some time after it was pressed: a moment later as a rule, and long
    /// after when it types a correction or reads a field meanwhile. A window that came to the front by itself in that
    /// time (no click, no key) made the key a letter of the word typed there: `п` typed in one window and `шы` in the
    /// next were the word `пшы`, and its correction erased a character more than the second window had (a walk of
    /// `tests/integrity.rs`, 13.11.2026). A key of a hook that names no window is of the window in front, as it was,
    /// and the backend is asked nothing more for it.
    #[must_use]
    pub fn typed_elsewhere(&self, event: &KeyEvent) -> bool {
        if event.window == 0 {
            return false;
        }
        let front = self.backend.key_window().unwrap_or(self.window_in_front);
        front != 0 && event.window != front
    }

    /// The unfinished word and the last committed one stay in the old window.
    fn focus_changed(&mut self, previous: i64, window: i64) {
        self.own_layout_ignored = false;
        self.forget_taps();
        self.shared.set_sensitive_context_window(None);
        self.shared.set_front_excluded(false);
        self.convert_press_at = 0.0;
        let dropped = self.strokes.len();
        self.clear_word(None, "focus_changed");
        self.untracked_token = false;
        self.contexts.clear();
        self.context_policy.stream.clear();
        self.manual_layout_group = None;
        self.last_committed_stale = true;
        // A key held while the window changed reports its release to the window that
        // took over, and often to nobody the hook can see. Such a press then sits in
        // the engine's books until the stale timer forgets it three seconds later -
        // long enough for a withheld Enter, which gives up after two, to be dropped
        // while waiting for a key that will never come up. The moment the focus moves
        // is when that press stops meaning anything, so it is forgotten here rather
        // than by a timer. A key that really is still down loses nothing: its release,
        // if it ever arrives, simply finds nothing to clear.
        let mut held: Vec<u32> = self.pressed.iter().chain(self.modifier_keycodes.iter()).copied().collect();
        held.sort_unstable();
        held.dedup();
        self.pressed.clear();
        self.modifier_keycodes.clear();
        self.pressed_since.clear();
        technical_event!(
            self.shared, "focus_changed",
            "previous_window": previous,
            "window": window,
            "dropped_word_length": dropped,
            "released_keycodes": held,
        );
    }

    pub fn observe_group(&mut self, group: i64, source: &str) {
        let focus = self.track_focus();
        self.observe_group_after(group, source, focus);
    }

    /// `observe_group` for a key whose move to another window was noticed already (`handle_key` notices it for every key
    /// it takes). `track_focus` tells of a move once, so a second look says the window did not change, and the layout
    /// that came with the new window was booked as a layout the user picked by hand: the first word typed there was
    /// then left as typed, on a system that keeps a layout per window.
    pub fn observe_group_after(&mut self, group: i64, source: &str, focus: FocusChange) {
        if !focus.ignore_layout {
            // Any look outside an own window ends the ignored episode, so the
            // next visit to the settings window is logged once again.
            self.own_layout_ignored = false;
        }
        let current_group = self.shared.current_group();
        if !self.in_models(group) || group == current_group {
            return;
        }
        if focus.ignore_layout {
            // Windows keeps a layout per window: the settings window or the
            // learning prompt of KeySwitch itself says nothing about the
            // layout the user types in, so it neither protects nor updates.
            // Its test field is typed in as any program is (set_test_field_focused).
            // Every poll repeats the observation; the log needs it once.
            if !self.own_layout_ignored {
                self.own_layout_ignored = true;
                technical_event!(
                    self.shared, "layout_change_ignored",
                    "source": source,
                    "reason": "own_window",
                    "previous_group": current_group,
                    "selected_group": group,
                );
            }
            return;
        }
        let engine_switch_ms = self.engine_switch_at.map(|switched_at| ms(self.monotonic() - switched_at));
        // Only a change *to* the layout the engine itself just selected is the
        // engine's own switch; the user switching away right after a wrong
        // correction is manual and must protect the retyped word.
        let initiated_by_engine = engine_switch_ms.is_some_and(|elapsed| elapsed.to::<f64>() <= ENGINE_SWITCH_GRACE_SECONDS * MILLISECONDS_PER_SECOND)
            && Some(group) == self.engine_switch_group;
        let respect = self.flag("detection.respect_manual_layout", true);
        // A layout that arrived together with another window is that window's
        // own layout (Windows keeps one per window), not a choice of the user.
        let protects = current_group >= 0 && respect && !initiated_by_engine && !focus.changed;
        technical_event!(
            self.shared, if protects { "manual_layout_observed" } else { "layout_change_observed" },
            "source": source,
            "previous_group": current_group,
            "selected_group": group,
            "application": self.backend.active_application(),
            "initiated_by_engine": initiated_by_engine,
            "focus_changed": focus.changed,
            "engine_switch_ms_ago": engine_switch_ms,
            "respect_manual_layout": respect,
            "protects_next_word": protects,
            "current_word_length": self.strokes.len(),
            "wait_id": self.context_waiting.as_ref().map(|waiting| waiting.diagnostic_id),
        );
        if focus.changed {
            // The manual pick belonged to the previous window.
            self.manual_layout_group = None;
        }
        if protects {
            self.manual_layout_group = Some(group);
            self.manual_layout_observed_at = Some(self.monotonic());
            source.clone_into(&mut self.manual_layout_source);
            self.manual_layout_word = false;
            self.shared.update(Update {
                current_group: Some(group),
                last_action: Some("Ручная смена раскладки · следующее слово без автокоррекции".to_owned()),
                ..Update::default()
            });
            return;
        }
        self.shared.update(Update { current_group: Some(group), ..Update::default() });
    }

    pub fn poll_current_group(&mut self) -> EngineResult<()> {
        let group = self.backend.current_group()?;
        let focus = self.track_focus_for("poll");
        if focus.changed {
            // The move this look noticed read the layout of the window it came to (`adopt_window_layout`) after the
            // layout above: a window that came between the two reads left above the old window's layout, which would
            // stand over the new window's own and make the next look see the user's pick.
            return Ok(());
        }
        self.observe_group_after(i64::from(group), "poll", focus);
        Ok(())
    }

    /// `update`, for a replay that sets the group as a test does.
    pub fn update(&self, update: Update) {
        self.shared.update(update);
    }

    /// Whether the input overflowed since the worker last looked.
    pub fn input_overflow(&self) -> bool {
        self.shared.input_overflow.load(Ordering::Relaxed)
    }
}
