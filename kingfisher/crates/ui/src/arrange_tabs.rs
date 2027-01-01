//! The tab bar view: tabs, close and reopen, moving tabs and the new-tab actions.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    App, Bounds, ClickEvent, Context, Div, FocusHandle, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Render, Role, ScrollHandle, SharedString, Stateful,
    Window, canvas, div, prelude::*, px,
};
use kingfisher_app::arrange_tabs::{TabId, TabTitle};

mod name_tabs;
mod open_tab_menu;
mod rename_tab;
mod render_tab_mark;

pub(crate) use self::name_tabs::title_label;
use self::open_tab_menu::TabMenu;
pub use self::open_tab_menu::{CLOSE_TAB, RENAME_TAB};
pub use self::rename_tab::{RenameEvent, RenameTabView};
use self::render_tab_mark::tab_mark;
use crate::apply_theme::{Button, ButtonKind, Icon, Theme};
use crate::translate_text::{Language, tr};

const TAB_WIDTH: f32 = 176.0;
const TAB_HEIGHT: f32 = 34.0;

/// One tab shown in the bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabBarItem {
    /// Identity of the tab.
    pub id: TabId,
    /// Language-free title from the app.
    pub title: TabTitle,
    /// Whether the tab has unsaved work.
    pub unsaved: bool,
    /// Whether the tab's file needs attention.
    pub issue: bool,
    /// Whether the tab can be duplicated.
    pub can_copy: bool,
}

/// The visible state of the tab bar.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TabBarState {
    /// Tabs in display order.
    pub items: Vec<TabBarItem>,
    /// Active tab.
    pub active: Option<TabId>,
    /// Number of closed tabs available to reopen.
    pub closed_count: usize,
}

/// Something the user did in the tab bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabEvent {
    /// Activate a tab.
    Activate(TabId),
    /// Close a tab.
    Close(TabId),
    /// Close all tabs but one.
    CloseOthers(TabId),
    /// Give a tab a name.
    Rename(TabId),
    /// Open a copy of a tab beside it.
    Duplicate(TabId),
    /// Move a tab to a zero-based position.
    Reorder(TabId, usize),
    /// Open a new game tab.
    NewTab,
    /// Reopen the most recently closed tab.
    ReopenClosed,
}

type EventHandler = Rc<dyn Fn(TabEvent, &mut App)>;

/// The tab strip rendered above the active tab.
pub struct TabBarView {
    items: Vec<TabBarItem>,
    active: Option<TabId>,
    closed_count: usize,
    handler: Option<EventHandler>,
    drag: Option<TabId>,
    strip_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    tab_bounds: Rc<RefCell<HashMap<TabId, Bounds<Pixels>>>>,
    scroll: ScrollHandle,
    menu: Option<TabMenu>,
}

impl TabBarView {
    /// Creates an empty tab bar.
    pub fn new(_cx: &mut Context<Self>) -> Self {
        Self {
            items: Vec::new(),
            active: None,
            closed_count: 0,
            handler: None,
            drag: None,
            strip_bounds: Rc::new(RefCell::new(None)),
            tab_bounds: Rc::new(RefCell::new(HashMap::new())),
            scroll: ScrollHandle::new(),
            menu: None,
        }
    }

    /// Sets the callback receiving user actions.
    pub fn set_event_handler(&mut self, handler: impl Fn(TabEvent, &mut App) + 'static) {
        self.handler = Some(Rc::new(handler));
    }

    /// Replaces the shown tabs.
    pub fn set_state(&mut self, state: TabBarState, cx: &mut Context<Self>) {
        let shown = |view: &Self| {
            view.items
                .iter()
                .position(|item| Some(item.id) == view.active)
        };
        let before = shown(self);
        self.items = state.items;
        self.active = state.active;
        // The user may have scrolled on; only another tab comes into sight on its own.
        if let Some(index) = shown(self).filter(|index| Some(*index) != before) {
            self.scroll.scroll_to_item(index);
        }
        self.closed_count = state.closed_count;
        if self
            .drag
            .is_some_and(|id| !self.items.iter().any(|item| item.id == id))
        {
            self.drag = None;
        }
        cx.notify();
    }

    fn emit(&self, event: TabEvent, cx: &mut App) {
        if let Some(handler) = &self.handler {
            handler(event, cx);
        }
    }

