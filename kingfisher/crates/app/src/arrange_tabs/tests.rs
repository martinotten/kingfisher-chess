#![allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "tests assert all open, pending and closed tab details in one scenario"
)]

use std::path::PathBuf;

use kingfisher_domain::edit_tree::Revision;
use kingfisher_domain::parse_pgn::parse_game;

use super::*;
use crate::edit_game::{DatabasePlace, EditedGame, GameOrigin, Orientation};
use crate::locate_game::{FilePlace, FileStamp, GameKey, SavedUpdate, TabIssue, WriteOrder};

struct Fixture {
    tabs: Tabs,
    first: TabId,
}

fn fixture() -> Fixture {
    let tabs = Tabs::new();
    let first = tabs.active().unwrap();
    Fixture { tabs, first }
}

fn file_place(path: &str, index: usize) -> FilePlace {
    FilePlace {
        path: PathBuf::from(path),
        index,
        key: GameKey::of_text("1. e4 *"),
        stamp: FileStamp::new(1, Some(2), [3; 32]),
    }
}

fn pending(path: &str, index: usize, unsaved: bool) -> TabContent {
    TabContent::pending(PendingGame {
        pgn: "1. e4 *".into(),
        origin: GameOrigin::File(file_place(path, index)),
        orientation: Orientation::Black,
        selected: vec![0],
        unsaved,
        select_end: false,
        issue: None,
    })
}

fn file_game(path: &str, index: usize) -> TabContent {
    TabContent::game(EditedGame::from_restored(
        parse_game("1. e4 *").tree,
        GameOrigin::File(file_place(path, index)),
        false,
    ))
}

fn ghost_id() -> TabId {
    let mut other = Tabs::new();
    let mut last = other.open_new(TabContent::Start);
    for _ in 0..5 {
        last = other.open_new(TabContent::Start);
    }
    last
}

#[test]
fn new_tabs_start_with_one_active_start_tab() {
    let fixture = fixture();
    assert_eq!(fixture.tabs.len(), 1);
    assert!(!fixture.tabs.is_empty());
    assert_eq!(fixture.tabs.active(), Some(fixture.first));
    assert_eq!(fixture.tabs.active_tab().unwrap().title(), TabTitle::Start);
    assert!(matches!(
        fixture.tabs.active_tab().unwrap().content(),
        TabContent::Start
    ));
}

#[test]
fn start_tab_has_stable_id_and_language_free_title() {
    let fixture = fixture();
    let tab = fixture.tabs.active_tab().unwrap();
    assert_eq!(tab.id(), fixture.first);
    assert!(!tab.content().is_unsaved());
    assert!(!tab.needs_decision());
    assert_eq!(fixture.first.get(), 1);
    assert_eq!(fixture.first.to_string(), "1");
    assert!(tab.content().as_game().is_none());
    assert!(tab.content().as_pending().is_none());
}

#[test]
fn tabs_get_fresh_ids_and_reopened_tabs_never_reuse_an_id() {
    let mut fixture = fixture();
    let second = fixture.tabs.open_new(TabContent::Start);
    let third = fixture.tabs.open_new(TabContent::Start);
    assert_ne!(fixture.first, second);
    assert_ne!(second, third);
    assert_eq!(fixture.tabs.active(), Some(third));
    let id = fixture.tabs.open_new(file_game("games.pgn", 0));
    let game = fixture
        .tabs
        .tab_mut(id)
        .unwrap()
        .content_mut()
        .as_game_mut()
        .unwrap();
    game.set_origin(GameOrigin::File(crate::locate_game::FilePlace {
        path: PathBuf::from("renamed.pgn"),
        index: 2,
        key: crate::locate_game::GameKey::of_text("1. e4 *"),
        stamp: crate::locate_game::FileStamp::new(1, None, [0; 32]),
    }));
    assert_eq!(
        fixture.tabs.tab(id).unwrap().title(),
        TabTitle::File {
            path: PathBuf::from("renamed.pgn"),
            index: 2
        }
    );
    assert_eq!(fixture.tabs.tab(second).unwrap().title(), TabTitle::Start);
    assert_eq!(
        fixture.tabs.close(third).unwrap(),
        CloseOutcome::Closed(vec![third])
    );
    let reopened = fixture.tabs.reopen_closed().unwrap();
    assert_ne!(reopened, third);
    assert_eq!(fixture.tabs.closed_count(), 0);
    assert!(fixture.tabs.reopen_closed().is_none());
}

#[test]
fn closing_active_tabs_selects_the_neighbour_or_none_when_empty() {
    let mut fixture = fixture();
    let second = fixture.tabs.open_new(TabContent::Start);
    let third = fixture.tabs.open_new(TabContent::Start);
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
    let changed = fixture.tabs.open_new(TabContent::game(game));
    assert!(fixture.tabs.tab(changed).unwrap().content().is_unsaved());
    assert_eq!(
        fixture.tabs.close(changed).unwrap(),
        CloseOutcome::NeedsDecision(vec![changed])
    );
    fixture.tabs.close_discard(changed).unwrap();
    assert!(fixture.tabs.tab(changed).is_none());
    assert_eq!(fixture.tabs.closed_count(), 1);
}

