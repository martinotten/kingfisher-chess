//! Independent clock widgets so ticks do not redraw the board or notation.

use gpui::{Context, Role, SharedString, Stateful, div, prelude::*, px};
use kingfisher_app::play_engine::ClockFace;
use shakmaty::Color;

use super::translate_errors::colour_name;
use crate::apply_theme::Theme;
use crate::translate_text::{Language, tr, tr_args};

/// The clock widget of one side, updated separately from the rest of the game.
pub(super) struct PlayClockView {
    color: Color,
    face: Option<ClockFace>,
}

impl PlayClockView {
    /// Creates a clock widget for `color` showing `face`.
    pub(super) fn new(color: Color, face: Option<ClockFace>, _cx: &mut Context<Self>) -> Self {
        Self { color, face }
    }

    /// Replaces the shown face and redraws only this widget when it changed.
    pub(super) fn set_face(&mut self, face: Option<ClockFace>, cx: &mut Context<Self>) {
        if self.face == face {
            return;
        }
        self.face = face;
        cx.notify();
    }

    /// Current face for tests.
    #[cfg(test)]
    pub(super) fn face(&self) -> Option<&ClockFace> {
        self.face.as_ref()
    }
}

impl gpui::Render for PlayClockView {
    fn render(
        &mut self,
        _window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) -> impl gpui::IntoElement {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        clock_widget(self.color, self.face.as_ref(), theme, language)
    }
}

fn clock_widget(
    color: Color,
    face: Option<&ClockFace>,
    theme: Theme,
    language: Language,
) -> Stateful<gpui::Div> {
    let Some(face) = face else {
        return no_clock_widget(color, theme, language);
    };
    timed_clock_widget(color, face, theme, language)
}

fn clock_aria(language: Language, color: Color, face: &ClockFace) -> String {
    let side = colour_name(language, color);
    let time = face.text.clone();
    if face.low {
        let low = tr!(language, "play.clock.low");
        tr_args!(
            language,
            "play.clock.aria_low",
            "side" => side,
            "time" => time,
            "low" => low
        )
    } else {
        tr_args!(language, "play.clock.aria", "side" => side, "time" => time)
    }
}

fn timed_clock_widget(
    color: Color,
    face: &ClockFace,
    theme: Theme,
    language: Language,
) -> Stateful<gpui::Div> {
    let slug = color_slug(color);
    let debug_id = format!("play-clock-{slug}");
    let border = if face.active {
        theme.palette.accent
    } else {
        theme.palette.border
    };
    let text_color = if face.low {
        theme.palette.danger
    } else {
        theme.palette.text
    };
    let widget = div()
        .id(SharedString::from(debug_id.clone()))
        .debug_selector(move || debug_id)
        .role(Role::Status)
        .aria_label(clock_aria(language, color, face))
        .flex()
        .flex_col()
        .items_end()
        .gap(px(1.0))
        .min_w(px(92.0))
        .px(px(theme.spacing.sm))
        .py(px(theme.spacing.xs))
        .rounded(px(theme.radius.sm))
        .border_1()
        .border_color(border)
        .bg(if face.active {
            theme.palette.panel_hover
        } else {
            theme.palette.panel
        })
        .child(
            div()
                .text_size(px(theme.text.md))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(text_color)
                .child(face.text.clone()),
        );
    if face.low {
        return widget.child(
            div()
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.danger)
                .child(tr!(language, "play.clock.low")),
        );
    }
    widget
}

fn no_clock_widget(color: Color, theme: Theme, language: Language) -> Stateful<gpui::Div> {
    let debug_id = format!("play-clock-none-{}", color_slug(color));
    let label = tr!(language, "play.clock.none");
    div()
        .id(SharedString::from(debug_id.clone()))
        .debug_selector(move || debug_id)
        .role(Role::Status)
        .aria_label(label)
        .text_size(px(theme.text.xs))
        .text_color(theme.palette.muted_text)
        .child(label)
}

fn color_slug(color: Color) -> &'static str {
    match color {
        Color::White => "white",
        Color::Black => "black",
    }
}
