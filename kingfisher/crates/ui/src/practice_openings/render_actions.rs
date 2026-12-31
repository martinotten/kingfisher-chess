//! Command buttons, status notices and save failure reporting of the practice view.

use std::sync::Arc;

use gpui::{App, Context, SharedString, div, prelude::*, px};
use kingfisher_app::practice_openings::{PracticeError, PracticeSaveState};

use super::PracticeOpeningsView;
use super::build_commands::{Command, CommandId, command_key};
use super::translate_errors::{notice_problem, practice_error_problem};
use crate::apply_theme::{Button, ButtonKind, TextTooltip, Theme};
use crate::report_problem::problem_box;
use crate::report_problem::{Notice, render_notice};
use crate::translate_text::Language;

impl PracticeOpeningsView {
    pub(super) fn command_entry(&self, id: CommandId, language: Language, _cx: &App) -> Command {
        self.commands(language)
            .into_iter()
            .find(|command| command.id == id)
            .unwrap_or(Command {
                id,
                name: "",
                key: command_key(id),
                enabled: false,
            })
    }

    pub(super) fn command_enabled(&self, id: CommandId, cx: &App) -> bool {
        self.command_entry(id, Language::current(cx), cx).enabled
    }

    pub(super) fn render_action_button(
        &self,
        id: CommandId,
        kind: ButtonKind,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let language = Language::current(cx);
        let entry = self.command_entry(id, language, cx);
        let button = Button::new(format!("practice-button-{id:?}"), entry.name, kind)
            .disabled(!entry.enabled)
            .on_click(cx.listener(move |view, _, _, cx| view.execute_command(id, cx)))
            .render(cx);
        let key = SharedString::from(entry.key.label(cx));
        if key.is_empty() {
            return button;
        }
        button
            .aria_description(key.clone())
            .tooltip(move |_, cx| cx.new(|_| TextTooltip::new(key.clone())).into())
    }

    pub(super) fn render_notices(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let language = Language::current(cx);
        let mut notices = Vec::new();
        if let Some(state) = self.state.as_ref()
            && let Some(notice) = state.notice.as_ref()
        {
            let problem = notice_problem(language, notice);
            notices.push(problem_box(cx, "practice-notice", &problem).into_any_element());
        }
        if let Some(error) = self.action_error.as_ref() {
            let problem = practice_error_problem(language, error);
            notices.push(
                render_notice(
                    cx,
                    Notice {
                        id: "practice-action-error",
                        dismiss_id: "practice-action-error-dismiss",
                        problem: &problem,
                    },
                    cx.listener(|view, _, _, cx| {
                        view.action_error = None;
                        cx.notify();
                    }),
                )
                .into_any_element(),
            );
        }
        if let Some(error) = self
            .state
            .as_ref()
            .and_then(|state| state.open_error.as_ref())
        {
            let problem = practice_error_problem(language, error);
            notices.push(problem_box(cx, "practice-open-error", &problem).into_any_element());
        }
        if let Some(error) = self.save_failure() {
            notices.push(self.render_save_failure(&error, cx).into_any_element());
        }
        notices
    }

    fn save_failure(&self) -> Option<Arc<PracticeError>> {
        self.state.as_ref().and_then(|state| match &state.save {
            PracticeSaveState::Failed(error) => Some(Arc::clone(error)),
            PracticeSaveState::Idle | PracticeSaveState::Saving | PracticeSaveState::Saved => None,
        })
    }

    fn render_save_failure(
        &self,
        error: &PracticeError,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let problem = practice_error_problem(language, error);
        let retry = self.render_action_button(CommandId::RetrySave, ButtonKind::Primary, cx);
        div()
            .id("practice-save-error")
            .debug_selector(|| "practice-save-error".to_owned())
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .child(problem_box(cx, "practice-save-problem", &problem))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(theme.spacing.sm))
                    .child(retry),
            )
    }
}
