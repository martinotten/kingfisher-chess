//! Naming, copying and closing tabs through their menu.

use kingfisher_app::arrange_tabs::{TabId, TabTitle};

use super::*;

struct TabBar {
    harness: Harness,
    handle: WindowHandle<Workspace>,
    visual: VisualTestContext,
}

impl TabBar {
    /// A window with the start tab and `games` new games.
    async fn open(cx: &mut TestAppContext, games: usize) -> Self {
        let harness = Harness::new();
        let (handle, visual) = open_workspace(cx, harness.services()).await;
        let mut bar = Self {
            harness,
            handle,
            visual,
        };
        bar.settle();
        for _ in 0..games {
            bar.press("ctrl-n");
        }
        bar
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

    fn type_text(&mut self, text: &str) {
        self.visual.simulate_input(text);
        self.settle();
    }

    /// Plays a move, so the game has something to lose.
    fn play_e4(&mut self) {
        self.click("enter-move-hit");
        self.press("enter");
        self.type_text("e4");
        self.press("enter");
    }

    fn click(&mut self, id: &str) {
        click_debug(&mut self.visual, id);
        self.settle();
    }

    fn shows(&mut self, id: &'static str) -> bool {
        draw(&mut self.visual);
        self.visual.debug_bounds(id).is_some()
    }

    fn ids(&mut self) -> Vec<TabId> {
        workspace_click(&self.handle, &mut self.visual, |workspace, _| {
            workspace.tabs.tabs().iter().map(|tab| tab.id()).collect()
        })
    }

    fn titles(&mut self) -> Vec<TabTitle> {
        workspace_click(&self.handle, &mut self.visual, |workspace, _| {
            workspace
                .tabs
                .tabs()
                .iter()
                .map(|tab| tab.title())
                .collect()
        })
    }

    fn active(&mut self) -> Option<TabId> {
        workspace_click(&self.handle, &mut self.visual, |workspace, _| {
            workspace.tabs.active()
        })
    }

    /// Opens the menu of the tab at `position` and chooses `entry`.
    fn choose(&mut self, position: usize, entry: &str) {
        self.open_menu(position);
        self.click(&format!("tab-menu-{entry}"));
        assert!(!self.shows("tab-context-menu"));
    }

    fn open_menu(&mut self, position: usize) {
        let id = self.ids()[position];
        draw(&mut self.visual);
        let id: &'static str = Box::leak(format!("tab-{id}").into_boxed_str());
        let at = self.visual.debug_bounds(id).expect("tab").center();
        let (right, none) = (gpui::MouseButton::Right, Modifiers::none());
        self.visual.simulate_mouse_down(at, right, none);
        self.visual.simulate_mouse_up(at, right, none);
        self.settle();
        assert!(self.shows("tab-context-menu"));
    }
}

fn named(name: &str) -> TabTitle {
    TabTitle::Named(name.to_owned())
}

#[gpui::test]
async fn a_tab_is_renamed_from_its_menu_and_keeps_the_name_after_a_restart(
    cx: &mut TestAppContext,
) {
    let mut bar = TabBar::open(cx, 2).await;
    bar.choose(1, "rename");
    assert!(bar.shows("rename-tab-apply"));
    // The old title is selected, so typing replaces it.
    bar.type_text("Najdorf");
    bar.press("enter");
    assert!(!bar.shows("rename-tab-apply"));
    assert_eq!(bar.titles()[1..], [named("Najdorf"), TabTitle::NewGame]);
    assert!(a11y(&mut bar.visual).contains("Najdorf"));
    session_bytes(&bar.harness, &bar.handle, &mut bar.visual);
    let harness = bar.harness.restarted();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let titles = workspace_click(&handle, &mut visual, |workspace, _| {
        let tabs = workspace.tabs.tabs().iter();
        tabs.map(|tab| tab.title()).collect::<Vec<_>>()
    });
    assert!(titles.contains(&named("Najdorf")), "{titles:?}");
}

#[gpui::test]
async fn f2_and_a_double_click_ask_for_the_name_and_escape_keeps_the_old_one(
    cx: &mut TestAppContext,
) {
    let mut bar = TabBar::open(cx, 1).await;
    bar.press("f2");
    assert!(bar.shows("rename-tab-apply"));
    bar.type_text("Nothing");
    bar.press("escape");
    assert!(!bar.shows("rename-tab-apply"));
    assert_eq!(bar.titles()[1], TabTitle::NewGame);
    let id = bar.ids()[1];
    draw(&mut bar.visual);
    let id: &'static str = Box::leak(format!("tab-{id}").into_boxed_str());
    let at = bar.visual.debug_bounds(id).expect("tab").center();
    for click_count in [1, 2] {
        let (button, modifiers) = (gpui::MouseButton::Left, Modifiers::none());
        bar.visual.simulate_event(gpui::MouseDownEvent {
            position: at,
            button,
            modifiers,
            click_count,
            first_mouse: false,
        });
        bar.visual.simulate_event(gpui::MouseUpEvent {
            position: at,
            button,
            modifiers,
            click_count,
        });
        bar.settle();
        assert_eq!(bar.shows("rename-tab-apply"), click_count == 2);
    }
    bar.click("rename-tab-cancel");
    assert_eq!(bar.titles()[1], TabTitle::NewGame);
}

#[gpui::test]
async fn a_title_that_stays_as_offered_is_no_name_and_an_empty_one_takes_it_back(
    cx: &mut TestAppContext,
) {
    let mut bar = TabBar::open(cx, 1).await;
    bar.press("f2 enter");
    assert_eq!(bar.titles()[1], TabTitle::NewGame);
    bar.press("f2");
    bar.type_text("Mine");
    bar.click("rename-tab-apply");
    assert_eq!(bar.titles()[1], named("Mine"));
    bar.press("f2 backspace enter");
    assert_eq!(bar.titles()[1], TabTitle::NewGame);
}

#[gpui::test]
async fn a_duplicated_game_opens_beside_its_original_with_the_same_moves(cx: &mut TestAppContext) {
    let mut bar = TabBar::open(cx, 2).await;
    let before = bar.ids();
    bar.press("ctrl-2");
    bar.play_e4();
    bar.choose(1, "duplicate");
    let after = bar.ids();
    assert_eq!(after.len(), 4);
    assert_eq!([after[1], after[3]], [before[1], before[2]]);
    assert_eq!(bar.active(), Some(after[2]));
    let (first, second) = (after[1], after[2]);
    let same = workspace_click(&bar.handle, &mut bar.visual, |workspace, _| {
        let game = |id| workspace.tabs.tab(id).unwrap().content().as_game().unwrap();
        assert!(game(second).pgn().contains("1. e4"));
        game(first).tree() == game(second).tree()
    });
    assert!(same);
}

#[gpui::test]
async fn closing_the_other_tabs_asks_for_each_unsaved_game_and_stops_when_one_is_kept(
    cx: &mut TestAppContext,
) {
    let mut bar = TabBar::open(cx, 4).await;
    for tab in ["ctrl-2", "ctrl-4", "ctrl-5"] {
        bar.press(tab);
        bar.play_e4();
    }
    let before = bar.ids();
    bar.choose(2, "close-others");
    // The clean start tab is gone; the first changed game asks.
    assert_eq!(bar.ids(), before[1..]);
    bar.click("dialog-choice-discard");
    assert_eq!(bar.ids(), before[2..]);
    bar.click("dialog-choice-cancel");
    assert_eq!(bar.ids(), before[2..]);
    assert!(!bar.shows("decision-dialog"));
    assert_eq!(bar.active(), Some(before[2]));
}

#[gpui::test]
async fn the_only_tab_cannot_close_others_and_the_menu_closes_on_escape(cx: &mut TestAppContext) {
    let mut bar = TabBar::open(cx, 0).await;
    bar.open_menu(0);
    bar.click("tab-menu-close-others");
    // A choice that is not possible leaves the menu open.
    assert!(bar.shows("tab-context-menu"));
    bar.press("up enter");
    assert!(bar.shows("tab-context-menu"));
    bar.press("escape");
    assert!(!bar.shows("tab-context-menu"));
    let count = bar.ids().len();
    bar.press("ctrl-n");
    assert_eq!(bar.ids().len(), count + 1);
    bar.choose(0, "close");
    assert_eq!(bar.ids().len(), count);
}
