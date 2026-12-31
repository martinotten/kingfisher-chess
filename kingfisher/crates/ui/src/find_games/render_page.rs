use gpui::{
    App, Context, FocusHandle, Focusable, IntoElement, Render, Window, div, prelude::*, px,
};
use kingfisher_app::find_games::FindGamesTab;

use super::FindGamesView;
use super::render_progress::{game_error_spec, render_error_row};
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
        if let Some(error) = state.error() {
            panel = panel.child(render_error_row(error, game_error_spec(), language, cx));
        }
        let tab = state.tab();
        if tab == FindGamesTab::Games {
            panel = panel.child(self.render_filter_bar(language, &state, cx));
        }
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
        let tab = self.state.as_ref().map(|state| state.tab());
        match tab {
            Some(FindGamesTab::Players) => self.players_focus.clone(),
            Some(FindGamesTab::Tournaments) => self.tournaments_focus.clone(),
            Some(FindGamesTab::Games) | None => self.list_focus.clone(),
        }
    }
}
