//! Dialog frame with rebuilt content, a focus trap and Escape handling.

use std::rc::Rc;

use gpui::{
    AnyElement, App, ClickEvent, Context, Div, ElementId, FocusHandle, Focusable, IntoElement,
    KeyDownEvent, Render, Role, SharedString, Stateful, Window, div, prelude::*, px, relative,
};

use super::Theme;
use super::render_button::Button;
use super::render_control::focus_ring;
use crate::translate_text::Language;

type CloseHandler = Rc<dyn Fn(&mut Window, &mut App)>;
type ContentBuilder = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// A modal frame that rebuilds its content each frame, traps focus and closes on Escape.
pub struct Dialog {
    id: SharedString,
    title: SharedString,
    focus_handle: FocusHandle,
    on_close: Option<CloseHandler>,
    content: Option<ContentBuilder>,
    opener: Option<FocusHandle>,
}

impl Dialog {
    /// Creates an empty dialog with a title and accessible name.
    pub fn new(
        cx: &mut Context<Self>,
        id: impl Into<SharedString>,
        title: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            focus_handle: cx.focus_handle(),
            on_close: None,
            content: None,
            opener: None,
        }
    }

    /// Sets the close callback used by Escape and the close button.
    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }

    /// Sets the builder for the dialog body, called on every render.
    pub fn content(
        mut self,
        build: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        self.content = Some(Rc::new(build));
        self
    }

    /// Moves keyboard focus to the dialog and remembers the opener to restore it on close.
    pub fn focus(&mut self, window: &mut Window, cx: &mut App) {
        if let Some(current) = window.focused(cx)
            && current != self.focus_handle
            && !self.focus_handle.contains(&current, window)
        {
            self.opener = Some(current);
        }
        window.focus(&self.focus_handle, cx);
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(handler) = self.on_close.clone() {
            handler(window, cx);
        }
        self.restore_focus(window, cx);
    }

    fn restore_focus(&mut self, window: &mut Window, cx: &mut App) {
        if let Some(opener) = self.opener.take()
            && opener.is_rendered(window)
        {
            window.focus(&opener, cx);
        }
    }

    fn focus_first_inside(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus_handle, cx);
        window.focus_next(cx);
    }

    /// Walks the tab order once. It ends when the focus leaves the dialog or
    /// comes back to a control it has seen, so a lone dialog cannot loop forever.
    fn focus_last_inside(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus_handle, cx);
        let mut visited = vec![self.focus_handle.clone()];
        loop {
            window.focus_next(cx);
            let Some(focused) = window.focused(cx) else {
                break;
            };
            if visited.contains(&focused) || !self.focus_handle.contains(&focused, window) {
                break;
            }
            visited.push(focused);
        }
        if let Some(last) = visited.last() {
            window.focus(last, cx);
        }
    }

    fn trap_tab(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
        let shift = event.keystroke.modifiers.shift;
        if shift {
            window.focus_prev(cx);
        } else {
            window.focus_next(cx);
        }
        if self.focus_handle.contains_focused(window, cx) {
            return;
        }
        if shift {
            self.focus_last_inside(window, cx);
        } else {
            self.focus_first_inside(window, cx);
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => {
                cx.stop_propagation();
                self.close(window, cx);
            }
            "tab" => {
                cx.stop_propagation();
                self.trap_tab(event, window, cx);
            }
            _ => {}
        }
    }

    fn render_close(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let language = Language::current(cx);
        let label = crate::translate_text::tr!(language, "dialog.close");
        Button::icon(format!("{}-close", self.id), "×", label)
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.close(window, cx)))
            .render(cx)
    }

    fn render_header(&self, theme: Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let close = self.render_close(cx);
        div()
            .id((ElementId::from(self.id.clone()), "header"))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(theme.spacing.md))
            .child(
                div()
                    .id((ElementId::from(self.id.clone()), "title"))
                    .role(Role::Heading)
                    .aria_level(2)
                    .text_size(px(theme.text.lg))
                    .text_color(theme.palette.text)
                    .child(self.title.clone()),
            )
            .child(close)
    }
}

impl Focusable for Dialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for Dialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(cx);
        let header = self.render_header(theme, cx);
        let content = self.content.as_ref().map(|build| build(window, cx));
        div()
            .id((ElementId::from(self.id.clone()), "overlay"))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p(px(theme.spacing.xl))
            .bg(theme.palette.background.opacity(0.75))
            .child(
                div()
                    .id(self.id.clone())
                    .role(Role::Dialog)
                    .aria_label(self.title.clone())
                    .flex()
                    .flex_col()
                    .gap(px(theme.spacing.md))
                    .min_w(px(280.0))
                    .max_w(px(560.0))
                    .max_h(relative(0.9))
                    .p(px(theme.spacing.lg))
                    .rounded(px(theme.radius.md))
                    .border_1()
                    .border_color(theme.palette.border)
                    .bg(theme.palette.panel)
                    .text_color(theme.palette.text)
                    .track_focus(&self.focus_handle)
                    .focus(focus_ring(theme))
                    .on_key_down(cx.listener(Self::on_key_down))
                    .child(header)
                    .child(
                        div()
                            .id((ElementId::from(self.id.clone()), "body"))
                            .debug_selector(|| "dialog-body".to_owned())
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h(px(0.0))
                            .overflow_y_scroll()
                            .children(content),
                    ),
            )
    }
}
