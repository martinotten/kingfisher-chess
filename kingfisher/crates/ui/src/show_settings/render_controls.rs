//! Drawing the control of one setting.

use gpui::{Context, Div, Role, SharedString, Stateful, div, prelude::*, px};

use super::{SettingChange, ShowSettingsView};
use crate::apply_theme::{Button, ButtonKind, Checkbox, Icon, Theme};
use crate::describe_settings::{Action, Choice, Control, Row};
use crate::translate_text::{Language, tr_args};

/// Room for the controls, so that all rows end at the same edge.
const CONTROL_WIDTH: f32 = 440.0;

pub(super) fn render_control(
    row: &Row<SettingChange>,
    theme: Theme,
    cx: &mut Context<ShowSettingsView>,
) -> Div {
    let area = div()
        .flex()
        .flex_wrap()
        .flex_none()
        .items_center()
        .justify_end()
        .gap(px(theme.spacing.sm))
        .max_w(px(theme.grow(CONTROL_WIDTH)));
    match &row.control {
        Control::Choices(choices) => area.children(
            choices
                .iter()
                .map(|choice| render_choice(&row.id, choice, cx)),
        ),
        Control::Toggle { on, change } => area.child(render_toggle(row, *on, *change, cx)),
        Control::Stepper {
            value,
            decrease,
            increase,
        } => area
            .child(render_step(row, Step::Decrease, *decrease, cx))
            .child(
                render_value(row, value)
                    .min_w(px(theme.grow(52.0)))
                    .text_center(),
            )
            .child(render_step(row, Step::Increase, *increase, cx)),
        Control::Buttons { value, buttons } => area
            .when(!value.is_empty(), |area| {
                area.child(
                    render_value(row, value)
                        .max_w(px(theme.grow(CONTROL_WIDTH)))
                        .truncate(),
                )
            })
            .children(buttons.iter().map(|button| render_button(row, *button, cx))),
        Control::Text(text) => area.child(render_value(row, text)),
    }
}

fn render_button(
    row: &Row<SettingChange>,
    action: Action<SettingChange>,
    cx: &mut Context<ShowSettingsView>,
) -> Stateful<Div> {
    let id = format!("settings-{}-{}", row.id, action.id);
    Button::new(id, action.label, ButtonKind::Secondary)
        .on_click(cx.listener(move |view, _, _, cx| view.change(action.change, cx)))
        .render(cx)
        .aria_description(row.title)
}

fn render_choice(
    row: &str,
    choice: &Choice<SettingChange>,
    cx: &mut Context<ShowSettingsView>,
) -> Stateful<Div> {
    let change = choice.change;
    let kind = if choice.selected {
        ButtonKind::Chosen
    } else {
        ButtonKind::Secondary
    };
    Button::new(format!("settings-{row}-{}", choice.id), choice.label, kind)
        .on_click(cx.listener(move |view, _, _, cx| view.change(change, cx)))
        .render(cx)
        .aria_selected(choice.selected)
}

fn render_toggle(
    row: &Row<SettingChange>,
    on: bool,
    change: SettingChange,
    cx: &mut Context<ShowSettingsView>,
) -> Stateful<Div> {
    let weak = cx.weak_entity();
    Checkbox::new(format!("settings-{}", row.id), "", on)
        .aria_label(row.title)
        .on_toggle(move |_, _, cx| drop(weak.update(cx, |view, cx| view.change(change, cx))))
        .render(cx)
}

#[derive(Clone, Copy)]
enum Step {
    Decrease,
    Increase,
}

fn render_step(
    row: &Row<SettingChange>,
    step: Step,
    change: Option<SettingChange>,
    cx: &mut Context<ShowSettingsView>,
) -> Stateful<Div> {
    let language = Language::current(cx);
    let (slug, icon, label) = match step {
        Step::Decrease => (
            "decrease",
            Icon::Less,
            tr_args!(language, "common.decrease", "name" => row.title),
        ),
        Step::Increase => (
            "increase",
            Icon::More,
            tr_args!(language, "common.increase", "name" => row.title),
        ),
    };
    let button = Button::icon(format!("settings-{}-{slug}", row.id), icon, label);
    match change {
        Some(change) => button.on_click(cx.listener(move |view, _, _, cx| view.change(change, cx))),
        None => button.disabled(true),
    }
    .render(cx)
}

fn render_value(row: &Row<SettingChange>, value: &str) -> Stateful<Div> {
    let id = format!("settings-{}-value", row.id);
    div()
        .id(SharedString::from(id.clone()))
        .debug_selector(move || id)
        .role(Role::Label)
        .aria_label(value.to_owned())
        .child(value.to_owned())
}
