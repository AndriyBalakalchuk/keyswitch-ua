//! Keyboard-layout transformations across English (`us`), Ukrainian (`ua`) and Russian (`ru`).

use crate::ucd::isalpha;
use std::fmt;
use std::sync::OnceLock;

pub const US_KEYS: &str = "`qwertyuiop[]\\asdfghjkl;'zxcvbnm,.";
pub const UA_KEYS: &str = "'йцукенгшщзхї\\фівапролджєячсмитьбю";
pub const RU_KEYS: &str = "ёйцукенгшщзхъ\\фывапролджэячсмитьбю";

pub const SUPPORTED_LAYOUTS: [&str; 3] = ["us", "ua", "ru"];

/// Whether `code` is one of the supported layout codes (`us`, `ua`, `ru`).
#[must_use]
pub fn is_supported_layout(code: &str) -> bool {
    SUPPORTED_LAYOUTS.contains(&code)
}

/// Error returned when a layout conversion is requested for an unsupported layout code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutError(pub String);

impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for LayoutError {}

/// Single-character uppercase mapping; multi-char expansions stay as-is.
fn upper_char(c: char) -> char {
    let mut it = crate::pystr::upper(&c.to_string()).chars().collect::<Vec<_>>().into_iter();
    match (it.next(), it.next()) {
        (Some(u), None) => u,
        _ => c,
    }
}

/// Insertion-ordered associative list: updating an existing key keeps its position.
fn set(map: &mut Vec<(char, char)>, key: char, value: char) {
    match map.iter_mut().find(|(k, _)| *k == key) {
        Some(entry) => entry.1 = value,
        None => map.push((key, value)),
    }
}

fn case_aware_map(source: &str, target: &str) -> Vec<(char, char)> {
    let (source, target): (Vec<char>, Vec<char>) = (source.chars().collect(), target.chars().collect());
    assert_eq!(source.len(), target.len(), "layout key rows must have equal length");
    let mut mapping = Vec::new();
    for (&left, &right) in source.iter().zip(&target) {
        set(&mut mapping, left, right);
    }
    for (&left, &right) in source.iter().zip(&target) {
        if isalpha(left) && isalpha(right) {
            set(&mut mapping, upper_char(left), upper_char(right));
        }
    }
    mapping
}

fn with_extra(mut mapping: Vec<(char, char)>, extra: &[(char, char)]) -> Vec<(char, char)> {
    for &(key, value) in extra {
        set(&mut mapping, key, value);
    }
    mapping
}

struct Maps {
    us_to_ru: Vec<(char, char)>,
    ru_to_us: Vec<(char, char)>,
    us_to_ua: Vec<(char, char)>,
    ua_to_us: Vec<(char, char)>,
    ua_to_ru: Vec<(char, char)>,
    ru_to_ua: Vec<(char, char)>,
    us_to_ru_sorted: Vec<(char, char)>,
    ru_to_us_sorted: Vec<(char, char)>,
    us_to_ua_sorted: Vec<(char, char)>,
    ua_to_us_sorted: Vec<(char, char)>,
    ua_to_ru_sorted: Vec<(char, char)>,
    ru_to_ua_sorted: Vec<(char, char)>,
}

fn maps() -> &'static Maps {
    static MAPS: OnceLock<Maps> = OnceLock::new();
    MAPS.get_or_init(|| {
        let us_to_ru = case_aware_map(US_KEYS, RU_KEYS);
        let ru_to_us = case_aware_map(RU_KEYS, US_KEYS);
        let us_to_ua = case_aware_map(US_KEYS, UA_KEYS);
        // `ґ`/`Ґ` lives on the backslash key on Ukrainian Enhanced / macOS Ukrainian-PC layouts.
        let ua_to_us = with_extra(case_aware_map(UA_KEYS, US_KEYS), &[('ґ', '\\'), ('Ґ', '|')]);
        let ua_to_ru = with_extra(case_aware_map(UA_KEYS, RU_KEYS), &[('ґ', '\\'), ('Ґ', '/')]);
        let ru_to_ua = case_aware_map(RU_KEYS, UA_KEYS);
        let sorted = |m: &Vec<(char, char)>| {
            let mut s = m.clone();
            s.sort_unstable();
            s
        };
        Maps {
            us_to_ru_sorted: sorted(&us_to_ru),
            ru_to_us_sorted: sorted(&ru_to_us),
            us_to_ua_sorted: sorted(&us_to_ua),
            ua_to_us_sorted: sorted(&ua_to_us),
            ua_to_ru_sorted: sorted(&ua_to_ru),
            ru_to_ua_sorted: sorted(&ru_to_ua),
            us_to_ru,
            ru_to_us,
            us_to_ua,
            ua_to_us,
            ua_to_ru,
            ru_to_ua,
        }
    })
}

fn translate_with(text: &str, table: &[(char, char)]) -> String {
    text.chars()
        .map(|c| match table.binary_search_by_key(&c, |e| e.0) {
            Ok(i) => table[i].1,
            Err(_) => c,
        })
        .collect()
}

