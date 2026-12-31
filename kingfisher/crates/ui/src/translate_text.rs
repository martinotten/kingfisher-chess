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
mod render_shortcut;

pub use render_date::{DateError, DateParts, format_date};
pub use render_number::{format_integer, format_number};
pub use render_plural::translate_plural;
pub use render_shortcut::{shortcut_modifier, shortcut_text};

use gpui::{App, Global};
use kingfisher_app::remember_choice::{Choice, ChoiceStore, StoreError};
use serde::{Deserialize, Serialize};

use read_catalog::lookup;

/// Key of the stored language preference.
pub const LANGUAGE_KEY: &str = "translate_text.language";

/// The languages with complete catalogues.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    /// English.
    English,
    /// German.
    German,
}

impl Global for Language {}

/// The language choice stored by the settings page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LanguageSetting {
    /// Follow the operating system locale.
    #[default]
    System,
    /// English.
    English,
    /// German.
    German,
}

impl Global for LanguageSetting {}

impl LanguageSetting {
    /// All choices in display order.
    pub const ALL: [Self; 3] = [Self::System, Self::English, Self::German];

    /// Resolves the choice for a POSIX locale.
    pub fn language(self, locale: &str) -> Language {
        match self {
            Self::System => Language::detect_from_locale(locale),
            Self::English => Language::English,
            Self::German => Language::German,
        }
    }

    /// Stable identifier stored in settings.
    pub fn id(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::English => "en",
            Self::German => "de",
        }
    }

    /// Returns the choice for a stored identifier.
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|setting| setting.id() == id)
    }

    /// Reads the stored language preference.
    ///
    /// The flag reports whether an invalid stored value was replaced.
    pub fn load(store: &dyn ChoiceStore) -> (Self, bool) {
        Choice::new(LANGUAGE_KEY, |_: &Self| true).read(store)
    }

    /// Stores the language preference.
    ///
    /// # Errors
    ///
    /// Returns a [`StoreError`] when the store refuses the write.
    pub fn save(self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        Choice::new(LANGUAGE_KEY, |_: &Self| true).write(store, &self)
    }

    /// Whether the preference is present in `store`.
    pub fn is_stored(store: &dyn ChoiceStore) -> bool {
        store.read(LANGUAGE_KEY).is_some()
    }

    /// Installs both the preference and its resolved language globally.
    pub fn apply(self, cx: &mut App) {
        cx.set_global(self);
        self.language(&system_locale()).apply(cx);
    }

    /// The installed preference, or system detection before one is installed.
    pub fn current(cx: &App) -> Self {
        cx.try_global::<Self>().copied().unwrap_or_default()
    }
}

impl Default for Language {
    fn default() -> Self {
        Self::detect_from_locale(&system_locale())
    }
}

fn preferred_locale(values: impl IntoIterator<Item = String>) -> String {
    values
        .into_iter()
        .find(|value| !value.is_empty())
        .unwrap_or_default()
}

fn system_locale() -> String {
    preferred_locale(
        ["LC_ALL", "LC_MESSAGES", "LANG"].map(|key| std::env::var(key).unwrap_or_default()),
    )
}

impl Language {
    /// Detects the language from a POSIX locale such as `de_DE.UTF-8`.
    pub fn detect_from_locale(locale: &str) -> Self {
        if locale.to_ascii_lowercase().starts_with("de") {
            Self::German
        } else {
            Self::English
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

impl LanguageSetting {
    fn visible_id(self) -> &'static str {
        self.id()
    }
}

/// Builds the Language rows owned by the translation module.
pub fn settings_section(cx: &App) -> crate::describe_settings::Section {
    use crate::describe_settings::{Choice as OptionChoice, Control, Row, Section};

    let language = Language::current(cx);
    let selected = LanguageSetting::current(cx).visible_id().to_owned();
    let options = vec![
        OptionChoice::new("system", tr!(language, "settings.language.system")),
        OptionChoice::new("en", tr!(language, "settings.language.english")),
        OptionChoice::new("de", tr!(language, "settings.language.german")),
    ];
    Section::new(
        "appearance",
        tr!(language, "settings.section.appearance"),
        tr!(language, "settings.section.appearance.description"),
    )
    .words(&[
        "language", "english", "german", "deutsch", "englisch", "sprache", "locale",
    ])
    .row(
        Row::new(
            "language",
            tr!(language, "settings.language"),
            tr!(language, "settings.language.description"),
            Control::Choices {
                options,
                selected: Some(selected),
                action: "language.set",
            },
        )
        .words(&["language", "english", "german", "deutsch", "englisch", "sprache"]),
    )
}

#[cfg(test)]
mod tests;


#[cfg(test)]
mod language_setting_tests {
    use kingfisher_app::remember_choice::MemoryStore;

    use super::*;

    #[test]
    fn language_setting_resolves_explicit_and_system_choices() {
        assert_eq!(LanguageSetting::System.language("de_DE.UTF-8"), Language::German);
        assert_eq!(LanguageSetting::System.language("en_US.UTF-8"), Language::English);
        assert_eq!(LanguageSetting::English.language("de_DE.UTF-8"), Language::English);
        assert_eq!(LanguageSetting::German.language("en_US.UTF-8"), Language::German);
        assert_eq!(
            LanguageSetting::ALL.map(LanguageSetting::id),
            ["system", "en", "de"]
        );
        for choice in LanguageSetting::ALL {
            assert_eq!(LanguageSetting::from_id(choice.id()), Some(choice));
        }
        assert_eq!(LanguageSetting::from_id("fr"), None);
    }

    #[test]
    fn language_setting_round_trips_and_reports_invalid_values() {
        let store = MemoryStore::new();
        let (loaded, replaced) = LanguageSetting::load(&store);
        assert!(!replaced);
        assert_eq!(loaded, LanguageSetting::System);
        assert!(!LanguageSetting::is_stored(&store));
        LanguageSetting::German.save(&store).unwrap();
        assert!(LanguageSetting::is_stored(&store));
        let (loaded, replaced) = LanguageSetting::load(&store);
        assert!(!replaced);
        assert_eq!(loaded, LanguageSetting::German);
        store.write(LANGUAGE_KEY, "\"fr\"").unwrap();
        let (loaded, replaced) = LanguageSetting::load(&store);
        assert!(replaced);
        assert_eq!(loaded, LanguageSetting::System);
    }

    #[gpui::test]
    fn applying_a_language_setting_updates_both_globals(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            LanguageSetting::German.apply(cx);
            assert_eq!(Language::current(cx), Language::German);
            assert_eq!(LanguageSetting::current(cx), LanguageSetting::German);
            LanguageSetting::English.apply(cx);
            assert_eq!(Language::current(cx), Language::English);
            assert_eq!(LanguageSetting::current(cx), LanguageSetting::English);
        });
    }
}
