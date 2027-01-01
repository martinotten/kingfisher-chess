//! Result share bars with percentages inside each coloured segment.

use gpui::{Div, Rgba, Stateful, div, prelude::*, px, relative};

use super::PlayedMove;
use crate::apply_theme::Theme;
use crate::translate_text::{Language, format_integer, format_percent, tr_args};

pub(super) const BAR_HEIGHT: f32 = 20.0;

pub(super) struct Shares {
    total: u64,
    white: u64,
    draws: u64,
    black: u64,
}

impl Shares {
    pub(super) fn new(white: u64, draws: u64, black: u64) -> Self {
        Self {
            total: white.saturating_add(draws).saturating_add(black),
            white,
            draws,
            black,
        }
    }

    pub(super) fn from_moves(moves: &[PlayedMove]) -> Self {
        Self::new(
            moves.iter().map(|item| item.white).sum(),
            moves.iter().map(|item| item.draws).sum(),
            moves.iter().map(|item| item.black).sum(),
        )
    }

    /// Whether no counted game has a result to show.
    pub(super) fn is_empty(&self) -> bool {
        self.total == 0
    }

    fn share(&self, count: u64) -> f32 {
        count as f32 / self.total.max(1) as f32
    }

    fn percent(&self, language: Language, count: u64) -> String {
        format_percent(language, (self.share(count) * 100.0).round() as u32)
    }
}

#[derive(Clone, Copy)]
pub(super) struct BarLook {
    pub(super) theme: Theme,
    pub(super) dimmed: bool,
    pub(super) slot: usize,
}

struct SegmentSpec {
    share: f32,
    text: String,
    fill: Rgba,
    text_color: Rgba,
}

fn segment(spec: SegmentSpec, theme: Theme) -> Div {
    div()
        .h_full()
        .w(relative(spec.share.clamp(0.0, 1.0)))
        .min_w(px(22.0))
        .flex()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .px(px(1.0))
        .bg(spec.fill)
        .text_color(spec.text_color)
        .text_size(px(theme.text.xs))
        .child(spec.text)
}

fn segments(language: Language, shares: &Shares, theme: Theme) -> [SegmentSpec; 3] {
    [
        SegmentSpec {
            share: shares.share(shares.white),
            text: shares.percent(language, shares.white),
            fill: theme.palette.result_white,
            text_color: theme.palette.result_light_text,
        },
        SegmentSpec {
            share: shares.share(shares.draws),
            text: shares.percent(language, shares.draws),
            fill: theme.palette.result_draw,
            text_color: theme.palette.result_light_text,
        },
        SegmentSpec {
            share: shares.share(shares.black),
            text: shares.percent(language, shares.black),
            fill: theme.palette.result_black,
            text_color: theme.palette.result_dark_text,
        },
    ]
}

fn bar_id(shares: &Shares, slot: usize) -> u64 {
    let share_key = shares
        .total
        .wrapping_mul(31)
        .wrapping_add(shares.white)
        .wrapping_mul(31)
        .wrapping_add(shares.draws)
        .wrapping_mul(31)
        .wrapping_add(shares.black);
    share_key ^ (slot as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

pub(super) fn share_bar(language: Language, shares: &Shares, look: BarLook) -> Stateful<Div> {
    let theme = look.theme;
    let label = tr_args!(
        language, "explore.share.aria",
        "total" => format_integer(language, shares.total.min(i64::MAX as u64) as i64),
        "white" => format_integer(language, shares.white.min(i64::MAX as u64) as i64),
        "draws" => format_integer(language, shares.draws.min(i64::MAX as u64) as i64),
        "black" => format_integer(language, shares.black.min(i64::MAX as u64) as i64)
    );
    let bars = segments(language, shares, theme);
    div()
        .id(("explore-share", bar_id(shares, look.slot)))
        .aria_label(label)
        .flex()
        .flex_row()
        .w_full()
        .h(px(BAR_HEIGHT))
        .rounded(px(theme.radius.xs))
        .border_1()
        .border_color(theme.palette.result_border)
        .overflow_hidden()
        .bg(theme.palette.panel_hover)
        .opacity(if look.dimmed { 0.5 } else { 1.0 })
        .children(
            bars.into_iter()
                .filter(|spec| spec.share > 0.0)
                .map(|spec| segment(spec, theme)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shares_show_percentages_in_the_bar() {
        let shares = Shares::new(6, 4, 2);
        assert_eq!(shares.percent(Language::English, 6), "50%");
        assert_eq!(shares.percent(Language::English, 4), "33%");
        assert_eq!(shares.percent(Language::English, 2), "17%");
        assert_eq!(Shares::new(0, 0, 0).percent(Language::English, 0), "0%");
        assert_eq!(shares.percent(Language::German, 6), "50\u{202f}%");
    }
}
