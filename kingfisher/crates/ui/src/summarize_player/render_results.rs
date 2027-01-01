//! Won, drawn and lost games as bars.

use gpui::{App, Div, Role, Stateful, div, prelude::*, px, relative};
use kingfisher_app::summarize_player::{PlayerSummary, Tally};

use super::section;
use crate::apply_theme::Theme;
use crate::translate_text::{Language, format_integer, format_number, tr, tr_args};

/// Room for the longest name of a side.
const SIDE_WIDTH: f32 = 72.0;
const SCORE_WIDTH: f32 = 48.0;

pub(super) fn render_results(summary: &PlayerSummary, cx: &App) -> Stateful<Div> {
    let (theme, language) = (Theme::current(cx), Language::current(cx));
    let rows = [
        ("both", tr!(language, "player.results.both"), summary.both()),
        (
            "white",
            tr!(language, "player.results.white"),
            summary.white,
        ),
        (
            "black",
            tr!(language, "player.results.black"),
            summary.black,
        ),
    ];
    let rows = rows.map(|(id, side, tally)| render_side(id, side, tally, cx));
    section("player-results", tr!(language, "player.results"), theme).children(rows)
}

fn render_side(id: &'static str, side: &'static str, tally: Tally, cx: &App) -> Stateful<Div> {
    let (theme, language) = (Theme::current(cx), Language::current(cx));
    let results = results_text(language, tally);
    div()
        .id(id)
        .role(Role::ListItem)
        .aria_label(format!(
            "{side}: {results}, {}",
            score_text(language, tally)
        ))
        .flex()
        .items_center()
        .gap(px(theme.spacing.sm))
        .text_size(px(theme.text.sm))
        .child(div().w(px(theme.grow(SIDE_WIDTH))).flex_none().child(side))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(render_bar(tally, theme))
                .child(
                    div()
                        .text_size(px(theme.text.xs))
                        .text_color(theme.palette.muted_text)
                        .child(short_results(language, tally)),
                ),
        )
        .child(
            div()
                .w(px(theme.grow(SCORE_WIDTH)))
                .flex_none()
                .text_right()
                .child(score_text(language, tally)),
        )
}

fn render_bar(tally: Tally, theme: Theme) -> Div {
    let palette = theme.palette;
    let colours = [palette.success, palette.result_draw, palette.danger];
    let parts = shares(tally).into_iter().zip(colours);
    let parts = parts.map(|(share, colour)| div().h_full().w(relative(share)).bg(colour));
    div()
        .h(px(8.0))
        .w_full()
        .flex()
        .overflow_hidden()
        .rounded(px(theme.radius.full))
        .bg(palette.panel_hover)
        .children(parts)
}

/// Which part of the games was won, drawn and lost.
fn shares(tally: Tally) -> [f32; 3] {
    let total = tally.games().max(1) as f32;
    [tally.wins, tally.draws, tally.losses].map(|count| count as f32 / total)
}

fn results_text(language: Language, tally: Tally) -> String {
    let count = |count: u32| format_integer(language, i64::from(count));
    tr_args!(
        language,
        "player.results.counts",
        "wins" => count(tally.wins),
        "draws" => count(tally.draws),
        "losses" => count(tally.losses)
    )
}

/// Wins, draws and losses the way chess tables write them: `+5 =2 −1`.
fn short_results(language: Language, tally: Tally) -> String {
    let count = |count: u32| format_integer(language, i64::from(count));
    format!(
        "+{} ={} \u{2212}{}",
        count(tally.wins),
        count(tally.draws),
        count(tally.losses)
    )
}

/// The share of points in percent.
pub(super) fn score_text(language: Language, tally: Tally) -> String {
    let Some(score) = tally.score() else {
        return "–".to_owned();
    };
    let percent = format_number(language, score * 100.0, 0);
    tr_args!(language, "player.score", "percent" => percent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bar_and_its_caption_show_each_result() {
        let tally = Tally {
            wins: 1200,
            draws: 300,
            losses: 900,
        };
        assert_eq!(shares(tally), [0.5, 0.125, 0.375]);
        assert_eq!(
            short_results(Language::English, tally),
            "+1,200 =300 \u{2212}900"
        );
        assert_eq!(shares(Tally::default()), [0.0; 3]);
    }
}
