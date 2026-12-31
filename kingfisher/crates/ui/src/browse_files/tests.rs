#![allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "UI tests drive several states through real key and mouse events"
)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use gpui::{Focusable, Modifiers, TestAppContext, VisualTestContext};
use kingfisher_app::browse_files::EntryStatus;

use super::*;
use crate::apply_theme::{ThemeSettings, apply_theme};

fn draw(visual: &mut VisualTestContext) {
    visual.update(|window, cx| {
        window.draw(cx).clear(cx);
        window.refresh();
    });
    visual.run_until_parked();
}

fn a11y(visual: &mut VisualTestContext) -> String {
    visual.update(|window, _| window.refresh());
    visual
        .update(|window, _| window.debug_a11y_tree_json())
        .unwrap_or_default()
}

fn entry(path: &str, name: &str, kind: FileKind, children: Vec<FileEntry>) -> FileEntry {
    FileEntry {
        path: EntryPath::from_path(PathBuf::from(path)).expect("path"),
        name: name.to_owned(),
        kind,
        tags: Vec::new(),
        game_count: None,
        status: EntryStatus::Readable,
        modified: None,
        children,
    }
}

fn entries() -> Vec<FileEntry> {
    vec![
        entry(
            "openings",
            "openings",
            FileKind::Folder,
            vec![
                entry("openings/rep.pgn", "rep", FileKind::Repertoire, Vec::new()),
                entry("openings/locked", "locked", FileKind::Folder, Vec::new()),
            ],
        ),
        entry("alpha.pgn", "alpha", FileKind::Game, Vec::new()),
        entry("puzzle.pgn", "puzzle", FileKind::Puzzle, Vec::new()),
    ]
}

fn open_view(
    cx: &mut TestAppContext,
) -> (
    Entity<BrowseFilesView>,
    &mut VisualTestContext,
    Arc<Mutex<Vec<BrowseFilesEvent>>>,
) {
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::English.apply(cx);
    });
    let events = Arc::new(Mutex::new(Vec::new()));
    let handler = Arc::clone(&events);
    let (view, visual) = cx.add_window_view(|_, cx| {
        let mut view = BrowseFilesView::new(cx);
        view.set_event_handler(move |event, _| {
            handler.lock().expect("events").push(event);
        });
        view.set_root(PathBuf::from("/games"), cx);
        view
    });
    visual.simulate_accessibility_activation();
    draw(visual);
    (view, visual, events)
}

fn click(visual: &mut VisualTestContext, id: &str) {
    draw(visual);
    let id: &'static str = Box::leak(id.to_owned().into_boxed_str());
    let bounds = visual
        .debug_bounds(id)
        .unwrap_or_else(|| panic!("missing bounds {id}"));
    visual.simulate_click(bounds.center(), Modifiers::none());
    visual.run_until_parked();
    draw(visual);
}

fn focus_root(view: &Entity<BrowseFilesView>, visual: &mut VisualTestContext) {
    let handle = view.read_with(visual, |view, cx| view.focus_handle(cx));
    visual.update(|window, cx| window.focus(&handle, cx));
    visual.run_until_parked();
}

