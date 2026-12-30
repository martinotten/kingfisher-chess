//! The 420 px side panel of the puzzle view.

use gpui::{Context, Stateful, div, prelude::*, px};
use kingfisher_app::solve_puzzles::PuzzleSnapshot;

use super::SolvePuzzlesView;
use crate::apply_theme::{Theme, panel_header};
use crate::translate_text::{Language, tr};

impl SolvePuzzlesView {
    pub(super) fn render_side_panel(
        &self,
        snapshot: &PuzzleSnapshot,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let stats = self.render_stats(snapshot, cx);
        let actions = self.render_actions(snapshot, cx);
        let filter = self.render_filter(snapshot, cx);
        let history = self.render_history(snapshot, cx);
        div()
            .id("solve-side-panel")
            .debug_selector(|| "solve-side-panel".to_owned())
            .role(gpui::Role::Group)
            .aria_label(tr!(language, "solve.side.label"))
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .rounded(px(theme.radius.md))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel)
            .p(px(theme.spacing.sm))
            .child(panel_header(
                cx,
                "solve-title",
                tr!(language, "solve.title"),
            ))
            .child(
                div()
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(
                        snapshot
                            .database
                            .as_ref()
                            .map(|path| path.display().to_string())
                            .unwrap_or_default(),
                    ),
            )
            .child(stats)
            .child(actions)
            .child(filter)
            .child(history)
    }
}
