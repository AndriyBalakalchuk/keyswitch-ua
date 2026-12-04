//! Cyclic keyboard-layout conversion for selected text across `us` (EN), `ua` (UA), and `ru` (RU).

use std::collections::HashSet;
use std::sync::OnceLock;

use ks_text::layouts::{RU_KEYS, UA_KEYS, US_KEYS, base_map};
use ks_text::pystr;
use ks_text::ucd;

pub const US_LAYOUT: &str = "us";
pub const UA_LAYOUT: &str = "ua";
pub const RU_LAYOUT: &str = "ru";

/// Shifted signs and punctuation that differ across US, UA, and RU keyboards.
pub const US_SHIFTED_SIGNS: &str = "~{}|:\"<>/?@#$^&";
pub const UA_SHIFTED_SIGNS: &str = "₴ХЇ/ЖЄБЮ.,\"№;:?";
pub const RU_SHIFTED_SIGNS: &str = "ЁХЪ/ЖЭБЮ.,\"№;:?";

/// Letters unique to Ukrainian (not present in Russian).
const UA_ONLY_LETTERS: &str = "іІїЇєЄґҐ";
/// Letters unique to Russian (not present in Ukrainian).
const RU_ONLY_LETTERS: &str = "ыЫъЪэЭёЁ";

struct Table(Vec<(char, char)>);

impl Table {
    fn full_map(base: Vec<(char, char)>, source: &str, target: &str) -> Table {
        let mut mapping = base;
        assert_eq!(source.chars().count(), target.chars().count());
        for (from, to) in source.chars().zip(target.chars()) {
            mapping.retain(|(key, _)| *key != from);
            mapping.push((from, to));
        }
        mapping.sort_unstable();
        Table(mapping)
    }

    fn get(&self, c: char) -> Option<char> {
        self.0.binary_search_by_key(&c, |entry| entry.0).ok().map(|i| self.0[i].1)
    }

    fn translate(&self, text: &str) -> String {
        text.chars().map(|c| self.get(c).unwrap_or(c)).collect()
    }
}

struct Tables {
    us_to_ua: Table,
    ua_to_us: Table,
    us_to_ru: Table,
    ru_to_us: Table,
    ua_to_ru: Table,
    ru_to_ua: Table,
    latin_letters: HashSet<char>,
    cyrillic_letters: HashSet<char>,
    ua_only: HashSet<char>,
    ru_only: HashSet<char>,
}

fn letters_of(keys: &str) -> HashSet<char> {
    let mut set = HashSet::new();
    for key in keys.chars() {
        if ucd::isalpha(key) {
            set.insert(key);
            set.extend(pystr::upper(&key.to_string()).chars());
        }
    }
    set
}

fn tables() -> &'static Tables {
    static TABLES: OnceLock<Tables> = OnceLock::new();
    TABLES.get_or_init(|| {
        let mut cyrillic_letters = letters_of(UA_KEYS);
        cyrillic_letters.extend(letters_of(RU_KEYS));
        cyrillic_letters.insert('ґ');
        cyrillic_letters.insert('Ґ');
        Tables {
            us_to_ua: Table::full_map(base_map("us", "ua").expect("us->ua"), US_SHIFTED_SIGNS, UA_SHIFTED_SIGNS),
            ua_to_us: Table::full_map(base_map("ua", "us").expect("ua->us"), UA_SHIFTED_SIGNS, US_SHIFTED_SIGNS),
            us_to_ru: Table::full_map(base_map("us", "ru").expect("us->ru"), US_SHIFTED_SIGNS, RU_SHIFTED_SIGNS),
            ru_to_us: Table::full_map(base_map("ru", "us").expect("ru->us"), RU_SHIFTED_SIGNS, US_SHIFTED_SIGNS),
            ua_to_ru: Table::full_map(base_map("ua", "ru").expect("ua->ru"), UA_SHIFTED_SIGNS, RU_SHIFTED_SIGNS),
            ru_to_ua: Table::full_map(base_map("ru", "ua").expect("ru->ua"), RU_SHIFTED_SIGNS, UA_SHIFTED_SIGNS),
            latin_letters: letters_of(US_KEYS),
            cyrillic_letters,
            ua_only: UA_ONLY_LETTERS.chars().collect(),
            ru_only: RU_ONLY_LETTERS.chars().collect(),
        }
    })
}

fn table_for(source: &str, target: &str) -> Option<&'static Table> {
    let t = tables();
    match (source, target) {
        (US_LAYOUT, UA_LAYOUT) => Some(&t.us_to_ua),
        (UA_LAYOUT, US_LAYOUT) => Some(&t.ua_to_us),
        (US_LAYOUT, RU_LAYOUT) => Some(&t.us_to_ru),
        (RU_LAYOUT, US_LAYOUT) => Some(&t.ru_to_us),
        (UA_LAYOUT, RU_LAYOUT) => Some(&t.ua_to_ru),
        (RU_LAYOUT, UA_LAYOUT) => Some(&t.ru_to_ua),
        _ => None,
    }
}

