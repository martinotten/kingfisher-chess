//! Tab strip item.

use std::rc::Rc;

use gpui::{App, Div, Role, SharedString, Stateful, Window, div, prelude::*, px};

use super::Theme;
use super::render_control::{MIN_HIT_SIZE, focus_ring, is_activation};

type SelectHandler = Rc<dyn Fn(&mut Window, &mut App)>;

/// A keyboard-accessible tab in a tab strip.
pub struct TabStripItem {
    id: SharedString,
    label: SharedString,
    selected: bool,
    on_select: Option<SelectHandler>,
}

struct TabShape {
    id: SharedString,
    label: SharedString,
    selected: bool,
    theme: Theme,
}

fn style_tab(shape: TabShape) -> Stateful<Div> {
    let theme = shape.theme;
    let debug_id = shape.id.to_string();
    let text = if shape.selected {
        theme.palette.accent_foreground
    } else {
        theme.palette.muted_text
    };
    let bottom = if shape.selected {
        theme.palette.accent
    } else {
        theme.palette.panel
    };
    let background = if shape.selected {
        theme.palette.panel
    } else {
        theme.palette.background
    };
    div()
        .id(shape.id)
        .debug_selector(move || debug_id)
        .role(Role::Tab)
        .aria_label(shape.label.clone())
        .aria_selected(shape.selected)
        .flex()
        .items_center()
        .h(px(32.0_f32.max(MIN_HIT_SIZE)))
        .px(px(theme.spacing.md))
        .rounded_t(px(theme.radius.sm))
        .border_b_2()
        .border_color(bottom)
        .bg(background)
        .text_color(text)
        .text_size(px(theme.text.md))
        .tab_index(0)
        .focus(focus_ring(theme))
        .cursor_pointer()
        .hover(move |style| style.bg(theme.palette.panel_hover))
        .child(shape.label)
}

fn attach_select(element: Stateful<Div>, handler: Option<SelectHandler>) -> Stateful<Div> {
    let key_handler = handler.clone();
    element
        .on_key_down(move |event, window, cx| {
            if !is_activation(event) {
                return;
            }
            window.prevent_default();
            if let Some(handler) = &key_handler {
                handler(window, cx);
            }
        })
        .on_click(move |_, window, cx| {
            if let Some(handler) = &handler {
                handler(window, cx);
            }
        })
}

impl TabStripItem {
    /// Creates a tab item.
    pub fn new(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        selected: bool,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            selected,
            on_select: None,
        }
    }

    /// Sets the handler called when the tab is activated.
    pub fn on_select(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }

    /// Renders the tab using the current global theme.
    pub fn render(self, cx: &App) -> Stateful<Div> {
        let shape = TabShape {
            id: self.id,
            label: self.label,
            selected: self.selected,
            theme: Theme::current(cx),
        };
        attach_select(style_tab(shape), self.on_select)
    }
}

/// Creates a tab strip item builder.
pub fn tab_strip_item(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    selected: bool,
    on_select: impl Fn(&mut Window, &mut App) + 'static,
) -> TabStripItem {
    TabStripItem::new(id, label, selected).on_select(on_select)
}
