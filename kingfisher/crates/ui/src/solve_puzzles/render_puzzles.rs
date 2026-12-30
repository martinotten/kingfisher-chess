//! Root layout, page states and notices of the puzzle solving view.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    Context, Div, IntoElement, Pixels, Role, Stateful, WeakEntity, Window, canvas, div, prelude::*,
    px,
};

use super::translate_problems::solve_problem;
use super::{CommandId, SolvePuzzlesEvent, SolvePuzzlesView};
use crate::apply_theme::{Button, ButtonKind, EmptyState, Theme};
use crate::translate_text::{Language, tr, tr_args, tr_plural};
use kingfisher_app::solve_puzzles::{
    EndReason, PuzzleFilter, PuzzleSnapshot, PuzzleTabPhase, SessionNotice,
};

const STACK_BREAKPOINT: f32 = 900.0;
const SIDE_PANEL_WIDTH: f32 = 420.0;

impl SolvePuzzlesView {
    pub(super) fn render_body(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let Some(snapshot) = self.snapshot.clone() else {
            return div()
                .id("solve-puzzles-missing")
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    EmptyState::new(
                        "solve-missing-state",
                        tr!(language, "solve.missing.title"),
                        tr!(language, "solve.missing.description"),
                    )
                    .render(cx),
                );
        };
        let notices = self.render_notices(&snapshot, language, cx);
        let content = match snapshot.phase {
            PuzzleTabPhase::NoDatabase => self.render_no_database(language, cx),
            PuzzleTabPhase::Opening => self.render_working(
                tr!(language, "solve.opening.title"),
                tr!(language, "solve.opening.description"),
                cx,
            ),
            PuzzleTabPhase::Deleting => self.render_working(
                tr!(language, "solve.deleting.title"),
                tr!(language, "solve.deleting.description"),
                cx,
            ),
            PuzzleTabPhase::Solving | PuzzleTabPhase::Ended(_) => {
                self.render_workspace(&snapshot, window, cx)
            }
        };
        div()
            .id("solve-puzzles-body")
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .gap(px(theme.spacing.sm))
            .p(px(theme.spacing.sm))
            .child(notices)
            .child(div().flex_1().min_h_0().min_w_0().w_full().child(content))
    }

    fn render_no_database(&self, language: Language, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let import = Button::new(
            "solve-import",
            tr!(language, "solve.no_database.import"),
            ButtonKind::Primary,
        )
        .on_click(cx.listener(|view, _, _, cx| {
            view.emit_event(SolvePuzzlesEvent::ImportList, cx);
        }))
        .render(cx);
        let open = Button::new(
            "solve-open-database",
            tr!(language, "solve.no_database.open"),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _, _, cx| {
            view.emit_event(SolvePuzzlesEvent::ChooseDatabase, cx);
        }))
        .render(cx);
        div()
            .id("solve-no-database")
            .debug_selector(|| "solve-no-database".to_owned())
            .role(Role::Group)
            .aria_label(tr!(language, "solve.no_database.title"))
            .flex()
            .items_center()
            .justify_center()
            .size_full()
            .rounded(px(theme.radius.md))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel)
            .child(
                EmptyState::new(
                    "solve-no-database-state",
                    tr!(language, "solve.no_database.title"),
                    tr!(language, "solve.no_database.description"),
                )
                .action(
                    div()
                        .id("solve-no-database-actions")
                        .flex()
                        .items_center()
                        .gap(px(theme.spacing.sm))
                        .child(import)
                        .child(open),
                )
                .render(cx),
            )
    }

    fn render_working(
        &self,
        title: &'static str,
        description: &'static str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        div()
            .id("solve-working")
            .debug_selector(|| "solve-working".to_owned())
            .role(Role::Group)
            .aria_label(title)
            .flex()
            .items_center()
            .justify_center()
            .size_full()
            .rounded(px(theme.radius.md))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel)
            .child(EmptyState::new("solve-working-state", title, description).render(cx))
    }

    fn render_workspace(
        &mut self,
        snapshot: &PuzzleSnapshot,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let (width, height) = self.own_size();
        let stacked = width < STACK_BREAKPOINT;
        let side = SIDE_PANEL_WIDTH.min((width - theme.spacing.sm * 4.0).max(200.0));
        let board_side = board_side_for(width, height, side, stacked, &theme);
        self.sync_board_side(board_side, cx);
        let board_area = if matches!(snapshot.phase, PuzzleTabPhase::Ended(_)) {
            self.render_exhausted(snapshot, cx)
        } else {
            self.render_board_area(snapshot, cx)
        };
        let side_panel = self.render_side_panel(snapshot, cx);
        let content = if stacked {
            div()
                .id("solve-layout")
                .flex()
                .flex_col()
                .gap(px(theme.spacing.sm))
                .size_full()
                .min_w_0()
                .child(div().flex_1().min_h(px(200.0)).min_w_0().child(board_area))
                .child(
                    div()
                        .w_full()
                        .max_w(px(SIDE_PANEL_WIDTH))
                        .min_w_0()
                        .child(side_panel),
                )
        } else {
            div()
                .id("solve-layout")
                .flex()
                .gap(px(theme.spacing.md))
                .size_full()
                .min_w_0()
                .child(div().flex_1().min_w_0().min_h_0().child(board_area))
                .child(
                    div()
                        .w(px(side))
                        .flex_none()
                        .min_w_0()
                        .min_h_0()
                        .child(side_panel),
                )
        };
        div()
            .id("solve-workspace")
            .relative()
            .size_full()
            .min_w_0()
            .child(content)
    }

    fn own_size(&self) -> (f32, f32) {
        let bounds = *self.bounds.borrow();
        bounds.map_or((900.0, 600.0), |bounds| {
            (f32::from(bounds.size.width), f32::from(bounds.size.height))
        })
    }

    pub(super) fn render_bounds_probe(
        &self,
        weak: WeakEntity<SolvePuzzlesView>,
    ) -> impl IntoElement {
        let slot = Rc::clone(&self.bounds);
        canvas(
            move |bounds, window, cx| {
                if update_bounds(&slot, bounds) {
                    window.defer(cx, move |_window, cx| {
                        drop(weak.update(cx, |view, cx| {
                            view.sync_board(cx);
                            cx.notify();
                        }));
                    });
                }
            },
            |_, _, _, _| (),
        )
        .absolute()
        .inset_0()
        .size_full()
    }

    fn render_exhausted(&self, snapshot: &PuzzleSnapshot, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let reason = match snapshot.phase {
            PuzzleTabPhase::Ended(reason) => reason,
            _ => EndReason::AllShown,
        };
        let (title, description) = exhausted_text(language, snapshot, reason);
        let start_over = Button::new(
            "solve-start-over",
            tr!(language, "solve.exhausted.start_over"),
            ButtonKind::Primary,
        )
        .on_click(cx.listener(|view, _, _, cx| {
            view.dispatch(kingfisher_app::solve_puzzles::PuzzleAction::StartOver, cx)
        }))
        .render(cx);
        let change_filter = Button::new(
            "solve-change-filter",
            tr!(language, "solve.exhausted.change_filter"),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _, window, cx| {
            view.execute_command(CommandId::ChangeFilter, window, cx);
        }))
        .render(cx);
        div()
            .id("solve-exhausted")
            .debug_selector(|| "solve-exhausted".to_owned())
            .role(Role::Group)
            .aria_label(title.clone())
            .aria_description(description.clone())
            .flex()
            .items_center()
            .justify_center()
            .size_full()
            .min_w_0()
            .rounded(px(theme.radius.md))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel)
            .child(
                EmptyState::new("solve-exhausted-state", title, description)
                    .action(
                        div()
                            .id("solve-exhausted-actions")
                            .flex()
                            .items_center()
                            .gap(px(theme.spacing.sm))
                            .child(start_over)
                            .child(change_filter),
                    )
                    .render(cx),
            )
    }

    fn render_notices(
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
                "solve-error",
                solve_problem(language, error),
                "solve-error-dismiss",
                None,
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
                "solve-save-error",
                solve_problem(language, error),
                "solve-save-dismiss",
                Some(retry),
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

    fn render_error_alert(
        &self,
        id: &'static str,
        problem: super::translate_problems::PuzzleProblem,
        dismiss_id: &'static str,
        extra: Option<Stateful<Div>>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let aria = format!("{} {}", problem.message, problem.action);
        let dismiss = Button::new(
            dismiss_id,
            tr!(language, "common.dismiss"),
            ButtonKind::Quiet,
        )
        .on_click(cx.listener(|view, _, _, cx| {
            view.dispatch(
                kingfisher_app::solve_puzzles::PuzzleAction::DismissError,
                cx,
            );
        }))
        .render(cx);
        let text = div()
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .min_w_0()
            .child(
                div()
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.danger)
                    .child(problem.message),
            )
            .child(
                div()
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.text)
                    .child(problem.action),
            );
        let mut controls = div()
            .flex()
            .items_center()
            .gap(px(theme.spacing.xs))
            .child(dismiss);
        if let Some(extra) = extra {
            controls = controls.child(extra);
        }
        div()
            .id(id)
            .debug_selector(move || id.to_owned())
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
            .child(text)
            .child(controls)
    }
}