/// Result of converting selected text to the next layout in the installed cycle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutConversion {
    pub text: String,
    pub source: String,
    pub target: String,
}

fn detect_source_layout(text: &str, current_layout: &str, layouts: &[String]) -> String {
    let t = tables();
    let latin = text.chars().filter(|c| t.latin_letters.contains(c)).count();
    let cyrillic = text.chars().filter(|c| t.cyrillic_letters.contains(c)).count();
    let ua_only = text.chars().filter(|c| t.ua_only.contains(c)).count();
    let ru_only = text.chars().filter(|c| t.ru_only.contains(c)).count();

    let has = |code: &str| layouts.iter().any(|l| l == code);

    if latin > cyrillic && has(US_LAYOUT) {
        return US_LAYOUT.to_owned();
    }
    if cyrillic > latin {
        if ua_only > ru_only && has(UA_LAYOUT) {
            return UA_LAYOUT.to_owned();
        }
        if ru_only > ua_only && has(RU_LAYOUT) {
            return RU_LAYOUT.to_owned();
        }
        if (current_layout == UA_LAYOUT || current_layout == RU_LAYOUT) && has(current_layout) {
            return current_layout.to_owned();
        }
        if let Some(cyr) = layouts.iter().find(|l| l.as_str() == UA_LAYOUT || l.as_str() == RU_LAYOUT) {
            return cyr.clone();
        }
    }
    if has(current_layout) {
        return current_layout.to_owned();
    }
    layouts.first().cloned().unwrap_or_else(|| US_LAYOUT.to_owned())
}

/// Convert all characters of `text` to the next layout in `layouts` (`us`, `ua`, `ru`).
///
/// If an intermediate step produces identical text (for example `ua -> ru` on a word without
/// layout-specific letters like `"мама"`), advances to the next layout in the cycle that changes it.
#[must_use]
pub fn convert_layout_cyclic(text: &str, current_layout: &str, layouts: &[String]) -> Option<LayoutConversion> {
    if layouts.len() < 2 {
        return None;
    }
    let source = detect_source_layout(text, current_layout, layouts);
    let source_index = layouts.iter().position(|item| item == &source)?;
    let count = layouts.len();
    let mut fallback: Option<LayoutConversion> = None;

    for offset in 1..count {
        let target = &layouts[(source_index + offset) % count];
        let Some(table) = table_for(&source, target) else {
            continue;
        };
        let converted = table.translate(text);
        if converted != text {
            return Some(LayoutConversion { text: converted, source, target: target.clone() });
        }
        if fallback.is_none() {
            fallback = Some(LayoutConversion { text: converted, source: source.clone(), target: target.clone() });
        }
    }
    fallback
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    fn three() -> Vec<String> {
        vec!["us".to_owned(), "ua".to_owned(), "ru".to_owned()]
    }

    #[test]
    fn cycles_en_ua_ru_en_for_distinguishable_word() {
        let layouts = three();
        let step1 = convert_layout_cyclic("ghbdsn", "us", &layouts).unwrap();
        assert_eq!((step1.text.as_str(), step1.source.as_str(), step1.target.as_str()), ("привіт", "us", "ua"));

        let step2 = convert_layout_cyclic(&step1.text, &step1.target, &layouts).unwrap();
        assert_eq!((step2.text.as_str(), step2.source.as_str(), step2.target.as_str()), ("привыт", "ua", "ru"));

        let step3 = convert_layout_cyclic(&step2.text, &step2.target, &layouts).unwrap();
        assert_eq!((step3.text.as_str(), step3.source.as_str(), step3.target.as_str()), ("ghbdsn", "ru", "us"));
    }

    #[test]
    fn skips_noop_cyrillic_step_for_ambiguous_word() {
        let layouts = three();
        // "мама" has identical letters in UA and RU, so pressing again from UA goes directly to US ("vfvf").
        let step1 = convert_layout_cyclic("vfvf", "us", &layouts).unwrap();
        assert_eq!((step1.text.as_str(), step1.target.as_str()), ("мама", "ua"));

        let step2 = convert_layout_cyclic(&step1.text, &step1.target, &layouts).unwrap();
        assert_eq!((step2.text.as_str(), step2.target.as_str()), ("vfvf", "us"));
    }

    #[test]
    fn handles_punctuation_and_two_layouts() {
        let two = vec!["us".to_owned(), "ua".to_owned()];
        let conv = convert_layout_cyclic("Ghbdtn?", "us", &two).unwrap();
        assert_eq!((conv.text.as_str(), conv.target.as_str()), ("Привет,", "ua"));
        let back = convert_layout_cyclic(&conv.text, &conv.target, &two).unwrap();
        assert_eq!((back.text.as_str(), back.target.as_str()), ("Ghbdtn?", "us"));
    }
}
