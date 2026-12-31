use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, AppContext as _, Context, Entity, IntoElement, ListAlignment, ListState, WeakEntity,
    Window, px,
};
use kingfisher_app::browse_databases::ManageDatabasesState;

use super::{
    BrowseDatabasesState, ManageDatabasesAccess, ManageDatabasesEvent, ManageDatabasesView,
    ROW_HEIGHT,
};
use crate::apply_theme::Dialog;
use crate::create_database::{CreateDatabaseEvent, CreateDatabaseView};
use crate::enter_text::TextInputView;
use crate::export_games::{ExportGamesEvent, ExportGamesView};
use crate::import_games::{ImportGamesEvent, ImportGamesView};
use crate::translate_text::{Language, tr};

impl ManageDatabasesView {
    /// Creates the page from its access.
    pub fn new(access: ManageDatabasesAccess, cx: &mut Context<Self>) -> Self {
        let weak = cx.weak_entity();
        let language = Language::current(cx);
        let create = make_create(cx, weak.clone());
        let create_dialog = make_create_dialog(cx, weak.clone(), create.clone(), language);
        let import = make_import(cx, weak.clone());
        let export = make_export(cx, weak.clone());
        let rename_input = make_rename_input(cx, weak, language);
        let initial = access.read(cx);
        let mut view = Self {
            access,
            state: None,
            handler: None,
            create,
            create_dialog,
            create_open: false,
            import,
            export,
            rename_input,
            list_state: ListState::new(0, ListAlignment::Top, px(ROW_HEIGHT)),
            focus_handle: cx.focus_handle().tab_stop(true),
            rows_len: 0,
            selected_index: None,
        };
        if let Some(snapshot) = initial {
            view.install_snapshot(snapshot, cx);
        }
        view
    }

    /// Sets the callback receiving view events.
    pub fn set_event_handler(
        &mut self,
        handler: impl Fn(ManageDatabasesEvent, &mut App) + 'static,
    ) {
        self.handler = Some(Rc::new(handler));
    }

    /// Reads all flow states again and updates the page.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let next = self.access.read(cx);
        match next {
            Some(snapshot) => {
                self.install_snapshot(snapshot, cx);
                cx.notify();
            }
            None => {
                self.state = None;
                cx.notify();
            }
        }
    }

    /// The catalogue state currently shown.
    pub fn state(&self) -> Option<&ManageDatabasesState> {
        self.state.as_deref().map(|snapshot| &snapshot.catalog)
    }

    /// Focuses the database list for keyboard use.
    pub fn focus_list(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus_handle, cx);
    }

    pub(super) fn emit(&self, event: ManageDatabasesEvent, cx: &mut App) {
        if let Some(handler) = &self.handler {
            handler(event, cx);
        }
    }

    pub(super) fn open_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.create_open = true;
        self.create_dialog
            .update(cx, |dialog, cx| dialog.focus(window, cx));
        cx.notify();
    }

    pub(super) fn close_create(&mut self, cx: &mut Context<Self>) {
        self.create_open = false;
        cx.notify();
    }

    pub(super) fn install_snapshot(
        &mut self,
        snapshot: Arc<BrowseDatabasesState>,
        cx: &mut Context<Self>,
    ) {
        let create = snapshot.create.clone();
        let import = snapshot.import.clone();
        let export = snapshot.export.clone();
        let folder = snapshot.catalog.folder().to_path_buf();
        self.create.update(cx, |view, cx| {
            view.set_folder(folder, cx);
            view.set_state(create, cx);
        });
        self.import
            .update(cx, |view, cx| view.set_state(import, cx));
        self.export
            .update(cx, |view, cx| view.set_state(export, cx));
        self.install_catalog(snapshot, cx);
    }

    fn install_catalog(&mut self, snapshot: Arc<BrowseDatabasesState>, cx: &mut Context<Self>) {
        let state = &snapshot.catalog;
        if self.rows_len != state.entries().len() {
            self.list_state
                .splice(0..self.rows_len, state.entries().len());
            self.rows_len = state.entries().len();
        }
        self.selected_index = state.selected().and_then(|selected| {
            state
                .entries()
                .iter()
                .position(|entry| entry.path == selected)
        });
        if let Some(question) = state.rename_question() {
            set_text(&self.rename_input, &question.name, cx);
        }
        self.state = Some(snapshot);
    }

    fn on_create_event(&mut self, event: CreateDatabaseEvent, cx: &mut Context<Self>) {
        match event {
            CreateDatabaseEvent::Edited(request) => {
                self.emit(ManageDatabasesEvent::EditCreate(request), cx);
            }
            CreateDatabaseEvent::Submit(request) => {
                self.emit(ManageDatabasesEvent::Create(request), cx);
            }
            CreateDatabaseEvent::Cancel => self.emit(ManageDatabasesEvent::CancelCreate, cx),
        }
    }

    fn on_import_event(&mut self, event: ImportGamesEvent, cx: &mut Context<Self>) {
        if event == ImportGamesEvent::Cancel {
            self.emit(ManageDatabasesEvent::CancelImport, cx);
        }
    }

    fn on_export_event(&mut self, event: ExportGamesEvent, cx: &mut Context<Self>) {
        if event == ExportGamesEvent::Cancel {
            self.emit(ManageDatabasesEvent::CancelExport, cx);
        }
    }
}

