use gpui::{Context, Div, IntoElement, Render, Role, Stateful, Window, div, prelude::*, px};

use super::render_share::{BarLook, Shares, share_bar};
use super::{PlayedMove, PlayedMoves, PlayedMovesView};
use crate::apply_theme::Theme;
use crate::translate_text::{
    Language, format_integer, format_plain_integer, format_plain_rating, tr, tr_args, tr_plural,
};
use crate::write_moves::shown_move;

const ROW_HEIGHT: f32 = 32.0;
const MOVE_WIDTH: f32 = 52.0;
const GAMES_WIDTH: f32 = 52.0;
const RATING_WIDTH: f32 = 64.0;

#[derive(Clone, Copy)]
struct MoveRow<'a> {
    index: usize,
    item: &'a PlayedMove,
    language: Language,
    theme: Theme,
    stale: bool,
}

fn fixed_cell(width: f32, align_end: bool) -> Div {
    let cell = div().w(px(width)).flex_none().min_w_0();
    if align_end {
        cell.flex().justify_end()
    } else {
        cell.truncate()
    }
}

impl Render for PlayedMovesView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let language = Language::current(cx);
        let theme = Theme::current(cx);
        let list = div()
            .id("explore-moves")
            .debug_selector(|| "explore-moves".to_owned())
            .role(Role::List)
            .aria_label(tr!(language, "explore.moves.label"))
            .key_context("explorer_moves")
            .track_focus(&self.focus)
            .tab_index(0)
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .rounded(px(theme.radius.sm))
            .focus_visible(move |style| crate::apply_theme::apply_focus(style, &theme))
            .on_key_down(cx.listener(Self::on_key));
        let list = if self.content.moves.is_empty() {
            list.child(no_moves(self.content.total, language, theme))
        } else {
            let rows = self.content.moves.iter().enumerate();
            let rows: Vec<_> = rows
                .map(|(index, item)| {
                    let spec = MoveRow {
                        index,
                        item,
                        language,
                        theme,
                        stale: self.stale,
                    };
                    self.move_row(spec, cx)
                })
                .collect();
            list.child(move_table_header(language, theme))
                .children(rows)
        };
        let summary = render_summary(&self.content, language, theme, self.stale);
        position_panel(theme, summary, list)
    }
}

fn no_moves(total: u64, language: Language, theme: Theme) -> Stateful<Div> {
    let text = if total == 0 {
        tr!(language, "explore.moves.empty")
    } else {
        tr!(language, "explore.moves.over")
    };
    div()
        .id("explore-moves-empty")
        .role(Role::Status)
        .aria_label(text)
        .text_size(px(theme.text.sm))
        .text_color(theme.palette.muted_text)
        .child(text)
}

impl PlayedMovesView {
    fn move_row(&self, spec: MoveRow<'_>, cx: &mut Context<Self>) -> Stateful<Div> {
        let item = spec.item;
        let theme = spec.theme;
        let language = spec.language;
        let active = spec.index == self.active;
        let index = spec.index;
        let debug_id = format!("explore-move-{index}");
        let games_text = tr_args!(
            language,
            "explore.move.games",
            "count" => format_integer(language, item.games.min(i64::MAX as u64) as i64)
        );
        let aria = tr_args!(
            language,
            "explore.move.aria",
            "move" => item.san.clone(),
            "games" => games_text
        );
        let bar = share_bar(
            language,
            &Shares::new(item.white, item.draws, item.black),
            BarLook {
                theme,
                dimmed: spec.stale,
                slot: spec.index + 1,
            },
        );
        move_row_box(debug_id, aria, active, theme)
            .on_click(cx.listener(move |view, _, _, cx| {
                view.choose(index, cx);
            }))
            .child(
                fixed_cell(MOVE_WIDTH, false)
                    .text_size(px(theme.text.md))
                    .text_color(theme.palette.text)
                    .child(shown_move(&item.san, cx)),
            )
            .child(
                fixed_cell(GAMES_WIDTH, true)
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(games_text),
            )
            .child(div().flex_1().min_w_0().child(bar))
            .child(move_rating_cell(item, theme))
    }
}

