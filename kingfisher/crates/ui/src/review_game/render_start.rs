//! The review start form: engine, limit and report options.

use gpui::{Context, Div, Role, Stateful, Window, div, prelude::*, px};
use kingfisher_app::review_game::{ReviewLimit, ReviewOptions};

use super::read_state::{ReviewGameState, needs_engine};
use super::render_status::status_text;
use super::{CommandId, LimitKind, ReviewGameView};
use crate::apply_theme::{Button, ButtonKind, Checkbox, EmptyState, ListRow, Theme, panel_header};
use crate::translate_text::{Language, tr};

const OPTION_COUNT: usize = 5;

pub(super) fn option_label(language: Language, index: usize) -> &'static str {
    match index {
        0 => tr!(language, "review.option.only_mistakes"),
        1 => tr!(language, "review.option.variation"),
        2 => tr!(language, "review.option.evaluations"),
        3 => tr!(language, "review.option.overwrite"),
        _ => tr!(language, "review.option.book"),
    }
}

pub(super) fn option_value(options: &ReviewOptions, index: usize) -> bool {
    match index {
        0 => options.only_mark_mistakes,
        1 => options.add_better_variation,
        2 => options.add_evaluations,
        3 => options.overwrite_earlier_marks,
        _ => options.compare_with_book,
    }
}

fn set_option(options: &mut ReviewOptions, index: usize, value: bool) {
    match index {
        0 => options.only_mark_mistakes = value,
        1 => options.add_better_variation = value,
        2 => options.add_evaluations = value,
        3 => options.overwrite_earlier_marks = value,
        _ => options.compare_with_book = value,
    }
}

impl ReviewGameView {
    pub(super) fn render_start(
        &mut self,
        state: &ReviewGameState,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let body = if state.engines.is_empty() {
            self.render_no_engines(state, cx)
        } else {
            self.render_form(state, cx)
        };
        div()
            .id("review-start")
            .debug_selector(|| "review-start".to_owned())
            .flex()
            .flex_col()
            .gap(px(theme.spacing.lg))
            .w_full()
            .min_w_0()
            .child(panel_header(
                cx,
                "review-start-title",
                tr!(language, "review.view.label"),
            ))
            .child(body)
    }

    fn render_no_engines(
        &mut self,
        _state: &ReviewGameState,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let language = Language::current(cx);
        let install = self.render_action_button(CommandId::InstallEngine, ButtonKind::Primary, cx);
        let empty = EmptyState::new(
            "review-no-engines-state",
            tr!(language, "review.no_engine.title"),
            tr!(language, "review.no_engine.description"),
        )
        .action(install)
        .render(cx);
        div()
            .id("review-no-engines")
            .debug_selector(|| "review-no-engines".to_owned())
            .child(empty)
    }

    fn render_form(&mut self, state: &ReviewGameState, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let mut form = div()
            .id("review-form")
            .debug_selector(|| "review-form".to_owned())
            .flex()
            .flex_col()
            .gap(px(theme.spacing.lg))
            .w_full()
            .min_w_0();
        form = form.child(self.render_start_actions(cx));
        form = form.child(self.render_engines(state, cx));
        form = form.child(self.render_limit(state, cx));
        form = form.child(self.render_options(state, cx));
        form
    }

    fn render_engines(&mut self, state: &ReviewGameState, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let mut rows = div()
            .id("review-engines")
            .role(Role::List)
            .aria_label(tr!(language, "review.engine.label"))
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0();
        for (index, choice) in state.engines.iter().enumerate() {
            rows = rows.child(engine_row(index, choice, state, cx));
        }
        div()
            .id("review-engine-section")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .child(section_label(
                cx,
                "review-engine-label",
                tr!(language, "review.engine.label"),
            ))
            .child(rows)
            .when(needs_engine(state), |section| {
                section.child(
                    div()
                        .id("review-engine-prompt")
                        .role(Role::Status)
                        .aria_label(tr!(language, "review.engine.choose"))
                        .text_size(px(theme.text.sm))
                        .text_color(theme.palette.muted_text)
                        .child(tr!(language, "review.engine.choose")),
                )
            })
    }

