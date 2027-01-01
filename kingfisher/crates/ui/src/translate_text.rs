//! Translations for every visible text.
//!
//! Keys are stable ids. The catalogues of all languages live in JSON files embedded at
//! compile time. Views call the [`tr!`], [`tr_args!`], [`tr_plural!`] and [`words!`] macros so
//! the key scanner test can prove that every used key exists in every language and
//! that no catalogue entry is unused.

mod choose_language;
mod read_catalog;
mod render_date;
mod render_number;
mod render_plural;
mod render_shortcut;
mod render_words;

pub use choose_language::{LANGUAGE_KEY, LanguageSetting};
pub use render_date::{DateError, DateParts, format_date};
pub use render_number::{
    format_bytes, format_integer, format_number, format_percent, format_plain_integer,
    format_plain_rating,
};
pub use render_plural::translate_plural;
pub use render_shortcut::{shift_name, shortcut_modifier, shortcut_text};
pub use render_words::Words;

use gpui::{App, Global};
use serde::{Deserialize, Serialize};

use read_catalog::lookup;

/// The languages with complete catalogues.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    /// English.
    English,
    /// German.
    German,
    /// French.
    French,
    /// Spanish.
    Spanish,
}

impl Global for Language {}

impl Default for Language {
    fn default() -> Self {
        Self::detect_from_locale(&system_locale())
    }
}

/// The language the operating system speaks, empty when it does not tell.
///
/// The variables of a shell are not enough: programs started from the Finder or
/// the start menu do not get them.
fn system_locale() -> String {
    sys_locale::get_locale().unwrap_or_default()
}

impl Language {
    /// Detects the language from a locale such as `de_DE.UTF-8` or `de-DE`.
    pub fn detect_from_locale(locale: &str) -> Self {
        let code = locale.split(['-', '_', '.', '@']).next();
        match code.unwrap_or_default().to_ascii_lowercase().as_str() {
            "de" => Self::German,
            "fr" => Self::French,
            "es" => Self::Spanish,
            _ => Self::English,
        }
    }

    /// The installed language, or the system locale language before one is installed.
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
            Self::French => "fr",
            Self::Spanish => "es",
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

/// The translation of a key as [`Words`] that a view can keep.
macro_rules! words {
    ($key:literal) => {
        $crate::translate_text::Words::new(|language| {
            $crate::translate_text::translate(language, $key)
        })
    };
}

/// Translates a key with placeholder pairs, for example `"square" => square`.
macro_rules! tr_args {
    ($language:expr, $key:literal $(, $name:literal => $value:expr)* $(,)?) => {{
        let owned: ::std::vec::Vec<(&str, ::std::string::String)> = ::std::vec![$(
            ($name, ::std::convert::AsRef::<str>::as_ref(&$value).to_owned())
        ),*];
        let pairs: ::std::vec::Vec<(&str, &str)> = owned
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        $crate::translate_text::translate_with($language, $key, &pairs)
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
pub(crate) use words;

#[cfg(test)]
mod tests;
