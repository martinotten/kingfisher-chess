//! Advanced Search dialog: query mode, conditions and a preview of the
//! resulting Scoutfish query.

use super::scoutfish_condition::ShownCondition;
use super::widgets::{dialog_overlay, dialog_title, dimmed_text, subheading, with_selector};
use super::{ScoutfishModalState, ScoutfishMode, icon_mini_button, mini_button};
use crate::Workspace;
use crate::i18n::text as t;
use crate::theme;
use crate::ui::{dialog_card, icon, icon_button, primary_button, segment, segment_group};
use ec_db::scoutfish::{ScoutfishQueryState, build_scoutfish_json, has_duplicate_rules};
use gpui::{Context, Div, MouseButton, Stateful, div, prelude::*, px};

impl Workspace {
    pub(super) fn scoutfish_modal_overlay(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let modal = self.databases.scoutfish.as_ref()?;
        let scroll = div()
            .id("scoutfish-scroll")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(self.scoutfish_content(modal, cx));
        let card = dialog_card(900.)
            .max_h(px(760.))
            .flex()
            .flex_col()
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(dialog_header(cx))
            .child(scroll)
            .child(dialog_footer(modal, cx));
        let overlay = dialog_overlay("scoutfish-modal", card).on_mouse_down(
            MouseButton::Left,
            cx.listener(|view, _, _, cx| view.database_close_scoutfish_modal(cx)),
        );
        Some(overlay)
    }

    fn scoutfish_content(
        &self,
        modal: &ScoutfishModalState,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let mode = modal.state.mode;
        let ordered = mode != ScoutfishMode::Simple;
        let duplicates = has_duplicate_rules(&modal.state);
        let conditions = &modal.state.conditions;
        // Simple mode has a single condition.
        let shown = if ordered { conditions.len() } else { 1 };
        let mut content = div()
            .id("scoutfish-content")
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(theme::SPACE_MD))
            .child(mode_row(mode, cx))
            .child(dimmed_text(t(mode.description())))
            .child(separator())
            .when(duplicates, |d| d.child(duplicates_notice(ordered)));
        for (index, condition) in conditions.iter().take(shown).enumerate() {
            let condition = ShownCondition {
                modal,
                condition,
                index,
                ordered,
                removable: ordered && conditions.len() > 1,
            };
            content = content.child(self.scoutfish_condition_card(&condition, cx));
        }
        content
            .when(ordered, |d| d.child(add_step_button(cx)))
            .child(separator())
            .when(modal.show_json, |d| {
                let (title, json) = query_preview(&modal.state, duplicates);
                d.child(title).child(json)
            })
    }
}

fn separator() -> Div {
    div().h(px(1.)).w_full().bg(theme::border())
}

fn mode_row(selected: ScoutfishMode, cx: &mut Context<Workspace>) -> Div {
    let segments = [
        ScoutfishMode::Simple,
        ScoutfishMode::Sequence,
        ScoutfishMode::Streak,
    ]
    .map(|mode| {
        let id = format!("scoutfish-mode-{}", mode.as_str());
        let segment = segment(id.clone(), t(mode.label()), selected == mode);
        with_selector(segment, id)
            .on_click(cx.listener(move |view, _, _, cx| view.scoutfish_set_mode(mode, cx)))
    });
    let label = div()
        .text_size(px(theme::scaled_font(theme::FONT_SM)))
        .font_weight(theme::WEIGHT_MEDIUM)
        .text_color(theme::text())
        .child(t("Query Mode"));
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .flex_wrap()
        .child(label)
        .child(segment_group(segments))
}

fn duplicates_notice(ordered: bool) -> Div {
    let advice = if ordered {
        t("Per step, remove or change the highlighted duplicates.")
    } else {
        t("In Simple mode, remove or change the highlighted duplicates.")
    };
    let rule = t("Each rule type can appear only once.");
    dimmed_text(format!("{rule} {advice}")).text_color(theme::danger())
}

