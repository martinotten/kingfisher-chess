//! The move context menu with mouse and keyboard activation.

use gpui::{
    AnchoredPositionMode, Context, Div, KeyDownEvent, MouseButton, Role, SharedString, Stateful,
    Window, anchored, div, point, prelude::*, px,
};

use super::{CommandId, ContextMenu, ContextMenuRequest, EditGameView};
use crate::apply_theme::Theme;
use crate::translate_text::{Language, tr};

const MENU_ITEMS: [CommandId; 13] = [
    CommandId::Promote,
    CommandId::MakeMain,
    CommandId::Delete,
    CommandId::Comment,
    CommandId::Glyph1,
    CommandId::Glyph2,
    CommandId::Glyph3,
    CommandId::Glyph4,
    CommandId::Glyph5,
    CommandId::Glyph6,
    CommandId::ClearShapes,
    CommandId::CopyPgn,
    CommandId::CopyFen,
];

#[derive(Clone, Copy)]
struct MenuItemShape {
    index: usize,
    id: CommandId,
    active: bool,
}

fn menu_item_colours(active: bool, theme: Theme) -> (gpui::Rgba, gpui::Rgba) {
    if active {
        (theme.palette.selection, theme.palette.selection_text)
    } else {
        (theme.palette.panel, theme.palette.text)
    }
}

fn menu_key_colour(active: bool, theme: Theme) -> gpui::Rgba {
    if active {
        theme.palette.selection_text
    } else {
        theme.palette.muted_text
    }
}

impl EditGameView {
    pub(crate) fn selected_row_menu_request(&self) -> Option<ContextMenuRequest> {
        let snapshot = self.snapshot.as_ref()?;
        let row = self.row_index.get(&snapshot.selected).copied()?;
        let bounds = self.list_state.bounds_for_item(row)?;
        let (x, y) = self.local_point(bounds.origin);
        Some(ContextMenuRequest {
            node: snapshot.selected,
            x,
            y,
        })
    }

    pub(crate) fn open_context_menu(
        &mut self,
        request: ContextMenuRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.context_menu = Some(ContextMenu {
            node: request.node,
            x: request.x.max(0.0),
            y: request.y.max(0.0),
            active: 0,
        });
        window.focus(&self.menu_focus, cx);
        cx.notify();
    }

