//! One virtualised row of the move list.

use gpui::{
    AnyElement, Context, Div, KeyDownEvent, MouseButton, MouseDownEvent, Role, SharedString,
    Stateful, div, prelude::*, px,
};
use kingfisher_domain::game_tree::{Glyph, NodeId, Outcome};
use shakmaty::Color;

use super::build_notation_rows::{MoveCell, NotationRow, RowKind};
use super::{ContextMenuRequest, EditGameView};
use crate::apply_theme::Theme;
use crate::translate_text::{Language, tr, tr_args};
use crate::write_moves::shown_move;

/// Fixed height of every move-list row.
pub(crate) const ROW_HEIGHT: f32 = 28.0;

fn number_for(cell: &MoveCell, paired_second: bool) -> String {
    match (cell.side, paired_second) {
        (Color::White, _) => format!("{}.", cell.number),
        (Color::Black, true) => String::new(),
        (Color::Black, false) => format!("{}...", cell.number),
    }
}

fn cell_label(cell: &MoveCell, paired_second: bool) -> String {
    let number = number_for(cell, paired_second);
    let glyphs = glyph_text(&cell.glyphs);
    let text = if number.is_empty() {
        format!("{} {}", cell.san, glyphs)
    } else {
        format!("{number} {} {}", cell.san, glyphs)
    };
    text.trim().to_owned()
}

fn glyph_text(glyphs: &[Glyph]) -> String {
    glyphs
        .iter()
        .filter_map(|glyph| glyph.symbol())
        .collect::<Vec<_>>()
        .join("")
}

fn is_activation(event: &KeyDownEvent) -> bool {
    matches!(event.keystroke.key.as_str(), "enter" | "space")
        && !event.keystroke.modifiers.modified()
}

struct CellLook {
    node: NodeId,
    debug_id: String,
    aria: String,
    selected: bool,
}

impl EditGameView {
    pub(crate) fn render_notation_item(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        self.render_notation_row(index, cx)
            .map(IntoElement::into_any_element)
            .unwrap_or_else(|| div().id("edit-notation-row-empty").into_any_element())
    }

    fn render_notation_row(&self, index: usize, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let row = self.rows.get(index)?;
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let base = div()
            .id(format!("edit-notation-row-{index}"))
            .debug_selector(move || format!("edit-notation-row-{index}"))
            .w_full()
            .min_w_0()
            .flex()
            .pl(px(theme.spacing.sm + row.depth as f32 * theme.spacing.lg));
        Some(match &row.kind {
            RowKind::VariationStart => self.variation_start_row(base, row, cx),
            RowKind::Move { moves } => self.move_row(base, moves, cx),
            RowKind::Comment(text) => comment_row(base, text, language, theme),
            RowKind::Result(outcome) => result_row(base, *outcome, language, theme),
            RowKind::Unread(text) => unread_row(base, text, language, theme),
        })
    }

    fn variation_start_row(
        &self,
        base: Stateful<Div>,
        row: &NotationRow,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let language = Language::current(cx);
        let theme = Theme::current(cx);
        let Some(node) = row.node else {
            return base;
        };
        let collapsed = row.collapsed;
        let label = if collapsed {
            tr!(language, "edit.variation.expand")
        } else {
            tr!(language, "edit.variation.collapse")
        };
        let debug_id = format!("edit-variation-toggle-{node}");
        let toggle = div()
            .id(debug_id.clone())
            .debug_selector(move || debug_id)
            .role(Role::Button)
            .aria_label(label)
            .aria_expanded(!collapsed)
            .tab_index(0)
            .flex()
            .items_center()
            .justify_center()
            .size(px(22.0))
            .rounded(px(theme.radius.xs))
            .cursor_pointer()
            .text_color(theme.palette.muted_text)
            .focus_visible(move |style| crate::apply_theme::apply_focus(style, &theme))
            .on_click(cx.listener(move |view, _, _, cx| view.toggle_collapsed(node, cx)))
            .on_key_down(cx.listener(move |view, event: &KeyDownEvent, _, cx| {
                view.key_toggle_variation(node, event, cx);
            }))
            .child(if collapsed { "▸" } else { "▾" });
        base.h(px(theme.grow(ROW_HEIGHT)))
            .items_center()
            .flex_none()
            .child(toggle)
    }

    fn key_toggle_variation(&mut self, node: NodeId, event: &KeyDownEvent, cx: &mut Context<Self>) {
        if is_activation(event) {
            self.toggle_collapsed(node, cx);
        }
    }

    fn move_row(
        &self,
        base: Stateful<Div>,
        moves: &[MoveCell],
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let mut row = base
            .h(px(theme.grow(ROW_HEIGHT)))
            .flex_none()
            .items_center()
            .gap(px(theme.spacing.sm))
            .role(Role::Group);
        if let Some(first) = moves.first() {
            row = row.child(self.move_number_cell(first.node, number_for(first, false), cx));
        }
        for (index, cell) in moves.iter().enumerate() {
            row = row.child(self.move_cell(cell, index == 1, cx));
        }
        row
    }

