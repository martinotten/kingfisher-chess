//! Page of one opened database: header, tabs and the dialogs that copy or
//! delete its games.

use super::widgets::{
    action_button, centered_message, danger_action_button, delete_dialog_card, dialog_overlay,
    dialog_title, dimmed_text,
};
use super::{
    CollectionDialog, CollectionDialogKind, DatabaseEntry, DatabaseViewState, DbTab, alert_box,
    badge, chip_button, format_number,
};
use crate::Workspace;
use crate::i18n::text as t;
use crate::theme;
use crate::ui::{icon, icon_button};
use gpui::{Context, Div, Role, Stateful, div, prelude::*, px};

impl Workspace {
    pub(crate) fn database_view_page(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let page = div()
            .id("database-view-page")
            .debug_selector(|| "database-view-page".into())
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .h_full()
            .px(px(12.))
            .pt(px(8.))
            .gap(px(8.));
        let Some(view) = self.databases.view.as_ref() else {
            return page.child(centered_message(t("No database selected")));
        };
        let source = crate::player_card::PlayerCardSource::Database;
        page.child(self.view_header(view, cx))
            .children(self.databases_status_message())
            .child(view_tabs(view.tab, cx))
            .child(self.view_panes(view, cx))
            .children(self.collection_dialog(cx))
            .children(self.delete_game_dialog(cx))
            .children(self.player_card_overlay(source, cx))
            .children(self.scoutfish_modal_overlay(cx))
    }

    fn view_header(&self, view: &DatabaseViewState, cx: &mut Context<Self>) -> Div {
        let title = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .flex_1()
            .min_w_0()
            .child(
                icon_button("db-back", "arrow-back-up", "Back to databases", false, 32.)
                    .debug_selector(|| "db-back".into())
                    .on_click(cx.listener(|view, _, window, cx| {
                        view.focus.focus(window, cx);
                        view.database_back_to_list(cx);
                    })),
            )
            .child(icon("database", 20., theme::text()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(theme::scaled_font(theme::FONT_XL)))
                    .font_weight(theme::WEIGHT_BOLD)
                    .text_color(theme::text())
                    .child(view.title.clone()),
            )
            .when(!view.managed, |d| {
                d.child(badge(t("Read-only").to_string(), theme::dimmed()))
            });
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.))
            .flex_none()
            .child(title)
            .children(self.view_counts(view))
    }

    fn view_counts(&self, view: &DatabaseViewState) -> Option<Div> {
        let entries = &self.databases.entries;
        let entry = entries.iter().find(|entry| entry.path == view.path)?;
        let info = entry.info.as_ref()?;
        let counts = format!(
            "{} {} · {} {} · {} {}",
            format_number(info.game_count),
            t("games"),
            format_number(info.player_count),
            t("players"),
            format_number(info.event_count),
            t("events")
        );
        let counts = dimmed_text(counts).flex().items_center();
        Some(counts.gap(px(8.)).flex_none())
    }

    fn view_panes(&self, view: &DatabaseViewState, cx: &mut Context<Self>) -> Div {
        let (list, preview) = match view.tab {
            DbTab::Games => (
                self.database_games_pane(view, cx),
                self.database_game_preview(view, cx),
            ),
            DbTab::Players => (
                self.database_players_pane(view, cx),
                self.database_player_preview(view, cx),
            ),
            DbTab::Tournaments => (
                self.database_tournaments_pane(view, cx),
                self.database_tournament_preview(view, cx),
            ),
        };
        let scale = (theme::font_size_pct() as f32 / 100.0).clamp(1.0, 1.2);
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .gap(px(12.))
            .child(list)
            .child(
                div()
                    .w(px(360.0 * scale))
                    .flex_none()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(preview),
            )
    }

    fn collection_dialog(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let dialog = self.databases.collection_dialog.as_ref()?;
        let body = div().flex().flex_col().gap(px(10.)).p(px(theme::SPACE_MD));
        let confirm = Self::database_confirm_collection_dialog;
        let (body, confirm) = match dialog.kind {
            CollectionDialogKind::Delete => (
                delete_games_text(body, dialog),
                danger_action_button("Delete", "db-collection-confirm", cx, confirm),
            ),
            CollectionDialogKind::Copy => (
                self.copy_games_options(body, dialog, cx),
                action_button("Copy games", "db-collection-confirm", cx, confirm),
            ),
        };
        let cancel = action_button(
            "Cancel",
            "db-collection-cancel",
            cx,
            Self::database_collection_dialog_cancel,
        );
        let body = body
            .when(!dialog.error.is_empty(), |d| {
                d.child(alert_box(
                    dialog.error.clone(),
                    theme::danger(),
                    Some("alert-triangle"),
                ))
            })
            .child(crate::ui::dialog_buttons().child(cancel).child(confirm));
        Some(dialog_overlay(
            "db-collection-dialog",
            crate::ui::dialog_card(460.).child(body),
        ))
    }

    fn copy_games_options(
        &self,
        body: Div,
        dialog: &CollectionDialog,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut modes = div().flex().items_center().gap(px(6.));
        for (create_new, id, label) in [
            (false, "db-copy-mode-existing", "Existing database"),
            (true, "db-copy-mode-new", "New database"),
        ] {
            let active = dialog.create_new == create_new;
            modes = modes.child(chip_button(id, t(label).to_string(), active).on_click(
                cx.listener(move |view, _, _, cx| {
                    view.database_copy_dialog_mode(create_new, cx);
                }),
            ));
        }
        let body = body
            .child(dialog_title("Copy games").text_color(theme::text_bright()))
            .child(dialog_text(format!(
                "{} {} {}",
                t("Choose where to copy"),
                dialog.ids.len(),
                t("selected games.")
            )))
            .child(modes);
        if dialog.create_new {
            return body
                .child(dimmed_text(t(
                    "Choose a name and location for the new database in the GPUI profile.",
                )))
                .child(new_database_row(dialog, cx));
        }
        let mut destinations = self
            .databases
            .entries
            .iter()
            .filter(|entry| entry.managed && entry.ready().is_some() && entry.path != dialog.file)
            .peekable();
        if destinations.peek().is_none() {
            return body.child(dimmed_text(t(
                "No other databases available. Choose New database to create one.",
            )));
        }
        body.child(destination_list(destinations, dialog, cx))
    }

    fn delete_game_dialog(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let (path, _id, title) = self.databases.delete_game_confirm.as_ref()?;
        let question = format!(
            "{} “{title}”? {}",
            t("Delete exactly 1 game from"),
            t("This cannot be undone.")
        );
        let buttons = crate::ui::dialog_buttons()
            .child(action_button(
                "Cancel",
                "db-cancel-delete-game",
                cx,
                Self::database_cancel_delete_game,
            ))
            .child(danger_action_button(
                "Delete",
                "db-confirm-delete-game",
                cx,
                Self::database_confirm_delete_game,
            ));
        let path = path.display().to_string();
        Some(dialog_overlay(
            "db-delete-game-dialog",
            delete_dialog_card(420., "Delete game", question, path).child(buttons),
        ))
    }
}

