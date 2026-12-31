//! The Files page: folder tree, search, kind filter and file operations.

mod arrange_state;
mod describe_folder;
mod press_keys;
mod render;
mod render_rows;
mod show_dialogs;
#[cfg(test)]
mod tests;

pub use arrange_state::BrowseFilesEvent;
pub(crate) use arrange_state::{FilesDialog, VisibleRow};
pub use describe_folder::{FolderChange, rows as folder_rows};

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable, IntoElement, ListAlignment,
    ListState, Render, Role, Window, prelude::*, px,
};
use kingfisher_app::browse_files::{EntryPath, FileBrowser, FileEntry, FileKind};

use crate::apply_theme::Theme;
use crate::enter_text::TextInputView;
use crate::report_problem::Problem;
use crate::translate_text::{Language, tr};

/// Height of one virtualised file row in pixels.
pub(crate) const ROW_HEIGHT: f32 = 32.0;

#[derive(Clone, Copy)]
pub(crate) struct ViewPaint {
    pub(crate) language: Language,
    pub(crate) theme: Theme,
}

impl ViewPaint {
    pub(crate) fn new(cx: &App) -> Self {
        Self {
            language: Language::current(cx),
            theme: Theme::current(cx),
        }
    }
}

type EventHandler = Rc<dyn Fn(BrowseFilesEvent, &mut App)>;

/// The Files page view.
pub struct BrowseFilesView {
    pub(super) browser: FileBrowser,
    pub(super) root: PathBuf,
    pub(super) visible: Vec<VisibleRow>,
    pub(super) list_state: ListState,
    pub(super) search: Entity<TextInputView>,
    pub(super) dialog: Option<FilesDialog>,
    pub(super) dialog_input: Entity<TextInputView>,
    pub(super) dialog_kind: FileKind,
    pub(super) loading: bool,
    pub(super) failure: Option<Problem>,
    pub(super) query: String,
    pub(super) focus_handle: FocusHandle,
    pub(super) dialog_focus: FocusHandle,
    pub(super) remove_focus: FocusHandle,
    handler: Option<EventHandler>,
}

impl BrowseFilesView {
    /// Creates an empty Files page.
    pub fn new(cx: &mut Context<Self>) -> Self {
        let language = Language::current(cx);
        let search_placeholder = tr!(language, "files.search.placeholder");
        let search_label = tr!(language, "files.search.label");
        let weak = cx.weak_entity();
        let search = cx.new(move |cx| {
            let change_weak = weak.clone();
            let mut input = TextInputView::new(cx, search_placeholder, search_label, false);
            input = input.on_change(move |text, cx| {
                drop(change_weak.update(cx, |view, cx| view.set_search(&text, cx)));
            });
            let submit_weak = weak;
            input.on_submit(move |_, _, cx| {
                drop(submit_weak.update(cx, |view, cx| view.open_selected(cx)));
            })
        });
        let dialog_placeholder = tr!(language, "files.dialog.name_placeholder");
        let dialog_label = tr!(language, "files.dialog.name_label");
        let dialog_weak = cx.weak_entity();
        let dialog_input = cx.new(move |cx| {
            let submit_weak = dialog_weak;
            TextInputView::new(cx, dialog_placeholder, dialog_label, false).on_submit(
                move |text, _, cx| {
                    drop(submit_weak.update(cx, |view, cx| view.confirm_dialog_text(text, cx)));
                },
            )
        });
        let list_state = ListState::new(0, ListAlignment::Top, px(ROW_HEIGHT));
        Self {
            browser: FileBrowser::new(),
            root: PathBuf::new(),
            visible: Vec::new(),
            list_state,
            search,
            dialog: None,
            dialog_input,
            dialog_kind: FileKind::Game,
            loading: false,
            failure: None,
            query: String::new(),
            focus_handle: cx.focus_handle().tab_stop(true),
            dialog_focus: cx.focus_handle(),
            remove_focus: cx.focus_handle().tab_stop(true),
            handler: None,
        }
    }

    /// Sets the callback receiving user actions.
    pub fn set_event_handler(&mut self, handler: impl Fn(BrowseFilesEvent, &mut App) + 'static) {
        self.handler = Some(Rc::new(handler));
    }

    pub(super) fn emit(&self, event: BrowseFilesEvent, cx: &mut App) {
        if let Some(handler) = &self.handler {
            handler(event, cx);
        }
    }

