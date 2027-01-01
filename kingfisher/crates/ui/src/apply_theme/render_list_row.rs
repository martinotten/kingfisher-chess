//! List row.

use std::rc::Rc;

use gpui::{App, ClickEvent, Div, Role, SharedString, Stateful, Window, div, prelude::*, px};

use super::Theme;
use super::render_button::BUTTON_HEIGHT;
use super::render_control::{focus_ring, is_activation};

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A keyboard-accessible selectable list row.
pub struct ListRow {
    id: SharedString,
    label: SharedString,
    detail: Option<SharedString>,
    selected: bool,
    on_click: Option<ClickHandler>,
}

struct RowShape {
    id: SharedString,
    label: SharedString,
    detail: Option<SharedString>,
    selected: bool,
    theme: Theme,
}

fn style_row(shape: RowShape) -> Stateful<Div> {
    let theme = shape.theme;
    let debug_id = shape.id.to_string();
    let background = if shape.selected {
        theme.palette.panel_hover
    } else {
        theme.palette.panel
    };
    let border = if shape.selected {
        theme.palette.accent
    } else {
        background
    };
    let spoken = match &shape.detail {
        Some(detail) => SharedString::from(format!("{}, {detail}", shape.label)),
        None => shape.label.clone(),
    };
    let detail = shape.detail.map(|detail| render_detail(detail, theme));
    div()
        .id(shape.id)
        .debug_selector(move || debug_id)
        .role(Role::ListItem)
        .aria_label(spoken)
        .aria_selected(shape.selected)
        .flex()
        .items_center()
        .w_full()
        .min_h(px(theme.grow(BUTTON_HEIGHT)))
        .min_w_0()
        .py(px(theme.spacing.xs))
        .px(px(theme.spacing.md))
        .rounded(px(theme.radius.sm))
        .border_1()
        .border_color(border)
        .bg(background)
        .text_color(theme.palette.text)
        .text_size(px(theme.text.sm))
        .tab_index(0)
        .focus_visible(focus_ring(theme))
        .cursor_pointer()
        .hover(move |style| style.bg(theme.palette.panel_hover))
        .gap(px(theme.spacing.md))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .whitespace_normal()
                .child(shape.label),
        )
        .children(detail)
}

fn render_detail(detail: SharedString, theme: Theme) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        // Paths differ at their end.
        .text_ellipsis_start()
        .text_right()
        .text_size(px(theme.text.xs))
        .text_color(theme.palette.muted_text)
        .child(detail)
}

fn attach_row_click(element: Stateful<Div>, handler: Option<ClickHandler>) -> Stateful<Div> {
    let key_handler = handler.clone();
    element
        .on_key_down(move |event, window, cx| {
            if !is_activation(event) {
                return;
            }
            window.prevent_default();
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

impl ListRow {
    /// Creates a list row.
    pub fn new(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        selected: bool,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            detail: None,
            selected,
            on_click: None,
        }
    }

    /// Shows quieter text at the end of the row, such as where a file lies.
    pub(crate) fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// Sets the activation handler.
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    /// Renders the row using the current global theme.
    pub fn render(self, cx: &App) -> Stateful<Div> {
        let shape = RowShape {
            id: self.id,
            label: self.label,
            detail: self.detail,
            selected: self.selected,
            theme: Theme::current(cx),
        };
        attach_row_click(style_row(shape), self.on_click)
    }
}
