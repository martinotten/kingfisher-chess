//! "Add Database" dialog: download from the web catalog, import PGN files or
//! open an existing database file.

use super::widgets::{action_button, dialog_overlay, dialog_title, dimmed_text};
use super::{AddTab, DatabaseJob, alert_box, ellipsis_text, labeled_field_flex, progress_bar};
use crate::Workspace;
use crate::catalog;
use crate::i18n::text as t;
use crate::theme;
use crate::ui::{icon, icon_button};
use ec_accounts::DatabaseCatalogEntry;
use gpui::{Context, Div, Role, Stateful, div, prelude::*, px};
use std::path::PathBuf;

impl Workspace {
    pub(super) fn database_add_dialog(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        if !self.databases.add_open {
            return None;
        }
        let content = div()
            .id("db-add-dialog-content")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .gap(px(10.))
            .p(px(theme::SPACE_MD))
            .overflow_y_scroll()
            .content_start();
        let content = match (&self.databases.job, self.databases.add_tab) {
            (Some(job), _) => job_content(content, job, cx),
            (None, AddTab::Web) => self.web_content(content, cx),
            (None, AddTab::Import) => self.import_content(content, cx),
            (None, AddTab::Open) => self.open_content(content, cx),
        };
        let card = crate::ui::dialog_card(880.)
            .max_h(px(640.))
            .overflow_hidden()
            .child(add_dialog_header(cx))
            .child(self.add_dialog_tabs(cx))
            .child(content);
        Some(dialog_overlay("db-add-dialog", card))
    }

    fn add_dialog_tabs(&self, cx: &mut Context<Self>) -> Div {
        let mut row = div()
            .flex()
            .items_center()
            .gap(px(2.))
            .px(px(theme::SPACE_MD))
            .pt(px(8.))
            .flex_none();
        for (tab, id, label) in [
            (AddTab::Web, "db-add-tab-web", "Web"),
            (AddTab::Import, "db-add-tab-import", "Import PGN"),
            (AddTab::Open, "db-add-tab-open", "Open database"),
        ] {
            let button = add_dialog_tab(id, label, self.databases.add_tab == tab);
            row = row.child(button.on_click(cx.listener(move |view, _, _, cx| {
                cx.stop_propagation();
                view.database_add_dialog_tab(tab, cx);
            })));
        }
        row
    }

    fn web_content(&self, content: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        let loading = self.databases.catalog_loading && self.databases.catalog_entries.is_empty();
        let error = &self.databases.catalog_error;
        let mut grid = div()
            .grid()
            .grid_cols(2)
            .gap(px(10.))
            .min_w_0()
            .content_start();
        for (index, entry) in self.databases.catalog_entries.iter().enumerate() {
            grid = grid.child(self.catalog_card(index, entry, cx));
        }
        content
            .when(loading, |d| d.child(catalog_loading()))
            .when(!error.is_empty(), |d| {
                d.child(catalog::catalog_error_alert(
                    cx,
                    "db-add",
                    error.clone(),
                    |view, _, cx| view.database_catalog_retry(cx),
                ))
            })
            .child(grid)
    }

    fn catalog_card(
        &self,
        index: usize,
        entry: &DatabaseCatalogEntry,
        cx: &mut Context<Self>,
    ) -> Div {
        let install = catalog::install_control(
            cx,
            format!("db-install-{index}"),
            format!("db-install-{index}"),
            self.database_catalog_installed(entry),
            self.databases.downloads.get(&index),
            entry.download_link.is_none(),
            move |view, _, cx| view.database_install_catalog(index, cx),
            move |view, _, cx| view.database_cancel_catalog_install(index, cx),
        );
        let mut card = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(theme::SPACE_SM))
            .min_w_0()
            .rounded(px(theme::RADIUS_MD))
            .border_1()
            .border_color(theme::border())
            .bg(theme::surface())
            .child(catalog_caption("Database"))
            .child(
                div()
                    .min_w_0()
                    .text_size(px(theme::scaled_font(theme::FONT_SM)))
                    .font_weight(theme::WEIGHT_BOLD)
                    .text_color(theme::text_bright())
                    .child(entry.title.clone()),
            );
        if !entry.description.is_empty() {
            card = card.child(dimmed_text(entry.description.clone()).min_w_0());
        }
        card = card
            .child(div().h(px(1.)).w_full().bg(theme::border()))
            .child(catalog_stats(entry))
            .child(install);
        if let Some(error) = self.databases.download_errors.get(&index) {
            let error = dimmed_text(error.clone()).text_color(theme::danger());
            card = card.child(error.min_w_0());
        }
        card
    }

    fn import_content(&self, content: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        let files = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(dimmed_text(t("PGN file")))
            .child(self.import_files_button(cx))
            .child(dimmed_text(t("Click to select the PGN file")));
        content
            .child(labeled_field_flex("Name", self.databases.add_title.clone()))
            .child(labeled_field_flex(
                "Description",
                self.databases.add_description.clone(),
            ))
            .child(files)
            .child(dimmed_text(t(
                "New databases are created in the GPUI profile's databases directory.",
            )))
            .children(self.add_dialog_error())
            .child(
                crate::ui::dialog_buttons()
                    .child(action_button(
                        "Cancel",
                        "db-add-cancel",
                        cx,
                        Self::database_close_add_dialog,
                    ))
                    .child(action_button(
                        "Convert",
                        "db-convert",
                        cx,
                        Self::database_start_import,
                    )),
            )
    }

    fn import_files_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let files = &self.databases.add_files;
        let label = selected_files_label(files);
        let color = if files.is_empty() {
            theme::placeholder()
        } else {
            theme::text()
        };
        div()
            .id("db-add-files")
            .debug_selector(|| "db-add-files".into())
            .role(Role::Button)
            .aria_label(label.clone())
            .tab_index(0)
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .h(px(theme::CONTROL_HEIGHT))
            .rounded(px(theme::RADIUS_SM))
            .border_1()
            .border_color(theme::border())
            .bg(theme::background())
            .cursor_pointer()
            .hover(|s| s.bg(theme::surface_hover()))
            .child(icon("folder-open", 16., theme::dimmed()))
            .child(ellipsis_text(label, theme::FONT_SM, color))
            .on_click(cx.listener(|view, _, window, cx| {
                view.focus.focus(window, cx);
                view.database_pick_pgn_files(cx);
            }))
    }

    fn open_content(&self, content: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        content
            .child(
                div()
                    .text_size(px(theme::scaled_font(theme::FONT_SM)))
                    .text_color(theme::text())
                    .child(t(
                        "Open an existing DuckDB or legacy .db3 database read-only. The file is not modified.",
                    )),
            )
            .child(dimmed_text(t(
                "Opened files are remembered in the GPUI profile and can be converted from copies if they use the legacy format.",
            )))
            .children(self.add_dialog_error())
            .child(
                crate::ui::dialog_buttons()
                    .justify_start()
                    .child(action_button(
                        "Choose database file…",
                        "db-open-file",
                        cx,
                        Self::database_pick_existing,
                    ))
                    .child(action_button(
                        "Cancel",
                        "db-open-cancel",
                        cx,
                        Self::database_close_add_dialog,
                    )),
            )
    }

    fn add_dialog_error(&self) -> Option<Div> {
        let error = &self.databases.add_error;
        (!error.is_empty())
            .then(|| alert_box(error.clone(), theme::danger(), Some("alert-triangle")))
    }
}