    fn move_cell(
        &self,
        cell: &MoveCell,
        paired_second: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let selected = self
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.selected == cell.node);
        let label = cell_label(cell, paired_second);
        let aria = tr_args!(language, "edit.move.aria", "move" => label);
        let debug_id = format!("edit-move-{}", cell.node);
        let button = self.cell_base(
            CellLook {
                node: cell.node,
                debug_id,
                aria,
                selected,
            },
            theme,
            cx,
        );
        let button = match cell.side {
            Color::White => button.flex_none().w(px(theme.grow(80.0))),
            Color::Black => button.flex_1().min_w(px(0.0)),
        };
        cell_content(
            button,
            CellContent {
                cell,
                selected,
                text: shown_move(&cell.san, cx),
            },
            theme,
        )
    }

    fn move_number_cell(
        &self,
        node: NodeId,
        text: String,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let debug = format!("edit-move-number-{node}");
        div()
            .id(SharedString::from(debug.clone()))
            .debug_selector(move || debug)
            .flex_none()
            .w(px(theme.grow(34.0)))
            .text_size(px(theme.text.xs))
            .text_color(theme.palette.muted_text)
            .cursor_pointer()
            .on_click(cx.listener(move |view, _, window, cx| {
                view.select_node(node, window, cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                    let at = event.position;
                    view.open_context_menu(ContextMenuRequest { node, at }, window, cx);
                }),
            )
            .child(text)
    }

    fn cell_base(&self, look: CellLook, theme: Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let node = look.node;
        div()
            .id(look.debug_id.clone())
            .debug_selector(move || look.debug_id)
            .role(Role::Button)
            .aria_label(look.aria)
            .aria_selected(look.selected)
            .key_context("edit_move")
            .tab_index(0)
            .flex()
            .items_center()
            .gap(px(theme.spacing.xs))
            .px(px(theme.spacing.xs))
            .py(px(2.0))
            .rounded(px(theme.radius.xs))
            .cursor_pointer()
            .bg(if look.selected {
                theme.palette.current
            } else {
                theme.palette.panel
            })
            .text_size(px(theme.text.sm))
            .text_color(if look.selected {
                theme.palette.current_text
            } else {
                theme.palette.text
            })
            .focus_visible(move |style| crate::apply_theme::apply_focus(style, &theme))
            .hover(crate::apply_theme::hover_move(theme, look.selected))
            .on_click(cx.listener(move |view, _, window, cx| {
                view.select_node(node, window, cx);
            }))
            .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx| {
                if is_activation(event) {
                    view.select_node(node, window, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                    let at = event.position;
                    view.open_context_menu(ContextMenuRequest { node, at }, window, cx);
                }),
            )
    }
}

struct CellContent<'a> {
    cell: &'a MoveCell,
    selected: bool,
    text: String,
}

fn cell_content(
    mut button: Stateful<Div>,
    content: CellContent<'_>,
    theme: Theme,
) -> Stateful<Div> {
    let foreground = if content.selected {
        theme.palette.current_text
    } else {
        theme.palette.text
    };
    button = button.child(
        div()
            .flex_none()
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(foreground)
            .child(content.text),
    );
    let glyphs = glyph_text(&content.cell.glyphs);
    if glyphs.is_empty() {
        return button;
    }
    button.child(
        div()
            .flex_none()
            .text_color(if content.selected {
                theme.palette.current_text
            } else {
                theme.palette.accent_foreground
            })
            .child(glyphs),
    )
}

fn comment_row(base: Stateful<Div>, text: &str, language: Language, theme: Theme) -> Stateful<Div> {
    let aria = tr_args!(language, "edit.comment.aria", "text" => text);
    base.role(Role::ListItem)
        .debug_selector(|| "edit-notation-comment".to_owned())
        .aria_label(aria)
        .min_h(px(theme.grow(ROW_HEIGHT)))
        .flex_none()
        .items_start()
        .py(px(2.0))
        .text_size(px(theme.text.sm))
        .text_color(theme.palette.muted_text)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .pl(px(36.0))
                .pr(px(theme.spacing.sm))
                .whitespace_normal()
                .italic()
                .child(text.to_owned()),
        )
}

fn result_row(
    base: Stateful<Div>,
    outcome: Outcome,
    language: Language,
    theme: Theme,
) -> Stateful<Div> {
    let token = outcome.as_str();
    let label = tr_args!(language, "edit.result", "result" => token);
    base.debug_selector(|| "edit-notation-result".to_owned())
        .role(Role::Status)
        .aria_label(label.clone())
        .h(px(theme.grow(ROW_HEIGHT)))
        .flex_none()
        .items_center()
        .text_size(px(theme.text.sm))
        .text_color(theme.palette.muted_text)
        .child(
            div()
                .pl(px(36.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .whitespace_normal()
                .child(label),
        )
}

fn unread_row(base: Stateful<Div>, text: &str, language: Language, theme: Theme) -> Stateful<Div> {
    let label = tr_args!(language, "edit.unread.text", "text" => text);
    base.debug_selector(|| "edit-notation-unread".to_owned())
        .role(Role::Alert)
        .aria_label(label.clone())
        .min_h(px(theme.grow(ROW_HEIGHT)))
        .flex_none()
        .items_start()
        .py(px(2.0))
        .rounded(px(theme.radius.xs))
        .bg(theme.palette.danger_surface)
        .text_size(px(theme.text.sm))
        .text_color(theme.palette.danger)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .pl(px(theme.spacing.sm))
                .pr(px(theme.spacing.sm))
                .whitespace_normal()
                .child(label),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Keystroke, Modifiers};

    fn event(key: &str, modifiers: Modifiers) -> KeyDownEvent {
        KeyDownEvent {
            keystroke: Keystroke {
                modifiers,
                key: key.to_owned(),
                key_char: None,
            },
            is_held: false,
            prefer_character_input: false,
        }
    }

    #[test]
    fn activation_accepts_plain_enter_and_space_only() {
        assert!(is_activation(&event("enter", Modifiers::none())));
        assert!(is_activation(&event("space", Modifiers::none())));
        assert!(!is_activation(&event(
            "enter",
            Modifiers {
                shift: true,
                ..Modifiers::none()
            }
        )));
        assert!(!is_activation(&event("x", Modifiers::none())));
    }
}
