//! Copying the game and the position, and clearing drawings.

use super::*;

fn copied(visual: &VisualTestContext) -> Option<String> {
    visual.read_from_clipboard().and_then(|item| item.text())
}

#[gpui::test]
async fn the_whole_game_is_copied_as_pgn(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    visual.simulate_keystrokes("right ctrl-k");
    let pgn = copied(visual).expect("the game");
    assert_eq!(parse_game(&pgn).tree, *fixture.game.borrow().tree());
}

#[gpui::test]
async fn the_shown_position_is_copied_as_fen(cx: &mut TestAppContext) {
    let (_fixture, visual) = open(cx, GAME);
    visual.simulate_keystrokes("right right ctrl-shift-k");
    assert_eq!(
        copied(visual).as_deref(),
        Some("rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2")
    );
}

#[gpui::test]
async fn the_menu_copies_the_position_of_the_clicked_move(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    let e4 = node_named(&fixture.game.borrow(), "e4");
    let row = row_of_node(&fixture, visual, e4);
    right_click_row(visual, row);
    let item = menu_item_center(visual, "edit-menu-copy-fen");
    visual.simulate_click(item, Modifiers::none());
    assert_eq!(
        copied(visual).as_deref(),
        Some("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1")
    );
}

#[gpui::test]
async fn all_drawings_of_a_position_are_cleared_in_one_undoable_step(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    let clearable = |visual: &mut VisualTestContext| {
        fixture.view.read_with(visual, |view, _| {
            view.command_entry(CommandId::ClearShapes, Language::English)
                .enabled
        })
    };
    visual.simulate_keystrokes("right");
    let selected = fixture.game.borrow().selected();
    let before = comments_of(&fixture, selected);
    assert!(!clearable(visual));
    right_drag(visual, "e2", "e4");
    right_circle(visual, "d4");
    assert!(clearable(visual));
    let drawn = comments_of(&fixture, selected);
    visual.simulate_keystrokes("ctrl-l");
    assert_eq!(comments_of(&fixture, selected), before);
    assert!(!clearable(visual));
    visual.simulate_keystrokes("ctrl-z");
    assert_eq!(comments_of(&fixture, selected), drawn);
}

fn saved_images(fixture: &Fixture) -> Vec<String> {
    let events = fixture.events.borrow();
    let images = events.iter().filter_map(|event| match event {
        EditGameEvent::SaveImage { svg } => Some(svg.clone()),
        _ => None,
    });
    images.collect()
}

#[gpui::test]
async fn the_image_shows_the_board_with_its_drawings_and_side(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    visual.simulate_keystrokes("ctrl-shift-i right");
    right_drag(visual, "e2", "e4");
    right_circle(visual, "d4");
    visual.simulate_keystrokes("ctrl-shift-i f ctrl-shift-i");
    let images = saved_images(&fixture);
    let [start, drawn, flipped] = images.as_slice() else {
        panic!("three images, not {}", images.len());
    };
    assert_eq!(start.matches("<image ").count(), 32);
    assert!(!start.contains("<polygon") && !start.contains("<circle"));
    for image in [drawn, flipped] {
        assert_eq!(image.matches("<polygon ").count(), 1);
        assert_eq!(image.matches("<circle ").count(), 1);
    }
    assert_ne!(drawn, flipped);
}
