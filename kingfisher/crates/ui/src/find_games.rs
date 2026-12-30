#![allow(
    clippy::cognitive_complexity,
    clippy::excessive_nesting,
    clippy::large_enum_variant,
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the database page renders its filter bar, chips and virtual lists together"
)]

//! Search and browse games, players and tournaments in one database.

#[cfg(test)]
mod tests;

use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, FocusHandle, Focusable,
    IntoElement, KeyDownEvent, ListAlignment, ListOffset, ListState, Render, Role, Stateful,
    Window, div, list, prelude::*, px,
};
use kingfisher_app::filter_games::{
    BoardCondition, GameFilter, PartialDate, PlayerColour, PlayerFilter, RatingRange,
};
use kingfisher_app::find_games::{
    FindGamesRequest, FindGamesState, FindGamesTab, GameId, GameSort, PlayerSort, SortDirection,
    TournamentSort,
};
use kingfisher_domain::game_tree::Outcome;
use shakmaty::fen::Fen;
use shakmaty::{CastlingMode, Chess};

use crate::apply_theme::{Button, ButtonKind, EmptyState, Theme};
use crate::enter_text::TextInputView;
use crate::report_problem::{Notice, Problem, render_notice};
use crate::translate_text::{Language, format_integer, tr, tr_args, tr_plural};

const ROW_HEIGHT: f32 = 34.0;
const LIST_PAGE_STEP: usize = 10;

/// Closure that reads the search state from its owner.
pub(crate) type FindGamesReader = Rc<dyn Fn(&App) -> Option<FindGamesState>>;

/// Read access from the view to the app flow's search state.
pub struct FindGamesAccess {
    read: FindGamesReader,
}

impl FindGamesAccess {
    /// Creates an access from a reader closure.
    pub fn new(read: impl Fn(&App) -> Option<FindGamesState> + 'static) -> Self {
        Self {
            read: Rc::new(read),
        }
    }

    fn read(&self, cx: &App) -> Option<FindGamesState> {
        (self.read)(cx)
    }
}

/// Events the search view reports to its owner.
#[derive(Clone, Debug, PartialEq)]
pub enum FindGamesEvent {
    /// Switch between Games, Players and Tournaments.
    Tab(FindGamesTab),
    /// Start a fresh query, cancelling the running one.
    Query(FindGamesRequest),
    /// Ask for the next game page.
    LoadMore,
    /// Select a game row by index.
    Select(Option<usize>),
    /// Open a game from the list.
    OpenGame(GameId),
    /// Sort the game table.
    Sort(GameSort, SortDirection),
    /// Change the player-list search text.
    PlayerSearch(String),
    /// Change the tournament-list search text.
    TournamentSearch(String),
    /// Sort the player table.
    SortPlayers(PlayerSort, SortDirection),
    /// Sort the tournament table.
    SortTournaments(TournamentSort, SortDirection),
    /// Load the next player page.
    LoadMorePlayers,
    /// Load the next tournament page.
    LoadMoreTournaments,
    /// Select a player row.
    SelectPlayer(usize),
    /// Select a tournament row.
    SelectTournament(usize),
    /// Clicking a player narrows the game search to that Player.
    FilterByPlayer(String),
    /// Clicking a tournament narrows the game search to that event.
    FilterByTournament(String),
    /// Cancel the running search.
    Cancel,
    /// Dismiss the current error notice.
    DismissError,
}

type EventHandler = Rc<dyn Fn(FindGamesEvent, &mut App)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FilterField {
    Player,
    MinElo,
    MaxElo,
    DateFrom,
    DateTo,
    Event,
    Text,
    Condition,
}

fn make_input(
    cx: &mut Context<FindGamesView>,
    weak: gpui::WeakEntity<FindGamesView>,
    placeholder: String,
    label: String,
    field: FilterField,
) -> Entity<TextInputView> {
    cx.new(move |cx| {
        TextInputView::new(cx, placeholder, label, false).on_change(move |text, cx| {
            let weak = weak.clone();
            cx.defer(move |cx| {
                drop(weak.update(cx, |view, cx| view.on_input_changed(field, text, cx)));
            });
        })
    })
}

/// The page view for finding and browsing database games.
pub struct FindGamesView {
    access: FindGamesAccess,
    state: Option<FindGamesState>,
    handler: Option<EventHandler>,
    player_input: Entity<TextInputView>,
    min_elo_input: Entity<TextInputView>,
    max_elo_input: Entity<TextInputView>,
    date_from_input: Entity<TextInputView>,
    date_to_input: Entity<TextInputView>,
    event_input: Entity<TextInputView>,
    text_input: Entity<TextInputView>,
    condition_input: Entity<TextInputView>,
    players_search: Entity<TextInputView>,
    tournaments_search: Entity<TextInputView>,
    list_state: ListState,
    players_list: ListState,
    tournaments_list: ListState,
    rows_len: usize,
    evicted: usize,
    players_len: usize,
    tournaments_len: usize,
    last_load_more: usize,
    last_load_players: usize,
    last_load_tournaments: usize,
    list_focus: FocusHandle,
    players_focus: FocusHandle,
    tournaments_focus: FocusHandle,
    selected_player: Option<usize>,
    selected_tournament: Option<usize>,
}

