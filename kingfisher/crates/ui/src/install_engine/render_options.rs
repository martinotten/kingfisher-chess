//! UCI option widgets with defaults, reset controls and special Lines/Hash/Threads rows.

use gpui::{Context, Stateful, div, prelude::*, px};
use kingfisher_app::install_engine::InstalledEngine;
use kingfisher_app::run_engine::{EngineOption, OptionValue};

mod draw_widgets;

use super::view_state::EnginePaint;
use super::{EngineRow, InstallEngineEvent, InstallEngineView};
use crate::apply_theme::{Button, ButtonKind};
use crate::translate_text::{tr, tr_args};
pub(super) use draw_widgets::option_label;
use draw_widgets::{OptionCtx, default_text, render_check, render_spin, reset_button, slug};

const FEATURED: [&str; 3] = ["MultiPV", "Hash", "Threads"];

fn context<'a>(
    engine: &'a InstalledEngine,
    option: &'a EngineOption,
    paint: EnginePaint,
) -> OptionCtx<'a> {
    OptionCtx {
        engine,
        option,
        paint,
    }
}

fn combo_choice(
    ctx: OptionCtx<'_>,
    choice: &str,
    active: bool,
    cx: &mut Context<InstallEngineView>,
) -> Stateful<gpui::Div> {
    let name = ctx.option.name();
    let id = format!("engine-option-combo-{}-{}", slug(name), slug(choice));
    let label = tr_args!(
        ctx.paint.language,
        "engines.option.choice",
        "name" => option_label(ctx.paint.language, name),
        "value" => choice.to_owned()
    );
    let engine_id = ctx.engine.id().clone();
    let option_name = name.to_owned();
    let value = choice.to_owned();
    Button::new(
        id,
        choice.to_owned(),
        if active {
            ButtonKind::Primary
        } else {
            ButtonKind::Secondary
        },
    )
    .on_click(cx.listener(move |view, _, _, cx| {
        view.emit(
            InstallEngineEvent::SetOption {
                id: engine_id.clone(),
                value: OptionValue::Combo {
                    name: option_name.clone(),
                    value: value.clone(),
                },
            },
            cx,
        );
    }))
    .render(cx)
    .aria_label(label)
}

fn render_combo(ctx: OptionCtx<'_>, cx: &mut Context<InstallEngineView>) -> Stateful<gpui::Div> {
    let EngineOption::Combo {
        default, choices, ..
    } = ctx.option
    else {
        return div().id("engine-option-combo-missing");
    };
    let current = match ctx.engine.current_value(ctx.option) {
        Some(OptionValue::Combo { value, .. }) => value,
        _ => default.clone(),
    };
    let name = ctx.option.name();
    let mut row = div()
        .id(format!("engine-option-combo-{}", slug(name)))
        .role(gpui::Role::Group)
        .aria_label(option_label(ctx.paint.language, name))
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(ctx.paint.theme.spacing.xs));
    for choice in choices {
        row = row.child(combo_choice(ctx, choice, choice == &current, cx));
    }
    row.child(reset_button(ctx, cx))
}

fn render_string(ctx: OptionCtx<'_>, cx: &mut Context<InstallEngineView>) -> Stateful<gpui::Div> {
    let EngineOption::String { default, .. } = ctx.option else {
        return div().id("engine-option-string-missing");
    };
    let value = match ctx.engine.current_value(ctx.option) {
        Some(OptionValue::String { value, .. }) => value,
        _ => default.clone(),
    };
    let name = ctx.option.name();
    let slugged = slug(name);
    let engine_id = ctx.engine.id().clone();
    let name_for_click = name.to_owned();
    let current = value.clone();
    let edit = Button::new(
        format!("engine-option-edit-{slugged}"),
        tr!(ctx.paint.language, "engines.option.edit"),
        ButtonKind::Secondary,
    )
    .on_click(cx.listener(move |view, _, window, cx| {
        view.open_edit_string(
            super::StringEdit {
                id: engine_id.clone(),
                name: name_for_click.clone(),
                current: current.clone(),
            },
            window,
            cx,
        );
    }))
    .render(cx);
    let shown = if value.is_empty() {
        tr!(ctx.paint.language, "engines.option.empty").to_owned()
    } else {
        value
    };
    div()
        .id(format!("engine-option-string-{slugged}"))
        .flex()
        .items_center()
        .gap(px(ctx.paint.theme.spacing.xs))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(ctx.paint.theme.text.sm))
                .child(shown),
        )
        .child(edit)
        .child(reset_button(ctx, cx))
}

fn render_button_option(
    ctx: OptionCtx<'_>,
    cx: &mut Context<InstallEngineView>,
) -> Stateful<gpui::Div> {
    let name = ctx.option.name().to_owned();
    let engine_id = ctx.engine.id().clone();
    let option_name = name.clone();
    Button::new(
        format!("engine-button-{}", slug(&name)),
        option_label(ctx.paint.language, &name),
        ButtonKind::Secondary,
    )
    .on_click(cx.listener(move |view, _, _, cx| {
        view.emit(
            InstallEngineEvent::PressButton {
                id: engine_id.clone(),
                name: option_name.clone(),
            },
            cx,
        );
    }))
    .render(cx)
}

