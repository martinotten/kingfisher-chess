//! Action errors, save errors and session notices of the puzzle view.

use gpui::{Context, Div, Role, Stateful, div, prelude::*, px};
use kingfisher_app::solve_puzzles::{PuzzleSnapshot, SessionNotice};

use super::SolvePuzzlesView;
use super::translate_problems::solve_problem;
use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::report_problem::Problem;
use crate::translate_text::{Language, tr, tr_args, tr_plural};

struct AlertSpec {
    id: &'static str,
    dismiss_id: &'static str,
    problem: Problem,
    extra: Option<Stateful<Div>>,
    dismiss_save: bool,
}

impl SolvePuzzlesView {
    pub(super) fn render_notices(
        &self,
        snapshot: &PuzzleSnapshot,
        language: Language,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let mut list = div()
            .id("solve-notices")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0();
        if let Some(error) = &snapshot.error {
            list = list.child(self.render_error_alert(
                AlertSpec {
                    id: "solve-error",
                    dismiss_id: "solve-error-dismiss",
                    problem: solve_problem(language, error),
                    extra: None,
                    dismiss_save: false,
                },
                cx,
            ));
        }
        if let Some(error) = &snapshot.save_error {
            let retry = Button::new(
                "solve-save-retry",
                tr!(language, "solve.command.retry_save"),
                ButtonKind::Secondary,
            )
            .on_click(cx.listener(|view, _, _, cx| {
                view.dispatch(kingfisher_app::solve_puzzles::PuzzleAction::RetrySave, cx);
            }))
            .render(cx);
            list = list.child(self.render_error_alert(
                AlertSpec {
                    id: "solve-save-error",
                    dismiss_id: "solve-save-dismiss",
                    problem: solve_problem(language, error),
                    extra: Some(retry),
                    dismiss_save: true,
                },
                cx,
            ));
        }
        if let Some(notice) = &snapshot.notice {
            list = list.child(self.render_session_notice(notice, language, cx));
        }
        list
    }

    fn render_session_notice(
        &self,
        notice: &SessionNotice,
        language: Language,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let text = notice_text(language, notice);
        let dismiss = Button::new(
            "solve-notice-dismiss",
            tr!(language, "common.dismiss"),
            ButtonKind::Quiet,
        )
        .on_click(cx.listener(|view, _, _, cx| {
            view.dispatch(
                kingfisher_app::solve_puzzles::PuzzleAction::DismissNotice,
                cx,
            );
        }))
        .render(cx);
        div()
            .id("solve-notice")
            .debug_selector(|| "solve-notice".to_owned())
            .role(Role::Alert)
            .aria_label(text.clone())
            .flex()
            .items_center()
            .justify_between()
            .gap(px(theme.spacing.sm))
            .p(px(theme.spacing.sm))
            .rounded(px(theme.radius.sm))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel)
            .child(div().text_size(px(theme.text.sm)).child(text))
            .child(dismiss)
    }

    fn render_error_alert(&self, spec: AlertSpec, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let aria = format!("{} {}", spec.problem.message, spec.problem.action);
        let dismiss_save = spec.dismiss_save;
        let dismiss = Button::new(
            spec.dismiss_id,
            tr!(language, "common.dismiss"),
            ButtonKind::Quiet,
        )
        .on_click(cx.listener(move |view, _, _, cx| {
            let action = if dismiss_save {
                kingfisher_app::solve_puzzles::PuzzleAction::DismissSaveError
            } else {
                kingfisher_app::solve_puzzles::PuzzleAction::DismissError
            };
            view.dispatch(action, cx);
        }))
        .render(cx);
        let mut controls = div()
            .flex()
            .items_center()
            .gap(px(theme.spacing.xs))
            .child(dismiss);
        if let Some(extra) = spec.extra {
            controls = controls.child(extra);
        }
        div()
            .id(spec.id)
            .debug_selector(move || spec.id.to_owned())
            .role(Role::Alert)
            .aria_label(aria)
            .flex()
            .items_start()
            .justify_between()
            .gap(px(theme.spacing.sm))
            .p(px(theme.spacing.sm))
            .rounded(px(theme.radius.sm))
            .border_1()
            .border_color(theme.palette.danger)
            .bg(theme.palette.danger_surface)
            .child(alert_body(&spec.problem, theme))
            .child(controls)
    }
}

fn alert_body(problem: &Problem, theme: Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .min_w_0()
        .child(
            div()
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.danger)
                .child(problem.message.clone()),
        )
        .child(
            div()
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.text)
                .child(problem.action),
        )
}

fn notice_text(language: Language, notice: &SessionNotice) -> String {
    match notice {
        SessionNotice::UnreadableFile { backup } => tr_args!(
            language,
            "solve.notice.unreadable",
            "backup" => backup.display().to_string()
        ),
        SessionNotice::NewerFormat { version } => tr_args!(
            language,
            "solve.notice.newer",
            "version" => version.to_string()
        ),
        SessionNotice::DamagedPuzzles { count } => tr_plural!(
            language,
            "solve.notice.damaged.one",
            "solve.notice.damaged.other",
            *count
        ),
    }
}
