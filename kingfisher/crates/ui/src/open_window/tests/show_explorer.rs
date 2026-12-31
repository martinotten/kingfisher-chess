//! The explorer panel in the window: Lichess, master games and the tablebase.

use kingfisher_app::allow_network::RequestError;
use kingfisher_app::explore_online::{OnlineSettings, OnlineSource};

use super::super::request_online::ASK_DELAY;
use super::*;
use crate::apply_theme::selected_labels;

const MASTERS: &str = "explorer.lichess.org/masters";
const LICHESS: &str = "explorer.lichess.org/lichess";
const TABLEBASE: &str = "tablebase.lichess.org/standard";

struct Explored {
    harness: Harness,
    handle: WindowHandle<Workspace>,
    visual: VisualTestContext,
}

impl Explored {
    /// A new game with the explorer panel open.
    async fn open(cx: &mut TestAppContext, harness: Harness) -> Self {
        let (handle, visual) = open_workspace(cx, harness.services()).await;
        let mut explored = Self {
            harness,
            handle,
            visual,
        };
        explored.settle();
        explored.click("start-new-game");
        explored.click("game-panel-tab-explorer");
        explored
    }

    fn settle(&mut self) {
        settle(&mut self.visual, &self.harness);
        pump_ui(&mut self.visual);
    }

    fn click(&mut self, id: &str) {
        click_debug(&mut self.visual, id);
        self.settle();
    }

    fn press(&mut self, keys: &str) {
        self.visual.simulate_keystrokes(keys);
        self.settle();
    }

    fn wait(&mut self) {
        self.visual.executor().advance_clock(ASK_DELAY);
        self.settle();
    }

    fn shows(&mut self, id: &'static str) -> bool {
        draw(&mut self.visual);
        self.visual.debug_bounds(id).is_some()
    }

    fn asked(&self) -> Vec<String> {
        self.harness.online.take_asked()
    }

    fn fail(&self, failure: Option<RequestError>) {
        *lock(&self.harness.online.failure) = failure;
    }

    fn selected_ply(&mut self) -> usize {
        workspace_click(&self.handle, &mut self.visual, |workspace, _| {
            let tab = workspace.tabs.active_tab().expect("tab");
            let game = tab.content().as_game().expect("game");
            game.tree().depth(game.selected()).expect("depth")
        })
    }
}

#[gpui::test]
async fn masters_are_asked_once_per_position_after_a_pause(cx: &mut TestAppContext) {
    let mut explored = Explored::open(cx, Harness::new()).await;
    explored.wait();
    assert_eq!(explored.asked(), [""; 0], "a new user explores databases");
    explored.click("explorer-masters");
    assert_eq!(explored.asked(), [""; 0], "not before the pause");
    assert!(explored.shows("online-working"));
    explored.wait();
    assert_eq!(explored.asked(), [MASTERS]);
    assert!(explored.shows("online-games") && !explored.shows("online-working"));

    explored.click("explore-move-0");
    assert_eq!(explored.selected_ply(), 1);
    explored.wait();
    assert_eq!(explored.asked(), [MASTERS]);
    explored.press("left");
    assert!(!explored.shows("online-working"), "the answer is known");
    explored.wait();
    assert_eq!(explored.asked(), [""; 0]);
}

#[gpui::test]
async fn the_chosen_source_is_marked(cx: &mut TestAppContext) {
    let mut explored = Explored::open(cx, Harness::new()).await;
    for (button, name) in [
        ("explorer-masters", "Masters"),
        ("explorer-lichess", "Lichess"),
        ("explorer-database", "Database"),
    ] {
        explored.click(button);
        let names = ["Masters", "Lichess", "Database"];
        let mut chosen = selected_labels(&mut explored.visual);
        chosen.retain(|label| names.contains(&label.as_str()));
        assert_eq!(chosen, [name]);
    }
}

#[gpui::test]
async fn a_closed_game_asks_nothing_any_more(cx: &mut TestAppContext) {
    let mut explored = Explored::open(cx, Harness::new()).await;
    explored.click("explorer-masters");
    explored.press("ctrl-w");
    explored.wait();
    assert_eq!(explored.asked(), [""; 0]);
}

