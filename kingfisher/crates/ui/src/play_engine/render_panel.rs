//! The side panel of the game: status, actions, failure, result and moves.

use gpui::{Context, Div, Role, Stateful, div, prelude::*, px};
use kingfisher_app::play_engine::{GameSnapshot, GameState};
use shakmaty::Color;

use super::PlayEngineView;
use super::build_commands::{CommandId, command_name, command_slug};
use super::compute_layout::BoardLayout;
use super::translate_errors::play_error_problem;
use super::translate_results::draw_reason_text;
use crate::apply_theme::{Button, ButtonKind, Icon, Theme};
use crate::report_problem::{Notice, render_notice};
use crate::translate_text::{Language, tr, tr_args};

impl PlayEngineView {
    pub(super) fn render_panel(
        &self,
        game: &GameSnapshot,
        layout: BoardLayout,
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
            .min_h(px(0.0))
            .gap(px(theme.spacing.sm))
            .p(px(theme.spacing.md))
            .rounded(px(theme.radius.md))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel);
        panel = if layout.stacked {
            panel.flex_none().w_full().min_w(px(0.0))
        } else if layout.narrow {
            panel.flex_1().min_w(px(0.0)).h_full()
        } else {
            panel.flex_1().min_w(px(320.0)).h_full()
        };
        if let Some(error) = self.render_action_error(cx) {
            panel = panel.child(error);
        }
        panel = panel.child(self.render_heading(game, cx));
        if let Some(premove) = self.render_premove(game, cx) {
            panel = panel.child(premove);
        }
        if let Some(offer) = self.render_draw_offer(game, cx) {
            panel = panel.child(offer);
        }
        panel
            .child(self.render_moves(game, layout.stacked, cx))
            .children(self.render_actions(game, cx))
    }

    fn render_draw_offer(
        &self,
        game: &GameSnapshot,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let by = game.draw_offer?;
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let side = tr_args!(
            language,
            "play.draw.offered",
            "side" => super::translate_errors::colour_name(language, by)
        );
        Some(
            div()
                .id("play-draw-offer")
                .debug_selector(|| "play-draw-offer".to_owned())
                .role(Role::Status)
                .aria_label(side.clone())
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.muted_text)
                .child(side),
        )
    }

    fn render_action_error(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let error = self.action_error.as_ref()?;
        let language = Language::current(cx);
        let problem = play_error_problem(language, error);
        Some(render_notice(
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
        ))
    }

    fn render_premove(&self, game: &GameSnapshot, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let premove = game.premove.as_ref()?;
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let text = tr_args!(
            language,
            "play.status.premove",
            "move" => premove.to_string()
        );
        Some(
            div()
                .id("play-premove")
                .debug_selector(|| "play-premove".to_owned())
                .role(Role::Status)
                .aria_label(text.clone())
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.muted_text)
                .child(text),
        )
    }

    fn render_status(&self, game: &GameSnapshot, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        match &game.state {
            GameState::EngineThinking {
                side,
                paused: Some(failure),
            } => {
                let name = side_name(game, *side);
                self.render_failure(&name, failure, cx)
            }
            GameState::Over(result) => self.render_result(*result, cx),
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
                div()
                    .id("play-status")
                    .debug_selector(|| "play-status".to_owned())
                    .role(Role::Status)
                    .aria_label(text.clone())
                    .py(px(theme.spacing.xs))
                    .text_size(px(theme.text.lg))
                    .text_color(theme.palette.text)
                    .child(text)
            }
        }
    }

    /// What is happening now, with the one action that is always there.
    fn render_heading(&self, game: &GameSnapshot, cx: &mut Context<Self>) -> Div {
        let name = command_name(CommandId::Flip, Language::current(cx));
        let flip = Button::icon("play-flip", Icon::Flip, name)
            .on_click(cx.listener(|view, _, window, cx| {
                view.execute_command(CommandId::Flip, window, cx);
            }))
            .render(cx);
        div()
            .flex()
            .items_start()
            .gap(px(Theme::current(cx).spacing.sm))
            .w_full()
            .child(div().flex_1().min_w_0().child(self.render_status(game, cx)))
            .child(flip)
    }

    /// The ways to end or change a running game, apart from its moves.
    fn render_actions(&self, game: &GameSnapshot, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        game.resign_side?;
        let theme = Theme::current(cx);
        let actions = div()
            .id("play-actions")
            .debug_selector(|| "play-actions".to_owned())
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(px(theme.spacing.xs))
            .pt(px(theme.spacing.md))
            .border_t_1()
            .border_color(theme.palette.border)
            .w_full();
        Some(self.render_active_actions(actions, game, cx))
    }

    fn render_active_actions(
        &self,
        mut actions: Stateful<Div>,
        game: &GameSnapshot,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        actions = actions
            .child(self.command_button(CommandId::TakeBack, ButtonKind::Secondary, cx))
            .child(self.command_button(CommandId::Resign, ButtonKind::Secondary, cx))
            .child(self.command_button(CommandId::Abort, ButtonKind::Secondary, cx));
        if let Some(reason) = game.claimable_draw {
            actions = actions.child(self.claim_draw_button(reason, cx));
        }
        if game.can_offer_draw {
            actions =
                actions.child(self.command_button(CommandId::OfferDraw, ButtonKind::Secondary, cx));
        }
        if game.draw_offer.is_some() {
            actions = actions.child(self.command_button(
                CommandId::AcceptDraw,
                ButtonKind::Secondary,
                cx,
            ));
        }
        if game.premove.is_some() {
            actions = actions.child(self.command_button(
                CommandId::CancelPremove,
                ButtonKind::Secondary,
                cx,
            ));
        }
        actions
    }

    fn claim_draw_button(
        &self,
        reason: kingfisher_app::play_engine::DrawReason,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let language = Language::current(cx);
        let reason = draw_reason_text(language, reason);
        let label = tr_args!(
            language,
            "play.action.claim_draw_reason",
            "reason" => reason
        );
        Button::new(
            format!("play-{}", command_slug(CommandId::ClaimDraw)),
            label,
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(move |view, _, window, cx| {
            view.execute_command(CommandId::ClaimDraw, window, cx);
        }))
        .render(cx)
    }

    pub(super) fn command_button(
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
}

fn side_name(game: &GameSnapshot, side: Color) -> String {
    match side {
        Color::White => game.white.name.clone(),
        Color::Black => game.black.name.clone(),
    }
}