#[test]
fn pending_tabs_keep_their_content_through_close_and_reopen() {
    let mut fixture = fixture();
    let id = fixture.tabs.open_new(pending("games.pgn", 0, true));
    assert!(fixture.tabs.tab(id).unwrap().is_pending());
    assert_eq!(
        fixture.tabs.close(id).unwrap(),
        CloseOutcome::NeedsDecision(vec![id])
    );
    fixture.tabs.close_discard(id).unwrap();
    let reopened = fixture.tabs.reopen_closed().unwrap();
    assert_ne!(reopened, id);
    assert!(fixture.tabs.tab(reopened).unwrap().is_pending());
    let stored = fixture
        .tabs
        .tab(reopened)
        .unwrap()
        .content()
        .as_pending()
        .unwrap();
    assert_eq!(stored.pgn, "1. e4 *");
    assert_eq!(stored.origin, GameOrigin::File(file_place("games.pgn", 0)));
    assert!(stored.unsaved);
}

#[test]
fn clean_pending_tabs_close_without_a_decision() {
    let mut fixture = fixture();
    let id = fixture.tabs.open_new(pending("clean.pgn", 0, false));
    assert!(!fixture.tabs.tab(id).unwrap().needs_decision());
    assert_eq!(
        fixture.tabs.close(id).unwrap(),
        CloseOutcome::Closed(vec![id])
    );
}

#[test]
fn close_others_checks_all_changed_tabs_first_then_closes_in_one_step() {
    let mut fixture = fixture();
    let clean = fixture.tabs.open_new(TabContent::Start);
    let changed_game = EditedGame::from_restored(parse_game("1. e4 *").tree, GameOrigin::New, true);
    let changed = fixture.tabs.open_new(TabContent::game(changed_game));
    assert_eq!(
        fixture.tabs.close_others(clean).unwrap(),
        CloseOutcome::NeedsDecision(vec![changed])
    );
    let closed = fixture.tabs.close_others_discard(clean).unwrap();
    assert_eq!(closed.len(), 2);
    assert_eq!(fixture.tabs.active(), Some(clean));
    assert_eq!(
        fixture.tabs.close_others(clean).unwrap(),
        CloseOutcome::Closed(Vec::new())
    );
}

#[test]
fn close_others_on_clean_tabs_keeps_target_active_and_remembers_closed() {
    let mut fixture = fixture();
    let second = fixture.tabs.open_new(TabContent::Start);
    let third = fixture.tabs.open_new(TabContent::Start);
    fixture.tabs.activate(second).unwrap();
    assert_eq!(
        fixture.tabs.close_others(second).unwrap(),
        CloseOutcome::Closed(vec![fixture.first, third])
    );
    assert_eq!(fixture.tabs.len(), 1);
    assert_eq!(fixture.tabs.active(), Some(second));
    assert_eq!(fixture.tabs.closed_count(), 2);
}

#[test]
fn closed_history_is_bounded_and_keeps_the_most_recent_tabs() {
    let mut fixture = fixture();
    for _ in 0..CLOSED_LIMIT + 5 {
        let id = fixture.tabs.open_new(TabContent::Start);
        fixture.tabs.close(id).unwrap();
    }
    assert_eq!(fixture.tabs.closed_count(), CLOSED_LIMIT);
}

#[test]
fn reorder_moves_tabs_and_rejects_invalid_positions() {
    let mut fixture = fixture();
    let second = fixture.tabs.open_new(TabContent::Start);
    let third = fixture.tabs.open_new(TabContent::Start);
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
    let second = fixture.tabs.open_new(TabContent::Start);
    let third = fixture.tabs.open_new(TabContent::Start);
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
    fixture.tabs.reorder(first, 0).unwrap();
    fixture.tabs.activate(fixture.first).unwrap();
    let duplicate = fixture.tabs.open(file_game("games.pgn", 0));
    assert_eq!(duplicate, first);
    assert_eq!(fixture.tabs.active(), Some(first));
    assert_eq!(fixture.tabs.len(), 2);
    let other = fixture.tabs.open(file_game("games.pgn", 1));
    assert_ne!(other, first);
    assert_eq!(
        fixture.tabs.tab(first).unwrap().title(),
        TabTitle::File {
            path: PathBuf::from("games.pgn"),
            index: 0
        }
    );
    assert_eq!(
        fixture.tabs.tab(other).unwrap().title(),
        TabTitle::File {
            path: PathBuf::from("games.pgn"),
            index: 1
        }
    );
    let pending_same = fixture.tabs.open(pending("games.pgn", 1, false));
    assert_eq!(pending_same, other);
}

