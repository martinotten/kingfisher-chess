//! The game screen layout: board column, player rows, clocks and material.

use gpui::{Context, Div, FontWeight, Role, SharedString, Stateful, Window, div, prelude::*, px};
use kingfisher_app::play_engine::{GameSnapshot, PlayScreen, PlayerSnapshot};
use shakmaty::Color;

use super::PlayEngineView;
use super::compute_layout::{BoardLayout, PLAYER_ROW_HEIGHT};
use super::translate_errors::colour_name;
use crate::apply_theme::Theme;
use crate::translate_text::{Language, tr, tr_args};

impl PlayEngineView {
    pub(super) fn render_game(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let Some(snapshot) = self.snapshot.clone() else {
            return div().id("play-game-missing");
        };
        let PlayScreen::Game(ref game) = snapshot.screen else {
            return div().id("play-game-missing");
        };
        let layout = self.viewport_layout(window);
        let staged = self.stage_layout(layout.width, layout.height, cx);
        let board_column = self.render_board_column(game, staged.stacked, cx);
        let panel = self.render_panel(game, staged, cx);
        let padding = staged.padding(&theme);
        div()
            .id("play-game")
            .debug_selector(|| "play-game".to_owned())
            .role(Role::Group)
            .aria_label(tr!(language, "play.game.label"))
            .size_full()
            .bg(theme.palette.background)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .size_full()
                    .min_h(px(0.0))
                    .p(px(padding))
                    .child(game_content(board_column, panel, staged, theme)),
            )
    }

    fn render_board_column(
        &self,
        game: &GameSnapshot,
        stacked: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let top = !game.bottom;
        let bottom = game.bottom;
        let mut column = div()
            .id("play-board-column")
            .debug_selector(|| "play-board-column".to_owned())
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .flex_none();
        column = if stacked {
            column.w_full()
        } else {
            column.w(px(self.board_side))
        };
        column
            .child(self.render_player_row(game, top, cx))
            .child(
                div()
                    .flex()
                    .justify_center()
                    .w_full()
                    .child(self.board.clone()),
            )
            .child(self.render_player_row(game, bottom, cx))
    }

    fn render_player_row(
        &self,
        game: &GameSnapshot,
        color: Color,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let side = match color {
            Color::White => &game.white,
            Color::Black => &game.black,
        };
        let name = display_name(side, color, language);
        let role = if side.engine {
            tr!(language, "play.player.engine")
        } else {
            tr!(language, "play.player.person")
        };
        let aria = tr_args!(
            language,
            "play.player.label",
            "name" => name,
            "role" => role
        );
        let debug_id = format!("play-player-{}", color_slug(color));
        let identity = player_identity(name, side.engine, role, theme);
        let mut right = div()
            .flex()
            .items_center()
            .gap(px(theme.spacing.sm))
            .flex_none();
        if let Some(points) = advantage_for(game, color) {
            right = right.child(material_badge(color, points, theme, language));
        }
        right = right.child(match color {
            Color::White => self.white_clock.clone(),
            Color::Black => self.black_clock.clone(),
        });
        div()
            .id(SharedString::from(debug_id.clone()))
            .debug_selector(move || debug_id)
            .role(Role::Group)
            .aria_label(aria)
            .flex()
            .items_center()
            .justify_between()
            .gap(px(theme.spacing.sm))
            .w_full()
            .min_w(px(0.0))
            .h(px(PLAYER_ROW_HEIGHT))
            .child(identity)
            .child(right)
    }
}

fn display_name(side: &PlayerSnapshot, color: Color, language: Language) -> String {
    if !side.name.trim().is_empty() {
        return side.name.clone();
    }
    match color {
        Color::White => tr!(language, "play.player.white_placeholder").to_owned(),
        Color::Black => tr!(language, "play.player.black_placeholder").to_owned(),
    }
}

fn game_content(
    board_column: Stateful<Div>,
    panel: Stateful<Div>,
    layout: BoardLayout,
    theme: Theme,
) -> Stateful<Div> {
    if layout.stacked {
        div()
            .id("play-game-stacked")
            .debug_selector(|| "play-game-stacked".to_owned())
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .size_full()
            .min_h(px(0.0))
            .overflow_y_scroll()
            .child(div().flex().justify_center().w_full().child(board_column))
            .child(panel)
    } else {
        let id = if layout.narrow {
            "play-game-narrow"
        } else {
            "play-game-wide"
        };
        div()
            .id(id)
            .debug_selector(move || id.to_owned())
            .flex()
            .flex_row()
            .items_start()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .gap(px(layout.gap(&theme)))
            .child(board_column)
            .child(panel)
    }
}

fn player_identity(name: String, engine: bool, role: &'static str, theme: Theme) -> Div {
    let mut identity = div()
        .flex()
        .items_center()
        .gap(px(theme.spacing.xs))
        .min_w(px(0.0))
        .flex_1()
        .child(
            div()
                .min_w(px(0.0))
                .truncate()
                .text_size(px(theme.text.md))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.palette.text)
                .child(name),
        );
    if engine {
        identity = identity.child(
            div()
                .flex_none()
                .px(px(theme.spacing.xs))
                .py(px(1.0))
                .rounded(px(theme.radius.xs))
                .border_1()
                .border_color(theme.palette.border)
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.muted_text)
                .child(role),
        );
    }
    identity
}

fn advantage_for(game: &GameSnapshot, color: Color) -> Option<i32> {
    let points = game.material.0;
    if points == 0 {
        return None;
    }
    let ahead = if points > 0 {
        Color::White
    } else {
        Color::Black
    };
    (ahead == color).then_some(points.abs())
}

fn material_badge(color: Color, points: i32, theme: Theme, language: Language) -> Stateful<Div> {
    let badge = tr_args!(
        language,
        "play.material.badge",
        "points" => points.to_string()
    );
    let aria = tr_args!(
        language,
        "play.material.aria",
        "side" => colour_name(language, color),
        "points" => points.to_string()
    );
    let debug_id = format!("play-material-{}", color_slug(color));
    div()
        .id(SharedString::from(debug_id.clone()))
        .debug_selector(move || debug_id)
        .role(Role::Status)
        .aria_label(aria)
        .px(px(theme.spacing.xs))
        .py(px(1.0))
        .rounded(px(theme.radius.xs))
        .bg(theme.palette.success_surface)
        .text_color(theme.palette.success)
        .text_size(px(theme.text.sm))
        .child(badge)
}

fn color_slug(color: Color) -> &'static str {
    match color {
        Color::White => "white",
        Color::Black => "black",
    }
}
