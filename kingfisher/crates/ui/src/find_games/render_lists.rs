use gpui::{
    AnyElement, ClickEvent, Context, Role, Stateful, div, list, prelude::*, px, transparent_black,
};
use kingfisher_app::find_games::{FindGamesState, PlayerSort, TournamentSort};

use super::render_progress::{ErrorRowSpec, render_error_row};
use super::render_table::{Align, SortHeadSpec, cell_box, header_cell_box, sort_direction};
use super::{FindGamesEvent, FindGamesView, ROW_HEIGHT};
use crate::apply_theme::{Theme, surround_rows};
use crate::translate_text::{Language, format_integer, format_plain_integer, tr};

impl FindGamesView {
    pub(super) fn render_players_table(
        &self,
        language: Language,
        state: &FindGamesState,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = Theme::current(cx);
        let header = self.sort_header_players(state, cx);
        let rows = cx.processor(|view, index: usize, _, cx| view.render_player_item(index, cx));
        let list_box = surround_rows(div())
            .id("find-players-list-box")
            .relative()
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .track_focus(&self.players_focus)
            .tab_index(0)
            .role(Role::List)
            .aria_label(tr!(language, "find.players.label"))
            .focus_visible(move |style| crate::apply_theme::apply_focus(style, &theme))
            .on_key_down(cx.listener(Self::player_key))
            .child(list(self.players_list.clone(), rows).size_full());
        let mut page = div()
            .id("find-players-page")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .flex_1()
            .min_h_0()
            .w_full()
            .child(self.players_search.clone());
        if let Some(error) = state.players_error() {
            page = page.child(render_error_row(error, player_error_spec(), language, cx));
        }
        page.child(header).child(list_box).into_any_element()
    }

    fn sort_header_players(
        &self,
        state: &FindGamesState,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let mut row = header_row("find-players-header", theme);
        for field in [PlayerSort::Name, PlayerSort::Rating, PlayerSort::Games] {
            row = row.child(self.player_sort_cell(field, state, cx));
        }
        row
    }

    fn player_sort_cell(
        &self,
        field: PlayerSort,
        state: &FindGamesState,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let language = Language::current(cx);
        let sort = state
            .player_request()
            .map_or(PlayerSort::Rating, |request| request.sort);
        let direction = state.player_request().map_or(
            kingfisher_app::find_games::SortDirection::Descending,
            |request| request.direction,
        );
        let (_, next) = sort_direction(sort == field, direction);
        let label = match field {
            PlayerSort::Name => tr!(language, "find.column.player"),
            PlayerSort::Rating => tr!(language, "find.column.rating"),
            PlayerSort::Games => tr!(language, "find.column.games"),
        };
        let (width, align) = match field {
            PlayerSort::Name => (0.0, Align::Text),
            _ => (80.0, Align::Numeric),
        };
        header_cell_box(Theme::current(cx).grow(width), align).child(self.sort_head(
            SortHeadSpec {
                id: format!("find-sort-player-{field:?}"),
                label: label.to_owned(),
                active: sort == field,
                direction,
                align,
                event: FindGamesEvent::SortPlayers(field, next),
            },
            cx,
        ))
    }

    fn render_player_item(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let Some(state) = self.state.clone() else {
            return div().id("find-player-missing").into_any_element();
        };
        let Some(row) = state.players().get(index).cloned() else {
            return div().id("find-player-missing").into_any_element();
        };
        if index + 3 >= state.players().len() && state.has_more_players() {
            self.emit(FindGamesEvent::LoadMorePlayers, cx);
        }
        let selected = state
            .selected_player()
            .is_some_and(|selected| selected.name == row.name);
        let rating = row
            .highest_rating
            .map(|value| format_plain_integer(i64::from(value)))
            .unwrap_or_else(|| tr!(language, "explore.unknown").to_owned());
        let games = format_integer(language, row.games.min(i64::MAX as u64) as i64);
        let debug_id = format!("find-player-row-{index}");
        let name = row.name.clone();
        list_row_box(debug_id, name.clone(), selected, theme)
            .on_click(cx.listener(move |view, event: &ClickEvent, _, cx| {
                view.selected_player = Some(name.clone());
                view.emit(FindGamesEvent::SelectPlayer(name.clone()), cx);
                if event.click_count() >= 2 {
                    view.emit(FindGamesEvent::FilterByPlayer(name.clone()), cx);
                }
            }))
            .child(
                cell_box(0.0, Align::Text)
                    .debug_selector(move || format!("find-player-cell-{index}-name"))
                    .child(row.name),
            )
            .child(
                cell_box(theme.grow(80.0), Align::Numeric)
                    .debug_selector(move || format!("find-player-cell-{index}-rating"))
                    .child(rating),
            )
            .child(
                cell_box(theme.grow(80.0), Align::Numeric)
                    .debug_selector(move || format!("find-player-cell-{index}-games"))
                    .child(games),
            )
            .into_any_element()
    }

