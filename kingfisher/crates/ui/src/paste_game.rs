//! The dialog that takes a game as text: PGN, FEN or a link.

mod translate_errors;

use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, Focusable, IntoElement, Render,
    Role, SharedString, Window, div, prelude::*, px,
};
use kingfisher_app::paste_game::PasteError;

use crate::apply_theme::{Button, ButtonKind, Dialog, Theme};
use crate::enter_text::TextInputView;
use crate::report_problem::{Problem, problem_box};
use crate::translate_text::{Language, tr};

/// Height at which a long text starts to scroll.
const TEXT_HEIGHT: f32 = 220.0;

/// What the user did in the dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PasteEvent {
    /// Open what this text describes.
    Open(String),
    /// Close the dialog.
    Cancel,
}

type EventHandler = Rc<dyn Fn(PasteEvent, &mut App)>;

/// How far the last attempt came.
enum Progress {
    Waiting,
    Reading,
    Refused(Problem),
}

/// Asks for a game as text.
pub struct PasteGameView {
    dialog: Entity<Dialog>,
    text: Entity<TextInputView>,
    progress: Progress,
    handler: EventHandler,
}

impl PasteGameView {
    /// Creates the empty dialog, which tells `handler` what the user does.
    pub fn new(handler: impl Fn(PasteEvent, &mut App) + 'static, cx: &mut Context<Self>) -> Self {
        let language = Language::current(cx);
        let view = cx.weak_entity();
        let submit = view.clone();
        let text = cx.new(|cx| {
            let placeholder = tr!(language, "paste.text.placeholder");
            TextInputView::new(cx, placeholder, tr!(language, "paste.text"), true)
                .on_change(move |_, app| {
                    drop(view.update(app, |view, cx| view.set_progress(Progress::Waiting, cx)));
                })
                .on_submit(move |_, _, app| {
                    let submit = submit.clone();
                    app.defer(move |app| drop(submit.update(app, |view, cx| view.submit(cx))));
                })
        });
        let handler: EventHandler = Rc::new(handler);
        let (view, close) = (cx.weak_entity(), Rc::clone(&handler));
        let dialog = cx.new(|cx| {
            Dialog::new(cx, "paste-game", tr!(language, "paste.title"))
                .content(move |_, app| {
                    let body = view.update(app, |view, cx| view.render_body(cx));
                    body.unwrap_or_else(|_| div().into_any_element())
                })
                .on_close(move |_, app| close(PasteEvent::Cancel, app))
        });
        Self {
            dialog,
            text,
            progress: Progress::Waiting,
            handler,
        }
    }

    /// Opens `text` as if the user had entered it.
    pub fn open_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.text.update(cx, |field, cx| field.set_text(text, cx));
        self.submit(cx);
    }

    /// Says why the text leads to no game.
    pub fn refuse(&mut self, error: &PasteError, cx: &mut Context<Self>) {
        let problem = translate_errors::problem(Language::current(cx), error);
        self.set_progress(Progress::Refused(problem), cx);
    }

    fn set_progress(&mut self, progress: Progress, cx: &mut Context<Self>) {
        self.progress = progress;
        self.dialog.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    fn can_submit(&self, cx: &App) -> bool {
        let is_empty = self.text.read(cx).editor().text().trim().is_empty();
        !is_empty && !matches!(self.progress, Progress::Reading)
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        if self.can_submit(cx) {
            self.set_progress(Progress::Reading, cx);
            let text = self.text.read(cx).text();
            (self.handler)(PasteEvent::Open(text), cx);
        }
    }

    fn render_body(&self, cx: &mut Context<Self>) -> AnyElement {
        let (theme, language) = (Theme::current(cx), Language::current(cx));
        let hint = tr!(language, "paste.description");
        div()
            .flex()
            .flex_col()
            .gap(px(theme.spacing.md))
            .w(px(520.0))
            .max_w_full()
            .child(
                div()
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(hint),
            )
            .child(
                div()
                    .id("paste-game-text")
                    .debug_selector(|| "paste-game-text".to_owned())
                    .max_h(px(TEXT_HEIGHT))
                    .overflow_y_scroll()
                    .child(self.text.clone()),
            )
            .children(self.render_progress(theme, language, cx))
            .child(self.render_actions(theme, language, cx))
            .into_any_element()
    }

    fn render_progress(&self, theme: Theme, language: Language, cx: &App) -> Option<AnyElement> {
        let reading = match &self.progress {
            Progress::Waiting => return None,
            Progress::Refused(problem) => {
                return Some(problem_box(cx, "paste-game-problem", problem).into_any_element());
            }
            Progress::Reading => tr!(language, "paste.reading"),
        };
        let line = div()
            .id("paste-game-reading")
            .role(Role::Status)
            .aria_label(SharedString::from(reading))
            .text_size(px(theme.text.sm))
            .child(reading);
        Some(line.into_any_element())
    }

    fn render_actions(
        &self,
        theme: Theme,
        language: Language,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let cancel = tr!(language, "common.cancel");
        let cancel = Button::new("paste-game-cancel", cancel, ButtonKind::Secondary)
            .on_click(cx.listener(|view, _, _, cx| (view.handler)(PasteEvent::Cancel, cx)))
            .render(cx);
        let open = tr!(language, "paste.open");
        let open = Button::new("paste-game-open", open, ButtonKind::Primary)
            .disabled(!self.can_submit(cx))
            .on_click(cx.listener(|view, _, _, cx| view.submit(cx)))
            .render(cx);
        div()
            .flex()
            .justify_end()
            .gap(px(theme.spacing.sm))
            .child(cancel)
            .child(open)
    }
}

impl Focusable for PasteGameView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.text.read(cx).focus_handle(cx)
    }
}

impl Render for PasteGameView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.dialog.clone())
    }
}
