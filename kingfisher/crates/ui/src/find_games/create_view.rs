use super::{FilterField, FindGamesAccess, FindGamesEvent, FindGamesView, ROW_HEIGHT};
use crate::enter_text::TextInputView;
use crate::translate_text::{Language, tr};
use gpui::{App, AppContext as _, Context, Entity, ListAlignment, ListState, px};
use std::rc::Rc;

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

impl FindGamesView {
    /// Creates the view with its filter inputs.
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
            players_len: 0,
            tournaments_len: 0,
            last_load_more: 0,
            last_load_players: 0,
            last_load_tournaments: 0,
            last_generation: 0,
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

    /// Sets the callback receiving view events.
    pub fn set_event_handler(&mut self, handler: impl Fn(FindGamesEvent, &mut App) + 'static) {
        self.handler = Some(Rc::new(handler));
    }
}
