//! Remembered review settings, stored one key per meaning.

use crate::remember_choice::{Choice, ChoiceStore, StoreError};
use crate::run_engine::{EngineBinary, OptionValue};

use super::describe_review::{
    ReviewEngine, ReviewLimit, ReviewOptions, ReviewSettingName, ReviewSettings,
    ReviewSettingsLoad, option_is_valid,
};

/// Key of the engine binary in the choice store.
pub const ENGINE_BINARY_KEY: &str = "review_game.engine_binary";
/// Key of the engine option list in the choice store.
pub const ENGINE_OPTIONS_KEY: &str = "review_game.engine_options";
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
        let (binary, binary_replaced) = binary_choice().read(store);
        let binary = binary.unwrap_or_else(|| ReviewEngine::default().binary);
        record(
            &mut replaced,
            ReviewSettingName::EngineBinary,
            binary_replaced,
        );
        let (engine_options, options_replaced) = options_choice().read(store);
        record(
            &mut replaced,
            ReviewSettingName::EngineOptions,
            options_replaced,
        );
        let (limit, limit_replaced) = limit_choice().read(store);
        record(&mut replaced, ReviewSettingName::Limit, limit_replaced);
        let review_options = load_flags(store, defaults, &mut replaced);
        ReviewSettingsLoad {
            settings: ReviewSettings {
                engine: ReviewEngine {
                    binary,
                    options: engine_options,
                },
                limit,
                options: review_options,
            },
            replaced,
        }
    }

    /// Stores every setting under its own key.
    ///
    /// # Errors
    ///
    /// Returns the first error reported by the store or a validator.
    pub fn save(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        binary_choice().write(store, &Some(self.engine.binary.clone()))?;
        options_choice().write(store, &self.engine.options)?;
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

fn binary_choice() -> Choice<Option<EngineBinary>> {
    Choice::new(ENGINE_BINARY_KEY, |binary: &Option<EngineBinary>| {
        binary.as_ref().is_none_or(|binary| {
            !binary.path.as_os_str().is_empty()
                && binary
                    .arguments
                    .iter()
                    .all(|argument| !argument.contains(['\n', '\r']))
        })
    })
}

fn options_choice() -> Choice<Vec<OptionValue>> {
    Choice::new(ENGINE_OPTIONS_KEY, |options: &Vec<OptionValue>| {
        options.iter().all(option_is_valid)
    })
}

fn limit_choice() -> Choice<ReviewLimit> {
    Choice::new(LIMIT_KEY, |limit: &ReviewLimit| limit.is_valid())
}

fn flag_choice(key: &str) -> Choice<Option<bool>> {
    Choice::new(key, |_: &Option<bool>| true)
}
