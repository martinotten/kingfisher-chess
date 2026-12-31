use gpui::{Context, Div, Role, Stateful, div, prelude::*, px};
use kingfisher_app::explore_position::{MoveStats, PositionStats};

use super::render_share::{BarLook, Shares, share_bar};
use super::{ExplorePositionEvent, ExplorePositionView};
use crate::apply_theme::Theme;
use crate::translate_text::{
    Language, format_integer, format_plain_integer, format_plain_rating, tr, tr_args, tr_plural,
};

const ROW_HEIGHT: f32 = 32.0;
const MOVE_WIDTH: f32 = 52.0;
const GAMES_WIDTH: f32 = 52.0;
const RATING_WIDTH: f32 = 64.0;

#[derive(Clone, Copy)]
struct MoveRow<'a> {
    index: usize,
    item: &'a MoveStats,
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

impl ExplorePositionView {
    pub(super) fn render_moves(
        &mut self,
        language: Language,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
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
            .key_context("explorer_moves")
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
        if stats.moves.is_empty() {
            panel = panel.child(
                div()
                    .id("explore-moves-empty")
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(if stats.total == 0 {
                        tr!(language, "explore.moves.empty")
                    } else {
                        tr!(language, "explore.moves.over")
                    }),
            );
        } else {
            panel = panel.child(move_table_header(language, theme));
            for (index, item) in stats.moves.iter().enumerate() {
                let spec = MoveRow {
                    index,
                    item,
                    language,
                    theme,
                    stale,
                };
                panel = panel.child(self.move_row(spec, cx));
            }
        }
        position_panel(theme, render_summary(&stats, language, theme, stale), panel)
    }

    fn move_row(&self, spec: MoveRow<'_>, cx: &mut Context<Self>) -> Stateful<Div> {
        let item = spec.item;
        let theme = spec.theme;
        let language = spec.language;
        let active = spec.index == self.active_move;
        let mv = item.chess_move;
        let debug_id = format!("explore-move-{}", spec.index);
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
            &Shares::new(item.white_wins, item.draws, item.black_wins),
            BarLook {
                theme,
                dimmed: spec.stale,
                slot: spec.index + 1,
            },
        );
        move_row_box(debug_id, aria, active, theme)
            .on_click(cx.listener(move |view, _, _, cx| {
                view.active_move = spec.index;
                view.emit(ExplorePositionEvent::PlayMove(mv), cx);
                cx.notify();
            }))
            .child(
                fixed_cell(MOVE_WIDTH, false)
                    .text_size(px(theme.text.md))
                    .text_color(theme.palette.text)
                    .child(item.san.clone()),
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

fn move_rating_cell(item: &MoveStats, theme: Theme) -> Div {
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
        .h(px(ROW_HEIGHT))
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
    stats: &PositionStats,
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

fn summary_meta(stats: &PositionStats, language: Language) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(rating) = weighted_rating(stats) {
        parts.push(tr_args!(
            language,
            "explore.move.rating",
            "rating" => format_plain_rating(rating)
        ));
    }
    if let Some(year) = stats.moves.iter().filter_map(|item| item.last_year).max() {
        parts.push(format_plain_integer(i64::from(year)));
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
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

#[cfg(test)]
mod tests {
    use super::*;
    use shakmaty::{Chess, Move};

    fn item(rating: Option<f64>, year: Option<u16>) -> MoveStats {
        let chess = Chess::new();
        let chess_move: Move = "e2e4"
            .parse::<shakmaty::uci::UciMove>()
            .unwrap()
            .to_move(&chess)
            .unwrap();
        MoveStats {
            chess_move,
            san: "e4".into(),
            games: 1,
            white_wins: 1,
            draws: 0,
            black_wins: 0,
            average_rating: rating,
            last_year: year,
        }
    }

    #[test]
    fn summary_meta_omits_missing_values() {
        let empty = PositionStats {
            total: 0,
            moves: Vec::new(),
        };
        assert_eq!(summary_meta(&empty, Language::English), None);
        let rating_only = PositionStats {
            total: 1,
            moves: vec![item(Some(1613.4), None)],
        };
        assert_eq!(
            summary_meta(&rating_only, Language::English).as_deref(),
            Some("Ø 1613")
        );
        let both = PositionStats {
            total: 1,
            moves: vec![item(Some(1853.0), Some(2024))],
        };
        let meta = summary_meta(&both, Language::English).expect("meta");
        assert_eq!(meta, "Ø 1853 · 2024");
        assert!(!meta.contains('—'));
    }
}
