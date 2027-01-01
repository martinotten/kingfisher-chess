//! A menu of actions that opens at a point of the window.

use std::rc::Rc;

use gpui::{
    App, Context, DismissEvent, Div, EventEmitter, FocusHandle, Focusable, IntoElement,
    KeyDownEvent, Pixels, Point, Render, Role, SharedString, Stateful, Window, anchored, deferred,
    div, prelude::*, px,
};

use super::Theme;
use crate::translate_text::{Language, tr};

/// One entry of a menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuAction {
    /// Stable part of the element id.
    pub slug: &'static str,
    /// Visible name.
    pub label: &'static str,
    /// Key that does the same without the menu; empty when there is none.
    pub key: String,
    /// Whether the entry can be chosen now.
    pub enabled: bool,
}

type ChooseHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// The open menu. It takes the focus and gives it back when it is dismissed.
pub struct ActionMenu {
    prefix: &'static str,
    label: &'static str,
    actions: Vec<MenuAction>,
    at: Point<Pixels>,
    active: usize,
    focus: FocusHandle,
    previous_focus: Option<FocusHandle>,
    on_choose: ChooseHandler,
}

impl EventEmitter<DismissEvent> for ActionMenu {}

/// Where a menu opens and what it is called.
#[derive(Clone, Copy)]
pub struct MenuPlace {
    /// Start of every element id.
    pub prefix: &'static str,
    /// Accessible name.
    pub label: &'static str,
    /// Point of the window.
    pub at: Point<Pixels>,
}

impl ActionMenu {
    /// Opens a menu and moves the focus into it.
    ///
    /// The owner drops the menu when it emits [`DismissEvent`]; a chosen entry
    /// is told by its index after that.
    pub fn open(
        place: MenuPlace,
        actions: Vec<MenuAction>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle().tab_stop(true).tab_index(0);
        let previous_focus = window.focused(cx);
        window.focus(&focus, cx);
        // The click that opens a menu must not focus what lies under it.
        window.prevent_default();
        Self {
            prefix: place.prefix,
            label: place.label,
            actions,
            at: place.at,
            active: 0,
            focus,
            previous_focus,
            on_choose: Rc::new(|_, _, _| {}),
        }
    }

    /// Sets what happens with the index of a chosen entry.
    #[must_use]
    pub fn on_choose(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_choose = Rc::new(handler);
        self
    }

    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(previous) = self.previous_focus.take() {
            window.focus(&previous, cx);
        }
        cx.emit(DismissEvent);
    }

    fn choose(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if !self.actions.get(index).is_some_and(|entry| entry.enabled) {
            return;
        }
        self.dismiss(window, cx);
        let handler = Rc::clone(&self.on_choose);
        window.defer(cx, move |window, cx| handler(index, window, cx));
    }

    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let count = self.actions.len().max(1);
        let offset = if forward { 1 } else { count - 1 };
        self.active = (self.active + offset) % count;
        cx.notify();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modified = event.keystroke.modifiers.modified();
        match event.keystroke.key.as_str() {
            "escape" => self.dismiss(window, cx),
            "up" => self.step(false, cx),
            "down" => self.step(true, cx),
            "enter" | "space" if !modified => self.choose(self.active, window, cx),
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    fn render_entry(
        &self,
        index: usize,
        entry: &MenuAction,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let active = index == self.active;
        let colours = entry_colours(active, entry.enabled, theme);
        let debug_id = format!("{}-menu-{}", self.prefix, entry.slug);
        let row = div()
            .id(debug_id.clone())
            .debug_selector(move || debug_id)
            .role(Role::MenuItem)
            .aria_label(entry.label)
            .aria_selected(active)
            .flex()
            .items_center()
            .justify_between()
            .gap(px(theme.spacing.lg))
            .h(px(theme.grow(30.0)))
            .px(px(theme.spacing.sm))
            .rounded(px(theme.radius.xs))
            .bg(colours.background)
            .text_size(px(theme.text.sm))
            .text_color(colours.name)
            .child(div().whitespace_nowrap().child(entry.label));
        let row = if entry.enabled {
            row.cursor_pointer()
                .when(!active, |row| {
                    row.hover(move |style| style.bg(theme.palette.panel_hover))
                })
                .on_click(cx.listener(move |menu, _, window, cx| menu.choose(index, window, cx)))
        } else {
            row.aria_description(tr!(Language::current(cx), "common.disabled"))
        };
        row.when(!entry.key.is_empty(), |row| {
            let key_id = format!("{}-menu-key-{}", self.prefix, entry.slug);
            row.child(
                div()
                    .id(SharedString::from(key_id.clone()))
                    .debug_selector(move || key_id)
                    .flex_none()
                    .text_color(colours.key)
                    .child(entry.key.clone()),
            )
        })
    }
}

#[derive(Debug, PartialEq)]
struct EntryColours {
    background: gpui::Rgba,
    name: gpui::Rgba,
    key: gpui::Rgba,
}

fn entry_colours(active: bool, enabled: bool, theme: Theme) -> EntryColours {
    let palette = theme.palette;
    let (background, name, key) = match (active, enabled) {
        (true, true) => (
            palette.selection,
            palette.selection_text,
            palette.selection_text,
        ),
        (false, true) => (palette.panel, palette.text, palette.muted_text),
        (true, false) => (palette.panel_hover, palette.muted_text, palette.muted_text),
        (false, false) => (palette.panel, palette.muted_text, palette.muted_text),
    };
    EntryColours {
        background,
        name,
        key,
    }
}

impl Focusable for ActionMenu {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ActionMenu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(cx);
        let entries = self.actions.clone();
        let entries = entries
            .iter()
            .enumerate()
            .map(|(index, entry)| self.render_entry(index, entry, cx))
            .collect::<Vec<_>>();
        let debug_id = format!("{}-context-menu", self.prefix);
        let list = div()
            .id(debug_id.clone())
            .debug_selector(move || debug_id)
            .role(Role::Menu)
            .aria_label(self.label)
            .track_focus(&self.focus)
            .occlude()
            .min_w(px(220.0))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .p(px(theme.spacing.xs))
            .rounded(px(theme.radius.sm))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down_out(cx.listener(|menu, _, window, cx| menu.dismiss(window, cx)))
            .children(entries);
        deferred(
            anchored()
                .position(self.at)
                .snap_to_window_with_margin(px(theme.spacing.sm))
                .child(list),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::super::contrast_ratio;
    use super::*;

    #[test]
    fn every_entry_stays_readable_and_the_active_one_stands_out() {
        let theme = Theme::default();
        for (active, enabled) in [(true, true), (false, true), (true, false), (false, false)] {
            let colours = entry_colours(active, enabled, theme);
            assert!(contrast_ratio(colours.name, colours.background) >= 4.5);
            assert!(contrast_ratio(colours.key, colours.background) >= 4.5);
        }
        let backgrounds =
            |enabled| [true, false].map(|active| entry_colours(active, enabled, theme).background);
        for enabled in [true, false] {
            let [active, idle] = backgrounds(enabled);
            assert_ne!(active, idle);
        }
        let name = |enabled| entry_colours(false, enabled, theme).name;
        assert_ne!(name(true), name(false));
    }
}
