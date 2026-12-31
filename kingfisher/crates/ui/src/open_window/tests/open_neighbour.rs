//! Going through the games of a file, and the switches of the shown game.

use kingfisher_app::arrange_tabs::TabTitle;

use super::*;

const THREE_GAMES: &str = "[White \"Anna\"]\n\n1. e4 *\n\n[White \"Ben\"]\n\n1. d4 *\n\n\
    [White \"Cleo\"]\n\n1. c4 *\n";

struct Reading {
    harness: Harness,
    handle: WindowHandle<Workspace>,
    visual: VisualTestContext,
}

impl Reading {
    /// The window with game `index` of the file.
    async fn open(cx: &mut TestAppContext, index: usize) -> Self {
        let harness = Harness::new();
        harness.fs.put(&harness.path("three.pgn"), THREE_GAMES);
        Self::open_in(cx, harness, index).await
    }

    async fn open_in(cx: &mut TestAppContext, harness: Harness, index: usize) -> Self {
        let (handle, visual) = open_workspace(cx, harness.services()).await;
        let mut reading = Self {
            harness,
            handle,
            visual,
        };
        reading.settle();
        reading.open_game(index);
        reading
    }

    fn open_game(&mut self, index: usize) {
        let path = self.harness.path("three.pgn");
        let reader = Arc::clone(&self.harness.fs);
        let file = kingfisher_app::open_game::open_file(reader.as_ref(), &path).expect("file");
        workspace_click(&self.handle, &mut self.visual, |workspace, cx| {
            workspace.open_game_from_file(file, index, cx);
        });
        self.settle();
    }

    fn settle(&mut self) {
        settle(&mut self.visual, &self.harness);
        pump_ui(&mut self.visual);
        draw(&mut self.visual);
    }

    fn press(&mut self, keys: &str) {
        self.visual.simulate_keystrokes(keys);
        self.settle();
    }

    fn white(&mut self) -> String {
        workspace_click(&self.handle, &mut self.visual, |workspace, _| {
            let game = workspace.tabs.active_tab().unwrap().content().as_game();
            let tags = game.unwrap().tree().tags();
            let white = tags.iter().find(|tag| tag.name == "White");
            white.unwrap().value.clone()
        })
    }

    fn tab_count(&mut self) -> usize {
        workspace_click(&self.handle, &mut self.visual, |workspace, _| {
            workspace.tabs.len()
        })
    }

    fn problems(&mut self) -> usize {
        workspace_click(&self.handle, &mut self.visual, |workspace, _| {
            workspace.problems.len()
        })
    }
}

#[gpui::test]
async fn page_keys_go_through_the_file_in_the_same_tab_and_stop_at_its_ends(
    cx: &mut TestAppContext,
) {
    let mut reading = Reading::open(cx, 1).await;
    let tabs = reading.tab_count();
    reading.press("pagedown");
    assert_eq!(reading.white(), "Cleo");
    reading.press("pagedown");
    assert_eq!(reading.white(), "Cleo");
    reading.press("pageup");
    reading.press("pageup");
    assert_eq!(reading.white(), "Anna");
    reading.press("pageup");
    assert_eq!(reading.white(), "Anna");
    assert_eq!((reading.tab_count(), reading.problems()), (tabs, 0));
    // The board, not only the tab, shows the new game.
    let shown = workspace_click(&reading.handle, &mut reading.visual, |workspace, cx| {
        let (_, view) = workspace.active.view.as_ref().unwrap();
        let tree = Arc::clone(&view.read(cx).snapshot().unwrap().tree);
        let game = workspace.tabs.active_tab().unwrap().content().as_game();
        *tree == *game.unwrap().tree()
    });
    assert!(shown);
}

#[gpui::test]
async fn a_changed_game_keeps_its_tab_and_an_open_neighbour_is_shown_where_it_is(
    cx: &mut TestAppContext,
) {
    let mut reading = Reading::open(cx, 0).await;
    let tabs = reading.tab_count();
    reading.press("right 1");
    reading.press("pagedown");
    assert_eq!(reading.white(), "Ben");
    assert_eq!(reading.tab_count(), tabs + 1);
    reading.press("pageup");
    assert_eq!(reading.white(), "Anna");
    assert_eq!(reading.tab_count(), tabs + 1);
    let pgn = workspace_click(&reading.handle, &mut reading.visual, |workspace, _| {
        let game = workspace.tabs.active_tab().unwrap().content().as_game();
        game.unwrap().pgn()
    });
    assert!(pgn.contains("$3"), "{pgn}");
}

#[gpui::test]
async fn a_typed_tag_is_kept_when_the_next_game_is_opened(cx: &mut TestAppContext) {
    let mut reading = Reading::open(cx, 0).await;
    reading.press("i");
    let field = reading
        .visual
        .debug_bounds("edit-tag-Event")
        .expect("field");
    let input = gpui::point(field.center().x, field.bottom() - gpui::px(12.0));
    reading.visual.simulate_click(input, Modifiers::none());
    reading.visual.simulate_input("Club evening");
    click_debug(&mut reading.visual, "edit-next-game");
    reading.settle();
    assert_eq!(reading.white(), "Ben");
    reading.press("escape pageup");
    assert_eq!(reading.white(), "Anna");
    let pgn = workspace_click(&reading.handle, &mut reading.visual, |workspace, _| {
        let game = workspace.tabs.active_tab().unwrap().content().as_game();
        game.unwrap().pgn()
    });
    assert!(pgn.contains("[Event \"Club evening\"]"), "{pgn}");
}

