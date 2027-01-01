use std::collections::BTreeSet;
use std::ops::Range;
use std::path::{Path, PathBuf};

use gpui::TestAppContext;

use super::*;
use crate::translate_text::read_catalog;

fn collect_rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rust_files(&path, out);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

fn split_arguments(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (index, ch) in text.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(text.get(start..index).unwrap_or_default());
                start = index + 1;
            }
            _ => {}
        }
    }
    if let Some(last) = text.get(start..) {
        parts.push(last);
    }
    parts
}

fn balanced_body(after: &str) -> Option<&str> {
    let mut depth = 1usize;
    let mut in_string = false;
    let mut escaped = false;
    for (index, ch) in after.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return after.get(..index);
                }
            }
            _ => {}
        }
    }
    None
}

fn string_literal(text: &str) -> Option<String> {
    let trimmed = text.trim();
    let inner = trimmed.strip_prefix('"')?.strip_suffix('"')?;
    if inner.contains('"') {
        return None;
    }
    Some(inner.to_owned())
}

/// The keys among the arguments at `places` of every call.
fn keys_in_call(pattern: &str, source: &str, places: Range<usize>) -> Vec<String> {
    let mut keys = Vec::new();
    for (index, _) in source.match_indices(pattern) {
        let after = source.get(index + pattern.len()..).unwrap_or_default();
        let Some(body) = balanced_body(after) else {
            continue;
        };
        let parts = split_arguments(body);
        for part in parts.iter().take(places.end).skip(places.start) {
            if let Some(key) = string_literal(part) {
                keys.push(key);
            }
        }
    }
    keys
}

fn broad_scan(source: &str) -> Vec<(String, String)> {
    let mut keys = Vec::new();
    for (macro_name, pattern, places) in [
        ("words!", "words!(", 0..1),
        ("tr!", "tr!(", 1..2),
        ("tr_args!", "tr_args!(", 1..2),
        ("tr_plural!", "tr_plural!(", 1..3),
    ] {
        for key in keys_in_call(pattern, source, places) {
            keys.push((macro_name.to_owned(), key));
        }
    }
    keys
}

const ALL: [Language; 4] = [
    Language::English,
    Language::German,
    Language::French,
    Language::Spanish,
];

#[test]
fn catalogues_contain_the_same_keys_and_placeholders() {
    let keys_of = |language| -> BTreeSet<&str> {
        let keys = read_catalog::keys(language).expect("catalogue parses");
        keys.into_iter().collect()
    };
    let english = keys_of(Language::English);
    for language in ALL {
        assert_eq!(english, keys_of(language), "keys of {language:?}");
        for key in &english {
            let text = translate(language, key);
            assert!(!text.is_empty(), "empty {language:?} text for {key}");
            assert_eq!(
                placeholders(translate(Language::English, key)),
                placeholders(text),
                "{language:?} placeholders differ for {key}"
            );
        }
    }
}

fn placeholders(text: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        let after = rest.get(start + 1..).unwrap_or_default();
        let Some(end) = after.find('}') else {
            break;
        };
        names.insert(after.get(..end).unwrap_or_default().to_owned());
        rest = after.get(end + 1..).unwrap_or_default();
    }
    names
}

#[test]
fn source_scan_finds_every_used_key_in_all_catalogues() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    collect_rust_files(&root, &mut files);
    let mut used = BTreeSet::new();
    for path in &files {
        if path.ends_with("translate_text/tests.rs") {
            continue;
        }
        let source = std::fs::read_to_string(path).expect("source is readable");
        for (macro_name, key) in broad_scan(&source) {
            assert!(
                key.contains('.') || !key.is_empty(),
                "{macro_name} with empty key in {}",
                path.display()
            );
            used.insert(key);
        }
    }
    for language in ALL {
        let entries: BTreeSet<String> = read_catalog::keys(language)
            .expect("catalogue parses")
            .into_iter()
            .map(str::to_owned)
            .collect();
        let missing: Vec<&String> = used.difference(&entries).collect();
        assert!(
            missing.is_empty(),
            "keys used without a {:?} translation: {missing:?}",
            language
        );
        let unused: Vec<&String> = entries.difference(&used).collect();
        assert!(
            unused.is_empty(),
            "catalogue entries not used in the ui sources: {unused:?}"
        );
    }
}

