//! Opening games from a pasted text or link in the window.

use gpui::ClipboardItem;
use kingfisher_app::allow_network::RequestError;

use super::*;

const TWO_GAMES: &str = "[White \"Anna\"]\n[Black \"Ben\"]\n\n1. e4 *\n\n\
    [White \"Cleo\"]\n[Black \"Dora\"]\n\n1. d4 *";

struct Pasting {
    harness: Harness,
    handle: WindowHandle<Workspace>,
    visual: VisualTestContext,
}

impl Pasting {
    /// The window with the open dialog.
    async fn open(cx: &mut TestAppContext) -> Self {
        let harness = Harness::new();
        let (handle, visual) = open_workspace(cx, harness.services()).await;
        let mut pasting = Self {
            harness,
            handle,
            visual,
        };
        pasting.settle();
        pasting.press("ctrl-shift-v");
        pasting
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

    fn click(&mut self, id: &str) {
        click_debug(&mut self.visual, id);
        self.settle();
    }

    /// Replaces the text by the clipboard, as a person does.
    fn paste(&mut self, text: &str) {
        let item = ClipboardItem::new_string(text.to_owned());
        self.visual.write_to_clipboard(item);
        self.press("ctrl-a ctrl-v");
    }

    fn is_open(&mut self) -> bool {
        draw(&mut self.visual);
        self.visual.debug_bounds("paste-game-text").is_some()
    }

    fn says(&mut self, text: &str) -> bool {
        a11y(&mut self.visual).contains(text)
    }

    fn tabs(&mut self) -> usize {
        let root = self.handle.root(&mut self.visual).expect("root");
        root.read_with(&self.visual, |ws, _| ws.tabs.len())
    }
}

#[gpui::test]
async fn a_pasted_game_opens_in_its_own_tab(cx: &mut TestAppContext) {
    let mut pasting = Pasting::open(cx).await;
    let before = pasting.tabs();
    pasting.paste("[White \"Anna\"]\n[Black \"Ben\"]\n\n1. e4 e5 *");
    pasting.press("ctrl-enter");
    assert!(!pasting.is_open());
    assert_eq!(pasting.tabs(), before + 1);
    assert!(pasting.says("Anna – Ben"));
    assert_eq!(pasting.harness.online.take_asked(), [""; 0]);
}

#[gpui::test]
async fn the_dialog_opens_from_the_start_page_and_over_every_page(cx: &mut TestAppContext) {
    let mut pasting = Pasting::open(cx).await;
    pasting.click("paste-game-cancel");
    assert!(!pasting.is_open());
    pasting.click("start-paste-game");
    assert!(pasting.is_open());
    pasting.press("escape");
    assert!(!pasting.is_open());
    pasting.press("ctrl-shift-f");
    pasting.press("ctrl-shift-v");
    pasting.paste("4k3/8/8/8/8/8/8/4K3 w");
    pasting.click("paste-game-open");
    let panel = pasting.visual.debug_bounds("game-panel-tab-moves");
    assert!(panel.is_some(), "the tabs come back with the new game");
}

#[gpui::test]
async fn several_games_are_offered_and_the_chosen_ones_open(cx: &mut TestAppContext) {
    let mut pasting = Pasting::open(cx).await;
    let before = pasting.tabs();
    pasting.paste(TWO_GAMES);
    pasting.press("ctrl-enter");
    assert!(!pasting.is_open());
    assert!(pasting.says("1. Anna – Ben") && pasting.says("2. Cleo – Dora"));
    assert!(pasting.says("Pasted text"));
    pasting.press("down enter");
    assert_eq!(pasting.tabs(), before + 1);
    assert!(pasting.says("Cleo – Dora") && !pasting.says("Anna – Ben"));
}

#[gpui::test]
async fn a_link_asks_its_server_once(cx: &mut TestAppContext) {
    let mut pasting = Pasting::open(cx).await;
    pasting.paste("https://lichess.org/abcdefgh/black");
    pasting.press("ctrl-enter");
    let asked = pasting.harness.online.take_asked();
    assert_eq!(asked, ["lichess.org/game/export/abcdefgh"]);
    assert!(!pasting.is_open());
    assert!(pasting.says("Carlsen – Nakamura"));
}

#[gpui::test]
async fn a_refusal_keeps_the_text_and_can_be_repaired(cx: &mut TestAppContext) {
    let mut pasting = Pasting::open(cx).await;
    let before = pasting.tabs();
    pasting.press("ctrl-enter");
    assert!(!pasting.says("contains no game"), "nothing to open yet");
    pasting.paste("nothing");
    pasting.press("ctrl-enter");
    assert!(pasting.is_open() && pasting.says("The text contains no game"));
    pasting.paste("lichess.org/abcdefgh");
    assert!(!pasting.says("The text contains no game"));
    *lock(&pasting.harness.online.failure) = Some(RequestError::Offline);
    pasting.press("ctrl-enter");
    assert!(pasting.says("server could not be reached"));
    assert_eq!(pasting.tabs(), before);
    *lock(&pasting.harness.online.failure) = None;
    pasting.press("ctrl-enter");
    assert!(!pasting.is_open());
    assert_eq!(pasting.tabs(), before + 1);
}

#[gpui::test]
async fn a_closed_dialog_opens_nothing_later(cx: &mut TestAppContext) {
    let mut pasting = Pasting::open(cx).await;
    let before = pasting.tabs();
    pasting.paste("lichess.org/abcdefgh");
    // The text is not read before the jobs run, and only `settle` runs them.
    pasting.visual.simulate_keystrokes("ctrl-enter");
    assert!(pasting.says("Opening the game"));
    pasting.visual.simulate_keystrokes("ctrl-enter escape");
    pasting.press("ctrl-shift-v");
    assert!(pasting.is_open(), "the new dialog waits for its own text");
    assert_eq!(pasting.tabs(), before);
}

#[gpui::test]
async fn a_lost_job_is_reported(cx: &mut TestAppContext) {
    let mut pasting = Pasting::open(cx).await;
    pasting.paste("1. e4 *");
    pasting.harness.jobs.drop_next_job();
    pasting.press("ctrl-enter");
    assert!(!pasting.is_open());
    assert!(pasting.visual.debug_bounds("workspace-problem").is_some());
}
