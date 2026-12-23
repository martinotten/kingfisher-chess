//! Stats tab of the Database panel: how often each move was played and how
//! the games ended.

use super::panel_state::{DatabasePanelState, DbPanelSource, DbPanelTab};
use super::widgets::dimmed_text;
use crate::Workspace;
use crate::i18n::text as t;
use crate::theme;
use ec_accounts::PositionMove;
use ec_db::PositionStats;
use gpui::{Context, Div, Rgba, Role, Stateful, Window, div, prelude::*, px, relative};

const MOVE_WIDTH: f32 = 92.;
const TOTAL_WIDTH: f32 = 132.;

/// A move and the games it was played in. The move `*` stands for games that
/// ended in the position.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct OpeningRow {
    pub(super) move_: String,
    pub(super) total: f64,
    pub(super) white: f64,
    pub(super) draw: f64,
    pub(super) black: f64,
}

impl OpeningRow {
    fn is_game_end(&self) -> bool {
        self.move_ == "*"
    }
}

impl DatabasePanelState {
    /// The number of matching games shown in the panel header.
    pub(super) fn match_count(&self) -> f64 {
        if self.source != DbPanelSource::Local {
            let total = openings_total(&self.explorer_openings).total;
            return total.max(self.explorer_games.len() as f64);
        }
        if self.tab == DbPanelTab::Games {
            return match self.games_count {
                Some(count) => count.max(0) as f64,
                None => self.games.len() as f64,
            };
        }
        let total: f64 = self.stats.iter().map(|stat| stat.total.max(0) as f64).sum();
        total.max(self.stats_games_len as f64)
    }
}

impl Workspace {
    pub(super) fn panel_stats_table(
        &self,
        rows: &[OpeningRow],
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let total = openings_total(rows);
        let mut list = div()
            .id("db-panel-stats-rows")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        for row in rows.iter().enumerate() {
            let percentage = opening_percentage(row.1.total, total.total);
            list = list.child(self.panel_opening(row, percentage, cx));
        }
        table_frame("db-panel-stats")
            .child(stats_header())
            .child(list)
            .child(stats_total(&total))
    }

    fn panel_opening(
        &self,
        (index, row): (usize, &OpeningRow),
        percentage: f64,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let view = opening_row(index, row, self.panel_move_text(row), percentage);
        if row.is_game_end() {
            return view;
        }
        let mv = row.move_.clone();
        view.on_click(cx.listener(move |view, _, window, cx| {
            view.play_opening(&mv, window, cx);
        }))
    }

    fn play_opening(&mut self, mv: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        self.play(mv, cx);
    }

    fn panel_move_text(&self, row: &OpeningRow) -> String {
        if row.is_game_end() {
            t("Game end").to_string()
        } else if self.notation_symbols() {
            crate::pages::board::add_piece_symbol(&row.move_)
        } else {
            row.move_.clone()
        }
    }
}

/// Border and background of the panel's tables. `id` is also the debug
/// selector.
pub(super) fn table_frame(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .min_w_0()
        .rounded(px(theme::RADIUS_SM))
        .border_1()
        .border_color(theme::border())
        .bg(theme::surface())
        .overflow_hidden()
}

fn stats_header() -> Div {
    div()
        .flex()
        .items_center()
        .h(px(32.))
        .px(px(6.))
        .gap(px(6.))
        .flex_none()
        .border_b_1()
        .border_color(theme::border())
        .bg(theme::background())
        .text_size(px(theme::scaled_font(theme::FONT_XS)))
        .font_weight(theme::WEIGHT_MEDIUM)
        .text_color(theme::dimmed())
        .child(div().w(px(MOVE_WIDTH)).flex_none().child(t("Move")))
        .child(div().w(px(TOTAL_WIDTH)).flex_none().child(t("Games")))
        .child(div().flex_1().min_w_0().child(t("Results")))
}

fn opening_row(index: usize, row: &OpeningRow, shown: String, percentage: f64) -> Stateful<Div> {
    let playable = !row.is_game_end();
    let count = format_count(row.total);
    let label = format!("{shown} {count}");
    let games = div()
        .w(px(TOTAL_WIDTH))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(4.))
        .child(dimmed_text(format_opening_percentage(percentage)))
        .child(div().flex_1().min_w_0().text_right().child(count));
    div()
        .id(("db-panel-opening", index))
        .debug_selector(move || format!("db-panel-opening-{index}"))
        .role(Role::Row)
        .aria_label(label)
        .tab_index(0)
        .focus(|s| s.border_1().border_color(theme::focus_ring()))
        .flex()
        .items_center()
        .h(px(34.))
        .px(px(6.))
        .gap(px(6.))
        .border_b_1()
        .border_color(theme::border_subtle())
        .text_size(px(theme::scaled_font(theme::FONT_SM)))
        .text_color(theme::text())
        .when(playable, |d| {
            d.cursor_pointer().hover(|s| s.bg(theme::surface_hover()))
        })
        .child(
            div()
                .w(px(MOVE_WIDTH))
                .flex_none()
                .min_w_0()
                .truncate()
                .child(shown)
                .when(!playable, |d| d.italic()),
        )
        .child(games)
        .child(div().flex_1().min_w_0().child(results_bar(row)))
}

fn stats_total(total: &OpeningRow) -> Stateful<Div> {
    div()
        .id("db-panel-stats-total")
        .debug_selector(|| "db-panel-stats-total".into())
        .flex()
        .items_center()
        .h(px(36.))
        .px(px(6.))
        .gap(px(6.))
        .flex_none()
        .border_t_1()
        .border_color(theme::border())
        .bg(theme::surface())
        .text_size(px(theme::scaled_font(theme::FONT_SM)))
        .font_weight(theme::WEIGHT_BOLD)
        .text_color(theme::text_bright())
        .child(div().w(px(MOVE_WIDTH)).flex_none().child(t("Total")))
        .child(
            div()
                .w(px(TOTAL_WIDTH))
                .flex_none()
                .flex()
                .justify_end()
                .child(format_count(total.total)),
        )
        .child(div().flex_1().min_w_0().child(results_bar(total)))
}

