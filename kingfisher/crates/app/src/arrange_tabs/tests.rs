use std::path::PathBuf;

use kingfisher_domain::edit_tree::Revision;
use kingfisher_domain::parse_pgn::parse_game;

use super::*;
use crate::open_game::{FilePlace, FileStamp, GameKey};

struct Fixture {
    tabs: Tabs,
    first: TabId,
}

fn fixture() -> Fixture {
    let tabs = Tabs::new();
    let first = tabs.active().unwrap();
    Fixture { tabs, first }
}

fn file_game(path: &str, index: usize) -> TabContent {
    let place = FilePlace {
        path: PathBuf::from(path),
        index,
        key: GameKey::of_text("1. e4 *"),
        stamp: FileStamp::new(1, Some(2), [3; 32]),
    };
    TabContent::game(EditedGame::from_restored(
        parse_game("1. e4 *").tree,
        GameOrigin::File(place),
        false,
    ))
}

#[test]
fn new_tabs_start_with_one_active_start_tab() {
    let fixture = fixture();
    assert_eq!(fixture.tabs.len(), 1);
    assert!(!fixture.tabs.is_empty());
    assert_eq!(fixture.tabs.active(), Some(fixture.first));
    assert!(matches!(
        fixture.tabs.active_tab().unwrap().content(),
        TabContent::Start
    ));
}

#[test]
fn start_tab_has_stable_id_and_title() {
    let fixture = fixture();
    let tab = fixture.tabs.active_tab().unwrap();
    assert_eq!(tab.id(), fixture.first);
    assert_eq!(tab.title(), "New tab");
    assert!(!tab.content().is_unsaved());
    assert_eq!(fixture.first.get(), 1);
    assert_eq!(fixture.first.to_string(), "1");
    assert!(tab.content().as_game().is_none());
}

#[test]
fn tabs_get_fresh_ids_and_reopened_tabs_never_reuse_an_id() {
    let mut fixture = fixture();
    let second = fixture.tabs.open(TabContent::Start);
    let third = fixture.tabs.open(TabContent::Start);
    assert_ne!(fixture.first, second);
    assert_ne!(second, third);
    assert_eq!(fixture.tabs.active(), Some(third));
    fixture.tabs.tab_mut(second).unwrap().set_title("Custom");
    assert_eq!(fixture.tabs.tab(second).unwrap().title(), "Custom");
    assert_eq!(
        fixture.tabs.close(third).unwrap(),
        CloseOutcome::Closed(vec![third])
    );
    let reopened = fixture.tabs.reopen_closed().unwrap();
    assert_ne!(reopened, third);
    assert_eq!(fixture.tabs.closed_count(), 0);
    assert_eq!(fixture.tabs.active(), Some(reopened));
    assert!(fixture.tabs.reopen_closed().is_none());
}

#[test]
fn closing_active_tabs_selects_the_neighbour_or_none_when_empty() {
    let mut fixture = fixture();
    let second = fixture.tabs.open(TabContent::Start);
    let third = fixture.tabs.open(TabContent::Start);
    fixture.tabs.close(second).unwrap();
    assert_eq!(fixture.tabs.active(), Some(third));
    fixture.tabs.close(third).unwrap();
    assert_eq!(fixture.tabs.active(), Some(fixture.first));
    fixture.tabs.close(fixture.first).unwrap();
    assert_eq!(fixture.tabs.active(), None);
    assert!(fixture.tabs.is_empty());
    assert!(fixture.tabs.next_tab().is_none());
    assert!(fixture.tabs.previous_tab().is_none());
}

#[test]
fn closing_a_changed_tab_needs_a_decision_and_discard_closes_it() {
    let mut fixture = fixture();
    let game = EditedGame::from_restored(parse_game("1. e4 *").tree, GameOrigin::New, true);
    let changed = fixture.tabs.open(TabContent::game(game));
    assert!(fixture.tabs.tab(changed).unwrap().content().is_unsaved());
    assert_eq!(
        fixture.tabs.close(changed).unwrap(),
        CloseOutcome::NeedsDecision(vec![changed])
    );
    assert!(fixture.tabs.tab(changed).is_some());
    fixture.tabs.close_discard(changed).unwrap();
    assert!(fixture.tabs.tab(changed).is_none());
    assert_eq!(fixture.tabs.closed_count(), 1);
}

#[test]
fn close_others_checks_all_changed_tabs_first_then_closes_in_one_step() {
    let mut fixture = fixture();
    let clean = fixture.tabs.open(TabContent::Start);
    let changed_game = EditedGame::from_restored(parse_game("1. e4 *").tree, GameOrigin::New, true);
    let changed = fixture.tabs.open(TabContent::game(changed_game));
    assert_eq!(
        fixture.tabs.close_others(clean).unwrap(),
        CloseOutcome::NeedsDecision(vec![changed])
    );
    assert_eq!(fixture.tabs.len(), 3);
    let closed = fixture.tabs.close_others_discard(clean).unwrap();
    assert_eq!(closed.len(), 2);
    assert_eq!(fixture.tabs.len(), 1);
    assert_eq!(fixture.tabs.active(), Some(clean));
    let clean_others = fixture.tabs.close_others(clean).unwrap();
    assert_eq!(clean_others, CloseOutcome::Closed(Vec::new()));
}

