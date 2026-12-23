//! One database card in the list of the Databases page.

use super::widgets::dimmed_text;
use super::{DatabaseEntry, badge, ellipsis_text, format_bytes, format_number, stat_tile};
use crate::Workspace;
use crate::i18n::text as t;
use crate::theme;
use crate::ui::icon;
use ec_db::DatabaseInfo;
use gpui::{Context, Div, Role, Stateful, div, prelude::*, px};

impl Workspace {
    pub(super) fn database_card(
        &self,
        index: usize,
        entry: &DatabaseEntry,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let selected = self.databases.selected.as_ref() == Some(&entry.path);
        let is_reference = self.databases.reference.as_ref() == Some(&entry.path);
        let ready = entry.ready().is_some();
        let path = entry.path.clone();
        let games = count_label(entry.info.as_ref(), |info| info.game_count);
        let mut top = div()
            .flex()
            .items_start()
            .justify_between()
            .gap(px(6.))
            .child(card_title(entry, selected));
        if ready {
            top = top.child(reference_flag(index, entry, is_reference, cx));
        }
        card_frame(index, entry, selected)
            .aria_label(format!("{}: {games} {}", entry.title(), t("games")))
            .on_click(
                cx.listener(move |view, event: &gpui::ClickEvent, window, cx| {
                    view.focus.focus(window, cx);
                    view.database_select_entry(path.clone(), cx);
                    if event.click_count() >= 2 && ready {
                        view.database_open_view(path.clone(), cx);
                    }
                }),
            )
            .child(top)
            .children(card_badges(entry, is_reference))
            .child(card_stats(entry.info.as_ref(), games))
    }
}

/// A count of a readable database; legacy and broken files show `???`.
fn count_label(info: Option<&DatabaseInfo>, count: impl Fn(&DatabaseInfo) -> i32) -> String {
    info.filter(|info| !info.needs_conversion)
        .map(|info| format_number(count(info)))
        .unwrap_or_else(|| "???".into())
}

fn card_frame(index: usize, entry: &DatabaseEntry, selected: bool) -> Stateful<Div> {
    let path = entry.path.clone();
    let (border, background) = if selected {
        (theme::primary(), theme::primary_light())
    } else {
        (theme::border(), theme::surface())
    };
    div()
        .id(("db-card", index))
        .debug_selector(move || {
            let name = path.file_name().unwrap_or_default();
            format!("db-card-{}", name.to_string_lossy())
        })
        .role(Role::Button)
        .aria_selected(selected)
        .tab_index(0)
        .focus(|s| s.border_1().border_color(theme::focus_ring()))
        .flex()
        .flex_col()
        .gap(px(6.))
        .p(px(10.))
        .w(px(220.))
        .flex_none()
        .rounded(px(theme::RADIUS_MD))
        .border_1()
        .border_color(border)
        .bg(background)
        .cursor_pointer()
        .hover(|s| s.bg(theme::surface_hover()))
}

fn card_title(entry: &DatabaseEntry, selected: bool) -> Div {
    let icon_color = if selected {
        theme::primary_light_text()
    } else {
        theme::text()
    };
    let description_color = if entry.is_error() {
        theme::danger()
    } else {
        theme::dimmed()
    };
    let text = div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .flex_1()
        .min_w_0()
        .child(ellipsis_text(
            entry.title(),
            theme::FONT_SM,
            theme::text_bright(),
        ))
        .child(dimmed_text(entry.description()).text_color(description_color));
    div()
        .flex()
        .items_start()
        .gap(px(8.))
        .flex_1()
        .min_w_0()
        .child(icon("database", 22., icon_color))
        .child(text)
        .when(entry.is_error(), |d| {
            d.child(dimmed_text(t(
                "Check if the file exists and that it is not corrupted.",
            )))
        })
}

fn reference_flag(
    index: usize,
    entry: &DatabaseEntry,
    is_reference: bool,
    cx: &mut Context<Workspace>,
) -> Stateful<Div> {
    let path = entry.path.clone();
    let (toggled, color) = if is_reference {
        (gpui::Toggled::True, theme::warning())
    } else {
        (gpui::Toggled::False, theme::dimmed())
    };
    div()
        .id(("db-ref", index))
        .role(Role::Button)
        .aria_label(t("Reference database"))
        .aria_toggled(toggled)
        .tab_index(0)
        .flex()
        .items_center()
        .justify_center()
        .size(px(24.))
        .rounded(px(theme::RADIUS_SM))
        .cursor_pointer()
        .hover(|s| s.bg(theme::surface_hover()))
        .child(icon("flag", 16., color))
        .on_click(cx.listener(move |view, _, window, cx| {
            cx.stop_propagation();
            view.focus.focus(window, cx);
            let is_reference = view.databases.reference.as_ref() == Some(&path);
            view.database_set_reference((!is_reference).then(|| path.clone()), cx);
        }))
}

fn card_badges(entry: &DatabaseEntry, is_reference: bool) -> Option<Div> {
    let read_only = !entry.managed && !entry.is_error() && !entry.is_legacy();
    if !entry.is_legacy() && !read_only {
        return None;
    }
    let mut badges = div().flex().flex_wrap().content_start().gap(px(4.));
    if entry.is_legacy() {
        badges = badges.child(badge(
            t("Conversion required").to_string(),
            theme::warning(),
        ));
    }
    if is_reference {
        badges = badges.child(badge(t("Reference").to_string(), theme::warning()));
    }
    if read_only {
        badges = badges.child(badge(t("Read-only").to_string(), theme::dimmed()));
    }
    Some(badges)
}

fn card_stats(info: Option<&DatabaseInfo>, games: String) -> Div {
    let storage = info
        .map(|info| format_bytes(info.storage_size))
        .unwrap_or_else(|| "???".into());
    let players = count_label(info, |info| info.player_count);
    div()
        .flex()
        .items_center()
        .gap(px(4.))
        .child(stat_tile("Storage", storage))
        .child(stat_tile("Games", games))
        .child(stat_tile("Players", players))
}
