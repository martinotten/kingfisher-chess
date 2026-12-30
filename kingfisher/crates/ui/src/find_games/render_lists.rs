use gpui::{AnyElement, ClickEvent, Context, Role, Stateful, div, list, prelude::*, px};
use kingfisher_app::find_games::{FindGamesState, PlayerSort, SortDirection, TournamentSort};

use super::{FindGamesEvent, FindGamesView, ROW_HEIGHT};
use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::translate_text::{Language, format_integer, tr};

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
        let list_box = div()
            .id("find-players-list-box")
            .relative()
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .w_full()
            .track_focus(&self.players_focus)
            .tab_index(0)
            .role(Role::List)
            .aria_label(tr!(language, "find.players.label"))
            .focus(move |style| crate::apply_theme::apply_focus(style, &theme))
            .on_key_down(cx.listener(Self::player_key))
            .child(list(self.players_list.clone(), rows).size_full());
        div()
            .id("find-players-page")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .flex_1()
            .min_h_0()
            .w_full()
            .child(self.players_search.clone())
            .child(header)
            .child(list_box)
            .into_any_element()
    }

    fn sort_header_players(
        &self,
        state: &FindGamesState,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let sort = state
            .player_request()
            .map_or(PlayerSort::Rating, |request| request.sort);
        let direction = state
            .player_request()
            .map_or(SortDirection::Descending, |request| request.direction);
        let mut row = div()
            .id("find-players-header")
            .flex()
            .flex_row()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .px(px(theme.spacing.xs));
        for (field, label) in [
            (PlayerSort::Name, tr!(language, "find.column.player")),
            (PlayerSort::Rating, tr!(language, "find.column.rating")),
            (PlayerSort::Games, tr!(language, "find.column.games")),
        ] {
            let active = sort == field;
            let marker = if active {
                match direction {
                    SortDirection::Ascending => "↑",
                    SortDirection::Descending => "↓",
                }
            } else {
                ""
            };
            let next = if active {
                match direction {
                    SortDirection::Ascending => SortDirection::Descending,
                    SortDirection::Descending => SortDirection::Ascending,
                }
            } else {
                SortDirection::Descending
            };
            let id = format!("find-sort-player-{field:?}");
            let button = Button::new(
                id,
                format!("{label} {marker}").trim().to_owned(),
                ButtonKind::Quiet,
            )
            .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                view.emit(FindGamesEvent::SortPlayers(field, next), cx);
            }))
            .render(cx)
            .text_size(px(theme.text.xs));
            row = row.child(button);
        }
        row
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
        if index + 3 >= state.players().len()
            && state
                .player_total()
                .is_some_and(|total| total > state.players().len() as u64)
            && !state.players_loading()
            && self.last_load_players != state.players().len()
        {
            self.last_load_players = state.players().len();
            self.emit(FindGamesEvent::LoadMorePlayers, cx);
        }
        let selected = state
            .selected_player()
            .is_some_and(|selected| selected.name == row.name);
        let rating = row
            .highest_rating
            .map(|value| format_integer(language, i64::from(value)))
            .unwrap_or_else(|| tr!(language, "explore.unknown").to_owned());
        let games = format_integer(language, row.games.min(i64::MAX as u64) as i64);
        let debug_id = format!("find-player-row-{index}");
        let name = row.name.clone();
        div()
            .id(debug_id.clone())
            .debug_selector(move || debug_id)
            .role(Role::ListItem)
            .aria_label(name.clone())
            .aria_selected(selected)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(theme.spacing.xs))
            .w_full()
            .h(px(ROW_HEIGHT))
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
            .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                view.selected_player = Some(index);
                view.emit(FindGamesEvent::SelectPlayer(index), cx);
                view.emit(FindGamesEvent::FilterByPlayer(name.clone()), cx);
            }))
            .child(div().flex_1().min_w_0().truncate().child(row.name))
            .child(div().w(px(80.0)).flex_none().child(rating))
            .child(div().w(px(80.0)).flex_none().child(games))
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
        let list_box = div()
            .id("find-tournaments-list-box")
            .relative()
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .w_full()
            .track_focus(&self.tournaments_focus)
            .tab_index(0)
            .role(Role::List)
            .aria_label(tr!(language, "find.tournaments.label"))
            .focus(move |style| crate::apply_theme::apply_focus(style, &theme))
            .on_key_down(cx.listener(Self::tournament_key))
            .child(list(self.tournaments_list.clone(), rows).size_full());
        div()
            .id("find-tournaments-page")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .flex_1()
            .min_h_0()
            .w_full()
            .child(self.tournaments_search.clone())
            .child(header)
            .child(list_box)
            .into_any_element()
    }

    fn sort_header_tournaments(
        &self,
        state: &FindGamesState,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let sort = state
            .tournament_request()
            .map_or(TournamentSort::Games, |request| request.sort);
        let direction = state
            .tournament_request()
            .map_or(SortDirection::Descending, |request| request.direction);
        let mut row = div()
            .id("find-tournaments-header")
            .flex()
            .flex_row()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .px(px(theme.spacing.xs));
        for (field, label) in [
            (TournamentSort::Name, tr!(language, "find.column.event")),
            (TournamentSort::Games, tr!(language, "find.column.games")),
        ] {
            let active = sort == field;
            let marker = if active {
                match direction {
                    SortDirection::Ascending => "↑",
                    SortDirection::Descending => "↓",
                }
            } else {
                ""
            };
            let next = if active {
                match direction {
                    SortDirection::Ascending => SortDirection::Descending,
                    SortDirection::Descending => SortDirection::Ascending,
                }
            } else {
                SortDirection::Descending
            };
            let id = format!("find-sort-tournament-{field:?}");
            let button = Button::new(
                id,
                format!("{label} {marker}").trim().to_owned(),
                ButtonKind::Quiet,
            )
            .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                view.emit(FindGamesEvent::SortTournaments(field, next), cx);
            }))
            .render(cx)
            .text_size(px(theme.text.xs));
            row = row.child(button);
        }
        row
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
        if index + 3 >= state.tournaments().len()
            && state
                .tournament_total()
                .is_some_and(|total| total > state.tournaments().len() as u64)
            && !state.tournaments_loading()
            && self.last_load_tournaments != state.tournaments().len()
        {
            self.last_load_tournaments = state.tournaments().len();
            self.emit(FindGamesEvent::LoadMoreTournaments, cx);
        }
        let selected = state
            .selected_tournament()
            .is_some_and(|selected| selected.name == row.name);
        let games = format_integer(language, row.games.min(i64::MAX as u64) as i64);
        let debug_id = format!("find-tournament-row-{index}");
        let name = row.name.clone();
        div()
            .id(debug_id.clone())
            .debug_selector(move || debug_id)
            .role(Role::ListItem)
            .aria_label(name.clone())
            .aria_selected(selected)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(theme.spacing.xs))
            .w_full()
            .h(px(ROW_HEIGHT))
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
            .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                view.selected_tournament = Some(index);
                view.emit(FindGamesEvent::SelectTournament(index), cx);
                view.emit(FindGamesEvent::FilterByTournament(name.clone()), cx);
            }))
            .child(div().flex_1().min_w_0().truncate().child(row.name))
            .child(div().w(px(80.0)).flex_none().child(games))
            .into_any_element()
    }
}