#[test]
fn reopening_a_closed_file_game_opens_its_own_tab_even_when_open_elsewhere() {
    let mut fixture = fixture();
    let first = fixture.tabs.open_new(file_game("games.pgn", 0));
    fixture.tabs.close(first).unwrap();
    let reopened_copy = fixture.tabs.open(file_game("games.pgn", 0));
    let reopened_closed = fixture.tabs.reopen_closed().unwrap();
    assert_ne!(reopened_closed, reopened_copy);
    assert_ne!(reopened_closed, first);
    assert_eq!(fixture.tabs.len(), 3);
}

#[test]
fn tab_content_reports_unsaved_state_for_start_games_and_pending() {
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
    assert!(!pending("a.pgn", 0, false).is_unsaved());
    assert!(pending("a.pgn", 0, true).is_unsaved());
    let mut fixture = fixture();
    let id = fixture.tabs.open(file_game("db.pgn", 0));
    let game = fixture
        .tabs
        .tab_mut(id)
        .unwrap()
        .content_mut()
        .as_game_mut()
        .unwrap();
    game.mark_saved(Revision::from(0));
    assert!(!game.is_unsaved());
    let mut start_content = TabContent::Start;
    assert!(start_content.as_game_mut().is_none());
    assert!(start_content.as_pending_mut().is_none());
    let pending_content = fixture.tabs.tab_mut(fixture.first).unwrap().content_mut();
    assert!(pending_content.as_pending_mut().is_none());
}

#[test]
fn pending_content_can_be_edited_through_as_pending_mut_and_replaced() {
    let mut fixture = fixture();
    let id = fixture.tabs.open_new(pending("games.pgn", 0, false));
    if let Some(stored) = fixture
        .tabs
        .tab_mut(id)
        .unwrap()
        .content_mut()
        .as_pending_mut()
    {
        stored.unsaved = true;
    }
    assert!(fixture.tabs.tab(id).unwrap().content().is_unsaved());
    fixture.tabs.replace_content(id, TabContent::Start).unwrap();
    assert!(!fixture.tabs.tab(id).unwrap().is_pending());
}

#[test]
fn default_tabs_and_missing_active_accessors_are_safe() {
    let tabs = Tabs::default();
    assert_eq!(tabs.len(), 1);
    assert!(tabs.active_tab().is_some());
    let mut empty = Tabs::new();
    empty.clear();
    assert!(empty.active_tab().is_none());
    let mut reopened = Tabs::new();
    let new_id = reopened.open_new(TabContent::Start);
    assert!(new_id.get() > 1);
}

#[test]
fn an_older_save_result_does_not_regress_a_newer_saved_game() {
    let mut fixture = fixture();
    let id = fixture.tabs.open_new(file_game("games.pgn", 0));
    let game = fixture
        .tabs
        .tab_mut(id)
        .unwrap()
        .content_mut()
        .as_game_mut()
        .unwrap();
    game.set_comment(game.selected(), "one").unwrap();
    let first_revision = game.revision();
    game.set_comment(game.selected(), "two").unwrap();
    let second_revision = game.revision();
    let make_place = |stamp_seed: u8| crate::locate_game::FilePlace {
        path: PathBuf::from("games.pgn"),
        index: 0,
        key: crate::locate_game::GameKey::of_text("1. e4 *"),
        stamp: crate::locate_game::FileStamp::new(1, None, [stamp_seed; 32]),
    };
    let newer = SavedUpdate {
        revision: second_revision,
        place: make_place(2),
        order: WriteOrder::new(2),
    };
    fixture.tabs.apply_saved(id, &newer);
    let older = SavedUpdate {
        revision: first_revision,
        place: make_place(1),
        order: WriteOrder::new(1),
    };
    fixture.tabs.apply_saved(id, &older);
    let game = fixture.tabs.tab(id).unwrap().content().as_game().unwrap();
    assert_eq!(game.saved_revision(), Some(second_revision));
    assert!(!game.is_unsaved());
    let crate::edit_game::GameOrigin::File(place) = game.origin() else {
        panic!("expected file origin");
    };
    assert_eq!(place.stamp, newer.place.stamp);
}

#[test]
fn applying_a_saved_place_updates_a_pending_tab_of_the_same_path() {
    let mut fixture = fixture();
    let pending_id = fixture.tabs.open_new(pending("games.pgn", 0, false));
    let place = crate::locate_game::FilePlace {
        path: PathBuf::from("games.pgn"),
        index: 3,
        key: crate::locate_game::GameKey::of_text("1. e4 *"),
        stamp: crate::locate_game::FileStamp::new(1, None, [7; 32]),
    };
    fixture.tabs.apply_saved(
        pending_id,
        &SavedUpdate {
            revision: kingfisher_domain::edit_tree::Revision::from(1),
            place: place.clone(),
            order: WriteOrder::new(1),
        },
    );
    let pending = fixture
        .tabs
        .tab(pending_id)
        .unwrap()
        .content()
        .as_pending()
        .unwrap();
    let GameOrigin::File(updated) = &pending.origin else {
        panic!("expected file origin");
    };
    assert_eq!(updated.stamp, place.stamp);
    assert_eq!(updated.index, 0);
    assert_eq!(
        fixture.tabs.tab(pending_id).unwrap().title(),
        TabTitle::File {
            path: PathBuf::from("games.pgn"),
            index: 0
        }
    );
}

