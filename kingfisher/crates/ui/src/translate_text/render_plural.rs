//! Plural selection and `{count}` substitution.

use super::{Language, format_integer, translate_with};

/// Translates the singular or plural key for a count and fills `{count}`.
///
/// English and German both use the singular only for exactly one.
pub fn translate_plural(
    language: Language,
    one_key: &'static str,
    other_key: &'static str,
    count: u64,
) -> String {
    let key = if count == 1 { one_key } else { other_key };
    let capped = count.min(i64::MAX as u64) as i64;
    let number = format_integer(language, capped);
    translate_with(language, key, &[("count", &number)])
}
