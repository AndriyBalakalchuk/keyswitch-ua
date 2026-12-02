//! A sign and a space pressed together, the space before the sign's key comes up, after a word the engine corrects at the
//! sign: the correction is made once the keys are up, with the sign and the space where they were typed, and the undo
//! puts back the word as typed with them.
#![cfg(any(not(debug_assertions), coverage))]

use ks_backend::KeyEvent;
use ks_backend::constants::SHIFT_MASK;
use ks_replay::harness::{Bundle, PAUSE_KEYCODE, Session, key_for_group};

/// The key that types `character` in the Russian layout, pressed.
fn key(character: char) -> KeyEvent {
    let physical = key_for_group(1, character).expect("a key of the Russian layout");
    KeyEvent {
        pressed: true,
        keycode: physical.keycode,
        key_name: character.to_string(),
        character: character.to_string(),
        characters: physical.strings(),
        group: 1,
        state: if physical.shift { SHIFT_MASK } else { 0 },
        ..KeyEvent::default()
    }
}

fn type_text(session: &mut Session, text: &str) {
    for character in text.chars() {
        session.tap(key(character));
    }
}

/// One key event, typed into the window and given to the engine.
fn event(session: &mut Session, event: KeyEvent) {
    session.advance(0.03);
    session.backend.type_key(&event);
    session.handle(event);
}

/// `sign` pressed, then the space pressed before `sign` comes up, then both let go.
fn sign_and_space_together(session: &mut Session, sign: char) {
    let (sign, space) = (key(sign), key(' '));
    event(session, sign.clone());
    event(session, space.clone());
    event(session, KeyEvent { pressed: false, ..sign });
    event(session, KeyEvent { pressed: false, ..space });
}

fn shown(session: &Session) -> String {
    session.backend.text().iter().collect()
}

/// The undo hotkey, pressed and let go.
fn undo(session: &mut Session) {
    session.core.schedule_undo_hotkey(i64::from(PAUSE_KEYCODE));
    session.handle(KeyEvent { pressed: false, keycode: PAUSE_KEYCODE, key_name: "Pause".to_owned(), ..KeyEvent::default() });
    session.idle(1.0);
}

/// A typo correction (two letters swapped: the corrector undoes one slip, and on these words a letter left out or typed
/// twice is not corrected) and a fix of two capitals, each at a comma or a full stop pressed with the space.
#[test]
fn a_correction_at_a_sign_pressed_with_the_space_is_undone_to_the_keys_typed() {
    let mut bundle = Bundle::load(None);
    for (typed, sign, corrected) in [("привте", ',', "привет"), ("ПРивет", '.', "Привет"), ("наипши", ',', "напиши")] {
        let mut session = bundle.session("firefox", 1, Vec::new());
        session.core.settings.set("detection.correct_typos", true.into(), false).expect("in memory");
        type_text(&mut session, "он ");
        session.idle(1.0);
        type_text(&mut session, typed);
        sign_and_space_together(&mut session, sign);
        session.idle(1.0);
        assert_eq!(shown(&session), format!("он {corrected}{sign} "), "{typed}: corrected once the keys are up");
        undo(&mut session);
        assert_eq!(shown(&session), format!("он {typed}{sign} "), "{typed}: the undo puts back the letters, the sign and the space");
        // A word typed after the undo goes on after the space, as typed.
        type_text(&mut session, "да ");
        session.idle(1.0);
        assert_eq!(shown(&session), format!("он {typed}{sign} да "), "{typed}: typing goes on where it was");
        bundle.give_back(session);
    }
    bundle.clean();
}