fn board_side_for(width: f32, height: f32, side: f32, stacked: bool, theme: &Theme) -> f32 {
    let outer = theme.spacing.sm * 4.0;
    if stacked {
        let by_width = width - outer;
        let by_height = (height * 0.55).max(220.0);
        by_width.min(by_height).clamp(200.0, 620.0)
    } else {
        let by_width = width - outer - side - theme.spacing.md;
        let by_height = height - outer;
        by_width.min(by_height).clamp(200.0, 680.0)
    }
}

fn update_bounds(
    slot: &Rc<RefCell<Option<gpui::Bounds<Pixels>>>>,
    bounds: gpui::Bounds<Pixels>,
) -> bool {
    let mut guard = slot.borrow_mut();
    let current = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let previous = guard.map(|old| (f32::from(old.size.width), f32::from(old.size.height)));
    *guard = Some(bounds);
    previous != Some(current)
}

fn exhausted_text(
    language: Language,
    snapshot: &PuzzleSnapshot,
    reason: EndReason,
) -> (String, String) {
    match reason {
        EndReason::NoMatchingPuzzles => {
            let filter = describe_filter(language, &snapshot.filter);
            (
                tr!(language, "solve.exhausted.no_match.title").to_owned(),
                tr_args!(language, "solve.exhausted.no_match.description", "filter" => filter),
            )
        }
        EndReason::AllShown => (
            tr!(language, "solve.exhausted.all_shown.title").to_owned(),
            tr!(language, "solve.exhausted.all_shown.description").to_owned(),
        ),
        EndReason::NotStarted | EndReason::FilterChanged => (
            tr!(language, "solve.exhausted.choose.title").to_owned(),
            tr!(language, "solve.exhausted.choose.description").to_owned(),
        ),
    }
}

pub(super) fn describe_filter(language: Language, filter: &PuzzleFilter) -> String {
    let range = format!("{}–{}", filter.range.min.value(), filter.range.max.value());
    let themes = if filter.themes.is_empty() {
        tr!(language, "solve.filter.no_themes").to_owned()
    } else {
        filter
            .themes
            .iter()
            .map(|theme| super::render_filter::theme_label(language, theme))
            .collect::<Vec<_>>()
            .join(", ")
    };
    tr_args!(
        language,
        "solve.filter.summary",
        "range" => range,
        "themes" => themes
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