#[gpui::test]
async fn saving_takes_along_what_is_still_being_typed(cx: &mut TestAppContext) {
    let mut reading = Reading::open(cx, 0).await;
    reading.press("i");
    let field = reading.visual.debug_bounds("edit-tag-Site").expect("field");
    let input = gpui::point(field.center().x, field.bottom() - gpui::px(12.0));
    reading.visual.simulate_click(input, Modifiers::none());
    reading.visual.simulate_input("Berlin");
    reading.press("ctrl-s");
    let text = reading.harness.fs.text(&reading.harness.path("three.pgn"));
    assert!(text.is_some_and(|text| text.contains("[Site \"Berlin\"]")));
}

#[gpui::test]
async fn a_name_given_to_a_tab_does_not_stick_to_the_next_game(cx: &mut TestAppContext) {
    let mut reading = Reading::open(cx, 0).await;
    reading.press("f2");
    reading.visual.simulate_input("Anna's game");
    reading.press("enter");
    reading.press("pagedown");
    let title = workspace_click(&reading.handle, &mut reading.visual, |workspace, _| {
        workspace.tabs.active_tab().unwrap().title()
    });
    assert!(
        matches!(title, TabTitle::File { index: 1, .. }),
        "{title:?}"
    );
}

#[gpui::test]
async fn a_vanished_file_says_so_and_keeps_the_game(cx: &mut TestAppContext) {
    let mut reading = Reading::open(cx, 0).await;
    let path = reading.harness.path("three.pgn");
    reading.harness.fs.remove(&path);
    reading.press("pagedown");
    assert_eq!(reading.white(), "Anna");
    assert_eq!(reading.problems(), 1);
}

#[gpui::test]
async fn hidden_moves_and_evaluation_stay_hidden_in_the_next_game(cx: &mut TestAppContext) {
    let mut reading = Reading::open(cx, 0).await;
    let shows = |reading: &mut Reading, id: &'static str| {
        draw(&mut reading.visual);
        reading.visual.debug_bounds(id).is_some()
    };
    assert!(shows(&mut reading, "eval-bar"));
    reading.press("ctrl-b z");
    reading.press("pagedown");
    assert!(shows(&mut reading, "edit-show-moves"));
    assert!(!shows(&mut reading, "eval-bar"));
    let stored = reading.harness.choices.read("draw_board.evaluation");
    assert_eq!(stored.as_deref(), Some("false"));
    reading.press("ctrl-b z");
    assert!(!shows(&mut reading, "edit-show-moves"));
    assert!(shows(&mut reading, "eval-bar"));
}

#[gpui::test]
async fn one_key_pauses_all_engines_and_starts_them_again(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.fs.put(&harness.path("three.pgn"), THREE_GAMES);
    seed_installed_engines(&harness, &[("/engines/a", "Alpha"), ("/engines/b", "Beta")]);
    let mut reading = Reading::open_in(cx, harness, 0).await;
    let enabled = |reading: &Reading| {
        let snapshot = reading.harness.analysis.last_snapshot().expect("analysis");
        let snapshot = lock(&snapshot);
        let engines = snapshot.engines.iter();
        engines.map(|engine| engine.enabled).collect::<Vec<_>>()
    };
    assert_eq!(enabled(&reading), [false, false]);
    reading.press("ctrl-a");
    assert_eq!(enabled(&reading), [true, true]);
    if let Some(snapshot) = reading.harness.analysis.last_snapshot() {
        lock(&snapshot).engines[0].enabled = false;
    }
    // One engine still thinks, so the key pauses.
    reading.press("ctrl-a");
    assert_eq!(enabled(&reading), [false, false]);
}

#[gpui::test]
async fn the_wheel_over_the_board_goes_through_the_moves(cx: &mut TestAppContext) {
    let mut reading = Reading::open(cx, 0).await;
    let played = |reading: &mut Reading| {
        workspace_click(&reading.handle, &mut reading.visual, |workspace, cx| {
            let (_, view) = workspace.active.view.as_ref().unwrap();
            let snapshot = view.read(cx).snapshot().unwrap();
            shakmaty::Position::turn(snapshot.position())
        })
    };
    let turn = |reading: &mut Reading, lines: f32| {
        let board = reading
            .visual
            .debug_bounds("enter-move-hit")
            .expect("board");
        reading.visual.simulate_event(gpui::ScrollEvent {
            position: board.center(),
            delta: gpui::ScrollDelta::Lines(gpui::point(0.0, lines)),
            ..gpui::ScrollEvent::default()
        });
        reading.settle();
    };
    reading.press("home");
    assert_eq!(played(&mut reading), shakmaty::Color::White);
    turn(&mut reading, -1.0);
    assert_eq!(played(&mut reading), shakmaty::Color::Black);
    turn(&mut reading, 1.0);
    assert_eq!(played(&mut reading), shakmaty::Color::White);
}
