use gpui::{ClickEvent, Context, Stateful, div, prelude::*, px};
use kingfisher_app::find_games::FindGamesState;

use super::{FindGamesEvent, FindGamesView};
use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::report_problem::{Notice, Problem, render_notice};
use crate::translate_text::{Language, format_integer, tr, tr_args};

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
        let mut row = div()
            .id("find-progress")
            .flex()
            .flex_row()
            .items_center()
            .gap(px(theme.spacing.sm))
            .w_full()
            .min_w_0();
        if state.loading() {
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
            row = row
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(theme.text.sm))
                        .text_color(theme.palette.muted_text)
                        .child(label),
                )
                .child(cancel);
        }
        if let Some(error) = state.error() {
            let problem = Problem::new(
                tr_args!(
                    language,
                    "find.error.message",
                    "detail" => error.to_string()
                ),
                tr!(language, "find.error.action"),
            );
            let dismiss = cx.listener(|view, _: &ClickEvent, _, cx| {
                view.emit(FindGamesEvent::DismissError, cx);
            });
            return Some(render_notice(
                cx,
                Notice {
                    id: "find-error",
                    dismiss_id: "find-error-dismiss",
                    problem: &problem,
                },
                dismiss,
            ));
        }
        Some(row)
    }
}
