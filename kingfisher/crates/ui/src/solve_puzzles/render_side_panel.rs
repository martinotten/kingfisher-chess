//! The 420 px side panel of the puzzle view.

use gpui::{AnyElement, Context, IntoElement, Stateful, div, prelude::*, px};
use kingfisher_app::solve_puzzles::PuzzleSnapshot;

use super::SolvePuzzlesView;
use crate::apply_theme::{Theme, Tooltip, panel_header};
use crate::translate_text::{Language, tr};

impl SolvePuzzlesView {
    pub(super) fn render_side_panel(
        &self,
        snapshot: &PuzzleSnapshot,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let database = self.render_database_label(snapshot, cx);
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
            .child(database)
            .child(stats)
            .child(actions)
            .child(filter)
            .child(history)
    }

    fn render_database_label(
        &self,
        snapshot: &PuzzleSnapshot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(path) = snapshot.database.as_ref() else {
            return div().into_any_element();
        };
        let full = path.display().to_string();
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .map_or_else(|| full.clone(), str::to_owned);
        cx.new(|cx| {
            Tooltip::new(cx, "solve-database-path", full).child(move |_window, cx| {
                let theme = Theme::current(cx);
                div()
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(name.clone())
                    .into_any_element()
            })
        })
        .into_any_element()
    }
}
