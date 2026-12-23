//! The Databases page: header, import progress, the list of databases and the
//! dialog that confirms deleting one.

use super::widgets::{
    action_button, centered_message, danger_action_button, delete_dialog_card, dialog_overlay,
    dimmed_text,
};
use super::{DatabaseJob, alert_box, progress_bar};
use crate::Workspace;
use crate::i18n::text as t;
use crate::theme;
use crate::ui::{card, icon, icon_button};
use gpui::{Context, Div, Stateful, div, prelude::*, px};

impl Workspace {
    pub(crate) fn databases_page(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let panels = div()
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .gap(px(12.))
            .child(self.databases_list_panel(cx))
            .child(self.database_details_panel(cx));
        div()
            .id("databases-page")
            .debug_selector(|| "databases-page".into())
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .h_full()
            .px(px(12.))
            .pt(px(8.))
            .gap(px(8.))
            .child(self.databases_page_header(cx))
            .children(self.databases.job.as_ref().map(job_card))
            .children(self.databases_status_message())
            .child(panels)
            .children(self.database_add_dialog(cx))
            .children(self.database_delete_dialog(cx))
    }

    fn databases_page_header(&self, cx: &mut Context<Self>) -> Div {
        let title = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(icon("database", 22., theme::text()))
            .child(
                div()
                    .text_size(px(theme::scaled_font(theme::FONT_XL)))
                    .font_weight(theme::WEIGHT_BOLD)
                    .text_color(theme::text())
                    .child(t("Databases")),
            );
        let add = action_button("Add database…", "db-add", cx, |view, cx| {
            if view.databases.job.is_none() {
                view.database_open_add_dialog(cx);
            }
        })
        .when(self.databases.job.is_some(), |d| d.opacity(0.5));
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .flex_none()
            .child(title)
            .child(add)
            .children(self.databases.job.as_ref().map(|job| job_status(job, cx)))
    }

    /// The last error, or else the last success message.
    pub(super) fn databases_status_message(&self) -> Option<Div> {
        if !self.databases.error.is_empty() {
            return Some(alert_box(
                self.databases.error.clone(),
                theme::danger(),
                Some("alert-triangle"),
            ));
        }
        (!self.databases.message.is_empty())
            .then(|| dimmed_text(self.databases.message.clone()).text_color(theme::success()))
    }

    fn databases_list_panel(&self, cx: &mut Context<Self>) -> Div {
        let search_row = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .p(px(8.))
            .flex_none()
            .border_b_1()
            .border_color(theme::border())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(self.databases.search.clone()),
            )
            .child(
                icon_button("db-add-plus", "plus", "Add database", false, 32.)
                    .debug_selector(|| "db-add-plus".into())
                    .on_click(cx.listener(|view, _, window, cx| {
                        view.focus.focus(window, cx);
                        view.database_open_add_dialog(cx);
                    })),
            );
        let panel = card()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .child(search_row);
        if self.databases.list_loading && self.databases.entries.is_empty() {
            return panel.child(centered_message(t("Loading databases…")));
        }
        let entries = self.database_filtered_entries(cx);
        if entries.is_empty() {
            let has_search = !self.databases.search.read(cx).text().trim().is_empty();
            return panel.child(empty_list(has_search));
        }
        let mut list = div()
            .id("databases-list")
            .flex()
            .flex_wrap()
            .content_start()
            .gap(px(8.))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(8.));
        for (index, entry) in entries.iter().enumerate() {
            list = list.child(self.database_card(index, entry, cx));
        }
        panel.child(list)
    }

    fn database_delete_dialog(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let path = self.databases.delete_confirm.as_ref()?;
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        let question = t("Are you sure you want to delete this database?").to_string();
        let buttons = crate::ui::dialog_buttons()
            .child(action_button(
                "Cancel",
                "db-cancel-delete",
                cx,
                Self::database_cancel_delete,
            ))
            .child(danger_action_button(
                "Delete",
                "db-confirm-delete",
                cx,
                Self::database_confirm_delete,
            ));
        Some(dialog_overlay(
            "db-delete-dialog",
            delete_dialog_card(400., "Delete Database", question, name).child(buttons),
        ))
    }
}

pub(super) fn job_progress_text(games: u32, elapsed_ms: u32) -> String {
    if games == 0 {
        return t("Working…").to_string();
    }
    let seconds = elapsed_ms as f32 / 1000.;
    let rate = if seconds > 0.5 {
        format!(" · {:.0} games/s", games as f32 / seconds)
    } else {
        String::new()
    };
    format!("{games} {} · {:.1}s{rate}", t("games"), seconds.max(0.1))
}

/// Progress and Cancel button of the running job in the page header.
fn job_status(job: &DatabaseJob, cx: &mut Context<Workspace>) -> Div {
    let label = if job.cancelling {
        "Cancelling…"
    } else {
        "Cancel"
    };
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(dimmed_text(job_progress_text(
            job.progress_games,
            job.progress_elapsed,
        )))
        .child(
            action_button(label, "db-job-cancel", cx, Workspace::database_cancel_job)
                .when(job.cancelling, |d| d.opacity(0.5)),
        )
}

fn job_card(job: &DatabaseJob) -> Div {
    let subject = job.progress_name.as_ref().unwrap_or(&job.label);
    card()
        .flex_none()
        .gap(px(6.))
        .p(px(10.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(icon("database", 16., theme::primary_light_text()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(theme::scaled_font(theme::FONT_SM)))
                        .child(format!("{} {subject}", t("Importing:"))),
                ),
        )
        .child(progress_bar(None))
}

/// Database icon in a circle, shown where there is nothing to list.
pub(super) fn placeholder_icon(circle: f32, size: f32) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .size(px(circle))
        .rounded_full()
        .bg(theme::surface_hover())
        .child(icon("database", size, theme::dimmed()))
}

fn empty_list(has_search: bool) -> Div {
    let message = if has_search {
        t("No results")
    } else {
        t("No databases installed")
    };
    div()
        .flex()
        .flex_1()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .p(px(16.))
        .child(placeholder_icon(64., 32.))
        .child(
            div()
                .text_size(px(theme::scaled_font(theme::FONT_SM)))
                .font_weight(theme::WEIGHT_MEDIUM)
                .text_color(theme::dimmed())
                .child(message),
        )
        .when(!has_search, |d| {
            d.child(dimmed_text(t("Add a database to get started")))
        })
}
