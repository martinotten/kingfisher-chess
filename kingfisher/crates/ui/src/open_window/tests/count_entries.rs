//! How many games the files on the Files page have.

use super::*;

fn files(names: &[&str]) -> Vec<FileEntry> {
    let file = |name: &&str| test_entry(&format!("{name}.pgn"), name, FileKind::Game, Vec::new());
    names.iter().map(file).collect()
}

#[gpui::test]
async fn the_games_of_visible_files_are_counted(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let mut entries = files(&["club", "locked", "x", "zurich"]);
    let hidden = files(&["hidden"]);
    entries.push(test_entry("box", "box", FileKind::Folder, hidden));
    harness.shelf.set_entries(entries);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-files");
    settle(&mut visual, &harness);
    let shown = a11y(&mut visual);
    for (name, says) in [("club", "4 games"), ("x", "1 game"), ("zurich", "6 games")] {
        let label = format!("\"{name}, ");
        let row = shown.lines().find(|line| line.contains(&label));
        assert!(row.is_some_and(|row| row.contains(says)), "{shown}");
    }
    assert!(shown.contains("cannot be read"), "{shown}");
    // Nothing is left to do, not even for the file that cannot be read.
    let idle = |cx: &mut TestAppContext| {
        let root = handle.root(cx).expect("root");
        root.read_with(cx, |ws, _| ws.file_count.is_none())
    };
    assert!(idle(cx));
}

#[gpui::test]
async fn a_count_for_an_older_listing_changes_nothing(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.shelf.set_entries(files(&["club"]));
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-files");
    settle(&mut visual, &harness);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.refresh_files(cx);
        assert!(ws.file_count.is_none());
        ws.browse_view
            .update(cx, |view, cx| view.set_entries(files(&["club"]), cx));
    });
    workspace_click(&handle, &mut visual, |ws, cx| {
        assert!(ws.file_count.is_some());
        ws.refresh_files(cx);
        assert!(ws.file_count.is_none());
    });
    settle(&mut visual, &harness);
    assert!(a11y(&mut visual).contains("4 games"));
}
