use gpui::{ClickEvent, Context, Role, Stateful, div, prelude::*, px};
use kingfisher_app::browse_databases::ManageDatabasesState;

use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::translate_text::{Language, format_integer, tr, tr_args};

use super::format_database_labels::format_bytes;
use super::{ManageDatabasesEvent, ManageDatabasesView};

impl ManageDatabasesView {
    pub(super) fn render_export_progress(
        &self,
        language: Language,
        state: &ManageDatabasesState,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<gpui::Div>> {
        let export = state.export();
        let theme = Theme::current(cx);
        if export.is_running() {
            let progress = export.progress();
            let text = tr_args!(
                language,
                "manage.export.progress",
                "games" => format_integer(language, progress.games.min(i64::MAX as u64) as i64),
                "bytes" => format_bytes(language, progress.bytes)
            );
            let cancel = Button::new(
                "manage-cancel-export",
                tr!(language, "manage.cancel"),
                ButtonKind::Secondary,
            )
            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                view.emit(ManageDatabasesEvent::CancelRunning, cx);
            }))
            .render(cx);
            return Some(
                div()
                    .id("manage-export-progress")
                    .debug_selector(|| "manage-export-progress".to_owned())
                    .role(Role::Status)
                    .aria_label(text.clone())
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(theme.spacing.sm))
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(text)
                    .child(cancel),
            );
        }
        if let Some(summary) = export.summary() {
            let text = tr_args!(
                language,
                "manage.export.done",
                "games" => format_integer(language, summary.games.min(i64::MAX as u64) as i64),
                "bytes" => format_bytes(language, summary.bytes)
            );
            return Some(
                div()
                    .id("manage-export-done")
                    .debug_selector(|| "manage-export-done".to_owned())
                    .role(Role::Status)
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.success)
                    .child(text),
            );
        }
        None
    }
}
