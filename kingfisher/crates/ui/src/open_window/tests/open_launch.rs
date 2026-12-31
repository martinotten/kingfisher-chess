//! Files and links that later starts of the program hand to the open window.

use super::*;

/// A window that is open, with a game as its only tab.
struct Running {
    harness: Harness,
    handle: WindowHandle<Workspace>,
    visual: VisualTestContext,
}

impl Running {
    async fn start(cx: &mut TestAppContext, launch: Launch) -> Self {
        let harness = Harness::new();
        for (name, text) in [("one.pgn", PGN_ONE), ("two.pgn", PGN_TWO)] {
            harness.fs.put(&harness.path(name), text);
        }
        let choices = Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>;
        let services = harness.services_with(choices, launch);
        let (handle, visual) = open_workspace(cx, services).await;
        let mut running = Self {
            harness,
            handle,
            visual,
        };
        running.settle();
        running
    }

    fn settle(&mut self) {
        settle(&mut self.visual, &self.harness);
        pump_ui(&mut self.visual);
        draw(&mut self.visual);
    }

    /// A further start of the program asks for `launch`.
    fn start_again(&mut self, launch: Launch) {
        let starts = lock(&self.harness.starts);
        let queue = starts.as_ref().expect("the window was opened");
        queue.unbounded_send(launch).expect("the window listens");
        drop(starts);
        self.settle();
    }

    fn paths(&self, names: &[&str]) -> Launch {
        Launch {
            paths: names.iter().map(|name| self.harness.path(name)).collect(),
            ..Launch::default()
        }
    }

    fn tabs(&mut self) -> usize {
        let root = self.handle.root(&mut self.visual).expect("root");
        root.read_with(&self.visual, |ws, _| ws.tabs.len())
    }

    fn says(&mut self, text: &str) -> bool {
        a11y(&mut self.visual).contains(text)
    }
}

fn link(address: &str) -> Launch {
    Launch {
        links: vec![address.to_owned()],
        ..Launch::default()
    }
}

#[gpui::test]
async fn later_starts_open_their_files_beside_the_others(cx: &mut TestAppContext) {
    let mut running = Running::start(cx, Launch::default()).await;
    let before = running.tabs();
    let one = running.paths(&["one.pgn"]);
    running.start_again(one);
    let opened = running.tabs();
    let two = running.paths(&["two.pgn"]);
    running.start_again(two);
    assert_eq!(running.tabs(), opened + 1);
    let again = running.paths(&["one.pgn"]);
    running.start_again(again);
    assert_eq!(running.tabs(), opened + 1, "one file has one tab");
    assert!(opened >= before);
}

#[gpui::test]
async fn a_start_without_files_changes_no_tab(cx: &mut TestAppContext) {
    let mut running = Running::start(cx, Launch::default()).await;
    let before = running.tabs();
    running.start_again(Launch::default());
    assert_eq!(running.tabs(), before);
    let problem = running.visual.debug_bounds("workspace-problem");
    assert!(problem.is_none());
}

#[gpui::test]
async fn a_link_of_the_browser_opens_its_game(cx: &mut TestAppContext) {
    let mut running = Running::start(cx, Launch::default()).await;
    running.start_again(link("https://lichess.org/abcdefgh/black"));
    let asked = running.harness.online.take_asked();
    assert_eq!(asked, ["lichess.org/game/export/abcdefgh"]);
    assert!(running.says("Carlsen – Nakamura"));
}

#[gpui::test]
async fn the_first_start_follows_a_link_too(cx: &mut TestAppContext) {
    let mut running = Running::start(cx, link("https://lichess.org/abcdefgh")).await;
    assert!(running.says("Carlsen – Nakamura"));
}

#[gpui::test]
async fn a_link_to_no_game_stays_in_the_dialog(cx: &mut TestAppContext) {
    let mut running = Running::start(cx, Launch::default()).await;
    running.start_again(link("https://example.com/game"));
    assert!(running.visual.debug_bounds("paste-game-text").is_some());
    assert!(running.says("https://example.com/game"));
    assert_eq!(running.harness.online.take_asked(), [""; 0]);
}

#[gpui::test]
async fn a_closed_window_takes_nothing_more(cx: &mut TestAppContext) {
    let mut running = Running::start(cx, Launch::default()).await;
    let starts = lock(&running.harness.starts).take().expect("a window");
    assert!(starts.unbounded_send(Launch::default()).is_ok());
    running.visual.simulate_close();
    while running.harness.jobs.run_next() {
        running.visual.run_until_parked();
    }
    running.visual.run_until_parked();
    assert!(cx.windows().is_empty());
    assert!(starts.unbounded_send(Launch::default()).is_err());
}

#[gpui::test]
async fn an_open_dialog_keeps_clicks_from_the_window_behind(cx: &mut TestAppContext) {
    let mut running = Running::start(cx, Launch::default()).await;
    let both = format!("{PGN_ONE}\n{PGN_TWO}");
    running
        .harness
        .fs
        .put(&running.harness.path("both.pgn"), &both);
    running.start_again(running.paths(&["both.pgn"]));
    assert!(running.visual.debug_bounds("game-chooser").is_some());
    let before = running.tabs();
    click_debug(&mut running.visual, "tab-new");
    running.settle();
    assert_eq!(running.tabs(), before);
    assert!(running.visual.debug_bounds("game-chooser").is_some());
}
