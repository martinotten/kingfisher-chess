//! Saving games into databases and back into the place they came from.

use kingfisher_app::edit_game::{DatabasePlace, EditedGame, GameOrigin};
use kingfisher_app::insert_game::InsertGameError;
use kingfisher_domain::parse_pgn::parse_game;

use super::store_databases::default_info;
use super::*;

const MINE: &str = "mine.duckdb";
const OTHER: &str = "other.duckdb";

struct Databases {
    harness: Harness,
    handle: WindowHandle<Workspace>,
    visual: VisualTestContext,
}

impl Databases {
    /// An unsaved game without a file, and databases with these files.
    async fn open(cx: &mut TestAppContext, files: &[&str]) -> Self {
        let harness = Harness::new();
        for file in files {
            let path = harness.dir.join("databases").join(file);
            let title = if *file == MINE { "My games" } else { "" };
            harness
                .databases
                .add_database(path, default_info(title, 1), Vec::new());
        }
        let (handle, visual) = open_workspace(cx, harness.services()).await;
        let mut databases = Self {
            harness,
            handle,
            visual,
        };
        databases.finish();
        workspace_click(&databases.handle, &mut databases.visual, |ws, cx| {
            let game = parse_game("1. e4 *").tree;
            ws.open_game_tab(EditedGame::from_restored(game, GameOrigin::New, true), cx);
        });
        databases.finish();
        databases
    }

    fn path(&self, file: &str) -> PathBuf {
        self.harness.dir.join("databases").join(file)
    }

    fn finish(&mut self) {
        settle(&mut self.visual, &self.harness);
        pump_ui(&mut self.visual);
        draw(&mut self.visual);
    }

    fn press(&mut self, keys: &str) {
        self.visual.simulate_keystrokes(keys);
        self.finish();
    }

    fn click(&mut self, id: &'static str) {
        click_debug(&mut self.visual, id);
        self.finish();
    }

    /// Where the game of the active tab is stored, and whether it has unsaved changes.
    fn active(&mut self) -> (GameOrigin, bool) {
        workspace_click(&self.handle, &mut self.visual, |ws, _| {
            let tab = ws.tabs.active_tab().expect("active tab");
            let game = tab.content().as_game().expect("game");
            (game.origin().clone(), game.is_unsaved())
        })
    }

    fn place(&self, file: &str, game_id: u64) -> GameOrigin {
        GameOrigin::Database(DatabasePlace {
            path: self.path(file),
            game_id,
        })
    }

    /// The database and replaced number of every written game.
    fn written(&self) -> Vec<(PathBuf, Option<u64>)> {
        let requests = self.harness.databases.inserted().into_iter();
        requests
            .map(|request| (request.database, request.replaces))
            .collect()
    }

    fn tab_count(&mut self) -> usize {
        workspace_click(&self.handle, &mut self.visual, |ws, _| ws.tabs.tabs().len())
    }
}

#[gpui::test]
async fn a_new_game_moves_into_the_chosen_database(cx: &mut TestAppContext) {
    let mut databases = Databases::open(cx, &[MINE, OTHER]).await;
    databases.press("ctrl-alt-s");
    let tree = a11y(&mut databases.visual);
    assert!(tree.contains("My games · 1 game"), "{tree}");
    assert!(tree.contains("other · 1 game"), "{tree}");
    databases.press("down enter");
    assert!(databases.visual.debug_bounds("insert-choice-0").is_none());
    let other = databases.path(OTHER);
    assert_eq!(databases.written(), [(other.clone(), None)]);
    assert_eq!(databases.active(), (databases.place(OTHER, 101), false));
    // Later changes replace the stored game without a question.
    edit_glyph_with_keys(&mut databases.visual);
    assert!(databases.active().1);
    databases.press("ctrl-s");
    assert_eq!(databases.written()[1..], [(other, Some(101))]);
    assert_eq!(databases.active(), (databases.place(OTHER, 101), false));
    // The database used last comes first.
    databases.click("toolbar-save-into-database");
    databases.press("enter");
    assert_eq!(databases.written()[2], (databases.path(OTHER), None));
    assert_eq!(databases.active().0, databases.place(OTHER, 103));
}

#[gpui::test]
async fn leaving_the_question_saves_nothing(cx: &mut TestAppContext) {
    let mut databases = Databases::open(cx, &[MINE]).await;
    for leave in ["insert-cancel", "insert-game-close"] {
        databases.press("ctrl-alt-s");
        databases.click(leave);
        assert!(databases.visual.debug_bounds("insert-choice-0").is_none());
    }
    databases.press("ctrl-alt-s");
    databases.press("escape");
    assert!(databases.visual.debug_bounds("insert-choice-0").is_none());
    assert!(databases.written().is_empty());
    assert_eq!(databases.active(), (GameOrigin::New, true));
}

