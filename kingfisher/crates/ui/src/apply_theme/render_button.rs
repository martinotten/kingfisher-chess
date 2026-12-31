//! Buttons in the five visual kinds plus an icon-only button with a label.

use std::rc::Rc;

use gpui::{
    App, ClickEvent, Div, FocusHandle, Rgba, Role, SharedString, Stateful, Window, div, prelude::*,
    px,
};

use crate::translate_text::{Language, tr};

use super::Theme;
use super::render_control::{MIN_HIT_SIZE, focus_ring, is_activation};

/// The visual weight of a button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonKind {
    /// The main action on a surface.
    Primary,
    /// A normal action.
    Secondary,
    /// A low-emphasis action without a border.
    Quiet,
    /// A filled destructive confirmation action.
    Danger,
    /// A destructive action outside a confirmation, shown as danger text only.
    DangerQuiet,
}

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A keyboard-accessible button builder.
pub struct Button {
    id: SharedString,
    label: SharedString,
    kind: ButtonKind,
    icon: Option<SharedString>,
    on_click: Option<ClickHandler>,
    disabled: bool,
    hint: Option<SharedString>,
    focus: Option<FocusHandle>,
}

struct ButtonColors {
    background: Rgba,
    hover: Rgba,
    text: Rgba,
    border: Rgba,
}

struct ButtonShape {
    id: SharedString,
    label: SharedString,
    body: SharedString,
    is_icon: bool,
    disabled: bool,
    colors: ButtonColors,
    theme: Theme,
}

fn colours(theme: &Theme, kind: ButtonKind) -> ButtonColors {
    let palette = theme.palette;
    match kind {
        ButtonKind::Primary => ButtonColors {
            background: palette.accent,
            hover: palette.accent_hover,
            text: palette.accent_text,
            border: palette.accent,
        },
        ButtonKind::Secondary => ButtonColors {
            background: palette.panel,
            hover: palette.panel_hover,
            text: palette.text,
            border: palette.border,
        },
        ButtonKind::Quiet => ButtonColors {
            background: palette.panel,
            hover: palette.panel_hover,
            text: palette.text,
            border: palette.panel,
        },
        ButtonKind::Danger => ButtonColors {
            background: palette.danger,
            hover: palette.danger_hover,
            text: palette.danger_text,
            border: palette.danger,
        },
        ButtonKind::DangerQuiet => ButtonColors {
            background: palette.panel,
            hover: palette.danger_surface,
            text: palette.danger,
            border: palette.panel,
        },
    }
}

fn style_button(
    shape: ButtonShape,
    disabled_label: &'static str,
    hint: Option<SharedString>,
) -> Stateful<Div> {
    let theme = shape.theme;
    let colors = shape.colors;
    let disabled = shape.disabled;
    let hover = colors.hover;
    let debug_id = shape.id.to_string();
    let width = if shape.is_icon {
        32.0_f32.max(MIN_HIT_SIZE)
    } else {
        MIN_HIT_SIZE
    };
    let padding = if shape.is_icon {
        theme.spacing.sm
    } else {
        theme.spacing.md
    };
    let button = div()
        .id(shape.id)
        .debug_selector(move || debug_id)
        .role(Role::Button)
        .aria_label(shape.label)
        .flex()
        .items_center()
        .justify_center()
        .h(px(32.0_f32.max(MIN_HIT_SIZE)))
        .min_w(px(width))
        .px(px(padding))
        .rounded(px(theme.radius.sm))
        .border_1()
        .border_color(colors.border)
        .bg(colors.background)
        .text_color(colors.text)
        .text_size(px(theme.text.md))
        .tab_index(0)
        .focus(focus_ring(theme));
    let button = if disabled {
        button
            .bg(theme.palette.panel)
            .border_color(theme.palette.panel)
            .text_color(theme.palette.muted_text)
            .aria_description(hint.unwrap_or_else(|| disabled_label.into()))
    } else {
        button
            .cursor_pointer()
            .hover(move |style| style.bg(hover).border_color(hover))
    };
    button.child(shape.body)
}

fn attach_handler(element: Stateful<Div>, handler: Option<ClickHandler>) -> Stateful<Div> {
    let key_handler = handler.clone();
    element
        .on_key_down(move |event, window, cx| {
            if !is_activation(event) {
                return;
            }
            window.prevent_default();
            cx.stop_propagation();
            if let Some(handler) = &key_handler {
                handler(&ClickEvent::default(), window, cx);
            }
        })
        .on_click(move |event, window, cx| {
            if let Some(handler) = &handler {
                handler(event, window, cx);
            }
        })
}

impl Button {
    /// Creates a text button with an id and accessible label.
    pub fn new(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        kind: ButtonKind,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            kind,
            icon: None,
            on_click: None,
            disabled: false,
            hint: None,
            focus: None,
        }
    }

    /// Creates an icon-only button whose symbol is separate from its accessible label.
    pub fn icon(
        id: impl Into<SharedString>,
        symbol: impl Into<SharedString>,
        label: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            kind: ButtonKind::Quiet,
            icon: Some(symbol.into()),
            on_click: None,
            disabled: false,
            hint: None,
            focus: None,
        }
    }

    /// Focuses this button through `handle` instead of the default tab order handle.
    pub fn track_focus(mut self, handle: FocusHandle) -> Self {
        self.focus = Some(handle);
        self
    }

    /// Sets the click handler.
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    /// Makes the button visibly and functionally disabled.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Sets an accessible explanation shown while the button is disabled.
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// Renders the button using the current global theme.
    pub fn render(self, cx: &App) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let colors = colours(&theme, self.kind);
        let is_icon = self.icon.is_some();
        let body = self.icon.unwrap_or_else(|| self.label.clone());
        let disabled = self.disabled;
        let focus = self.focus;
        let shape = ButtonShape {
            id: self.id,
            label: self.label,
            body,
            is_icon,
            disabled,
            colors,
            theme,
        };
        let mut element = style_button(shape, tr!(language, "common.disabled"), self.hint);
        if let Some(handle) = focus {
            element = element.track_focus(&handle);
        }
        if disabled {
            element
        } else {
            attach_handler(element, self.on_click)
        }
    }
}

/// Creates a button in one of the visual kinds.
pub fn button(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    kind: ButtonKind,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    Button::new(id, label, kind).on_click(on_click)
}

/// Creates an icon-only button with an accessible label.
pub fn icon_button(
    id: impl Into<SharedString>,
    symbol: impl Into<SharedString>,
    label: impl Into<SharedString>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    Button::icon(id, symbol, label).on_click(on_click)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_danger_uses_danger_text_without_a_filled_background() {
        let theme = Theme::default();
        let quiet = colours(&theme, ButtonKind::DangerQuiet);
        let danger = colours(&theme, ButtonKind::Danger);
        assert_eq!(quiet.text, theme.palette.danger);
        assert_eq!(quiet.background, theme.palette.panel);
        assert_eq!(quiet.border, theme.palette.panel);
        assert_eq!(quiet.hover, theme.palette.danger_surface);
        assert_ne!(quiet.background, danger.background);
        assert_eq!(danger.background, theme.palette.danger);
    }
}
