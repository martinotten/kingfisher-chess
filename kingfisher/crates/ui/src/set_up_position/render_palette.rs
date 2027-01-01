//! Palette, side to move, castling rights and en passant controls.

use gpui::{
    Context, IntoElement, MouseButton, MouseDownEvent, Role, Stateful, div, prelude::*, px,
};
use kingfisher_app::set_up_position::{SetupAction, SetupSnapshot};
use shakmaty::{CastlingSide, Color, Piece};

use super::SetupPositionView;
use super::translate_setup::{
    PALETTE, castle_label, en_passant_label, palette_label, piece_letter, side_label,
};
use crate::apply_theme::{Button, ButtonKind, Icon, Theme};
use crate::draw_board::{BoardDisplay, PieceSet, piece_picture};
use crate::translate_text::{Language, tr};

fn section_title(theme: Theme, slug: &'static str, title: &'static str) -> Stateful<gpui::Div> {
    let debug_id = format!("setup-{slug}-title");
    div()
        .id(debug_id.clone())
        .debug_selector(move || debug_id)
        .role(Role::Heading)
        .aria_level(3)
        .aria_label(title)
        .text_size(px(theme.text.sm))
        .text_color(theme.palette.muted_text)
        .child(title)
}

/// Pieces of one colour in the palette.
const PIECES_PER_COLOR: usize = 6;

impl SetupPositionView {
    pub(super) fn render_palette(
        &self,
        snapshot: &SetupSnapshot,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        // One row for each colour; the eraser ends the second row.
        let rows = PALETTE.split_at(PIECES_PER_COLOR);
        let grid = div()
            .id("setup-palette-grid")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .children([rows.0, rows.1].map(|options| {
                div().flex().flex_wrap().gap(px(theme.spacing.xs)).children(
                    options
                        .iter()
                        .map(|option| self.palette_item(snapshot, *option, cx)),
                )
            }));
        div()
            .id("setup-palette")
            .debug_selector(|| "setup-palette".to_owned())
            .role(Role::Group)
            .aria_label(tr!(language, "setup.pieces"))
            .tab_index(0)
            .track_focus(&self.palette_focus)
            .focus_visible(move |style| crate::apply_theme::apply_focus(style, &theme))
            .on_key_down(cx.listener(Self::on_palette_key))
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .child(section_title(
                theme,
                "pieces",
                tr!(language, "setup.pieces"),
            ))
            .child(grid)
    }

