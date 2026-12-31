//! The Engines page: installed engines, UCI options and catalogue downloads.

mod render;
mod render_catalogue;
mod render_detail;
mod render_options;
mod show_dialogs;
#[cfg(test)]
mod tests;
mod view_state;

use view_state::EditTarget;
pub use view_state::{
    CatalogueView, DownloadView, EngineRow, InstallEngineCommand, InstallEngineCommandId,
    InstallEngineEvent, InstallEngineState, StringEdit,
};

use std::rc::Rc;

use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable, IntoElement, Render, Window,
    prelude::*,
};
use kingfisher_app::run_engine::{EngineId, OptionValue};

use crate::enter_text::TextInputView;
use crate::translate_text::{Language, tr};

type EventHandler = Rc<dyn Fn(InstallEngineEvent, &mut App)>;

/// The Engines page view.
pub struct InstallEngineView {
    pub(super) state: InstallEngineState,
    pub(super) selected: Option<EngineId>,
    pub(super) name_input: Entity<TextInputView>,
    pub(super) edit_input: Entity<TextInputView>,
    pub(super) edit_target: Option<EditTarget>,
    pub(super) remove_target: Option<EngineId>,
    pub(super) last_name_shown: String,
    pub(super) focus_handle: FocusHandle,
    handler: Option<EventHandler>,
}

/// The engine page command table without a view, used by the shortcut overview.
pub(crate) fn shortcut_commands(language: Language, loaded: bool) -> Vec<InstallEngineCommand> {
    let load_name = if loaded {
        tr!(language, "engines.catalogue.reload")
    } else {
        tr!(language, "engines.catalogue.load")
    };
    vec![
        InstallEngineCommand {
            id: InstallEngineCommandId::AddFromFile,
            name: tr!(language, "engines.add"),
            key: "",
            enabled: true,
        },
        InstallEngineCommand {
            id: InstallEngineCommandId::Refresh,
            name: tr!(language, "engines.refresh"),
            key: "",
            enabled: true,
        },
        InstallEngineCommand {
            id: InstallEngineCommandId::LoadCatalogue,
            name: load_name,
            key: "",
            enabled: true,
        },
        InstallEngineCommand {
            id: InstallEngineCommandId::CancelDownload,
            name: tr!(language, "engines.download.cancel"),
            key: "",
            enabled: true,
        },
    ]
}

impl InstallEngineView {
    /// Creates an empty Engines page.
    pub fn new(cx: &mut Context<Self>) -> Self {
        let language = Language::current(cx);
        let name_placeholder = tr!(language, "engines.name.placeholder");
        let name_label = tr!(language, "engines.name.label");
        let name_weak = cx.weak_entity();
        let name_input = cx.new(move |cx| {
            let weak = name_weak;
            TextInputView::new(cx, name_placeholder, name_label, false).on_submit(
                move |text, _, cx| {
                    drop(weak.update(cx, |view, cx| view.submit_name_text(text, cx)));
                },
            )
        });
        let edit_placeholder = tr!(language, "engines.option.string_placeholder");
        let edit_label = tr!(language, "engines.option.string_label");
        let edit_weak = cx.weak_entity();
        let edit_input = cx.new(move |cx| {
            let weak = edit_weak;
            TextInputView::new(cx, edit_placeholder, edit_label, false).on_submit(
                move |text, _, cx| {
                    drop(weak.update(cx, |view, cx| view.submit_edit_text(text, cx)));
                },
            )
        });
        Self {
            state: InstallEngineState::default(),
            selected: None,
            name_input,
            edit_input,
            edit_target: None,
            remove_target: None,
            last_name_shown: String::new(),
            focus_handle: cx.focus_handle().tab_stop(true),
            handler: None,
        }
    }

    /// Sets the callback receiving user actions.
    pub fn set_event_handler(&mut self, handler: impl Fn(InstallEngineEvent, &mut App) + 'static) {
        self.handler = Some(Rc::new(handler));
    }

    pub(super) fn emit(&self, event: InstallEngineEvent, cx: &mut App) {
        if let Some(handler) = &self.handler {
            handler(event, cx);
        }
    }

    /// Replaces the visible state and keeps the selected engine valid.
    pub fn set_state(&mut self, state: InstallEngineState, cx: &mut Context<Self>) {
        self.state = state;
        self.sync_selection(cx);
        cx.notify();
    }

    /// The current visible state.
    pub fn state(&self) -> &InstallEngineState {
        &self.state
    }

