//! Saving the shown board as an image.

use super::*;

async fn save_as(
    cx: &mut TestAppContext,
    chosen: Result<Option<PathBuf>, String>,
) -> (Harness, VisualTestContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    workspace_click(&handle, &mut visual, |workspace, cx| workspace.new_tab(cx));
    settle(&mut visual, &harness);
    draw(&mut visual);
    harness.prompts.push_new_path(chosen);
    click_debug(&mut visual, "start-new-game");
    settle(&mut visual, &harness);
    draw(&mut visual);
    visual.simulate_keystrokes("ctrl-shift-i");
    settle(&mut visual, &harness);
    draw(&mut visual);
    (harness, visual)
}

#[gpui::test]
async fn the_board_is_saved_as_what_the_name_says(cx: &mut TestAppContext) {
    for (name, kind) in [("a.svg", "Svg <svg "), ("a.png", "Png <svg ")] {
        let path = PathBuf::from("/tmp").join(name);
        let (harness, _visual) = save_as(cx, Ok(Some(path.clone()))).await;
        let image = harness.fs.text(&path).expect("the image");
        assert!(image.starts_with(kind), "{image}");
    }
}

#[gpui::test]
async fn a_full_disk_is_reported(cx: &mut TestAppContext) {
    let path = PathBuf::from("/full/a.png");
    let (_harness, mut visual) = save_as(cx, Ok(Some(path))).await;
    let tree = a11y(&mut visual);
    assert!(tree.contains("The disk is full: /full/a.png"), "{tree}");
}

#[gpui::test]
async fn nothing_is_saved_or_reported_without_a_name(cx: &mut TestAppContext) {
    let (harness, mut visual) = save_as(cx, Ok(None)).await;
    assert!(harness.fs.text(Path::new("/tmp/board.png")).is_none());
    assert!(!a11y(&mut visual).contains("image"));
}

#[gpui::test]
async fn a_failing_dialog_is_reported(cx: &mut TestAppContext) {
    let (_harness, mut visual) = save_as(cx, Err("no portal".to_owned())).await;
    let tree = a11y(&mut visual);
    assert!(tree.contains("no portal"), "{tree}");
}
