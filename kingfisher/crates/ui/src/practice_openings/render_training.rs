//! Training screen: board, hints, answer feedback and session counters.

use gpui::{Context, Div, Stateful, Window, div, prelude::*, px};
use kingfisher_app::practice_openings::{CardView, PracticeFeedback, PracticeTraining};

use super::render_feedback::{
    card_prompt, empty_panel, feedback_box, hint_box, hint_detail, position_context, totals_chips,
};
use super::{CommandId, PracticeOpeningsView};
use crate::apply_theme::{ButtonKind, Theme};
use crate::translate_text::Language;
use crate::write_moves::PieceNames;

impl PracticeOpeningsView {
    pub(super) fn render_training(
        &self,
        training: &PracticeTraining,
        _window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let narrow = self.view_width() < 700.0;
        let board = div()
            .id("practice-board-column")
            .debug_selector(|| "practice-board-column".to_owned())
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .child(self.board_element());
        let panel = self.render_training_panel(training, cx);
        div()
            .id("practice-training")
            .debug_selector(|| "practice-training".to_owned())
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .gap(px(theme.spacing.lg))
            .p(px(theme.spacing.lg))
            .when(narrow, |root| root.flex_col())
            .when(!narrow, |root| root.flex_row().items_start())
            .child(board)
            .child(panel)
    }

    fn render_training_panel(
        &self,
        training: &PracticeTraining,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let header = totals_chips(language, training.totals, theme);
        let body = if let Some(feedback) = training.feedback.as_ref() {
            self.render_feedback_panel(feedback, cx)
        } else if let Some(card) = training.card.as_ref() {
            self.render_card_panel(training, card, cx)
        } else {
            empty_panel(language, theme)
        };
        div()
            .id("practice-training-panel")
            .debug_selector(|| "practice-training-panel".to_owned())
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap(px(theme.spacing.md))
            .overflow_y_scroll()
            .child(header)
            .children(body)
    }

    fn render_feedback_panel(
        &self,
        feedback: &PracticeFeedback,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let language = Language::current(cx);
        let theme = Theme::current(cx);
        let next = self.render_action_button(CommandId::Next, ButtonKind::Primary, cx);
        let mut actions = div()
            .id("practice-feedback-actions")
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(theme.spacing.sm))
            .child(next);
        if matches!(feedback, PracticeFeedback::Wrong { answer: None, .. }) {
            let show = self.render_action_button(CommandId::ShowAnswer, ButtonKind::Secondary, cx);
            actions = actions.child(show);
        }
        let overview =
            self.render_action_button(CommandId::BackToOverview, ButtonKind::Secondary, cx);
        actions = actions.child(overview);
        vec![
            feedback_box(language, feedback, theme).into_any_element(),
            actions.into_any_element(),
        ]
    }

    fn render_card_panel(
        &self,
        training: &PracticeTraining,
        card: &CardView,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let mut parts = vec![
            position_context(language, PieceNames::current(cx), card, theme).into_any_element(),
            card_prompt(language, card, theme).into_any_element(),
        ];
        if let Some(hint) = training.hint.as_ref() {
            let detail = hint_detail(language, PieceNames::current(cx), hint);
            let hint = hint_box(language, detail, training.hint_level, theme);
            parts.push(hint.into_any_element());
        }
        let hint_button =
            self.render_action_button(CommandId::RevealHint, ButtonKind::Secondary, cx);
        let show_button =
            self.render_action_button(CommandId::ShowAnswer, ButtonKind::Secondary, cx);
        let overview =
            self.render_action_button(CommandId::BackToOverview, ButtonKind::Secondary, cx);
        parts.push(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(theme.spacing.sm))
                .child(hint_button)
                .child(show_button)
                .child(overview)
                .into_any_element(),
        );
        parts
    }
}
