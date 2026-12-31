//! The games listed with a position; choosing one opens it.

use gpui::{Context, Div, KeyDownEvent, Role, Stateful, Window, div, prelude::*, px};
use kingfisher_app::explore_online::{PositionGame, PositionPlayer};
use shakmaty::Color;

use super::{ExploreOnlineEvent, ExploreOnlineView};
use crate::apply_theme::{ListRow, Theme, apply_focus};
use crate::navigate_rows::target_row;
use crate::translate_text::{Language, tr};
use crate::write_moves::PieceNames;

fn player_text(player: &PositionPlayer) -> String {
    match player.rating {
        Some(rating) => format!("{} ({rating})", player.name),
        None => player.name.clone(),
    }
}

/// One line about a game, for example `e4 · Nakamura (2816) – Carlsen (2839) · 0–1 · 2025`.
fn game_text(names: PieceNames, game: &PositionGame) -> String {
    let result = match game.winner {
        Some(Color::White) => "1–0",
        Some(Color::Black) => "0–1",
        None => "½–½",
    };
    let players = format!(
        "{} – {}",
        player_text(&game.white),
        player_text(&game.black)
    );
    let mut parts = vec![names.write(&game.san), players, result.to_owned()];
    parts.extend(game.year.map(|year| year.to_string()));
    parts.join(" · ")
}

impl ExploreOnlineView {
    fn games(&self) -> &[PositionGame] {
        self.state.answer().map_or(&[], |answer| &answer.games)
    }

    pub(super) fn render_games(
        &self,
        language: Language,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if self.games().is_empty() {
            return None;
        }
        let theme = Theme::current(cx);
        let title = tr!(language, "online.games.title");
        let names = PieceNames::current(cx);
        let rows = self.games().iter().enumerate().map(|(index, game)| {
            let active = index == self.active_game;
            ListRow::new(
                format!("online-game-{index}"),
                game_text(names, game),
                active,
            )
            .on_click(cx.listener(move |view, _, _, cx| view.open_game(index, cx)))
            .render(cx)
            .tab_stop(false)
        });
        let rows: Vec<_> = rows.collect();
        let list = div()
            .id("online-games")
            .debug_selector(|| "online-games".to_owned())
            .role(Role::List)
            .aria_label(title)
            .key_context("explorer_moves")
            .track_focus(&self.games_focus)
            .tab_index(0)
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .rounded(px(theme.radius.sm))
            .focus_visible(move |style| apply_focus(style, &theme))
            .on_key_down(cx.listener(Self::on_games_key))
            .children(rows);
        let section = div()
            .id("online-games-section")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .child(
                div()
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(title),
            )
            .child(list);
        Some(section)
    }

    fn on_games_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        if key == "enter" {
            self.open_game(self.active_game, cx);
        } else if let Some(row) = target_row(key, Some(self.active_game), self.games().len()) {
            self.active_game = row;
            cx.notify();
        }
    }

    fn open_game(&mut self, index: usize, cx: &mut Context<Self>) {
        self.active_game = index;
        cx.notify();
        let Some(game) = self.games().get(index) else {
            return;
        };
        let event = ExploreOnlineEvent::OpenGame {
            source: self.source,
            id: game.id.clone(),
        };
        self.emit(event, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_is_told_in_one_line() {
        let player = |name: &str, rating| PositionPlayer {
            name: name.to_owned(),
            rating,
        };
        let mut game = PositionGame {
            id: "abc".to_owned(),
            san: "e4".to_owned(),
            winner: Some(Color::Black),
            white: player("Nakamura", Some(2816)),
            black: player("Carlsen", None),
            year: Some(2025),
        };
        assert_eq!(
            game_text(PieceNames::Letters, &game),
            "e4 · Nakamura (2816) – Carlsen · 0–1 · 2025"
        );
        game.winner = Some(Color::White);
        game.year = None;
        assert_eq!(
            game_text(PieceNames::Letters, &game),
            "e4 · Nakamura (2816) – Carlsen · 1–0"
        );
        game.winner = None;
        assert!(game_text(PieceNames::Letters, &game).ends_with("½–½"));
    }
}