    fn finish_drag(&mut self, _event: &MouseUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            cx.notify();
        }
    }

    fn move_drag(&mut self, event: &MouseMoveEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(dragged) = self.drag else {
            return;
        };
        if !event.dragging() {
            self.drag = None;
            cx.notify();
            return;
        }
        let Some(target) = self.target_index(event.position.x) else {
            return;
        };
        let Some(current) = self.items.iter().position(|item| item.id == dragged) else {
            return;
        };
        if target != current {
            self.emit(TabEvent::Reorder(dragged, target), cx);
        }
    }

    fn target_index(&self, x: Pixels) -> Option<usize> {
        let bounds = (*self.strip_bounds.borrow())?;
        let local = f32::from(x - bounds.origin.x);
        if local < 0.0 || self.items.is_empty() {
            return None;
        }
        let mut best = 0usize;
        let mut best_distance = f32::MAX;
        for (index, item) in self.items.iter().enumerate() {
            let center = self
                .tab_bounds
                .borrow()
                .get(&item.id)
                .map_or((index as f32 + 0.5) * TAB_WIDTH, |tab| {
                    f32::from(tab.origin.x - bounds.origin.x) + f32::from(tab.size.width) * 0.5
                });
            let distance = (local - center).abs();
            if distance < best_distance {
                best_distance = distance;
                best = index;
            }
        }
        Some(best)
    }

    fn render_tab(&self, item: &TabBarItem, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = item.id;
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let shell = self.tab_shell(item, cx);
        shell
            .child(self.tab_probe(id))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(title_label(language, &item.title)),
            )
            .children(tab_mark(item, language, theme))
            .child(self.tab_close(id, cx))
    }

    fn tab_shell(&self, item: &TabBarItem, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let selected = self.active == Some(item.id);
        let id = item.id;
        let debug_id = format!("tab-{id}");
        let (border, background, text) = tab_colors(theme, selected);
        div()
            .id(SharedString::from(debug_id.clone()))
            .debug_selector(move || debug_id)
            .relative()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(theme.spacing.xs))
            .w(px(TAB_WIDTH))
            .h(px(TAB_HEIGHT))
            .flex_none()
            .px(px(theme.spacing.sm))
            .rounded_t(px(theme.radius.sm))
            .border_b_2()
            .border_color(border)
            .bg(background)
            .text_color(text)
            .text_size(px(theme.text.sm))
            .cursor_pointer()
            .hover(|style| style.bg(theme.palette.panel_hover))
            .role(Role::Tab)
            .aria_label(title_label(Language::current(cx), &item.title))
            .aria_selected(selected)
            .on_click(cx.listener(move |view, event, _, cx| view.click_tab(id, event, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                    view.open_menu((id, event.position), window, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, _, _, cx| {
                    view.drag = Some(id);
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |view, _, _, cx| {
                    view.emit(TabEvent::Close(id), cx);
                }),
            )
    }

    /// One click shows a tab, a second one asks for its name.
    fn click_tab(&self, id: TabId, event: &ClickEvent, cx: &mut Context<Self>) {
        self.emit(TabEvent::Activate(id), cx);
        if event.click_count() == 2 {
            self.emit(TabEvent::Rename(id), cx);
        }
    }

    fn tab_probe(&self, id: TabId) -> impl IntoElement {
        let bounds_slot = Rc::clone(&self.tab_bounds);
        canvas(
            move |bounds, _, _| {
                bounds_slot.borrow_mut().insert(id, bounds);
            },
            |_, _, _, _| (),
        )
        .absolute()
        .inset_0()
        .size_full()
    }

    fn tab_close(&self, id: TabId, cx: &mut Context<Self>) -> Stateful<Div> {
        let language = Language::current(cx);
        Button::icon(
            format!("tab-close-{id}"),
            Icon::Close,
            tr!(language, "tabs.close"),
        )
        .on_click(cx.listener(move |view, _, _, cx| {
            cx.stop_propagation();
            view.emit(TabEvent::Close(id), cx);
        }))
        .render(cx)
    }
}

fn tab_colors(theme: Theme, selected: bool) -> (gpui::Rgba, gpui::Rgba, gpui::Rgba) {
    if selected {
        (
            theme.palette.accent,
            theme.palette.panel,
            theme.palette.text,
        )
    } else {
        (
            theme.palette.background,
            theme.palette.background,
            theme.palette.muted_text,
        )
    }
}

impl TabBarView {
    fn render_buttons(&self, cx: &mut Context<Self>) -> (Stateful<Div>, Stateful<Div>) {
        let language = Language::current(cx);
        let new_button = Button::new("tab-new", tr!(language, "tabs.new"), ButtonKind::Secondary)
            .on_click(cx.listener(|view, _, _, cx| view.emit(TabEvent::NewTab, cx)))
            .render(cx);
        let reopen = Button::new(
            "tab-reopen",
            tr!(language, "tabs.reopen"),
            ButtonKind::Quiet,
        )
        .disabled(self.closed_count == 0)
        .on_click(cx.listener(|view, _, _, cx| view.emit(TabEvent::ReopenClosed, cx)))
        .render(cx);
        (new_button, reopen)
    }

    fn render_strip(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let tabs = self
            .items
            .iter()
            .map(|item| self.render_tab(item, cx))
            .collect::<Vec<_>>();
        let strip_bounds = Rc::clone(&self.strip_bounds);
        let probe = canvas(
            move |bounds, _, _| {
                *strip_bounds.borrow_mut() = Some(bounds);
            },
            |_, _, _, _| (),
        )
        .absolute()
        .inset_0()
        .size_full();
        div()
            .id("tab-strip")
            .debug_selector(|| "tab-strip".to_owned())
            .relative()
            .flex()
            .items_center()
            .flex_1()
            .min_w_0()
            .h(px(TAB_HEIGHT))
            .overflow_x_scroll()
            .track_scroll(&self.scroll)
            .on_mouse_move(cx.listener(Self::move_drag))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::finish_drag))
            .children(tabs)
            .child(probe)
    }
}

impl Render for TabBarView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let (new_button, reopen) = self.render_buttons(cx);
        let strip = self.render_strip(cx);
        div()
            .id("tab-bar")
            .debug_selector(|| "tab-bar".to_owned())
            .role(Role::TabList)
            .aria_label(tr!(language, "tabs.label"))
            .flex()
            .items_center()
            .gap(px(theme.spacing.sm))
            .w_full()
            .px(px(theme.spacing.sm))
            .py(px(theme.spacing.xs))
            .border_b_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.background)
            .child(strip)
            .child(new_button)
            .child(reopen)
            .children(self.menu.as_ref().map(|menu| menu.view.clone()))
    }
}

impl gpui::Focusable for TabBarView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        cx.focus_handle()
    }
}