#[gpui::test]
async fn tree_expands_filters_searches_and_opens_files(cx: &mut TestAppContext) {
    let (view, visual, events) = open_view(cx);
    view.update(visual, |view, cx| view.set_entries(entries(), cx));
    draw(visual);
    assert_eq!(view.read_with(visual, |view, _| view.row_count()), 3);
    assert!(visual.debug_bounds("file-row-0").is_some());
    assert!(visual.debug_bounds("file-row-2").is_some());
    // Click the folder row toggles expansion and shows children.
    click(visual, "file-row-0");
    assert_eq!(view.read_with(visual, |view, _| view.row_count()), 5);
    assert!(visual.debug_bounds("file-row-1").is_some());
    // Double-click and Enter open a file event.
    view.update(visual, |view, cx| view.click_row(2, 2, cx));
    assert_eq!(
        events.lock().expect("events").last(),
        Some(&BrowseFilesEvent::OpenFile {
            path: EntryPath::from_path(PathBuf::from("openings/rep.pgn")).expect("path")
        })
    );
    events.lock().expect("events").clear();
    // Click file selects it, Enter opens it.
    click(visual, "file-row-3");
    focus_root(&view, visual);
    visual.simulate_keystrokes("enter");
    visual.run_until_parked();
    assert!(matches!(
        events.lock().expect("events").last(),
        Some(BrowseFilesEvent::OpenFile { .. })
    ));
    // Click on folder collapses it; Enter opens it again.
    click(visual, "file-row-0");
    assert_eq!(view.read_with(visual, |view, _| view.row_count()), 3);
    focus_root(&view, visual);
    visual.simulate_keystrokes("enter");
    visual.run_until_parked();
    assert_eq!(view.read_with(visual, |view, _| view.row_count()), 5);
    click(visual, "file-row-0");
    assert_eq!(view.read_with(visual, |view, _| view.row_count()), 3);
    // Search box filters and clears.
    click(visual, "files-search-field");
    visual.simulate_input("puzzle");
    visual.run_until_parked();
    assert_eq!(view.read_with(visual, |view, _| view.row_count()), 1);
    assert_eq!(
        view.read_with(visual, |view, _| view.search_text().to_owned()),
        "puzzle"
    );
    click(visual, "files-filter-puzzle");
    assert_eq!(
        view.read_with(visual, |view, _| view.filter()),
        Some(FileKind::Puzzle)
    );
    click(visual, "files-filter-all");
    assert_eq!(view.read_with(visual, |view, _| view.filter()), None);
    // Change folder emits an event.
    click(visual, "files-change-dir");
    assert_eq!(
        events.lock().expect("events").last(),
        Some(&BrowseFilesEvent::ChooseFolder)
    );
    // Refresh emits an event.
    click(visual, "files-refresh");
    assert_eq!(
        events.lock().expect("events").last(),
        Some(&BrowseFilesEvent::Refresh)
    );
}

#[gpui::test]
async fn keyboard_selects_types_searches_and_removes_files(cx: &mut TestAppContext) {
    let (view, visual, events) = open_view(cx);
    view.update(visual, |view, cx| {
        view.set_entries(entries(), cx);
        view.set_search("", cx);
    });
    draw(visual);
    focus_root(&view, visual);
    visual.simulate_keystrokes("down down end up home");
    visual.run_until_parked();
    assert_eq!(
        view.read_with(visual, |view, _| view.browser.selected().cloned()),
        Some(EntryPath::from_path(PathBuf::from("openings")).expect("root"))
    );
    // Typing a letter appends to search and filters.
    visual.simulate_keystrokes("p");
    visual.run_until_parked();
    assert_eq!(
        view.read_with(visual, |view, _| view.search_text().to_owned()),
        "p"
    );
    // Space appends too.
    visual.simulate_keystrokes("space");
    visual.run_until_parked();
    assert_eq!(
        view.read_with(visual, |view, _| view.search_text().to_owned()),
        "p "
    );
    // Remove dialog confirms with Enter and Escape closes it.
    draw(visual);
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            let remove = FilesDialog::Remove {
                path: EntryPath::from_path(PathBuf::from("alpha.pgn")).expect("path"),
                name: "alpha".to_owned(),
            };
            view.open_dialog(remove, window, cx);
        });
    });
    draw(visual);
    visual.simulate_keystrokes("enter");
    visual.run_until_parked();
    assert_eq!(
        events.lock().expect("events").last(),
        Some(&BrowseFilesEvent::Remove {
            path: EntryPath::from_path(PathBuf::from("alpha.pgn")).expect("path")
        })
    );
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.open_dialog(FilesDialog::CreateFolder, window, cx);
        });
    });
    draw(visual);
    draw(visual);
    visual.simulate_keystrokes("escape");
    visual.run_until_parked();
    assert!(view.read_with(visual, |view, _| view.dialog.is_none()));
    // Delete key opens the remove question for the selected row.
    view.update(visual, |view, cx| {
        view.browser.set_search("");
        view.rebuild_visible(cx);
        view.browser
            .select(&EntryPath::from_path(PathBuf::from("alpha.pgn")).expect("path"));
        view.rebuild_visible(cx);
    });
    focus_root(&view, visual);
    visual.simulate_keystrokes("delete");
    visual.run_until_parked();
    assert!(view.read_with(visual, |view, _| matches!(
        view.dialog,
        Some(FilesDialog::Remove { .. })
    )));
}

