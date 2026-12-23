//! Board with a piece palette that edits a FEN placement, shared by the
//! position filter and the advanced search.

use super::fen_editor;
use super::mini_button;
use super::widgets::dimmed_text;
use crate::Workspace;
use crate::board::piece_path;
use crate::i18n::text as t;
use crate::theme;
use crate::ui::icon;
use ec_db::scoutfish::PIECES;
use gpui::{Context, Div, Role, Stateful, div, img, prelude::*, px};

/// What the user did in the editor.
#[derive(Clone, Copy)]
pub(super) enum FenEdit {
    Square(usize),
    /// A piece of the palette, or `None` for the eraser.
    Select(Option<char>),
    Start,
    Empty,
}

pub(super) struct FenWidget<'a, F> {
    /// Prefix of all element ids.
    pub(super) prefix: &'static str,
    pub(super) fen: &'a str,
    pub(super) selected: Option<char>,
    pub(super) on_edit: F,
}

/// Handler of the edits made in one [`FenWidget`].
pub(super) trait OnEdit:
    Fn(&mut Workspace, FenEdit, &mut Context<Workspace>) + Clone + 'static
{
}

impl<F> OnEdit for F where F: Fn(&mut Workspace, FenEdit, &mut Context<Workspace>) + Clone + 'static {}

impl Workspace {
    pub(super) fn fen_editor_widget(
        &self,
        widget: &FenWidget<impl OnEdit>,
        cx: &mut Context<Self>,
    ) -> Div {
        let palette = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(self.fen_palette_row(widget, false, cx))
            .child(self.fen_palette_row(widget, true, cx));
        let placement = widget.fen.split_whitespace().next().unwrap_or("");
        let invalid = !placement.is_empty() && !fen_editor::placement_is_valid(placement);
        let column = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(palette)
            .child(fen_controls(widget, cx))
            .when(invalid, |d| {
                let message = t("Invalid board pattern. Editing starts from an empty board.");
                d.child(dimmed_text(message).text_color(theme::danger()))
            });
        div()
            .flex()
            .items_start()
            .gap(px(10.))
            .child(self.fen_board(widget, cx))
            .child(column)
    }

    fn fen_board(&self, widget: &FenWidget<impl OnEdit>, cx: &mut Context<Self>) -> Div {
        let board_image = crate::board_images::background_path(&self.preferences.board_image);
        let mut board = div()
            .relative()
            .flex()
            .flex_col()
            .rounded(px(theme::RADIUS_SM))
            .border_1()
            .border_color(theme::border())
            .overflow_hidden()
            .flex_none();
        if let Some(path) = board_image {
            board = board.child(img(path).absolute().inset_0().size_full());
        }
        let pieces = fen_editor::board_from_fen(widget.fen);
        for (rank, pieces) in pieces.chunks(8).enumerate() {
            let mut row = div().flex();
            for (file, piece) in pieces.iter().enumerate() {
                row = row.child(self.fen_square((rank * 8 + file, *piece), widget, cx));
            }
            board = board.child(row);
        }
        board
    }

    fn fen_square(
        &self,
        (square, piece): (usize, Option<char>),
        widget: &FenWidget<impl OnEdit>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (light, dark) = self.theme.colors();
        let is_light = (square / 8 + square % 8).is_multiple_of(2);
        let color = if is_light { light } else { dark };
        let board_image = crate::board_images::background_path(&self.preferences.board_image);
        let on_edit = widget.on_edit.clone();
        let mut cell = empty_square(widget.prefix, square, color, board_image.is_some()).on_click(
            cx.listener(move |view, _, _, cx| on_edit(view, FenEdit::Square(square), cx)),
        );
        if let Some(piece) = piece {
            cell = cell.child(img(piece_path(self.piece_set(), piece)).size(px(26.)));
        }
        cell
    }

    fn fen_palette_row(
        &self,
        widget: &FenWidget<impl OnEdit>,
        white: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut row = div().flex().items_center().gap(px(3.));
        for piece in PIECES {
            let role = if white {
                piece.role.to_ascii_uppercase()
            } else {
                piece.role.to_ascii_lowercase()
            };
            let button = self.fen_palette_piece(widget, role, cx);
            row = row.child(button.aria_label(piece.label));
        }
        row
    }

    fn fen_palette_piece(
        &self,
        widget: &FenWidget<impl OnEdit>,
        role: char,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = format!("{}-piece-{role}", widget.prefix);
        let on_edit = widget.on_edit.clone();
        palette_button(id, widget.selected == Some(role))
            .size(px(30.))
            .child(img(piece_path(self.piece_set(), role)).size(px(24.)))
            .on_click(cx.listener(move |view, _, _, cx| {
                on_edit(view, FenEdit::Select(Some(role)), cx);
            }))
    }
}

/// An empty square. A board image already shows its color.
fn empty_square(prefix: &str, square: usize, color: u32, has_image: bool) -> Stateful<Div> {
    let id = format!("{prefix}-square-{square}");
    let debug = id.clone();
    div()
        .id(id)
        .debug_selector(move || debug)
        .role(Role::Button)
        .aria_label(crate::board::square(square))
        .tab_index(0)
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .size(px(30.))
        .cursor_pointer()
        .when(!has_image, |c| c.bg(gpui::rgb(color)))
        .hover(|s| {
            let s = s.border_1().border_color(theme::primary_5());
            if has_image {
                s.bg(gpui::rgb(theme::BLUE_5).opacity(0.25))
            } else {
                s
            }
        })
}

/// Frame of a palette piece or the eraser, highlighted while selected.
fn palette_button(id: String, active: bool) -> Stateful<Div> {
    let debug = id.clone();
    let (width, border, background) = if active {
        (2., theme::primary(), theme::primary_light())
    } else {
        (1., theme::border_subtle(), theme::surface())
    };
    div()
        .id(id)
        .debug_selector(move || debug)
        .role(Role::Button)
        .aria_selected(active)
        .tab_index(0)
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(theme::RADIUS_SM))
        .border(px(width))
        .border_color(border)
        .bg(background)
        .cursor_pointer()
        .hover(|s| s.bg(theme::surface_hover()))
}

/// Eraser and the buttons that set up the start position or an empty board.
fn fen_controls(widget: &FenWidget<impl OnEdit>, cx: &mut Context<Workspace>) -> Div {
    let prefix = widget.prefix;
    let [erase, start, empty] = std::array::from_fn(|_| widget.on_edit.clone());
    div()
        .flex()
        .items_center()
        .gap(px(4.))
        .child(
            palette_button(format!("{prefix}-erase"), widget.selected.is_none())
                .aria_label(t("Erase"))
                .h(px(26.))
                .px(px(7.))
                .child(icon("eraser", 14., theme::text()))
                .child(dimmed_text(t("Erase")).text_color(theme::text_bright()))
                .on_click(cx.listener(move |view, _, _, cx| {
                    erase(view, FenEdit::Select(None), cx);
                })),
        )
        .child(
            mini_button(
                t("Start").to_string(),
                format!("{prefix}-start"),
                false,
                false,
            )
            .on_click(cx.listener(move |view, _, _, cx| start(view, FenEdit::Start, cx))),
        )
        .child(
            mini_button(
                t("Empty").to_string(),
                format!("{prefix}-empty"),
                false,
                false,
            )
            .on_click(cx.listener(move |view, _, _, cx| empty(view, FenEdit::Empty, cx))),
        )
}
