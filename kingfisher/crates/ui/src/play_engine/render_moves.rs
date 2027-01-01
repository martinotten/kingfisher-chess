//! The virtualised move list with paired full-move rows and the last row highlighted.

use gpui::{
    AnyElement, Context, Div, FontWeight, IntoElement, Role, SharedString, Stateful, div, list,
    prelude::*, px,
};
use kingfisher_app::play_engine::{GameSnapshot, PlayScreen};

use super::PlayEngineView;
use crate::apply_theme::Theme;
use crate::translate_text::{Language, tr, tr_args};
use crate::write_moves::PieceNames;

const MOVE_ROW_HEIGHT: f32 = 28.0;

impl PlayEngineView {
    pub(super) fn render_moves(
        &self,
        game: &GameSnapshot,
        stacked: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let header = tr!(language, "play.moves.title");
        let area = div()
            .id("play-moves-area")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .min_w(px(0.0))
            .child(
                div()
                    .id("play-moves-heading")
                    .role(Role::Heading)
                    .aria_level(3)
                    .aria_label(header)
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(header),
            );
        if game.moves.is_empty() {
            let empty = tr!(language, "play.moves.empty");
            return area.child(
                div()
                    .id("play-moves-empty")
                    .debug_selector(|| "play-moves-empty".to_owned())
                    .role(Role::Status)
                    .aria_label(empty)
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(empty),
            );
        }
        let rows = cx.processor(|view, index: usize, _, cx| view.render_move_row(index, cx));
        let list_box = div()
            .id("play-moves-box")
            .debug_selector(|| "play-moves-box".to_owned())
            .relative()
            .flex()
            .w_full()
            .min_w(px(0.0));
        let list_box = if stacked {
            list_box.h(px(theme.grow(112.0))).flex_none()
        } else {
            list_box.flex_1().min_h(px(theme.grow(120.0)))
        };
        area.child(list_box.child(list(self.list_state.clone(), rows).size_full()))
    }

    pub(super) fn render_move_row(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let Some(snapshot) = self.snapshot.as_ref() else {
            return div().id("play-move-missing").into_any_element();
        };
        let PlayScreen::Game(_) = &snapshot.screen else {
            return div().id("play-move-missing").into_any_element();
        };
        let Some(row) = self.move_rows.get(index) else {
            return div().id("play-move-missing").into_any_element();
        };
        let current = index + 1 == self.move_rows.len();
        let style = MoveStyle {
            names: PieceNames::current(cx),
            theme,
            language,
        };
        move_row(row, index, current, style)
    }
}

fn row_label(row: &super::MoveRow, language: Language) -> String {
    let number = row.number.to_string();
    match (&row.white, &row.black) {
        (Some(white), Some(black)) => tr_args!(
            language,
            "play.move.pair",
            "number" => number,
            "white" => white.clone(),
            "black" => black.clone()
        ),
        (Some(white), None) => tr_args!(
            language,
            "play.move.pair_white",
            "number" => number,
            "white" => white.clone()
        ),
        (None, Some(black)) => tr_args!(
            language,
            "play.move.pair_black",
            "number" => number,
            "black" => black.clone()
        ),
        (None, None) => String::new(),
    }
}

#[derive(Clone, Copy)]
struct MoveStyle {
    names: PieceNames,
    theme: Theme,
    language: Language,
}

fn move_number(row: &super::MoveRow) -> String {
    if row.white.is_none() && row.black.is_some() {
        format!("{}...", row.number)
    } else {
        format!("{}.", row.number)
    }
}

fn move_number_cell(debug_id: String, text: String, theme: Theme) -> Stateful<Div> {
    let debug = debug_id.clone();
    div()
        .id(SharedString::from(debug_id))
        .debug_selector(move || debug)
        .role(Role::Label)
        .aria_label(text.clone())
        .flex_none()
        .w(px(theme.grow(34.0)))
        .text_size(px(theme.text.xs))
        .text_color(theme.palette.muted_text)
        .child(text)
}

fn move_text_cell(
    debug_id: String,
    text: &str,
    fixed_width: Option<f32>,
    theme: Theme,
) -> Stateful<Div> {
    let debug = debug_id.clone();
    let cell = div()
        .id(SharedString::from(debug_id))
        .debug_selector(move || debug)
        .min_w(px(0.0))
        .truncate()
        .text_size(px(theme.text.sm))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.palette.text)
        .child(text.to_owned());
    match fixed_width {
        Some(width) => cell.flex_none().w(px(theme.grow(width))),
        None => cell.flex_1(),
    }
}

fn move_row_shell(debug_id: &str, aria: String, current: bool, theme: Theme) -> Stateful<Div> {
    let debug = debug_id.to_owned();
    let background = if current {
        theme.palette.panel_hover
    } else {
        theme.palette.panel
    };
    let border = if current {
        theme.palette.current
    } else {
        background
    };
    div()
        .id(SharedString::from(debug_id.to_owned()))
        .debug_selector(move || debug)
        .role(Role::ListItem)
        .aria_label(aria)
        .aria_selected(current)
        .flex()
        .items_center()
        .gap(px(theme.spacing.sm))
        .w_full()
        .h(px(theme.grow(MOVE_ROW_HEIGHT)))
        .px(px(theme.spacing.sm))
        .rounded(px(theme.radius.xs))
        .border_1()
        .border_color(border)
        .bg(background)
        .text_size(px(theme.text.sm))
        .text_color(theme.palette.text)
}

fn move_row(row: &super::MoveRow, index: usize, current: bool, style: MoveStyle) -> AnyElement {
    let theme = style.theme;
    let label = row_label(row, style.language);
    let aria = tr_args!(style.language, "play.move.aria", "mv" => label);
    let debug_id = format!("play-move-{index}");
    let mut rendered = move_row_shell(&debug_id, aria, current, theme).child(move_number_cell(
        format!("{debug_id}-number"),
        move_number(row),
        theme,
    ));
    if let Some(white) = &row.white {
        rendered = rendered.child(move_text_cell(
            format!("{debug_id}-white"),
            &style.names.write(white),
            Some(80.0),
            theme,
        ));
    }
    if let Some(black) = &row.black {
        rendered = rendered.child(move_text_cell(
            format!("{debug_id}-black"),
            &style.names.write(black),
            None,
            theme,
        ));
    }
    rendered.into_any_element()
}