#[test]
fn applying_a_saved_place_ignores_other_paths_origins_and_start_tabs() {
    let mut fixture = fixture();
    let other_pending = fixture.tabs.open_new(pending("other.pgn", 0, false));
    let new_game = fixture.tabs.open_new(TabContent::game(EditedGame::new()));
    let start = fixture.first;
    let place = crate::locate_game::FilePlace {
        path: PathBuf::from("games.pgn"),
        index: 3,
        key: crate::locate_game::GameKey::of_text("1. e4 *"),
        stamp: crate::locate_game::FileStamp::new(1, None, [7; 32]),
    };
    fixture.tabs.apply_saved(
        other_pending,
        &SavedUpdate {
            revision: kingfisher_domain::edit_tree::Revision::from(1),
            place: place.clone(),
            order: WriteOrder::new(1),
        },
    );
    let other = fixture
        .tabs
        .tab(other_pending)
        .unwrap()
        .content()
        .as_pending()
        .unwrap();
    let GameOrigin::File(other_place) = &other.origin else {
        panic!("expected file origin");
    };
    assert_ne!(other_place.stamp, place.stamp);
    assert!(matches!(
        fixture
            .tabs
            .tab(new_game)
            .unwrap()
            .content()
            .as_game()
            .unwrap()
            .origin(),
        GameOrigin::New
    ));
    assert!(matches!(
        fixture.tabs.tab(start).unwrap().content(),
        TabContent::Start
    ));
}

fn edit_comment_revision(tabs: &mut Tabs, id: TabId, text: &str) -> Revision {
    let game = tabs
        .tab_mut(id)
        .unwrap()
        .content_mut()
        .as_game_mut()
        .unwrap();
    game.set_comment(game.selected(), text).unwrap();
    game.revision()
}

fn file_place_for(index: usize, stamp_seed: u8) -> crate::locate_game::FilePlace {
    crate::locate_game::FilePlace {
        path: PathBuf::from("games.pgn"),
        index,
        key: crate::locate_game::GameKey::of_text("1. e4 *"),
        stamp: crate::locate_game::FileStamp::new(1, None, [stamp_seed; 32]),
    }
}

#[test]
fn saving_an_undone_older_revision_still_marks_it_saved() {
    let mut fixture = fixture();
    let id = fixture.tabs.open_new(file_game("games.pgn", 0));
    let first_revision = edit_comment_revision(&mut fixture.tabs, id, "first");
    let second_revision = edit_comment_revision(&mut fixture.tabs, id, "second");
    fixture.tabs.apply_saved(
        id,
        &SavedUpdate {
            revision: second_revision,
            place: file_place_for(2, 2),
            order: WriteOrder::new(1),
        },
    );
    let game = fixture
        .tabs
        .tab_mut(id)
        .unwrap()
        .content_mut()
        .as_game_mut()
        .unwrap();
    assert!(game.undo());
    assert_eq!(game.revision(), first_revision);
    let first_place = file_place_for(1, 1);
    fixture.tabs.apply_saved(
        id,
        &SavedUpdate {
            revision: first_revision,
            place: first_place.clone(),
            order: WriteOrder::new(2),
        },
    );
    let game = fixture.tabs.tab(id).unwrap().content().as_game().unwrap();
    assert_eq!(game.saved_revision(), Some(first_revision));
    assert!(!game.is_unsaved());
    assert_eq!(
        game.origin(),
        &crate::edit_game::GameOrigin::File(first_place)
    );
}

#[test]
fn file_issues_ask_for_a_decision_in_close_others_and_quit() {
    let mut fixture = fixture();
    let mut game = EditedGame::from_tree(kingfisher_domain::parse_pgn::parse_game("1. e4 *").tree);
    game.set_file_issue(Some(crate::locate_game::TabIssue::FileMissing {
        path: PathBuf::from("gone.pgn"),
    }));
    let id = fixture.tabs.open_new(TabContent::game(game));
    assert!(fixture.tabs.needs_decision());
    assert!(fixture.tabs.tab(id).unwrap().needs_decision());
    assert!(fixture.tabs.tab(id).unwrap().content().has_file_issue());
    assert!(
        !fixture
            .tabs
            .tab(fixture.first)
            .unwrap()
            .content()
            .has_file_issue()
    );
    assert_eq!(
        fixture.tabs.close_others(fixture.first).unwrap(),
        CloseOutcome::NeedsDecision(vec![id])
    );
    assert_eq!(
        fixture.tabs.close(id).unwrap(),
        CloseOutcome::NeedsDecision(vec![id])
    );
}

