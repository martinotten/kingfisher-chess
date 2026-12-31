//! The 420 px side panel of the puzzle view.

use gpui::{AnyElement, Context, IntoElement, Stateful, div, prelude::*, px};
use kingfisher_app::solve_puzzles::PuzzleSnapshot;

use super::SolvePuzzlesView;
use crate::apply_theme::{TextTooltip, Theme};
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
        let status = self.render_status(snapshot, cx);
        let actions = self.render_actions(cx);
        let source = self.render_source_actions(cx);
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
            .child(status)
            .child(actions)
            .child(stats)
            .child(database)
            .child(source)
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
        let theme = Theme::current(cx);
        div()
            .id("solve-database-path")
            .debug_selector(|| "solve-database-path".to_owned())
            .role(gpui::Role::Label)
            .aria_label(name.clone())
            .aria_description(full.clone())
            .tooltip(move |_window, cx| cx.new(|_| TextTooltip::new(full.clone())).into())
            .text_size(px(theme.text.xs))
            .text_color(theme.palette.muted_text)
            .child(name)
            .into_any_element()
    }
}
