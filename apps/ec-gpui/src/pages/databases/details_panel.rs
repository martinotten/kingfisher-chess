//! Right-hand side of the Databases page: settings, statistics and actions of
//! the selected database.

use super::list_page::placeholder_icon;
use super::widgets::{action_button, danger_action_button, dimmed_text, subheading};
use super::{
    DatabaseEntry, alert_box, badge, divider_label, ellipsis_text, format_number,
    labeled_field_flex, stat_tile,
};
use crate::Workspace;
use crate::i18n::text as t;
use crate::theme;
use crate::ui::{card, icon, light_button};
use ec_db::DatabaseInfo;
use gpui::{Context, Div, Stateful, div, prelude::*, px};

impl Workspace {
    pub(super) fn database_details_panel(&self, cx: &mut Context<Self>) -> Div {
        let panel = card().w(px(360.)).flex_none().min_h_0().overflow_hidden();
        let selected = self.databases.selected.as_ref().and_then(|selected| {
            self.databases
                .entries
                .iter()
                .find(|entry| entry.path == *selected)
        });
        match selected {
            Some(entry) => panel.child(self.database_details(entry, cx)),
            None => panel.child(nothing_selected()),
        }
    }

    fn database_details(&self, entry: &DatabaseEntry, cx: &mut Context<Self>) -> Stateful<Div> {
        let body = div()
            .id("db-selected-panel")
            .flex()
            .flex_col()
            .gap(px(10.))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(14.))
            .child(details_title(entry))
            .child(dimmed_text(entry.path.display().to_string()));
        let Some(info) = &entry.info else {
            return error_details(body, entry);
        };
        if info.needs_conversion {
            return self.legacy_details(body, entry, cx);
        }
        let body = body.child(divider_label("General settings"));
        let body = if entry.managed {
            self.editable_settings(body, cx)
        } else {
            read_only_settings(body, entry)
        };
        let body = body.child(self.reference_toggle(entry, cx));
        let body = database_statistics(body, entry, info, cx);
        let body = body.child(divider_label("Advanced tools"));
        let body = if entry.managed {
            self.advanced_tools(body, entry, cx)
        } else {
            body.child(dimmed_text(t(
                "Advanced tools and editing are disabled for databases opened outside the GPUI profile.",
            )))
        };
        body.child(divider_label("Actions"))
            .child(self.database_actions(entry, cx))
    }

    fn legacy_details(
        &self,
        body: Stateful<Div>,
        entry: &DatabaseEntry,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let path = entry.path.clone();
        body.child(alert_box(
            t(crate::brand::LEGACY_DATABASE_FORMAT_MESSAGE).to_string(),
            theme::warning(),
            Some("alert-triangle"),
        ))
        .child(subheading("Conversion required"))
        .child(dimmed_text(t(
            "The source is copied first and never modified; the converted database is created in the GPUI profile.",
        )))
        .child(
            action_button("Convert database", "db-convert-legacy", cx, move |view, cx| {
                if view.databases.job.is_none() {
                    view.database_convert_legacy(path.clone(), cx);
                }
            })
            .when(self.databases.job.is_some(), |d| d.opacity(0.5)),
        )
    }

    fn editable_settings(&self, body: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        body.child(labeled_field_flex(
            "Name",
            self.databases.edit_title.clone(),
        ))
        .child(labeled_field_flex(
            "Description",
            self.databases.edit_description.clone(),
        ))
        .child(div().flex().child(action_button(
            "Save changes",
            "db-save-info",
            cx,
            Self::database_save_info,
        )))
    }

    fn reference_toggle(&self, entry: &DatabaseEntry, cx: &mut Context<Self>) -> Div {
        let is_reference = self.databases.reference.as_ref() == Some(&entry.path);
        let path = entry.path.clone();
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .child(
                div()
                    .text_size(px(theme::scaled_font(theme::FONT_SM)))
                    .text_color(theme::text())
                    .child(t("Reference database")),
            )
            .child(
                crate::ui::switch("db-reference-toggle", "Reference database", is_reference)
                    .debug_selector(|| "db-reference".into())
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.focus.focus(window, cx);
                        view.database_set_reference((!is_reference).then(|| path.clone()), cx);
                    })),
            )
    }

    fn advanced_tools(
        &self,
        body: Stateful<Div>,
        entry: &DatabaseEntry,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let open_games = self.documents.iter().any(|doc| {
            let origin = doc.read(cx).database.as_ref();
            origin.is_some_and(|origin| origin.path == entry.path)
        });
        let compact_path = entry.path.clone();
        let compact = action_button("Compact database", "db-compact", cx, move |view, cx| {
            view.database_compact(compact_path.clone(), cx);
        })
        .when(open_games, |d| d.opacity(0.5));
        body.child(subheading("Merge Players"))
            .child(dimmed_text(t(
                "Replace all occurrences of the first player with the second player in the database.",
            )))
            .child(self.merge_players_row(entry, cx))
            .child(subheading("Batch Delete"))
            .child(dimmed_text(t(
                "These actions will irreversibly remove games from the database. Use with caution.",
            )))
            .child(batch_delete_row(entry, cx))
            .child(subheading("Compact database"))
            .child(dimmed_text(t("Compact the database to save disk space.")))
            .when(open_games, |d| {
                d.child(dimmed_text(t(
                    "Close games opened from this database before compacting it.",
                )))
            })
            .child(div().flex().child(compact))
    }

    fn merge_players_row(&self, entry: &DatabaseEntry, cx: &mut Context<Self>) -> Div {
        let path = entry.path.clone();
        div()
            .flex()
            .items_end()
            .gap(px(6.))
            .child(labeled_field_flex(
                "Player 1",
                self.databases.merge_player1.clone(),
            ))
            .child(action_button("Merge", "db-merge", cx, move |view, cx| {
                view.database_merge_players(path.clone(), cx);
            }))
            .child(labeled_field_flex(
                "Player 2",
                self.databases.merge_player2.clone(),
            ))
    }

    fn database_actions(&self, entry: &DatabaseEntry, cx: &mut Context<Self>) -> Div {
        let locked = !entry.managed || self.databases.job.is_some();
        let add_path = entry.path.clone();
        let export_path = entry.path.clone();
        let delete_path = entry.path.clone();
        div()
            .flex()
            .flex_wrap()
            .content_start()
            .items_center()
            .gap(px(6.))
            .child(
                action_button("Add Games", "db-add-games", cx, move |view, cx| {
                    view.database_add_games_picker(add_path.clone(), cx);
                })
                .when(locked, |d| d.opacity(0.45)),
            )
            .child(action_button(
                "Export to PGN",
                "db-export",
                cx,
                move |view, cx| view.database_export_picker(export_path.clone(), cx),
            ))
            .child(
                danger_action_button("Delete", "db-delete", cx, move |view, cx| {
                    view.database_request_delete(delete_path.clone(), cx);
                })
                .when(locked, |d| d.opacity(0.45)),
            )
    }
}

