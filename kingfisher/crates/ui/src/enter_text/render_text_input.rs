//! The GPUI text input view with selection, clipboard, undo and IME wiring.

use std::rc::Rc;

use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, FocusHandle, Focusable, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Render, Role,
    SharedString, Window, div, prelude::*, px,
};

use super::edit_field::TextEditor;
use super::read_positions::clamp_offset;
use super::render_text_element::{CachedLayout, TextInputElement};
use crate::apply_theme::Theme;

type ChangeHandler = Rc<dyn Fn(String, &mut App)>;
type SubmitHandler = Rc<dyn Fn(String, &mut Window, &mut App)>;

/// A single- or multi-line text input entity.
pub struct TextInputView {
    pub(super) editor: TextEditor,
    pub(super) focus_handle: FocusHandle,
    pub(super) placeholder: SharedString,
    pub(super) last_layout: Option<CachedLayout>,
    pub(super) last_bounds: Option<Bounds<Pixels>>,
    pub(super) scroll_x: f32,
    pub(super) prefix: SharedString,
    pub(super) aria_label: SharedString,
    pub(super) validation: Option<SharedString>,
    pub(super) on_change: Option<ChangeHandler>,
    pub(super) on_submit: Option<SubmitHandler>,
    pub(super) is_selecting: bool,
}

impl TextInputView {
    /// Creates an empty input for a placeholder and accessible label.
    pub fn new(
        cx: &mut Context<Self>,
        placeholder: impl Into<SharedString>,
        aria_label: impl Into<SharedString>,
        multiline: bool,
    ) -> Self {
        Self {
            editor: TextEditor::new(multiline),
            focus_handle: cx.focus_handle().tab_stop(true).tab_index(0),
            placeholder: placeholder.into(),
            last_layout: None,
            last_bounds: None,
            scroll_x: 0.0,
            prefix: SharedString::from(format!("text-input-{}", cx.entity_id())),
            aria_label: aria_label.into(),
            validation: None,
            on_change: None,
            on_submit: None,
            is_selecting: false,
        }
    }

    /// Sets the maximum number of grapheme clusters.
    pub fn with_max_length(mut self, max: usize) -> Self {
        self.editor.set_max_length(Some(max));
        self
    }

