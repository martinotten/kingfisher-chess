use std::rc::Rc;

use gpui::{App, AppContext as _, Context, Entity, ListAlignment, ListState, WeakEntity, px};
use kingfisher_app::find_games::PositionMatch;
use kingfisher_domain::game_tree::Outcome;

use super::{FilterField, FindGamesAccess, FindGamesEvent, FindGamesView, ROW_HEIGHT};
use crate::apply_theme::{Select, SelectOption};
use crate::enter_text::TextInputView;
use crate::navigate_rows::ShownRows;
use crate::translate_text::{Language, tr};

fn field_labels(language: Language, field: FilterField) -> (String, String) {
    match field {
        FilterField::Player => (
            tr!(language, "find.filter.player_placeholder").to_owned(),
            tr!(language, "find.filter.player").to_owned(),
        ),
        FilterField::MinElo => (
            tr!(language, "find.filter.min_elo_placeholder").to_owned(),
            tr!(language, "find.filter.min_elo").to_owned(),
        ),
        FilterField::MaxElo => (
            tr!(language, "find.filter.max_elo_placeholder").to_owned(),
            tr!(language, "find.filter.max_elo").to_owned(),
        ),
        FilterField::DateFrom => (
            tr!(language, "find.filter.date_from_placeholder").to_owned(),
            tr!(language, "find.filter.date_from").to_owned(),
        ),
        FilterField::DateTo => (
            tr!(language, "find.filter.date_to_placeholder").to_owned(),
            tr!(language, "find.filter.date_to").to_owned(),
        ),
        FilterField::Event => (
            tr!(language, "find.filter.event_placeholder").to_owned(),
            tr!(language, "find.filter.event").to_owned(),
        ),
        FilterField::Text => (
            tr!(language, "find.filter.text_placeholder").to_owned(),
            tr!(language, "find.filter.text").to_owned(),
        ),
        FilterField::Condition => (
            tr!(language, "find.filter.condition_placeholder").to_owned(),
            tr!(language, "find.filter.condition").to_owned(),
        ),
    }
}

fn make_input(
    cx: &mut Context<FindGamesView>,
    weak: WeakEntity<FindGamesView>,
    field: FilterField,
    language: Language,
) -> Entity<TextInputView> {
    let (placeholder, label) = field_labels(language, field);
    cx.new(move |cx| {
        let change_weak = weak.clone();
        let submit_weak = weak;
        TextInputView::new(cx, placeholder, label, false)
            .on_change(move |text, cx| {
                let weak = change_weak.clone();
                cx.defer(move |cx| {
                    drop(weak.update(cx, |view, cx| view.on_input_changed(field, text, cx)));
                });
            })
            .on_submit(move |_, _, cx| {
                let weak = submit_weak.clone();
                cx.defer(move |cx| {
                    drop(weak.update(cx, |view, cx| view.submit_inputs(cx)));
                });
            })
    })
}

pub(super) fn result_index(choice: Option<Outcome>) -> usize {
    match choice {
        None => 0,
        Some(Outcome::WhiteWins) => 1,
        Some(Outcome::BlackWins) => 2,
        Some(Outcome::Draw) => 3,
        Some(Outcome::Unknown) => 4,
    }
}

pub(super) fn choice_for_result(index: usize) -> Option<Outcome> {
    match index {
        1 => Some(Outcome::WhiteWins),
        2 => Some(Outcome::BlackWins),
        3 => Some(Outcome::Draw),
        4 => Some(Outcome::Unknown),
        _ => None,
    }
}

fn result_options(language: Language) -> Vec<SelectOption> {
    vec![
        SelectOption::new("any", tr!(language, "find.result.any")),
        SelectOption::new("white", tr!(language, "find.result.white")),
        SelectOption::new("black", tr!(language, "find.result.black")),
        SelectOption::new("draw", tr!(language, "find.result.draw")),
        SelectOption::new("unknown", tr!(language, "find.result.unknown_label")),
    ]
}

fn position_options(language: Language) -> Vec<SelectOption> {
    vec![
        SelectOption::new("exact", tr!(language, "find.position.exact")),
        SelectOption::new("contained", tr!(language, "find.position.contained")),
    ]
}

pub(super) fn build_result_select(
    cx: &mut Context<FindGamesView>,
    weak: WeakEntity<FindGamesView>,
    language: Language,
    selected: Option<Outcome>,
) -> Entity<Select> {
    let index = result_index(selected);
    cx.new(move |cx| {
        Select::new(
            cx,
            "find-result-select",
            tr!(language, "find.filter.result"),
            result_options(language),
        )
        .selected(Some(index))
        .on_select(move |index, _, cx| {
            drop(weak.update(cx, |view, cx| view.choose_result(index, cx)));
        })
    })
}