fn render_control(
    view: &InstallEngineView,
    ctx: OptionCtx<'_>,
    cx: &mut Context<InstallEngineView>,
) -> gpui::AnyElement {
    match ctx.option {
        EngineOption::Check { .. } => render_check(ctx, cx).into_any_element(),
        EngineOption::Spin { .. } => render_spin(view, ctx, cx).into_any_element(),
        EngineOption::Combo { .. } => render_combo(ctx, cx).into_any_element(),
        EngineOption::String { .. } => render_string(ctx, cx).into_any_element(),
        EngineOption::Button { .. } => render_button_option(ctx, cx).into_any_element(),
    }
}

fn option_head(ctx: OptionCtx<'_>) -> gpui::Div {
    let theme = ctx.paint.theme;
    div()
        .flex()
        .items_center()
        .gap(px(theme.spacing.sm))
        .child(
            div()
                .text_size(px(theme.text.sm))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(option_label(ctx.paint.language, ctx.option.name())),
        )
        .child(
            div()
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.muted_text)
                .child(default_text(ctx)),
        )
}

fn render_option(
    view: &InstallEngineView,
    ctx: OptionCtx<'_>,
    cx: &mut Context<InstallEngineView>,
) -> Stateful<gpui::Div> {
    let theme = ctx.paint.theme;
    let slugged = slug(ctx.option.name());
    let control = render_control(view, ctx, cx);
    let mut row = div()
        .id(format!("engine-option-{slugged}"))
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w_full()
        .min_w_0()
        .p(px(theme.spacing.sm))
        .rounded(px(theme.radius.sm))
        .border_1()
        .border_color(theme.palette.border)
        .bg(theme.palette.panel);
    if !matches!(ctx.option, EngineOption::Check { .. }) {
        row = row.child(option_head(ctx));
    }
    row.child(control)
}

fn is_featured(name: &str) -> bool {
    FEATURED
        .iter()
        .any(|candidate| candidate.eq_ignore_ascii_case(name))
}

fn section_frame(paint: EnginePaint) -> Stateful<gpui::Div> {
    let theme = paint.theme;
    div()
        .id("engine-options")
        .debug_selector(|| "engine-options".to_owned())
        .flex()
        .flex_col()
        .gap(px(theme.spacing.sm))
        .w_full()
        .min_w_0()
}

fn heading(paint: EnginePaint, text: &str) -> gpui::Div {
    div()
        .text_size(px(paint.theme.text.sm))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(text.to_owned())
}

impl InstallEngineView {
    fn featured_options(
        &self,
        engine: &InstalledEngine,
        paint: EnginePaint,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<gpui::Div>> {
        let options: Vec<&EngineOption> = FEATURED
            .iter()
            .filter_map(|name| {
                engine
                    .options()
                    .iter()
                    .find(|option| option.name().eq_ignore_ascii_case(name))
            })
            .collect();
        if options.is_empty() {
            return None;
        }
        let mut section = div()
            .id("engine-lines-hash-threads")
            .debug_selector(|| "engine-lines-hash-threads".to_owned())
            .flex()
            .flex_col()
            .gap(px(paint.theme.spacing.xs))
            .child(heading(
                paint,
                tr!(paint.language, "engines.option.featured"),
            ));
        for option in options {
            section = section.child(render_option(self, context(engine, option, paint), cx));
        }
        Some(section)
    }

    fn other_options(
        &self,
        engine: &InstalledEngine,
        paint: EnginePaint,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let options: Vec<&EngineOption> = engine
            .options()
            .iter()
            .filter(|option| !is_featured(option.name()))
            .collect();
        if options.is_empty() {
            return div()
                .id("engine-options-empty")
                .debug_selector(|| "engine-options-empty".to_owned())
                .text_size(px(paint.theme.text.sm))
                .text_color(paint.theme.palette.muted_text)
                .child(tr!(paint.language, "engines.options.empty"));
        }
        let mut section = div()
            .id("engine-other-options")
            .flex()
            .flex_col()
            .gap(px(paint.theme.spacing.xs))
            .child(heading(paint, tr!(paint.language, "engines.options.title")));
        for option in options {
            section = section.child(render_option(self, context(engine, option, paint), cx));
        }
        section
    }

    fn reset_all_button(
        &self,
        engine: &InstalledEngine,
        paint: EnginePaint,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let has_reset = engine
            .options()
            .iter()
            .any(|option| engine.is_modified(option));
        Button::new(
            "engine-reset",
            tr!(paint.language, "engines.options.reset_all"),
            ButtonKind::Secondary,
        )
        .disabled(!has_reset)
        .on_click(cx.listener(move |view, _, _, cx| {
            if let Some(id) = view.selected.clone() {
                view.emit(InstallEngineEvent::ResetOptions(id), cx);
            }
        }))
        .render(cx)
    }

    pub(super) fn render_options(
        &self,
        row: &EngineRow,
        paint: EnginePaint,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let engine = &row.engine;
        let mut section = section_frame(paint);
        if let Some(featured) = self.featured_options(engine, paint, cx) {
            section = section.child(featured);
        }
        section = section.child(self.other_options(engine, paint, cx));
        if engine.options().is_empty() {
            return section;
        }
        section.child(
            div()
                .flex()
                .justify_end()
                .w_full()
                .child(self.reset_all_button(engine, paint, cx)),
        )
    }
}
