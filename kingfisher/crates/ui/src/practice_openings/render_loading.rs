//! Loading screen while another repertoire colour is opened.

use gpui::{Context, Div, Role, Stateful, div, prelude::*, px};
use kingfisher_app::practice_openings::Color;

use super::PracticeOpeningsView;
use crate::apply_theme::Theme;
use crate::translate_text::{Language, tr, tr_args};

impl PracticeOpeningsView {
    pub(super) fn render_loading(&self, color: Color, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let side = match color {
            Color::White => tr!(language, "practice.color.white"),
            Color::Black => tr!(language, "practice.color.black"),
        };
        let text = tr_args!(language, "practice.loading", "color" => side);
        div()
            .id("practice-loading")
            .debug_selector(|| "practice-loading".to_owned())
            .role(Role::Status)
            .aria_label(text.clone())
            .flex()
            .flex_1()
            .items_center()
            .justify_center()
            .p(px(theme.spacing.lg))
            .child(
                div()
                    .text_color(theme.palette.muted_text)
                    .text_size(px(theme.text.sm))
                    .child(text),
            )
    }
}
