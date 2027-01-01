//! Collecting games in one PGN file.

use kingfisher_domain::parse_pgn::split_games;

use super::*;

async fn open_new_game(
    cx: &mut TestAppContext,
    harness: &Harness,
) -> (WindowHandle<Workspace>, VisualTestContext) {
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, harness);
    click_debug(&mut visual, "start-new-game");
    settle(&mut visual, harness);
    (handle, visual)
}

fn stored(harness: &Harness, path: &Path) -> String {
    String::from_utf8(harness.fs.bytes(path).expect("file")).expect("text")
}

/// The file and the place in it that the shown game belongs to.
fn place(handle: &WindowHandle<Workspace>, visual: &mut VisualTestContext) -> (PathBuf, usize) {
    let root = handle.root(visual).expect("root");
    root.read_with(visual, |workspace, _| {
        let game = workspace.tabs.active_tab().expect("tab").content();
        match game.as_game().expect("game").origin() {
            kingfisher_app::edit_game::GameOrigin::File(place) => (place.path.clone(), place.index),
            origin => panic!("{origin:?}"),
        }
    })
}

#[gpui::test]
async fn a_game_is_added_behind_the_games_of_a_file(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "mine.pgn");
    let (handle, mut visual) = open_new_game(cx, &harness).await;
    harness.prompts.push_paths(Ok(Some(vec![path.clone()])));
    click_run(&mut visual, &harness, "toolbar-save-into-file");
    let text = stored(&harness, &path);
    assert!(text.starts_with(PGN_GAME), "{text}");
    assert_eq!(split_games(&text).len(), 2, "{text}");
    assert_eq!(place(&handle, &mut visual), (path.clone(), 1));

    edit_glyph_with_keys(&mut visual);
    click_run(&mut visual, &harness, "toolbar-save");
    let text = stored(&harness, &path);
    assert!(text.starts_with(PGN_GAME), "only the new game changes");
    assert_eq!(split_games(&text).len(), 2, "{text}");
}

#[gpui::test]
async fn an_existing_file_can_take_the_game_instead_of_being_replaced(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "mine.pgn");
    let (handle, mut visual) = open_new_game(cx, &harness).await;
    harness.prompts.push_new_path(Ok(Some(path.clone())));
    click_run(&mut visual, &harness, "toolbar-save-as");
    click_run(&mut visual, &harness, "dialog-choice-append");
    assert!(stored(&harness, &path).starts_with(PGN_GAME));
    assert_eq!(place(&handle, &mut visual), (path, 1));
}

#[gpui::test]
async fn nothing_is_written_without_a_chosen_file(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "mine.pgn");
    let (_handle, mut visual) = open_new_game(cx, &harness).await;
    harness.prompts.push_paths(Ok(None));
    visual.simulate_keystrokes("ctrl-alt-shift-s");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_none());
    harness.prompts.push_paths(Err("no portal".to_owned()));
    click_debug(&mut visual, "toolbar-save-into-file");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    assert_eq!(stored(&harness, &path), PGN_GAME);
}