    fn render_limit(&mut self, state: &ReviewGameState, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let mut kinds = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(theme.spacing.xs));
        for kind in LimitKind::ALL {
            let selected = kind.matches(state.settings.limit);
            let button_kind = if selected {
                ButtonKind::Chosen
            } else {
                ButtonKind::Secondary
            };
            let button = Button::new(
                format!("review-limit-{}", kind_name(kind)),
                kind_label(kind, language),
                button_kind,
            )
            .on_click(cx.listener(move |view, _, _, cx| view.change_limit_kind(kind, cx)))
            .render(cx);
            kinds = kinds.child(button);
        }
        div()
            .id("review-limit-section")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .child(section_label(
                cx,
                "review-limit-label",
                tr!(language, "review.limit.label"),
            ))
            .child(kinds)
            .child(self.limit_editor(state, theme, language))
    }

    fn limit_editor(&self, state: &ReviewGameState, theme: Theme, language: Language) -> Div {
        let label = tr!(language, "review.limit.input");
        let unit = match state.settings.limit {
            ReviewLimit::Time { .. } => tr!(language, "review.limit.unit.time"),
            ReviewLimit::Depth { .. } => tr!(language, "review.limit.unit.depth"),
            ReviewLimit::Nodes { .. } => tr!(language, "review.limit.unit.nodes"),
        };
        div()
            .flex()
            .flex_row()
            .items_center()
            .flex_wrap()
            .gap(px(theme.spacing.sm))
            .child(
                div()
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(label),
            )
            .child(
                div()
                    .w(px(theme.grow(104.0)))
                    .child(self.limit_input.clone()),
            )
            .child(
                div()
                    .id("review-limit-unit")
                    .role(Role::Status)
                    .aria_label(unit)
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(unit),
            )
    }

    fn render_options(&mut self, state: &ReviewGameState, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let weak = cx.weak_entity();
        let mut options = div()
            .id("review-options")
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(theme.spacing.sm))
            .w_full()
            .min_w_0();
        for index in 0..OPTION_COUNT {
            let weak = weak.clone();
            let checked = option_value(&state.settings.options, index);
            let label = option_label(language, index);
            let checkbox = Checkbox::new(format!("review-option-{index}"), label, checked)
                .on_toggle(move |next, _, cx| {
                    drop(weak.update(cx, |view, cx| view.toggle_option(index, next, cx)));
                })
                .render(cx)
                .flex_none();
            options = options.child(checkbox);
        }
        div()
            .id("review-option-section")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .child(section_label(
                cx,
                "review-option-label",
                tr!(language, "review.options.label"),
            ))
            .child(options)
    }

    fn render_start_actions(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let start = self.render_action_button(CommandId::Start, ButtonKind::Primary, cx);
        let back = self
            .command_enabled(CommandId::BackToReport, cx)
            .then(|| self.render_action_button(CommandId::BackToReport, ButtonKind::Quiet, cx));
        let no_moves = self.state.as_ref().is_some_and(|state| !state.has_moves);
        div()
            .id("review-start-actions")
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(theme.spacing.md))
            .w_full()
            .child(start)
            .children(back)
            .when(no_moves, |actions| {
                actions.child(status_text(
                    "review-no-moves",
                    tr!(Language::current(cx), "review.result.empty_game"),
                    theme.palette.muted_text,
                    theme,
                ))
            })
    }

    pub(super) fn toggle_option(&mut self, index: usize, next: bool, cx: &mut Context<Self>) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let mut settings = state.settings.clone();
        set_option(&mut settings.options, index, next);
        self.update_settings(settings, cx);
    }
}

fn engine_row(
    index: usize,
    choice: &super::read_state::ReviewEngineChoice,
    state: &ReviewGameState,
    cx: &mut Context<ReviewGameView>,
) -> Stateful<Div> {
    let selected = state.settings.engine.as_ref() == Some(&choice.id);
    let id = choice.id.clone();
    ListRow::new(
        format!("review-engine-{index}"),
        choice.name.clone(),
        selected,
    )
    .on_click(cx.listener(move |view, _, _, cx| {
        view.select_engine(&id, cx);
    }))
    .render(cx)
}

fn section_label(
    cx: &mut Context<ReviewGameView>,
    id: &'static str,
    text: &'static str,
) -> Stateful<Div> {
    let theme = Theme::current(cx);
    div()
        .id(id)
        .role(Role::Heading)
        .aria_level(3)
        .aria_label(text.to_owned())
        .text_size(px(theme.text.sm))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(theme.palette.text)
        .child(text)
}

fn kind_name(kind: LimitKind) -> &'static str {
    match kind {
        LimitKind::Time => "time",
        LimitKind::Depth => "depth",
        LimitKind::Nodes => "nodes",
    }
}

fn kind_label(kind: LimitKind, language: Language) -> &'static str {
    match kind {
        LimitKind::Time => tr!(language, "review.limit.time"),
        LimitKind::Depth => tr!(language, "review.limit.depth"),
        LimitKind::Nodes => tr!(language, "review.limit.nodes"),
    }
}