#[gpui::test]
async fn without_a_database_the_question_leads_to_their_page(cx: &mut TestAppContext) {
    let mut databases = Databases::open(cx, &[]).await;
    databases.press("ctrl-alt-s");
    let tree = a11y(&mut databases.visual);
    assert!(tree.contains("There is no database yet"), "{tree}");
    databases.press("enter");
    assert!(
        databases
            .visual
            .debug_bounds("manage-databases-view")
            .is_some()
    );
    assert!(databases.written().is_empty());
}

#[gpui::test]
async fn a_failed_save_keeps_the_changes_and_says_why(cx: &mut TestAppContext) {
    let mut databases = Databases::open(cx, &[MINE]).await;
    databases.press("ctrl-alt-s");
    databases.press("enter");
    edit_glyph_with_keys(&mut databases.visual);
    let fake = Arc::clone(&databases.harness.databases);
    fake.fail_insert(InsertGameError::GameMissing);
    databases.press("ctrl-s");
    assert_eq!(databases.active(), (databases.place(MINE, 101), true));
    let tree = a11y(&mut databases.visual);
    assert!(tree.contains("no longer in its database"), "{tree}");
}

#[gpui::test]
async fn closing_saves_into_the_database_and_stays_open_on_failure(cx: &mut TestAppContext) {
    let mut databases = Databases::open(cx, &[MINE]).await;
    databases.press("ctrl-alt-s");
    databases.press("enter");
    edit_glyph_with_keys(&mut databases.visual);
    let before = databases.tab_count();
    let fake = Arc::clone(&databases.harness.databases);
    fake.fail_insert(InsertGameError::DiskFull);
    databases.press("ctrl-w");
    databases.click("dialog-choice-save");
    assert_eq!(databases.tab_count(), before);
    assert!(databases.active().1);
    databases.press("ctrl-w");
    databases.click("dialog-choice-save");
    assert_eq!(databases.tab_count(), before - 1);
    let mine = databases.path(MINE);
    assert_eq!(databases.written()[1..], [(mine, Some(101))]);
}

#[gpui::test]
async fn saves_of_one_game_wait_for_each_other(cx: &mut TestAppContext) {
    let mut databases = Databases::open(cx, &[MINE]).await;
    databases.press("ctrl-alt-s");
    // The game is added only once, although it is saved again before that is over.
    databases.visual.simulate_keystrokes("enter");
    databases.visual.simulate_keystrokes("ctrl-s");
    databases.visual.simulate_keystrokes("ctrl-w");
    databases.finish();
    let mine = databases.path(MINE);
    assert_eq!(
        databases.written(),
        [(mine.clone(), None), (mine, Some(101))]
    );
}

#[gpui::test]
async fn a_renamed_database_keeps_its_open_games(cx: &mut TestAppContext) {
    let mut databases = Databases::open(cx, &[MINE]).await;
    databases.press("ctrl-alt-s");
    databases.press("enter");
    let (from, to) = (databases.path(MINE), databases.path(OTHER));
    workspace_click(&databases.handle, &mut databases.visual, move |ws, cx| {
        ws.forget_database(&from, Some(&to), cx);
    });
    assert_eq!(databases.active().0, databases.place(OTHER, 101));
}

#[gpui::test]
async fn a_database_game_is_open_in_one_tab_only(cx: &mut TestAppContext) {
    let mut databases = Databases::open(cx, &[MINE]).await;
    let path = databases.path(MINE);
    let fake = Arc::clone(&databases.harness.databases);
    fake.set_tree(path.clone(), 101, parse_game("1. e4 *").tree);
    databases.press("ctrl-alt-s");
    databases.press("enter");
    databases.press("ctrl-n");
    let before = databases.tab_count();
    workspace_click(&databases.handle, &mut databases.visual, move |ws, cx| {
        ws.open_database_game(
            kingfisher_app::find_games::LoadGameRequest {
                database: path,
                id: kingfisher_app::find_games::GameId(101),
            },
            parse_game("1. e4 *").tree,
            cx,
        );
    });
    databases.finish();
    assert_eq!(databases.tab_count(), before);
    assert_eq!(databases.active().0, databases.place(MINE, 101));
}