    fn palette_item(
        &self,
        snapshot: &SetupSnapshot,
        option: Option<Piece>,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let active = snapshot.brush == option;
        let label = palette_label(language, option);
        let debug_id = option.map_or_else(
            || "setup-erase".to_owned(),
            |piece| format!("setup-piece-{}", piece_letter(piece)),
        );
        div()
            .id(debug_id.clone())
            .debug_selector(move || debug_id)
            .role(Role::Button)
            .aria_label(label)
            .aria_selected(active)
            .flex()
            .items_center()
            .justify_center()
            .size(px(40.0))
            .rounded(px(theme.radius.sm))
            .border_2()
            .border_color(if active {
                theme.palette.accent
            } else {
                theme.palette.border
            })
            // Black pieces need the ground of the board to be seen in the dark theme.
            .bg(if option.is_some() {
                theme.palette.board_light
            } else {
                theme.palette.panel
            })
            .cursor_pointer()
            .hover(move |style| {
                if active {
                    style
                } else {
                    style.border_color(theme.palette.muted_text)
                }
            })
            .child(palette_symbol(
                option,
                BoardDisplay::current(cx).pieces,
                theme,
            ))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, _event: &MouseDownEvent, window, cx| {
                    view.on_palette_piece_down(option, window, cx);
                }),
            )
    }

    pub(super) fn render_side_to_move(
        &self,
        snapshot: &SetupSnapshot,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let mut row = div().flex().gap(px(theme.spacing.xs)).w_full();
        for (color, id) in [
            (Color::White, "setup-side-w"),
            (Color::Black, "setup-side-b"),
        ] {
            let active = snapshot.position.turn() == color;
            let kind = if active {
                ButtonKind::Chosen
            } else {
                ButtonKind::Secondary
            };
            let button = Button::new(id, side_label(language, color), kind)
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.dispatch(&SetupAction::SetTurn(color), cx);
                }))
                .render(cx)
                .aria_selected(active);
            row = row.child(button);
        }
        div()
            .id("setup-side-section")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .child(section_title(
                theme,
                "side-to-move",
                tr!(language, "setup.side_to_move"),
            ))
            .child(row)
    }

    pub(super) fn render_castling(
        &self,
        snapshot: &SetupSnapshot,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        // One row for each colour.
        let mut row = div().grid().grid_cols(2).gap(px(theme.spacing.xs)).w_full();
        for slot in snapshot.castling {
            let id = castling_id(slot.color, slot.side);
            let kind = if slot.enabled {
                ButtonKind::Chosen
            } else {
                ButtonKind::Secondary
            };
            let label = castle_label(language, slot.color, slot.side == CastlingSide::KingSide);
            let button = Button::new(id, label, kind)
                .disabled(slot.rook.is_none())
                .on_click(cx.listener(move |view, _, _, cx| {
                    let action = SetupAction::ToggleCastling {
                        color: slot.color,
                        side: slot.side,
                    };
                    view.dispatch(&action, cx);
                }))
                .render(cx)
                .w_full()
                .aria_selected(slot.enabled);
            row = row.child(button);
        }
        div()
            .id("setup-castling-section")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .child(section_title(
                theme,
                "castling",
                tr!(language, "setup.castling"),
            ))
            .child(row)
    }

    pub(super) fn render_en_passant(
        &self,
        snapshot: &SetupSnapshot,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let mut section = div()
            .id("setup-en-passant-section")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w(px(theme.grow(110.0)))
            .child(section_title(
                theme,
                "en-passant",
                tr!(language, "setup.en_passant"),
            ))
            .child(self.ep_trigger(en_passant_label(snapshot.ep_square), cx));
        if self.ep_open {
            section = section.child(self.render_ep_menu(snapshot, cx));
        }
        section
    }

    fn ep_trigger(&self, value: gpui::SharedString, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        div()
            .id("setup-en-passant-select")
            .debug_selector(|| "setup-en-passant-select".to_owned())
            .role(Role::ComboBox)
            .aria_label(tr!(language, "setup.en_passant"))
            .aria_expanded(self.ep_open)
            .tab_index(0)
            .flex()
            .items_center()
            .justify_between()
            .gap(px(theme.spacing.sm))
            .min_h(px(32.0))
            .px(px(theme.spacing.sm))
            .rounded(px(theme.radius.sm))
            .border_1()
            .border_color(if self.ep_open {
                theme.palette.accent
            } else {
                theme.palette.border
            })
            .bg(theme.palette.panel)
            .text_size(px(theme.text.sm))
            .cursor_pointer()
            .child(value)
            .child("▾")
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, _, _, cx| {
                    cx.stop_propagation();
                    view.ep_open = !view.ep_open;
                    cx.notify();
                }),
            )
    }

    fn render_ep_menu(
        &self,
        snapshot: &SetupSnapshot,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let mut menu = div()
            .id("setup-en-passant-menu")
            .debug_selector(|| "setup-en-passant-menu".to_owned())
            .role(Role::Menu)
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .p(px(theme.spacing.xs))
            .rounded(px(theme.radius.sm))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel);
        for option in &snapshot.ep_options {
            let option = *option;
            let label = en_passant_label(option).to_string();
            let debug_id = format!("setup-en-passant-option-{label}");
            let selected = snapshot.ep_square == option;
            let item = div()
                .id(debug_id.clone())
                .debug_selector(move || debug_id)
                .role(Role::MenuItem)
                .aria_label(label.clone())
                .aria_selected(selected)
                .flex()
                .items_center()
                .min_h(px(28.0))
                .px(px(theme.spacing.sm))
                .rounded(px(theme.radius.xs))
                .cursor_pointer()
                .text_size(px(theme.text.sm))
                .text_color(if selected {
                    theme.palette.selection_text
                } else {
                    theme.palette.text
                })
                .when(selected, |row| row.bg(theme.palette.selection))
                .hover(crate::apply_theme::hover_choice(theme, selected))
                .child(label)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |view, _, _, cx| {
                        cx.stop_propagation();
                        view.ep_open = false;
                        view.dispatch(&SetupAction::SetEnPassant(option), cx);
                    }),
                );
            menu = menu.child(item);
        }
        menu
    }
}

fn palette_symbol(option: Option<Piece>, set: PieceSet, theme: Theme) -> gpui::AnyElement {
    match option {
        Some(piece) => piece_picture(set, piece, 32.0).into_any_element(),
        None => div()
            .text_size(px(theme.text.lg))
            .text_color(theme.palette.text)
            .child(
                Icon::Close
                    .draw(theme.text.xl)
                    .text_color(theme.palette.text),
            )
            .into_any_element(),
    }
}

fn castling_id(color: Color, side: CastlingSide) -> &'static str {
    match (color, side) {
        (Color::White, CastlingSide::KingSide) => "setup-castle-K",
        (Color::White, CastlingSide::QueenSide) => "setup-castle-Q",
        (Color::Black, CastlingSide::KingSide) => "setup-castle-k",
        (Color::Black, CastlingSide::QueenSide) => "setup-castle-q",
    }
}
