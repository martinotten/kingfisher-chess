//! Translations for every visible text.
//!
//! Keys are stable ids. The English and German catalogues live in JSON files embedded
//! at compile time. Views call the [`tr!`], [`tr_args!`] and [`tr_plural!`] macros so
//! the key scanner test can prove that every used key exists in both languages and
//! that no catalogue entry is unused.

mod read_catalog;
mod render_date;
mod render_number;
mod render_plural;

pub use render_date::{DateError, DateParts, format_date};
pub use render_number::{format_integer, format_number};
pub use render_plural::translate_plural;

use gpui::{App, Global};

use read_catalog::lookup;

/// The languages with complete catalogues.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    /// English.
    #[default]
    English,
    /// German.
    German,
}

impl Global for Language {}

impl Language {
    /// The installed language, or English before one is installed.
    pub fn current(cx: &App) -> Self {
        cx.try_global::<Self>().copied().unwrap_or_default()
    }

    /// Installs the language globally.
    pub fn apply(self, cx: &mut App) {
        cx.set_global(self);
    }

    /// The short language code.
    pub fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::German => "de",
        }
    }
}

/// Translates a key, falling back to English and finally to the key itself.
pub fn translate(language: Language, key: &'static str) -> &'static str {
    lookup(language, key)
        .or_else(|| lookup(Language::English, key))
        .unwrap_or(key)
}

/// Translates a key and replaces `{name}` placeholders.
///
/// Unknown placeholders stay unchanged so a missing argument stays visible in tests.
pub fn translate_with(language: Language, key: &'static str, args: &[(&str, &str)]) -> String {
    let template = translate(language, key);
    fill_placeholders(template, args)
}

fn fill_placeholders(template: &str, args: &[(&str, &str)]) -> String {
    let mut text = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        text.push_str(rest.get(..start).unwrap_or_default());
        let after = rest.get(start + 1..).unwrap_or_default();
        let Some(end) = after.find('}') else {
            text.push_str(rest.get(start..).unwrap_or_default());
            return text;
        };
        let name = after.get(..end).unwrap_or_default();
        let replacement = args
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| *value);
        match replacement {
            Some(value) => text.push_str(value),
            None => {
                text.push('{');
                text.push_str(name);
                text.push('}');
            }
        }
        rest = after.get(end + 1..).unwrap_or_default();
    }
    text.push_str(rest);
    text
}

/// Translates a key with the language from the global setting.
macro_rules! tr {
    ($language:expr, $key:literal) => {
        $crate::translate_text::translate($language, $key)
    };
}

/// Translates a key with placeholder pairs, for example `"square" => square`.
macro_rules! tr_args {
    ($language:expr, $key:literal $(, $name:literal => $value:expr)* $(,)?) => {{
        let pairs: &[(&str, &str)] = &[$(
            ($name, ::std::convert::AsRef::<str>::as_ref(&$value))
        ),*];
        $crate::translate_text::translate_with($language, $key, pairs)
    }};
}

/// Translates a plural form with `{count}` filled in.
macro_rules! tr_plural {
    ($language:expr, $one:literal, $other:literal, $count:expr) => {
        $crate::translate_text::translate_plural($language, $one, $other, $count)
    };
}

pub(crate) use tr;
pub(crate) use tr_args;
pub(crate) use tr_plural;

#[cfg(test)]
mod tests;
