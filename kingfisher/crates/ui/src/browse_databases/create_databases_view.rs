use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

use gpui::{App, AppContext as _, Context, ListAlignment, ListState, Window, px};
use kingfisher_app::browse_databases::{DatabaseCreateForm, ManageDatabasesState};

use crate::enter_text::TextInputView;
use crate::translate_text::{Language, tr};

use super::format_database_labels::set_text;
use super::{ManageDatabasesAccess, ManageDatabasesEvent, ManageDatabasesView, ROW_HEIGHT};

impl ManageDatabasesView {
    /// Creates the page from its access.
    pub fn new(access: ManageDatabasesAccess, cx: &mut Context<Self>) -> Self {
        let weak_weak = cx.weak_entity();
        let weak = weak_weak;
        let language = Language::current(cx);
        let path_weak = weak.clone();
        let create_path = cx.new(move |cx| {
            let placeholder = tr!(language, "manage.create.path_placeholder");
            let label = tr!(language, "manage.create.path");
            TextInputView::new(cx, placeholder, label, false).on_change(move |_, cx| {
                let weak = path_weak.clone();
                cx.defer(move |cx| {
                    drop(weak.update(cx, |view, cx| view.emit_create(cx)));
                });
            })
        });
        let title_weak = weak.clone();
        let create_title = cx.new(move |cx| {
            let placeholder = tr!(language, "manage.create.title_placeholder");
            let label = tr!(language, "manage.create.title");
            TextInputView::new(cx, placeholder, label, false).on_change(move |_, cx| {
                let weak = title_weak.clone();
                cx.defer(move |cx| {
                    drop(weak.update(cx, |view, cx| view.emit_create(cx)));
                });
            })
        });
        let description_weak = weak.clone();
        let create_description = cx.new(move |cx| {
            let placeholder = tr!(language, "manage.create.description_placeholder");
            let label = tr!(language, "manage.create.description");
            TextInputView::new(cx, placeholder, label, false).on_change(move |_, cx| {
                let weak = description_weak.clone();
                cx.defer(move |cx| {
                    drop(weak.update(cx, |view, cx| view.emit_create(cx)));
                });
            })
        });
        let rename_weak = weak;
        let rename_input = cx.new(move |cx| {
            let placeholder = tr!(language, "manage.rename.placeholder");
            let label = tr!(language, "manage.rename.label");
            TextInputView::new(cx, placeholder, label, false).on_change(move |text, cx| {
                drop(rename_weak.update(cx, |view, cx| {
                    view.emit(ManageDatabasesEvent::RenameEdited(text), cx);
                }));
            })
        });
        let initial = access.read(cx);
        let mut view = Self {
            access,
            state: None,
            handler: None,
            create_path,
            create_title,
            create_description,
            rename_input,
            list_state: ListState::new(0, ListAlignment::Top, px(ROW_HEIGHT)),
            focus_handle: cx.focus_handle().tab_stop(true),
            rows_len: 0,
            selected_index: None,
            import_started: None,
            import_total_bytes: None,
        };
        if let Some(state) = initial {
            view.install_state(state, cx);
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

    /// Reads the state again and updates the view.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let next = self.access.read(cx);
        match next {
            Some(state) => {
                self.install_state(state, cx);
                cx.notify();
            }
            None => {
                self.state = None;
                cx.notify();
            }
        }
    }

    /// The currently shown state.
    pub fn state(&self) -> Option<&ManageDatabasesState> {
        self.state.as_ref()
    }

    /// Focuses the database list for keyboard use.
    pub fn focus_list(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus_handle, cx);
    }
}

impl ManageDatabasesView {
    pub(super) fn emit(&self, event: ManageDatabasesEvent, cx: &mut App) {
        if let Some(handler) = &self.handler {
            handler(event, cx);
        }
    }

    pub(super) fn emit_create(&mut self, cx: &mut Context<Self>) {
        let target = PathBuf::from(self.create_path.read(cx).text());
        let title = self.create_title.read(cx).text();
        let description = self.create_description.read(cx).text();
        self.emit(
            ManageDatabasesEvent::EditCreate(DatabaseCreateForm {
                target,
                title,
                description,
            }),
            cx,
        );
    }

    pub(super) fn install_state(&mut self, state: ManageDatabasesState, cx: &mut Context<Self>) {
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
        let request = state.create().request();
        set_text(&self.create_path, &request.target.to_string_lossy(), cx);
        set_text(&self.create_title, &request.title, cx);
        set_text(&self.create_description, &request.description, cx);
        if let Some(question) = state.rename_question() {
            set_text(&self.rename_input, &question.name, cx);
        }
        let import = state.import();
        let generation = import.generation();
        if import.is_running() {
            if self.import_started.is_none_or(|(old, _)| old != generation) {
                self.import_started = Some((generation, Instant::now()));
                self.import_total_bytes = import.request().map(|request| {
                    request
                        .sources
                        .iter()
                        .filter_map(|path| std::fs::metadata(path).ok().map(|meta| meta.len()))
                        .sum()
                });
            }
        } else if self
            .import_started
            .is_some_and(|(old, _)| old == generation)
        {
            self.import_started = None;
            if self.import_total_bytes == Some(0) {
                self.import_total_bytes = None;
            }
        }
        self.state = Some(state);
    }
}
