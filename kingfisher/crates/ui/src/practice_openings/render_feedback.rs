//! Context, hints and answer feedback for the training screen.

use gpui::{Div, Role, Stateful, div, prelude::*, px};
use kingfisher_app::practice_openings::{
    CardView, Hint, HintLevel, PracticeFeedback, SessionTotals,
};
use shakmaty::{Position, Role as PieceRole};

use super::{square_name, totals_items};
use crate::apply_theme::Theme;
use crate::translate_text::{Language, tr, tr_args};
use crate::write_moves::PieceNames;

pub(super) fn empty_panel(language: Language, theme: Theme) -> Vec<gpui::AnyElement> {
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

pub(super) fn position_context(
    language: Language,
    names: PieceNames,
    card: &CardView,
    theme: Theme,
) -> Stateful<Div> {
    let line = line_text(language, names, &card.line);
    let line_label = if card.line.is_empty() {
        line
    } else {
        tr_args!(language, "practice.line.current", "line" => line)
    };
    div()
        .id("practice-position-line")
        .debug_selector(|| "practice-position-line".to_owned())
        .role(Role::Status)
        .aria_label(line_label.clone())
        .text_size(px(theme.text.sm))
        .text_color(theme.palette.muted_text)
        .child(line_label)
}

pub(super) fn line_text(language: Language, names: PieceNames, line: &[String]) -> String {
    if line.is_empty() {
        return tr!(language, "practice.line.empty").to_owned();
    }
    let mut text = String::new();
    for (index, san) in line.iter().enumerate() {
        if index % 2 == 0 {
            if index > 0 {
                text.push(' ');
            }
            text.push_str(&format!("{}. ", index / 2 + 1));
        } else {
            text.push(' ');
        }
        text.push_str(&names.write(san));
    }
    text
}

pub(super) fn card_prompt(language: Language, card: &CardView, theme: Theme) -> Stateful<Div> {
    let side = match card.position.turn() {
        shakmaty::Color::White => tr!(language, "practice.color.white"),
        shakmaty::Color::Black => tr!(language, "practice.color.black"),
    };
    let prompt = tr_args!(language, "practice.training.prompt", "side" => side);
    div()
        .id("practice-card-prompt")
        .debug_selector(|| "practice-card-prompt".to_owned())
        .role(Role::Status)
        .aria_label(prompt.clone())
        .text_size(px(theme.text.md))
        .text_color(theme.palette.text)
        .child(prompt)
}

struct FeedbackText {
    kind: FeedbackKind,
    message: String,
    answer: Option<String>,
}

pub(super) fn feedback_box(
    language: Language,
    feedback: &PracticeFeedback,
    theme: Theme,
) -> Stateful<Div> {
    let text = feedback_text(language, feedback);
    let repeated = text.kind != FeedbackKind::Correct;
    let aria = feedback_aria(language, &text);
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
        .border_color(match text.kind {
            FeedbackKind::Correct => theme.palette.success,
            FeedbackKind::Wrong | FeedbackKind::Shown => theme.palette.danger,
        })
        .bg(theme.palette.background)
        .child(
            div()
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.text)
                .child(text.message),
        )
        .when_some(text.answer, |box_, answer| {
            box_.child(
                div()
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.text)
                    .child(answer),
            )
        })
        .when(repeated, |box_| {
            box_.child(
                div()
                    .id("practice-feedback-repeat")
                    .debug_selector(|| "practice-feedback-repeat".to_owned())
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "practice.feedback.repeated")),
            )
        })
}

fn feedback_aria(language: Language, text: &FeedbackText) -> String {
    let repeated = text.kind != FeedbackKind::Correct;
    let aria = if repeated {
        format!(
            "{} {}",
            text.message,
            tr!(language, "practice.feedback.repeated")
        )
    } else {
        text.message.clone()
    };
    match &text.answer {
        Some(answer) => format!("{aria} {answer}"),
        None => aria,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FeedbackKind {
    Correct,
    Wrong,
    Shown,
}

fn feedback_text(language: Language, feedback: &PracticeFeedback) -> FeedbackText {
    match feedback {
        PracticeFeedback::Correct { played, opponent } => {
            let played = played.clone().unwrap_or_else(|| "—".to_owned());
            let mut text = tr_args!(language, "practice.feedback.correct", "move" => played);
            if let Some(opponent) = opponent {
                let reply = tr_args!(language, "practice.feedback.opponent", "move" => opponent);
                text.push(' ');
                text.push_str(&reply);
            }
            FeedbackText {
                kind: FeedbackKind::Correct,
                message: text,
                answer: None,
            }
        }
        PracticeFeedback::Wrong { played, answer } => {
            let played = played.clone().unwrap_or_else(|| "—".to_owned());
            let answer = answer.as_ref().map(|moves| {
                let moves = moves.join(", ");
                tr_args!(language, "practice.feedback.answer_shown", "moves" => moves)
            });
            FeedbackText {
                kind: FeedbackKind::Wrong,
                message: tr_args!(language, "practice.feedback.wrong", "move" => played),
                answer,
            }
        }
        PracticeFeedback::AnswerShown { moves } => {
            let moves = moves.join(", ");
            FeedbackText {
                kind: FeedbackKind::Shown,
                message: tr_args!(language, "practice.feedback.answer_shown", "moves" => moves),
                answer: None,
            }
        }
    }
}

pub(super) fn hint_box(
    language: Language,
    detail: String,
    level: Option<HintLevel>,
    theme: Theme,
) -> Stateful<Div> {
    let level_text = hint_level_text(language, level);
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

pub(super) fn hint_detail(language: Language, names: PieceNames, hint: &Hint) -> String {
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
                .map(|item| names.write(&item.san))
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
