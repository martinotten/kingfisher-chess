use std::path::{Path, PathBuf};

use gpui::{App, ClickEvent, Context, Stateful, div, prelude::*, px};
use kingfisher_app::browse_databases::ManageDatabasesState;

use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::translate_text::{Language, tr};

use super::{ManageDatabasesEvent, ManageDatabasesView};

impl ManageDatabasesView {
    pub(super) fn render_toolbar(
        &self,
        language: Language,
        state: &ManageDatabasesState,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let selected = state.selected().map(Path::to_path_buf);
        let busy = state.create().is_running()
            || state.import().is_running()
            || state.export().is_running();
        let mut bar = div()
            .id("manage-toolbar")
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0();
        let refresh = Button::new(
            "manage-refresh",
            tr!(language, "manage.refresh"),
            ButtonKind::Secondary,
        )
        .disabled(state.loading())
        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
            view.emit(ManageDatabasesEvent::Refresh, cx);
        }))
        .render(cx);
        bar = bar.child(refresh);
        let open = Button::new(
            "manage-open",
            tr!(language, "manage.open"),
            ButtonKind::Primary,
        )
        .disabled(selected.is_none())
        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
            view.emit_selected(ManageDatabasesEvent::OpenDatabase, cx);
        }))
        .render(cx);
        bar = bar.child(open);
        let import = Button::new(
            "manage-import",
            tr!(language, "manage.import"),
            ButtonKind::Secondary,
        )
        .disabled(selected.is_none() || busy)
        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
            view.emit_selected(ManageDatabasesEvent::Import, cx);
        }))
        .render(cx);
        bar = bar.child(import);
        let export = Button::new(
            "manage-export",
            tr!(language, "manage.export"),
            ButtonKind::Secondary,
        )
        .disabled(selected.is_none() || busy)
        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
            view.emit_selected(ManageDatabasesEvent::Export, cx);
        }))
        .render(cx);
        bar = bar.child(export);
        let rename = Button::new(
            "manage-rename",
            tr!(language, "manage.rename"),
            ButtonKind::Secondary,
        )
        .disabled(selected.is_none() || busy)
        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
            view.emit_selected(ManageDatabasesEvent::AskRename, cx);
        }))
        .render(cx);
        bar = bar.child(rename);
        let remove = Button::new(
            "manage-remove",
            tr!(language, "manage.remove"),
            ButtonKind::Danger,
        )
        .disabled(selected.is_none() || busy)
        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
            view.emit_selected(ManageDatabasesEvent::AskRemove, cx);
        }))
        .render(cx);
        bar.child(remove)
    }

    fn emit_selected(&self, event: fn(PathBuf) -> ManageDatabasesEvent, cx: &mut App) {
        if let Some(path) = self
            .state
            .as_ref()
            .and_then(|state| state.selected().map(Path::to_path_buf))
        {
            self.emit(event(path), cx);
        }
    }
}
