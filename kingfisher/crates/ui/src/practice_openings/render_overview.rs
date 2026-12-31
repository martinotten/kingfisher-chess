//! Repertoire overview: counts, settings, difficult lines and gaps.

use std::time::Duration;

use gpui::{Context, Div, Role, Stateful, Window, div, prelude::*, px};
use kingfisher_app::practice_openings::{PracticeAction, PracticeViewState, SessionMode};
use shakmaty::Color;

use super::{CommandId, PracticeOpeningsView};
use crate::apply_theme::{Button, ButtonKind, Checkbox, Theme};
use crate::translate_text::{Language, format_integer, tr, tr_args};

impl PracticeOpeningsView {
    pub(super) fn render_overview(
        &self,
        state: &PracticeViewState,
        _window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let narrow = self.view_width() < 700.0;
        let controls = self.render_overview_controls(state, language, cx);
        let stats = self.render_stats(state, narrow, cx);
        let lists = self.render_lists(narrow, cx);
        let choose = self.render_action_button(CommandId::ChooseRepertoire, ButtonKind::Quiet, cx);
        div()
            .id("practice-overview")
            .debug_selector(|| "practice-overview".to_owned())
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .gap(px(theme.spacing.md))
            .p(px(theme.spacing.lg))
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(theme.spacing.sm))
                    .child(title_line(state, language, theme))
                    .child(choose),
            )
            .child(controls)
            .child(stats)
            .children(nothing_due(state, language, theme))
            .child(lists)
    }

    fn render_overview_controls(
        &self,
        state: &PracticeViewState,
        language: Language,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let color = color_controls(state.color, language, cx);
        let mode = mode_controls(state.mode, language, cx);
        let weak = cx.weak_entity();
        let auto_next = Checkbox::new(
            "practice-auto-next",
            tr!(language, "practice.setting.auto_next"),
            state.auto_next,
        )
        .on_toggle(move |enabled, _, app| {
            let action = PracticeAction::SetAutoNext(enabled);
            drop(weak.update(app, |view, cx| view.dispatch_action(action, cx)));
        })
        .render(cx);
        let start = self.render_action_button(CommandId::Practice, ButtonKind::Primary, cx);
        div()
            .id("practice-overview-controls")
            .flex()
            .flex_row()
            .flex_wrap()
            .items_end()
            .gap(px(theme.spacing.lg))
            .w_full()
            .min_w_0()
            .child(color)
            .child(mode)
            .child(auto_next)
            .child(start)
    }

    fn render_stats(
        &self,
        state: &PracticeViewState,
        narrow: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let cards = [
            (
                "practice-stat-due",
                tr!(language, "practice.stat.due"),
                state.stats.due_today,
            ),
            (
                "practice-stat-new",
                tr!(language, "practice.stat.new"),
                state.stats.new_available,
            ),
            (
                "practice-stat-learned",
                tr!(language, "practice.stat.learned"),
                state.stats.learned,
            ),
            (
                "practice-stat-total",
                tr!(language, "practice.stat.total"),
                state.stats.total,
            ),
        ];
        let mut row = div()
            .id("practice-stats")
            .role(Role::Group)
            .aria_label(tr!(language, "practice.stats.label"))
            .grid()
            .grid_cols(if narrow { 2 } else { 4 })
            .gap(px(theme.spacing.sm))
            .w_full()
            .min_w_0();
        for (id, label, value) in cards {
            row = row.child(stat_card(cx, id, label, value));
        }
        row
    }
}

/// Says when there is something to practise again.
fn nothing_due(
    state: &PracticeViewState,
    language: Language,
    theme: Theme,
) -> Option<Stateful<Div>> {
    let text = match state.next_due_in {
        Some(wait) => {
            let wait = wait_text(language, wait);
            tr_args!(language, "practice.nothing_due.wait", "time" => wait)
        }
        None if state.stats.total == 0 => tr!(language, "practice.nothing_due.empty").to_owned(),
        None => return None,
    };
    let label = div()
        .id("practice-nothing-due")
        .debug_selector(|| "practice-nothing-due".to_owned())
        .role(Role::Status)
        .aria_label(text.clone())
        .text_size(px(theme.text.sm))
        .text_color(theme.palette.text)
        .child(text);
    Some(label)
}