#[gpui::test]
async fn a_move_from_the_explorer_leaves_the_played_game_alone(cx: &mut TestAppContext) {
    for (played, after) in [
        ("1. d4 d5 *", "1. d4 (1. e4) 1... d5"),
        ("1. e4 c5 *", "1. e4 c5"),
    ] {
        let mut explored = Explored::open(cx, Harness::new()).await;
        explored.click("explorer-masters");
        let handle = explored.handle;
        workspace_click(&handle, &mut explored.visual, |workspace, cx| {
            let tree = kingfisher_domain::parse_pgn::parse_game(played).tree;
            workspace.open_game_tab(kingfisher_app::edit_game::EditedGame::from_tree(tree), cx);
        });
        explored.settle();
        explored.press("home");
        explored.click("game-panel-tab-explorer");
        explored.wait();
        explored.click("explore-move-0");
        assert_eq!(explored.selected_ply(), 1);
        let pgn = workspace_click(&handle, &mut explored.visual, |workspace, _| {
            let game = workspace.tabs.active_tab().unwrap().content().as_game();
            game.unwrap().pgn()
        });
        assert!(pgn.contains(after), "{pgn}");
    }
}

#[gpui::test]
async fn quick_steps_ask_only_about_the_last_position(cx: &mut TestAppContext) {
    let mut explored = Explored::open(cx, Harness::new()).await;
    explored.click("explorer-masters");
    explored.wait();
    explored.click("explore-move-0");
    explored.wait();
    explored.press("left");
    explored.asked();
    explored
        .harness
        .clock
        .advance(Duration::from_secs(3 * 24 * 3600));
    explored.press("right");
    explored.press("left");
    explored.press("right");
    explored.wait();
    assert_eq!(explored.asked(), [MASTERS]);
}

#[gpui::test]
async fn hidden_explorers_ask_nothing(cx: &mut TestAppContext) {
    let mut explored = Explored::open(cx, Harness::new()).await;
    explored.click("explorer-masters");
    explored.click("game-panel-tab-moves");
    explored.wait();
    assert_eq!(explored.asked(), [""; 0]);
    explored.click("game-panel-tab-explorer");
    explored.click("sidebar-files");
    explored.wait();
    assert_eq!(explored.asked(), [""; 0]);
    explored.click("sidebar-board");
    explored.wait();
    assert_eq!(explored.asked(), [MASTERS]);
    explored.click("explorer-database");
    explored.wait();
    assert_eq!(explored.asked(), [""; 0]);
    assert!(explored.shows("explore-position-view"));
}

#[gpui::test]
async fn a_failure_is_asked_again_only_on_request_or_return(cx: &mut TestAppContext) {
    let mut explored = Explored::open(cx, Harness::new()).await;
    explored.fail(Some(RequestError::Offline));
    explored.click("explorer-lichess");
    explored.wait();
    assert_eq!(explored.asked(), [LICHESS]);
    assert!(explored.shows("online-problem"));
    explored.wait();
    assert_eq!(explored.asked(), [""; 0], "no endless attempts");
    explored.click("online-retry");
    explored.wait();
    assert_eq!(explored.asked(), [LICHESS]);
    explored.fail(None);
    explored.click("sidebar-files");
    explored.click("sidebar-board");
    explored.wait();
    assert_eq!(explored.asked(), [LICHESS]);
    assert!(!explored.shows("online-problem") && explored.shows("explore-move-0"));
}

