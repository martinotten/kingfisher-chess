use gpui::{Context, Role, Stateful, div, prelude::*, px, relative};
use kingfisher_app::explore_position::{MoveStats, PositionStats};

use super::{ExplorePositionEvent, ExplorePositionView};
use crate::apply_theme::Theme;
use crate::translate_text::{Language, format_integer, format_number, tr, tr_args, tr_plural};

struct Shares {
    total: u64,
    white: u64,
    draws: u64,
    black: u64,
}

impl Shares {
    fn new(white: u64, draws: u64, black: u64) -> Self {
        Self {
            total: white.saturating_add(draws).saturating_add(black),
            white,
            draws,
            black,
        }
    }

    fn from_moves(moves: &[MoveStats]) -> Self {
        Self::new(
            moves.iter().map(|item| item.white_wins).sum(),
            moves.iter().map(|item| item.draws).sum(),
            moves.iter().map(|item| item.black_wins).sum(),
        )
    }
}

#[derive(Clone, Copy)]
struct MoveRow<'a> {
    index: usize,
    item: &'a MoveStats,
    language: Language,
    theme: Theme,
    stale: bool,
}

fn segment(theme: Theme, color: gpui::Rgba, share: f32) -> gpui::Div {
    div()
        .h_full()
        .w(relative(share.clamp(0.0, 1.0)))
        .bg(color)
        .border_color(theme.palette.panel)
        .border_0()
}

fn share_bar(
    language: Language,
    shares: &Shares,
    theme: Theme,
    dimmed: bool,
) -> Stateful<gpui::Div> {
    let label = tr_args!(
        language, "explore.share.aria",
        "total" => format_integer(language, shares.total.min(i64::MAX as u64) as i64),
        "white" => format_integer(language, shares.white.min(i64::MAX as u64) as i64),
        "draws" => format_integer(language, shares.draws.min(i64::MAX as u64) as i64),
        "black" => format_integer(language, shares.black.min(i64::MAX as u64) as i64)
    );
    let total = shares.total.max(1) as f32;
    div()
        .id((
            "explore-share",
            shares
                .total
                .wrapping_mul(31)
                .wrapping_add(shares.white)
                .wrapping_mul(31)
                .wrapping_add(shares.draws)
                .wrapping_mul(31)
                .wrapping_add(shares.black),
        ))
        .aria_label(label)
        .flex()
        .flex_row()
        .w_full()
        .h(px(10.0))
        .rounded(px(theme.radius.full))
        .overflow_hidden()
        .bg(theme.palette.panel_hover)
        .opacity(if dimmed { 0.5 } else { 1.0 })
        .child(segment(
            theme,
            theme.palette.text,
            shares.white as f32 / total,
        ))
        .child(segment(
            theme,
            theme.palette.muted_text,
            shares.draws as f32 / total,
        ))
        .child(segment(
            theme,
            theme.palette.accent,
            shares.black as f32 / total,
        ))
}

fn result_counts(theme: Theme, shares: &Shares, language: Language, dimmed: bool) -> gpui::Div {
    let text_color = if dimmed {
        theme.palette.muted_text
    } else {
        theme.palette.text
    };
    let white = format_integer(language, shares.white.min(i64::MAX as u64) as i64);
    let draws = format_integer(language, shares.draws.min(i64::MAX as u64) as i64);
    let black = format_integer(language, shares.black.min(i64::MAX as u64) as i64);
    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .gap(px(theme.spacing.sm))
        .text_size(px(theme.text.xs))
        .text_color(text_color)
        .child(tr_args!(language, "explore.result.white", "count" => white))
        .child(tr_args!(language, "explore.result.draw", "count" => draws))
        .child(tr_args!(language, "explore.result.black", "count" => black))
}

impl ExplorePositionView {
    pub(super) fn render_moves(
        &mut self,
        language: Language,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let Some(state) = self.displayed.clone() else {
            return div().id("explore-moves-missing");
        };
        let stats = state.visible_stats().cloned().unwrap_or_default();
        let stale = state.is_stale();
        let mut panel = div()
            .id("explore-moves")
            .debug_selector(|| "explore-moves".to_owned())
            .role(Role::List)
            .aria_label(tr!(language, "explore.moves.label"))
            .track_focus(&self.moves_focus)
            .tab_index(0)
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .rounded(px(theme.radius.sm))
            .focus(move |style| crate::apply_theme::apply_focus(style, &theme))
            .on_key_down(cx.listener(Self::on_panel_key));
        for (index, item) in stats.moves.iter().enumerate() {
            let row = self.move_row(
                MoveRow {
                    index,
                    item,
                    language,
                    theme,
                    stale,
                },
                cx,
            );
            panel = panel.child(row);
        }
        if stats.moves.is_empty() {
            panel = panel.child(
                div()
                    .id("explore-moves-empty")
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "explore.moves.empty")),
            );
        }
        position_panel(theme, render_summary(&stats, language, theme, stale), panel)
    }

    fn move_row(&self, spec: MoveRow<'_>, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let index = spec.index;
        let item = spec.item;
        let language = spec.language;
        let theme = spec.theme;
        let active = index == self.active_move;
        let mv = item.chess_move;
        let debug_id = format!("explore-move-{index}");
        let header = move_row_header(language, item, theme);
        let games_text = format_integer(language, item.games.min(i64::MAX as u64) as i64);
        let aria = tr_args!(language, "explore.move.aria", "move" => item.san.clone(), "games" => games_text);
        move_row_box(debug_id, aria, active, theme)
            .on_click(cx.listener(move |view, _, _, cx| {
                view.active_move = index;
                view.emit(ExplorePositionEvent::PlayMove(mv), cx);
                cx.notify();
            }))
            .child(header)
            .child(share_bar(
                language,
                &Shares::new(item.white_wins, item.draws, item.black_wins),
                theme,
                spec.stale,
            ))
            .child(move_row_meta(language, item, theme, spec.stale))
    }
}