fn game_file_stamp(tabs: &Tabs, id: TabId) -> crate::locate_game::FileStamp {
    let content = tabs.tab(id).unwrap().content();
    let origin = match content {
        TabContent::Game(game) => game.origin(),
        TabContent::Pending(pending) => &pending.origin,
        TabContent::Start => panic!("start tab"),
        TabContent::Activity(_) => panic!("activity tab"),
    };
    let GameOrigin::File(place) = origin else {
        panic!("expected file origin");
    };
    place.stamp
}

#[test]
fn a_saved_write_updates_game_tabs_of_the_same_file_only() {
    let mut fixture = fixture();
    let first = fixture.tabs.open_new(file_game("games.pgn", 0));
    let second = fixture.tabs.open_new(file_game("games.pgn", 1));
    let other = fixture.tabs.open_new(file_game("other.pgn", 0));
    let new_game = fixture.tabs.open_new(TabContent::game(EditedGame::new()));
    let place = FilePlace {
        path: PathBuf::from("games.pgn"),
        index: 0,
        key: GameKey::of_text("1. e4 *"),
        stamp: FileStamp::new(2, None, [9; 32]),
    };
    let update = SavedUpdate {
        revision: kingfisher_domain::edit_tree::Revision::from(0),
        place,
        order: WriteOrder::new(1),
    };
    fixture.tabs.apply_saved(first, &update);
    assert_eq!(game_file_stamp(&fixture.tabs, second), update.place.stamp);
    assert_ne!(game_file_stamp(&fixture.tabs, other), update.place.stamp);
    assert!(matches!(
        fixture
            .tabs
            .tab(new_game)
            .unwrap()
            .content()
            .as_game()
            .unwrap()
            .origin(),
        GameOrigin::New
    ));
}

#[test]
fn older_or_repeated_file_writes_do_not_put_old_stamps_back() {
    let mut fixture = fixture();
    let first = fixture.tabs.open_new(file_game("games.pgn", 0));
    let second = fixture.tabs.open_new(file_game("games.pgn", 1));
    let third = fixture.tabs.open_new(file_game("games.pgn", 2));
    fixture.tabs.close_discard(third).unwrap();
    let newer_stamp = FileStamp::new(2, None, [9; 32]);
    let make = |order: u64, seed: u8| SavedUpdate {
        revision: kingfisher_domain::edit_tree::Revision::from(0),
        place: FilePlace {
            path: PathBuf::from("games.pgn"),
            index: 0,
            key: GameKey::of_text("1. e4 *"),
            stamp: FileStamp::new(1, None, [seed; 32]),
        },
        order: WriteOrder::new(order),
    };
    let mut newest = make(2, 9);
    newest.place.stamp = newer_stamp;
    fixture.tabs.apply_saved(first, &newest);
    fixture.tabs.apply_saved(first, &make(1, 1));
    fixture.tabs.apply_saved(first, &make(2, 7));
    assert_eq!(game_file_stamp(&fixture.tabs, second), newer_stamp);
    let reopened = fixture.tabs.reopen_closed().unwrap();
    assert_eq!(game_file_stamp(&fixture.tabs, reopened), newer_stamp);
}

#[test]
fn start_tab_has_no_file_issue_or_origin() {
    let mut start = TabContent::Start;
    assert!(!start.set_file_issue(None));
    assert!(start.origin().is_none());
    assert!(start.pending_pgn().is_none());
}

#[test]
fn renaming_a_file_or_folder_updates_open_pending_closed_and_ordered_tabs() {
    let mut fixture = fixture();
    let open_game = fixture.tabs.open_new(file_game("books/a.pgn", 0));
    let pending_tab = fixture.tabs.open_new(pending("books/pending.pgn", 1, true));
    let closed_tab = fixture.tabs.open_new(file_game("books/c.pgn", 0));
    fixture.tabs.close_discard(closed_tab).unwrap();
    fixture.tabs.rename_path(
        std::path::Path::new("books"),
        std::path::Path::new("library"),
    );
    let game_path = match fixture
        .tabs
        .tab(open_game)
        .unwrap()
        .content()
        .as_game()
        .unwrap()
        .origin()
    {
        GameOrigin::File(place) => place.path.clone(),
        _ => panic!("file origin"),
    };
    assert_eq!(game_path, PathBuf::from("library/a.pgn"));
    let pending_path = match &fixture
        .tabs
        .tab(pending_tab)
        .unwrap()
        .content()
        .as_pending()
        .unwrap()
        .origin
    {
        GameOrigin::File(place) => place.path.clone(),
        _ => panic!("pending file origin"),
    };
    assert_eq!(pending_path, PathBuf::from("library/pending.pgn"));
    let reopened = fixture.tabs.reopen_closed().unwrap();
    let closed_path = match fixture
        .tabs
        .tab(reopened)
        .unwrap()
        .content()
        .as_game()
        .unwrap()
        .origin()
    {
        GameOrigin::File(place) => place.path.clone(),
        _ => panic!("closed origin"),
    };
    assert_eq!(closed_path, PathBuf::from("library/c.pgn"));
    fixture.tabs.rename_path(
        std::path::Path::new("library/a.pgn"),
        std::path::Path::new("library/renamed.pgn"),
    );
    assert_eq!(
        fixture.tabs.tab(open_game).unwrap().title(),
        TabTitle::File {
            path: PathBuf::from("library/renamed.pgn"),
            index: 0
        }
    );
}

