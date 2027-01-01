//! Book path and ply limit fields of the setup form.

use gpui::{Context, Div, div, prelude::*, px};

use super::PlayEngineView;
use super::render_setup::input_wrap;
use crate::apply_theme::Theme;
use crate::translate_text::{Language, tr};

pub(super) fn render_book_fields(view: &PlayEngineView, cx: &mut Context<PlayEngineView>) -> Div {
    let theme = Theme::current(cx);
    let language = Language::current(cx);
    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_end()
        .gap(px(theme.spacing.sm))
        .w_full()
        .child(input_wrap(
            theme,
            "play-book-path",
            tr!(language, "play.setup.book.path_label"),
            view.inputs.book_path.clone(),
        ))
        .child(
            div()
                .w(px(theme.grow(150.0)))
                .min_w(px(110.0))
                .child(input_wrap(
                    theme,
                    "play-book-max-plies",
                    tr!(language, "play.setup.book.max_plies_label"),
                    view.inputs.book_max_plies.clone(),
                )),
        )
}
