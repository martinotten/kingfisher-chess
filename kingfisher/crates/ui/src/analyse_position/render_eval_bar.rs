//! The vertical evaluation bar next to the board.

use gpui::{
    AnimationExt, Context, Div, Orientation as AccessOrientation, Render, Role, SpringAnimation,
    SpringConfig, Stateful, Window, div, prelude::*, px, relative,
};
use kingfisher_app::analyse_position::evaluate_bar;
use kingfisher_domain::position_score::Score;

use super::format_score::{format_score, score_aria};
use crate::apply_theme::Theme;
use crate::draw_board::Orientation;
use crate::translate_text::{Language, tr, tr_args};

/// A vertical bar showing the current White-perspective evaluation.
pub struct EvalBar {
    score: Option<Score>,
    orientation: Orientation,
}

impl EvalBar {
    /// Creates a neutral bar for an orientation.
    pub fn new(orientation: Orientation) -> Self {
        Self {
            score: None,
            orientation,
        }
    }

    /// Replaces the shown evaluation.
    pub fn set_score(&mut self, score: Option<Score>, cx: &mut Context<Self>) {
        self.score = score;
        cx.notify();
    }

    /// Follows the board orientation.
    pub fn set_orientation(&mut self, orientation: Orientation, cx: &mut Context<Self>) {
        self.orientation = orientation;
        cx.notify();
    }

    /// The current evaluation.
    pub fn score(&self) -> Option<Score> {
        self.score
    }

    /// The orientation the bar follows.
    pub fn orientation(&self) -> Orientation {
        self.orientation
    }

    /// White's share of the bar from 0 to 100.
    pub fn white_percent(&self) -> f32 {
        self.score
            .map_or(50.0, |score| evaluate_bar(score).white_percent)
    }
}

struct EvalTexts {
    label: String,
    aria: String,
    visual: String,
}

fn eval_texts(language: Language, score: Option<Score>) -> EvalTexts {
    if score.is_none() {
        let none = tr!(language, "analysis.eval.none").to_owned();
        return EvalTexts {
            label: none.clone(),
            aria: none,
            visual: "—".to_owned(),
        };
    }
    let visual = format_score(language, score);
    let label_score = visual.clone();
    EvalTexts {
        label: tr_args!(language, "analysis.eval.label", "score" => label_score),
        aria: score_aria(language, score),
        visual,
    }
}

fn section(id: &'static str, height: f32, background: gpui::Rgba) -> impl IntoElement {
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .w_full()
        .flex_none()
        .h(relative(height.clamp(0.0, 1.0)))
        .bg(background)
}

fn bar_shell(theme: Theme, texts: &EvalTexts, white_percent: f32) -> Stateful<Div> {
    div()
        .id("eval-bar")
        .debug_selector(|| "eval-bar".to_owned())
        .role(Role::ProgressIndicator)
        .aria_orientation(AccessOrientation::Vertical)
        .aria_label(texts.label.clone())
        .aria_value(texts.aria.clone())
        .aria_numeric_value(f64::from(white_percent))
        .aria_min_numeric_value(0.0)
        .aria_max_numeric_value(100.0)
        .relative()
        .flex()
        .flex_col()
        .w(px(40.0))
        .h_full()
        .min_h(px(120.0))
        .rounded(px(theme.radius.sm))
        .border_1()
        .border_color(theme.palette.border)
        .overflow_hidden()
        .bg(theme.palette.panel)
}

struct BarStyle {
    theme: Theme,
    orientation: Orientation,
    label: String,
}

fn fill_bar(bar: Stateful<Div>, value: f32, style: BarStyle) -> Stateful<Div> {
    let BarStyle {
        theme,
        orientation,
        label,
    } = style;
    let white = value.clamp(0.0, 100.0) / 100.0;
    let top_is_white = orientation == Orientation::BlackBottom;
    let light = theme.palette.board_light;
    let dark = theme.palette.board_dark;
    let (top, bottom) = if top_is_white {
        (
            section("eval-fill-top", white, light),
            section("eval-fill-bottom", 1.0 - white, dark),
        )
    } else {
        (
            section("eval-fill-top", 1.0 - white, dark),
            section("eval-fill-bottom", white, light),
        )
    };
    bar.child(top).child(bottom).child(
        div()
            .absolute()
            .top(px(theme.spacing.xs))
            .left_0()
            .w_full()
            .flex()
            .justify_center()
            .child(
                div()
                    .px(px(2.0))
                    .rounded(px(theme.radius.xs))
                    .bg(theme.palette.panel)
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.text)
                    .child(label),
            ),
    )
}

impl Render for EvalBar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let white_percent = self.white_percent();
        let texts = eval_texts(language, self.score);
        let orientation = self.orientation;
        let animation = SpringAnimation::new(SpringConfig::new(220.0, 1.0, 1.0))
            .to(white_percent)
            .with_epsilon(0.05);
        let style = BarStyle {
            theme,
            orientation,
            label: texts.visual.clone(),
        };
        bar_shell(theme, &texts, white_percent).with_spring(
            "eval-bar-fill",
            animation,
            move |bar, value| fill_bar(bar, value, style),
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui::{TestAppContext, VisualTestContext, div, px};

    use super::*;
    use crate::apply_theme::ThemeSettings;

    struct FillRoot {
        value: f32,
        orientation: Orientation,
    }

    impl Render for FillRoot {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let style = BarStyle {
                theme: Theme::current(cx),
                orientation: self.orientation,
                label: "0.0".to_owned(),
            };
            let bar = div()
                .id("fill-bar")
                .w(px(40.0))
                .h(px(200.0))
                .flex()
                .flex_col();
            fill_bar(bar, self.value, style)
        }
    }

    fn fill_heights(visual: &mut VisualTestContext) -> (f32, f32) {
        visual.update(|window, cx| {
            window.draw(cx).clear(cx);
            window.refresh();
        });
        visual.run_until_parked();
        let top = visual.debug_bounds("eval-fill-top").expect("top");
        let bottom = visual.debug_bounds("eval-fill-bottom").expect("bottom");
        (f32::from(top.size.height), f32::from(bottom.size.height))
    }

    #[gpui::test]
    async fn fill_bar_splits_exactly_by_value_and_orientation(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::apply_theme::apply_theme(cx, ThemeSettings::default(), false);
        });
        let (root, visual) = cx.add_window_view(|_, _| FillRoot {
            value: 75.0,
            orientation: Orientation::WhiteBottom,
        });
        let (top, bottom) = fill_heights(visual);
        assert!((top - 50.0).abs() < 0.01, "top {top}");
        assert!((bottom - 150.0).abs() < 0.01, "bottom {bottom}");
        root.update(visual, |root, cx| {
            root.orientation = Orientation::BlackBottom;
            cx.notify();
        });
        let (top, bottom) = fill_heights(visual);
        assert!((top - 150.0).abs() < 0.01, "top {top}");
        assert!((bottom - 50.0).abs() < 0.01, "bottom {bottom}");
        root.update(visual, |root, cx| {
            root.value = 40.0;
            cx.notify();
        });
        let (top, bottom) = fill_heights(visual);
        assert!((top - 80.0).abs() < 0.01, "top {top}");
        assert!((bottom - 120.0).abs() < 0.01, "bottom {bottom}");
    }
}
