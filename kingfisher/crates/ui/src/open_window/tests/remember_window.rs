//! Place and size of the window.

use super::*;

#[gpui::test]
async fn remembered_window_bounds_are_saved_on_resize_and_used_on_restart(cx: &mut TestAppContext) {
    use kingfisher_app::remember_window::{WINDOW_PLACEMENT_KEY, WindowPlacement};
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    let initial_size = handle
        .update(&mut visual, |_, window, _| {
            window.window_bounds().get_bounds().size
        })
        .expect("window");
    assert_eq!(
        (
            f32::from(initial_size.width),
            f32::from(initial_size.height)
        ),
        (1280.0, 820.0)
    );
    cx.simulate_window_resize(handle.into(), gpui::size(gpui::px(1000.0), gpui::px(700.0)));
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    let stored = harness
        .choices
        .read(WINDOW_PLACEMENT_KEY)
        .expect("stored placement");
    let placement: WindowPlacement = serde_json::from_str(&stored).expect("placement json");
    assert_eq!((placement.width, placement.height), (1000.0, 700.0));
    let restarted = harness.restarted();
    let (handle2, mut visual2) = open_workspace(cx, restarted.services()).await;
    settle(&mut visual2, &restarted);
    let reopened = handle2
        .update(&mut visual2, |_, window, _| {
            window.window_bounds().get_bounds().size
        })
        .expect("second window");
    assert_eq!(
        (f32::from(reopened.width), f32::from(reopened.height)),
        (1000.0, 700.0)
    );
}

#[gpui::test]
async fn layout_at_960x640_gives_the_board_its_height_and_analysis_its_content_height(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "layout.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path).await;
    cx.simulate_window_resize(handle.into(), gpui::size(gpui::px(960.0), gpui::px(640.0)));
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    pump_ui(&mut visual);
    draw(&mut visual);
    let board = visual.debug_bounds("enter-move-hit").expect("board");
    let panel = visual.debug_bounds("edit-notation-panel").expect("panel");
    let analysis = visual
        .debug_bounds("edit-analysis-slot")
        .expect("analysis slot");
    let empty = visual
        .debug_bounds("analysis-no-engines")
        .expect("empty analysis");
    assert!(f32::from(board.size.width) >= 440.0, "{board:?}");
    assert!((f32::from(board.size.width) - f32::from(board.size.height)).abs() <= 1.0);
    assert!(f32::from(panel.size.width) >= 320.0, "{panel:?}");
    assert!(f32::from(panel.size.height) > f32::from(analysis.size.height));
    assert!(f32::from(empty.size.height) <= 48.0, "{empty:?}");
}

#[gpui::test]
async fn remembered_off_screen_placement_falls_back_to_centered_default_size(
    cx: &mut TestAppContext,
) {
    use kingfisher_app::remember_window::WINDOW_PLACEMENT_KEY;
    let harness = Harness::new();
    harness
        .choices
        .write(
            WINDOW_PLACEMENT_KEY,
            r#"{"x":50000,"y":50000,"width":600,"height":400,"maximized":false}"#,
        )
        .expect("seed placement");
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let bounds = handle
        .update(&mut visual, |_, window, _| {
            window.window_bounds().get_bounds()
        })
        .expect("window");
    assert_eq!(
        (f32::from(bounds.size.width), f32::from(bounds.size.height)),
        (1280.0, 820.0)
    );
    assert!(f32::from(bounds.origin.x) < 50000.0);
}

#[test]
fn open_window_error_display_keeps_its_cause() {
    let error = crate::open_window::open_window_error(std::io::Error::other("no display"));
    assert!(error.to_string().contains("no display"));
}
