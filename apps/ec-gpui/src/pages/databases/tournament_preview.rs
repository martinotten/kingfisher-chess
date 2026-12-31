//! Preview of the selected tournament: its games, page by page, or the
//! leaderboard computed from them.

use super::widgets::centered_message;
use super::{
    DatabaseViewState, TournamentSortField, TournamentTab, alert_box, chip_button, format_points,
    tournament_leaderboard,
};
use crate::Workspace;
use crate::i18n::text as t;
use crate::theme;
use crate::ui::{card, icon_button};
use gpui::{Context, Div, Stateful, div, prelude::*, px};

impl Workspace {
    pub(super) fn database_tournament_preview(
        &self,
        view: &DatabaseViewState,
        cx: &mut Context<Self>,
    ) -> Div {
        let container = card().flex_1().min_h_0().overflow_hidden();
        let Some(name) = view.selected_tournament_name.as_deref() else {
            return container.child(centered_message(t("No tournament selected")));
        };
        let body = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .flex_1()
            .min_h_0()
            .p(px(theme::SPACE_SM))
            .child(tournament_title(name))
            .child(tournament_tabs(view.tournament_tab, cx));
        let body = if view.tournament_games_loading {
            body.child(note(t("Loading…")))
        } else if !view.tournament_games_error.is_empty() {
            body.child(alert_box(
                view.tournament_games_error.clone(),
                theme::danger(),
                Some("alert-triangle"),
            ))
        } else {
            match view.tournament_tab {
                TournamentTab::Games => self.tournament_games(body, view, cx),
                TournamentTab::Leaderboard => body.child(leaderboard(view)),
            }
        };
        container.child(body)
    }

    fn tournament_games(&self, body: Div, view: &DatabaseViewState, cx: &mut Context<Self>) -> Div {
        let page_size = view.tournament_page_size.max(1) as usize;
        let pages = view.tournament_games.len().div_ceil(page_size).max(1);
        let page = view.tournament_page.clamp(1, pages as i32) as usize;
        let mut list = div()
            .id("db-tournament-games")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        let visible = view.tournament_games.iter();
        for game in visible.skip((page - 1) * page_size).take(page_size) {
            list = list.child(self.database_tournament_game_row(game.id, game, cx));
        }
        if view.tournament_games.is_empty() {
            list = list.child(note(t("No games found")).p(px(8.)));
        }
        body.child(self.tournament_games_header(view, cx))
            .child(div().h(px(1.)).bg(theme::border()))
            .child(list)
            .child(tournament_pagination(page, pages, cx))
    }

    fn tournament_games_header(&self, view: &DatabaseViewState, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .items_center()
            .h(px(28.))
            .gap(px(4.))
            .child(div().w(px(18.)).flex_none())
            .child(self.header_cell(t("Players").to_string(), true, None, false))
            .child(self.sort_header_cell(
                "db-tournament-sort-date",
                "Date",
                view.tournament_sort == TournamentSortField::Date,
                &view.tournament_direction,
                false,
                Some(72.),
                false,
                cx,
                |view, cx| view.database_tournament_game_sort(TournamentSortField::Date, cx),
            ))
            .child(self.header_cell(t("Result").to_string(), false, Some(34.), false))
            .child(self.sort_header_cell(
                "db-tournament-sort-plies",
                "Plies",
                view.tournament_sort == TournamentSortField::PlyCount,
                &view.tournament_direction,
                false,
                Some(38.),
                false,
                cx,
                |view, cx| view.database_tournament_game_sort(TournamentSortField::PlyCount, cx),
            ))
    }
}

fn note(message: &'static str) -> Div {
    div()
        .text_size(px(theme::scaled_font(theme::FONT_SM)))
        .text_color(theme::dimmed())
        .child(message)
}

fn tournament_title(name: &str) -> Div {
    let name = if name.trim().is_empty() { "—" } else { name };
    div()
        .text_size(px(theme::scaled_font(theme::FONT_LG)))
        .font_weight(theme::WEIGHT_BOLD)
        .text_color(theme::text_bright())
        .child(name.to_string())
}

fn tournament_tabs(selected: TournamentTab, cx: &mut Context<Workspace>) -> Div {
    let mut tabs = div().flex().items_center().gap(px(4.));
    for (tab, id, label) in [
        (TournamentTab::Games, "db-tournament-tab-games", "Games"),
        (
            TournamentTab::Leaderboard,
            "db-tournament-tab-leaderboard",
            "Leaderboard",
        ),
    ] {
        let chip = chip_button(id, t(label).to_string(), selected == tab);
        tabs = tabs.child(chip.on_click(cx.listener(move |view, _, _, cx| {
            view.database_tournament_tab(tab, cx);
        })));
    }
    tabs
}

fn tournament_pagination(page: usize, pages: usize, cx: &mut Context<Workspace>) -> Div {
    let previous = icon_button(
        "db-tournament-prev",
        "chevron-left",
        "Previous page",
        false,
        24.,
    )
    .when(page <= 1, |d| d.opacity(0.35))
    .on_click(cx.listener(move |view, _, _, cx| {
        if page > 1 {
            view.database_tournament_page(page as i32 - 1, cx);
        }
    }));
    let next = icon_button(
        "db-tournament-next",
        "chevron-right",
        "Next page",
        false,
        24.,
    )
    .when(page >= pages, |d| d.opacity(0.35))
    .on_click(cx.listener(move |view, _, _, cx| {
        if page < pages {
            view.database_tournament_page(page as i32 + 1, cx);
        }
    }));
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(6.))
        .text_size(px(theme::scaled_font(theme::FONT_XS)))
        .text_color(theme::dimmed())
        .child(format!("{page} / {pages}"))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .child(previous)
                .child(next),
        )
}

fn leaderboard(view: &DatabaseViewState) -> Stateful<Div> {
    let rows = tournament_leaderboard(&view.tournament_games);
    let mut list = div()
        .id("db-tournament-leaderboard")
        .flex()
        .flex_col()
        .gap(px(2.))
        .flex_1()
        .min_h_0()
        .overflow_y_scroll();
    if rows.is_empty() {
        list = list.child(note(t("No players found")));
    }
    for (index, (player, points)) in rows.into_iter().enumerate() {
        list = list.child(leaderboard_row(index, player, points));
    }
    list
}

fn leaderboard_row(index: usize, player: String, points: f64) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(6.))
        .py(px(4.))
        .rounded(px(theme::RADIUS_SM))
        .bg(if index.is_multiple_of(2) {
            theme::background()
        } else {
            theme::surface()
        })
        .text_size(px(theme::scaled_font(theme::FONT_XS)))
        .child(
            div()
                .w(px(22.))
                .text_color(theme::dimmed())
                .child(format!("{}", index + 1)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(theme::text())
                .child(player),
        )
        .child(
            div()
                .text_color(theme::text_bright())
                .font_weight(theme::WEIGHT_MEDIUM)
                .child(format_points(points)),
        )
}