#[gpui::test]
async fn dialogs_create_rename_and_confirm_with_real_clicks(cx: &mut TestAppContext) {
    let (view, visual, events) = open_view(cx);
    view.update(visual, |view, cx| view.set_entries(entries(), cx));
    draw(visual);
    click(visual, "files-create-file");
    assert!(visual.debug_bounds("files-dialog").is_some());
    click(visual, "files-dialog-kind-repertoire");
    click(visual, "files-dialog-field");
    visual.simulate_input("study");
    visual.run_until_parked();
    click(visual, "files-dialog-confirm");
    let event = events.lock().expect("events").last().cloned();
    assert!(matches!(
        event,
        Some(BrowseFilesEvent::CreateFile { name, kind: FileKind::Repertoire, .. }) if name == "study"
    ));
    view.update(visual, |view, cx| view.close_dialog(cx));
    click(visual, "files-create-dir");
    click(visual, "files-dialog-field");
    visual.simulate_input("openings2");
    visual.run_until_parked();
    visual.simulate_keystrokes("enter");
    visual.run_until_parked();
    assert!(matches!(
        events.lock().expect("events").last(),
        Some(BrowseFilesEvent::CreateFolder { name, .. }) if name == "openings2"
    ));
    view.update(visual, |view, cx| view.close_dialog(cx));
    // Select a file, rename it and confirm with Enter.
    click(visual, "file-row-1");
    click(visual, "files-rename");
    draw(visual);
    assert!(visual.debug_bounds("files-dialog").is_some());
    view.update(visual, |view, cx| {
        view.dialog_input
            .update(cx, |input, cx| input.set_text("renamed", cx));
    });
    click(visual, "files-dialog-field");
    visual.simulate_keystrokes("enter");
    visual.run_until_parked();
    assert!(matches!(
        events.lock().expect("events").last(),
        Some(BrowseFilesEvent::Rename { name, folder: false, .. }) if name == "renamed"
    ));
    // Cancel button closes the dialog.
    view.update(visual, |view, cx| view.close_dialog(cx));
    click(visual, "files-create-file");
    click(visual, "files-dialog-cancel");
    assert!(view.read_with(visual, |view, _| view.dialog.is_none()));
    // Remove click asks before emitting.
    click(visual, "file-row-1");
    click(visual, "files-delete");
    draw(visual);
    assert!(visual.debug_bounds("files-dialog-question").is_some());
    click(visual, "files-dialog-confirm");
    assert!(matches!(
        events.lock().expect("events").last(),
        Some(BrowseFilesEvent::Remove { .. })
    ));
    // Replacing a path remaps rows without errors.
    view.update(visual, |view, cx| {
        view.replace_path(
            &EntryPath::from_path(PathBuf::from("alpha.pgn")).expect("path"),
            &EntryPath::from_path(PathBuf::from("beta.pgn")).expect("path"),
            cx,
        );
    });
    draw(visual);
}

#[gpui::test]
async fn failure_loading_empty_and_virtualised_rows_render(cx: &mut TestAppContext) {
    let (view, visual, events) = open_view(cx);
    draw(visual);
    assert!(a11y(visual).contains("No files yet"));
    view.update(visual, |view, cx| {
        view.set_loading(true, cx);
    });
    draw(visual);
    assert!(visual.debug_bounds("files-loading").is_some());
    view.update(visual, |view, cx| {
        view.set_failure(
            crate::report_problem::Problem::new("Missing folder", "Check the folder."),
            cx,
        );
    });
    draw(visual);
    assert!(visual.debug_bounds("files-failure").is_some());
    click(visual, "files-retry");
    assert_eq!(
        events.lock().expect("events").last(),
        Some(&BrowseFilesEvent::Refresh)
    );
    view.update(visual, |view, cx| {
        view.set_entries(entries(), cx);
        view.set_search("nothing", cx);
    });
    draw(visual);
    assert!(a11y(visual).contains("No matches"));
    let many = (0..10_000)
        .map(|index| {
            entry(
                &format!("game_{index}.pgn"),
                &format!("game_{index}"),
                FileKind::Game,
                Vec::new(),
            )
        })
        .collect::<Vec<_>>();
    view.update(visual, |view, cx| {
        view.set_search("", cx);
        view.set_entries(many, cx);
    });
    draw(visual);
    assert_eq!(view.read_with(visual, |view, _| view.row_count()), 10_000);
    assert!(visual.debug_bounds("file-row-0").is_some());
    assert!(visual.debug_bounds("file-row-9999").is_none());
    // Unreadable folder marker and game counts render.
    let mut special = entries();
    special[0].status = EntryStatus::Unreadable;
    special[1].game_count = Some(12);
    view.update(visual, |view, cx| view.set_entries(special, cx));
    draw(visual);
    assert!(visual.debug_bounds("file-row-1").is_some());
}

