//! Column geometry and header of the games table.

use gpui::{Context, Div, Stateful, div, prelude::*, px, transparent_black};
use kingfisher_app::find_games::{FindGamesState, GameRow, GameSort};

use super::super::render_table::{Align, SortHeadSpec, cell_box, header_cell_box, sort_direction};
use super::super::{FindGamesEvent, FindGamesView};
use super::format_game_labels::{column_label, sort_column};
use crate::apply_theme::Theme;
use crate::translate_text::{Language, format_plain_integer};

#[derive(Clone, Copy)]
struct ColumnSpec {
    id: &'static str,
    width: f32,
    align: Align,
    sort: Option<GameSort>,
}

fn column_specs() -> [ColumnSpec; 7] {
    [
        ColumnSpec {
            id: "id",
            width: 56.0,
            align: Align::Numeric,
            sort: Some(GameSort::Id),
        },
        ColumnSpec {
            id: "white",
            width: 0.0,
            align: Align::Text,
            sort: Some(GameSort::WhiteElo),
        },
        ColumnSpec {
            id: "black",
            width: 0.0,
            align: Align::Text,
            sort: Some(GameSort::BlackElo),
        },
        ColumnSpec {
            id: "event",
            width: 0.0,
            align: Align::Text,
            sort: None,
        },
        ColumnSpec {
            id: "result",
            width: 64.0,
            align: Align::Text,
            sort: None,
        },
        ColumnSpec {
            id: "date",
            width: 96.0,
            align: Align::Text,
            sort: Some(GameSort::Date),
        },
        ColumnSpec {
            id: "plies",
            width: 56.0,
            align: Align::Numeric,
            sort: Some(GameSort::PlyCount),
        },
    ]
}

pub(super) fn render_header(
    view: &FindGamesView,
    state: &FindGamesState,
    cx: &mut Context<FindGamesView>,
) -> Stateful<Div> {
    let theme = Theme::current(cx);
    let mut header = div()
        .id("find-games-header")
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme.spacing.xs))
        .w_full()
        .min_w_0()
        .px(px(theme.spacing.xs))
        .border_1()
        .border_color(transparent_black());
    for spec in column_specs() {
        let head_id = format!("find-head-{}", spec.id);
        header = header.child(
            view.header_cell(state, spec, cx)
                .debug_selector(move || head_id),
        );
    }
    header
}

impl FindGamesView {
    fn header_cell(&self, state: &FindGamesState, spec: ColumnSpec, cx: &mut Context<Self>) -> Div {
        let language = Language::current(cx);
        let theme = Theme::current(cx);
        let cell = header_cell_box(theme.grow(spec.width), spec.align);
        if let Some(sort) = spec.sort {
            let active = state.order().sort == sort;
            let direction = state.order().direction;
            let (_, next) = sort_direction(active, direction);
            let id = format!("find-sort-{sort:?}");
            return cell.child(self.sort_head(
                SortHeadSpec {
                    id,
                    label: column_label(language, sort_column(sort)).to_owned(),
                    active,
                    direction,
                    align: spec.align,
                    event: FindGamesEvent::Sort(sort, next),
                },
                cx,
            ));
        }
        cell.text_size(px(theme.text.xs))
            .text_color(theme.palette.muted_text)
            .child(column_label(language, spec.id))
    }
}

pub(super) struct GameCellText<'a> {
    pub(super) row: &'a GameRow,
    pub(super) white: String,
    pub(super) black: String,
    pub(super) result: String,
    pub(super) date: String,
    pub(super) plies: String,
}

pub(super) fn game_cells(parts: GameCellText<'_>, theme: Theme) -> Vec<Div> {
    let id = format_plain_integer(parts.row.id.0.min(i64::MAX as u64) as i64);
    let event = parts.row.event.clone().unwrap_or_default();
    let values = [
        id,
        parts.white,
        parts.black,
        event,
        parts.result,
        parts.date,
        parts.plies,
    ];
    let row_id = parts.row.id.0;
    column_specs()
        .into_iter()
        .zip(values)
        .map(|(spec, value)| {
            let debug_id = format!("find-cell-{row_id}-{}", spec.id);
            cell_box(theme.grow(spec.width), spec.align)
                .debug_selector(move || debug_id)
                .child(value)
        })
        .collect()
}
