//! Training screen: board, hints, answer feedback and session counters.

use gpui::{Context, Div, Role, Stateful, Window, div, prelude::*, px};
use kingfisher_app::practice_openings::{CardView, Hint, HintLevel, SessionTotals};
use shakmaty::Role as PieceRole;

use super::read_state::{PracticeFeedback, PracticeTraining};
use super::{CommandId, PracticeOpeningsView, totals_items};
use crate::apply_theme::{ButtonKind, Theme};
use crate::enter_move::square_name;
use crate::translate_text::{Language, tr, tr_args};

impl PracticeOpeningsView {
    pub(super) fn render_training(
        &mut self,
        training: &PracticeTraining,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let narrow = f32::from(window.viewport_size().width) < 900.0;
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
        &mut self,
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
        &mut self,
        feedback: &PracticeFeedback,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let language = Language::current(cx);
        let theme = Theme::current(cx);
        let next = self.render_action_button(CommandId::Next, ButtonKind::Primary, cx);
        vec![
            feedback_box(language, feedback, theme).into_any_element(),
            div().child(next).into_any_element(),
        ]
    }

    fn render_card_panel(
        &mut self,
        training: &PracticeTraining,
        card: &CardView,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let mut parts = vec![card_prompt(language, card, theme).into_any_element()];
        if let Some(hint) = training.hint.as_ref() {
            parts.push(hint_box(language, hint, training.hint_level, theme).into_any_element());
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
                .gap(px(theme.spacing.sm))
                .child(hint_button)
                .child(show_button)
                .child(overview)
                .into_any_element(),
        );
        parts
    }
}

fn empty_panel(language: Language, theme: Theme) -> Vec<gpui::AnyElement> {
    vec![
        div()
            .id("practice-training-empty")
            .debug_selector(|| "practice-training-empty".to_owned())
            .role(Role::Status)
            .aria_label(tr!(language, "practice.training.empty"))
            .text_size(px(theme.text.sm))
            .text_color(theme.palette.muted_text)
            .child(tr!(language, "practice.training.empty"))
            .into_any_element(),
    ]
}

pub(super) fn totals_chips(
    language: Language,
    totals: SessionTotals,
    theme: Theme,
) -> Stateful<Div> {
    let mut row = div()
        .id("practice-totals")
        .debug_selector(|| "practice-totals".to_owned())
        .role(Role::Group)
        .aria_label(tr!(language, "practice.totals.label"))
        .flex()
        .flex_row()
        .flex_wrap()
        .gap(px(theme.spacing.xs))
        .w_full()
        .min_w_0();
    for (label, value) in totals_items(language, totals) {
        row = row.child(chip(label, value, theme));
    }
    row
}

fn chip(label: &'static str, value: String, theme: Theme) -> Stateful<Div> {
    let aria = format!("{label}: {value}");
    div()
        .id(format!("practice-chip-{label}"))
        .role(Role::Group)
        .aria_label(aria)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme.spacing.xs))
        .px(px(theme.spacing.sm))
        .py(px(2.0))
        .rounded(px(theme.radius.sm))
        .border_1()
        .border_color(theme.palette.border)
        .bg(theme.palette.panel)
        .child(
            div()
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.muted_text)
                .child(label),
        )
        .child(
            div()
                .text_size(px(theme.text.sm))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(theme.palette.text)
                .child(value),
        )
}

fn card_prompt(language: Language, _card: &CardView, theme: Theme) -> Stateful<Div> {
    div()
        .id("practice-card-prompt")
        .debug_selector(|| "practice-card-prompt".to_owned())
        .role(Role::Status)
        .aria_label(tr!(language, "practice.training.prompt"))
        .text_size(px(theme.text.md))
        .text_color(theme.palette.text)
        .child(tr!(language, "practice.training.prompt"))
}

