//! Exhausted and empty session states of the puzzle view.

use gpui::{Context, Div, Role, Stateful, div, prelude::*, px};
use kingfisher_app::solve_puzzles::{EndReason, PuzzleFilter, PuzzleSnapshot, PuzzleTabPhase};

use super::{CommandId, SolvePuzzlesView};
use crate::apply_theme::{Button, ButtonKind, EmptyState, Theme};
use crate::translate_text::{Language, tr, tr_args};

impl SolvePuzzlesView {
    pub(super) fn render_exhausted(
        &self,
        snapshot: &PuzzleSnapshot,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let reason = match snapshot.phase {
            PuzzleTabPhase::Ended(reason) => reason,
            _ => EndReason::AllShown,
        };
        let (title, description) = exhausted_text(language, snapshot, reason);
        let actions = self.exhausted_actions(language, cx);
        div()
            .id("solve-exhausted")
            .debug_selector(|| "solve-exhausted".to_owned())
            .role(Role::Group)
            .aria_label(title.clone())
            .aria_description(description.clone())
            .flex()
            .items_center()
            .justify_center()
            .size_full()
            .min_w_0()
            .rounded(px(theme.radius.md))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel)
            .child(
                EmptyState::new("solve-exhausted-state", title, description)
                    .action(actions)
                    .render(cx),
            )
    }

    fn exhausted_actions(&self, language: Language, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let start_over = Button::new(
            "solve-start-over",
            tr!(language, "solve.exhausted.start_over"),
            ButtonKind::Primary,
        )
        .on_click(cx.listener(|view, _, _, cx| {
            view.dispatch(kingfisher_app::solve_puzzles::PuzzleAction::StartOver, cx)
        }))
        .render(cx);
        let change_filter = Button::new(
            "solve-change-filter",
            tr!(language, "solve.exhausted.change_filter"),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _, window, cx| {
            view.execute_command(CommandId::ChangeFilter, window, cx);
        }))
        .render(cx);
        div()
            .id("solve-exhausted-actions")
            .flex()
            .items_center()
            .gap(px(theme.spacing.sm))
            .child(start_over)
            .child(change_filter)
    }
}

fn exhausted_text(
    language: Language,
    snapshot: &PuzzleSnapshot,
    reason: EndReason,
) -> (String, String) {
    match reason {
        EndReason::NoMatchingPuzzles => {
            let filter = describe_filter(language, &snapshot.filter);
            (
                tr!(language, "solve.exhausted.no_match.title").to_owned(),
                tr_args!(language, "solve.exhausted.no_match.description", "filter" => filter),
            )
        }
        EndReason::AllShown => (
            tr!(language, "solve.exhausted.all_shown.title").to_owned(),
            tr!(language, "solve.exhausted.all_shown.description").to_owned(),
        ),
        EndReason::NotStarted | EndReason::FilterChanged => (
            tr!(language, "solve.exhausted.choose.title").to_owned(),
            tr!(language, "solve.exhausted.choose.description").to_owned(),
        ),
    }
}

pub(super) fn describe_filter(language: Language, filter: &PuzzleFilter) -> String {
    let range = format!("{}–{}", filter.range.min.value(), filter.range.max.value());
    let themes = if filter.themes.is_empty() {
        tr!(language, "solve.filter.no_themes").to_owned()
    } else {
        filter
            .themes
            .iter()
            .map(|theme| super::render_filter::theme_label(language, theme))
            .collect::<Vec<_>>()
            .join(", ")
    };
    tr_args!(
        language,
        "solve.filter.summary",
        "range" => range,
        "themes" => themes
    )
}
