use std::path::PathBuf;

use gpui::{App, ClickEvent, Context, Stateful, div, prelude::*, px};
use kingfisher_app::browse_databases::ManageDatabasesState;

use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::translate_text::{Language, tr};

use super::{ManageDatabasesEvent, ManageDatabasesView};

struct ToolbarState<'a> {
    language: Language,
    theme: Theme,
    state: &'a ManageDatabasesState,
}

impl ManageDatabasesView {
    pub(super) fn render_toolbar(
        &self,
        language: Language,
        state: &ManageDatabasesState,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let busy = self.create.read(cx).is_running()
            || self.import.read(cx).is_running()
            || self.export.read(cx).is_running()
            || self
                .state
                .as_ref()
                .is_some_and(|state| state.clean.is_running());
        let spec = ToolbarState {
            language,
            theme: Theme::current(cx),
            state,
        };
        let usable = state
            .selected_entry()
            .is_some_and(|entry| entry.is_usable());
        let mut bar = div()
            .id("manage-toolbar")
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(spec.theme.spacing.xs))
            .w_full()
            .min_w_0();
        bar = bar
            .child(self.new_database_button(language, usable, cx))
            .child(self.refresh_button(&spec, cx));
        for action in action_specs(language, !usable, busy) {
            bar = bar.child(self.action_button(&spec, action, cx));
        }
        bar
    }

    fn new_database_button(
        &self,
        language: Language,
        has_chosen: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        // With a chosen database its games are the main action.
        let kind = if has_chosen {
            ButtonKind::Secondary
        } else {
            ButtonKind::Primary
        };
        Button::new(
            "manage-new-database",
            tr!(language, "manage.create.open"),
            kind,
        )
        .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
            view.open_create(window, cx);
        }))
        .render(cx)
    }

    fn refresh_button(
        &self,
        spec: &ToolbarState<'_>,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        Button::new(
            "manage-refresh",
            tr!(spec.language, "manage.refresh"),
            ButtonKind::Secondary,
        )
        .disabled(spec.state.loading())
        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
            view.emit(ManageDatabasesEvent::Refresh, cx);
        }))
        .render(cx)
    }

    fn action_button(
        &self,
        _spec: &ToolbarState<'_>,
        action: ActionSpec,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let event = action.event;
        Button::new(format!("manage-{}", action.id), action.label, action.kind)
            .disabled(action.disabled)
            .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                view.emit_selected(event, cx);
                if action.id == "rename" {
                    view.rename.focus(window, cx);
                }
            }))
            .render(cx)
    }

    fn emit_selected(&self, event: fn(PathBuf) -> ManageDatabasesEvent, cx: &mut App) {
        if let Some(path) = self
            .state
            .as_deref()
            .map(|snapshot| &snapshot.catalog)
            .filter(|state| {
                state
                    .selected_entry()
                    .is_some_and(|entry| entry.is_usable())
            })
            .and_then(|state| state.selected().map(PathBuf::from))
        {
            self.emit(event(path), cx);
        }
    }
}

fn action_specs(language: Language, unavailable: bool, busy: bool) -> [ActionSpec; 6] {
    [
        ActionSpec {
            id: "open",
            label: tr!(language, "manage.open").to_owned(),
            kind: ButtonKind::Primary,
            disabled: unavailable,
            event: ManageDatabasesEvent::OpenDatabase,
        },
        ActionSpec {
            id: "import",
            label: tr!(language, "manage.import").to_owned(),
            kind: ButtonKind::Secondary,
            disabled: unavailable || busy,
            event: ManageDatabasesEvent::Import,
        },
        ActionSpec {
            id: "export",
            label: tr!(language, "manage.export").to_owned(),
            kind: ButtonKind::Secondary,
            disabled: unavailable || busy,
            event: ManageDatabasesEvent::Export,
        },
        ActionSpec {
            id: "rename",
            label: tr!(language, "manage.rename").to_owned(),
            kind: ButtonKind::Secondary,
            disabled: unavailable || busy,
            event: ManageDatabasesEvent::AskRename,
        },
        ActionSpec {
            id: "clean",
            label: tr!(language, "clean.button").to_owned(),
            kind: ButtonKind::Secondary,
            disabled: unavailable || busy,
            event: ManageDatabasesEvent::AskCleanUp,
        },
        ActionSpec {
            id: "remove",
            label: tr!(language, "manage.remove").to_owned(),
            kind: ButtonKind::DangerQuiet,
            disabled: unavailable || busy,
            event: ManageDatabasesEvent::AskRemove,
        },
    ]
}

struct ActionSpec {
    id: &'static str,
    label: String,
    kind: ButtonKind,
    disabled: bool,
    event: fn(PathBuf) -> ManageDatabasesEvent,
}
