//! Clickable move tokens of a principal variation line.

use gpui::{
    Context, Div, FocusHandle, MouseButton, Role, SharedString, Stateful, div, prelude::*, px,
};

use shakmaty::Chess;

use super::render_preview::LinePreview;
use super::{AnalysisView, LINE_HEIGHT, LineKey};
use crate::analyse_position::format_score::LineToken;
use crate::apply_theme::Theme;
use crate::translate_text::{Language, tr_args};
use crate::write_moves::shown_move;

#[derive(Clone, Copy)]
struct TokenRef<'a> {
    start: &'a Chess,
    key: &'a LineKey,
    index: usize,
    token: &'a LineToken,
    selected: bool,
    focus: &'a FocusHandle,
}

struct TokenPress {
    key: LineKey,
    index: usize,
    moves: Vec<shakmaty::Move>,
}

#[derive(Clone, Copy)]
pub(super) struct TokenLineRef<'a> {
    pub(super) start: &'a Chess,
    pub(super) key: &'a LineKey,
    pub(super) tokens: &'a [LineToken],
    pub(super) cursor: usize,
    pub(super) focused: bool,
    pub(super) focus: &'a FocusHandle,
}

impl AnalysisView {
    pub(super) fn token_row(&self, line: &TokenLineRef<'_>, cx: &mut Context<Self>) -> Div {
        let theme = Theme::current(cx);
        let mut row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(theme.spacing.xs))
            .flex_1()
            .min_w_0()
            .max_h(px(LINE_HEIGHT))
            .overflow_hidden();
        for (index, token) in line.tokens.iter().enumerate() {
            row = row.child(self.token_span(
                TokenRef {
                    start: line.start,
                    key: line.key,
                    index,
                    token,
                    selected: index == line.cursor && line.focused,
                    focus: line.focus,
                },
                cx,
            ));
        }
        row
    }

    fn token_span(&self, item: TokenRef<'_>, cx: &mut Context<Self>) -> Stateful<Div> {
        let span = self.token_base(&item, cx);
        let (start, moves) = (item.start.clone(), item.token.moves.clone());
        let orientation = self.orientation;
        let span = span.tooltip(move |_, cx| {
            cx.new(|cx| LinePreview::new(&start, &moves, orientation, cx))
                .into()
        });
        self.token_handlers(span, item, cx)
    }

    fn token_base(&self, item: &TokenRef<'_>, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let debug_id = format!(
            "analysis-token-{}-{}-{}",
            item.key.engine.as_str(),
            item.key.index,
            item.index
        );
        let (background, foreground) = if item.selected {
            (theme.palette.selection, theme.palette.selection_text)
        } else {
            (theme.palette.panel, theme.palette.accent_foreground)
        };
        let language = Language::current(cx);
        let token_label = item.token.label.clone();
        let aria = tr_args!(language, "analysis.play_to", "move" => token_label);
        div()
            .id(SharedString::from(debug_id.clone()))
            .debug_selector(move || debug_id)
            .role(Role::Button)
            .aria_label(aria)
            .flex_none()
            .px(px(theme.spacing.xs))
            .py(px(1.0))
            .rounded(px(theme.radius.xs))
            .text_size(px(theme.text.sm))
            .text_color(foreground)
            .cursor_pointer()
            .hover(crate::apply_theme::hover_choice(theme, item.selected))
            .when(item.selected, |span| span.bg(background))
            .child(shown_move(&item.token.label, cx))
    }

    fn token_handlers(
        &self,
        span: Stateful<Div>,
        item: TokenRef<'_>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let click_key = item.key.clone();
        let click_index = item.index;
        let click_moves = item.token.moves.clone();
        let press_key = click_key.clone();
        let press_moves = click_moves.clone();
        let click_focus = item.focus.clone();
        span.on_mouse_down(
            MouseButton::Left,
            cx.listener(move |view, _, _, cx| {
                view.press_line_token(
                    TokenPress {
                        key: press_key.clone(),
                        index: click_index,
                        moves: press_moves.clone(),
                    },
                    cx,
                );
            }),
        )
        .on_click(cx.listener(move |view, _, window, cx| {
            window.focus(&click_focus, cx);
            view.click_line_token(
                TokenPress {
                    key: click_key.clone(),
                    index: click_index,
                    moves: click_moves.clone(),
                },
                cx,
            );
        }))
    }

    fn press_line_token(&mut self, token: TokenPress, cx: &mut Context<Self>) {
        self.pressed_token = Some((token.key, token.index, token.moves));
        cx.notify();
    }

    fn click_line_token(&mut self, token: TokenPress, cx: &mut Context<Self>) {
        let TokenPress { key, index, moves } = token;
        let pressed = self.pressed_token.take();
        let moves = match pressed {
            Some((pressed_key, pressed_index, pressed_moves))
                if pressed_key == key && pressed_index == index =>
            {
                pressed_moves
            }
            _ => moves,
        };
        self.line_cursors.insert(key, index);
        cx.notify();
        self.play_token(moves, cx);
    }
}
