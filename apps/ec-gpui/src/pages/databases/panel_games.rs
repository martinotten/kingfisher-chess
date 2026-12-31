//! Games tab of the Database panel.

use super::outcome_text;
use super::panel_state::PANEL_PAGE_SIZE;
use super::panel_stats::table_frame;
use super::panel_sync::player_name;
use super::widgets::dimmed_text;
use crate::Workspace;
use crate::i18n::text as t;
use crate::theme;
use crate::ui::icon_button;
use ec_db::NormalizedGame;
use gpui::{Context, Div, Role, Stateful, div, prelude::*, px};

const DATE_WIDTH: f32 = 70.;
const RESULT_WIDTH: f32 = 44.;
const PLIES_WIDTH: f32 = 38.;

/// One page of games out of `total`.
pub(super) struct GamesPage<'a> {
    pub(super) games: &'a [NormalizedGame],
    pub(super) page: i32,
    pub(super) total: usize,
    pub(super) loading: bool,
}

impl Workspace {
    pub(super) fn panel_games_table(
        &self,
        shown: &GamesPage,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let table = table_frame("db-panel-games").child(games_header());
        let table = if shown.games.is_empty() {
            table.child(no_games(shown.loading))
        } else {
            table.child(self.panel_game_rows(shown.games, cx))
        };
        table.child(games_pagination(shown, cx))
    }

    fn panel_game_rows(&self, games: &[NormalizedGame], cx: &mut Context<Self>) -> Stateful<Div> {
        let mut list = div()
            .id("db-panel-games-rows")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        for (index, game) in games.iter().enumerate() {
            let selected = self.databases.panel.selected_game == Some(index);
            let row = game_row(index, game, selected);
            list = list.child(row.on_click(cx.listener(move |view, _, window, cx| {
                view.focus.focus(window, cx);
                view.database_panel_select_game(index, cx);
                view.database_panel_open_game(index, cx);
            })));
        }
        list
    }
}

fn games_header() -> Div {
    let cell = |label: &'static str| {
        div()
            .h_full()
            .flex()
            .items_center()
            .text_size(px(theme::scaled_font(theme::FONT_XS)))
            .font_weight(theme::WEIGHT_MEDIUM)
            .text_color(theme::dimmed())
            .child(t(label))
    };
    div()
        .flex()
        .items_center()
        .h(px(32.))
        .px(px(6.))
        .gap(px(4.))
        .flex_none()
        .border_b_1()
        .border_color(theme::border())
        .bg(theme::background())
        .child(cell("White").flex_1().min_w_0())
        .child(cell("Black").flex_1().min_w_0())
        .child(cell("Date").w(px(DATE_WIDTH)).flex_none())
        .child(cell("Result").w(px(RESULT_WIDTH)).flex_none())
        .child(cell("Plies").w(px(PLIES_WIDTH)).flex_none())
}

fn no_games(loading: bool) -> Div {
    let message = if loading {
        panel_note(t("Searching…"))
    } else {
        panel_empty_state()
    };
    div()
        .flex()
        .items_center()
        .justify_center()
        .flex_1()
        .min_h(px(80.))
        .child(message)
}

pub(super) fn panel_empty_state() -> Div {
    panel_note(t("No games found"))
}

fn panel_note(message: &'static str) -> Div {
    div()
        .text_size(px(theme::scaled_font(theme::FONT_SM)))
        .text_color(theme::dimmed())
        .child(message)
}

fn game_row(index: usize, game: &NormalizedGame, selected: bool) -> Stateful<Div> {
    let (white, black) = (player_name(&game.white), player_name(&game.black));
    let plies = game.ply_count.map(|plies| plies.to_string());
    let cell = |width: f32, text: String| dimmed_text(text).w(px(width)).flex_none();
    div()
        .id(("db-panel-game", index))
        .debug_selector(move || format!("db-panel-game-{index}"))
        .role(Role::Row)
        .aria_label(format!("{white} vs {black}"))
        .aria_selected(selected)
        .tab_index(0)
        .focus(|s| s.border_1().border_color(theme::focus_ring()))
        .flex()
        .items_center()
        .w_full()
        .h(px(46.))
        .px(px(6.))
        .gap(px(4.))
        .border_b_1()
        .border_color(theme::border_subtle())
        .cursor_pointer()
        .when(selected, |d| d.bg(theme::primary_light()))
        .when(!selected, |d| d.hover(|s| s.bg(theme::surface_hover())))
        .child(player_cell(white, game.white_elo))
        .child(player_cell(black, game.black_elo))
        .child(cell(DATE_WIDTH, game.date.clone().unwrap_or_default()).truncate())
        .child(cell(RESULT_WIDTH, outcome_text(&game.result).into()).text_color(theme::text()))
        .child(cell(PLIES_WIDTH, plies.unwrap_or_else(|| "—".into())))
}

fn player_cell(name: &str, elo: Option<i32>) -> Div {
    let elo = match elo {
        Some(0) => t("Unrated").to_string(),
        Some(elo) => elo.to_string(),
        None => String::new(),
    };
    div()
        .flex()
        .flex_col()
        .justify_center()
        .flex_1()
        .min_w_0()
        .gap(px(1.))
        .child(
            div()
                .truncate()
                .text_size(px(theme::scaled_font(theme::FONT_SM)))
                .font_weight(theme::WEIGHT_MEDIUM)
                .text_color(theme::text_bright())
                .child(name.to_string()),
        )
        .child(dimmed_text(elo).truncate())
}

fn games_pagination(shown: &GamesPage, cx: &mut Context<Workspace>) -> Div {
    let pages = ((shown.total as i32 + PANEL_PAGE_SIZE - 1) / PANEL_PAGE_SIZE).max(1);
    let page = shown.page.clamp(1, pages);
    let previous = icon_button("db-panel-prev", "chevron-left", "Previous page", false, 24.)
        .debug_selector(|| "db-panel-prev".into())
        .when(page <= 1, |d| d.opacity(0.35))
        .on_click(cx.listener(move |view, _, _, cx| {
            if page > 1 {
                view.database_panel_page(page - 1, cx);
            }
        }));
    let next = icon_button("db-panel-next", "chevron-right", "Next page", false, 24.)
        .debug_selector(|| "db-panel-next".into())
        .when(page >= pages, |d| d.opacity(0.35))
        .on_click(cx.listener(move |view, _, _, cx| {
            if page < pages {
                view.database_panel_page(page + 1, cx);
            }
        }));
    let buttons = div().flex().items_center().gap(px(4.));
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(6.))
        .flex_none()
        .px(px(6.))
        .py(px(4.))
        .border_t_1()
        .border_color(theme::border())
        .text_size(px(theme::scaled_font(theme::FONT_XS)))
        .text_color(theme::dimmed())
        .child(format!("{page} / {pages}"))
        .child(buttons.child(previous).child(next))
}
