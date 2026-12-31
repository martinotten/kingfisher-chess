//! Select/menu control with keyboard navigation.

use std::rc::Rc;

use gpui::{
    App, Context, Div, ElementId, FocusHandle, Focusable, KeyDownEvent, Render, Role, SharedString,
    Stateful, Window, div, prelude::*, px,
};

use super::Theme;
use super::render_control::{MIN_HIT_SIZE, focus_ring};
use crate::translate_text::{Language, tr};

/// One option in a select menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectOption {
    /// Stable value of the option.
    pub value: SharedString,
    /// Visible and announced label.
    pub label: SharedString,
}

impl SelectOption {
    /// Creates an option.
    pub fn new(value: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
        }
    }
}

type SelectHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// A select control backed by a focusable entity.
pub struct Select {
    id: SharedString,
    label: SharedString,
    options: Vec<SelectOption>,
    selected: Option<usize>,
    active: usize,
    open: bool,
    placeholder: Option<SharedString>,
    focus_handle: FocusHandle,
    on_select: Option<SelectHandler>,
}

impl Select {
    /// Creates a closed select with no selected option.
    pub fn new(
        cx: &mut Context<Self>,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        options: Vec<SelectOption>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            options,
            selected: None,
            active: 0,
            open: false,
            placeholder: None,
            focus_handle: cx.focus_handle().tab_stop(true),
            on_select: None,
        }
    }

    /// Sets the placeholder shown while no option is selected.
    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    /// Sets the selected option index.
    pub fn selected(mut self, index: Option<usize>) -> Self {
        if index.is_some_and(|value| value < self.options.len()) {
            self.selected = index;
            self.active = index.unwrap_or(0);
        }
        self
    }

    /// Sets the handler called when an option is chosen.
    pub fn on_select(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }

    /// Whether the menu is currently open.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Moves keyboard focus to the select.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus_handle, cx);
    }

    fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = !self.open;
        self.active = self.selected.unwrap_or(0);
        self.focus(window, cx);
        cx.notify();
    }

    fn choose(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.options.len() {
            return;
        }
        self.selected = Some(index);
        self.open = false;
        cx.notify();
        if let Some(handler) = self.on_select.clone() {
            handler(index, window, cx);
        }
    }

    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let len = self.options.len();
        if len == 0 {
            return;
        }
        if !self.open {
            self.open = true;
            self.active = self.selected.unwrap_or(0);
        } else if forward {
            self.active = (self.active + 1) % len;
        } else {
            self.active = (self.active + len - 1) % len;
        }
        cx.notify();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "down" => self.step(true, cx),
            "up" => self.step(false, cx),
            "escape" if self.open => {
                self.open = false;
                cx.notify();
            }
            "enter" | "space" if self.open => {
                window.prevent_default();
                cx.stop_propagation();
                let index = self.active;
                self.choose(index, window, cx);
            }
            _ => {}
        }
    }

    fn has_selection(&self) -> bool {
        self.selected
            .is_some_and(|index| index < self.options.len())
    }

    fn current_label(&self, language: Language) -> SharedString {
        self.selected
            .and_then(|index| self.options.get(index))
            .map(|option| option.label.clone())
            .unwrap_or_else(|| {
                self.placeholder
                    .clone()
                    .unwrap_or_else(|| SharedString::from(tr!(language, "select.placeholder")))
            })
    }

    fn render_option(&self, index: usize, theme: Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let option = self.options.get(index).cloned();
        let debug_id = format!("{}-option-{index}", self.id);
        let label = option
            .as_ref()
            .map(|value| value.label.clone())
            .unwrap_or_default();
        let background = if index == self.active {
            theme.palette.panel_hover
        } else {
            theme.palette.panel
        };
        div()
            .id((self.id.clone(), index))
            .debug_selector(move || debug_id)
            .role(Role::MenuItem)
            .aria_label(label.clone())
            .aria_selected(self.selected == Some(index))
            .flex()
            .items_center()
            .min_h(px(32.0_f32.max(MIN_HIT_SIZE)))
            .px(px(theme.spacing.md))
            .rounded(px(theme.radius.xs))
            .bg(background)
            .text_color(if self.selected == Some(index) {
                theme.palette.accent_foreground
            } else {
                theme.palette.text
            })
            .text_size(px(theme.text.md))
            .hover(move |style| style.bg(theme.palette.panel_hover))
            .child(label)
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.choose(index, window, cx);
            }))
    }
}

impl Select {
    fn render_trigger(&self, theme: Theme, language: Language) -> Stateful<Div> {
        let label = self.current_label(language);
        div()
            .id((ElementId::from(self.id.clone()), "trigger"))
            .role(Role::Button)
            .aria_label(self.label.clone())
            .aria_value(label.clone())
            .flex()
            .items_center()
            .justify_between()
            .gap(px(theme.spacing.sm))
            .min_h(px(32.0_f32.max(MIN_HIT_SIZE)))
            .px(px(theme.spacing.md))
            .rounded(px(theme.radius.sm))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel)
            .text_color(if self.has_selection() {
                theme.palette.text
            } else {
                theme.palette.muted_text
            })
            .text_size(px(theme.text.md))
            .child(label)
            .child("▾")
    }

    fn render_menu(&self, theme: Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let options = (0..self.options.len())
            .map(|index| self.render_option(index, theme, cx))
            .collect::<Vec<_>>();
        div()
            .id((ElementId::from(self.id.clone()), "menu"))
            .role(Role::Menu)
            .flex()
            .flex_col()
            .p(px(theme.spacing.xs))
            .gap(px(theme.spacing.xs))
            .rounded(px(theme.radius.sm))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel)
            .children(options)
    }
}

impl Focusable for Select {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for Select {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let debug_id = self.id.to_string();
        let mut root = div()
            .id(self.id.clone())
            .debug_selector(move || debug_id)
            .role(Role::ComboBox)
            .aria_label(self.label.clone())
            .aria_expanded(self.open)
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .min_w(px(160.0))
            .track_focus(&self.focus_handle)
            .rounded(px(theme.radius.sm))
            .focus_visible(focus_ring(theme))
            .cursor_pointer()
            .child(self.render_trigger(theme, language))
            .on_click(cx.listener(|this, _, window, cx| this.toggle(window, cx)))
            .on_key_down(cx.listener(Self::on_key_down));
        if self.open {
            root = root.child(self.render_menu(theme, cx));
        }
        root
    }
}