/// Stacked bar of the white wins, draws and black wins.
fn results_bar(row: &OpeningRow) -> Div {
    let (white, draw, black) = (row.white, row.draw, row.black);
    let Some(percentages) = result_percentages(white, draw, black) else {
        return div()
            .text_size(px(theme::scaled_font(theme::FONT_SM)))
            .text_color(theme::dimmed())
            .child("—");
    };
    let fractions = result_bar_fractions(white, draw, black);
    let bright = theme::text_bright();
    let sections = [
        (
            (fractions.0, percentages.0),
            (gpui::rgb(theme::WHITE), gpui::rgb(theme::DARK_9)),
        ),
        ((fractions.1, percentages.1), (theme::chart_draw(), bright)),
        ((fractions.2, percentages.2), (gpui::rgb(0x000000), bright)),
    ];
    div()
        .flex()
        .items_center()
        .h(px(16.))
        .w_full()
        .rounded(px(theme::RADIUS_SM))
        .overflow_hidden()
        .bg(theme::surface_hover())
        .children(
            sections
                .into_iter()
                .filter(|((fraction, _), _)| *fraction > 0.0)
                .map(|(share, colors)| results_section(share, colors)),
        )
}

fn results_section(
    (fraction, percent): (f32, f64),
    (background, label_color): (Rgba, Rgba),
) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .h_full()
        .min_w(px(0.))
        .overflow_hidden()
        .bg(background)
        .w(relative(fraction))
        .when(percent > 10.0, |section| {
            section.child(
                div()
                    .text_size(px(theme::scaled_font(10.)))
                    .font_weight(theme::WEIGHT_MEDIUM)
                    .text_color(label_color)
                    .child(format_result_label(percent)),
            )
        })
}

pub(super) fn opening_rows_from_positions(stats: &[PositionStats]) -> Vec<OpeningRow> {
    stats
        .iter()
        .map(|stat| OpeningRow {
            move_: stat.move_.clone(),
            total: stat.total.max(0) as f64,
            white: stat.white.max(0) as f64,
            draw: stat.draw.max(0) as f64,
            black: stat.black.max(0) as f64,
        })
        .collect()
}

pub(super) fn opening_rows_from_explorer(moves: &[PositionMove]) -> Vec<OpeningRow> {
    moves
        .iter()
        .map(|mv| OpeningRow {
            move_: mv.san.clone(),
            total: mv.white + mv.black + mv.draws,
            white: mv.white,
            draw: mv.draws,
            black: mv.black,
        })
        .collect()
}

pub(super) fn openings_total(rows: &[OpeningRow]) -> OpeningRow {
    // `sum` would return -0 for no rows, which is shown as "-0".
    let sum = |count: fn(&OpeningRow) -> f64| rows.iter().map(count).fold(0., |a, b| a + b);
    OpeningRow {
        move_: "Total".into(),
        total: sum(|row| row.total),
        white: sum(|row| row.white),
        draw: sum(|row| row.draw),
        black: sum(|row| row.black),
    }
}

/// Percentage of games for a move (`total / grandTotal * 100`, 0 when the
/// position has no games). Mirrors React's `OpeningsTable`.
pub(super) fn opening_percentage(total: f64, grand_total: f64) -> f64 {
    if grand_total > 0.0 {
        total / grand_total * 100.0
    } else {
        0.0
    }
}

pub(super) fn format_opening_percentage(percent: f64) -> String {
    format!("{percent:.0}%")
}

/// White/draw/black percentages of a stacked results bar; `None` when there
/// are no games (React renders a dimmed em dash).
pub(super) fn result_percentages(white: f64, draw: f64, black: f64) -> Option<(f64, f64, f64)> {
    let total = white + draw + black;
    if total <= 0.0 || !total.is_finite() {
        return None;
    }
    Some((
        white / total * 100.0,
        draw / total * 100.0,
        black / total * 100.0,
    ))
}

pub(super) fn result_bar_fractions(white: f64, draw: f64, black: f64) -> (f32, f32, f32) {
    let Some((w, d, b)) = result_percentages(white, draw, black) else {
        return (0.0, 0.0, 0.0);
    };
    ((w / 100.0) as f32, (d / 100.0) as f32, (b / 100.0) as f32)
}

pub(super) fn format_result_label(percent: f64) -> String {
    format!("{percent:.1}%")
}

fn format_grouped_i64(value: i64) -> String {
    let negative = value < 0;
    let digits = value.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if negative { format!("-{out}") } else { out }
}

/// JavaScript `Intl.NumberFormat()`-style count formatting used by React's
/// `formatNumber` (grouped integer part; up to 3 fraction digits).
pub(super) fn format_count(value: f64) -> String {
    if !value.is_finite() {
        return "0".to_string();
    }
    let value = if value == 0.0 { 0.0 } else { value };
    let rounded = value.round();
    if (value - rounded).abs() < 1e-9 {
        return format_grouped_i64(rounded as i64);
    }
    let negative = value < 0.0;
    let abs = value.abs();
    let whole = abs.trunc() as i64;
    let fraction = format!("{:.3}", abs - abs.trunc());
    let fraction = fraction
        .trim_start_matches('0')
        .trim_end_matches('0')
        .trim_end_matches('.');
    let sign = if negative { "-" } else { "" };
    format!("{sign}{}{}", format_grouped_i64(whole), fraction)
}