pub(super) fn build_position_select(
    cx: &mut Context<FindGamesView>,
    weak: WeakEntity<FindGamesView>,
    language: Language,
    selected: PositionMatch,
) -> Entity<Select> {
    let index = usize::from(selected == PositionMatch::Contained);
    cx.new(move |cx| {
        Select::new(
            cx,
            "find-position-select",
            tr!(language, "find.filter.position_match"),
            position_options(language),
        )
        .selected(Some(index))
        .on_select(move |index, _, cx| {
            drop(weak.update(cx, |view, cx| view.choose_position(index, cx)));
        })
    })
}

struct FilterInputs {
    player: Entity<TextInputView>,
    min_elo: Entity<TextInputView>,
    max_elo: Entity<TextInputView>,
    date_from: Entity<TextInputView>,
    date_to: Entity<TextInputView>,
    event: Entity<TextInputView>,
    text: Entity<TextInputView>,
    condition: Entity<TextInputView>,
}

fn make_filter_inputs(
    cx: &mut Context<FindGamesView>,
    weak: WeakEntity<FindGamesView>,
    language: Language,
) -> FilterInputs {
    FilterInputs {
        player: make_input(cx, weak.clone(), FilterField::Player, language),
        min_elo: make_input(cx, weak.clone(), FilterField::MinElo, language),
        max_elo: make_input(cx, weak.clone(), FilterField::MaxElo, language),
        date_from: make_input(cx, weak.clone(), FilterField::DateFrom, language),
        date_to: make_input(cx, weak.clone(), FilterField::DateTo, language),
        event: make_input(cx, weak.clone(), FilterField::Event, language),
        text: make_input(cx, weak.clone(), FilterField::Text, language),
        condition: make_input(cx, weak, FilterField::Condition, language),
    }
}

impl FindGamesView {
    /// Creates the view with its filter inputs.
    pub fn new(access: FindGamesAccess, cx: &mut Context<Self>) -> Self {
        let state = access.read(cx);
        let weak = cx.weak_entity();
        let language = Language::current(cx);
        let inputs = make_filter_inputs(cx, weak.clone(), language);
        let players_search = make_search_input(cx, weak.clone(), language, SearchKind::Players);
        let tournaments_search =
            make_search_input(cx, weak.clone(), language, SearchKind::Tournaments);
        let (result_select, position_select) = make_selects(cx, weak, language);
        let mut view = Self {
            access,
            state: None,
            handler: None,
            player_input: inputs.player,
            min_elo_input: inputs.min_elo,
            max_elo_input: inputs.max_elo,
            date_from_input: inputs.date_from,
            date_to_input: inputs.date_to,
            event_input: inputs.event,
            text_input: inputs.text,
            condition_input: inputs.condition,
            players_search,
            tournaments_search,
            result_select,
            position_select,
            result_choice: None,
            position_match: PositionMatch::default(),
            synced_filter: None,
            pending_filter_echo: None,
            synced_player_search: None,
            pending_player_echo: None,
            synced_tournament_search: None,
            pending_tournament_echo: None,
            list_state: ListState::new(0, ListAlignment::Top, px(ROW_HEIGHT)),
            players_list: ListState::new(0, ListAlignment::Top, px(ROW_HEIGHT)),
            tournaments_list: ListState::new(0, ListAlignment::Top, px(ROW_HEIGHT)),
            shown_games: ShownRows::default(),
            shown_players: ShownRows::default(),
            shown_tournaments: ShownRows::default(),
            list_focus: cx.focus_handle().tab_stop(true),
            players_focus: cx.focus_handle().tab_stop(true),
            tournaments_focus: cx.focus_handle().tab_stop(true),
            selected_player: None,
            selected_tournament: None,
            filters_expanded: false,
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

#[derive(Clone, Copy)]
enum SearchKind {
    Players,
    Tournaments,
}

fn make_selects(
    cx: &mut Context<FindGamesView>,
    weak: WeakEntity<FindGamesView>,
    language: Language,
) -> (Entity<Select>, Entity<Select>) {
    let result = build_result_select(cx, weak.clone(), language, None);
    let position = build_position_select(cx, weak, language, PositionMatch::default());
    (result, position)
}

fn make_search_input(
    cx: &mut Context<FindGamesView>,
    weak: WeakEntity<FindGamesView>,
    language: Language,
    kind: SearchKind,
) -> Entity<TextInputView> {
    let (placeholder, label) = match kind {
        SearchKind::Players => (
            tr!(language, "find.players.search_placeholder"),
            tr!(language, "find.players.search"),
        ),
        SearchKind::Tournaments => (
            tr!(language, "find.tournaments.search_placeholder"),
            tr!(language, "find.tournaments.search"),
        ),
    };
    cx.new(move |cx| {
        TextInputView::new(cx, placeholder, label, false).on_change(move |text, cx| {
            drop(weak.update(cx, |view, cx| {
                let event = match kind {
                    SearchKind::Players => FindGamesEvent::PlayerSearch(text),
                    SearchKind::Tournaments => FindGamesEvent::TournamentSearch(text),
                };
                view.note_search_event(event, cx);
            }));
        })
    })
}