/// A rounded waiting time in the largest fitting unit, never less than a minute.
pub(super) fn wait_text(language: Language, wait: Duration) -> String {
    const HOUR: u64 = 60;
    const DAY: u64 = 24 * HOUR;
    let minutes = wait.as_secs().div_ceil(60).max(1);
    let count = |unit: u64| minutes.div_ceil(unit).to_string();
    if minutes < HOUR {
        tr_args!(language, "practice.wait.minutes", "count" => count(1))
    } else if minutes < DAY {
        tr_args!(language, "practice.wait.hours", "count" => count(HOUR))
    } else {
        tr_args!(language, "practice.wait.days", "count" => count(DAY))
    }
}

fn title_line(state: &PracticeViewState, language: Language, theme: Theme) -> Stateful<Div> {
    let name = state.repertoire_name.clone();
    let side = match state.color {
        Color::White => tr!(language, "practice.color.white"),
        Color::Black => tr!(language, "practice.color.black"),
    };
    let label = tr_args!(language, "practice.repertoire.label", "name" => name, "side" => side);
    div()
        .id("practice-repertoire-label")
        .role(Role::Heading)
        .aria_level(3)
        .aria_label(label.clone())
        .text_size(px(theme.text.md))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(theme.palette.text)
        .child(label)
}

fn color_controls(
    current: Color,
    language: Language,
    cx: &mut Context<PracticeOpeningsView>,
) -> Stateful<Div> {
    let theme = Theme::current(cx);
    let mut buttons = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .gap(px(theme.spacing.xs));
    for color in [Color::White, Color::Black] {
        let selected = current == color;
        let kind = if selected {
            ButtonKind::Primary
        } else {
            ButtonKind::Secondary
        };
        let label = match color {
            Color::White => tr!(language, "practice.color.white"),
            Color::Black => tr!(language, "practice.color.black"),
        };
        let name = match color {
            Color::White => "white",
            Color::Black => "black",
        };
        let button = Button::new(format!("practice-color-{name}"), label, kind)
            .on_click(cx.listener(move |view, _, _, cx| {
                view.dispatch_action(PracticeAction::SetColor(color), cx);
            }))
            .render(cx);
        buttons = buttons.child(button);
    }
    control_group(
        cx,
        "practice-color",
        tr!(language, "practice.color.label"),
        buttons,
    )
}

fn mode_controls(
    current: SessionMode,
    language: Language,
    cx: &mut Context<PracticeOpeningsView>,
) -> Stateful<Div> {
    let theme = Theme::current(cx);
    let mut buttons = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .gap(px(theme.spacing.xs));
    for mode in [SessionMode::SinglePositions, SessionMode::WholeLines] {
        let selected = current == mode;
        let kind = if selected {
            ButtonKind::Primary
        } else {
            ButtonKind::Secondary
        };
        let (label, name) = match mode {
            SessionMode::SinglePositions => (tr!(language, "practice.mode.single"), "single"),
            SessionMode::WholeLines => (tr!(language, "practice.mode.whole_lines"), "whole"),
        };
        let button = Button::new(format!("practice-mode-{name}"), label, kind)
            .on_click(cx.listener(move |view, _, _, cx| {
                view.dispatch_action(PracticeAction::SetMode(mode), cx);
            }))
            .render(cx);
        buttons = buttons.child(button);
    }
    control_group(
        cx,
        "practice-mode",
        tr!(language, "practice.mode.label"),
        buttons,
    )
}

fn control_group(
    cx: &mut Context<PracticeOpeningsView>,
    id: &'static str,
    label: &'static str,
    buttons: Div,
) -> Stateful<Div> {
    let theme = Theme::current(cx);
    div()
        .id(id)
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .child(
            div()
                .id(format!("{id}-label"))
                .role(Role::Heading)
                .aria_level(3)
                .aria_label(label.to_owned())
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.muted_text)
                .child(label),
        )
        .child(buttons)
}

fn stat_card(cx: &gpui::App, id: &'static str, label: &'static str, value: usize) -> Stateful<Div> {
    let language = Language::current(cx);
    let theme = Theme::current(cx);
    let text = format_integer(language, value as i64);
    let aria = tr_args!(language, "practice.stat.aria", "label" => label, "value" => text);
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .role(Role::Group)
        .aria_label(aria)
        .flex()
        .flex_col()
        .min_w_0()
        .p(px(theme.spacing.sm))
        .rounded(px(theme.radius.sm))
        .border_1()
        .border_color(theme.palette.border)
        .bg(theme.palette.panel)
        .child(
            div()
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.muted_text)
                .child(label),
        )
        .child(
            div()
                .text_size(px(theme.text.lg))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(theme.palette.text)
                .child(text),
        )
}
