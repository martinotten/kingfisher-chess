//! Dialog frame with a focus trap and Escape handling.

use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, Div, ElementId, FocusHandle, Focusable, IntoElement, KeyDownEvent,
    Render, Role, SharedString, Stateful, Window, div, prelude::*, px,
};

use super::Theme;
use super::render_button::Button;
use super::render_control::focus_ring;
use crate::translate_text::Language;

type CloseHandler = Rc<dyn Fn(&mut Window, &mut App)>;

/// A modal frame that keeps keyboard focus inside and closes on Escape.
pub struct Dialog {
    id: SharedString,
    title: SharedString,
    focus_handle: FocusHandle,
    on_close: Option<CloseHandler>,
    children: Vec<AnyElement>,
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
            focus_handle: cx.focus_handle().tab_stop(true),
            on_close: None,
            children: Vec::new(),
        }
    }

    /// Sets the close callback used by Escape and the close button.
    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }

    /// Adds content inside the dialog body.
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }

    /// Moves keyboard focus to the dialog.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus_handle, cx);
    }

    fn close(&mut self, window: &mut Window, cx: &mut App) {
        if let Some(handler) = self.on_close.clone() {
            handler(window, cx);
        }
    }

    fn trap_tab(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
        if event.keystroke.modifiers.shift {
            window.focus_prev(cx);
        } else {
            window.focus_next(cx);
        }
        if !self.focus_handle.contains_focused(window, cx) {
            window.focus(&self.focus_handle, cx);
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
}

impl Focusable for Dialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Dialog {
    fn render_close(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let close_handler = self.on_close.clone();
        let language = Language::current(cx);
        let label = crate::translate_text::tr!(language, "dialog.close");
        Button::icon(format!("{}-close", self.id), "×", label)
            .on_click(move |_, window, cx| {
                if let Some(handler) = &close_handler {
                    handler(window, cx);
                }
            })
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

impl Render for Dialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(cx);
        let header = self.render_header(theme, cx);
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
                    .p(px(theme.spacing.lg))
                    .rounded(px(theme.radius.md))
                    .border_1()
                    .border_color(theme.palette.border)
                    .bg(theme.palette.panel)
                    .text_color(theme.palette.text)
                    .track_focus(&self.focus_handle)
                    .tab_index(0)
                    .focus(focus_ring(theme))
                    .on_key_down(cx.listener(Self::on_key_down))
                    .child(header)
                    .children(self.children.drain(..)),
            )
    }
}