impl FindGamesView {
    /// Creates the view from its page access.
    pub fn new(access: FindGamesAccess, cx: &mut Context<Self>) -> Self {
        let state = access.read(cx);
        let weak = cx.weak_entity();
        let language = Language::current(cx);
        let player_input = make_input(
            cx,
            weak.clone(),
            tr!(language, "find.filter.player_placeholder").to_owned(),
            tr!(language, "find.filter.player").to_owned(),
            FilterField::Player,
        );
        let min_elo_input = make_input(
            cx,
            weak.clone(),
            tr!(language, "find.filter.min_elo_placeholder").to_owned(),
            tr!(language, "find.filter.min_elo").to_owned(),
            FilterField::MinElo,
        );
        let max_elo_input = make_input(
            cx,
            weak.clone(),
            tr!(language, "find.filter.max_elo_placeholder").to_owned(),
            tr!(language, "find.filter.max_elo").to_owned(),
            FilterField::MaxElo,
        );
        let date_from_input = make_input(
            cx,
            weak.clone(),
            tr!(language, "find.filter.date_from_placeholder").to_owned(),
            tr!(language, "find.filter.date_from").to_owned(),
            FilterField::DateFrom,
        );
        let date_to_input = make_input(
            cx,
            weak.clone(),
            tr!(language, "find.filter.date_to_placeholder").to_owned(),
            tr!(language, "find.filter.date_to").to_owned(),
            FilterField::DateTo,
        );
        let event_input = make_input(
            cx,
            weak.clone(),
            tr!(language, "find.filter.event_placeholder").to_owned(),
            tr!(language, "find.filter.event").to_owned(),
            FilterField::Event,
        );
        let text_input = make_input(
            cx,
            weak.clone(),
            tr!(language, "find.filter.text_placeholder").to_owned(),
            tr!(language, "find.filter.text").to_owned(),
            FilterField::Text,
        );
        let condition_input = make_input(
            cx,
            weak.clone(),
            tr!(language, "find.filter.condition_placeholder").to_owned(),
            tr!(language, "find.filter.condition").to_owned(),
            FilterField::Condition,
        );
        let players_weak = weak.clone();
        let players_search = cx.new(move |cx| {
            let placeholder = tr!(language, "find.players.search_placeholder");
            let label = tr!(language, "find.players.search");
            TextInputView::new(cx, placeholder, label, false).on_change(move |text, cx| {
                drop(players_weak.update(cx, |view, cx| {
                    view.emit(FindGamesEvent::PlayerSearch(text), cx);
                }));
            })
        });
        let tournaments_weak = weak;
        let tournaments_search = cx.new(move |cx| {
            let placeholder = tr!(language, "find.tournaments.search_placeholder");
            let label = tr!(language, "find.tournaments.search");
            TextInputView::new(cx, placeholder, label, false).on_change(move |text, cx| {
                drop(tournaments_weak.update(cx, |view, cx| {
                    view.emit(FindGamesEvent::TournamentSearch(text), cx);
                }));
            })
        });
        let mut view = Self {
            access,
            state: None,
            handler: None,
            player_input,
            min_elo_input,
            max_elo_input,
            date_from_input,
            date_to_input,
            event_input,
            text_input,
            condition_input,
            players_search,
            tournaments_search,
            list_state: ListState::new(0, ListAlignment::Top, px(ROW_HEIGHT)),
            players_list: ListState::new(0, ListAlignment::Top, px(ROW_HEIGHT)),
            tournaments_list: ListState::new(0, ListAlignment::Top, px(ROW_HEIGHT)),
            rows_len: 0,
            evicted: 0,
            players_len: 0,
            tournaments_len: 0,
            last_load_more: 0,
            last_load_players: 0,
            last_load_tournaments: 0,
            list_focus: cx.focus_handle().tab_stop(true),
            players_focus: cx.focus_handle().tab_stop(true),
            tournaments_focus: cx.focus_handle().tab_stop(true),
            selected_player: None,
            selected_tournament: None,
        };
        if let Some(state) = state {
            view.install_state(state, cx);
        }
        view
    }

    /// Sets the callback receiving view actions.
    pub fn set_event_handler(&mut self, handler: impl Fn(FindGamesEvent, &mut App) + 'static) {
        self.handler = Some(Rc::new(handler));
    }

