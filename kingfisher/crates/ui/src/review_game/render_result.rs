//! Finished review result: ratings, phases, chart, mistakes and opening exit.

use gpui::{Context, Div, Role, Stateful, div, prelude::*, px};
use kingfisher_app::review_game::{GameReport, PhaseReport, ReportFit};

use super::build_commands::report_fit;
use super::format_score::phase_name;
use super::read_state::ReviewGameState;
use super::render_rating::{accuracy_text, loss_text, rating_cards};
use super::render_status::status_text;
use super::{CommandId, ReviewGameView};
use crate::apply_theme::{ButtonKind, Theme, panel_header};
use crate::translate_text::{Language, format_integer, tr, tr_args, tr_plural};

impl ReviewGameView {
    pub(super) fn render_result(
        &mut self,
        state: &ReviewGameState,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let Some(report) = state.snapshot.report.as_ref() else {
            return div()
                .id("review-result-missing")
                .debug_selector(|| "review-result-missing".to_owned())
                .role(Role::Status)
                .aria_label(tr!(language, "review.result.missing"))
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.muted_text)
                .child(tr!(language, "review.result.missing"));
        };
        let mut root = div()
            .id("review-result")
            .debug_selector(|| "review-result".to_owned())
            .flex()
            .flex_col()
            .gap(px(theme.spacing.lg))
            .w_full()
            .min_w_0()
            .child(panel_header(
                cx,
                "review-result-title",
                tr!(language, "review.result.title"),
            ))
            .child(self.render_result_actions(cx))
            .child(self.render_chart(state, report, cx))
            .child(rating_cards(&report.rating, language, theme))
            .child(self.render_mistakes(cx))
            .child(self.render_phases(report, language, theme))
            .child(opening_exit(state, report, language, theme));
        if report.moves.is_empty() {
            root = root.child(
                div()
                    .id("review-result-empty")
                    .role(Role::Status)
                    .aria_label(tr!(language, "review.result.empty_game"))
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "review.result.empty_game")),
            );
        }
        root
    }

    fn render_result_actions(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let apply = self.render_action_button(CommandId::ApplyEdits, ButtonKind::Primary, cx);
        let restart = self.render_action_button(CommandId::NewReport, ButtonKind::Secondary, cx);
        let mut actions = div()
            .id("review-result-actions")
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(theme.spacing.sm))
            .child(apply)
            .child(restart);
        let note = match self.state.as_ref().and_then(report_fit) {
            Some(ReportFit::Applied) => Some((
                "review-result-applied",
                tr!(language, "review.result.applied"),
                theme.palette.success,
            )),
            Some(ReportFit::Outdated) => Some((
                "review-result-outdated",
                tr!(language, "review.result.outdated"),
                theme.palette.muted_text,
            )),
            Some(ReportFit::Current) | None => None,
        };
        if let Some((id, text, color)) = note {
            actions = actions.child(status_text(id, text, color, theme));
        }
        actions
    }

    fn render_phases(
        &self,
        report: &GameReport,
        language: Language,
        theme: Theme,
    ) -> Stateful<Div> {
        let section = div()
            .id("review-phases")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .child(section_heading(
                theme,
                "review-phases-heading",
                tr!(language, "review.phases.title"),
            ));
        if report.phases.is_empty() {
            return section.child(
                div()
                    .id("review-phases-empty")
                    .role(Role::Status)
                    .aria_label(tr!(language, "review.phases.empty"))
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "review.phases.empty")),
            );
        }
        let mut cards = div()
            .id("review-phase-cards")
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(theme.spacing.sm))
            .w_full()
            .min_w_0();
        for phase in &report.phases {
            cards = cards.child(phase_card(phase, language, theme));
        }
        section.child(cards)
    }
}

fn opening_exit(
    state: &ReviewGameState,
    report: &GameReport,
    language: Language,
    theme: Theme,
) -> Stateful<Div> {
    let text = if let Some(exit) = report.opening_left {
        tr_args!(
            language,
            "review.opening.exit",
            "move" => format_integer(language, i64::from(exit.move_number))
        )
    } else if state.settings.options.compare_with_book {
        tr!(language, "review.opening.inside").to_owned()
    } else {
        return div()
            .id("review-opening-hidden")
            .debug_selector(|| "review-opening-hidden".to_owned());
    };
    let aria = text.clone();
    div()
        .id("review-opening-exit")
        .debug_selector(|| "review-opening-exit".to_owned())
        .role(Role::Status)
        .aria_label(aria)
        .w_full()
        .min_w_0()
        .p(px(theme.spacing.sm))
        .rounded(px(theme.radius.sm))
        .border_1()
        .border_color(theme.palette.border)
        .bg(theme.palette.background)
        .text_size(px(theme.text.sm))
        .text_color(theme.palette.text)
        .child(text)
}

struct PlayerLine {
    player: &'static str,
    accuracy: Option<kingfisher_domain::rate_moves::Accuracy>,
    loss: Option<kingfisher_domain::rate_moves::Centipawns>,
}

fn phase_card(phase: &PhaseReport, language: Language, theme: Theme) -> Stateful<Div> {
    let name = phase_name(language, phase.phase);
    let plies = tr_plural!(
        language,
        "review.phase.plies.one",
        "review.phase.plies.other",
        phase.plies as u64
    );
    let white = PlayerLine {
        player: tr!(language, "review.side.white"),
        accuracy: phase.rating.white_accuracy,
        loss: phase.rating.white_centipawn_loss,
    };
    let black = PlayerLine {
        player: tr!(language, "review.side.black"),
        accuracy: phase.rating.black_accuracy,
        loss: phase.rating.black_centipawn_loss,
    };
    div()
        .id(format!(
            "review-phase-{}",
            phase_name(language, phase.phase)
        ))
        .role(Role::Group)
        .aria_label(format!("{name}, {plies}"))
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(190.0))
        .gap(px(theme.spacing.xs))
        .p(px(theme.spacing.sm))
        .rounded(px(theme.radius.sm))
        .border_1()
        .border_color(theme.palette.border)
        .bg(theme.palette.background)
        .child(
            div()
                .text_size(px(theme.text.md))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(theme.palette.text)
                .child(name),
        )
        .child(
            div()
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.muted_text)
                .child(plies),
        )
        .child(player_line(language, theme, &white))
        .child(player_line(language, theme, &black))
}

fn player_line(language: Language, theme: Theme, line: &PlayerLine) -> Div {
    let accuracy = accuracy_text(language, line.accuracy);
    let loss = loss_text(language, line.loss);
    div()
        .text_size(px(theme.text.xs))
        .text_color(theme.palette.text)
        .child(tr_args!(
            language,
            "review.phase.player",
            "player" => line.player,
            "accuracy" => accuracy,
            "loss" => loss
        ))
}

fn section_heading(theme: Theme, id: &'static str, text: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Heading)
        .aria_level(3)
        .aria_label(text.to_owned())
        .text_size(px(theme.text.md))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(theme.palette.text)
        .child(text)
}
