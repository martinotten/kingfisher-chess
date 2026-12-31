//! Choosing and remembering the language of the window.

use gpui::App;
use kingfisher_app::remember_choice::{Choice as Stored, ChoiceStore, StoreError};
use serde::{Deserialize, Serialize};

use super::{Language, system_locale, tr};
use crate::describe_settings::{Choice, Control, Row};

/// Key of the stored language preference.
pub const LANGUAGE_KEY: &str = "translate_text.language";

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

impl LanguageSetting {
    /// Resolves the choice for a POSIX locale.
    pub fn language(self, locale: &str) -> Language {
        match self {
            Self::System => Language::detect_from_locale(locale),
            Self::English => Language::English,
            Self::German => Language::German,
        }
    }

    /// Reads the stored language preference.
    ///
    /// The flag reports whether an invalid stored value was replaced.
    pub fn load(store: &dyn ChoiceStore) -> (Self, bool) {
        Stored::new(LANGUAGE_KEY, |_: &Self| true).read(store)
    }

    /// Stores the language preference.
    ///
    /// # Errors
    ///
    /// Returns a [`StoreError`] when the store refuses the write.
    pub fn save(self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        Stored::new(LANGUAGE_KEY, |_: &Self| true).write(store, &self)
    }

    /// Makes the window speak the chosen language.
    pub fn apply(self, cx: &mut App) {
        self.language(&system_locale()).apply(cx);
    }

    /// The rows of the settings page that change the language.
    pub fn rows(self, language: Language) -> Vec<Row<Self>> {
        let choices = [
            (
                "system",
                tr!(language, "settings.language.system"),
                Self::System,
            ),
            (
                "en",
                tr!(language, "settings.language.english"),
                Self::English,
            ),
            (
                "de",
                tr!(language, "settings.language.german"),
                Self::German,
            ),
        ];
        vec![Row::new(
            "language",
            tr!(language, "settings.language"),
            tr!(language, "settings.language.description"),
            Control::Choices(Vec::from(choices.map(|(id, label, setting)| Choice {
                id,
                label,
                selected: self == setting,
                change: setting,
            }))),
        )]
    }
}

#[cfg(test)]
mod tests {
    use kingfisher_app::remember_choice::MemoryStore;

    use super::*;

    #[test]
    fn language_setting_resolves_explicit_and_system_choices() {
        assert_eq!(
            LanguageSetting::System.language("de_DE.UTF-8"),
            Language::German
        );
        assert_eq!(
            LanguageSetting::System.language("en_US.UTF-8"),
            Language::English
        );
        assert_eq!(
            LanguageSetting::English.language("de_DE.UTF-8"),
            Language::English
        );
        assert_eq!(
            LanguageSetting::German.language("en_US.UTF-8"),
            Language::German
        );
    }

    #[test]
    fn language_setting_round_trips_and_reports_invalid_values() {
        let store = MemoryStore::new();
        let (loaded, replaced) = LanguageSetting::load(&store);
        assert!(!replaced);
        assert_eq!(loaded, LanguageSetting::System);
        LanguageSetting::German.save(&store).unwrap();
        let (loaded, replaced) = LanguageSetting::load(&store);
        assert!(!replaced);
        assert_eq!(loaded, LanguageSetting::German);
        store.write(LANGUAGE_KEY, "\"fr\"").unwrap();
        let (loaded, replaced) = LanguageSetting::load(&store);
        assert!(replaced);
        assert_eq!(loaded, LanguageSetting::System);
    }

    #[gpui::test]
    fn applying_a_language_setting_changes_the_language(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            LanguageSetting::German.apply(cx);
            assert_eq!(Language::current(cx), Language::German);
            LanguageSetting::English.apply(cx);
            assert_eq!(Language::current(cx), Language::English);
        });
    }
}