fn nothing_selected() -> Div {
    div()
        .flex()
        .flex_1()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .child(placeholder_icon(80., 40.))
        .child(
            div()
                .text_size(px(theme::scaled_font(theme::FONT_MD)))
                .font_weight(theme::WEIGHT_MEDIUM)
                .text_color(theme::dimmed())
                .child(t("No database selected")),
        )
}

fn details_title(entry: &DatabaseEntry) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .flex_1()
                .min_w_0()
                .child(icon("database", 20., theme::text()))
                .child(ellipsis_text(
                    entry.title(),
                    theme::FONT_MD,
                    theme::text_bright(),
                )),
        )
        .when(!entry.managed && entry.ready().is_some(), |d| {
            d.child(badge(t("Read-only").to_string(), theme::dimmed()))
        })
}

fn error_details(body: Stateful<Div>, entry: &DatabaseEntry) -> Stateful<Div> {
    body.child(divider_label("General settings"))
        .child(
            div()
                .text_size(px(theme::scaled_font(theme::FONT_MD)))
                .font_weight(theme::WEIGHT_BOLD)
                .child(t("There was an error loading this database")),
        )
        .child(alert_box(
            format!("{}: {}", t("Reason"), entry.error),
            theme::danger(),
            Some("alert-triangle"),
        ))
        .child(dimmed_text(t(
            "Check if the file exists and that it is not corrupted.",
        )))
}

fn read_only_settings(body: Stateful<Div>, entry: &DatabaseEntry) -> Stateful<Div> {
    let description = entry.description();
    let description = if description.is_empty() {
        "—".to_string()
    } else {
        description
    };
    body.child(read_only_value("Name", entry.title()).text_color(theme::text_bright()))
        .child(read_only_value("Description", description).text_color(theme::text()))
        .child(alert_box(
            format!(
                "{} {}",
                t("Read-only:"),
                t("opened from outside this app's profile. The file is not modified.")
            ),
            theme::warning(),
            Some("info-circle"),
        ))
}

/// A labelled value in the text color of the returned element.
fn read_only_value(label: &'static str, value: String) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(dimmed_text(t(label)))
        .child(
            div()
                .text_size(px(theme::scaled_font(theme::FONT_SM)))
                .child(value),
        )
}

fn database_statistics(
    body: Stateful<Div>,
    entry: &DatabaseEntry,
    info: &DatabaseInfo,
    cx: &mut Context<Workspace>,
) -> Stateful<Div> {
    let path = entry.path.clone();
    body.child(divider_label("Data"))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .child(stat_tile("Games", format_number(info.game_count)))
                .child(stat_tile("Players", format_number(info.player_count)))
                .child(stat_tile("Events", format_number(info.event_count))),
        )
        .child(
            light_button("db-explore", "Explore", "Explore database")
                .debug_selector(|| "db-explore".into())
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.focus.focus(window, cx);
                    view.database_open_view(path.clone(), cx);
                })),
        )
}

fn batch_delete_row(entry: &DatabaseEntry, cx: &mut Context<Workspace>) -> Div {
    let duplicates_path = entry.path.clone();
    let empty_path = entry.path.clone();
    div()
        .flex()
        .flex_wrap()
        .content_start()
        .gap(px(6.))
        .child(action_button(
            "Remove Duplicates",
            "db-remove-dups",
            cx,
            move |view, cx| view.database_remove_duplicates(duplicates_path.clone(), cx),
        ))
        .child(action_button(
            "Remove Empty Games",
            "db-remove-empty",
            cx,
            move |view, cx| view.database_remove_empty(empty_path.clone(), cx),
        ))
}