fn add_step_button(cx: &mut Context<Workspace>) -> Stateful<Div> {
    let label = format!("+ {}", t("Add Step"));
    mini_button(label, "scoutfish-add-step".into(), false, false)
        .on_click(cx.listener(|view, _, _, cx| view.scoutfish_add_condition(cx)))
}

/// Status line and text of the query.
fn query_preview(state: &ScoutfishQueryState, duplicates: bool) -> (Div, Stateful<Div>) {
    let (status, color, text) = match build_scoutfish_json(state) {
        Some(query) => (
            t("Valid"),
            theme::success(),
            serde_json::to_string_pretty(&query).unwrap_or_default(),
        ),
        None if duplicates => (
            t("Duplicates"),
            theme::danger(),
            t("// Resolve duplicate rule types above").to_string(),
        ),
        None => (
            t("Empty"),
            theme::dimmed(),
            t("// Empty query — add rules above").to_string(),
        ),
    };
    let badge = dimmed_text(status)
        .px(px(6.))
        .py(px(1.))
        .rounded(px(theme::RADIUS_SM))
        .bg(color.opacity(0.15))
        .text_color(color);
    let title = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(subheading("Query Preview"))
        .child(badge);
    let json = div()
        .id("scoutfish-json")
        .debug_selector(|| "scoutfish-json".into())
        .p(px(8.))
        .rounded(px(theme::RADIUS_SM))
        .bg(theme::background())
        .border_1()
        .border_color(theme::border())
        .font_family("monospace")
        .text_size(px(theme::scaled_font(11.)))
        .text_color(theme::text())
        .child(text);
    (title, json)
}

fn dialog_header(cx: &mut Context<Workspace>) -> Div {
    let title = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(icon("search", 18., theme::text()))
        .child(dialog_title("Advanced Search").text_color(theme::text_bright()));
    let close = icon_button("scoutfish-close", "x", "Close", false, 26.)
        .debug_selector(|| "scoutfish-close".into())
        .on_click(cx.listener(|view, _, _, cx| view.database_close_scoutfish_modal(cx)));
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .p(px(theme::SPACE_MD))
        .border_b_1()
        .border_color(theme::border())
        .child(title)
        .child(close)
}

fn dialog_footer(modal: &ScoutfishModalState, cx: &mut Context<Workspace>) -> Div {
    let toggle_label = if modal.show_json {
        t("Hide Query")
    } else {
        t("Show Query")
    };
    let clear = icon_mini_button(
        "trash",
        t("Clear All").to_string(),
        "scoutfish-clear-all".into(),
        false,
        false,
        false,
    )
    .on_click(cx.listener(|view, _, _, cx| view.scoutfish_clear_all(cx)));
    let toggle = mini_button(
        toggle_label.into(),
        "scoutfish-toggle-json".into(),
        false,
        false,
    )
    .on_click(cx.listener(|view, _, _, cx| view.scoutfish_toggle_json(cx)));
    let cancel = mini_button(t("Cancel").into(), "scoutfish-cancel".into(), false, false)
        .on_click(cx.listener(|view, _, _, cx| view.database_close_scoutfish_modal(cx)));
    let left = div().flex().items_center().gap(px(6.));
    let right = div().flex().flex_wrap().items_center().gap(px(6.));
    let row = div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .child(left.child(clear).child(toggle))
        .child(right.child(cancel).child(apply_button(modal, cx)));
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .flex_none()
        .p(px(theme::SPACE_MD))
        .border_t_1()
        .border_color(theme::border())
        .child(row)
}

fn apply_button(modal: &ScoutfishModalState, cx: &mut Context<Workspace>) -> Stateful<Div> {
    let button = primary_button("scoutfish-apply", "Apply Search", "Apply Search")
        .debug_selector(|| "scoutfish-apply".into())
        .h(px(30.))
        .px(px(10.));
    if build_scoutfish_json(&modal.state).is_none() {
        return button.opacity(0.5);
    }
    button.on_click(cx.listener(|view, _, _, cx| view.scoutfish_apply(cx)))
}