    /// Reads the access again and updates the visible state.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let next = self.access.read(cx);
        match next {
            Some(state) => {
                self.install_state(state, cx);
                cx.notify();
            }
            None => {
                self.state = None;
                cx.notify();
            }
        }
    }

    /// The state currently shown.
    pub fn state(&self) -> Option<&FindGamesState> {
        self.state.as_ref()
    }

    /// Focuses the game list for keyboard navigation.
    pub fn focus_list(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.list_focus, cx);
    }

    /// Focuses the player list.
    pub fn focus_players(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.players_focus, cx);
    }

    /// Focuses the tournament list.
    pub fn focus_tournaments(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.tournaments_focus, cx);
    }

    fn emit(&self, event: FindGamesEvent, cx: &mut App) {
        if let Some(handler) = &self.handler {
            handler(event, cx);
        }
    }

    fn install_state(&mut self, state: FindGamesState, cx: &mut Context<Self>) {
        let row_count = state.rows().len();
        let evicted = state.evicted_rows();
        if row_count != self.rows_len || evicted != self.evicted {
            let top = self.list_state.logical_scroll_top();
            self.list_state.splice(0..self.rows_len, row_count);
            let shift = evicted.saturating_sub(self.evicted);
            if evicted < self.evicted {
                self.list_state.scroll_to(ListOffset {
                    item_ix: 0,
                    offset_in_item: px(0.0),
                });
            } else if shift > 0 {
                self.list_state.scroll_to(ListOffset {
                    item_ix: top.item_ix.saturating_sub(shift),
                    offset_in_item: top.offset_in_item,
                });
            }
            self.rows_len = row_count;
            self.evicted = evicted;
        }
        self.sync_inputs(&state, cx);
        if self.players_len != state.players().len() {
            self.players_list
                .splice(0..self.players_len, state.players().len());
            self.players_len = state.players().len();
        }
        if self.tournaments_len != state.tournaments().len() {
            self.tournaments_list
                .splice(0..self.tournaments_len, state.tournaments().len());
            self.tournaments_len = state.tournaments().len();
        }
        if self.selected_player.is_none()
            && let Some(selected) = state.selected_player()
        {
            self.selected_player = state
                .players()
                .iter()
                .position(|row| row.name == selected.name);
        }
        if self.selected_tournament.is_none()
            && let Some(selected) = state.selected_tournament()
        {
            self.selected_tournament = state
                .tournaments()
                .iter()
                .position(|row| row.name == selected.name);
        }
        self.state = Some(state);
    }

    fn sync_inputs(&mut self, state: &FindGamesState, cx: &mut Context<Self>) {
        let filter = state.filter();
        let first = filter.players.first();
        let player = first.and_then(|item| item.name.clone()).unwrap_or_default();
        let min = first
            .and_then(|item| item.rating)
            .map(|range| range.min.to_string())
            .unwrap_or_default();
        let max = first
            .and_then(|item| item.rating)
            .map(|range| range.max.to_string())
            .unwrap_or_default();
        let date_from = filter.date_from.map(format_date).unwrap_or_default();
        let date_to = filter.date_to.map(format_date).unwrap_or_default();
        let event = filter.event.clone().unwrap_or_default();
        let text = filter.text.clone().unwrap_or_default();
        set_input_text(&self.player_input, &player, cx);
        set_input_text(&self.min_elo_input, &min, cx);
        set_input_text(&self.max_elo_input, &max, cx);
        set_input_text(&self.date_from_input, &date_from, cx);
        set_input_text(&self.date_to_input, &date_to, cx);
        set_input_text(&self.event_input, &event, cx);
        set_input_text(&self.text_input, &text, cx);
        if state.request().condition.is_none() {
            set_input_text(&self.condition_input, "", cx);
        }
        let player_search = state
            .player_request()
            .and_then(|request| request.text.clone())
            .unwrap_or_default();
        let tournament_search = state
            .tournament_request()
            .and_then(|request| request.text.clone())
            .unwrap_or_default();
        set_input_text(&self.players_search, &player_search, cx);
        set_input_text(&self.tournaments_search, &tournament_search, cx);
    }

    fn on_input_changed(&mut self, field: FilterField, _text: String, cx: &mut Context<Self>) {
        if field == FilterField::Condition {
            let input = self.condition_input.read(cx).text();
            if !input.trim().is_empty() {
                let ok = parse_condition(input.trim()).is_ok();
                self.condition_input.update(cx, |input, cx| {
                    input.set_validation(
                        (!ok).then(|| {
                            gpui::SharedString::from(tr!(
                                Language::current(cx),
                                "find.filter.invalid_condition"
                            ))
                        }),
                        cx,
                    );
                });
            } else {
                self.condition_input.update(cx, |input, cx| {
                    input.set_validation(None, cx);
                });
            }
        }
        self.emit_inputs(cx);
    }

    fn parse_and_clear(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<(GameFilter, Option<BoardCondition>)> {
        let language = Language::current(cx);
        let player = self.player_input.read(cx).text().trim().to_owned();
        let min_text = self.min_elo_input.read(cx).text().trim().to_owned();
        let max_text = self.max_elo_input.read(cx).text().trim().to_owned();
        let from_text = self.date_from_input.read(cx).text().trim().to_owned();
        let to_text = self.date_to_input.read(cx).text().trim().to_owned();
        let event = self.event_input.read(cx).text().trim().to_owned();
        let text = self.text_input.read(cx).text().trim().to_owned();
        let condition_text = self.condition_input.read(cx).text().trim().to_owned();
        let state = self.state.as_ref()?;
        let base = state.request().clone();
        let colour = base
            .filter
            .players
            .first()
            .map_or(PlayerColour::Either, |item| item.colour);
        let result = base.filter.result;

        let parse_rating = |value: &str| -> Result<Option<u16>, ()> {
            if value.is_empty() {
                Ok(None)
            } else {
                value.parse::<u16>().map(Some).map_err(|_| ())
            }
        };
        let min = match parse_rating(&min_text) {
            Ok(value) => value,
            Err(()) => {
                self.max_elo_input.update(cx, |_, cx| cx.notify());
                self.min_elo_input.update(cx, |input, cx| {
                    input.set_validation(
                        Some(gpui::SharedString::from(tr!(
                            language,
                            "find.filter.invalid_rating"
                        ))),
                        cx,
                    );
                });
                return None;
            }
        };
        let max = match parse_rating(&max_text) {
            Ok(value) => value,
            Err(()) => {
                self.max_elo_input.update(cx, |input, cx| {
                    input.set_validation(
                        Some(gpui::SharedString::from(tr!(
                            language,
                            "find.filter.invalid_rating"
                        ))),
                        cx,
                    );
                });
                return None;
            }
        };
        if let (Some(low), Some(high)) = (min, max)
            && low > high
        {
            self.max_elo_input.update(cx, |input, cx| {
                input.set_validation(
                    Some(gpui::SharedString::from(tr!(
                        language,
                        "find.filter.invalid_rating"
                    ))),
                    cx,
                );
            });
            return None;
        }
        self.min_elo_input
            .update(cx, |input, cx| input.set_validation(None, cx));
        self.max_elo_input
            .update(cx, |input, cx| input.set_validation(None, cx));

        let parse_date = |value: &str| -> Result<Option<PartialDate>, ()> {
            if value.is_empty() {
                Ok(None)
            } else {
                PartialDate::parse(value).map(Some).map_err(|_| ())
            }
        };
        let date_from = match parse_date(&from_text) {
            Ok(value) => value,
            Err(()) => {
                self.date_from_input.update(cx, |input, cx| {
                    input.set_validation(
                        Some(gpui::SharedString::from(tr!(
                            language,
                            "find.filter.invalid_date"
                        ))),
                        cx,
                    );
                });
                return None;
            }
        };
        let date_to = match parse_date(&to_text) {
            Ok(value) => value,
            Err(()) => {
                self.date_to_input.update(cx, |input, cx| {
                    input.set_validation(
                        Some(gpui::SharedString::from(tr!(
                            language,
                            "find.filter.invalid_date"
                        ))),
                        cx,
                    );
                });
                return None;
            }
        };
        self.date_from_input
            .update(cx, |input, cx| input.set_validation(None, cx));
        self.date_to_input
            .update(cx, |input, cx| input.set_validation(None, cx));

        let condition = if condition_text.is_empty() {
            self.condition_input
                .update(cx, |input, cx| input.set_validation(None, cx));
            None
        } else {
            match parse_condition(&condition_text) {
                Ok(condition) => {
                    self.condition_input
                        .update(cx, |input, cx| input.set_validation(None, cx));
                    condition
                }
                Err(()) => {
                    self.condition_input.update(cx, |input, cx| {
                        input.set_validation(
                            Some(gpui::SharedString::from(tr!(
                                language,
                                "find.filter.invalid_condition"
                            ))),
                            cx,
                        );
                    });
                    return None;
                }
            }
        };

        let mut filter = GameFilter {
            result,
            date_from,
            date_to,
            event: (!event.is_empty()).then_some(event),
            text: (!text.is_empty()).then_some(text),
            ..GameFilter::default()
        };
        let rating = match (min, max) {
            (None, None) => None,
            (low, high) => Some(RatingRange {
                min: low.unwrap_or(0),
                max: high.unwrap_or(u16::MAX),
            }),
        };
        if !player.is_empty() || rating.is_some() {
            filter.players.push(PlayerFilter {
                name: (!player.is_empty()).then_some(player),
                colour,
                rating,
            });
        }
        Some((filter, condition))
    }

    fn emit_inputs(&mut self, cx: &mut Context<Self>) {
        let Some((filter, condition)) = self.parse_and_clear(cx) else {
            return;
        };
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let mut request = state.request().clone();
        request.filter = filter;
        request.condition = condition;
        request.after = None;
        self.emit(FindGamesEvent::Query(request), cx);
    }

    fn cycle_colour(&mut self, cx: &mut Context<Self>) {
        let Some((mut filter, condition)) = self.parse_and_clear(cx) else {
            return;
        };
        let Some(first) = filter.players.first_mut() else {
            return;
        };
        first.colour = match first.colour {
            PlayerColour::Either => PlayerColour::White,
            PlayerColour::White => PlayerColour::Black,
            PlayerColour::Black => PlayerColour::Either,
        };
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let mut request = state.request().clone();
        request.filter = filter;
        request.condition = condition;
        request.after = None;
        self.emit(FindGamesEvent::Query(request), cx);
    }

    fn cycle_result(&mut self, cx: &mut Context<Self>) {
        let Some((mut filter, condition)) = self.parse_and_clear(cx) else {
            return;
        };
        filter.result = match filter.result {
            None => Some(Outcome::WhiteWins),
            Some(Outcome::WhiteWins) => Some(Outcome::BlackWins),
            Some(Outcome::BlackWins) => Some(Outcome::Draw),
            Some(Outcome::Draw) => Some(Outcome::Unknown),
            Some(Outcome::Unknown) => None,
        };
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let mut request = state.request().clone();
        request.filter = filter;
        request.condition = condition;
        request.after = None;
        self.emit(FindGamesEvent::Query(request), cx);
    }

    fn clear_all(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let mut request = state.request().clone();
        request.filter = GameFilter::default();
        request.condition = None;
        request.after = None;
        self.condition_input
            .update(cx, |input, cx| input.set_text("", cx));
        self.emit(FindGamesEvent::Query(request), cx);
    }

    fn clear_chip(&mut self, action: ChipAction, cx: &mut Context<Self>) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let mut request = state.request().clone();
        match action {
            ChipAction::Player(index) => {
                if index < request.filter.players.len() {
                    request.filter.players.remove(index);
                }
            }
            ChipAction::Colour(index) => {
                if let Some(player) = request.filter.players.get_mut(index) {
                    player.colour = PlayerColour::Either;
                }
            }
            ChipAction::Rating(index) => {
                if let Some(player) = request.filter.players.get_mut(index) {
                    player.rating = None;
                    if player.name.is_none() {
                        request.filter.players.remove(index);
                    }
                }
            }
            ChipAction::DateFrom => request.filter.date_from = None,
            ChipAction::DateTo => request.filter.date_to = None,
            ChipAction::Result => request.filter.result = None,
            ChipAction::Event => request.filter.event = None,
            ChipAction::Text => request.filter.text = None,
            ChipAction::Condition => {
                request.condition = None;
                self.condition_input
                    .update(cx, |input, cx| input.set_text("", cx));
            }
        }
        request.after = None;
        self.emit(FindGamesEvent::Query(request), cx);
    }

    fn move_game_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let len = state.rows().len();
        if len == 0 {
            return;
        }
        let current = state.selected().unwrap_or(0) as isize;
        let next = (current + delta).clamp(0, len.saturating_sub(1) as isize) as usize;
        self.select_game(next, cx);
    }

    fn set_game_selection(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let len = state.rows().len();
        if len == 0 {
            return;
        }
        self.select_game(index.min(len - 1), cx);
    }

    fn select_game(&mut self, index: usize, cx: &mut Context<Self>) {
        self.list_state.scroll_to_reveal_item(index);
        self.emit(FindGamesEvent::Select(Some(index)), cx);
    }

    fn game_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let len = state.rows().len();
        let selected = state.selected();
        match event.keystroke.key.as_str() {
            "down" => self.move_game_selection(1, cx),
            "up" => self.move_game_selection(-1, cx),
            "page_down" => self.move_game_selection(LIST_PAGE_STEP as isize, cx),
            "page_up" => self.move_game_selection(-(LIST_PAGE_STEP as isize), cx),
            "home" => self.set_game_selection(0, cx),
            "end" => self.set_game_selection(len.saturating_sub(1), cx),
            "enter" => {
                if let Some(index) = selected
                    && let Some(row) = state.rows().nth(index)
                {
                    let id = row.id;
                    self.emit(FindGamesEvent::OpenGame(id), cx);
                }
            }
            "pagedown" => self.move_game_selection(LIST_PAGE_STEP as isize, cx),
            "pageup" => self.move_game_selection(-(LIST_PAGE_STEP as isize), cx),
            _ => {}
        }
    }

    fn player_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let len = state.players().len();
        if len == 0 {
            return;
        }
        let current = self
            .selected_player
            .or_else(|| {
                state.selected_player().and_then(|selected| {
                    state
                        .players()
                        .iter()
                        .position(|row| row.name == selected.name)
                })
            })
            .unwrap_or(0) as isize;
        if event.keystroke.key.as_str() == "enter" {
            self.selected_player = Some(current as usize);
            self.emit(FindGamesEvent::SelectPlayer(current as usize), cx);
            if let Some(row) = state.players().get(current as usize) {
                let name = row.name.clone();
                self.emit(FindGamesEvent::FilterByPlayer(name), cx);
            }
            return;
        }
        let next = match event.keystroke.key.as_str() {
            "down" => (current + 1).min(len as isize - 1),
            "up" => (current - 1).max(0),
            "home" => 0,
            "end" => len as isize - 1,
            _ => current,
        } as usize;
        self.selected_player = Some(next);
        self.players_list.scroll_to_reveal_item(next);
        self.emit(FindGamesEvent::SelectPlayer(next), cx);
    }

    fn tournament_key(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let len = state.tournaments().len();
        if len == 0 {
            return;
        }
        let current = self
            .selected_tournament
            .or_else(|| {
                state.selected_tournament().and_then(|selected| {
                    state
                        .tournaments()
                        .iter()
                        .position(|row| row.name == selected.name)
                })
            })
            .unwrap_or(0) as isize;
        if event.keystroke.key.as_str() == "enter" {
            self.selected_tournament = Some(current as usize);
            self.emit(FindGamesEvent::SelectTournament(current as usize), cx);
            if let Some(row) = state.tournaments().get(current as usize) {
                let name = row.name.clone();
                self.emit(FindGamesEvent::FilterByTournament(name), cx);
            }
            return;
        }
        let next = match event.keystroke.key.as_str() {
            "down" => (current + 1).min(len as isize - 1),
            "up" => (current - 1).max(0),
            "home" => 0,
            "end" => len as isize - 1,
            _ => current,
        } as usize;
        self.selected_tournament = Some(next);
        self.tournaments_list.scroll_to_reveal_item(next);
        self.emit(FindGamesEvent::SelectTournament(next), cx);
    }
}

