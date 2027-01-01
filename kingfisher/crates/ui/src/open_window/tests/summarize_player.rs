//! The profile next to the list of players.

use kingfisher_app::allow_network::RequestError;
use kingfisher_app::summarize_player::SummarizePlayerError;

use super::*;

/// Shows the players of the seeded database.
async fn open_players(cx: &mut TestAppContext) -> (Harness, VisualTestContext) {
    let (harness, _database) = show_databases::seeded_harness();
    let (_handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let steps = [
        "sidebar-databases",
        "manage-row-0",
        "manage-open",
        "find-tab-players",
    ];
    for id in steps {
        click(&harness, &mut visual, id);
    }
    (harness, visual)
}

fn click(harness: &Harness, visual: &mut VisualTestContext, id: &'static str) {
    click_debug(visual, id);
    settle(visual, harness);
    draw(visual);
}

#[gpui::test]
async fn the_chosen_player_is_described_and_their_games_listed(cx: &mut TestAppContext) {
    let (harness, mut visual) = open_players(cx).await;
    assert!(visual.debug_bounds("player-view").is_none());
    click(&harness, &mut visual, "find-player-row-0");
    assert!(visual.debug_bounds("player-results").is_some());
    let name = harness.databases.read_players().pop().expect("a player");
    // The same player is not read again.
    click(&harness, &mut visual, "find-player-row-0");
    assert_eq!(harness.databases.read_players().len(), 1);

    click(&harness, &mut visual, "find-tab-games");
    assert!(visual.debug_bounds("player-view").is_none());
    click(&harness, &mut visual, "find-tab-players");
    click(&harness, &mut visual, "player-show-games");
    assert!(visual.debug_bounds("find-game-row-0").is_some());
    assert!(a11y(&mut visual).contains(&format!("Player: {name}")));
}

#[gpui::test]
async fn a_profile_that_was_there_first_marks_its_row(cx: &mut TestAppContext) {
    let (harness, _database) = show_databases::seeded_harness();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    for id in ["sidebar-databases", "manage-row-0", "manage-open"] {
        click(&harness, &mut visual, id);
    }
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.describe_find_player("Ding", cx);
        assert!(ws.find_state().expect("a search").players().is_empty());
    });
    settle(&mut visual, &harness);
    let chosen = workspace_click(&handle, &mut visual, |ws, _| {
        let state = ws.find_state().expect("a search");
        state.selected_player().map(|row| row.name.clone())
    });
    assert_eq!(chosen.as_deref(), Some("Ding"));
}

#[gpui::test]
async fn the_arrow_keys_go_through_the_profiles(cx: &mut TestAppContext) {
    let (harness, mut visual) = open_players(cx).await;
    click(&harness, &mut visual, "find-player-row-0");
    visual.simulate_keystrokes("down");
    settle(&mut visual, &harness);
    draw(&mut visual);
    let read = harness.databases.read_players();
    assert_eq!(read.len(), 2, "{read:?}");
    let shown = read.last().expect("a player");
    assert!(a11y(&mut visual).contains(shown));
    assert!(visual.debug_bounds("player-results").is_some());
}

#[gpui::test]
async fn a_profile_is_read_again_when_its_games_change(cx: &mut TestAppContext) {
    let (harness, database) = show_databases::seeded_harness();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    for id in ["sidebar-databases", "manage-row-0", "manage-open"] {
        click(&harness, &mut visual, id);
    }
    let renew = |visual: &mut VisualTestContext, database: &Path| {
        workspace_click(&handle, visual, |ws, cx| {
            ws.renew_find_games(database, cx);
        });
        settle(visual, &harness);
        harness.databases.read_players()
    };
    assert!(
        renew(&mut visual, &database).is_empty(),
        "nobody is shown yet"
    );
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.describe_find_player("Ding", cx);
    });
    settle(&mut visual, &harness);
    assert_eq!(renew(&mut visual, Path::new("/other.duckdb")), ["Ding"]);
    assert_eq!(renew(&mut visual, &database), ["Ding", "Ding"]);
}

#[gpui::test]
async fn a_profile_that_failed_is_closed_and_chosen_again(cx: &mut TestAppContext) {
    let (harness, mut visual) = open_players(cx).await;
    let error = SummarizePlayerError::Failed("why".into());
    harness.databases.fail_next_player(error);
    click(&harness, &mut visual, "find-player-row-0");
    click(&harness, &mut visual, "player-error-dismiss");
    assert!(visual.debug_bounds("player-view").is_none());
    click(&harness, &mut visual, "find-player-row-0");
    assert!(visual.debug_bounds("player-results").is_some());
}

/// Shows a profile and asks the rating list about them.
fn ask_fide(harness: &Harness, handle: &WindowHandle<Workspace>, visual: &mut VisualTestContext) {
    workspace_click(handle, visual, |ws, cx| ws.describe_find_player("Ding", cx));
    settle(visual, harness);
    draw(visual);
    assert!(harness.online.take_asked().is_empty(), "asked unbidden");
    click(harness, visual, "player-fide-find");
}

#[gpui::test]
async fn the_rating_list_is_asked_on_request_only(cx: &mut TestAppContext) {
    let (harness, _database) = show_databases::seeded_harness();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    for id in ["sidebar-databases", "manage-row-0", "manage-open"] {
        click(&harness, &mut visual, id);
    }
    ask_fide(&harness, &handle, &mut visual);
    let asked = harness.online.take_asked();
    assert_eq!(asked, ["lichess.org/api/fide/player"]);
    assert!(a11y(&mut visual).contains("Open the FIDE page of GM Ding, Liren"));
    click(&harness, &mut visual, "player-fide-open-0");
    let page = visual.opened_url();
    assert_eq!(
        page.as_deref(),
        Some("https://ratings.fide.com/profile/8603677")
    );

    // The answer belongs to one player; the next profile starts without one.
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.describe_find_player("Carlsen", cx);
    });
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("player-fide-entry-0").is_none());
    assert!(visual.debug_bounds("player-fide-find").is_some());

    *lock(&harness.online.failure) = Some(RequestError::Offline);
    ask_fide(&harness, &handle, &mut visual);
    assert!(visual.debug_bounds("player-fide-problem").is_some());
    *lock(&harness.online.failure) = None;
    click(&harness, &mut visual, "player-fide-find");
    assert!(visual.debug_bounds("player-fide-entry-0").is_some());
}
