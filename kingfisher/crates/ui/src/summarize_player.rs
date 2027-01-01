//! The profile of a player: results, ratings over time and openings.

mod draw_ratings;
mod render_openings;
mod render_ratings;
mod render_results;

#[cfg(test)]
mod tests;

use std::rc::Rc;

use gpui::{
    AnyElement, AnyView, App, ClickEvent, Context, Div, IntoElement, Render, Role, SharedString,
    Stateful, Window, div, prelude::*, px,
};
use kingfisher_app::summarize_player::{PlayerState, Speed};

use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::report_problem::{Notice, Problem, render_notice};
use crate::translate_text::{Language, tr, tr_plural};

/// What the user wants from the profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SummarizePlayerEvent {
    /// List the games of the player.
    ShowGames(String),
    /// Count only games of this speed, or all.
    ChooseSpeed(Option<Speed>),
    /// Take the profile away.
    Close,
}

type EventHandler = Rc<dyn Fn(SummarizePlayerEvent, &mut App)>;

/// Shows the profile of the chosen player.
pub struct SummarizePlayerView {
    state: Option<PlayerState>,
    rating_list: Option<AnyView>,
    handler: EventHandler,
}

impl SummarizePlayerView {
    /// Creates an empty profile, which tells `handler` what the user wants.
    pub fn new(handler: impl Fn(SummarizePlayerEvent, &mut App) + 'static) -> Self {
        Self {
            state: None,
            rating_list: None,
            handler: Rc::new(handler),
        }
    }

    /// Shows this player, or nothing.
    pub fn set_state(&mut self, state: Option<PlayerState>, cx: &mut Context<Self>) {
        self.state = state;
        cx.notify();
    }

    /// Shows `view` as the part about the rating list of FIDE.
    pub fn set_rating_list(&mut self, view: AnyView, cx: &mut Context<Self>) {
        self.rating_list = Some(view);
        cx.notify();
    }

    fn render_head(&self, state: &PlayerState, cx: &mut Context<Self>) -> Div {
        let (theme, language) = (Theme::current(cx), Language::current(cx));
        let name = state.name().to_owned();
        let label = tr!(language, "player.show_games");
        let show = Button::new("player-show-games", label, ButtonKind::Secondary)
            .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                (view.handler)(SummarizePlayerEvent::ShowGames(name.clone()), cx);
            }))
            .render(cx);
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(theme.spacing.sm))
            .child(
                div()
                    .id("player-name")
                    .role(Role::Heading)
                    .aria_level(3)
                    .aria_label(SharedString::from(state.name().to_owned()))
                    .min_w_0()
                    .truncate()
                    .text_size(px(theme.text.lg))
                    .child(state.name().to_owned()),
            )
            .child(show.flex_none())
    }

    /// One button for each speed, unless there is nothing to choose.
    fn render_speeds(&self, state: &PlayerState, cx: &mut Context<Self>) -> Option<Div> {
        let (theme, language) = (Theme::current(cx), Language::current(cx));
        let speeds = state.speeds();
        if speeds.len() < 2 {
            return None;
        }
        let choices = std::iter::once(None).chain(speeds.into_iter().map(Some));
        let buttons = choices.map(|speed| {
            let chosen = state.speed() == speed;
            let kind = if chosen {
                ButtonKind::Chosen
            } else {
                ButtonKind::Quiet
            };
            Button::new(speed_id(speed), speed_name(language, speed), kind)
                .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                    (view.handler)(SummarizePlayerEvent::ChooseSpeed(speed), cx);
                }))
                .render(cx)
                .aria_selected(chosen)
        });
        let buttons: Vec<_> = buttons.collect();
        Some(
            div()
                .flex()
                .flex_wrap()
                .gap(px(theme.spacing.xs))
                .children(buttons),
        )
    }

    fn render_profile(&self, state: &PlayerState, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (theme, language) = (Theme::current(cx), Language::current(cx));
        if state.is_reading() {
            let text = tr!(language, "player.reading");
            return vec![note("player-reading", text, theme).into_any_element()];
        }
        if state.error().is_some() {
            let problem = Problem::new(
                tr!(language, "player.error.failed"),
                tr!(language, "player.action.choose_again"),
            );
            let notice = Notice {
                id: "player-error",
                dismiss_id: "player-error-dismiss",
                problem: &problem,
            };
            let close = cx.listener(|view, _: &ClickEvent, _, cx| {
                (view.handler)(SummarizePlayerEvent::Close, cx);
            });
            return vec![render_notice(cx, notice, close).into_any_element()];
        }
        let summary = state.summary();
        let count = u64::from(summary.games);
        let count = tr_plural!(language, "player.games.one", "player.games.other", count);
        let mut parts = Vec::new();
        parts.extend(
            self.render_speeds(state, cx)
                .map(IntoElement::into_any_element),
        );
        parts.push(note("player-games", count, theme).into_any_element());
        parts.push(render_results::render_results(summary, cx).into_any_element());
        parts.push(render_ratings::render_ratings(summary, cx).into_any_element());
        parts.extend(self.rating_list.clone().map(|view| {
            let title = tr!(language, "player.fide");
            let part = section("player-fide", title, theme);
            part.child(view).into_any_element()
        }));
        parts.push(render_openings::render_openings(summary, cx).into_any_element());
        parts
    }
}

fn note(id: &'static str, text: impl Into<SharedString>, theme: Theme) -> Stateful<Div> {
    let text = text.into();
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .role(Role::Status)
        .aria_label(text.clone())
        .text_size(px(theme.text.sm))
        .text_color(theme.palette.muted_text)
        .child(text)
}

/// A titled part of the profile.
fn section(id: &'static str, title: &'static str, theme: Theme) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .child(
            div()
                .id(SharedString::from(format!("{id}-title")))
                .role(Role::Heading)
                .aria_level(4)
                .aria_label(title)
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.muted_text)
                .child(title),
        )
}

fn speed_name(language: Language, speed: Option<Speed>) -> &'static str {
    match speed {
        None => tr!(language, "player.speed.all"),
        Some(Speed::Bullet) => tr!(language, "online.speed.bullet"),
        Some(Speed::Blitz) => tr!(language, "online.speed.blitz"),
        Some(Speed::Rapid) => tr!(language, "online.speed.rapid"),
        Some(Speed::Classical) => tr!(language, "online.speed.classical"),
        Some(Speed::Correspondence) => tr!(language, "online.speed.correspondence"),
    }
}

fn speed_id(speed: Option<Speed>) -> &'static str {
    match speed {
        None => "player-speed-all",
        Some(Speed::Bullet) => "player-speed-bullet",
        Some(Speed::Blitz) => "player-speed-blitz",
        Some(Speed::Rapid) => "player-speed-rapid",
        Some(Speed::Classical) => "player-speed-classical",
        Some(Speed::Correspondence) => "player-speed-correspondence",
    }
}

impl Render for SummarizePlayerView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(cx);
        let page = div()
            .id("player-view")
            .debug_selector(|| "player-view".to_owned())
            .size_full()
            .overflow_y_scroll()
            .p(px(theme.spacing.lg))
            .flex()
            .flex_col()
            .gap(px(theme.spacing.md))
            .bg(theme.palette.background)
            .text_color(theme.palette.text);
        let Some(state) = self.state.clone() else {
            return page;
        };
        page.child(self.render_head(&state, cx))
            .children(self.render_profile(&state, cx))
    }
}
