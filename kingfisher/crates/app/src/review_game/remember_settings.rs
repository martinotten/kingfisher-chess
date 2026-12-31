//! Remembered review settings, stored one key per meaning.

use crate::remember_choice::{Choice, ChoiceStore, StoreError};
use crate::run_engine::EngineId;

use super::describe_review::{
    ReviewLimit, ReviewOptions, ReviewSettingName, ReviewSettings, ReviewSettingsLoad,
};

/// Key of the chosen installed engine identifier.
pub const ENGINE_KEY: &str = "review_game.engine";
/// Key of the per-position search limit in the choice store.
pub const LIMIT_KEY: &str = "review_game.limit";
/// Key of the only-mark-mistakes option in the choice store.
pub const ONLY_MISTAKES_KEY: &str = "review_game.only_mark_mistakes";
/// Key of the add-better-variation option in the choice store.
pub const ADD_VARIATION_KEY: &str = "review_game.add_better_variation";
/// Key of the add-evaluations option in the choice store.
pub const ADD_EVALUATIONS_KEY: &str = "review_game.add_evaluations";
/// Key of the overwrite-earlier-marks option in the choice store.
pub const OVERWRITE_MARKS_KEY: &str = "review_game.overwrite_earlier_marks";
/// Key of the compare-with-book option in the choice store.
pub const COMPARE_WITH_BOOK_KEY: &str = "review_game.compare_with_book";

impl ReviewSettings {
    /// Reads every setting from its own key, reporting replaced values once.
    pub fn load(store: &dyn ChoiceStore) -> ReviewSettingsLoad {
        let defaults = ReviewOptions::default();
        let mut replaced = Vec::new();
        let (engine, engine_replaced) = engine_choice().read(store);
        record(&mut replaced, ReviewSettingName::Engine, engine_replaced);
        let (limit, limit_replaced) = limit_choice().read(store);
        record(&mut replaced, ReviewSettingName::Limit, limit_replaced);
        let options = load_flags(store, defaults, &mut replaced);
        ReviewSettingsLoad {
            settings: ReviewSettings {
                engine,
                limit,
                options,
            },
            replaced,
        }
    }

    /// Chooses the first of the `installed` engines when the remembered one is not among them.
    pub fn for_installed<'a>(mut self, installed: impl Iterator<Item = &'a EngineId>) -> Self {
        let mut first = None;
        for engine in installed {
            if self.engine.as_ref() == Some(engine) {
                return self;
            }
            first = first.or(Some(engine));
        }
        self.engine = first.cloned();
        self
    }

    /// Stores every setting under its own key.
    ///
    /// # Errors
    ///
    /// Returns the first error reported by the store or a validator.
    pub fn save(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        engine_choice().write(store, &self.engine)?;
        limit_choice().write(store, &self.limit)?;
        save_flags(store, self.options)
    }
}

fn load_flags(
    store: &dyn ChoiceStore,
    defaults: ReviewOptions,
    replaced: &mut Vec<ReviewSettingName>,
) -> ReviewOptions {
    let mut load = |key: &'static str, default: bool, name: ReviewSettingName| {
        let (value, was_replaced) = flag_choice(key).read(store);
        record(replaced, name, was_replaced);
        value.unwrap_or(default)
    };
    ReviewOptions {
        only_mark_mistakes: load(
            ONLY_MISTAKES_KEY,
            defaults.only_mark_mistakes,
            ReviewSettingName::OnlyMarkMistakes,
        ),
        add_better_variation: load(
            ADD_VARIATION_KEY,
            defaults.add_better_variation,
            ReviewSettingName::AddBetterVariation,
        ),
        add_evaluations: load(
            ADD_EVALUATIONS_KEY,
            defaults.add_evaluations,
            ReviewSettingName::AddEvaluations,
        ),
        overwrite_earlier_marks: load(
            OVERWRITE_MARKS_KEY,
            defaults.overwrite_earlier_marks,
            ReviewSettingName::OverwriteEarlierMarks,
        ),
        compare_with_book: load(
            COMPARE_WITH_BOOK_KEY,
            defaults.compare_with_book,
            ReviewSettingName::CompareWithBook,
        ),
    }
}

fn save_flags(store: &dyn ChoiceStore, options: ReviewOptions) -> Result<(), StoreError> {
    let flags = [
        (ONLY_MISTAKES_KEY, options.only_mark_mistakes),
        (ADD_VARIATION_KEY, options.add_better_variation),
        (ADD_EVALUATIONS_KEY, options.add_evaluations),
        (OVERWRITE_MARKS_KEY, options.overwrite_earlier_marks),
        (COMPARE_WITH_BOOK_KEY, options.compare_with_book),
    ];
    for (key, value) in flags {
        flag_choice(key).write(store, &Some(value))?;
    }
    Ok(())
}

fn record(replaced: &mut Vec<ReviewSettingName>, name: ReviewSettingName, was_replaced: bool) {
    if was_replaced {
        replaced.push(name);
    }
}

fn engine_choice() -> Choice<Option<EngineId>> {
    Choice::new(ENGINE_KEY, |engine: &Option<EngineId>| {
        engine.as_ref().is_none_or(|engine| {
            let id = engine.as_str();
            !id.trim().is_empty() && id.chars().count() <= 256 && !id.chars().any(char::is_control)
        })
    })
}

fn limit_choice() -> Choice<ReviewLimit> {
    Choice::new(LIMIT_KEY, |limit: &ReviewLimit| limit.is_valid())
}

fn flag_choice(key: &str) -> Choice<Option<bool>> {
    Choice::new(key, |_: &Option<bool>| true)
}
