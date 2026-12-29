//! Number formatting for English and German.

use super::Language;

fn separators(language: Language) -> (char, char) {
    match language {
        Language::English => (',', '.'),
        Language::German => ('.', ','),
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
