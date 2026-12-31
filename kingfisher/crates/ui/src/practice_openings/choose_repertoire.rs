//! Choosing the repertoire to practise: a PGN file or one practised before.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{
    App, Context, Div, FocusHandle, Focusable, IntoElement, Render, Role, Stateful, Window, div,
    prelude::*, px,
};
use shakmaty::Color;

use crate::apply_theme::{Button, ButtonKind, Icon, ListRow, Theme};
use crate::report_problem::Problem;
use crate::report_problem::problem_box;
use crate::translate_text::{Language, tr, tr_args};

/// What the choice shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChooseRepertoireState {
    /// Repertoires practised before with the trained side, the last one first.
    pub recent: Vec<(PathBuf, Color)>,
    /// The file being opened.
    pub opening: Option<PathBuf>,
    /// Why the last choice could not be opened.
    pub problem: Option<Problem>,
}

/// What the user decided.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChooseRepertoireEvent {
    /// Ask for a PGN file.
    ChooseFile,
    /// Practise a repertoire from the list.
    Open(PathBuf),
    /// Take a repertoire off the list.
    Forget(PathBuf),
}

type EventHandler = Rc<dyn Fn(ChooseRepertoireEvent, &mut App)>;

/// The view that asks which repertoire to practise.
pub struct ChooseRepertoireView {
    state: ChooseRepertoireState,
    handler: EventHandler,
    focus_handle: FocusHandle,
}

impl ChooseRepertoireView {
    /// Creates the view; `handler` receives what the user decides.
    pub fn new(
        handler: impl Fn(ChooseRepertoireEvent, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            state: ChooseRepertoireState::default(),
            handler: Rc::new(handler),
            focus_handle: cx.focus_handle(),
        }
    }

    /// Replaces the visible state.
    pub fn set_state(&mut self, state: ChooseRepertoireState, cx: &mut Context<Self>) {
        self.state = state;
        cx.notify();
    }

    fn render_file_button(&self, language: Language, cx: &mut Context<Self>) -> Stateful<Div> {
        Button::new(
            "practice-choose-file",
            tr!(language, "practice.choose.file"),
            ButtonKind::Primary,
        )
        .on_click(cx.listener(|view, _, _, cx| {
            (view.handler)(ChooseRepertoireEvent::ChooseFile, cx);
        }))
        .render(cx)
    }

    fn render_recent(&self, language: Language, cx: &mut Context<Self>) -> Option<Div> {
        if self.state.recent.is_empty() {
            return None;
        }
        let theme = Theme::current(cx);
        let heading = div()
            .id("practice-recent-title")
            .role(Role::Heading)
            .aria_level(3)
            .aria_label(tr!(language, "practice.choose.recent"))
            .text_size(px(theme.text.sm))
            .text_color(theme.palette.muted_text)
            .child(tr!(language, "practice.choose.recent"));
        let rows = self.state.recent.iter().enumerate();
        let rows: Vec<Div> = rows
            .map(|(index, (path, color))| {
                let row = (index, path.as_path(), *color);
                Self::render_recent_row(row, language, cx)
            })
            .collect();
        let list = div()
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w(px(520.0))
            .max_w_full();
        Some(list.child(heading).children(rows))
    }

    fn render_recent_row(
        (index, path, color): (usize, &Path, Color),
        language: Language,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = Theme::current(cx);
        let side = match color {
            Color::White => tr!(language, "practice.color.white"),
            Color::Black => tr!(language, "practice.color.black"),
        };
        let name = path.to_string_lossy();
        let label = tr_args!(language, "practice.repertoire.label", "name" => name, "side" => side);
        let (open, forget) = (path.to_path_buf(), path.to_path_buf());
        let row = ListRow::new(format!("practice-recent-{index}"), label, false)
            .on_click(cx.listener(move |view, _, _, cx| {
                (view.handler)(ChooseRepertoireEvent::Open(open.clone()), cx);
            }))
            .render(cx);
        let forget_label = tr_args!(language, "practice.choose.forget", "name" => name);
        let button = Button::icon(
            format!("practice-forget-{index}"),
            Icon::Close,
            forget_label,
        )
        .on_click(cx.listener(move |view, _, _, cx| {
            (view.handler)(ChooseRepertoireEvent::Forget(forget.clone()), cx);
        }))
        .render(cx);
        div()
            .flex()
            .items_center()
            .gap(px(theme.spacing.xs))
            .child(div().flex_1().min_w_0().child(row))
            .child(button)
    }

    fn render_opening(&self, language: Language, theme: Theme) -> Option<Stateful<Div>> {
        let path = self.state.opening.as_ref()?;
        let name = path.to_string_lossy();
        let text = tr_args!(language, "practice.choose.opening", "name" => name);
        Some(
            div()
                .id("practice-opening")
                .debug_selector(|| "practice-opening".to_owned())
                .role(Role::Status)
                .aria_label(text.clone())
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.muted_text)
                .child(text),
        )
    }
}

impl Focusable for ChooseRepertoireView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ChooseRepertoireView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let title = tr!(language, "practice.choose.title");
        let problem = self.state.problem.as_ref();
        let problem = problem.map(|problem| {
            let notice = problem_box(cx, "practice-choose-problem", problem);
            div().w(px(520.0)).max_w_full().child(notice)
        });
        let file = self.render_file_button(language, cx);
        let recent = self.render_recent(language, cx);
        div()
            .id("choose-repertoire-view")
            .debug_selector(|| "choose-repertoire-view".to_owned())
            .role(Role::Group)
            .aria_label(title)
            .track_focus(&self.focus_handle)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(theme.spacing.lg))
            .size_full()
            .overflow_y_scroll()
            .p(px(theme.spacing.xl))
            .bg(theme.palette.background)
            .text_color(theme.palette.text)
            .child(div().text_size(px(theme.text.xl)).child(title))
            .child(
                div()
                    .max_w(px(520.0))
                    .text_center()
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "practice.choose.description")),
            )
            .children(problem)
            .child(file)
            .children(self.render_opening(language, theme))
            .children(recent)
    }
}