#[test]
fn removing_a_file_or_folder_marks_matching_open_and_closed_tabs_missing() {
    let mut fixture = fixture();
    let open_game = fixture.tabs.open_new(file_game("books/a.pgn", 0));
    let pending_tab = fixture.tabs.open_new(pending("books/b.pgn", 0, true));
    let closed_tab = fixture.tabs.open_new(file_game("books/c.pgn", 0));
    let other = fixture.tabs.open_new(file_game("other.pgn", 0));
    fixture.tabs.close_discard(closed_tab).unwrap();
    fixture
        .tabs
        .remove_path(std::path::Path::new("books/a.pgn"));
    assert!(matches!(
        fixture
            .tabs
            .tab(open_game)
            .unwrap()
            .content()
            .as_game()
            .unwrap()
            .file_issue(),
        Some(crate::locate_game::TabIssue::FileMissing { .. })
    ));
    assert!(
        !fixture
            .tabs
            .tab(pending_tab)
            .unwrap()
            .content()
            .has_file_issue()
    );
    fixture.tabs.remove_path(std::path::Path::new("books"));
    assert!(
        fixture
            .tabs
            .tab(pending_tab)
            .unwrap()
            .content()
            .has_file_issue()
    );
    let reopened = fixture.tabs.reopen_closed().unwrap();
    assert!(
        fixture
            .tabs
            .tab(reopened)
            .unwrap()
            .content()
            .has_file_issue()
    );
    assert!(!fixture.tabs.tab(other).unwrap().content().has_file_issue());
}

#[test]
fn renamed_and_removed_paths_do_not_pass_their_write_order_to_a_new_file() {
    let mut fixture = fixture();
    let old = fixture.tabs.open_new(file_game("books/a.pgn", 0));
    let order = SavedUpdate {
        revision: Revision::from(0),
        place: file_place("books/a.pgn", 0),
        order: WriteOrder::new(5),
    };
    fixture.tabs.apply_saved(old, &order);
    fixture.tabs.rename_path(
        std::path::Path::new("books/a.pgn"),
        std::path::Path::new("library/b.pgn"),
    );
    assert!(
        !fixture
            .tabs
            .file_orders
            .contains_key(std::path::Path::new("books/a.pgn"))
    );
    assert_eq!(
        fixture
            .tabs
            .file_orders
            .get(std::path::Path::new("library/b.pgn")),
        Some(&WriteOrder::new(5))
    );
    let fresh = fixture.tabs.open_new(file_game("books/a.pgn", 0));
    let stale_high_order = SavedUpdate {
        revision: Revision::from(0),
        place: file_place("books/a.pgn", 0),
        order: WriteOrder::new(2),
    };
    fixture.tabs.apply_saved(fresh, &stale_high_order);
    assert_eq!(
        fixture
            .tabs
            .file_orders
            .get(std::path::Path::new("books/a.pgn")),
        Some(&WriteOrder::new(2))
    );
    assert!(
        fixture
            .tabs
            .tab(fresh)
            .unwrap()
            .content()
            .as_game()
            .unwrap()
            .saved_order()
            == Some(WriteOrder::new(2))
    );
    fixture
        .tabs
        .remove_path(std::path::Path::new("books/a.pgn"));
    assert!(
        !fixture
            .tabs
            .file_orders
            .contains_key(std::path::Path::new("books/a.pgn"))
    );
    let recreated = fixture.tabs.open_new(file_game("books/a.pgn", 0));
    let later = SavedUpdate {
        revision: Revision::from(0),
        place: file_place("books/a.pgn", 0),
        order: WriteOrder::new(3),
    };
    fixture.tabs.apply_saved(recreated, &later);
    assert_eq!(
        fixture
            .tabs
            .file_orders
            .get(std::path::Path::new("books/a.pgn")),
        Some(&WriteOrder::new(3))
    );
}

#[test]
fn renamed_orders_keep_the_newest_write_order_when_paths_collide() {
    let mut fixture = fixture();
    fixture
        .tabs
        .file_orders
        .insert(PathBuf::from("books/a.pgn"), WriteOrder::new(5));
    fixture
        .tabs
        .file_orders
        .insert(PathBuf::from("library/a.pgn"), WriteOrder::new(2));
    fixture.tabs.rename_path(
        std::path::Path::new("books"),
        std::path::Path::new("library"),
    );
    assert_eq!(
        fixture
            .tabs
            .file_orders
            .get(std::path::Path::new("library/a.pgn")),
        Some(&WriteOrder::new(5))
    );
}