fn make_create(
    cx: &mut Context<ManageDatabasesView>,
    weak: gpui::WeakEntity<ManageDatabasesView>,
) -> Entity<CreateDatabaseView> {
    cx.new(move |cx| {
        let mut view = CreateDatabaseView::new(cx);
        let handler_weak = weak;
        view.set_event_handler(move |event, cx| {
            drop(handler_weak.update(cx, |parent, cx| parent.on_create_event(event, cx)));
        });
        view
    })
}

fn make_create_dialog(
    cx: &mut Context<ManageDatabasesView>,
    weak: WeakEntity<ManageDatabasesView>,
    create: Entity<CreateDatabaseView>,
    language: Language,
) -> Entity<Dialog> {
    cx.new(move |cx| {
        let close_weak = weak;
        Dialog::new(
            cx,
            "manage-create-dialog",
            tr!(language, "manage.create.heading"),
        )
        .content(move |_, _| create.clone().into_any_element())
        .on_close(move |_, cx| {
            drop(close_weak.update(cx, |view, cx| view.close_create(cx)));
        })
    })
}

fn make_import(
    cx: &mut Context<ManageDatabasesView>,
    weak: gpui::WeakEntity<ManageDatabasesView>,
) -> Entity<ImportGamesView> {
    cx.new(move |_| {
        let mut view = ImportGamesView::new();
        let handler_weak = weak;
        view.set_event_handler(move |event, cx| {
            drop(handler_weak.update(cx, |parent, cx| parent.on_import_event(event, cx)));
        });
        view
    })
}

fn make_export(
    cx: &mut Context<ManageDatabasesView>,
    weak: gpui::WeakEntity<ManageDatabasesView>,
) -> Entity<ExportGamesView> {
    cx.new(move |_| {
        let mut view = ExportGamesView::new();
        let handler_weak = weak;
        view.set_event_handler(move |event, cx| {
            drop(handler_weak.update(cx, |parent, cx| parent.on_export_event(event, cx)));
        });
        view
    })
}

fn set_text(entity: &Entity<TextInputView>, text: &str, cx: &mut Context<ManageDatabasesView>) {
    entity.update(cx, |input, cx| {
        if input.text() != text {
            input.set_text(text, cx);
        }
    });
}

fn make_rename_input(
    cx: &mut Context<ManageDatabasesView>,
    weak: gpui::WeakEntity<ManageDatabasesView>,
    language: Language,
) -> Entity<TextInputView> {
    cx.new(move |cx| {
        TextInputView::new(
            cx,
            tr!(language, "manage.rename.placeholder"),
            tr!(language, "manage.rename.label"),
            false,
        )
        .on_change(move |text, cx| emit_rename(&weak, text, cx))
    })
}

fn emit_rename(weak: &gpui::WeakEntity<ManageDatabasesView>, text: String, cx: &mut App) {
    drop(weak.update(cx, |view, cx| {
        view.emit(ManageDatabasesEvent::RenameEdited(text), cx);
    }));
}
