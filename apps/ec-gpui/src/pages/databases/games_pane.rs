//! Games tab of an opened database: filters, selection actions and the list.

use super::widgets::{action_button, centered_message, danger_action_button, dimmed_text};
use super::{DatabaseViewState, alert_box, format_number, scaled_layout};
use crate::Workspace;
use crate::i18n::text as t;
use crate::theme;
use crate::ui::{card, icon_button};
use ec_db::GameSort;
use gpui::{Context, Div, Stateful, div, prelude::*, px, uniform_list};
use std::ops::Range;

impl Workspace {
    pub(super) fn database_games_pane(
        &self,
        view: &DatabaseViewState,
        cx: &mut Context<Self>,
    ) -> Div {
        let table = card()
            .flex_1()
            .min_h_0()
            .flex_col()
            .overflow_hidden()
            .child(self.games_header(view, cx))
            .child(self.games_list(view, cx))
            .child(self.games_pages(view, cx));
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap(px(6.))
            .child(self.games_filters(view, cx))
            .child(games_count_row(view, cx))
            .child(table)
    }

    fn games_header(&self, view: &DatabaseViewState, cx: &mut Context<Self>) -> Div {
        let text = |label: &'static str, width: Option<f32>| {
            self.header_cell(t(label).to_string(), width.is_none(), width, false)
        };
        let mut sorted = |id, label, sort: GameSort, width: Option<f32>| {
            self.sort_header_cell(
                id,
                label,
                view.games_sort == sort,
                &view.games_direction,
                width.is_none(),
                width,
                false,
                cx,
                move |view, cx| view.database_sort_games(sort.clone(), cx),
            )
        };
        div()
            .flex()
            .items_center()
            .h(px(scaled_layout(32.)))
            .px(px(6.))
            .gap(px(4.))
            .flex_none()
            .border_b_1()
            .border_color(theme::border())
            .bg(theme::background())
            // Space for the checkboxes.
            .child(div().w(px(scaled_layout(24.))).flex_none())
            .child(sorted("db-sort-white", "White", GameSort::WhiteElo, None))
            .child(sorted("db-sort-black", "Black", GameSort::BlackElo, None))
            .child(sorted("db-sort-date", "Date", GameSort::Date, Some(78.)))
            .child(text("Result", Some(48.)))
            .child(text("Event", None))
            .child(sorted(
                "db-sort-plies",
                "Plies",
                GameSort::PlyCount,
                Some(42.),
            ))
            .child(text("Site", None))
    }

    fn games_list(&self, view: &DatabaseViewState, cx: &mut Context<Self>) -> Div {
        if view.games.is_empty() {
            return centered_message(if view.games_loading {
                t("Loading…")
            } else {
                t("No games found")
            });
        }
        let rows = cx.processor(|this, range: Range<usize>, _, cx| this.game_rows(range, cx));
        let list = uniform_list("db-games-list", view.games.len(), rows)
            .size_full()
            .track_scroll(&self.databases.game_scroll);
        div()
            .relative()
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(list)
            .when(crate::perf::enabled(), |d| {
                d.child(crate::perf::scroll_bounds_probe())
            })
    }

    fn game_rows(&self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let Some(view) = self.databases.view.as_ref() else {
            return Vec::new();
        };
        range
            .filter_map(|index| {
                let game = view.games.get(index)?;
                let selected = view.selected_game == Some(index);
                let checked = view.games_selection.ids.contains(&game.id);
                Some(self.database_game_row(index, game, selected, checked, cx))
            })
            .collect()
    }

    fn games_pages(&self, view: &DatabaseViewState, cx: &mut Context<Self>) -> Div {
        let total = games_total(view).max(0);
        let page_size = view.games_page_size.max(1);
        let pages = ((total + page_size - 1) / page_size).max(1);
        self.pagination_bar(view.games_page, pages, total, page_size, view.tab, cx)
    }
}

fn games_total(view: &DatabaseViewState) -> i32 {
    view.games_count.unwrap_or(view.games.len() as i32)
}

fn games_count_row(view: &DatabaseViewState, cx: &mut Context<Workspace>) -> Div {
    let count = format!("{} {}", format_number(games_total(view)), t("games"));
    let count = dimmed_text(count)
        .flex()
        .items_center()
        .gap(px(6.))
        .when(view.games_loading, |d| d.child(t("Loading…")));
    let mut actions = div()
        .flex()
        .items_center()
        .gap(px(4.))
        .flex_wrap()
        .content_start();
    let selected = view.games_selection.ids.len();
    if selected > 0 {
        actions = with_selection_actions(actions, selected, cx);
    }
    let select_all = Workspace::database_select_all_matching;
    let select_all = action_button("Select all matching", "db-select-all", cx, select_all);
    let error = (!view.games_error.is_empty()).then(|| {
        let message = view.games_error.clone();
        alert_box(message, theme::danger(), Some("alert-triangle"))
    });
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .flex_wrap()
        .content_start()
        .px(px(2.))
        .child(count)
        .child(actions.child(compact(select_all)))
        .children(error)
}

fn with_selection_actions(row: Div, selected: usize, cx: &mut Context<Workspace>) -> Div {
    let export = Workspace::database_export_selection_picker;
    let copy = Workspace::database_copy_selection_dialog;
    let delete = Workspace::database_delete_selection_dialog;
    let label = dimmed_text(format!("{selected} {}", t("selected"))).text_color(theme::text());
    let clear = icon_button("db-clear-selection", "x", "Clear selection", false, 24.)
        .debug_selector(|| "db-clear-selection".into())
        .on_click(cx.listener(|view, _, _, cx| view.database_clear_selection(cx)));
    let export = action_button("Export to PGN", "db-export-selection", cx, export);
    let copy = action_button("Copy to database…", "db-copy-selection", cx, copy);
    let delete = danger_action_button("Delete selected", "db-delete-selection", cx, delete);
    row.child(label)
        .child(clear)
        .children([export, copy, delete].map(compact))
}

/// Shrinks a button to the height of the count row.
fn compact(button: Stateful<Div>) -> Stateful<Div> {
    button.h(px(26.)).px(px(8.))
}