    pub(super) fn render_tournaments_table(
        &self,
        language: Language,
        state: &FindGamesState,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = Theme::current(cx);
        let header = self.sort_header_tournaments(state, cx);
        let rows = cx.processor(|view, index: usize, _, cx| view.render_tournament_item(index, cx));
        let list_box = surround_rows(div())
            .id("find-tournaments-list-box")
            .relative()
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .track_focus(&self.tournaments_focus)
            .tab_index(0)
            .role(Role::List)
            .aria_label(tr!(language, "find.tournaments.label"))
            .focus_visible(move |style| crate::apply_theme::apply_focus(style, &theme))
            .on_key_down(cx.listener(Self::tournament_key))
            .child(list(self.tournaments_list.clone(), rows).size_full());
        let mut page = div()
            .id("find-tournaments-page")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .flex_1()
            .min_h_0()
            .w_full()
            .child(self.tournaments_search.clone());
        if let Some(error) = state.tournaments_error() {
            page = page.child(render_error_row(
                error,
                tournament_error_spec(),
                language,
                cx,
            ));
        }
        page.child(header).child(list_box).into_any_element()
    }

    fn sort_header_tournaments(
        &self,
        state: &FindGamesState,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let mut row = header_row("find-tournaments-header", theme);
        for field in [TournamentSort::Name, TournamentSort::Games] {
            row = row.child(self.tournament_sort_cell(field, state, cx));
        }
        row
    }

    fn tournament_sort_cell(
        &self,
        field: TournamentSort,
        state: &FindGamesState,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let language = Language::current(cx);
        let sort = state
            .tournament_request()
            .map_or(TournamentSort::Games, |request| request.sort);
        let direction = state.tournament_request().map_or(
            kingfisher_app::find_games::SortDirection::Descending,
            |request| request.direction,
        );
        let (_, next) = sort_direction(sort == field, direction);
        let label = match field {
            TournamentSort::Name => tr!(language, "find.column.event"),
            TournamentSort::Games => tr!(language, "find.column.games"),
        };
        let align = match field {
            TournamentSort::Name => Align::Text,
            TournamentSort::Games => Align::Numeric,
        };
        let width = if align == Align::Text { 0.0 } else { 80.0 };
        header_cell_box(Theme::current(cx).grow(width), align).child(self.sort_head(
            SortHeadSpec {
                id: format!("find-sort-tournament-{field:?}"),
                label: label.to_owned(),
                active: sort == field,
                direction,
                align,
                event: FindGamesEvent::SortTournaments(field, next),
            },
            cx,
        ))
    }

    fn render_tournament_item(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let Some(state) = self.state.clone() else {
            return div().id("find-tournament-missing").into_any_element();
        };
        let Some(row) = state.tournaments().get(index).cloned() else {
            return div().id("find-tournament-missing").into_any_element();
        };
        if index + 3 >= state.tournaments().len() && state.has_more_tournaments() {
            self.emit(FindGamesEvent::LoadMoreTournaments, cx);
        }
        let selected = state
            .selected_tournament()
            .is_some_and(|selected| selected.name == row.name);
        let games = format_integer(language, row.games.min(i64::MAX as u64) as i64);
        let debug_id = format!("find-tournament-row-{index}");
        let name = row.name.clone();
        list_row_box(debug_id, name.clone(), selected, theme)
            .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                view.selected_tournament = Some(name.clone());
                view.emit(FindGamesEvent::SelectTournament(name.clone()), cx);
                view.emit(FindGamesEvent::FilterByTournament(name.clone()), cx);
            }))
            .child(
                cell_box(0.0, Align::Text)
                    .debug_selector(move || format!("find-tournament-cell-{index}-name"))
                    .child(row.name),
            )
            .child(
                cell_box(theme.grow(80.0), Align::Numeric)
                    .debug_selector(move || format!("find-tournament-cell-{index}-games"))
                    .child(games),
            )
            .into_any_element()
    }
}

fn player_error_spec() -> ErrorRowSpec {
    ErrorRowSpec {
        row_id: "find-players-error-row",
        notice_id: "find-players-error",
        dismiss_id: "find-players-error-dismiss",
        retry_id: "find-players-retry",
        retry: FindGamesEvent::RetryPlayers,
    }
}

fn tournament_error_spec() -> ErrorRowSpec {
    ErrorRowSpec {
        row_id: "find-tournaments-error-row",
        notice_id: "find-tournaments-error",
        dismiss_id: "find-tournaments-error-dismiss",
        retry_id: "find-tournaments-retry",
        retry: FindGamesEvent::RetryTournaments,
    }
}

fn header_row(id: &'static str, theme: Theme) -> Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme.spacing.xs))
        .w_full()
        .min_w_0()
        .px(px(theme.spacing.xs))
        .border_1()
        .border_color(transparent_black())
}

fn list_row_box(
    debug_id: String,
    aria: String,
    selected: bool,
    theme: Theme,
) -> Stateful<gpui::Div> {
    div()
        .id(debug_id.clone())
        .debug_selector(move || debug_id)
        .role(Role::ListItem)
        .aria_label(aria)
        .aria_selected(selected)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme.spacing.xs))
        .w_full()
        .h(px(theme.grow(ROW_HEIGHT)))
        .px(px(theme.spacing.xs))
        .rounded(px(theme.radius.xs))
        .border_1()
        .border_color(if selected {
            theme.palette.accent
        } else {
            theme.palette.panel
        })
        .bg(if selected {
            theme.palette.panel_hover
        } else {
            theme.palette.panel
        })
        .text_size(px(theme.text.sm))
        .text_color(theme.palette.text)
        .cursor_pointer()
        .hover(move |style| style.bg(theme.palette.panel_hover))
}
