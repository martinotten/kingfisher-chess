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

fn section(height: f32, background: gpui::Rgba) -> impl IntoElement {
    div()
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
        (section(white, light), section(1.0 - white, dark))
    } else {
        (section(1.0 - white, dark), section(white, light))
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