    /// The currently selected engine id.
    pub fn selected(&self) -> Option<&EngineId> {
        self.selected.as_ref()
    }

    /// Commands of the Engines page with names, keys and enabled state.
    pub fn commands(&self, language: Language) -> Vec<InstallEngineCommand> {
        let mut commands = shortcut_commands(language, self.state.catalogue.loaded);
        for command in &mut commands {
            command.enabled = match command.id {
                InstallEngineCommandId::AddFromFile | InstallEngineCommandId::Refresh => true,
                InstallEngineCommandId::LoadCatalogue => {
                    self.state.network_allowed && !self.state.catalogue.loading
                }
                InstallEngineCommandId::CancelDownload => self
                    .state
                    .download
                    .as_ref()
                    .is_some_and(|download| download.active),
            };
        }
        commands
    }

    fn sync_selection(&mut self, cx: &mut Context<Self>) {
        let valid = self
            .selected
            .as_ref()
            .is_some_and(|id| self.state.engines.iter().any(|row| row.engine.id() == id));
        if !valid {
            self.selected = self
                .state
                .engines
                .first()
                .map(|row| row.engine.id().clone());
            self.last_name_shown.clear();
        }
        if let Some(engine) = self.selected_engine()
            && engine.engine.name() != self.last_name_shown
        {
            let name = engine.engine.name().to_owned();
            self.last_name_shown = name.clone();
            self.name_input
                .update(cx, |input, cx| input.set_text(&name, cx));
        }
    }

    pub(super) fn selected_engine(&self) -> Option<&EngineRow> {
        let id = self.selected.as_ref()?;
        self.state.engines.iter().find(|row| row.engine.id() == id)
    }

    pub(super) fn select_engine(&mut self, id: EngineId, cx: &mut Context<Self>) {
        let name = self
            .state
            .engines
            .iter()
            .find(|row| row.engine.id() == &id)
            .map(|row| row.engine.name().to_owned());
        if let Some(name) = name {
            self.selected = Some(id);
            self.last_name_shown = name.clone();
            self.name_input
                .update(cx, |input, cx| input.set_text(&name, cx));
            cx.notify();
        }
    }

    pub(super) fn submit_name_text(&mut self, name: String, cx: &mut Context<Self>) {
        let Some(id) = self.selected.clone() else {
            return;
        };
        self.emit(InstallEngineEvent::Rename { id, name }, cx);
    }

    pub(super) fn open_remove(&mut self, id: EngineId, cx: &mut Context<Self>) {
        self.remove_target = Some(id);
        cx.notify();
    }

    pub(super) fn close_remove(&mut self, cx: &mut Context<Self>) {
        self.remove_target = None;
        cx.notify();
    }

    pub(super) fn confirm_remove(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.remove_target.take() else {
            return;
        };
        self.emit(InstallEngineEvent::Remove(id), cx);
        cx.notify();
    }

    pub(super) fn open_edit_string(
        &mut self,
        edit: StringEdit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit_target = Some(EditTarget::StringOption {
            id: edit.id,
            name: edit.name,
        });
        self.edit_input
            .update(cx, |input, cx| input.set_text(&edit.current, cx));
        let handle = self.edit_input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    pub(super) fn close_edit(&mut self, cx: &mut Context<Self>) {
        self.edit_target = None;
        cx.notify();
    }

    pub(super) fn submit_edit(&mut self, cx: &mut Context<Self>) {
        let value = self.edit_input.read(cx).text();
        self.submit_edit_text(value, cx);
    }

    pub(super) fn submit_edit_text(&mut self, value: String, cx: &mut Context<Self>) {
        let Some(EditTarget::StringOption { id, name }) = self.edit_target.clone() else {
            return;
        };
        self.edit_target = None;
        self.emit(
            InstallEngineEvent::SetOption {
                id,
                value: OptionValue::String { name, value },
            },
            cx,
        );
        cx.notify();
    }
}

impl Focusable for InstallEngineView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for InstallEngineView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let paint = view_state::EnginePaint::new(cx);
        let page = self
            .render_page(paint, cx)
            .id("engines-page")
            .debug_selector(|| "engines-page".to_owned())
            .role(gpui::Role::Group)
            .aria_label(tr!(paint.language, "engines.title"))
            .track_focus(&self.focus_handle)
            .relative();
        if self.remove_target.is_some() || self.edit_target.is_some() {
            return page.child(self.render_dialog(paint, cx));
        }
        page
    }
}
