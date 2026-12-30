//! The side panel of the game: status, actions, failure, result and moves.

use gpui::{
    AnyElement, Context, Div, IntoElement, Role, SharedString, Stateful, div, list, prelude::*, px,
};
use kingfisher_app::play_engine::{
    EngineFailure, GameResult, GameSnapshot, GameState, MoveSnapshot, PlayScreen,
};
use shakmaty::Color;

use super::PlayEngineView;
use super::build_commands::{CommandId, command_slug};
use super::translate_errors::{
    engine_failure_text, play_error_problem, result_outcome_text, result_reason_text,
};
use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::report_problem::{Notice, Problem, aria_label, render_notice};
use crate::translate_text::{Language, tr, tr_args};

const MOVE_ROW_HEIGHT: f32 = 28.0;

impl PlayEngineView {
    pub(super) fn render_panel(
        &self,
        game: &GameSnapshot,
        stacked: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let mut panel = div()
            .id("play-panel")
            .debug_selector(|| "play-panel".to_owned())
            .role(Role::Group)
            .aria_label(tr!(language, "play.game.label"))
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(320.0))
            .min_h(px(0.0))
            .gap(px(theme.spacing.sm))
            .p(px(theme.spacing.sm))
            .rounded(px(theme.radius.md))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel);
        if !stacked {
            panel = panel.h_full();
        }
        if let Some(error) = &self.action_error {
            let problem = play_error_problem(language, error);
            panel = panel.child(render_notice(
                cx,
                Notice {
                    id: "play-action-error",
                    dismiss_id: "play-action-error-dismiss",
                    problem: &problem,
                },
                cx.listener(|view, _, _, cx| {
                    view.action_error = None;
                    cx.notify();
                }),
            ));
        }
        if let Some(status) = self.render_status(game, cx) {
            panel = panel.child(status);
        }
        panel = panel.child(self.render_actions(game, cx));
        if let Some(premove) = &game.premove {
            let text = tr_args!(
                language,
                "play.status.premove",
                "move" => premove.to_string()
            );
            panel = panel.child(
                div()
                    .id("play-premove")
                    .debug_selector(|| "play-premove".to_owned())
                    .role(Role::Status)
                    .aria_label(text.clone())
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(text),
            );
        }
        panel.child(self.render_moves(game, stacked, cx))
    }

    fn render_status(&self, game: &GameSnapshot, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        match &game.state {
            GameState::EngineThinking {
                side,
                paused: Some(failure),
            } => Some(self.render_failure(*side, failure, game, cx)),
            GameState::Over(result) => Some(self.render_result(*result, game, cx)),
            other => {
                let text = match other {
                    GameState::SettingUp => tr!(language, "play.status.setting_up").to_owned(),
                    GameState::WhoseTurn(Color::White) => {
                        tr!(language, "play.status.white_to_move").to_owned()
                    }
                    GameState::WhoseTurn(Color::Black) => {
                        tr!(language, "play.status.black_to_move").to_owned()
                    }
                    GameState::EngineThinking { side, paused: None } => {
                        let name = side_name(game, *side);
                        tr_args!(language, "play.status.thinking", "name" => name)
                    }
                    GameState::EngineThinking {
                        paused: Some(_), ..
                    }
                    | GameState::Over(_) => String::new(),
                };
                Some(
                    div()
                        .id("play-status")
                        .debug_selector(|| "play-status".to_owned())
                        .role(Role::Status)
                        .aria_label(text.clone())
                        .text_size(px(theme.text.md))
                        .text_color(theme.palette.text)
                        .child(text),
                )
            }
        }
    }

    fn render_failure(
        &self,
        side: Color,
        failure: &EngineFailure,
        game: &GameSnapshot,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let message = engine_failure_text(language, failure);
        let action = tr!(language, "play.engine_failure.action");
        let side_name = side_name(game, side);
        let heading = tr_args!(
            language,
            "play.engine_failure.title",
            "name" => side_name
        );
        let aria = aria_label(language, &Problem::new(message.clone(), action));
        div()
            .id("play-engine-failure")
            .debug_selector(|| "play-engine-failure".to_owned())
            .role(Role::Alert)
            .aria_label(aria)
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .p(px(theme.spacing.sm))
            .rounded(px(theme.radius.sm))
            .border_1()
            .border_color(theme.palette.danger)
            .bg(theme.palette.danger_surface)
            .child(
                div()
                    .id("play-engine-failure-title")
                    .role(Role::Heading)
                    .aria_level(3)
                    .aria_label(heading.clone())
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.danger)
                    .child(heading),
            )
            .child(
                div()
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.text)
                    .child(message),
            )
            .child(
                div()
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(action),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(theme.spacing.xs))
                    .child(self.command_button(CommandId::RestartEngine, ButtonKind::Primary, cx))
                    .child(self.command_button(CommandId::EndGame, ButtonKind::Secondary, cx)),
            )
    }

    fn render_result(
        &self,
        result: GameResult,
        _game: &GameSnapshot,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let outcome = result_outcome_text(language, result);
        let reason = result_reason_text(language, result);
        let aria = tr_args!(
            language,
            "play.result.aria",
            "outcome" => outcome,
            "reason" => reason
        );
        div()
            .id("play-result")
            .debug_selector(|| "play-result".to_owned())
            .role(Role::Status)
            .aria_label(aria)
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .p(px(theme.spacing.sm))
            .rounded(px(theme.radius.sm))
            .border_1()
            .border_color(theme.palette.accent)
            .bg(theme.palette.panel_hover)
            .child(
                div()
                    .id("play-result-title")
                    .role(Role::Heading)
                    .aria_level(3)
                    .aria_label(outcome)
                    .text_size(px(theme.text.lg))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme.palette.text)
                    .child(outcome),
            )
            .child(
                div()
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(reason),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(theme.spacing.xs))
                    .child(self.command_button(CommandId::Analyse, ButtonKind::Primary, cx))
                    .child(self.command_button(CommandId::PlayAgain, ButtonKind::Secondary, cx)),
            )
    }

    fn render_actions(&self, game: &GameSnapshot, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let mut actions = div()
            .id("play-actions")
            .debug_selector(|| "play-actions".to_owned())
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(theme.spacing.xs))
            .w_full();
        let active = game.resign_side.is_some();
        if active {
            actions = actions
                .child(self.command_button(CommandId::TakeBack, ButtonKind::Secondary, cx))
                .child(self.command_button(CommandId::Resign, ButtonKind::Secondary, cx))
                .child(self.command_button(CommandId::Abort, ButtonKind::Secondary, cx));
            if game.premove.is_some() {
                actions = actions.child(self.command_button(
                    CommandId::CancelPremove,
                    ButtonKind::Secondary,
                    cx,
                ));
            }
        }
        actions.child(self.command_button(CommandId::Flip, ButtonKind::Quiet, cx))
    }

    fn command_button(
        &self,
        id: CommandId,
        kind: ButtonKind,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let language = Language::current(cx);
        let entry = self.command_entry(id, language, cx);
        Button::new(format!("play-{}", command_slug(id)), entry.name, kind)
            .disabled(!entry.enabled)
            .on_click(cx.listener(move |view, _, window, cx| {
                view.execute_command(id, window, cx);
            }))
            .render(cx)
    }

    fn render_moves(
        &self,
        game: &GameSnapshot,
        stacked: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let header = tr!(language, "play.moves.title");
        let area = div()
            .id("play-moves-area")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .min_w(px(0.0))
            .child(
                div()
                    .id("play-moves-heading")
                    .role(Role::Heading)
                    .aria_level(3)
                    .aria_label(header)
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(header),
            );
        if game.moves.is_empty() {
            let empty = tr!(language, "play.moves.empty");
            return area.child(
                div()
                    .id("play-moves-empty")
                    .debug_selector(|| "play-moves-empty".to_owned())
                    .role(Role::Status)
                    .aria_label(empty)
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(empty),
            );
        }
        let rows = cx.processor(|view, index: usize, _, cx| view.render_move_row(index, cx));
        let list_box = div()
            .id("play-moves-box")
            .debug_selector(|| "play-moves-box".to_owned())
            .relative()
            .flex()
            .w_full()
            .min_w(px(0.0));
        let list_box = if stacked {
            list_box.h(px(280.0)).flex_none()
        } else {
            list_box.flex_1().min_h(px(120.0))
        };
        area.child(list_box.child(list(self.list_state.clone(), rows).size_full()))
    }

    fn render_move_row(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let Some(snapshot) = self.snapshot.as_ref() else {
            return div().id("play-move-missing").into_any_element();
        };
        let PlayScreen::Game(game) = &snapshot.screen else {
            return div().id("play-move-missing").into_any_element();
        };
        let Some(mv) = game.moves.get(index) else {
            return div().id("play-move-missing").into_any_element();
        };
        let current = index + 1 == game.moves.len();
        move_row(mv, index, current, theme, language)
    }
}