fn feedback_box(language: Language, feedback: &PracticeFeedback, theme: Theme) -> Stateful<Div> {
    let (kind, message) = feedback_message(language, feedback);
    let repeated = kind != FeedbackKind::Correct;
    let aria = if repeated {
        format!("{message} {}", tr!(language, "practice.feedback.repeated"))
    } else {
        message.clone()
    };
    div()
        .id("practice-feedback")
        .debug_selector(|| "practice-feedback".to_owned())
        .role(Role::Status)
        .aria_label(aria)
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w_full()
        .min_w_0()
        .p(px(theme.spacing.sm))
        .rounded(px(theme.radius.sm))
        .border_1()
        .border_color(match kind {
            FeedbackKind::Correct => theme.palette.success,
            FeedbackKind::Wrong | FeedbackKind::Shown => theme.palette.danger,
        })
        .bg(theme.palette.background)
        .child(
            div()
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.text)
                .child(message),
        )
        .when(repeated, |box_| {
            box_.child(
                div()
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "practice.feedback.repeated")),
            )
        })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FeedbackKind {
    Correct,
    Wrong,
    Shown,
}

fn feedback_message(language: Language, feedback: &PracticeFeedback) -> (FeedbackKind, String) {
    match feedback {
        PracticeFeedback::Correct { played, opponent } => {
            let played = played.clone().unwrap_or_else(|| "—".to_owned());
            let mut text = tr_args!(language, "practice.feedback.correct", "move" => played);
            if let Some(opponent) = opponent {
                let reply = tr_args!(language, "practice.feedback.opponent", "move" => opponent);
                text.push(' ');
                text.push_str(&reply);
            }
            (FeedbackKind::Correct, text)
        }
        PracticeFeedback::Wrong { played } => {
            let played = played.clone().unwrap_or_else(|| "—".to_owned());
            (
                FeedbackKind::Wrong,
                tr_args!(language, "practice.feedback.wrong", "move" => played),
            )
        }
        PracticeFeedback::AnswerShown { moves } => {
            let moves = moves.join(", ");
            (
                FeedbackKind::Shown,
                tr_args!(language, "practice.feedback.answer_shown", "moves" => moves),
            )
        }
    }
}

fn hint_box(
    language: Language,
    hint: &Hint,
    level: Option<HintLevel>,
    theme: Theme,
) -> Stateful<Div> {
    let level_text = hint_level_text(language, level);
    let detail = hint_detail(language, hint);
    div()
        .id("practice-hint")
        .debug_selector(|| "practice-hint".to_owned())
        .role(Role::Status)
        .aria_label(format!("{level_text}. {detail}"))
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w_full()
        .min_w_0()
        .p(px(theme.spacing.sm))
        .rounded(px(theme.radius.sm))
        .border_1()
        .border_color(theme.palette.accent)
        .bg(theme.palette.background)
        .child(
            div()
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.muted_text)
                .child(level_text),
        )
        .child(
            div()
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.text)
                .child(detail),
        )
}

fn hint_level_text(language: Language, level: Option<HintLevel>) -> String {
    let number = match level {
        Some(HintLevel::One) => 1,
        Some(HintLevel::Two) => 2,
        Some(HintLevel::Three) => 3,
        None => 0,
    };
    tr_args!(
        language,
        "practice.hint.level",
        "level" => number.to_string()
    )
}

fn hint_detail(language: Language, hint: &Hint) -> String {
    match hint {
        Hint::Piece { roles } => {
            let names: Vec<&'static str> = roles
                .iter()
                .map(|role| role_name(language, *role))
                .collect();
            let names = names.join(", ");
            tr_args!(language, "practice.hint.piece", "roles" => names)
        }
        Hint::Squares { from, to } => {
            let from = square_list(from);
            let to = square_list(to);
            tr_args!(language, "practice.hint.squares", "from" => from, "to" => to)
        }
        Hint::Answer { moves } => {
            let moves = moves
                .iter()
                .map(|item| item.san.clone())
                .collect::<Vec<_>>()
                .join(", ");
            tr_args!(language, "practice.hint.answer", "moves" => moves)
        }
    }
}

fn square_list(squares: &[shakmaty::Square]) -> String {
    squares
        .iter()
        .map(|square| square_name(*square))
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn role_name(language: Language, role: PieceRole) -> &'static str {
    match role {
        PieceRole::Pawn => tr!(language, "practice.role.pawn"),
        PieceRole::Knight => tr!(language, "practice.role.knight"),
        PieceRole::Bishop => tr!(language, "practice.role.bishop"),
        PieceRole::Rook => tr!(language, "practice.role.rook"),
        PieceRole::Queen => tr!(language, "practice.role.queen"),
        PieceRole::King => tr!(language, "practice.role.king"),
    }
}
