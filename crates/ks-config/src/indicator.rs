//! Layout indicator labels across English (`us`), Ukrainian (`ua`) and Russian (`ru`).

/// Short uppercase label for a layout code (`us` -> `EN`, `ua` -> `UA`, `ru` -> `RU`).
#[must_use]
pub fn layout_code_label(code: &str) -> &'static str {
    match code {
        "us" => "EN",
        "ua" => "UA",
        "ru" => "RU",
        _ => "KS",
    }
}

/// Short label for `group` using the active backend's `layout_codes`.
#[must_use]
pub fn layout_label_for(group: i64, layout_codes: &[String]) -> &'static str {
    usize::try_from(group)
        .ok()
        .and_then(|idx| layout_codes.get(idx))
        .map_or("KS", |code| layout_code_label(code))
}

/// Next group index in the cycle `0 -> 1 -> ... -> n-1 -> 0`.
#[must_use]
pub fn next_layout_group(group: i64, layout_count: usize) -> Option<i64> {
    if layout_count < 2 {
        return None;
    }
    let idx = usize::try_from(group).ok()?;
    if idx >= layout_count {
        return None;
    }
    i64::try_from((idx + 1) % layout_count).ok()
}

/// Icon base name for Linux StatusNotifierItem tray.
#[must_use]
pub fn layout_icon_name(enabled: bool, code: &str) -> &'static str {
    if !enabled {
        return "keyswitch-paused";
    }
    match code {
        "us" => "keyswitch-en",
        "ua" => "keyswitch-ua",
        "ru" => "keyswitch-ru",
        _ => "keyswitch",
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn cycles_across_three_layouts() {
        assert_eq!(next_layout_group(0, 3), Some(1));
        assert_eq!(next_layout_group(1, 3), Some(2));
        assert_eq!(next_layout_group(2, 3), Some(0));
        assert_eq!(next_layout_group(0, 2), Some(1));
        assert_eq!(next_layout_group(1, 2), Some(0));
        assert_eq!(next_layout_group(0, 1), None);
        assert_eq!(next_layout_group(-1, 3), None);
    }

    #[test]
    fn maps_layout_labels() {
        let codes = vec!["us".to_owned(), "ua".to_owned(), "ru".to_owned()];
        assert_eq!(layout_label_for(0, &codes), "EN");
        assert_eq!(layout_label_for(1, &codes), "UA");
        assert_eq!(layout_label_for(2, &codes), "RU");
        assert_eq!(layout_label_for(-1, &codes), "KS");
    }
}
