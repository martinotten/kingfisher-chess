use std::rc::Rc;

use gpui::{App, AppContext as _, Context, Entity, ListAlignment, ListState, WeakEntity, px};
use kingfisher_app::find_games::PositionMatch;
use kingfisher_domain::game_tree::Outcome;

use super::{FilterField, FindGamesAccess, FindGamesEvent, FindGamesView, ROW_HEIGHT};
use crate::apply_theme::{Select, SelectOption};
use crate::enter_text::TextInputView;
use crate::navigate_rows::ShownRows;
use crate::translate_text::{Words, words};

fn field_labels(field: FilterField) -> (Words, Words) {
    match field {
        FilterField::Player => (
            words!("find.filter.player_placeholder"),
            words!("find.filter.player"),
        ),
        FilterField::MinElo => (
            words!("find.filter.min_elo_placeholder"),
            words!("find.filter.min_elo"),
        ),
        FilterField::MaxElo => (
            words!("find.filter.max_elo_placeholder"),
            words!("find.filter.max_elo"),
        ),
        FilterField::DateFrom => (
            words!("find.filter.date_from_placeholder"),
            words!("find.filter.date_from"),
        ),
        FilterField::DateTo => (
            words!("find.filter.date_to_placeholder"),
            words!("find.filter.date_to"),
        ),
        FilterField::Event => (
            words!("find.filter.event_placeholder"),
            words!("find.filter.event"),
        ),
        FilterField::Text => (
            words!("find.filter.text_placeholder"),
            words!("find.filter.text"),
        ),
        FilterField::Condition => (
            words!("find.filter.condition_placeholder"),
            words!("find.filter.condition"),
        ),
    }
}

fn make_input(
    cx: &mut Context<FindGamesView>,
    weak: WeakEntity<FindGamesView>,
    field: FilterField,
) -> Entity<TextInputView> {
    let (placeholder, label) = field_labels(field);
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

fn result_options() -> Vec<SelectOption> {
    vec![
        SelectOption::new("any", words!("find.result.any")),
        SelectOption::new("white", words!("find.result.white")),
        SelectOption::new("black", words!("find.result.black")),
        SelectOption::new("draw", words!("find.result.draw")),
        SelectOption::new("unknown", words!("find.result.unknown_label")),
    ]
}

fn position_options() -> Vec<SelectOption> {
    vec![
        SelectOption::new("exact", words!("find.position.exact")),
        SelectOption::new("contained", words!("find.position.contained")),
    ]
}

pub(super) fn build_result_select(
    cx: &mut Context<FindGamesView>,
    weak: WeakEntity<FindGamesView>,
    selected: Option<Outcome>,
) -> Entity<Select> {
    let index = result_index(selected);
    cx.new(move |cx| {
        Select::new(
            cx,
            "find-result-select",
            words!("find.filter.result"),
            result_options(),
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
    selected: PositionMatch,
) -> Entity<Select> {
    let index = usize::from(selected == PositionMatch::Contained);
    cx.new(move |cx| {
        Select::new(
            cx,
            "find-position-select",
            words!("find.filter.position_match"),
            position_options(),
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
) -> FilterInputs {
    FilterInputs {
        player: make_input(cx, weak.clone(), FilterField::Player),
        min_elo: make_input(cx, weak.clone(), FilterField::MinElo),
        max_elo: make_input(cx, weak.clone(), FilterField::MaxElo),
        date_from: make_input(cx, weak.clone(), FilterField::DateFrom),
        date_to: make_input(cx, weak.clone(), FilterField::DateTo),
        event: make_input(cx, weak.clone(), FilterField::Event),
        text: make_input(cx, weak.clone(), FilterField::Text),
        condition: make_input(cx, weak, FilterField::Condition),
    }
}

impl FindGamesView {
    /// Creates the view with its filter inputs.
    pub fn new(access: FindGamesAccess, cx: &mut Context<Self>) -> Self {
        let state = access.read(cx);
        let weak = cx.weak_entity();
        let inputs = make_filter_inputs(cx, weak.clone());
        let players_search = make_search_input(cx, weak.clone(), SearchKind::Players);
        let tournaments_search = make_search_input(cx, weak.clone(), SearchKind::Tournaments);
        let (result_select, position_select) = make_selects(cx, weak);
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
) -> (Entity<Select>, Entity<Select>) {
    let result = build_result_select(cx, weak.clone(), None);
    let position = build_position_select(cx, weak, PositionMatch::default());
    (result, position)
}

fn make_search_input(
    cx: &mut Context<FindGamesView>,
    weak: WeakEntity<FindGamesView>,
    kind: SearchKind,
) -> Entity<TextInputView> {
    let (placeholder, label) = match kind {
        SearchKind::Players => (
            words!("find.players.search_placeholder"),
            words!("find.players.search"),
        ),
        SearchKind::Tournaments => (
            words!("find.tournaments.search_placeholder"),
            words!("find.tournaments.search"),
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