#[test]
fn open_beside_places_a_tab_right_after_its_anchor_with_optional_activation() {
    let mut fixture = fixture();
    let second = fixture.tabs.open_new(TabContent::Start);
    let background = fixture
        .tabs
        .open_beside(fixture.first, TabContent::Start, false)
        .unwrap();
    assert_eq!(fixture.tabs.active(), Some(second));
    let order: Vec<TabId> = fixture.tabs.tabs().iter().map(|tab| tab.id()).collect();
    assert_eq!(order, vec![fixture.first, background, second]);
    let selected = fixture
        .tabs
        .open_beside(second, TabContent::Start, true)
        .unwrap();
    assert_eq!(fixture.tabs.active(), Some(selected));
    let order: Vec<TabId> = fixture.tabs.tabs().iter().map(|tab| tab.id()).collect();
    assert_eq!(order, vec![fixture.first, background, second, selected]);
    assert!(
        fixture
            .tabs
            .open_beside(second, TabContent::Start, false)
            .is_ok()
    );
    let closed = fixture.tabs.close(second).unwrap();
    assert_eq!(closed, CloseOutcome::Closed(vec![second]));
    let ghost = ghost_id();
    assert!(matches!(
        fixture.tabs.open_beside(ghost, TabContent::Start, false),
        Err(ArrangeTabsError::UnknownTab(id)) if id == ghost
    ));
}

#[test]
fn activity_kinds_have_stable_keys_and_language_free_titles() {
    let mut fixture = fixture();
    let id = fixture
        .tabs
        .open_new(TabContent::Activity(ActivityKind::PlayEngine));
    let tab = fixture.tabs.tab(id).unwrap();
    assert_eq!(tab.title(), TabTitle::Activity(ActivityKind::PlayEngine));
    assert!(!tab.content().is_unsaved());
    assert!(!tab.content().has_file_issue());
    assert!(!tab.needs_decision());
    assert_eq!(ActivityKind::PlayEngine.key(), "play_engine");
    assert_eq!(
        ActivityKind::from_key("play_engine"),
        Some(ActivityKind::PlayEngine)
    );
    assert_eq!(
        ActivityKind::from_key("solve_puzzles"),
        Some(ActivityKind::SolvePuzzles)
    );
    assert_eq!(ActivityKind::SolvePuzzles.key(), "solve_puzzles");
    assert_eq!(ActivityKind::from_key("future_kind"), None);
    assert!(tab.content().as_game().is_none());
    assert!(tab.content().as_pending().is_none());
    assert!(tab.content().origin().is_none());
    assert!(tab.content().pending_pgn().is_none());
}

#[test]
fn a_database_tab_is_named_after_its_players_before_and_after_parsing() {
    let origin = GameOrigin::Database(DatabasePlace {
        path: PathBuf::from("db.duckdb"),
        game_id: 7,
    });
    let title = |pgn: &str| {
        let pending = PendingGame {
            pgn: pgn.to_owned(),
            origin: origin.clone(),
            orientation: Orientation::White,
            selected: Vec::new(),
            unsaved: false,
            select_end: false,
            issue: None,
        };
        let parsed = kingfisher_domain::parse_pgn::parse_game(pgn).tree;
        let game = EditedGame::from_restored(parsed, origin.clone(), false);
        let title = TabContent::pending(pending).title();
        assert_eq!(TabContent::game(game).title(), title);
        let TabTitle::Database {
            path,
            game_id,
            players,
        } = title
        else {
            panic!("a database title");
        };
        assert_eq!((path, game_id), (PathBuf::from("db.duckdb"), 7));
        players
    };
    assert_eq!(
        title("[White \"Judit\"]\n[Black \"Garry\"]\n\n1. e4 *"),
        Some(["Judit".to_owned(), "Garry".to_owned()])
    );
    assert_eq!(title("[White \"Judit\"]\n[Black \"?\"]\n\n1. e4 *"), None);
    assert_eq!(title("[White \"Judit\"]\n\n1. e4 *"), None);
}

#[test]
fn a_game_without_a_file_is_named_after_both_players() {
    let title = |tags: &str| {
        let game = parse_game(&format!("{tags}\n*")).tree;
        TabContent::game(EditedGame::from_tree(game)).title()
    };
    let carlsen = "[White \"Carlsen\"]\n";
    assert_eq!(title(""), TabTitle::NewGame);
    assert_eq!(title(carlsen), TabTitle::NewGame);
    assert_eq!(
        title(&format!("{carlsen}[Black \"?\"]\n")),
        TabTitle::NewGame
    );
    let both = title(&format!("{carlsen}[Black \" Nakamura \"]\n"));
    assert_eq!(
        both,
        TabTitle::Players(["Carlsen".to_owned(), "Nakamura".to_owned()])
    );
}