#[test]
fn source_scanner_ignores_text_without_a_complete_call() {
    let source = r#"let unused = "tr!(language, \"ignored.key\")"; "#;
    assert!(broad_scan(source).is_empty());
}

#[test]
fn source_scanner_reads_all_macro_forms() {
    let source = r#"
        tr!(lang, "one.key");
        tr_args!(lang, "two.key", "name" => value);
        tr_plural!(lang, "three.one", "three.other", count);
        words!("four.key");
    "#;
    let keys: Vec<String> = broad_scan(source).into_iter().map(|(_, key)| key).collect();
    assert_eq!(
        keys,
        vec!["four.key", "one.key", "two.key", "three.one", "three.other"]
    );
}

#[test]
fn translate_returns_the_language_text_and_falls_back() {
    assert_eq!(translate(Language::English, "common.dismiss"), "Dismiss");
    assert_eq!(translate(Language::German, "common.dismiss"), "Schließen");
    assert_eq!(translate(Language::German, "no.such.key"), "no.such.key");
}

#[test]
fn translate_with_replaces_known_placeholders_and_keeps_unknown_ones() {
    let filled = translate_with(
        Language::English,
        "no.such.key.{first}.{second}.{first}",
        &[("first", "A"), ("second", "B")],
    );
    assert_eq!(filled, "no.such.key.A.B.A");
    assert_eq!(
        translate_with(Language::English, "tail.{missing}", &[]),
        "tail.{missing}"
    );
    assert_eq!(
        translate_with(Language::English, "open.{name", &[("name", "x")]),
        "open.{name"
    );
    assert_eq!(
        translate_with(Language::English, "plain text", &[]),
        "plain text"
    );
}

#[test]
fn plural_forms_choose_one_or_other_and_format_the_count() {
    assert_eq!(
        translate_plural(
            Language::English,
            "result.{count}.one",
            "result.{count}.other",
            1
        ),
        "result.1.one"
    );
    assert_eq!(
        translate_plural(
            Language::English,
            "result.{count}.one",
            "result.{count}.other",
            1200
        ),
        "result.1,200.other"
    );
    assert_eq!(
        translate_plural(
            Language::German,
            "result.{count}.one",
            "result.{count}.other",
            0
        ),
        "result.0.other"
    );
    assert_eq!(
        translate_plural(
            Language::German,
            "result.{count}.one",
            "result.{count}.other",
            2500
        ),
        "result.2.500.other"
    );
}

#[test]
fn integers_use_language_specific_separators() {
    assert_eq!(format_integer(Language::English, 1_234_567), "1,234,567");
    assert_eq!(format_integer(Language::German, 1_234_567), "1.234.567");
    assert_eq!(format_integer(Language::English, -1_000), "-1,000");
    assert_eq!(format_integer(Language::German, -1_000), "-1.000");
    assert_eq!(format_integer(Language::English, 999), "999");
    assert_eq!(format_integer(Language::English, 0), "0");
}

#[test]
fn decimals_use_language_specific_separators() {
    assert_eq!(format_number(Language::English, 1234.5, 2), "1,234.50");
    assert_eq!(format_number(Language::German, 1234.5, 2), "1.234,50");
    assert_eq!(format_number(Language::English, -1234.5, 0), "-1,234");
    assert_eq!(format_number(Language::German, 0.25, 3), "0,250");
}

#[test]
fn non_finite_numbers_keep_their_textual_form() {
    assert_eq!(
        format_number(Language::English, f64::INFINITY, 2),
        format!("{}", f64::INFINITY)
    );
    assert_eq!(
        format_number(Language::German, f64::NAN, 2),
        format!("{}", f64::NAN)
    );
}

#[test]
fn dates_are_ordered_for_each_language() {
    let date = DateParts::new(2026, 12, 29).expect("valid date");
    assert_eq!(format_date(Language::English, date), "December 29, 2026");
    assert_eq!(format_date(Language::German, date), "29. Dezember 2026");
    for month in 1..=12u8 {
        let date = DateParts::new(2026, month, 1).expect("valid date");
        assert!(!format_date(Language::English, date).starts_with(", "));
        assert!(format_date(Language::German, date).starts_with("1. "));
    }
    let unknown = DateParts {
        year: 2026,
        month: 13,
        day: 1,
    };
    assert_eq!(format_date(Language::English, unknown), " 1, 2026");
}

