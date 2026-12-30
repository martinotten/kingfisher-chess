//! The game screen layout: board column, player rows, clocks and material.

use gpui::{Context, Div, FontWeight, Role, SharedString, Stateful, Window, div, prelude::*, px};
use kingfisher_app::play_engine::{ClockFace, GameSnapshot, PlayScreen, PlayerSnapshot};
use shakmaty::Color;

use super::PlayEngineView;
use super::compute_layout::PLAYER_ROW_HEIGHT;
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
        let panel = self.render_panel(game, staged.stacked, cx);
        let padding = if staged.stacked {
            theme.spacing.md
        } else {
            theme.spacing.lg
        };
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
                    .child(game_content(board_column, panel, staged.stacked, theme)),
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
        let clock = match color {
            Color::White => &game.white_clock,
            Color::Black => &game.black_clock,
        };
        let role = if side.engine {
            tr!(language, "play.player.engine")
        } else {
            tr!(language, "play.player.person")
        };
        let aria = tr_args!(
            language,
            "play.player.label",
            "name" => side.name.clone(),
            "role" => role
        );
        let debug_id = format!("play-player-{}", color_slug(color));
        let identity = player_identity(side, role, theme, language);
        let mut right = div()
            .flex()
            .items_center()
            .gap(px(theme.spacing.sm))
            .flex_none();
        if let Some(points) = advantage_for(game, color) {
            right = right.child(material_badge(color, points, theme, language));
        }
        right = right.children(clock_widget(color, clock.as_ref(), theme, language));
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

fn game_content(
    board_column: Stateful<Div>,
    panel: Stateful<Div>,
    stacked: bool,
    theme: Theme,
) -> Stateful<Div> {
    if stacked {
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
        div()
            .id("play-game-wide")
            .debug_selector(|| "play-game-wide".to_owned())
            .flex()
            .flex_row()
            .items_start()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .gap(px(theme.spacing.lg))
            .child(board_column)
            .child(panel)
    }
}

fn player_identity(
    side: &PlayerSnapshot,
    role: &'static str,
    theme: Theme,
    _language: Language,
) -> Div {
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
                .child(side.name.clone()),
        );
    if side.engine {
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

fn clock_widget(
    color: Color,
    face: Option<&ClockFace>,
    theme: Theme,
    language: Language,
) -> Option<Stateful<Div>> {
    let Some(face) = face else {
        return Some(no_clock_widget(color, theme, language));
    };
    Some(timed_clock_widget(color, face, theme, language))
}

fn clock_aria(language: Language, color: Color, face: &ClockFace) -> String {
    let side = colour_name(language, color);
    let time = face.text.clone();
    if face.low {
        let low = tr!(language, "play.clock.low");
        tr_args!(
            language,
            "play.clock.aria_low",
            "side" => side,
            "time" => time,
            "low" => low
        )
    } else {
        tr_args!(language, "play.clock.aria", "side" => side, "time" => time)
    }
}

fn timed_clock_widget(
    color: Color,
    face: &ClockFace,
    theme: Theme,
    language: Language,
) -> Stateful<Div> {
    let slug = color_slug(color);
    let debug_id = format!("play-clock-{slug}");
    let border = if face.active {
        theme.palette.accent
    } else {
        theme.palette.border
    };
    let text_color = if face.low {
        theme.palette.danger
    } else {
        theme.palette.text
    };
    let widget = div()
        .id(SharedString::from(debug_id.clone()))
        .debug_selector(move || debug_id)
        .role(Role::Status)
        .aria_label(clock_aria(language, color, face))
        .flex()
        .flex_col()
        .items_end()
        .gap(px(1.0))
        .min_w(px(92.0))
        .px(px(theme.spacing.sm))
        .py(px(theme.spacing.xs))
        .rounded(px(theme.radius.sm))
        .border_1()
        .border_color(border)
        .bg(if face.active {
            theme.palette.panel_hover
        } else {
            theme.palette.panel
        })
        .child(
            div()
                .text_size(px(theme.text.md))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(text_color)
                .child(face.text.clone()),
        );
    if face.low {
        return widget.child(
            div()
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.danger)
                .child(tr!(language, "play.clock.low")),
        );
    }
    widget
}

fn no_clock_widget(color: Color, theme: Theme, language: Language) -> Stateful<Div> {
    let debug_id = format!("play-clock-none-{}", color_slug(color));
    let label = tr!(language, "play.clock.none");
    div()
        .id(SharedString::from(debug_id.clone()))
        .debug_selector(move || debug_id)
        .role(Role::Status)
        .aria_label(label)
        .text_size(px(theme.text.xs))
        .text_color(theme.palette.muted_text)
        .child(label)
}

fn color_slug(color: Color) -> &'static str {
    match color {
        Color::White => "white",
        Color::Black => "black",
    }
}
