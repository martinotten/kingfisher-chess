//! Editors for the Advanced Search rules about pieces: how many each side has,
//! and which one moved or was captured.

use super::scoutfish_rule::{RuleAt, ShownRule, clear_button};
use super::widgets::dimmed_text;
use super::{icon_mini_button, mini_button};
use crate::Workspace;
use crate::fonts::SymbolFallback;
use crate::i18n::text as t;
use crate::theme;
use ec_db::scoutfish::{
    ConditionRuleType, PIECES, PieceInfo, parse_imbalance, parse_material, parse_piece_counts,
};
use gpui::{Context, Div, Stateful, TextAlign, div, prelude::*, px};

/// Counts of all pieces but the king for both sides.
pub(super) fn piece_counts_editor(shown: &ShownRule, cx: &mut Context<Workspace>) -> Div {
    let (white, black) = if shown.rule.rule_type == ConditionRuleType::Material {
        parse_material(shown.first_value())
    } else {
        parse_imbalance(shown.first_value())
    };
    let clear = clear_button(shown, "count", &[], cx);
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(side_counts(shown.at, true, white, cx))
        .child(side_counts(shown.at, false, black, cx))
        .child(div().flex().justify_end().child(clear))
}

fn side_counts(at: RuleAt, white: bool, counts: [u8; 6], cx: &mut Context<Workspace>) -> Div {
    let label = dimmed_text(if white { t("White") } else { t("Black") })
        .w(px(42.))
        .font_weight(theme::WEIGHT_SEMIBOLD)
        .text_color(theme::text());
    let mut row = div().flex().items_center().gap(px(6.)).child(label);
    for (piece, count) in PIECES.into_iter().zip(counts) {
        if piece.role != 'K' {
            let counted = CountedPiece { at, white, piece };
            row = row.child(counted.stepper(count, cx));
        }
    }
    row
}

/// A kind of piece of one side in a rule.
#[derive(Clone, Copy)]
struct CountedPiece {
    at: RuleAt,
    white: bool,
    piece: PieceInfo,
}

impl CountedPiece {
    fn stepper(self, count: u8, cx: &mut Context<Workspace>) -> Div {
        let color = if count > 0 {
            theme::text_bright()
        } else {
            theme::dimmed()
        };
        let name = div()
            .w(px(theme::scaled_font(30.)))
            .text_size(px(theme::scaled_font(10.)))
            .text_color(theme::dimmed())
            .child(self.piece.label);
        let value = dimmed_text(count.to_string())
            .w(px(theme::scaled_font(18.)))
            .text_color(color)
            .text_align(TextAlign::Center);
        let symbol = div()
            .text_size(px(theme::scaled_font(14.)))
            .text_color(theme::dimmed())
            .symbol_fallback()
            .child(self.piece.symbol);
        div()
            .flex()
            .items_center()
            .gap(px(2.))
            .child(name)
            .child(self.step_button("minus", cx))
            .child(value)
            .child(self.step_button("plus", cx))
            .child(symbol)
    }

    /// Button that adds or removes one piece. `step` is also its icon.
    fn step_button(self, step: &'static str, cx: &mut Context<Workspace>) -> Stateful<Div> {
        let Self { at, white, piece } = self;
        let side = if white { "white" } else { "black" };
        let id = format!("scoutfish-count-{at}-{side}-{}-{step}", piece.role);
        let (label, delta) = if step == "plus" {
            (t("Increase"), 1)
        } else {
            (t("Decrease"), -1)
        };
        icon_mini_button(step, label.into(), id, false, false, true)
            .h(px(22.))
            .on_click(cx.listener(move |view, _, _, cx| {
                let (condition, rule) = (at.condition, at.rule);
                view.scoutfish_adjust_piece_count(condition, rule, white, piece.role, delta, cx);
            }))
    }
}

/// One button for each piece that can move or be captured.
pub(super) fn piece_toggles_editor(shown: &ShownRule, cx: &mut Context<Workspace>) -> Div {
    let captured = shown.rule.rule_type == ConditionRuleType::Captured;
    let value = shown.first_value();
    let mut toggles = div().flex().items_center().gap(px(4.)).flex_wrap();
    for (piece, count) in PIECES.into_iter().zip(parse_piece_counts(value)) {
        if captured && piece.role == 'K' {
            continue;
        }
        toggles = toggles.child(piece_toggle(shown.at, piece, count > 0, cx));
    }
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(toggles.child(clear_button(shown, "toggle", &[String::new()], cx)))
        .when(captured && value.is_empty(), |d| {
            d.child(dimmed_text(t("Quiet move")))
        })
}

fn piece_toggle(
    at: RuleAt,
    piece: PieceInfo,
    selected: bool,
    cx: &mut Context<Workspace>,
) -> Stateful<Div> {
    let label = format!("{} {}", piece.symbol, piece.label);
    let id = format!("scoutfish-toggle-{at}-{}", piece.role);
    mini_button(label, id, selected, false).on_click(cx.listener(move |view, _, _, cx| {
        view.scoutfish_toggle_moved_piece(at.condition, at.rule, piece.role, cx);
    }))
}