#[gpui::test]
async fn search_submit_with_no_selection_and_typing_in_search_are_safe(cx: &mut TestAppContext) {
    let (view, visual, events) = open_view(cx);
    click(visual, "files-search-field");
    visual.simulate_keystrokes("enter");
    visual.run_until_parked();
    assert!(events.lock().expect("events").is_empty());
    view.update(visual, |view, cx| view.set_entries(entries(), cx));
    click(visual, "files-search-field");
    visual.simulate_input("alpha");
    visual.simulate_keystrokes("down enter");
    visual.run_until_parked();
    assert!(matches!(
        events.lock().expect("events").last(),
        Some(BrowseFilesEvent::OpenFile { .. })
    ));
}

#[gpui::test]
async fn edge_states_emit_without_handlers_and_render_missing_rows(cx: &mut TestAppContext) {
    let (view, visual, events) = open_view(cx);
    draw(visual);
    visual.update(|window, cx| {
        view.update(cx, |view, cx| view.focus_search(window, cx));
    });
    view.update(visual, |view, cx| {
        view.handler = None;
        view.emit(BrowseFilesEvent::Refresh, cx);
        view.click_row(999, 1, cx);
        view.confirm_dialog_text("nothing".to_owned(), cx);
        let paint = ViewPaint::new(cx);
        let _ = view.render_row(999, paint, cx);
        let paint = ViewPaint::new(cx);
        let _ = view.render_dialog(paint, cx);
    });
    assert!(events.lock().expect("events").is_empty());
    focus_root(&view, visual);
    visual.simulate_keystrokes("down end delete left ctrl-a");
    visual.run_until_parked();
    assert!(events.lock().expect("events").is_empty());
    assert!(view.read_with(visual, |view, _| view.dialog.is_none()));
}

#[gpui::test]
async fn tournament_other_folder_rename_and_parent_folders_work(cx: &mut TestAppContext) {
    let (view, visual, events) = open_view(cx);
    view.update(visual, |view, cx| {
        view.set_entries(
            vec![
                entry("t.pgn", "t", FileKind::Tournament, Vec::new()),
                entry("o.txt", "o", FileKind::Other, Vec::new()),
            ],
            cx,
        );
    });
    draw(visual);
    assert!(a11y(visual).contains('t'));
    view.update(visual, |view, cx| view.set_entries(entries(), cx));
    draw(visual);
    // Selecting a folder and creating a folder inside it uses the folder as parent.
    click(visual, "file-row-0");
    click(visual, "files-create-dir");
    click(visual, "files-dialog-field");
    visual.simulate_input("inner");
    visual.run_until_parked();
    click(visual, "files-dialog-confirm");
    assert!(matches!(
        events.lock().expect("events").last(),
        Some(BrowseFilesEvent::CreateFolder { parent, name })
            if parent == &EntryPath::from_path(PathBuf::from("openings")).expect("path")
                && name == "inner"
    ));
    view.update(visual, |view, cx| view.close_dialog(cx));
    // Selecting a nested file and creating a file uses its parent folder.
    click(visual, "file-row-2");
    click(visual, "files-create-file");
    click(visual, "files-dialog-field");
    visual.simulate_input("nested");
    visual.run_until_parked();
    click(visual, "files-dialog-confirm");
    let last = events.lock().expect("events").last().cloned();
    assert!(
        matches!(
            &last,
            Some(BrowseFilesEvent::CreateFile { parent, name, .. })
                if parent == &EntryPath::from_path(PathBuf::from("openings")).expect("path")
                    && name == "nested"
        ),
        "{last:?}"
    );
    view.update(visual, |view, cx| view.close_dialog(cx));
    // Renaming a folder shows the folder title, placeholder and plain name.
    click(visual, "file-row-0");
    click(visual, "files-rename");
    draw(visual);
    assert!(a11y(visual).contains("Rename folder"));
    assert!(visual.debug_bounds("files-dialog").is_some());
    click(visual, "files-dialog-cancel");
    // Clicking an active kind filter turns it off again.
    view.update(visual, |view, cx| view.set_entries(entries(), cx));
    draw(visual);
    click(visual, "files-filter-puzzle");
    assert_eq!(
        view.read_with(visual, |view, _| view.filter()),
        Some(FileKind::Puzzle)
    );
    click(visual, "files-filter-puzzle");
    assert_eq!(view.read_with(visual, |view, _| view.filter()), None);
    // Root fallback when a top-level file is selected.
    click(visual, "files-filter-all");
    view.update(visual, |view, cx| view.set_search("", cx));
    draw(visual);
    click(visual, "file-row-2");
    click(visual, "files-create-dir");
    click(visual, "files-dialog-field");
    visual.simulate_input("top");
    visual.run_until_parked();
    click(visual, "files-dialog-confirm");
    assert!(matches!(
        events.lock().expect("events").last(),
        Some(BrowseFilesEvent::CreateFolder { parent, .. }) if parent.is_root()
    ));
}

