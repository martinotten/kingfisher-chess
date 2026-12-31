use gpui::{ClickEvent, Context, Stateful, div, prelude::*, px};
use kingfisher_app::find_games::{FindGamesError, FindGamesState};

use super::translate_errors::error_problem;
use super::{FindGamesEvent, FindGamesView};
use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::report_problem::{Notice, render_notice};
use crate::translate_text::{Language, format_integer, tr, tr_args};

pub(super) struct ErrorRowSpec {
    pub(super) row_id: &'static str,
    pub(super) notice_id: &'static str,
    pub(super) dismiss_id: &'static str,
    pub(super) retry_id: &'static str,
    pub(super) retry: FindGamesEvent,
}

impl FindGamesView {
    pub(super) fn render_progress(
        &self,
        language: Language,
        state: &FindGamesState,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<gpui::Div>> {
        if !state.loading() && state.error().is_none() && state.progress().is_none() {
            return None;
        }
        let theme = Theme::current(cx);
        if let Some(error) = state.error() {
            return Some(render_error_row(error, game_error_spec(), language, cx));
        }
        Some(render_loading(language, state, theme, cx))
    }
}

fn game_error_spec() -> ErrorRowSpec {
    ErrorRowSpec {
        row_id: "find-error-row",
        notice_id: "find-error",
        dismiss_id: "find-error-dismiss",
        retry_id: "find-retry",
        retry: FindGamesEvent::Retry,
    }
}

pub(super) fn render_error_row(
    error: &FindGamesError,
    spec: ErrorRowSpec,
    language: Language,
    cx: &mut Context<FindGamesView>,
) -> Stateful<gpui::Div> {
    let theme = Theme::current(cx);
    let problem = error_problem(language, error);
    let dismiss = cx.listener(|view, _: &ClickEvent, _, cx| {
        view.emit(FindGamesEvent::DismissError, cx);
    });
    let notice = render_notice(
        cx,
        Notice {
            id: spec.notice_id,
            dismiss_id: spec.dismiss_id,
            problem: &problem,
        },
        dismiss,
    );
    let retry_event = spec.retry;
    let retry_id = spec.retry_id;
    let retry = Button::new(retry_id, tr!(language, "find.retry"), ButtonKind::Secondary)
        .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
            view.emit(retry_event.clone(), cx);
        }))
        .render(cx);
    let row_id = spec.row_id;
    div()
        .id(row_id)
        .debug_selector(move || row_id.to_owned())
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme.spacing.sm))
        .w_full()
        .min_w_0()
        .child(notice)
        .child(retry)
}

fn render_loading(
    language: Language,
    state: &FindGamesState,
    theme: Theme,
    cx: &mut Context<FindGamesView>,
) -> Stateful<gpui::Div> {
    let mut label = tr!(language, "find.loading").to_owned();
    if let Some(progress) = state.progress() {
        label = tr_args!(
            language,
            "find.condition.progress",
            "scanned" => format_integer(language, progress.scanned.min(i64::MAX as u64) as i64),
            "matched" => format_integer(language, progress.matched.min(i64::MAX as u64) as i64)
        );
    }
    let cancel = Button::new(
        "find-cancel",
        tr!(language, "find.cancel"),
        ButtonKind::Secondary,
    )
    .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
        view.emit(FindGamesEvent::Cancel, cx);
    }))
    .render(cx);
    div()
        .id("find-progress")
        .debug_selector(|| "find-progress".to_owned())
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(theme.spacing.sm))
        .w_full()
        .min_w_0()
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.muted_text)
                .child(label),
        )
        .child(cancel)
}
