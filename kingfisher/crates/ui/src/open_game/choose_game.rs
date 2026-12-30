//! The virtualised chooser for files with several games.

use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, Div, FocusHandle, Focusable, IntoElement, KeyDownEvent,
    ListAlignment, ListSizingBehavior, ListState, Render, Role, Stateful, Window, div, list,
    prelude::*, px,
};

use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::translate_text::{Language, tr};

/// Height of one chooser row in pixels.
pub(super) const ROW_HEIGHT: f32 = 32.0;

/// One row in the game chooser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChooserRow {
    /// Main label, usually the game's players.
    pub label: String,
    /// Secondary text locating the game in its file.
    pub detail: String,
}

/// Something the user did in the chooser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChooserEvent {
    /// Choose the row at this index.
    Choose(usize),
    /// Close the chooser without choosing.
    Cancel,
}

type EventHandler = Rc<dyn Fn(ChooserEvent, &mut App)>;

/// A virtualised list of games to choose from.
pub struct GameChooserView {
    rows: Vec<ChooserRow>,
    list_state: ListState,
    selected: usize,
    focus_handle: FocusHandle,
    handler: Option<EventHandler>,
}

impl GameChooserView {
    /// Creates a chooser over `rows`.
    pub fn new(rows: Vec<ChooserRow>, cx: &mut Context<Self>) -> Self {
        let list_state = ListState::new(rows.len(), ListAlignment::Top, px(ROW_HEIGHT))
            .with_uniform_item_height(px(ROW_HEIGHT));
        Self {
            rows,
            list_state,
            selected: 0,
            focus_handle: cx.focus_handle().tab_stop(true),
            handler: None,
        }
    }

    /// Sets the callback receiving user actions.
    pub fn set_event_handler(&mut self, handler: impl Fn(ChooserEvent, &mut App) + 'static) {
        self.handler = Some(Rc::new(handler));
    }

    /// Number of game rows.
    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    /// Focuses the chooser list for keyboard use.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus_handle, cx);
    }

    fn emit(&self, event: ChooserEvent, cx: &mut App) {
        if let Some(handler) = &self.handler {
            handler(event, cx);
        }
    }

    fn choose(&self, index: usize, cx: &mut App) {
        if index < self.rows.len() {
            self.emit(ChooserEvent::Choose(index), cx);
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        match key {
            "escape" => {
                window.prevent_default();
                cx.stop_propagation();
                self.emit(ChooserEvent::Cancel, cx);
            }
            "enter" => {
                window.prevent_default();
                cx.stop_propagation();
                self.choose(self.selected, cx);
            }
            "up" => {
                window.prevent_default();
                cx.stop_propagation();
                self.move_selection(-1, cx);
            }
            "down" => {
                window.prevent_default();
                cx.stop_propagation();
                self.move_selection(1, cx);
            }
            "home" => {
                window.prevent_default();
                cx.stop_propagation();
                self.select(0, cx);
            }
            "end" => {
                window.prevent_default();
                cx.stop_propagation();
                if let Some(last) = self.rows.len().checked_sub(1) {
                    self.select(last, cx);
                }
            }
            _ => {}
        }
    }

    fn move_selection(&mut self, offset: isize, cx: &mut Context<Self>) {
        if self.rows.is_empty() {
            return;
        }
        let next = (self.selected as isize + offset)
            .clamp(0, self.rows.len().saturating_sub(1) as isize) as usize;
        self.select(next, cx);
    }

    fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.rows.len() {
            self.selected = index;
            self.list_state.scroll_to_reveal_item(index);
            cx.notify();
        }
    }

    fn render_row(&self, index: usize, theme: Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let selected = index == self.selected;
        let Some(row) = self.rows.get(index) else {
            return div().id("chooser-row-missing");
        };
        let debug_id = format!("chooser-row-{index}");
        div()
            .id(gpui::SharedString::from(debug_id.clone()))
            .debug_selector(move || debug_id)
            .role(Role::ListItem)
            .aria_label(row.label.clone())
            .aria_selected(selected)
            .flex()
            .items_center()
            .justify_between()
            .gap(px(theme.spacing.md))
            .w_full()
            .h(px(ROW_HEIGHT))
            .px(px(theme.spacing.sm))
            .rounded(px(theme.radius.xs))
            .border_1()
            .border_color(if selected {
                theme.palette.accent
            } else {
                theme.palette.panel
            })
            .bg(if selected {
                theme.palette.panel_hover
            } else {
                theme.palette.panel
            })
            .text_color(theme.palette.text)
            .text_size(px(theme.text.sm))
            .cursor_pointer()
            .on_click(cx.listener(move |view, _, _, cx| view.choose(index, cx)))
            .child(div().flex_1().min_w_0().truncate().child(row.label.clone()))
            .child(
                div()
                    .flex_none()
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(row.detail.clone()),
            )
    }

    fn render_list(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let rows = cx.processor(|view, index: usize, _, cx| {
            view.render_row(index, Theme::current(cx), cx)
                .into_any_element()
        });
        list(self.list_state.clone(), rows)
            .with_sizing_behavior(ListSizingBehavior::Infer)
            .size_full()
            .into_any_element()
    }
}

impl Focusable for GameChooserView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl GameChooserView {
    fn render_header(&self, language: Language, theme: Theme) -> Stateful<Div> {
        div()
            .id("chooser-heading")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .child(
                div()
                    .text_size(px(theme.text.lg))
                    .text_color(theme.palette.text)
                    .child(tr!(language, "choose.title")),
            )
            .child(
                div()
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "choose.description")),
            )
    }

    fn render_panel(&mut self, theme: Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let language = Language::current(cx);
        let list = self.render_list(cx);
        let cancel = Button::new(
            "chooser-cancel",
            tr!(language, "common.cancel"),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _, _, cx| view.emit(ChooserEvent::Cancel, cx)))
        .render(cx);
        div()
            .id("game-chooser")
            .debug_selector(|| "game-chooser".to_owned())
            .role(Role::Dialog)
            .aria_label(tr!(language, "choose.title"))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .flex()
            .flex_col()
            .gap(px(theme.spacing.md))
            .w(px(560.0))
            .max_w_full()
            .max_h(px(480.0))
            .p(px(theme.spacing.lg))
            .rounded(px(theme.radius.md))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel)
            .shadow_lg()
            .child(self.render_header(language, theme))
            .child(
                div()
                    .debug_selector(|| "chooser-list".to_owned())
                    .flex()
                    .flex_col()
                    .flex_1()
                    .h(px(240.0))
                    .min_w_0()
                    .child(list),
            )
            .child(div().flex().justify_end().child(cancel))
    }
}

impl Render for GameChooserView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(cx);
        let panel = self.render_panel(theme, cx);
        div()
            .id("game-chooser-overlay")
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p(px(theme.spacing.xl))
            .bg(theme.palette.background.opacity(0.75))
            .child(panel)
    }
}