/// Base unshifted + uppercase mapping pairs for `source -> target`.
#[must_use]
pub fn base_map(source: &str, target: &str) -> Option<Vec<(char, char)>> {
    let m = maps();
    match (source, target) {
        ("us", "ru") => Some(m.us_to_ru.clone()),
        ("ru", "us") => Some(m.ru_to_us.clone()),
        ("us", "ua") => Some(m.us_to_ua.clone()),
        ("ua", "us") => Some(m.ua_to_us.clone()),
        ("ua", "ru") => Some(m.ua_to_ru.clone()),
        ("ru", "ua") => Some(m.ru_to_ua.clone()),
        _ => None,
    }
}

/// Translate `text` from `source` layout to `target` layout (`us`, `ua`, `ru`).
pub fn translate_layout(text: &str, source: &str, target: &str) -> Result<String, LayoutError> {
    if source == target {
        return Ok(text.to_string());
    }
    let m = maps();
    let table = match (source, target) {
        ("us", "ru") => &m.us_to_ru_sorted,
        ("ru", "us") => &m.ru_to_us_sorted,
        ("us", "ua") => &m.us_to_ua_sorted,
        ("ua", "us") => &m.ua_to_us_sorted,
        ("ua", "ru") => &m.ua_to_ru_sorted,
        ("ru", "ua") => &m.ru_to_ua_sorted,
        _ => return Err(LayoutError(format!("Unsupported layout conversion: {source} -> {target}"))),
    };
    Ok(translate_with(text, table))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutPair {
    pub first: String,
    pub second: String,
}

impl Default for LayoutPair {
    fn default() -> Self {
        LayoutPair { first: "us".into(), second: "ua".into() }
    }
}

impl LayoutPair {
    /// Pair of two distinct supported layouts (`us`, `ua`, `ru`).
    pub fn new(first: &str, second: &str) -> Result<Self, LayoutError> {
        if first == second || !is_supported_layout(first) || !is_supported_layout(second) {
            return Err(LayoutError("Supported layouts are distinct pairs of us, ua, ru".into()));
        }
        Ok(LayoutPair { first: first.into(), second: second.into() })
    }

    #[must_use]
    pub fn us_to_ru(&self) -> Vec<(char, char)> {
        maps().us_to_ru.clone()
    }

    #[must_use]
    pub fn ru_to_us(&self) -> Vec<(char, char)> {
        maps().ru_to_us.clone()
    }

    #[must_use]
    pub fn us_to_ua(&self) -> Vec<(char, char)> {
        maps().us_to_ua.clone()
    }

    #[must_use]
    pub fn ua_to_us(&self) -> Vec<(char, char)> {
        maps().ua_to_us.clone()
    }

    pub fn translate(&self, text: &str, source: &str, target: &str) -> Result<String, LayoutError> {
        translate_layout(text, source, target)
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn supports_us_ua_ru_pairs() {
        assert!(LayoutPair::new("us", "ua").is_ok());
        assert!(LayoutPair::new("ua", "us").is_ok());
        assert!(LayoutPair::new("us", "ru").is_ok());
        assert!(LayoutPair::new("ua", "ru").is_ok());
        for (first, second) in [("us", "de"), ("ua", "ua"), ("de", "ru")] {
            assert!(LayoutPair::new(first, second).is_err());
        }
    }

    #[test]
    fn translates_between_us_ua_and_ru() {
        assert_eq!(translate_layout("ghbdsn", "us", "ua").unwrap(), "привіт");
        assert_eq!(translate_layout("GHBDSN", "us", "ua").unwrap(), "ПРИВІТ");
        assert_eq!(translate_layout("привіт", "ua", "us").unwrap(), "ghbdsn");
        assert_eq!(translate_layout("ghbdtn", "us", "ru").unwrap(), "привет");
        assert_eq!(translate_layout("привіт", "ua", "ru").unwrap(), "привыт");
        assert_eq!(translate_layout("привыт", "ru", "ua").unwrap(), "привіт");
        assert_eq!(translate_layout("їєі", "ua", "us").unwrap(), "]'s");
        assert_eq!(translate_layout("ЇЄІ", "ua", "ru").unwrap(), "ЪЭЫ");
        assert_eq!(translate_layout("ґҐ", "ua", "us").unwrap(), "\\|");
        assert_eq!(translate_layout("abc", "us", "us").unwrap(), "abc");
        assert!(translate_layout("a", "us", "de").is_err());
    }

    #[test]
    fn upper_and_set_helpers_work() {
        assert_eq!(upper_char('і'), 'І');
        assert_eq!(upper_char('ї'), 'Ї');
        assert_eq!(upper_char('є'), 'Є');
        assert_eq!(upper_char('ß'), 'ß');
        let mut map = vec![('a', 'x')];
        set(&mut map, 'a', 'y');
        set(&mut map, 'b', 'z');
        assert_eq!(map, [('a', 'y'), ('b', 'z')]);
    }
}