fn move_rating_cell(item: &PlayedMove, theme: Theme) -> Div {
    let cell = fixed_cell(RATING_WIDTH, true)
        .text_size(px(theme.text.xs))
        .text_color(theme.palette.muted_text);
    match item.average_rating {
        Some(rating) => cell.child(format_plain_rating(rating)),
        None => cell,
    }
}

fn position_panel(theme: Theme, summary: Stateful<Div>, panel: Stateful<Div>) -> Stateful<Div> {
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

fn move_row_box(debug_id: String, aria: String, active: bool, theme: Theme) -> Stateful<Div> {
    div()
        .id(debug_id.clone())
        .debug_selector(move || debug_id)
        .role(Role::Button)
        .aria_label(aria)
        .aria_selected(active)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme.spacing.xs))
        .w_full()
        .min_w_0()
        .h(px(theme.grow(ROW_HEIGHT)))
        .px(px(theme.spacing.xs))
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
            theme.palette.panel
        })
        .cursor_pointer()
        .hover(move |style| style.bg(theme.palette.panel_hover))
}

fn move_table_header(language: Language, theme: Theme) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme.spacing.xs))
        .w_full()
        .min_w_0()
        .px(px(theme.spacing.xs))
        .text_size(px(theme.text.xs))
        .text_color(theme.palette.muted_text)
        .child(fixed_cell(MOVE_WIDTH, false).child(tr!(language, "explore.column.move")))
        .child(fixed_cell(GAMES_WIDTH, true).child(tr!(language, "find.column.games")))
        .child(div().flex_1().min_w_0())
        .child(fixed_cell(RATING_WIDTH, true).child(tr!(language, "find.column.average_elo")))
}

fn render_summary(
    stats: &PlayedMoves,
    language: Language,
    theme: Theme,
    stale: bool,
) -> Stateful<Div> {
    let shares = Shares::from_moves(&stats.moves);
    let mut top = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(theme.spacing.sm))
        .w_full()
        .min_w_0()
        .child(
            div()
                .text_size(px(theme.text.md))
                .text_color(theme.palette.text)
                .child(tr_plural!(
                    language,
                    "explore.total.one",
                    "explore.total.other",
                    stats.total
                )),
        );
    if let Some(meta) = summary_meta(stats, language) {
        top = top.child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.muted_text)
                .child(meta),
        );
    }
    div()
        .id("explore-summary")
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w_full()
        .min_w_0()
        .opacity(if stale { 0.55 } else { 1.0 })
        .child(top)
        .when(!shares.is_empty(), |summary| {
            summary.child(share_bar(
                language,
                &shares,
                BarLook {
                    theme,
                    dimmed: stale,
                    slot: 0,
                },
            ))
        })
}

fn summary_meta(stats: &PlayedMoves, language: Language) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(rating) = weighted_rating(stats) {
        parts.push(tr_args!(
            language,
            "explore.move.rating",
            "rating" => format_plain_rating(rating)
        ));
    }
    if let Some(year) = stats.last_year {
        parts.push(format_plain_integer(i64::from(year)));
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

fn weighted_rating(stats: &PlayedMoves) -> Option<f64> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use shakmaty::uci::UciMove;

    #[test]
    fn the_summary_leaves_out_what_is_unknown() {
        let uci = UciMove::from_ascii(b"e2e4").expect("uci");
        let item = |average_rating, games| PlayedMove {
            chess_move: uci.to_move(&shakmaty::Chess::new()).expect("legal"),
            san: "e4".into(),
            games,
            white: games,
            draws: 0,
            black: 0,
            average_rating,
        };
        let meta = |moves, last_year| {
            let content = PlayedMoves {
                total: 1,
                last_year,
                moves,
            };
            summary_meta(&content, Language::English)
        };
        assert_eq!(meta(Vec::new(), None), None);
        assert_eq!(
            meta(vec![item(None, 1)], Some(2024)).as_deref(),
            Some("2024")
        );
        let weighted = vec![item(Some(1600.0), 3), item(Some(2000.0), 1), item(None, 9)];
        assert_eq!(meta(weighted, None).as_deref(), Some("Ø 1700"));
        let both = meta(vec![item(Some(1853.4), 1)], Some(2024));
        assert_eq!(both.as_deref(), Some("Ø 1853 · 2024"));
    }
}
