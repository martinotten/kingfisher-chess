//! The most played openings with each colour.

use gpui::{App, Div, Role, SharedString, Stateful, div, prelude::*, px};
use kingfisher_app::summarize_player::{OpeningTally, PlayerSummary};

use super::render_results::score_text;
use super::section;
use crate::apply_theme::Theme;
use crate::translate_text::{Language, format_integer, tr};

const COUNT_WIDTH: f32 = 56.0;

pub(super) fn render_openings(summary: &PlayerSummary, cx: &App) -> Div {
    let (theme, language) = (Theme::current(cx), Language::current(cx));
    let white = tr!(language, "player.openings.white");
    let black = tr!(language, "player.openings.black");
    let sides = [
        ("player-openings-white", white, &summary.white_openings),
        ("player-openings-black", black, &summary.black_openings),
    ];
    let sides = sides.into_iter().filter(|(_, _, rows)| !rows.is_empty());
    let sides = sides.map(|(id, title, rows)| {
        let rows = rows.iter().map(|row| render_opening(id, row, cx));
        section(id, title, theme).children(rows)
    });
    div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.md))
        .children(sides)
}

fn render_opening(side: &'static str, row: &OpeningTally, cx: &App) -> Stateful<Div> {
    let (theme, language) = (Theme::current(cx), Language::current(cx));
    let games = format_integer(language, i64::from(row.games));
    let score = score_text(language, row.tally);
    let number = |text: String| {
        div()
            .w(px(theme.grow(COUNT_WIDTH)))
            .flex_none()
            .text_right()
            .child(text)
    };
    div()
        .id(SharedString::from(format!("{side}-{}", row.name)))
        .role(Role::ListItem)
        .aria_label(format!("{}: {games}, {score}", row.name))
        .flex()
        .gap(px(theme.spacing.sm))
        .text_size(px(theme.text.sm))
        .child(div().flex_1().min_w_0().truncate().child(row.name))
        .child(number(games).text_color(theme.palette.muted_text))
        .child(number(score))
}