    /// Enables or disables editing.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.editor.set_disabled(disabled);
        let handle = self.focus_handle.clone();
        self.focus_handle = handle.tab_stop(!disabled);
        self
    }

    /// Shows a validation message below the input.
    pub fn with_validation(mut self, message: impl Into<SharedString>) -> Self {
        self.validation = Some(message.into());
        self
    }

    /// Sets the callback for text changes.
    pub fn on_change(mut self, handler: impl Fn(String, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    /// Sets the callback for Enter in single-line mode.
    pub fn on_submit(mut self, handler: impl Fn(String, &mut Window, &mut App) + 'static) -> Self {
        self.on_submit = Some(Rc::new(handler));
        self
    }

    /// The editor state.
    pub fn editor(&self) -> &TextEditor {
        &self.editor
    }

    /// The current text.
    pub fn text(&self) -> String {
        self.editor.text().to_owned()
    }

    /// Replaces the text quietly without firing the change callback.
    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.editor.set_text(text);
        cx.notify();
    }

    /// Moves keyboard focus to the field.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus_handle, cx);
    }

    /// Replaces the accessible label and uses it as the placeholder too.
    pub fn set_label(&mut self, label: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.aria_label = label.into();
        self.set_placeholder(self.aria_label.clone(), cx);
    }

    /// Replaces the placeholder text.
    pub fn set_placeholder(
        &mut self,
        placeholder: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.placeholder = placeholder.into();
        cx.notify();
    }

    /// Enables or disables editing after construction.
    pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
        self.editor.set_disabled(disabled);
        let handle = self.focus_handle.clone();
        self.focus_handle = handle.tab_stop(!disabled);
        cx.notify();
    }

    /// Replaces the validation message shown below the field.
    pub fn set_validation(&mut self, validation: Option<SharedString>, cx: &mut Context<Self>) {
        self.validation = validation;
        cx.notify();
    }

    pub(super) fn notify_text_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.notify_text_input_changed(&self.focus_handle);
        if let Some(handler) = self.on_change.clone() {
            handler(self.editor.text().to_owned(), cx);
        }
        cx.notify();
    }

    pub(super) fn after_edit(
        &mut self,
        changed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if changed {
            self.notify_text_changed(window, cx);
        } else {
            cx.notify();
        }
    }

    pub(super) fn after_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn undo_or_redo(&mut self, redo: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let changed = if redo {
            self.editor.redo()
        } else {
            self.editor.undo()
        };
        self.after_edit(changed, window, cx);
        true
    }

    pub(super) fn handle_shortcut(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match event.keystroke.key.as_str() {
            "a" => {
                self.editor.select_all();
                self.after_selection(window, cx);
                true
            }
            "c" => {
                if let Some(text) = self.editor.copy() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
                true
            }
            "x" => {
                if let Some(text) = self.editor.cut() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    self.after_edit(true, window, cx);
                }
                true
            }
            "v" => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    let changed = self.editor.paste(&text);
                    self.after_edit(changed, window, cx);
                }
                true
            }
            "z" if event.keystroke.modifiers.shift => self.undo_or_redo(true, window, cx),
            "z" => self.undo_or_redo(false, window, cx),
            "y" => self.undo_or_redo(true, window, cx),
            _ => false,
        }
    }

    pub(super) fn handle_movement(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = event.keystroke.key.as_str();
        let modifiers = event.keystroke.modifiers;
        let extend = modifiers.shift;
        let is_mac = cx.platform_info().is_mac();
        let word = if is_mac {
            modifiers.alt
        } else {
            modifiers.control
        };
        let line_cmd = is_mac && modifiers.platform;
        match key {
            "left" if line_cmd => self.editor.move_home(extend),
            "right" if line_cmd => self.editor.move_end(extend),
            "left" if word => self.editor.move_word_left(extend),
            "right" if word => self.editor.move_word_right(extend),
            "left" => self.editor.move_left(extend),
            "right" => self.editor.move_right(extend),
            "home" => self.editor.move_home(extend),
            "end" => self.editor.move_end(extend),
            "up" if self.editor.is_multiline() => self.editor.move_vertical(true, extend),
            "down" if self.editor.is_multiline() => self.editor.move_vertical(false, extend),
            _ => return false,
        }
        self.after_selection(window, cx);
        true
    }

    fn index_for_point(&self, point: Point<Pixels>) -> usize {
        let Some(cache) = self.last_layout.as_ref() else {
            return self.editor.cursor();
        };
        if cache.placeholder || cache.text != self.editor.text() {
            return 0;
        }
        let index = match cache.layout.index_for_position(point) {
            Ok(index) | Err(index) => index,
        };
        clamp_offset(self.editor.text(), index.min(self.editor.text().len()))
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editor.is_disabled() {
            return;
        }
        self.focus(window, cx);
        self.is_selecting = true;
        window.request_virtual_keyboard();
        let index = self.index_for_point(event.position);
        self.editor.select_to(index, event.modifiers.shift);
        self.after_selection(window, cx);
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.is_selecting {
            return;
        }
        let index = self.index_for_point(event.position);
        self.editor.select_to(index, true);
        self.after_selection(window, cx);
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.is_selecting = false;
        cx.notify();
    }
}

impl Focusable for TextInputView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TextInputView {
    fn render_field(
        &self,
        theme: Theme,
        focused: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let disabled = self.editor.is_disabled();
        let border = if self.validation.is_some() {
            theme.palette.danger
        } else {
            theme.palette.border
        };
        let input = TextInputElement { input: cx.entity() };
        div()
            .id(format!("{}-box", self.prefix))
            .flex()
            .items_center()
            .min_h(px(32.0))
            .min_w_0()
            .overflow_hidden()
            .px(px(theme.spacing.sm))
            .py(px(theme.spacing.xs))
            .rounded(px(theme.radius.sm))
            .border_1()
            .border_color(border)
            .bg(theme.palette.panel)
            .text_size(px(theme.text.md))
            .text_color(if disabled {
                theme.palette.muted_text
            } else {
                theme.palette.text
            })
            .cursor(if disabled {
                CursorStyle::Arrow
            } else {
                CursorStyle::IBeam
            })
            .when(focused, |mut field| {
                let style = std::mem::take(field.style());
                *field.style() = crate::apply_theme::apply_focus(style, &theme);
                field
            })
            .when(disabled, |element| element.opacity(0.55))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .child(input)
    }

    fn render_validation(&self, theme: Theme) -> Option<gpui::Stateful<gpui::Div>> {
        let message = self.validation.clone()?;
        Some(
            div()
                .id(format!("{}-validation", self.prefix))
                .role(Role::Alert)
                .aria_label(message.clone())
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.danger)
                .child(message),
        )
    }
}

impl Render for TextInputView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(cx);
        let role = if self.editor.is_multiline() {
            Role::MultilineTextInput
        } else {
            Role::TextInput
        };
        let field = self.render_field(theme, self.focus_handle.is_focused(window), cx);
        let validation = self.render_validation(theme);
        div()
            .id(format!("{}-root", self.prefix))
            .debug_selector(|| "text-input-root".to_owned())
            .role(role)
            .key_context("text_input")
            .aria_label(self.aria_label.clone())
            .aria_placeholder(self.placeholder.clone())
            .aria_value(self.editor.text().to_owned())
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .child(field)
            .children(validation)
    }
}