    pub(crate) fn close_context_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.context_menu.take().is_some() {
            window.focus(&self.list_focus, cx);
            cx.notify();
        }
    }

    pub(super) fn handle_menu_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.context_menu.is_none() {
            return false;
        }
        let key = event.keystroke.key.as_str();
        let handled = match key {
            "escape" => {
                self.close_context_menu(window, cx);
                true
            }
            "up" => {
                self.step_menu(-1, cx);
                true
            }
            "down" => {
                self.step_menu(1, cx);
                true
            }
            "enter" | "space" if !event.keystroke.modifiers.modified() => {
                self.activate_active_menu_item(window, cx);
                true
            }
            _ => false,
        };
        if handled {
            window.prevent_default();
            cx.stop_propagation();
        }
        handled
    }

    pub(super) fn activate_active_menu_item(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(menu) = self.context_menu.as_ref() {
            let index = menu.active;
            self.activate_menu_item(index, window, cx);
        }
    }

    pub(super) fn step_menu(&mut self, offset: isize, cx: &mut Context<Self>) {
        let Some(menu) = self.context_menu.as_mut() else {
            return;
        };
        let len = MENU_ITEMS.len() as isize;
        menu.active = (menu.active as isize + offset).rem_euclid(len) as usize;
        cx.notify();
    }

    pub(super) fn activate_menu_item(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = MENU_ITEMS.get(index).copied() else {
            return;
        };
        let Some(menu) = self.context_menu.take() else {
            return;
        };
        let selected = self.snapshot.as_ref().map(|snapshot| snapshot.selected);
        if selected != Some(menu.node) {
            self.update_game(cx, |game| {
                let _ = game.go_to(menu.node);
            });
        }
        window.focus(&self.list_focus, cx);
        if id == CommandId::Comment {
            self.start_comment(window, cx);
            return;
        }
        cx.notify();
        self.execute_command(id, window, cx);
    }

    fn render_menu_item(&self, shape: MenuItemShape, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let entry = self.command_entry(shape.id, language, cx);
        let slug = super::build_commands::command_slug(shape.id);
        let (background, foreground) = menu_item_colours(shape.active, theme);
        let key_colour = menu_key_colour(shape.active, theme);
        let label = entry.name;
        let key = entry.key;
        let index = shape.index;
        let debug_id = format!("edit-menu-{slug}");
        div()
            .id(debug_id.clone())
            .debug_selector(move || debug_id)
            .role(Role::MenuItem)
            .aria_label(label)
            .aria_selected(shape.active)
            .tab_index(0)
            .flex()
            .items_center()
            .justify_between()
            .gap(px(theme.spacing.sm))
            .h(px(30.0))
            .px(px(theme.spacing.sm))
            .rounded(px(theme.radius.xs))
            .bg(background)
            .text_size(px(theme.text.sm))
            .text_color(foreground)
            .cursor_pointer()
            .hover(move |style| style.bg(theme.palette.panel_hover))
            .focus(move |style| crate::apply_theme::apply_focus(style, &theme))
            .on_click(cx.listener(move |view, _, window, cx| {
                view.activate_menu_item(index, window, cx);
            }))
            .child(div().whitespace_nowrap().child(label))
            .when(!key.is_empty(), |item| {
                let key_id = format!("edit-menu-key-{slug}");
                item.child(
                    div()
                        .id(SharedString::from(key_id.clone()))
                        .debug_selector(move || key_id)
                        .flex_none()
                        .text_color(key_colour)
                        .child(key),
                )
            })
    }

    pub(crate) fn render_context_menu(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let menu = *self.context_menu.as_ref()?;
        let language = Language::current(cx);
        let items: Vec<_> = MENU_ITEMS
            .iter()
            .copied()
            .enumerate()
            .map(|(index, id)| {
                let shape = MenuItemShape {
                    index,
                    id,
                    active: index == menu.active,
                };
                self.render_menu_item(shape, cx)
            })
            .collect();
        let theme = Theme::current(cx);
        let menu_box = self.menu_box(items, cx);
        Some(
            div()
                .id("edit-menu-layer")
                .debug_selector(|| "edit-menu-layer".to_owned())
                .role(Role::Group)
                .aria_label(tr!(language, "edit.menu.label"))
                .absolute()
                .inset_0()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|view, _, window, cx| {
                        cx.stop_propagation();
                        view.close_context_menu(window, cx);
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|view, _, window, cx| {
                        cx.stop_propagation();
                        view.close_context_menu(window, cx);
                    }),
                )
                .child(
                    anchored()
                        .position_mode(AnchoredPositionMode::Local)
                        .position(point(px(menu.x), px(menu.y)))
                        .snap_to_window_with_margin(px(theme.spacing.sm))
                        .child(menu_box),
                ),
        )
    }

    fn menu_box(&self, items: Vec<Stateful<Div>>, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        div()
            .id("edit-context-menu")
            .debug_selector(|| "edit-context-menu".to_owned())
            .role(Role::Menu)
            .track_focus(&self.menu_focus)
            .min_w(px(220.0))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .p(px(theme.spacing.xs))
            .rounded(px(theme.radius.sm))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .children(items)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_and_inactive_menu_items_use_distinct_colours() {
        let theme = Theme::default();
        assert_eq!(
            menu_item_colours(true, theme),
            (theme.palette.selection, theme.palette.selection_text)
        );
        assert_eq!(
            menu_item_colours(false, theme),
            (theme.palette.panel, theme.palette.text)
        );
        assert_eq!(menu_key_colour(true, theme), theme.palette.selection_text);
        assert_eq!(menu_key_colour(false, theme), theme.palette.muted_text);
        assert!(
            crate::apply_theme::contrast_ratio(
                menu_key_colour(true, theme),
                theme.palette.selection
            ) >= 4.5
        );
    }
}
