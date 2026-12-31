//! Result messages and details of the puzzle import view.

use gpui::{Context, Role, Stateful, div, prelude::*, px};
use kingfisher_app::import_puzzles::{
    ImportAction, ImportSnapshot, ImportTabPhase, InvalidLineReason,
};

use super::translate_errors;
use super::{ImportPuzzlesEvent, ImportPuzzlesView};
use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::translate_text::{Language, format_number, tr, tr_args};

pub(super) fn result_message(language: Language, phase: &ImportTabPhase) -> String {
    match phase {
        ImportTabPhase::Cancelled => tr!(language, "import.cancelled").to_owned(),
        ImportTabPhase::Succeeded(summary) => tr_args!(
            language,
            "import.finished",
            "puzzles" => format_number(language, summary.puzzles as f64, 0),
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
                "puzzles" => format_number(language, summary.puzzles as f64, 0)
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

pub(super) fn render_invalid_lines(
    language: Language,
    snapshot: &ImportSnapshot,
    theme: Theme,
) -> Option<Stateful<gpui::Div>> {
    if snapshot.invalid_lines.is_empty() {
        return None;
    }
    let mut list = div()
        .id("import-invalid-lines")
        .role(Role::List)
        .aria_label(tr!(language, "import.invalid.title"))
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w_full()
        .min_w(px(0.0))
        .max_h(px(180.0))
        .overflow_y_scroll();
    list = list.child(
        div()
            .text_size(px(theme.text.sm))
            .text_color(theme.palette.text)
            .child(tr!(language, "import.invalid.title")),
    );
    for (index, invalid) in snapshot.invalid_lines.iter().enumerate() {
        list = list.child(invalid_line_row(language, index, *invalid, theme));
    }
    let total = snapshot.progress.invalid_lines;
    let shown = snapshot.invalid_lines.len() as u64;
    if total > shown {
        let note = tr_args!(
            language,
            "import.invalid.truncated",
            "shown" => shown.to_string(),
            "total" => total.to_string()
        );
        list = list.child(
            div()
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.muted_text)
                .child(note),
        );
    }
    Some(list)
}

fn invalid_line_row(
    language: Language,
    index: usize,
    invalid: kingfisher_app::import_puzzles::InvalidLine,
    theme: Theme,
) -> Stateful<gpui::Div> {
    let reason = match invalid.reason {
        InvalidLineReason::BadLine => tr!(language, "import.invalid.reason.bad_line"),
        InvalidLineReason::BrokenFen => tr!(language, "import.invalid.reason.broken_fen"),
        InvalidLineReason::BadNumber => tr!(language, "import.invalid.reason.bad_number"),
        InvalidLineReason::TooFewMoves => tr!(language, "import.invalid.reason.too_few_moves"),
        InvalidLineReason::IllegalMove => tr!(language, "import.invalid.reason.illegal_move"),
    };
    let row = tr_args!(
        language,
        "import.invalid.row",
        "line" => invalid.line.to_string(),
        "reason" => reason
    );
    div()
        .id(format!("import-invalid-line-{index}"))
        .role(Role::ListItem)
        .aria_label(row.clone())
        .text_size(px(theme.text.xs))
        .text_color(theme.palette.muted_text)
        .child(row)
}

pub(super) fn render_finished_actions(
    language: Language,
    cx: &mut Context<ImportPuzzlesView>,
) -> Stateful<gpui::Div> {
    let theme = Theme::current(cx);
    let another = Button::new(
        "import-another",
        tr!(language, "import.action.another"),
        ButtonKind::Quiet,
    )
    .on_click(cx.listener(|view, _, _, cx| {
        view.clear_paths();
        view.dispatch(ImportAction::Reset, cx);
    }))
    .render(cx);
    let solve = Button::new(
        "import-solve",
        tr!(language, "import.action.solve"),
        ButtonKind::Primary,
    )
    .on_click(cx.listener(|view, _, _, cx| {
        view.emit(ImportPuzzlesEvent::SolvePuzzles, cx);
    }))
    .render(cx);
    div()
        .id("import-finished-actions")
        .flex()
        .items_center()
        .gap(px(theme.spacing.sm))
        .child(another)
        .child(solve)
}
