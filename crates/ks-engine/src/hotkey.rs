//! Parsing, matching, and validation of custom hotkeys (e.g. `Pause`, `Ctrl+Alt+K`).

use ks_backend::KeyEvent;
use ks_text::pystr;

/// Validation issue for a user-supplied hotkey string.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotkeyProblem {
    Empty,
    UnknownKey,
    ModifierOnly,
    PlainLetterNeedsModifier,
}

/// Parsed keyboard shortcut (modifiers + primary key name).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub super_key: bool,
    /// Casefolded key name (e.g. `"pause"`, `"k"`, `"f9"`).
    pub key: String,
}

fn is_modifier_token(lower: &str) -> bool {
    matches!(
        lower,
        "ctrl" | "control" | "control_l" | "control_r"
            | "alt" | "option" | "alt_l" | "alt_r"
            | "shift" | "shift_l" | "shift_r"
            | "super" | "cmd" | "command" | "meta" | "win" | "super_l" | "super_r"
    )
}

fn is_special_standalone_key(lower: &str) -> bool {
    lower == "pause"
        || lower == "scroll_lock"
        || lower == "insert"
        || lower == "print"
        || (lower.starts_with('f') && lower.len() >= 2 && lower.get(1..).is_some_and(|rest| rest.chars().all(|c| c.is_ascii_digit())))
}

impl Hotkey {
    /// Parse a specification like `"Pause"` or `"Ctrl+Alt+K"`.
    pub fn parse(spec: &str) -> Result<Self, HotkeyProblem> {
        let trimmed = spec.trim();
        if trimmed.is_empty() {
            return Err(HotkeyProblem::Empty);
        }
        let mut ctrl = false;
        let mut alt = false;
        let mut shift = false;
        let mut super_key = false;
        let mut key: Option<String> = None;

        for raw_part in trimmed.split('+') {
            let part = raw_part.trim();
            if part.is_empty() {
                continue;
            }
            let lower = pystr::casefold(part);
            match lower.as_str() {
                "ctrl" | "control" => ctrl = true,
                "alt" | "option" => alt = true,
                "shift" => shift = true,
                "super" | "cmd" | "command" | "meta" | "win" => super_key = true,
                other => {
                    if is_modifier_token(other) {
                        return Err(HotkeyProblem::ModifierOnly);
                    }
                    if key.is_some() {
                        return Err(HotkeyProblem::UnknownKey);
                    }
                    key = Some(lower);
                }
            }
        }
        let Some(key) = key else {
            return Err(HotkeyProblem::ModifierOnly);
        };
        if !ctrl && !alt && !super_key && !is_special_standalone_key(&key) {
            return Err(HotkeyProblem::PlainLetterNeedsModifier);
        }
        Ok(Hotkey { ctrl, alt, shift, super_key, key })
    }

    /// Parse and validate that the key name exists on the active platform.
    pub fn validate(spec: &str, key_exists: &dyn Fn(&str) -> bool) -> Result<Self, HotkeyProblem> {
        let parsed = Self::parse(spec)?;
        if !key_exists(&parsed.key) {
            return Err(HotkeyProblem::UnknownKey);
        }
        Ok(parsed)
    }

    /// Whether a pressed [`KeyEvent`] matches this hotkey.
    #[must_use]
    pub fn matches(&self, event: &KeyEvent) -> bool {
        if !event.pressed {
            return false;
        }
        event.control() == self.ctrl
            && event.alt() == self.alt
            && event.shift() == self.shift
            && event.super_key() == self.super_key
            && pystr::casefold(&event.key_name) == self.key
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;
    use ks_backend::constants::{ALT_MASK, CONTROL_MASK};

    #[test]
    fn parses_and_matches_hotkeys() {
        let pause = Hotkey::parse("Pause").unwrap();
        assert_eq!(pause.key, "pause");
        assert!(!pause.ctrl && !pause.alt && !pause.shift);
        let pause_ev = KeyEvent { pressed: true, key_name: "Pause".to_owned(), ..KeyEvent::default() };
        assert!(pause.matches(&pause_ev));

        let combo = Hotkey::parse("Ctrl+Alt+K").unwrap();
        assert!(combo.ctrl && combo.alt && !combo.shift && combo.key == "k");
        let combo_ev = KeyEvent {
            pressed: true,
            key_name: "k".to_owned(),
            state: CONTROL_MASK | ALT_MASK,
            ..KeyEvent::default()
        };
        assert!(combo.matches(&combo_ev));
    }

    #[test]
    fn rejects_invalid_hotkeys() {
        assert_eq!(Hotkey::parse("").unwrap_err(), HotkeyProblem::Empty);
        assert_eq!(Hotkey::parse("Ctrl+Alt").unwrap_err(), HotkeyProblem::ModifierOnly);
        assert_eq!(Hotkey::parse("k").unwrap_err(), HotkeyProblem::PlainLetterNeedsModifier);
        assert_eq!(Hotkey::validate("Ctrl+Alt+NoKey", &|k| k == "k").unwrap_err(), HotkeyProblem::UnknownKey);
    }
}