fn position_panel(
    theme: Theme,
    summary: Stateful<gpui::Div>,
    panel: Stateful<gpui::Div>,
) -> Stateful<gpui::Div> {
    div()
        .id("explore-position-panel")
        .debug_selector(|| "explore-position-panel".to_owned())
        .flex()
        .flex_col()
        .gap(px(theme.spacing.sm))
        .w_full()
        .min_w_0()
        .child(summary)
        .child(panel)
}

fn move_row_box(debug_id: String, aria: String, active: bool, theme: Theme) -> Stateful<gpui::Div> {
    div()
        .id(debug_id.clone())
        .debug_selector(move || debug_id)
        .role(Role::Button)
        .aria_label(aria)
        .aria_selected(active)
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w_full()
        .min_w_0()
        .p(px(theme.spacing.sm))
        .rounded(px(theme.radius.xs))
        .bg(if active {
            theme.palette.panel_hover
        } else {
            theme.palette.panel
        })
        .border_1()
        .border_color(if active {
            theme.palette.accent
        } else {
            theme.palette.border
        })
        .cursor_pointer()
        .hover(move |style| style.bg(theme.palette.panel_hover))
}

fn move_row_header(language: Language, item: &MoveStats, theme: Theme) -> gpui::Div {
    let games_text = format_integer(language, item.games.min(i64::MAX as u64) as i64);
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(theme.spacing.sm))
        .min_w_0()
        .child(
            div()
                .flex_none()
                .text_size(px(theme.text.md))
                .text_color(theme.palette.text)
                .child(item.san.clone()),
        )
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.muted_text)
                .child(tr_args!(language, "explore.move.games", "count" => games_text)),
        )
}

fn move_row_meta(language: Language, item: &MoveStats, theme: Theme, stale: bool) -> gpui::Div {
    let rating = item.average_rating.map_or_else(
        || tr!(language, "explore.unknown").to_owned(),
        |value| format_number(language, value, 0),
    );
    let year = item.last_year.map_or_else(
        || tr!(language, "explore.unknown").to_owned(),
        |value| format_integer(language, i64::from(value)),
    );
    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(theme.spacing.sm))
        .child(result_counts(
            theme,
            &Shares::new(item.white_wins, item.draws, item.black_wins),
            language,
            stale,
        ))
        .child(
            div()
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.muted_text)
                .child(tr_args!(language, "explore.move.meta", "rating" => rating, "year" => year)),
        )
}

fn render_summary(
    stats: &PositionStats,
    language: Language,
    theme: Theme,
    stale: bool,
) -> Stateful<gpui::Div> {
    let shares = Shares::from_moves(&stats.moves);
    let rating = weighted_rating(stats).map_or_else(
        || tr!(language, "explore.unknown").to_owned(),
        |value| format_number(language, value, 0),
    );
    let year = stats
        .moves
        .iter()
        .filter_map(|item| item.last_year)
        .max()
        .map_or_else(
            || tr!(language, "explore.unknown").to_owned(),
            |value| format_integer(language, i64::from(value)),
        );
    div()
        .id("explore-summary")
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w_full()
        .min_w_0()
        .opacity(if stale { 0.55 } else { 1.0 })
        .child(
            div()
                .text_size(px(theme.text.md))
                .text_color(theme.palette.text)
                .child(tr_plural!(language, "explore.total.one", "explore.total.other", stats.total)),
        )
        .child(share_bar(language, &shares, theme, stale))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(theme.spacing.sm))
                .child(result_counts(theme, &shares, language, stale))
                .child(
                    div()
                        .text_size(px(theme.text.xs))
                        .text_color(theme.palette.muted_text)
                        .child(tr_args!(language, "explore.move.meta", "rating" => rating, "year" => year)),
                ),
        )
}

fn weighted_rating(stats: &PositionStats) -> Option<f64> {
    let mut sum = 0.0;
    let mut games = 0.0;
    for item in &stats.moves {
        if let Some(rating) = item.average_rating {
            sum += rating * item.games as f64;
            games += item.games as f64;
        }
    }
    (games > 0.0).then_some(sum / games)
}
