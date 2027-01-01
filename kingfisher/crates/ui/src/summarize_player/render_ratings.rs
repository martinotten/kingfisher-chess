//! The ratings of a player as a curve with its highest and latest value.

use gpui::{App, Div, Role, Stateful, canvas, div, prelude::*, px};
use kingfisher_app::summarize_player::{PlayerSummary, RatingPoint};

use super::draw_ratings::{RatingCurve, curve_line};
use super::{note, section};
use crate::apply_theme::Theme;
use crate::translate_text::{DateParts, Language, format_date, format_plain_integer, tr, tr_args};

const CURVE_HEIGHT: f32 = 120.0;

pub(super) fn render_ratings(summary: &PlayerSummary, cx: &App) -> Stateful<Div> {
    let (theme, language) = (Theme::current(cx), Language::current(cx));
    let part = section("player-ratings", tr!(language, "player.ratings"), theme);
    let Some(best) = summary.best_rating else {
        let text = tr!(language, "player.ratings.none");
        return part.child(note("player-unrated", text, theme));
    };
    let last = summary.last_rating.map(|last| {
        let rating = format_plain_integer(i64::from(last.rating));
        let day = date_text(language, last).unwrap_or_default();
        tr_args!(language, "player.ratings.last", "rating" => rating, "day" => day)
    });
    let best = best_text(language, best);
    let text = last
        .iter()
        .chain([&best])
        .cloned()
        .collect::<Vec<_>>()
        .join(" · ");
    let part = part
        .children(last.map(|last| note("player-rating-last", last, theme)))
        .child(note("player-rating-best", best, theme));
    match RatingCurve::new(&summary.ratings) {
        Some(curve) => part.child(render_curve(curve, text, theme)),
        None => part,
    }
}

fn render_curve(curve: RatingCurve, label: String, theme: Theme) -> Stateful<Div> {
    let [low, high] = curve
        .rating_range()
        .map(i64::from)
        .map(format_plain_integer);
    let [first, last] = curve.years().map(i64::from).map(format_plain_integer);
    let muted = || {
        div()
            .flex()
            .justify_between()
            .text_size(px(theme.text.xs))
            .text_color(theme.palette.muted_text)
    };
    let paint = canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            if let Some(line) = curve_line(&curve, bounds) {
                window.paint_path(line, theme.palette.accent_foreground);
            }
        },
    );
    div()
        .id("player-rating-curve")
        .debug_selector(|| "player-rating-curve".to_owned())
        .role(Role::Image)
        .aria_label(label)
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .gap(px(theme.spacing.xs))
                .h(px(CURVE_HEIGHT))
                .child(muted().flex_col().child(high).child(low))
                .child(paint.flex_1().h_full()),
        )
        .child(muted().child(first).child(last))
}

fn best_text(language: Language, best: RatingPoint) -> String {
    let rating = format_plain_integer(i64::from(best.rating));
    match date_text(language, best) {
        Some(day) => {
            tr_args!(language, "player.ratings.best", "rating" => rating, "day" => day)
        }
        None => tr_args!(language, "player.ratings.best_undated", "rating" => rating),
    }
}

/// The day of a rating, or as much of it as is known.
fn date_text(language: Language, point: RatingPoint) -> Option<String> {
    let (year, month, day) = (
        point.date / 10_000,
        point.date / 100 % 100,
        point.date % 100,
    );
    let small = |part: i32| u8::try_from(part).unwrap_or(0);
    (year > 0).then(|| {
        DateParts::new(year, small(month), small(day)).map_or_else(
            |_| format_plain_integer(i64::from(year)),
            |date| format_date(language, date),
        )
    })
}
