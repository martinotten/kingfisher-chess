//! Shared option labels, reset controls and check/spin widgets.

use gpui::{Context, Stateful, div, prelude::*, px};
use kingfisher_app::install_engine::InstalledEngine;
use kingfisher_app::run_engine::{EngineOption, OptionValue};

use super::super::view_state::EnginePaint;
use super::super::{InstallEngineEvent, InstallEngineView};
use crate::apply_theme::{Button, ButtonKind, Checkbox, Icon};
use crate::translate_text::{Language, tr, tr_args};

/// Room for the memory of the largest computers.
const NUMBER_WIDTH: f32 = 112.0;

#[derive(Clone, Copy)]
pub(super) struct OptionCtx<'a> {
    pub(super) engine: &'a InstalledEngine,
    pub(super) option: &'a EngineOption,
    pub(super) paint: EnginePaint,
}

pub(super) fn slug(name: &str) -> String {
    let mut text = String::new();
    for character in name.chars() {
        if character.is_ascii_alphanumeric() {
            text.push(character.to_ascii_lowercase());
        } else if !text.ends_with('-') {
            text.push('-');
        }
    }
    text.trim_matches('-').to_owned()
}

pub(in crate::install_engine) fn option_label(language: Language, name: &str) -> String {
    match name.to_ascii_lowercase().as_str() {
        "multipv" => tr!(language, "engines.option.lines").to_owned(),
        _ => name.to_owned(),
    }
}

fn value_text(language: Language, value: &OptionValue) -> String {
    match value {
        OptionValue::Check { value: true, .. } => tr!(language, "engines.value.true").to_owned(),
        OptionValue::Check { value: false, .. } => tr!(language, "engines.value.false").to_owned(),
        OptionValue::Spin { value, .. } => value.to_string(),
        OptionValue::Combo { value, .. } | OptionValue::String { value, .. } => value.clone(),
        OptionValue::Button { .. } => String::new(),
    }
}

pub(super) fn current(engine: &InstalledEngine, option: &EngineOption) -> Option<OptionValue> {
    engine.current_value(option)
}

/// The default and, for a number, the limits.
pub(super) fn default_text(ctx: OptionCtx<'_>) -> Option<String> {
    let language = ctx.paint.language;
    let value = value_text(language, &ctx.option.default_value()?);
    let value = if value.is_empty() {
        tr!(language, "engines.option.empty").to_owned()
    } else {
        value
    };
    Some(match ctx.option {
        EngineOption::Spin { min, max, .. } => tr_args!(
            language,
            "engines.option.limits",
            "min" => min.to_string(),
            "max" => max.to_string(),
            "value" => value
        ),
        _ => tr_args!(language, "engines.option.default", "value" => value),
    })
}

pub(super) fn reset_button(
    ctx: OptionCtx<'_>,
    cx: &mut Context<InstallEngineView>,
) -> Option<Stateful<gpui::Div>> {
    if !ctx.engine.is_modified(ctx.option) {
        return None;
    }
    let name = ctx.option.name().to_owned();
    let debug_id = format!("engine-option-reset-{}", slug(&name));
    let label = tr_args!(
        ctx.paint.language,
        "engines.option.reset_for",
        "name" => option_label(ctx.paint.language, &name)
    );
    let id = ctx.engine.id().clone();
    let button = Button::new(
        debug_id,
        tr!(ctx.paint.language, "engines.option.reset"),
        ButtonKind::Quiet,
    )
    .on_click(cx.listener(move |view, _, _, cx| {
        view.emit(
            InstallEngineEvent::ResetOption {
                id: id.clone(),
                name: name.clone(),
            },
            cx,
        );
    }))
    .render(cx)
    .aria_label(label);
    Some(button)
}

pub(super) fn render_check(
    ctx: OptionCtx<'_>,
    cx: &mut Context<InstallEngineView>,
) -> Stateful<gpui::Div> {
    let checked = match current(ctx.engine, ctx.option) {
        Some(OptionValue::Check { value, .. }) => value,
        _ => match ctx.option {
            EngineOption::Check { default, .. } => *default,
            _ => false,
        },
    };
    let name = ctx.option.name();
    let weak = cx.weak_entity();
    let engine_id = ctx.engine.id().clone();
    let option_name = name.to_owned();
    let label = option_label(ctx.paint.language, name);
    Checkbox::new(
        format!("engine-option-check-{}", slug(name)),
        label,
        checked,
    )
    .on_toggle(move |next, _, app| {
        let id = engine_id.clone();
        let value = OptionValue::Check {
            name: option_name.clone(),
            value: next,
        };
        drop(weak.update(app, |view, cx| {
            view.emit(InstallEngineEvent::SetOption { id, value }, cx);
        }));
    })
    .render(cx)
}

fn spin_value(ctx: OptionCtx<'_>) -> (i64, i64, i64) {
    let EngineOption::Spin {
        default, min, max, ..
    } = ctx.option
    else {
        return (0, 0, 0);
    };
    let value = match current(ctx.engine, ctx.option) {
        Some(OptionValue::Spin { value, .. }) => value,
        _ => *default,
    };
    (value, *min, *max)
}

fn spin_button(
    ctx: OptionCtx<'_>,
    step: i64,
    cx: &mut Context<InstallEngineView>,
) -> Stateful<gpui::Div> {
    let (value, min, max) = spin_value(ctx);
    let name = ctx.option.name().to_owned();
    let language = ctx.paint.language;
    let shown = option_label(language, &name);
    let (direction, icon, label, disabled) = if step < 0 {
        let label = tr_args!(language, "common.decrease", "name" => shown);
        ("dec", Icon::Less, label, value <= min)
    } else {
        let label = tr_args!(language, "common.increase", "name" => shown);
        ("inc", Icon::More, label, value >= max)
    };
    let id = format!("engine-option-spin-{direction}-{}", slug(&name));
    Button::icon(id, icon, label)
        .disabled(disabled)
        .on_click(cx.listener(move |view, _, _, cx| view.step_number(&name, step, cx)))
        .render(cx)
}

pub(super) fn render_spin(
    view: &InstallEngineView,
    ctx: OptionCtx<'_>,
    cx: &mut Context<InstallEngineView>,
) -> gpui::Div {
    let theme = ctx.paint.theme;
    let name = ctx.option.name();
    let debug_id = format!("engine-option-spin-value-{}", slug(name));
    let input = view.number_field(name).map(|field| field.input.clone());
    div()
        .flex()
        .items_center()
        .gap(px(theme.spacing.xs))
        .child(spin_button(ctx, -1, cx))
        .child(
            div()
                .debug_selector(move || debug_id)
                .w(px(theme.grow(NUMBER_WIDTH)))
                .on_key_down(cx.listener(InstallEngineView::handle_number_key))
                .children(input),
        )
        .child(spin_button(ctx, 1, cx))
}
