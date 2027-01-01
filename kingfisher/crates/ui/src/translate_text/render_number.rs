//! Number formatting with the separators of each language.

use super::{Language, tr_args};

fn separators(language: Language) -> (char, char) {
    match language {
        Language::English => (',', '.'),
        Language::German | Language::Spanish => ('.', ','),
        // A narrow space that never breaks the line.
        Language::French => ('\u{202f}', ','),
    }
}

fn group_digits(digits: &str, thousands: char) -> String {
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.char_indices() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(thousands);
        }
        out.push(digit);
    }
    out
}

/// Formats an integer with the language's thousands separator.
pub fn format_integer(language: Language, value: i64) -> String {
    let (thousands, _) = separators(language);
    let digits = value.unsigned_abs().to_string();
    let grouped = group_digits(&digits, thousands);
    if value < 0 {
        format!("-{grouped}")
    } else {
        grouped
    }
}

/// Formats an identifier, year or rating without thousands separators.
pub fn format_plain_integer(value: i64) -> String {
    value.to_string()
}

/// Rounds a rating to a whole number without thousands separators.
pub fn format_plain_rating(value: f64) -> String {
    if value.is_finite() {
        format!("{value:.0}")
    } else {
        format!("{value}")
    }
}

/// Formats a number with a fixed number of decimal places.
///
/// Non-finite values keep their usual textual form.
pub fn format_number(language: Language, value: f64, decimals: usize) -> String {
    if !value.is_finite() {
        return format!("{value}");
    }
    let (thousands, decimal) = separators(language);
    let formatted = format!("{:.*}", decimals, value.abs());
    let sign = if value.is_sign_negative() { "-" } else { "" };
    let (integer, fraction) = formatted.split_once('.').unwrap_or((&formatted, ""));
    let grouped = group_digits(integer, thousands);
    if decimals == 0 {
        format!("{sign}{grouped}")
    } else {
        format!("{sign}{grouped}{decimal}{fraction}")
    }
}

/// Formats a whole percentage. The sign never moves to a line of its own.
pub fn format_percent(language: Language, percent: u32) -> String {
    let gap = if language == Language::English {
        ""
    } else {
        "\u{202f}"
    };
    format!("{percent}{gap}%")
}

/// Formats a file size in mebibytes, or kibibytes for small files.
pub fn format_bytes(language: Language, bytes: u64) -> String {
    let mib = bytes as f64 / (1024.0 * 1024.0);
    if mib >= 1.0 {
        tr_args!(
            language,
            "size.mib",
            "value" => format_number(language, mib, 1)
        )
    } else {
        let kib = (bytes as f64 / 1024.0).max(0.0);
        tr_args!(
            language,
            "size.kib",
            "value" => format_number(language, kib, 1)
        )
    }
}
