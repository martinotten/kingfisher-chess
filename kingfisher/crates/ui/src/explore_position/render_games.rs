use gpui::{Context, Role, Stateful, div, prelude::*, px};
use kingfisher_app::explore_position::ExploreGame;
use kingfisher_domain::game_tree::Outcome;

use super::{ExplorePositionEvent, ExplorePositionView};
use crate::apply_theme::Theme;
use crate::translate_text::{Language, tr};

impl ExplorePositionView {
    pub(super) fn render_games(
        &mut self,
        language: Language,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let games = self
            .displayed
            .as_ref()
            .map(|state| state.games().to_vec())
            .unwrap_or_default();
        let empty = games.is_empty();
        let mut panel = div()
            .id("explore-games")
            .debug_selector(|| "explore-games".to_owned())
            .role(Role::List)
            .aria_label(tr!(language, "explore.games.label"))
            .track_focus(&self.games_focus)
            .tab_index(0)
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .focus(move |style| crate::apply_theme::apply_focus(style, &theme))
            .on_key_down(cx.listener(Self::on_games_key))
            .child(
                div()
                    .id("explore-games-heading")
                    .role(Role::Heading)
                    .aria_level(3)
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "explore.games.heading")),
            );
        for (index, row) in games.into_iter().enumerate() {
            panel = panel.child(self.render_game_row(index, &row, language, theme, cx));
        }
        if empty {
            panel = panel.child(
                div()
                    .id("explore-games-empty")
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "explore.games.empty")),
            );
        }
        panel
    }

    fn render_game_row(
        &self,
        index: usize,
        row: &ExploreGame,
        language: Language,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let active = index == self.active_game;
        let label = game_label(row, language);
        let id = row.id;
        let matched_ply = row.matched_ply;
        let debug_id = format!("explore-game-{index}");
        div()
            .id(debug_id.clone())
            .debug_selector(move || debug_id)
            .role(Role::Button)
            .aria_label(label.clone())
            .aria_selected(active)
            .w_full()
            .min_w_0()
            .p(px(theme.spacing.sm))
            .rounded(px(theme.radius.xs))
            .border_1()
            .border_color(if active {
                theme.palette.accent
            } else {
                theme.palette.border
            })
            .bg(if active {
                theme.palette.panel_hover
            } else {
                theme.palette.panel
            })
            .cursor_pointer()
            .hover(move |style| style.bg(theme.palette.panel_hover))
            .on_click(cx.listener(move |view, _, _, cx| {
                view.active_game = index;
                view.emit(ExplorePositionEvent::OpenGame { id, matched_ply }, cx);
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .justify_between()
                    .gap(px(theme.spacing.sm))
                    .min_w_0()
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(theme.text.sm))
                            .text_color(theme.palette.text)
                            .child(label),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(theme.text.xs))
                            .text_color(theme.palette.muted_text)
                            .child(result_token(row)),
                    ),
            )
    }
}

fn game_label(row: &ExploreGame, language: Language) -> String {
    let white = row
        .white
        .clone()
        .unwrap_or_else(|| tr!(language, "explore.unknown").to_owned());
    let black = row
        .black
        .clone()
        .unwrap_or_else(|| tr!(language, "explore.unknown").to_owned());
    format!("{white} – {black}")
}

fn result_token(row: &ExploreGame) -> String {
    match row.result {
        Outcome::WhiteWins => "1-0".into(),
        Outcome::BlackWins => "0-1".into(),
        Outcome::Draw => "½-½".into(),
        Outcome::Unknown => "*".into(),
    }
}