    /// Replaces the displayed root path.
    pub fn set_root(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        self.root = root;
        cx.notify();
    }

    /// Replaces the file tree with finished entries and clears failures.
    pub fn set_entries(&mut self, entries: Vec<FileEntry>, cx: &mut Context<Self>) {
        self.browser.set_entries(entries);
        self.failure = None;
        self.loading = false;
        self.rebuild_visible(cx);
    }

    /// Shows or clears the loading state.
    pub fn set_loading(&mut self, loading: bool, cx: &mut Context<Self>) {
        self.loading = loading;
        cx.notify();
    }

    /// Shows a failure notice for the tree instead of stale entries.
    pub fn set_failure(&mut self, problem: Problem, cx: &mut Context<Self>) {
        self.failure = Some(problem);
        self.loading = false;
        self.browser.set_entries(Vec::new());
        self.rebuild_visible(cx);
    }

    /// Remaps selection and expansion after a successful rename.
    pub fn replace_path(&mut self, from: &EntryPath, to: &EntryPath, cx: &mut Context<Self>) {
        self.browser.replace_path(from, to);
        self.rebuild_visible(cx);
    }

    /// Closes the open dialog after an operation succeeded.
    pub fn close_dialog(&mut self, cx: &mut Context<Self>) {
        self.dialog = None;
        self.dialog_input
            .update(cx, |input, cx| input.set_text("", cx));
        cx.notify();
    }

    /// Number of visible rows in the tree.
    pub fn row_count(&self) -> usize {
        self.visible.len()
    }

    /// Current search text held by the browser state.
    pub fn search_text(&self) -> &str {
        self.browser.search()
    }

    /// Current file kind filter.
    pub fn filter(&self) -> Option<FileKind> {
        self.browser.filter()
    }