#[gpui::test]
async fn source_and_filter_are_remembered(cx: &mut TestAppContext) {
    let mut explored = Explored::open(cx, Harness::new()).await;
    explored.click("explorer-lichess");
    explored.wait();
    explored.asked();
    explored.click("online-filter-toggle");
    explored.click("online-speed-0");
    explored.wait();
    assert_eq!(explored.asked(), [LICHESS], "another filter, other games");
    let (settings, replaced) = OnlineSettings::load(explored.harness.choices.as_ref());
    assert!(!replaced);
    assert_eq!(settings.source, Some(OnlineSource::Lichess));
    assert_eq!(settings.filter.speeds.len(), 6);

    let restarted = explored.harness.restarted();
    let mut explored = Explored::open(cx, restarted).await;
    explored.wait();
    assert_eq!(explored.asked(), [LICHESS]);
    explored.click("online-filter-toggle");
    explored.click("online-speed-0");
    let (settings, _) = OnlineSettings::load(explored.harness.choices.as_ref());
    assert_eq!(settings.filter.speeds.len(), 5, "the old filter was shown");
}

#[gpui::test]
async fn a_listed_game_opens_in_its_own_tab(cx: &mut TestAppContext) {
    let mut explored = Explored::open(cx, Harness::new()).await;
    explored.click("explorer-masters");
    explored.wait();
    explored.asked();
    explored.click("online-game-0");
    assert_eq!(
        explored.asked(),
        ["explorer.lichess.org/masters/pgn/abcdefgh"]
    );
    let handle = explored.handle;
    let shown = workspace_click(&handle, &mut explored.visual, |workspace, _| {
        let game = workspace.tabs.active_tab().unwrap().content().as_game();
        (workspace.tabs.tabs().len(), game.unwrap().pgn())
    });
    assert_eq!(shown.0, 3, "start, own game, listed game");
    assert!(shown.1.contains("Carlsen") && shown.1.contains("1. e4 e5 2. Nf3"));
}

#[gpui::test]
async fn a_game_that_cannot_be_fetched_is_reported(cx: &mut TestAppContext) {
    let mut explored = Explored::open(cx, Harness::new()).await;
    explored.click("explorer-masters");
    explored.wait();
    explored.fail(Some(RequestError::Offline));
    explored.click("online-game-0");
    let handle = explored.handle;
    let counts = workspace_click(&handle, &mut explored.visual, |workspace, _| {
        (workspace.tabs.tabs().len(), workspace.problems.len())
    });
    assert_eq!(counts, (2, 1), "no new tab, one problem");
}

/// Opens the explorer on a won pawn endgame.
async fn open_endgame(cx: &mut TestAppContext, harness: Harness) -> Explored {
    let mut explored = Explored::open(cx, harness).await;
    let handle = explored.handle;
    workspace_click(&handle, &mut explored.visual, |workspace, cx| {
        let pgn = "[SetUp \"1\"]\n[FEN \"4k3/6KP/8/8/8/8/8/8 w - - 0 1\"]\n\n*";
        let tree = kingfisher_domain::parse_pgn::parse_game(pgn).tree;
        workspace.open_game_tab(kingfisher_app::edit_game::EditedGame::from_tree(tree), cx);
    });
    explored.settle();
    explored.click("game-panel-tab-explorer");
    explored
}

#[gpui::test]
async fn the_tablebase_appears_for_few_pieces_and_plays_moves(cx: &mut TestAppContext) {
    let mut explored = open_endgame(cx, Harness::new()).await;
    explored.wait();
    assert_eq!(explored.asked(), [TABLEBASE]);
    assert!(explored.shows("tablebase-view") && explored.shows("explore-position-view"));
    explored.click("tablebase-move-0");
    assert_eq!(explored.selected_ply(), 1);
    explored.fail(Some(RequestError::Offline));
    explored.wait();
    assert!(explored.shows("tablebase-problem"));
    explored.asked();
    explored.fail(None);
    explored.click("tablebase-retry");
    explored.wait();
    assert_eq!(explored.asked(), [TABLEBASE]);
    assert!(!explored.shows("tablebase-problem"));
    explored.press("ctrl-1");
    assert!(!explored.shows("tablebase-view"), "32 pieces");
}

#[gpui::test]
async fn without_network_the_tablebase_stays_away(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.permission.set(false);
    let mut explored = open_endgame(cx, harness).await;
    explored.wait();
    assert_eq!(explored.asked(), [""; 0]);
    assert!(!explored.shows("tablebase-view"));
}
