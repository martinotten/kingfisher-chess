//! Result messages and details of the puzzle import view.

use gpui::{div, prelude::*, px};
use kingfisher_app::import_puzzles::ImportTabPhase;

use super::translate_errors;
use crate::apply_theme::Theme;
use crate::translate_text::{Language, tr, tr_args};

pub(super) fn result_message(language: Language, phase: &ImportTabPhase) -> String {
    match phase {
        ImportTabPhase::Cancelled => tr!(language, "import.cancelled").to_owned(),
        ImportTabPhase::Succeeded(summary) => tr_args!(
            language,
            "import.finished",
            "puzzles" => summary.puzzles.to_string(),
            "invalid" => summary.invalid_lines.to_string()
        ),
        ImportTabPhase::Failed(error) => {
            let problem = translate_errors::import_problem(language, error);
            format!("{} {}", problem.message, problem.action)
        }
        _ => String::new(),
    }
}

pub(super) fn result_detail(
    language: Language,
    phase: &ImportTabPhase,
    theme: Theme,
) -> Option<gpui::Stateful<gpui::Div>> {
    match phase {
        ImportTabPhase::Succeeded(summary) => {
            let opening = tr_args!(
                language,
                "import.opening",
                "puzzles" => summary.puzzles.to_string()
            );
            Some(
                div()
                    .id("import-finished")
                    .role(gpui::Role::Group)
                    .aria_label(opening.clone())
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(opening),
            )
        }
        ImportTabPhase::Failed(error) => {
            let problem = translate_errors::import_problem(language, error);
            Some(
                div()
                    .id("import-error-action")
                    .role(gpui::Role::Group)
                    .aria_label(problem.action)
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.text)
                    .child(problem.action),
            )
        }
        _ => None,
    }
}