#[test]
fn a_named_tab_keeps_its_name_when_closed_and_reopened_and_loses_it_when_emptied() {
    let mut tabs = Tabs::new();
    let id = tabs.open_new(file_game("games.pgn", 0));
    assert!(tabs.rename(id, "  My repertoire "));
    assert!(!tabs.rename(id, "My repertoire"));
    let named = TabTitle::Named("My repertoire".into());
    assert_eq!(tabs.tab(id).unwrap().title(), named);
    assert_eq!(tabs.tab(id).unwrap().name(), Some("My repertoire"));
    tabs.close(id).unwrap();
    let id = tabs.reopen_closed().unwrap();
    assert_eq!(tabs.tab(id).unwrap().title(), named);
    assert!(tabs.rename(id, " "));
    assert_eq!(tabs.tab(id).unwrap().name(), None);
    assert!(matches!(
        tabs.tab(id).unwrap().title(),
        TabTitle::File { .. }
    ));
    assert!(!tabs.rename(ghost_id(), "Nobody"));
}

#[test]
fn a_duplicated_game_stands_beside_the_original_and_has_no_file() {
    let mut tabs = Tabs::new();
    let id = tabs.open_new(file_game("games.pgn", 0));
    let last = tabs.open_new(TabContent::Start);
    let game = tabs
        .tab_mut(id)
        .unwrap()
        .content_mut()
        .as_game_mut()
        .unwrap();
    game.flip();
    game.go_to_path(&[0]);
    game.set_tag("White", "Anna").unwrap();
    let copy = tabs.duplicate(id).unwrap();
    assert_eq!(tabs.active(), Some(copy));
    let order: Vec<_> = tabs.tabs().iter().skip(1).map(Tab::id).collect();
    assert_eq!(order, [id, copy, last]);
    let original = tabs.tab(id).unwrap().content().as_game().unwrap();
    let copied = tabs.tab(copy).unwrap().content().as_game().unwrap();
    assert_eq!(copied.tree(), original.tree());
    assert_eq!(copied.orientation(), Orientation::Black);
    assert_eq!(copied.selected_path(), [0]);
    assert_eq!(*copied.origin(), GameOrigin::New);
    assert!(!copied.is_unsaved());
}

#[test]
fn restored_games_and_start_pages_can_be_duplicated_but_activities_cannot() {
    let mut tabs = Tabs::new();
    let id = tabs.open_new(pending("games.pgn", 3, true));
    let content = tabs.tab_mut(id).unwrap().content_mut();
    content.set_file_issue(Some(TabIssue::FileMissing {
        path: "games.pgn".into(),
    }));
    let copy = tabs.duplicate(id).unwrap();
    let copied = tabs.tab(copy).unwrap().content().as_pending().unwrap();
    assert_eq!(copied.origin, GameOrigin::New);
    assert!(!tabs.tab(copy).unwrap().needs_decision());
    assert_eq!(
        (copied.pgn.as_str(), &copied.selected),
        ("1. e4 *", &vec![0])
    );
    let start = tabs.open_new(TabContent::Start);
    let copy = tabs.duplicate(start).unwrap();
    assert_eq!(tabs.tab(copy).unwrap().title(), TabTitle::Start);
    let activity = tabs.open_new(TabContent::Activity(ActivityKind::PlayEngine));
    assert_eq!(tabs.duplicate(activity), None);
    let can_copy = |id| tabs.tab(id).unwrap().content().can_copy();
    assert!(can_copy(copy) && !can_copy(activity));
    assert_eq!(tabs.duplicate(ghost_id()), None);
}

#[test]
fn a_game_written_into_a_database_belongs_there_and_opens_once() {
    let Fixture { mut tabs, .. } = fixture();
    let place = |game_id| DatabasePlace {
        path: PathBuf::from("/games.duckdb"),
        game_id,
    };
    let from_database = |game_id| {
        let tree = parse_game("1. e4 *").tree;
        TabContent::game(EditedGame::from_restored(
            tree,
            GameOrigin::Database(place(game_id)),
            false,
        ))
    };
    let unsaved = EditedGame::from_restored(parse_game("1. e4 *").tree, GameOrigin::New, true);
    let tab = tabs.open_new(TabContent::game(unsaved));
    let game = tabs.tab(tab).unwrap().content().as_game().unwrap();
    assert!(game.is_unsaved());
    let revision = game.revision();
    tabs.apply_inserted(tab, place(7), revision);
    let game = tabs.tab(tab).unwrap().content().as_game().unwrap();
    assert_eq!(game.origin(), &GameOrigin::Database(place(7)));
    assert!(!game.is_unsaved());

    assert_eq!(tabs.open(from_database(7)), tab, "it is already open");
    assert_ne!(tabs.open(from_database(8)), tab);
    assert_ne!(tabs.open(file_game("/games.duckdb", 7)), tab);
}
