//! Saving decisions: conflict, encoding and close/quit dialogs.

use std::rc::Rc;

use crate::apply_theme::{Button, Theme};
use gpui::{
    App, Context, FocusHandle, Focusable, IntoElement, KeyDownEvent, Render, Role, SharedString,
    Stateful, Window, div, prelude::*, px,
};

mod choose_dialog;

pub use choose_dialog::{
    DialogChoice, DialogSpec, close_tab_spec, quit_spec, save_error_spec, session_write_failed_spec,
};

type ChoiceHandler = Rc<dyn Fn(&'static str, &mut App)>;

/// A modal decision dialog with labelled buttons and Escape to cancel.
pub struct DecisionDialogView {
    spec: Option<DialogSpec>,
    focus_handle: FocusHandle,
    preferred_focus: Option<FocusHandle>,
    handler: Option<ChoiceHandler>,
}

impl DecisionDialogView {
    /// Creates an empty dialog.
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            spec: None,
            focus_handle: cx.focus_handle().tab_stop(true),
            preferred_focus: None,
            handler: None,
        }
    }

    /// Sets the callback receiving the chosen id.
    pub fn set_event_handler(&mut self, handler: impl Fn(&'static str, &mut App) + 'static) {
        self.handler = Some(Rc::new(handler));
    }

    /// Shows a spec.
    pub fn show(&mut self, spec: DialogSpec, cx: &mut Context<Self>) {
        self.preferred_focus = spec.preferred.map(|_| cx.focus_handle().tab_stop(true));
        self.spec = Some(spec);
        cx.notify();
    }

    /// Hides the dialog.
    pub fn hide(&mut self, cx: &mut Context<Self>) {
        self.spec = None;
        self.preferred_focus = None;
        cx.notify();
    }

    /// The choice that currently owns the dialog focus, if any.
    pub fn preferred_choice(&self) -> Option<&'static str> {
        self.spec.as_ref().and_then(|spec| spec.preferred)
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
            .items_start()
            .justify_end()
            .gap(px(theme.spacing.sm));
        for item in &spec.choices {
            let id = item.id;
            let mut button =
                Button::new(format!("dialog-choice-{id}"), item.label.clone(), item.kind)
                    .on_click(cx.listener(move |view, _, _, cx| view.choose(id, cx)));
            if spec.preferred == Some(id)
                && let Some(handle) = &self.preferred_focus
            {
                button = button.track_focus(handle.clone());
            }
            let column = div()
                .flex()
                .flex_col()
                .items_end()
                .gap(px(theme.spacing.xs))
                .max_w(px(150.0))
                .child(button.render(cx));
            let column = if item.description.is_empty() {
                column
            } else {
                column.child(
                    div()
                        .id(gpui::SharedString::from(format!("dialog-explanation-{id}")))
                        .role(Role::Group)
                        .aria_label(item.description.clone())
                        .text_size(px(theme.text.xs))
                        .text_color(theme.palette.muted_text)
                        .child(item.description.clone()),
                )
            };
            row = row.child(column);
        }
        row
    }
}

impl Focusable for DecisionDialogView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.preferred_focus
            .clone()
            .unwrap_or_else(|| self.focus_handle.clone())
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
                    .id("decision-dialog-message")
                    .role(Role::Alert)
                    .aria_label(spec.message.clone())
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
            return div()
                .id("decision-dialog-hidden")
                .debug_selector(|| "decision-dialog-hidden".to_owned())
                .into_any_element();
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

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui::{
        Context, Entity, IntoElement, Render, TestAppContext, VisualTestContext, Window, div,
    };

    use super::*;
    use crate::apply_theme::{ThemeSettings, apply_theme};
    use crate::translate_text::Language;

    fn draw(visual: &mut VisualTestContext) {
        visual.update(|window, cx| {
            window.draw(cx).clear(cx);
            window.refresh();
        });
        visual.run_until_parked();
    }

    struct Host {
        dialog: Entity<DecisionDialogView>,
    }

    impl Render for Host {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(self.dialog.clone())
        }
    }

    #[gpui::test]
    async fn hidden_dialog_renders_focuses_and_handles_escape_itself(cx: &mut TestAppContext) {
        cx.update(|cx| apply_theme(cx, ThemeSettings::default(), false));
        let chosen = Rc::new(RefCell::new(Vec::new()));
        let chosen_handler = Rc::clone(&chosen);
        let (host, visual) = cx.add_window_view(|_, cx| {
            let dialog = cx.new(DecisionDialogView::new);
            let handler = Rc::clone(&chosen_handler);
            dialog.update(cx, |view, _| {
                view.set_event_handler(move |id, _| handler.borrow_mut().push(id));
            });
            Host { dialog }
        });
        visual.simulate_accessibility_activation();
        draw(visual);
        assert!(visual.debug_bounds("decision-dialog-hidden").is_some());
        let dialog = host.read_with(visual, |host, _| host.dialog.clone());
        dialog.update(visual, |view, cx| {
            view.choose("cancel", cx);
            assert!(!view.is_visible());
            assert_eq!(view.preferred_choice(), None);
            view.show(close_tab_spec(Language::English, "Game", None), cx);
        });
        visual.update(|window, cx| {
            dialog.update(cx, |view, cx| view.focus(window, cx));
        });
        draw(visual);
        assert!(visual.debug_bounds("decision-dialog").is_some());
        visual.simulate_keystrokes("escape");
        assert_eq!(chosen.borrow().as_slice(), &["cancel", "cancel"]);
        visual.simulate_keystrokes("x");
        assert_eq!(chosen.borrow().as_slice(), &["cancel", "cancel"]);
        dialog.update(visual, |view, cx| view.hide(cx));
        draw(visual);
        assert!(visual.debug_bounds("decision-dialog-hidden").is_some());
    }
}
