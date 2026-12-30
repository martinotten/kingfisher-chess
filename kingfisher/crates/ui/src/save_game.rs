//! Saving decisions: conflict, encoding and close/quit dialogs.

use std::rc::Rc;

use crate::apply_theme::{Button, Theme};
use gpui::{
    App, Context, FocusHandle, Focusable, IntoElement, KeyDownEvent, Render, Role, SharedString,
    Stateful, Window, div, prelude::*, px,
};

mod choose_dialog;

pub use choose_dialog::{DialogChoice, DialogSpec, close_tab_spec, quit_spec, save_error_spec};

type ChoiceHandler = Rc<dyn Fn(&'static str, &mut App)>;

/// A modal decision dialog with labelled buttons and Escape to cancel.
pub struct DecisionDialogView {
    spec: Option<DialogSpec>,
    focus_handle: FocusHandle,
    handler: Option<ChoiceHandler>,
}

impl DecisionDialogView {
    /// Creates an empty dialog.
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            spec: None,
            focus_handle: cx.focus_handle().tab_stop(true),
            handler: None,
        }
    }

    /// Sets the callback receiving the chosen id.
    pub fn set_event_handler(&mut self, handler: impl Fn(&'static str, &mut App) + 'static) {
        self.handler = Some(Rc::new(handler));
    }

    /// Shows a spec.
    pub fn show(&mut self, spec: DialogSpec, cx: &mut Context<Self>) {
        self.spec = Some(spec);
        cx.notify();
    }

    /// Hides the dialog.
    pub fn hide(&mut self, cx: &mut Context<Self>) {
        self.spec = None;
        cx.notify();
    }

    /// Whether a dialog is shown.
    pub fn is_visible(&self) -> bool {
        self.spec.is_some()
    }

    /// Focuses the dialog.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus_handle, cx);
    }

    fn choose(&self, id: &'static str, cx: &mut App) {
        if let Some(handler) = &self.handler {
            handler(id, cx);
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key.as_str() == "escape" {
            window.prevent_default();
            cx.stop_propagation();
            self.choose("cancel", cx);
        }
    }

    fn render_choices(
        &self,
        spec: &DialogSpec,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let mut row = div()
            .id("dialog-choices")
            .flex()
            .flex_row()
            .justify_end()
            .gap(px(theme.spacing.sm));
        for item in &spec.choices {
            let id = item.id;
            let button = Button::new(format!("dialog-choice-{id}"), item.label.clone(), item.kind)
                .on_click(cx.listener(move |view, _, _, cx| view.choose(id, cx)))
                .render(cx);
            row = row.child(button);
        }
        row
    }
}

impl Focusable for DecisionDialogView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl DecisionDialogView {
    fn render_panel(
        &self,
        spec: &DialogSpec,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let choices = self.render_choices(spec, theme, cx);
        div()
            .id("decision-dialog")
            .debug_selector(|| "decision-dialog".to_owned())
            .role(Role::Dialog)
            .aria_label(spec.title.clone())
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .flex()
            .flex_col()
            .gap(px(theme.spacing.md))
            .min_w(px(320.0))
            .max_w(px(520.0))
            .p(px(theme.spacing.lg))
            .rounded(px(theme.radius.md))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel)
            .text_color(theme.palette.text)
            .child(
                div()
                    .id(SharedString::from("decision-dialog-title"))
                    .role(Role::Heading)
                    .aria_level(2)
                    .text_size(px(theme.text.lg))
                    .child(spec.title.clone()),
            )
            .child(
                div()
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.text)
                    .child(spec.message.clone()),
            )
            .child(choices)
    }
}

impl Render for DecisionDialogView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(cx);
        let Some(spec) = self.spec.clone() else {
            return div().id("decision-dialog-hidden").into_any_element();
        };
        let panel = self.render_panel(&spec, theme, cx);
        div()
            .id("decision-dialog-overlay")
            .debug_selector(|| "decision-dialog-overlay".to_owned())
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p(px(theme.spacing.xl))
            .bg(theme.palette.background.opacity(0.75))
            .child(panel)
            .into_any_element()
    }
}
