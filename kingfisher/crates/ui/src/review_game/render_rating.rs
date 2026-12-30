//! Accuracy and average loss cards for both players.

use gpui::{Div, Role, Stateful, div, prelude::*, px};
use kingfisher_domain::rate_moves::{Accuracy, Centipawns, GameRating, MoveQuality};
use shakmaty::Color;

use super::format_score::{format_accuracy, format_loss};
use crate::apply_theme::Theme;
use crate::translate_text::{Language, format_integer, tr, tr_args};

fn player_name(language: Language, side: Color) -> &'static str {
    match side {
        Color::White => tr!(language, "review.side.white"),
        Color::Black => tr!(language, "review.side.black"),
    }
}

struct CardData {
    id: &'static str,
    side: Color,
    accuracy: Option<Accuracy>,
    loss: Option<Centipawns>,
    inaccuracies: usize,
    mistakes: usize,
    blunders: usize,
}

pub(super) fn rating_cards(rating: &GameRating, language: Language, theme: Theme) -> Stateful<Div> {
    let cards = [
        CardData {
            id: "review-rating-white",
            side: Color::White,
            accuracy: rating.white_accuracy,
            loss: rating.white_centipawn_loss,
            inaccuracies: rating.quality_count(Color::White, MoveQuality::Dubious),
            mistakes: rating.quality_count(Color::White, MoveQuality::Mistake),
            blunders: rating.quality_count(Color::White, MoveQuality::Blunder),
        },
        CardData {
            id: "review-rating-black",
            side: Color::Black,
            accuracy: rating.black_accuracy,
            loss: rating.black_centipawn_loss,
            inaccuracies: rating.quality_count(Color::Black, MoveQuality::Dubious),
            mistakes: rating.quality_count(Color::Black, MoveQuality::Mistake),
            blunders: rating.quality_count(Color::Black, MoveQuality::Blunder),
        },
    ];
    let mut root = div()
        .id("review-rating-cards")
        .role(Role::Group)
        .aria_label(tr!(language, "review.rating.label"))
        .flex()
        .flex_row()
        .flex_wrap()
        .gap(px(theme.spacing.sm))
        .w_full()
        .min_w_0();
    for card in &cards {
        root = root.child(rating_card(card, language, theme));
    }
    root
}

fn card_stats(data: &CardData, language: Language) -> [(&'static str, String); 5] {
    [
        (
            tr!(language, "review.stat.accuracy"),
            accuracy_text(language, data.accuracy),
        ),
        (
            tr!(language, "review.stat.loss"),
            loss_text(language, data.loss),
        ),
        (
            tr!(language, "review.stat.inaccuracies"),
            format_integer(language, data.inaccuracies as i64),
        ),
        (
            tr!(language, "review.stat.mistakes"),
            format_integer(language, data.mistakes as i64),
        ),
        (
            tr!(language, "review.stat.blunders"),
            format_integer(language, data.blunders as i64),
        ),
    ]
}

fn rating_card(data: &CardData, language: Language, theme: Theme) -> Stateful<Div> {
    let player = player_name(language, data.side);
    let stats = card_stats(data, language);
    let aria = tr_args!(
        language,
        "review.player.stats",
        "player" => player,
        "accuracy" => stats[0].1.as_str(),
        "loss" => stats[1].1.as_str(),
        "inaccuracies" => stats[2].1.as_str(),
        "mistakes" => stats[3].1.as_str(),
        "blunders" => stats[4].1.as_str()
    );
    let mut card = div()
        .id(data.id)
        .debug_selector(move || data.id.to_owned())
        .role(Role::Group)
        .aria_label(aria)
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(180.0))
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
                .child(player),
        );
    for (label, value) in stats {
        card = card.child(stat_line(theme, label, value));
    }
    card
}

fn stat_line(theme: Theme, label: &'static str, value: String) -> Div {
    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .justify_between()
        .gap(px(theme.spacing.xs))
        .w_full()
        .min_w_0()
        .child(
            div()
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.muted_text)
                .child(label),
        )
        .child(
            div()
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.text)
                .child(value),
        )
}

pub(super) fn accuracy_text(language: Language, accuracy: Option<Accuracy>) -> String {
    accuracy.map_or_else(
        || "—".to_owned(),
        |value| format_accuracy(language, value.value()),
    )
}

pub(super) fn loss_text(language: Language, loss: Option<Centipawns>) -> String {
    loss.map_or_else(
        || "—".to_owned(),
        |value| format_loss(language, value.value()),
    )
}