fn add_dialog_header(cx: &mut Context<Workspace>) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .p(px(theme::SPACE_MD))
        .border_b_1()
        .border_color(theme::border())
        .child(dialog_title("Add Database"))
        .child(
            icon_button("db-add-close", "x", "Close", false, 28.)
                .debug_selector(|| "db-add-close".into())
                .on_click(cx.listener(|view, _, window, cx| {
                    view.focus.focus(window, cx);
                    view.database_close_add_dialog(cx);
                })),
        )
}

fn add_dialog_tab(id: &'static str, label: &'static str, active: bool) -> Stateful<Div> {
    let (border, text) = if active {
        (theme::primary(), theme::text_bright())
    } else {
        (theme::border().opacity(0.0), theme::dimmed())
    };
    div()
        .id(id)
        .debug_selector(move || id.into())
        .role(Role::Tab)
        .aria_label(t(label))
        .aria_selected(active)
        .tab_index(0)
        .px(px(12.))
        .py(px(6.))
        .rounded(px(theme::RADIUS_SM))
        .border_b_2()
        .border_color(border)
        .text_size(px(theme::scaled_font(theme::FONT_SM)))
        .text_color(text)
        .cursor_pointer()
        .hover(|s| s.bg(theme::surface_hover()))
        .child(t(label))
}

/// Import progress, shown on every tab while a job is running.
fn job_content(
    content: Stateful<Div>,
    job: &DatabaseJob,
    cx: &mut Context<Workspace>,
) -> Stateful<Div> {
    let subject = job.progress_name.as_ref().unwrap_or(&job.label);
    let label = if job.cancelling {
        "Cancelling…"
    } else {
        "Cancel"
    };
    content
        .child(
            div()
                .text_size(px(theme::scaled_font(theme::FONT_SM)))
                .child(format!("{} {subject}", t("Importing:"))),
        )
        .child(progress_bar(None))
        .child(dimmed_text(format!(
            "{} {} · {:.1}s",
            job.progress_games,
            t("games"),
            job.progress_elapsed as f32 / 1000.
        )))
        .child(div().flex().justify_end().child(action_button(
            label,
            "db-dialog-cancel-job",
            cx,
            Workspace::database_cancel_job,
        )))
}

fn catalog_loading() -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .py(px(24.))
        .text_size(px(theme::scaled_font(theme::FONT_SM)))
        .text_color(theme::dimmed())
        .child(icon("loader", 16., theme::primary_light_text()))
        .child(t("Loading…"))
}

fn catalog_caption(label: &'static str) -> Div {
    div()
        .text_size(px(theme::scaled_font(10.)))
        .font_weight(theme::WEIGHT_BOLD)
        .text_color(theme::dimmed())
        .child(t(label).to_uppercase())
}

fn catalog_stats(entry: &DatabaseCatalogEntry) -> Div {
    let stat = |label: &'static str, value: String| {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(1.))
            .flex_1()
            .min_w_0()
            .child(catalog_caption(label))
            .child(dimmed_text(value).text_color(theme::text_bright()))
    };
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .min_w_0()
        .child(stat("Size", catalog::format_bytes(entry.storage_size)))
        .child(stat("Games", catalog::format_count(entry.game_count)))
        .child(stat("Players", catalog::format_count(entry.player_count)))
}

/// The first chosen file and how many more there are.
pub(super) fn selected_files_label(files: &[PathBuf]) -> String {
    let Some((first, others)) = files.split_first() else {
        return t("Click to select the PGN file").to_string();
    };
    let name = first
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| first.display().to_string());
    if others.is_empty() {
        name
    } else {
        format!("{name} (+{})", others.len())
    }
}