#[gpui::test]
async fn rows_show_kind_and_date_and_selection_buttons_explain_themselves(cx: &mut TestAppContext) {
    let (view, visual, _) = open_view(cx);
    let mut dated = entry("dated.pgn", "dated", FileKind::Game, Vec::new());
    dated.modified = kingfisher_app::browse_files::ModifiedTime::from_system_time(
        std::time::UNIX_EPOCH + std::time::Duration::from_secs(86_400),
    );
    let undated = entry("undated.pgn", "undated", FileKind::Puzzle, Vec::new());
    view.update(visual, |view, cx| {
        view.set_entries(vec![dated, undated], cx)
    });
    draw(visual);
    let tree = a11y(visual);
    assert!(tree.contains("Game"), "{tree}");
    assert!(tree.contains("January 2, 1970"), "{tree}");
    assert!(tree.contains("No date"), "{tree}");
    assert!(tree.contains("Select a file or folder first."), "{tree}");
    click(visual, "file-row-0");
    let tree = a11y(visual);
    assert!(!tree.contains("Select a file or folder first."), "{tree}");

    let mut special = entries();
    special[0].status = EntryStatus::Unreadable;
    special[1].game_count = Some(12);
    view.update(visual, |view, cx| view.set_entries(special, cx));
    draw(visual);
    click(visual, "file-row-0");
    view.update(visual, |view, cx| {
        view.browser
            .select(&EntryPath::from_path(PathBuf::from("alpha.pgn")).expect("path"));
        view.rebuild_visible(cx);
    });
    draw(visual);
    let tree = a11y(visual);
    assert!(tree.contains("12 games"), "{tree}");
}

#[gpui::test]
async fn rename_and_remove_stay_disabled_until_a_row_is_selected(cx: &mut TestAppContext) {
    let (view, visual, events) = open_view(cx);
    view.update(visual, |view, cx| view.set_entries(entries(), cx));
    draw(visual);
    let tree = a11y(visual);
    assert!(tree.contains("Select a file or folder first."), "{tree}");
    click(visual, "files-rename");
    click(visual, "files-delete");
    assert!(events.lock().expect("events").is_empty());
    assert!(view.read_with(visual, |view, _| view.dialog.is_none()));
    click(visual, "file-row-1");
    click(visual, "files-rename");
    assert!(matches!(
        view.read_with(visual, |view, _| view.dialog.clone()),
        Some(FilesDialog::Rename { .. })
    ));
    view.update(visual, |view, cx| view.close_dialog(cx));
    click(visual, "files-delete");
    assert!(matches!(
        view.read_with(visual, |view, _| view.dialog.clone()),
        Some(FilesDialog::Remove { .. })
    ));
}

impl BrowseFilesView {
    pub(crate) fn focus_search(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.search.read(cx).focus_handle(cx), cx);
    }
}