fn set_input_text(entity: &Entity<TextInputView>, text: &str, cx: &mut Context<FindGamesView>) {
    entity.update(cx, |input, cx| {
        if input.text() != text {
            input.set_text(text, cx);
        }
    });
}

fn format_date(date: PartialDate) -> String {
    let year = date
        .year
        .map_or_else(|| "????".to_owned(), |value| format!("{value:04}"));
    let month = date
        .month
        .map_or_else(|| "??".to_owned(), |value| format!("{value:02}"));
    let day = date
        .day
        .map_or_else(|| "??".to_owned(), |value| format!("{value:02}"));
    format!("{year}.{month}.{day}")
}

fn parse_condition(text: &str) -> Result<Option<BoardCondition>, ()> {
    let fen = Fen::from_ascii(text.as_bytes()).map_err(|_| ())?;
    let position = fen
        .into_position::<Chess>(CastlingMode::Standard)
        .map_err(|_| ())?;
    Ok(Some(BoardCondition::Exact(position)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChipAction {
    Player(usize),
    Colour(usize),
    Rating(usize),
    DateFrom,
    DateTo,
    Result,
    Event,
    Text,
    Condition,
}

struct Chip {
    id: String,
    label: String,
    action: ChipAction,
}

fn chips(state: &FindGamesState, language: Language) -> Vec<Chip> {
    let mut out = Vec::new();
    let filter = state.filter();
    for (index, player) in filter.players.iter().enumerate() {
        if let Some(name) = &player.name {
            out.push(Chip {
                id: format!("find-chip-player-{index}"),
                label: tr_args!(language, "find.chip.player", "value" => name.clone()),
                action: ChipAction::Player(index),
            });
        }
        if player.colour != PlayerColour::Either {
            let colour = match player.colour {
                PlayerColour::White => tr!(language, "find.filter.colour_white"),
                PlayerColour::Black => tr!(language, "find.filter.colour_black"),
                PlayerColour::Either => "",
            };
            out.push(Chip {
                id: format!("find-chip-colour-{index}"),
                label: tr_args!(language, "find.chip.colour", "value" => colour),
                action: ChipAction::Colour(index),
            });
        }
        if let Some(range) = player.rating {
            let min = format_integer(language, i64::from(range.min));
            let max = format_integer(language, i64::from(range.max));
            out.push(Chip {
                id: format!("find-chip-rating-{index}"),
                label: tr_args!(language, "find.chip.rating", "min" => min, "max" => max),
                action: ChipAction::Rating(index),
            });
        }
    }
    if let Some(date) = filter.date_from {
        out.push(Chip {
            id: "find-chip-date-from".into(),
            label: tr_args!(language, "find.chip.date_from", "value" => format_date(date)),
            action: ChipAction::DateFrom,
        });
    }
    if let Some(date) = filter.date_to {
        out.push(Chip {
            id: "find-chip-date-to".into(),
            label: tr_args!(language, "find.chip.date_to", "value" => format_date(date)),
            action: ChipAction::DateTo,
        });
    }
    if let Some(result) = filter.result {
        out.push(Chip {
            id: "find-chip-result".into(),
            label: tr_args!(
                language,
                "find.chip.result",
                "value" => outcome_label(result, language)
            ),
            action: ChipAction::Result,
        });
    }
    if let Some(event) = &filter.event {
        out.push(Chip {
            id: "find-chip-event".into(),
            label: tr_args!(language, "find.chip.event", "value" => event.clone()),
            action: ChipAction::Event,
        });
    }
    if let Some(text) = &filter.text {
        out.push(Chip {
            id: "find-chip-text".into(),
            label: tr_args!(language, "find.chip.text", "value" => text.clone()),
            action: ChipAction::Text,
        });
    }
    if state.request().condition.is_some() {
        out.push(Chip {
            id: "find-chip-condition".into(),
            label: tr!(language, "find.chip.condition").to_owned(),
            action: ChipAction::Condition,
        });
    }
    out
}

fn outcome_label(outcome: Outcome, language: Language) -> &'static str {
    match outcome {
        Outcome::WhiteWins => "1-0",
        Outcome::BlackWins => "0-1",
        Outcome::Draw => "½-½",
        Outcome::Unknown => tr!(language, "find.result.unknown"),
    }
}

fn player_text(name: &Option<String>, title: &Option<String>, rating: &Option<i32>) -> String {
    let name = name.as_deref().unwrap_or("?");
    let title = title
        .as_deref()
        .map_or(String::new(), |value| format!("{value} "));
    match rating {
        Some(rating) => format!("{title}{name} ({rating})"),
        None => format!("{title}{name}"),
    }
}

impl FindGamesView {
    fn render_tabs(
        &self,
        language: Language,
        state: &FindGamesState,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let mut tabs = div()
            .id("find-tabs")
            .flex()
            .flex_row()
            .items_center()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0();
        for (tab, label) in [
            (FindGamesTab::Games, tr!(language, "find.tab.games")),
            (FindGamesTab::Players, tr!(language, "find.tab.players")),
            (
                FindGamesTab::Tournaments,
                tr!(language, "find.tab.tournaments"),
            ),
        ] {
            let selected = state.tab() == tab;
            let id = match tab {
                FindGamesTab::Games => "find-tab-games",
                FindGamesTab::Players => "find-tab-players",
                FindGamesTab::Tournaments => "find-tab-tournaments",
            };
            let button = Button::new(
                id,
                label,
                if selected {
                    ButtonKind::Primary
                } else {
                    ButtonKind::Quiet
                },
            )
            .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                view.emit(FindGamesEvent::Tab(tab), cx);
            }))
            .render(cx);
            tabs = tabs.child(button);
        }
        tabs
    }

    fn render_header(
        &self,
        language: Language,
        state: &FindGamesState,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let count = if state.tab() == FindGamesTab::Games {
            state.total().map(|total| {
                tr_plural!(
                    language,
                    "find.games.count.one",
                    "find.games.count.other",
                    total
                )
            })
        } else if state.tab() == FindGamesTab::Players {
            state.player_total().map(|total| {
                tr_plural!(
                    language,
                    "find.players.count.one",
                    "find.players.count.other",
                    total
                )
            })
        } else {
            state.tournament_total().map(|total| {
                tr_plural!(
                    language,
                    "find.tournaments.count.one",
                    "find.tournaments.count.other",
                    total
                )
            })
        };
        let mut head = div()
            .id("find-header")
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(theme.spacing.md))
            .w_full()
            .min_w_0()
            .child(
                div()
                    .id("find-title")
                    .role(Role::Heading)
                    .aria_level(2)
                    .text_size(px(theme.text.lg))
                    .text_color(theme.palette.text)
                    .child(tr!(language, "find.title")),
            );
        if let Some(count) = count {
            head = head.child(
                div()
                    .id("find-count")
                    .debug_selector(|| "find-count".to_owned())
                    .role(Role::Status)
                    .aria_label(count.clone())
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(count),
            );
        }
        head
    }

    fn render_filter_field(
        &self,
        _language: Language,
        theme: Theme,
        id: &'static str,
        label: &str,
        input: &Entity<TextInputView>,
    ) -> Stateful<gpui::Div> {
        div()
            .id(id)
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w(px(124.0))
            .flex_none()
            .child(
                div()
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(label.to_owned()),
            )
            .child(input.clone())
    }

    fn render_filter_bar(
        &self,
        language: Language,
        state: &FindGamesState,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let colour = state
            .filter()
            .players
            .first()
            .map_or(PlayerColour::Either, |item| item.colour);
        let colour_label = match colour {
            PlayerColour::Either => tr!(language, "find.filter.colour_either"),
            PlayerColour::White => tr!(language, "find.filter.colour_white"),
            PlayerColour::Black => tr!(language, "find.filter.colour_black"),
        };
        let colour_enabled = !state.filter().players.is_empty();
        let colour_button = Button::new("find-filter-colour", colour_label, ButtonKind::Secondary)
            .disabled(!colour_enabled)
            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| view.cycle_colour(cx)))
            .render(cx);
        let result_label = state.filter().result.map_or_else(
            || tr!(language, "find.filter.result_any"),
            |result| outcome_label(result, language),
        );
        let result_button = Button::new("find-filter-result", result_label, ButtonKind::Secondary)
            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| view.cycle_result(cx)))
            .render(cx);
        let mut bar = div()
            .id("find-filter-bar")
            .flex()
            .flex_row()
            .flex_wrap()
            .items_end()
            .gap(px(theme.spacing.sm))
            .w_full()
            .min_w_0()
            .child(self.render_filter_field(
                language,
                theme,
                "find-field-player",
                tr!(language, "find.filter.player"),
                &self.player_input,
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(theme.spacing.xs))
                    .child(
                        div()
                            .text_size(px(theme.text.xs))
                            .text_color(theme.palette.muted_text)
                            .child(tr!(language, "find.filter.colour")),
                    )
                    .child(colour_button),
            )
            .child(self.render_filter_field(
                language,
                theme,
                "find-field-min-elo",
                tr!(language, "find.filter.min_elo"),
                &self.min_elo_input,
            ))
            .child(self.render_filter_field(
                language,
                theme,
                "find-field-max-elo",
                tr!(language, "find.filter.max_elo"),
                &self.max_elo_input,
            ))
            .child(self.render_filter_field(
                language,
                theme,
                "find-field-date-from",
                tr!(language, "find.filter.date_from"),
                &self.date_from_input,
            ))
            .child(self.render_filter_field(
                language,
                theme,
                "find-field-date-to",
                tr!(language, "find.filter.date_to"),
                &self.date_to_input,
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(theme.spacing.xs))
                    .child(
                        div()
                            .text_size(px(theme.text.xs))
                            .text_color(theme.palette.muted_text)
                            .child(tr!(language, "find.filter.result")),
                    )
                    .child(result_button),
            )
            .child(self.render_filter_field(
                language,
                theme,
                "find-field-event",
                tr!(language, "find.filter.event"),
                &self.event_input,
            ))
            .child(self.render_filter_field(
                language,
                theme,
                "find-field-text",
                tr!(language, "find.filter.text"),
                &self.text_input,
            ))
            .child(self.render_filter_field(
                language,
                theme,
                "find-field-condition",
                tr!(language, "find.filter.condition"),
                &self.condition_input,
            ));
        let active = chips(state, language);
        if !active.is_empty() {
            let mut chip_row = div()
                .id("find-chips")
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(theme.spacing.xs))
                .w_full()
                .min_w_0();
            for chip in active {
                let action = chip.action;
                let button = Button::new(chip.id, chip.label, ButtonKind::Quiet)
                    .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                        view.clear_chip(action, cx);
                    }))
                    .render(cx);
                chip_row = chip_row.child(button);
            }
            let clear = Button::new(
                "find-chips-clear",
                tr!(language, "find.filter.clear_all"),
                ButtonKind::Quiet,
            )
            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| view.clear_all(cx)))
            .render(cx);
            bar = bar.child(chip_row.child(clear));
        }
        bar
    }

    fn render_progress(
        &self,
        language: Language,
        state: &FindGamesState,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<gpui::Div>> {
        if !state.loading() && state.error().is_none() && state.progress().is_none() {
            return None;
        }
        let theme = Theme::current(cx);
        let mut row = div()
            .id("find-progress")
            .flex()
            .flex_row()
            .items_center()
            .gap(px(theme.spacing.sm))
            .w_full()
            .min_w_0();
        if state.loading() {
            let mut label = tr!(language, "find.loading").to_owned();
            if let Some(progress) = state.progress() {
                label = tr_args!(
                    language,
                    "find.condition.progress",
                    "scanned" => format_integer(language, progress.scanned.min(i64::MAX as u64) as i64),
                    "matched" => format_integer(language, progress.matched.min(i64::MAX as u64) as i64)
                );
            }
            let cancel = Button::new(
                "find-cancel",
                tr!(language, "find.cancel"),
                ButtonKind::Secondary,
            )
            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                view.emit(FindGamesEvent::Cancel, cx);
            }))
            .render(cx);
            row = row
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(theme.text.sm))
                        .text_color(theme.palette.muted_text)
                        .child(label),
                )
                .child(cancel);
        }
        if let Some(error) = state.error() {
            let problem = Problem::new(
                tr_args!(
                    language,
                    "find.error.message",
                    "detail" => error.to_string()
                ),
                tr!(language, "find.error.action"),
            );
            let dismiss = cx.listener(|view, _: &ClickEvent, _, cx| {
                view.emit(FindGamesEvent::DismissError, cx);
            });
            return Some(render_notice(
                cx,
                Notice {
                    id: "find-error",
                    dismiss_id: "find-error-dismiss",
                    problem: &problem,
                },
                dismiss,
            ));
        }
        Some(row)
    }

    fn sort_header(
        &self,
        _language: Language,
        theme: Theme,
        label: &str,
        sort: GameSort,
        state: &FindGamesState,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let active = state.order().sort == sort;
        let direction = if active {
            match state.order().direction {
                SortDirection::Ascending => "↑",
                SortDirection::Descending => "↓",
            }
        } else {
            ""
        };
        let text = format!("{label} {direction}").trim().to_owned();
        let next = if active {
            match state.order().direction {
                SortDirection::Ascending => SortDirection::Descending,
                SortDirection::Descending => SortDirection::Ascending,
            }
        } else {
            SortDirection::Descending
        };
        let id = format!("find-sort-{:?}", sort);
        Button::new(id, text, ButtonKind::Quiet)
            .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                view.emit(FindGamesEvent::Sort(sort, next), cx);
            }))
            .render(cx)
            .text_size(px(theme.text.xs))
    }

    fn render_games_table_header(
        &self,
        language: Language,
        state: &FindGamesState,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        div()
            .id("find-games-header")
            .flex()
            .flex_row()
            .items_center()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .px(px(theme.spacing.xs))
            .child(div().w(px(56.0)).flex_none().child(self.sort_header(
                language,
                theme,
                tr!(language, "find.column.id"),
                GameSort::Id,
                state,
                cx,
            )))
            .child(div().flex_1().min_w_0().child(self.sort_header(
                language,
                theme,
                tr!(language, "find.column.white"),
                GameSort::WhiteElo,
                state,
                cx,
            )))
            .child(div().flex_1().min_w_0().child(self.sort_header(
                language,
                theme,
                tr!(language, "find.column.black"),
                GameSort::BlackElo,
                state,
                cx,
            )))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "find.column.event")),
            )
            .child(
                div()
                    .w(px(64.0))
                    .flex_none()
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "find.column.result")),
            )
            .child(div().w(px(96.0)).flex_none().child(self.sort_header(
                language,
                theme,
                tr!(language, "find.column.date"),
                GameSort::Date,
                state,
                cx,
            )))
            .child(div().w(px(56.0)).flex_none().child(self.sort_header(
                language,
                theme,
                tr!(language, "find.column.plies"),
                GameSort::PlyCount,
                state,
                cx,
            )))
    }

    fn render_game_item(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let Some(state) = self.state.clone() else {
            return div().id("find-row-missing").into_any_element();
        };
        let Some(row) = state.rows().nth(index).cloned() else {
            return div().id("find-row-missing").into_any_element();
        };
        if index + 3 >= state.rows().len()
            && state.has_more_games()
            && !state.loading()
            && self.last_load_more != state.rows().len()
        {
            self.last_load_more = state.rows().len();
            self.emit(FindGamesEvent::LoadMore, cx);
        }
        let selected = state.selected() == Some(index);
        let white = player_text(&row.white, &row.white_title, &row.white_rating);
        let black = player_text(&row.black, &row.black_title, &row.black_rating);
        let date = row.date.clone().unwrap_or_default();
        let result = outcome_label(row.result, language);
        let plies = format_integer(language, i64::from(row.ply_count));
        let aria = tr_args!(
            language,
            "find.row.games_aria",
            "white" => white,
            "black" => black,
            "result" => result,
            "date" => date
        );
        let id = row.id;
        let debug_id = format!("find-game-row-{index}");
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
            .on_click(cx.listener(move |view, event: &ClickEvent, _, cx| {
                view.emit(FindGamesEvent::Select(Some(index)), cx);
                if event.click_count() >= 2 {
                    view.emit(FindGamesEvent::OpenGame(id), cx);
                }
            }))
            .child(div().w(px(56.0)).flex_none().child(format_integer(
                language,
                row.id.0.min(i64::MAX as u64) as i64,
            )))
            .child(div().flex_1().min_w_0().truncate().child(white))
            .child(div().flex_1().min_w_0().truncate().child(black))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(row.event.unwrap_or_default()),
            )
            .child(div().w(px(64.0)).flex_none().child(result))
            .child(div().w(px(96.0)).flex_none().truncate().child(date))
            .child(div().w(px(56.0)).flex_none().child(plies))
            .into_any_element()
    }

    fn render_players_table(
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

    fn render_tournaments_table(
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

    fn render_games(
        &mut self,
        language: Language,
        state: &FindGamesState,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = Theme::current(cx);
        let rows = cx.processor(|view, index: usize, _, cx| view.render_game_item(index, cx));
        let list_box = div()
            .id("find-games-list-box")
            .debug_selector(|| "find-games-list-box".to_owned())
            .relative()
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .w_full()
            .track_focus(&self.list_focus)
            .tab_index(0)
            .role(Role::List)
            .aria_label(tr!(language, "find.games.label"))
            .focus(move |style| crate::apply_theme::apply_focus(style, &theme))
            .on_key_down(cx.listener(Self::game_key))
            .child(list(self.list_state.clone(), rows).size_full());
        let mut body = div()
            .id("find-games-page")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .flex_1()
            .min_h_0()
            .w_full()
            .child(self.render_games_table_header(language, state, cx));
        if state.rows().len() == 0 && !state.loading() {
            let has_filter = !chips(state, language).is_empty();
            let (title, description) = if has_filter {
                let chip = chips(state, language)
                    .first()
                    .map(|chip| chip.label.clone())
                    .unwrap_or_default();
                (
                    tr!(language, "find.empty.filtered.title"),
                    tr_args!(language, "find.empty.filtered.description", "filter" => chip),
                )
            } else {
                (
                    tr!(language, "find.empty.title"),
                    tr!(language, "find.empty.description").to_owned(),
                )
            };
            body = body.child(
                div()
                    .id("find-games-empty-wrap")
                    .debug_selector(|| "find-games-empty".to_owned())
                    .child(EmptyState::new("find-games-empty", title, description).render(cx)),
            );
        } else {
            body = body.child(list_box);
        }
        body.into_any_element()
    }
}

impl Render for FindGamesView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let language = Language::current(cx);
        let theme = Theme::current(cx);
        let Some(state) = self.state.clone() else {
            return div()
                .id("find-games-view")
                .flex()
                .flex_col()
                .size_full()
                .bg(theme.palette.background);
        };
        let mut panel = div()
            .id("find-games-view")
            .debug_selector(|| "find-games-view".to_owned())
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .p(px(theme.spacing.lg))
            .size_full()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .bg(theme.palette.background)
            .child(self.render_header(language, &state, cx))
            .child(self.render_tabs(language, &state, cx));
        if let Some(progress) = self.render_progress(language, &state, cx) {
            panel = panel.child(progress);
        }
        let tab = state.tab();
        panel = match tab {
            FindGamesTab::Games => panel.child(self.render_filter_bar(language, &state, cx)),
            FindGamesTab::Players => panel.child(self.render_filter_bar(language, &state, cx)),
            FindGamesTab::Tournaments => panel.child(self.render_filter_bar(language, &state, cx)),
        };
        let content = match tab {
            FindGamesTab::Games => self.render_games(language, &state, cx),
            FindGamesTab::Players => self.render_players_table(language, &state, cx),
            FindGamesTab::Tournaments => self.render_tournaments_table(language, &state, cx),
        };
        panel.child(content)
    }
}

impl Focusable for FindGamesView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.list_focus.clone()
    }
}