    /// Focuses the search field for keyboard use.
    pub fn focus_search(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.search.read(cx).focus_handle(cx), cx);
    }

    /// The first visible file whose games were not counted yet.
    pub(crate) fn next_uncounted(&self) -> Option<&EntryPath> {
        self.browser.next_uncounted()
    }

    /// Shows how many games a file has; without a count it could not be read.
    pub(crate) fn set_game_count(
        &mut self,
        path: &EntryPath,
        count: Option<u64>,
        cx: &mut Context<Self>,
    ) {
        self.browser.set_game_count(path, count);
        self.refresh_rows();
        cx.notify();
    }

    fn refresh_rows(&mut self) {
        let rows = self.browser.visible_rows();
        self.visible = rows
            .iter()
            .map(|row| VisibleRow {
                path: row.entry.path.clone(),
                name: row.entry.name.clone(),
                kind: row.entry.kind,
                depth: row.depth,
                status: row.entry.status,
                game_count: row.entry.game_count,
                modified: row.entry.modified,
                selected: self.browser.selected() == Some(&row.entry.path),
                expanded: self.browser.is_expanded(&row.entry.path),
            })
            .collect();
    }

    /// Shows other rows, from the top of the list.
    pub(super) fn rebuild_visible(&mut self, cx: &mut Context<Self>) {
        self.refresh_rows();
        let count = self.visible.len();
        self.list_state.reset(count);
        cx.notify();
    }

    pub(super) fn set_search(&mut self, text: &str, cx: &mut Context<Self>) {
        self.query = text.to_owned();
        self.browser.set_search(text);
        self.browser.clear_selection();
        self.rebuild_visible(cx);
    }

    pub(super) fn set_filter(&mut self, kind: Option<FileKind>, cx: &mut Context<Self>) {
        self.browser.set_filter(kind);
        self.rebuild_visible(cx);
    }

    pub(super) fn toggle_folder(&mut self, path: &EntryPath, cx: &mut Context<Self>) {
        self.browser.toggle_folder(path);
        self.rebuild_visible(cx);
    }

    pub(super) fn selected_row(&self) -> Option<&VisibleRow> {
        let selected = self.browser.selected()?;
        self.visible.iter().find(|row| &row.path == selected)
    }

    pub(super) fn click_row(
        &mut self,
        position: usize,
        click_count: usize,
        cx: &mut Context<Self>,
    ) {
        let Some(row) = self.visible.get(position).cloned() else {
            return;
        };
        self.browser.select(&row.path);
        if row.kind == FileKind::Folder {
            self.browser.toggle_folder(&row.path);
            self.rebuild_visible(cx);
        } else {
            self.rebuild_visible(cx);
            if click_count >= 2 {
                self.emit(BrowseFilesEvent::OpenFile { path: row.path }, cx);
            }
        }
    }

    pub(super) fn open_selected(&mut self, cx: &mut Context<Self>) {
        let row = self
            .selected_row()
            .cloned()
            .or_else(|| self.visible.first().cloned());
        let Some(row) = row else {
            return;
        };
        if row.kind == FileKind::Folder {
            self.toggle_folder(&row.path, cx);
        } else {
            self.emit(BrowseFilesEvent::OpenFile { path: row.path }, cx);
        }
    }

    pub(super) fn open_dialog(
        &mut self,
        dialog: FilesDialog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language = Language::current(cx);
        let placeholder = match &dialog {
            FilesDialog::CreateFile => tr!(language, "files.dialog.file_placeholder"),
            FilesDialog::CreateFolder => tr!(language, "files.dialog.folder_placeholder"),
            FilesDialog::Rename { folder: true, .. } => {
                tr!(language, "files.dialog.folder_placeholder")
            }
            FilesDialog::Rename { .. } => tr!(language, "files.dialog.file_placeholder"),
            FilesDialog::Remove { .. } => tr!(language, "files.dialog.name_placeholder"),
        };
        self.dialog_kind = FileKind::Game;
        let initial = match &dialog {
            FilesDialog::Rename { path, .. } => path
                .name()
                .unwrap_or_default()
                .rsplit_once('.')
                .map_or_else(|| path.name().unwrap_or_default(), |(stem, _)| stem)
                .to_owned(),
            _ => String::new(),
        };
        self.dialog = Some(dialog);
        self.dialog_input.update(cx, |input, cx| {
            input.set_placeholder(placeholder, cx);
            input.set_text(&initial, cx);
        });
        let first = match self.dialog {
            Some(FilesDialog::Remove { .. }) => self.remove_focus.clone(),
            _ => self.dialog_input.read(cx).focus_handle(cx),
        };
        window.focus(&first, cx);
        cx.notify();
    }

    pub(super) fn confirm_dialog(&mut self, cx: &mut Context<Self>) {
        let name = self.dialog_input.read(cx).text();
        self.confirm_dialog_text(name, cx);
    }

    pub(super) fn confirm_dialog_text(&mut self, name: String, cx: &mut Context<Self>) {
        let Some(dialog) = self.dialog.clone() else {
            return;
        };
        let event = match dialog {
            FilesDialog::CreateFile => BrowseFilesEvent::CreateFile {
                parent: self.parent_folder(),
                name,
                kind: self.dialog_kind,
            },
            FilesDialog::CreateFolder => BrowseFilesEvent::CreateFolder {
                parent: self.parent_folder(),
                name,
            },
            FilesDialog::Rename { path, folder } => BrowseFilesEvent::Rename { path, name, folder },
            FilesDialog::Remove { path, .. } => BrowseFilesEvent::Remove { path },
        };
        self.emit(event, cx);
    }

    fn parent_folder(&self) -> EntryPath {
        let selected = self.browser.selected();
        let folder = selected.and_then(|path| {
            self.browser
                .entry(path)
                .is_some_and(|entry| entry.kind == FileKind::Folder)
                .then(|| path.clone())
        });
        folder
            .or_else(|| selected.and_then(parent_of))
            .unwrap_or_else(EntryPath::root)
    }
}

fn parent_of(path: &EntryPath) -> Option<EntryPath> {
    let parent = path.as_path().parent()?;
    EntryPath::from_path(parent.to_path_buf()).ok()
}

impl Focusable for BrowseFilesView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for BrowseFilesView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let paint = ViewPaint::new(cx);
        let page = self
            .render_page(paint, cx)
            .id("files-page")
            .debug_selector(|| "files-page".to_owned())
            .role(Role::Group)
            .aria_label(tr!(paint.language, "files.title"))
            .track_focus(&self.focus_handle)
            .capture_key_down(cx.listener(Self::on_key_capture))
            .relative();
        if self.dialog.is_some() {
            return page.child(self.render_dialog(paint, cx));
        }
        page
    }
}
