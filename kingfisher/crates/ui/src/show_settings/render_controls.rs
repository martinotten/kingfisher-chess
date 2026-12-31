//! Controls rendered for one Settings row.

use gpui::{Context, Div, div, prelude::*, px};

use super::{SettingsEvent, ShowSettingsView};
use crate::apply_theme::{Button, ButtonKind, Checkbox, Theme};
use crate::describe_settings::{Choice, Control};
use crate::translate_text::{Language, tr_args};

pub(super) fn render_control(
    cx: &mut Context<ShowSettingsView>,
    row_id: &str,
    title: &str,
    control: Control,
    theme: Theme,
) -> Div {
    match control {
        Control::Choices {
            options,
            selected,
            action,
        } => render_choices(cx, row_id, options, selected.as_deref(), action, theme),
        Control::Toggle { checked, action } => render_toggle(cx, row_id, title, checked, action),
        Control::Stepper {
            value,
            decrease,
            increase,
        } => render_stepper(cx, row_id, title, &value, decrease, increase, theme),
        Control::Button { label, action } => render_button(cx, row_id, label, action),
        Control::Text { text } => render_text(row_id, text, theme),
        Control::TextButton {
            text,
            label,
            action,
        } => render_text_button(cx, row_id, text, label, action, theme),
    }
}

fn render_button(
    cx: &mut Context<ShowSettingsView>,
    row_id: &str,
    label: String,
    action: &'static str,
) -> Div {
    let button = Button::new(
        format!("settings-{row_id}"),
        label,
        ButtonKind::Secondary,
    )
    .on_click(cx.listener(move |view, _, _, cx| {
        view.emit(SettingsEvent::action(action), cx);
    }))
    .render(cx);
    div().flex_none().child(button)
}

fn render_choices(
    cx: &mut Context<ShowSettingsView>,
    row_id: &str,
    options: Vec<Choice>,
    selected: Option<&str>,
    action: &'static str,
    theme: Theme,
) -> Div {
    let mut group = div()
        .flex()
        .flex_wrap()
        .justify_end()
        .gap(px(theme.spacing.xs))
        .max_w(px(360.0));
    for option in options {
        let chosen = selected == Some(option.value.as_str());
        let kind = if chosen {
            ButtonKind::Primary
        } else {
            ButtonKind::Secondary
        };
        let id = format!("settings-{row_id}-{}", option.value);
        let value = option.value.clone();
        let button = Button::new(id, option.label, kind)
            .on_click(cx.listener(move |view, _, _, cx| {
                view.emit(SettingsEvent::value(action, value.clone()), cx);
            }))
            .render(cx);
        group = group.child(button);
    }
    group
}

fn render_toggle(
    cx: &mut Context<ShowSettingsView>,
    row_id: &str,
    title: &str,
    checked: bool,
    action: &'static str,
) -> Div {
    let weak = cx.weak_entity();
    let checkbox = Checkbox::new(format!("settings-{row_id}"), "", checked)
        .aria_label(title.to_owned())
        .on_toggle(move |_, _, cx| {
            drop(weak.update(cx, |view, cx| {
                view.emit(SettingsEvent::action(action), cx);
            }));
        })
        .render(cx);
    div().flex_none().child(checkbox)
}

fn render_stepper(
    cx: &mut Context<ShowSettingsView>,
    row_id: &str,
    title: &str,
    value: &str,
    decrease: &'static str,
    increase: &'static str,
    theme: Theme,
) -> Div {
    let language = Language::current(cx);
    let dec_label = tr_args!(language, "settings.decrease", "name" => title.to_owned());
    let inc_label = tr_args!(language, "settings.increase", "name" => title.to_owned());
    let dec = Button::icon(format!("settings-{row_id}-decrease"), "−", dec_label)
        .on_click(cx.listener(move |view, _, _, cx| {
            view.emit(SettingsEvent::action(decrease), cx);
        }))
        .render(cx);
    let inc = Button::icon(format!("settings-{row_id}-increase"), "+", inc_label)
        .on_click(cx.listener(move |view, _, _, cx| {
            view.emit(SettingsEvent::action(increase), cx);
        }))
        .render(cx);
    let selector = format!("settings-{row_id}-value");
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(theme.spacing.xs))
        .child(dec)
        .child(
            div()
                .id(selector.clone())
                .debug_selector(move || selector)
                .min_w(px(52.0))
                .text_center()
                .text_size(px(theme.text.sm))
                .child(value.to_owned()),
        )
        .child(inc)
}

fn render_text(row_id: &str, text: String, theme: Theme) -> Div {
    let selector = format!("settings-{row_id}");
    div().flex_none().max_w(px(360.0)).child(
        div()
            .id(selector.clone())
            .debug_selector(move || selector)
            .truncate()
            .text_size(px(theme.text.sm))
            .text_color(theme.palette.muted_text)
            .child(text),
    )
}

fn render_text_button(
    cx: &mut Context<ShowSettingsView>,
    row_id: &str,
    text: String,
    label: String,
    action: &'static str,
    theme: Theme,
) -> Div {
    let button = Button::new(
        format!("settings-{row_id}-action"),
        label,
        ButtonKind::Secondary,
    )
    .on_click(cx.listener(move |view, _, _, cx| {
        view.emit(SettingsEvent::action(action), cx);
    }))
    .render(cx);
    let selector = format!("settings-{row_id}");
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(theme.spacing.sm))
        .max_w(px(390.0))
        .min_w_0()
        .child(
            div()
                .id(selector.clone())
                .debug_selector(move || selector)
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.muted_text)
                .child(text),
        )
        .child(button)
}