fn side_name(game: &GameSnapshot, side: Color) -> String {
    match side {
        Color::White => game.white.name.clone(),
        Color::Black => game.black.name.clone(),
    }
}

fn move_label(mv: &MoveSnapshot, language: Language) -> String {
    let number = mv.number.to_string();
    let san = mv.san.clone();
    match mv.side {
        Color::White => tr_args!(language, "play.move.white", "number" => number, "san" => san),
        Color::Black => tr_args!(language, "play.move.black", "number" => number, "san" => san),
    }
}

fn move_row(
    mv: &MoveSnapshot,
    index: usize,
    current: bool,
    theme: Theme,
    language: Language,
) -> AnyElement {
    let label = move_label(mv, language);
    let aria = tr_args!(language, "play.move.aria", "mv" => label.clone());
    let debug_id = format!("play-move-{index}");
    let background = if current {
        theme.palette.panel_hover
    } else {
        theme.palette.panel
    };
    let border = if current {
        theme.palette.accent
    } else {
        background
    };
    div()
        .id(SharedString::from(debug_id.clone()))
        .debug_selector(move || debug_id)
        .role(Role::ListItem)
        .aria_label(aria)
        .aria_selected(current)
        .flex()
        .items_center()
        .w_full()
        .h(px(MOVE_ROW_HEIGHT))
        .px(px(theme.spacing.sm))
        .rounded(px(theme.radius.xs))
        .border_1()
        .border_color(border)
        .bg(background)
        .text_size(px(theme.text.sm))
        .text_color(theme.palette.text)
        .child(label)
        .into_any_element()
}
