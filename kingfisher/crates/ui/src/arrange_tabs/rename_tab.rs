//! The dialog that gives a tab a name.

use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, Focusable, IntoElement, Render,
    Window, div, prelude::*, px,
};

use crate::apply_theme::{Button, ButtonKind, Dialog, Theme};
use crate::enter_text::TextInputView;
use crate::translate_text::{Language, tr};

/// Longest name; a tab shows only its beginning anyway.
const NAME_LENGTH: usize = 80;

/// What the user did in the dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenameEvent {
    /// Call the tab this; an empty name brings its own title back.
    Rename(String),
    /// Close the dialog.
    Cancel,
}

type EventHandler = Rc<dyn Fn(RenameEvent, &mut App)>;

/// Asks for the name of a tab.
pub struct RenameTabView {
    dialog: Entity<Dialog>,
    name: Entity<TextInputView>,
    handler: EventHandler,
}

impl RenameTabView {
    /// Creates the dialog with the current name selected, so typing replaces it.
    pub fn new(
        name: &str,
        handler: impl Fn(RenameEvent, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        let language = Language::current(cx);
        let handler: EventHandler = Rc::new(handler);
        let submit = Rc::clone(&handler);
        let input = cx.new(|cx| {
            let label = tr!(language, "tabs.rename.name");
            let mut input = TextInputView::new(cx, label, label, false)
                .with_max_length(NAME_LENGTH)
                .on_submit(move |name, _, app| submit(RenameEvent::Rename(name), app));
            input.set_text(name, cx);
            input.select_all(cx);
            input
        });
        let (view, close) = (cx.weak_entity(), Rc::clone(&handler));
        let dialog = cx.new(|cx| {
            Dialog::new(cx, "rename-tab", tr!(language, "tabs.rename.title"))
                .content(move |_, app| {
                    let body = view.update(app, |view, cx| view.render_body(cx));
                    body.unwrap_or_else(|_| div().into_any_element())
                })
                .on_close(move |_, app| close(RenameEvent::Cancel, app))
        });
        Self {
            dialog,
            name: input,
            handler,
        }
    }

    fn render_body(&self, cx: &mut Context<Self>) -> AnyElement {
        let (theme, language) = (Theme::current(cx), Language::current(cx));
        let cancel = tr!(language, "common.cancel");
        let cancel = Button::new("rename-tab-cancel", cancel, ButtonKind::Secondary)
            .on_click(cx.listener(|view, _, _, cx| (view.handler)(RenameEvent::Cancel, cx)))
            .render(cx);
        let rename = tr!(language, "tabs.rename");
        let rename = Button::new("rename-tab-apply", rename, ButtonKind::Primary)
            .on_click(cx.listener(|view, _, _, cx| {
                let name = view.name.read(cx).text();
                (view.handler)(RenameEvent::Rename(name), cx);
            }))
            .render(cx);
        div()
            .flex()
            .flex_col()
            .gap(px(theme.spacing.md))
            .w(px(380.0))
            .max_w_full()
            .child(self.name.clone())
            .child(
                div()
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "tabs.rename.hint")),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(theme.spacing.sm))
                    .child(cancel)
                    .child(rename),
            )
            .into_any_element()
    }
}

impl Focusable for RenameTabView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.name.read(cx).focus_handle(cx)
    }
}

impl Render for RenameTabView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.dialog.clone())
    }
}
