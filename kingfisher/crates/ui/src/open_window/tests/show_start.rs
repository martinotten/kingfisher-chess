//! The board of the start page.

use super::play_games::click_square;
use super::*;

#[gpui::test]
async fn a_move_on_the_start_page_begins_a_game_with_it(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    visual.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(820.0)));
    settle(&mut visual, &harness);
    click_square(&mut visual, "e2");
    click_square(&mut visual, "e4");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("edit-game-view").is_some());
    assert!(a11y(&mut visual).contains("e4"));
    let root = handle.root(cx).expect("root");
    root.read_with(cx, |ws, _| assert_eq!(ws.tabs.len(), 2));
    // The page is as before for the next game.
    root.update(&mut visual, |ws, cx| ws.new_tab(cx));
    settle(&mut visual, &harness);
    click_square(&mut visual, "d2");
    click_square(&mut visual, "d4");
    settle(&mut visual, &harness);
    root.read_with(&visual, |ws, _| assert_eq!(ws.tabs.len(), 4));
}
