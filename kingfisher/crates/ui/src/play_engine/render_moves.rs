//! The virtualised move list with the current move highlighted.

use gpui::{
    AnyElement, Context, Div, IntoElement, Role, SharedString, Stateful, div, list, prelude::*, px,
};
use kingfisher_app::play_engine::{GameSnapshot, MoveSnapshot, PlayScreen};
use shakmaty::Color;

use super::PlayEngineView;
use crate::apply_theme::Theme;
use crate::translate_text::{Language, tr, tr_args};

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
            list_box.h(px(112.0)).flex_none()
        } else {
            list_box.flex_1().min_h(px(120.0))
        };
        area.child(list_box.child(list(self.list_state.clone(), rows).size_full()))
    }

    pub(super) fn render_move_row(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let Some(snapshot) = self.snapshot.as_ref() else {
            return div().id("play-move-missing").into_any_element();
        };
        let PlayScreen::Game(game) = &snapshot.screen else {
            return div().id("play-move-missing").into_any_element();
        };
        let Some(mv) = game.moves.get(index) else {
            return div().id("play-move-missing").into_any_element();
        };
        let current = index + 1 == game.moves.len();
        move_row(mv, index, current, MoveStyle { theme, language })
    }
}

fn move_label(mv: &MoveSnapshot, language: Language) -> String {
    let number = mv.number.to_string();
    let san = mv.san.clone();
    match mv.side {
        Color::White => tr_args!(language, "play.move.white", "number" => number, "san" => san),
        Color::Black => tr_args!(language, "play.move.black", "number" => number, "san" => san),
    }
}

#[derive(Clone, Copy)]
struct MoveStyle {
    theme: Theme,
    language: Language,
}

fn move_row(mv: &MoveSnapshot, index: usize, current: bool, style: MoveStyle) -> AnyElement {
    let theme = style.theme;
    let language = style.language;
    let label = move_label(mv, language);
    let aria = tr_args!(language, "play.move.aria", "mv" => label);
    let debug_id = format!("play-move-{index}");
    let background = if current {
        theme.palette.panel_hover
    } else {
        theme.palette.panel
    };
    let border = if current {
        theme.palette.accent
    } else {
        background
    };
    div()
        .id(SharedString::from(debug_id.clone()))
        .debug_selector(move || debug_id)
        .role(Role::ListItem)
        .aria_label(aria)
        .aria_selected(current)
        .flex()
        .items_center()
        .w_full()
        .h(px(MOVE_ROW_HEIGHT))
        .px(px(theme.spacing.sm))
        .rounded(px(theme.radius.xs))
        .border_1()
        .border_color(border)
        .bg(background)
        .text_size(px(theme.text.sm))
        .text_color(theme.palette.text)
        .child(label)
        .into_any_element()
}