fn view_tabs(selected: DbTab, cx: &mut Context<Workspace>) -> Div {
    let mut tabs = div()
        .flex()
        .items_center()
        .gap(px(2.))
        .flex_none()
        .border_b_1()
        .border_color(theme::border());
    for (tab, label, icon_name, id) in [
        (DbTab::Games, "Games", "chess", "db-tab-games"),
        (DbTab::Players, "Players", "user", "db-tab-players"),
        (DbTab::Tournaments, "Events", "flag", "db-tab-tournaments"),
    ] {
        let active = selected == tab;
        let icon_color = if active {
            theme::text_bright()
        } else {
            theme::dimmed()
        };
        tabs = tabs.child(
            view_tab(id, active)
                .aria_label(t(label))
                .child(icon(icon_name, 16., icon_color))
                .child(t(label))
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.focus.focus(window, cx);
                    view.database_select_view_tab(tab, cx);
                })),
        );
    }
    tabs
}

fn view_tab(id: &'static str, active: bool) -> Stateful<Div> {
    let (text, border) = if active {
        (theme::text_bright(), theme::primary())
    } else {
        (theme::text(), theme::border().opacity(0.0))
    };
    div()
        .id(id)
        .debug_selector(move || id.into())
        .role(Role::Tab)
        .aria_selected(active)
        .tab_index(0)
        .focus(|s| s.border_1().border_color(theme::focus_ring()))
        .flex()
        .items_center()
        .gap(px(6.))
        .h(px(38.))
        .px(px(theme::SPACE_MD))
        .cursor_pointer()
        .text_color(text)
        .border_b_2()
        .border_color(border)
        .hover(|s| s.bg(theme::surface_hover()))
}

fn dialog_text(content: String) -> Div {
    div()
        .text_size(px(theme::scaled_font(theme::FONT_SM)))
        .text_color(theme::text())
        .child(content)
}

fn delete_games_text(body: Div, dialog: &CollectionDialog) -> Div {
    body.child(dialog_title("Delete games").text_color(theme::text_bright()))
        .child(dialog_text(format!(
            "{} {} {} “{}”? {}",
            t("Delete exactly"),
            dialog.ids.len(),
            t("games from"),
            dialog.title,
            t("This cannot be undone.")
        )))
        .child(dimmed_text(dialog.file.display().to_string()))
}

fn new_database_row(dialog: &CollectionDialog, cx: &mut Context<Workspace>) -> Div {
    let destination = dialog
        .destination
        .as_ref()
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(action_button(
            "Choose database path…",
            "db-copy-new-path",
            cx,
            Workspace::database_copy_dialog_pick_new,
        ))
        .child(dimmed_text(destination).flex_1().min_w_0().truncate())
}

fn destination_list<'a>(
    entries: impl Iterator<Item = &'a DatabaseEntry>,
    dialog: &CollectionDialog,
    cx: &mut Context<Workspace>,
) -> Stateful<Div> {
    let mut list = div()
        .id("db-copy-destinations")
        .flex()
        .flex_col()
        .gap(px(4.))
        .max_h(px(160.))
        .overflow_y_scroll();
    for entry in entries {
        let active = dialog.destination.as_ref() == Some(&entry.path);
        let path = entry.path.clone();
        let debug_path = path.clone();
        list = list.child(
            chip_button("db-copy-destination", entry.title(), active)
                .debug_selector(move || format!("db-copy-dest-{}", debug_path.display()))
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.database_copy_dialog_destination(path.clone(), cx);
                })),
        );
    }
    list
}