#[test]
fn dates_are_validated() {
    assert_eq!(DateParts::new(2026, 0, 1), Err(DateError::InvalidMonth));
    assert_eq!(DateParts::new(2026, 13, 1), Err(DateError::InvalidMonth));
    assert_eq!(DateParts::new(2026, 1, 0), Err(DateError::InvalidDay));
    assert_eq!(DateParts::new(2026, 1, 32), Err(DateError::InvalidDay));
    assert_eq!(
        DateError::InvalidMonth.to_string(),
        "month must be between 1 and 12"
    );
    assert_eq!(
        DateError::InvalidDay.to_string(),
        "day must be between 1 and 31"
    );
}

#[test]
fn the_language_of_the_system_is_recognised() {
    for (locale, language) in [
        ("de_DE.UTF-8", Language::German),
        ("de-AT", Language::German),
        ("en_US.UTF-8", Language::English),
        ("fr_FR", Language::French),
        ("es-419", Language::Spanish),
        ("ES@euro", Language::Spanish),
        ("est_EE", Language::English),
        ("it_IT", Language::English),
        ("", Language::English),
    ] {
        assert_eq!(Language::detect_from_locale(locale), language, "{locale}");
    }
    assert_eq!(ALL.map(Language::code), ["en", "de", "fr", "es"]);
}

#[test]
fn french_and_spanish_write_numbers_their_own_way() {
    for (language, integer, half) in [
        (Language::French, "1\u{202f}234\u{202f}567", "0,5"),
        (Language::Spanish, "1.234.567", "0,5"),
    ] {
        assert_eq!(format_integer(language, 1_234_567), integer);
        assert_eq!(format_number(language, 0.5, 1), half);
    }
}

#[test]
fn french_and_spanish_write_dates_their_own_way() {
    for (language, day, shown) in [
        (Language::French, 1, "1er "),
        (Language::French, 2, "2 "),
        (Language::Spanish, 1, "1 de "),
    ] {
        let date = DateParts::new(2026, 8, day).expect("valid date");
        let month = translate(language, "date.month.8");
        let year = if language == Language::Spanish {
            "de 2026"
        } else {
            "2026"
        };
        assert_eq!(
            format_date(language, date),
            format!("{shown}{month} {year}")
        );
    }
}

#[test]
fn nothing_is_singular_in_french_only() {
    for (language, count, form) in [
        (Language::French, 0, "one"),
        (Language::French, 1, "one"),
        (Language::French, 2, "other"),
        (Language::Spanish, 0, "other"),
        (Language::Spanish, 1, "one"),
    ] {
        assert_eq!(translate_plural(language, "one", "other", count), form);
    }
}

#[test]
fn language_settings_serialise() {
    let json = serde_json::to_string(&Language::German).expect("serialises");
    assert_eq!(
        serde_json::from_str::<Language>(&json).expect("deserialises"),
        Language::German
    );
}

#[gpui::test]
fn language_global_defaults_to_english_and_can_be_replaced(cx: &mut TestAppContext) {
    cx.update(|cx| {
        assert_eq!(Language::current(cx), Language::English);
        Language::German.apply(cx);
        assert_eq!(Language::current(cx), Language::German);
    });
}

#[test]
fn plain_numbers_keep_ids_years_and_ratings_unseparated() {
    assert_eq!(format_plain_integer(697_529), "697529");
    assert_eq!(format_plain_integer(2024), "2024");
    assert_eq!(format_plain_rating(1613.4), "1613");
    assert_eq!(format_plain_rating(10_500.0), "10500");
    assert_eq!(format_plain_rating(f64::INFINITY), "inf");
}

#[test]
fn file_sizes_use_the_larger_unit_from_one_mebibyte_on() {
    let mebibyte = 1024 * 1024;
    for (language, bytes, text) in [
        (Language::English, 512, "0.5 KiB"),
        (Language::English, mebibyte - 1024, "1,023.0 KiB"),
        (Language::English, mebibyte, "1.0 MiB"),
        (Language::German, 5 * mebibyte / 2, "2,5 MiB"),
    ] {
        assert_eq!(format_bytes(language, bytes), text);
    }
}
