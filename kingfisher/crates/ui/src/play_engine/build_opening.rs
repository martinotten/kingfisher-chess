//! Builds the shared opening-name field for the play setup screen.

use gpui::{AppContext as _, Context, Entity};
use kingfisher_app::play_engine::SetupEdit;

use super::PlayEngineView;
use crate::search_opening::{OpeningSearchLabels, OpeningSearchView};
use crate::translate_text::{Language, tr};

pub(super) fn build_opening(cx: &mut Context<PlayEngineView>) -> Entity<OpeningSearchView> {
    let language = Language::current(cx);
    let weak = cx.weak_entity();
    cx.new(|cx| {
        let labels = OpeningSearchLabels::new(
            tr!(language, "play.setup.start.opening_placeholder"),
            tr!(language, "play.setup.start.opening_label"),
            "play",
        );
        OpeningSearchView::new(cx, labels, move |suggestion, app| {
            let Some(view) = weak.upgrade() else {
                return;
            };
            view.update(app, |view, cx| {
                view.apply_edit(SetupEdit::UseOpening(suggestion), cx);
            });
        })
    })
}
