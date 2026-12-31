//! One row per option: its name and default on the left, its control on the right.

use gpui::{Context, Stateful, Styled, div, prelude::*, px};
use kingfisher_app::run_engine::EngineOption;

use super::super::InstallEngineView;
use super::super::view_state::EnginePaint;
use super::draw_widgets::{OptionCtx, default_text, option_label, reset_button, slug};
use super::render_control;

/// With less room than this beside it, a control moves below the name.
const NARROWEST_NAME: f32 = 160.0;

/// What the option is and where it starts. A switch and a button carry their own name.
fn option_head(
    view: &InstallEngineView,
    ctx: OptionCtx<'_>,
    cx: &mut Context<InstallEngineView>,
) -> gpui::Div {
    let theme = ctx.paint.theme;
    let control = names_itself(ctx.option).then(|| render_control(view, ctx, cx));
    let name = div()
        .text_size(px(theme.text.md))
        .child(option_label(ctx.paint.language, ctx.option.name()));
    let head = div().flex().flex_col().flex_1().min_w(px(NARROWEST_NAME));
    let head = match control {
        Some(control) => head.items_start().child(control),
        None => head.child(name),
    };
    head.children(default_text(ctx).map(|text| {
        div()
            .text_size(px(theme.text.xs))
            .text_color(theme.palette.muted_text)
            .child(text)
    }))
}

fn names_itself(option: &EngineOption) -> bool {
    matches!(
        option,
        EngineOption::Check { .. } | EngineOption::Button { .. }
    )
}

/// The name on the left, the control on the right. Undoing a change appears between
/// them, so that the control stays where it is.
pub(super) fn render_option(
    view: &InstallEngineView,
    ctx: OptionCtx<'_>,
    cx: &mut Context<InstallEngineView>,
) -> Stateful<gpui::Div> {
    let theme = ctx.paint.theme;
    let control = (!names_itself(ctx.option)).then(|| render_control(view, ctx, cx));
    div()
        .id(format!("engine-option-{}", slug(ctx.option.name())))
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(theme.spacing.sm))
        .w_full()
        .min_w_0()
        .min_h(px(48.0))
        .py(px(theme.spacing.xs))
        .child(option_head(view, ctx, cx))
        .children(reset_button(ctx, cx))
        .children(control)
}

/// One surface for a group of options, with a line between them.
pub(super) fn option_group(paint: EnginePaint, options: Vec<Stateful<gpui::Div>>) -> gpui::Div {
    let theme = paint.theme;
    div()
        .flex()
        .flex_col()
        .w_full()
        .min_w_0()
        .px(px(theme.spacing.md))
        .rounded(px(theme.radius.md))
        .border_1()
        .border_color(theme.palette.border)
        .bg(theme.palette.panel)
        .children(options.into_iter().enumerate().map(|(index, option)| {
            option
                .when(index > 0, Styled::border_t_1)
                .border_color(theme.palette.border)
        }))
}
