//! Shared containers and status badges of the analysis line area.

use gpui::{Div, Role, SharedString, Stateful, div, prelude::*, px};
use kingfisher_app::analyse_position::EngineAnalysis;

use crate::apply_theme::Theme;
use crate::translate_text::{Language, tr, tr_args};

pub(super) const LINE_GAP: f32 = 4.0;

pub(super) fn line_area(engine: &EngineAnalysis, cx: &gpui::App) -> Stateful<Div> {
    let language = Language::current(cx);
    let name = engine.id.as_str().to_owned();
    let area_id = format!("analysis-lines-{}", engine.id.as_str());
    let aria = tr_args!(language, "analysis.lines.label", "engine" => name);
    div()
        .id(area_id.clone())
        .debug_selector(move || area_id)
        .role(Role::List)
        .aria_label(aria)
        .flex()
        .flex_col()
        .gap(px(LINE_GAP))
        .w_full()
        .min_w_0()
        .overflow_hidden()
}

pub(super) fn no_legal_badge(
    engine: &EngineAnalysis,
    language: Language,
    theme: Theme,
) -> Stateful<Div> {
    let message = tr!(language, "analysis.no_legal_moves");
    div()
        .id(SharedString::from(format!(
            "analysis-no-legal-moves-{}",
            engine.id.as_str()
        )))
        .role(Role::Status)
        .aria_label(message)
        .text_size(px(theme.text.sm))
        .text_color(theme.palette.muted_text)
        .child(message)
}
