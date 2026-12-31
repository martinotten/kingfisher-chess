//! Checkbox/toggle control.

use std::rc::Rc;

use gpui::{App, Div, Role, SharedString, Stateful, Toggled, Window, div, prelude::*, px};

use super::Theme;
use super::render_control::{MIN_HIT_SIZE, focus_ring, is_activation};

type ToggleHandler = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// A keyboard-accessible checkbox.
pub struct Checkbox {
    id: SharedString,
    label: SharedString,
    aria_label: Option<SharedString>,
    checked: bool,
    on_toggle: Option<ToggleHandler>,
}

struct CheckboxShape {
    id: SharedString,
    label: SharedString,
    aria_label: SharedString,
    checked: bool,
    theme: Theme,
}

fn box_mark(theme: &Theme, checked: bool) -> Div {
    let (background, text, mark) = if checked {
        (theme.palette.accent, theme.palette.accent_text, "✓")
    } else {
        (theme.palette.panel, theme.palette.panel, "")
    };
    div()
        .flex()
        .items_center()
        .justify_center()
        .size(px(18.0))
        .rounded(px(theme.radius.xs))
        .border_1()
        .border_color(theme.palette.accent)
        .bg(background)
        .text_color(text)
        .text_size(px(theme.text.xs))
        .child(mark)
}

fn style_checkbox(shape: CheckboxShape) -> Stateful<Div> {
    let theme = shape.theme;
    let debug_id = shape.id.to_string();
    let toggled = if shape.checked {
        Toggled::True
    } else {
        Toggled::False
    };
    div()
        .id(shape.id)
        .debug_selector(move || debug_id)
        .role(Role::CheckBox)
        .aria_label(shape.aria_label)
        .aria_toggled(toggled)
        .flex()
        .items_center()
        .gap(px(theme.spacing.sm))
        .min_h(px(MIN_HIT_SIZE))
        .py(px(theme.spacing.xs))
        .tab_index(0)
        .rounded(px(theme.radius.sm))
        .focus_visible(focus_ring(theme))
        .cursor_pointer()
        .child(box_mark(&theme, shape.checked))
        .when(!shape.label.is_empty(), |row| {
            row.child(
                div()
                    .text_size(px(theme.text.md))
                    .text_color(theme.palette.text)
                    .child(shape.label.clone()),
            )
        })
}

fn attach_toggle(
    element: Stateful<Div>,
    next: bool,
    handler: Option<ToggleHandler>,
) -> Stateful<Div> {
    let key_handler = handler.clone();
    element
        .on_key_down(move |event, window, cx| {
            if !is_activation(event) {
                return;
            }
            window.prevent_default();
            if let Some(handler) = &key_handler {
                handler(next, window, cx);
            }
        })
        .on_click(move |_, window, cx| {
            if let Some(handler) = &handler {
                handler(next, window, cx);
            }
        })
}

impl Checkbox {
    /// Creates a checkbox in the given state.
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>, checked: bool) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            aria_label: None,
            checked,
            on_toggle: None,
        }
    }

    /// Sets a separate accessible label when the visible label is hidden.
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.aria_label = Some(label.into());
        self
    }

    /// Sets the toggle handler that receives the new state.
    pub fn on_toggle(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }

    /// Renders the checkbox using the current global theme.
    pub fn render(self, cx: &App) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let shape = CheckboxShape {
            id: self.id,
            aria_label: self.aria_label.unwrap_or_else(|| self.label.clone()),
            label: self.label,
            checked: self.checked,
            theme,
        };
        attach_toggle(style_checkbox(shape), !self.checked, self.on_toggle)
    }
}

/// Creates a checkbox builder.
pub fn checkbox(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    checked: bool,
    on_toggle: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> Checkbox {
    Checkbox::new(id, label, checked).on_toggle(on_toggle)
}
