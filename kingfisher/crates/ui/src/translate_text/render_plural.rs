//! Plural selection and `{count}` substitution.

use super::{Language, format_integer, translate_with};

/// Translates the singular or plural key for a count and fills `{count}`.
///
/// The singular is for exactly one, in French also for none.
pub fn translate_plural(
    language: Language,
    one_key: &'static str,
    other_key: &'static str,
    count: u64,
) -> String {
    let single = count == 1 || (count == 0 && language == Language::French);
    let key = if single { one_key } else { other_key };
    let capped = count.min(i64::MAX as u64) as i64;
    let number = format_integer(language, capped);
    translate_with(language, key, &[("count", &number)])
}
