use gpui::{
    App, Context, FocusHandle, Focusable, IntoElement, Render, Window, div, prelude::*, px,
};
use kingfisher_app::find_games::FindGamesTab;

use super::FindGamesView;
use crate::apply_theme::Theme;
use crate::translate_text::Language;

impl Render for FindGamesView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let language = Language::current(cx);
        let theme = Theme::current(cx);
        let Some(state) = self.state.clone() else {
            return div()
                .id("find-games-view")
                .flex()
                .flex_col()
                .size_full()
                .bg(theme.palette.background);
        };
        let mut panel = div()
            .id("find-games-view")
            .debug_selector(|| "find-games-view".to_owned())
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .p(px(theme.spacing.lg))
            .size_full()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .bg(theme.palette.background)
            .child(self.render_header(language, &state, cx))
            .child(self.render_tabs(language, &state, cx));
        if let Some(progress) = self.render_progress(language, &state, cx) {
            panel = panel.child(progress);
        }
        let tab = state.tab();
        panel = match tab {
            FindGamesTab::Games => panel.child(self.render_filter_bar(language, &state, cx)),
            FindGamesTab::Players => panel.child(self.render_filter_bar(language, &state, cx)),
            FindGamesTab::Tournaments => panel.child(self.render_filter_bar(language, &state, cx)),
        };
        let content = match tab {
            FindGamesTab::Games => self.render_games(language, &state, cx),
            FindGamesTab::Players => self.render_players_table(language, &state, cx),
            FindGamesTab::Tournaments => self.render_tournaments_table(language, &state, cx),
        };
        panel.child(content)
    }
}

impl Focusable for FindGamesView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.list_focus.clone()
    }
}