#[test]
fn close_others_on_clean_tabs_keeps_target_active_and_remembers_closed() {
    let mut fixture = fixture();
    let second = fixture.tabs.open(TabContent::Start);
    let third = fixture.tabs.open(TabContent::Start);
    fixture.tabs.activate(second).unwrap();
    let outcome = fixture.tabs.close_others(second).unwrap();
    assert_eq!(outcome, CloseOutcome::Closed(vec![fixture.first, third]));
    assert_eq!(fixture.tabs.len(), 1);
    assert_eq!(fixture.tabs.active(), Some(second));
    assert_eq!(fixture.tabs.closed_count(), 2);
}

#[test]
fn closed_history_is_bounded_and_keeps_the_most_recent_tabs() {
    let mut fixture = fixture();
    for _ in 0..CLOSED_LIMIT + 5 {
        let id = fixture.tabs.open(TabContent::Start);
        fixture.tabs.close(id).unwrap();
    }
    assert_eq!(fixture.tabs.closed_count(), CLOSED_LIMIT);
}

#[test]
fn reorder_moves_tabs_and_rejects_unknown_ids_and_positions() {
    let mut fixture = fixture();
    let second = fixture.tabs.open(TabContent::Start);
    let third = fixture.tabs.open(TabContent::Start);
    fixture.tabs.activate(second).unwrap();
    fixture.tabs.reorder(third, 0).unwrap();
    let order: Vec<TabId> = fixture.tabs.tabs().iter().map(Tab::id).collect();
    assert_eq!(order, vec![third, fixture.first, second]);
    assert_eq!(fixture.tabs.active(), Some(second));
    assert!(matches!(
        fixture.tabs.reorder(third, 9),
        Err(ArrangeTabsError::InvalidPosition(9))
    ));
}

fn ghost_id() -> TabId {
    let mut other = Tabs::new();
    let mut last = other.open(TabContent::Start);
    for _ in 0..5 {
        last = other.open(TabContent::Start);
    }
    last
}

#[test]
fn unknown_tab_ids_are_rejected_by_selection_operations() {
    let mut fixture = fixture();
    let ghost = ghost_id();
    assert!(matches!(
        fixture.tabs.reorder(ghost, 0),
        Err(ArrangeTabsError::UnknownTab(_))
    ));
    assert!(matches!(
        fixture.tabs.activate(ghost),
        Err(ArrangeTabsError::UnknownTab(_))
    ));
}

#[test]
fn unknown_tab_ids_are_rejected_by_close_operations() {
    let mut fixture = fixture();
    let ghost = ghost_id();
    assert!(matches!(
        fixture.tabs.close(ghost),
        Err(ArrangeTabsError::UnknownTab(_))
    ));
    assert!(matches!(
        fixture.tabs.close_discard(ghost),
        Err(ArrangeTabsError::UnknownTab(_))
    ));
    assert!(matches!(
        fixture.tabs.close_others(ghost),
        Err(ArrangeTabsError::UnknownTab(_))
    ));
    assert!(matches!(
        fixture.tabs.close_others_discard(ghost),
        Err(ArrangeTabsError::UnknownTab(_))
    ));
}

#[test]
fn next_and_previous_cycle_and_wrap_around() {
    let mut fixture = fixture();
    let second = fixture.tabs.open(TabContent::Start);
    let third = fixture.tabs.open(TabContent::Start);
    assert_eq!(fixture.tabs.next_tab(), Some(fixture.first));
    assert_eq!(fixture.tabs.next_tab(), Some(second));
    assert_eq!(fixture.tabs.previous_tab(), Some(fixture.first));
    assert_eq!(fixture.tabs.previous_tab(), Some(third));
    assert_eq!(fixture.tabs.active(), Some(third));
}

#[test]
fn opening_an_already_open_file_game_activates_that_tab() {
    let mut fixture = fixture();
    let first = fixture.tabs.open(file_game("games.pgn", 0));
    assert_eq!(fixture.tabs.tab(first).unwrap().title(), "games.pgn");
    fixture.tabs.reorder(first, 0).unwrap();
    fixture.tabs.activate(fixture.first).unwrap();
    let duplicate = fixture.tabs.open(file_game("games.pgn", 0));
    assert_eq!(duplicate, first);
    assert_eq!(fixture.tabs.active(), Some(first));
    assert_eq!(fixture.tabs.len(), 2);
    let other = fixture.tabs.open(file_game("games.pgn", 1));
    assert_ne!(other, first);
    assert_eq!(fixture.tabs.tab(other).unwrap().title(), "games.pgn · 2");
    let titled = fixture.tabs.open_titled(TabContent::Start, "Named".into());
    assert_eq!(fixture.tabs.tab(titled).unwrap().title(), "Named");
    let reopened_duplicate = {
        fixture.tabs.close(other).unwrap();
        fixture.tabs.open(file_game("games.pgn", 0))
    };
    assert_eq!(reopened_duplicate, first);
}

#[test]
fn tab_content_reports_unsaved_state_for_start_and_games() {
    let start = TabContent::Start;
    assert!(!start.is_unsaved());
    let clean = TabContent::game(EditedGame::new());
    assert!(!clean.is_unsaved());
    let dirty = TabContent::game(EditedGame::from_restored(
        parse_game("1. e4 *").tree,
        GameOrigin::New,
        true,
    ));
    assert!(dirty.is_unsaved());
    let mut fixture = fixture();
    let id = fixture.tabs.open(file_game("db.pgn", 0));
    let tab = fixture.tabs.tab_mut(id).unwrap();
    tab.set_title("Renamed");
    assert_eq!(tab.title(), "Renamed");
    let game = tab.content_mut().as_game_mut().unwrap();
    game.mark_saved(Revision::from(0));
    assert!(!game.is_unsaved());
}
