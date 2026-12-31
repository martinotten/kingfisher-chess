//! Setting up positions from the start page and inside an open game.

use gpui::TestAppContext;
use kingfisher_app::arrange_tabs::TabContent;
use kingfisher_app::edit_game::{EditedGame, Orientation, PlayChoice};
use shakmaty::Position as _;

use super::*;

const KINGS: &str = "4k3/8/8/8/8/8/8/4K2R w K - 0 1";

/// Replaces the text of the FEN field.
fn enter_fen(visual: &mut VisualTestContext, fen: &str) {
    click_debug(visual, "setup-fen-wrap");
    visual.simulate_keystrokes("ctrl-a");
    visual.simulate_input(fen);
    pump_ui(visual);
    draw(visual);
}

fn active_game<R>(
    handle: &WindowHandle<Workspace>,
    visual: &mut VisualTestContext,
    read: impl FnOnce(&EditedGame) -> R,
) -> R {
    workspace_click(handle, visual, |ws, _| {
        let tab = ws.tabs.active_tab().expect("active tab");
        read(tab.content().as_game().expect("a game"))
    })
}

#[gpui::test]
async fn a_position_from_the_start_page_becomes_an_unsaved_game(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "start-set-up-position");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("setup-position").is_some());
    assert!(visual.debug_bounds("start-page").is_none());
    enter_fen(&mut visual, KINGS);
    click_debug(&mut visual, "setup-flip");
    draw(&mut visual);
    click_debug(&mut visual, "setup-apply");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("setup-position").is_none());
    assert!(visual.debug_bounds("edit-game-view").is_some());
    active_game(&handle, &mut visual, |game| {
        assert_eq!(game.tree().start().fen(), KINGS);
        assert_eq!(game.orientation(), Orientation::Black);
        assert!(game.is_unsaved());
    });
    let tabs = workspace_click(&handle, &mut visual, |ws, _| ws.tabs.len());
    assert_eq!(tabs, 1, "the start tab itself becomes the game");
}

#[gpui::test]
async fn cancelling_returns_to_the_start_page(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (_handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "start-set-up-position");
    settle(&mut visual, &harness);
    draw(&mut visual);
    visual.simulate_keystrokes("escape");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("setup-position").is_none());
    assert!(visual.debug_bounds("start-page").is_some());
}

#[gpui::test]
async fn editing_the_shown_position_asks_and_is_one_undoable_step(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "start-new-game");
    settle(&mut visual, &harness);
    let before = workspace_click(&handle, &mut visual, |ws, cx| {
        let tab = ws.tabs.active().expect("game tab");
        let mut play = |game: &mut EditedGame| {
            let mut moves = game.position().legal_moves().into_iter();
            let e4 = moves.rfind(|mv| mv.to() == shakmaty::Square::E4);
            let played = game.play_move(e4.expect("e4"), PlayChoice::NewMainLine);
            assert!(played.is_ok());
        };
        drop(ws.apply_game_update(tab, &mut play, cx));
        ws.reload_active_game_view(cx);
        let game = ws.tabs.tab(tab).and_then(|tab| tab.content().as_game());
        game.expect("game").tree().clone()
    });
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "action-set-up-position");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("setup-in-place-banner").is_some());
    assert!(a11y(&mut visual).contains("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b"));
    assert!(
        workspace_click(&handle, &mut visual, |ws, _| ws.active.analysis.is_none()),
        "nothing is analysed behind the editor"
    );
    enter_fen(&mut visual, KINGS);
    click_debug(&mut visual, "setup-apply");
    draw(&mut visual);
    assert!(visual.debug_bounds("setup-confirm").is_some());
    active_game(&handle, &mut visual, |game| {
        assert_eq!(game.tree(), &before)
    });
    visual.simulate_keystrokes("tab enter");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("setup-position").is_none());
    active_game(&handle, &mut visual, |game| {
        assert_eq!(game.tree().start().fen(), KINGS);
        assert_eq!(game.tree().main_line().count(), 1);
    });
    visual.simulate_keystrokes("ctrl-z");
    settle(&mut visual, &harness);
    active_game(&handle, &mut visual, |game| {
        assert_eq!(game.tree(), &before)
    });
}

#[gpui::test]
async fn an_editor_waits_in_its_tab_and_leaves_with_it(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "start-set-up-position");
    settle(&mut visual, &harness);
    let first = workspace_click(&handle, &mut visual, |ws, _| ws.tabs.active()).expect("tab");
    visual.simulate_keystrokes("ctrl-shift-p");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("setup-position").is_none());
    assert!(workspace_click(&handle, &mut visual, |ws, _| {
        let kept = ws.tabs.tab(first).expect("tab").content();
        ws.tabs.active() != Some(first) && matches!(kept, TabContent::Start)
    }));
    workspace_click(&handle, &mut visual, |ws, cx| ws.activate_tab(first, cx));
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("setup-position").is_some());
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.request_close_tab(first, Some(first), cx);
    });
    settle(&mut visual, &harness);
    assert!(workspace_click(&handle, &mut visual, |ws, _| ws
        .setups
        .is_empty()));
}
