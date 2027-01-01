//! What the rating list of FIDE says about a player, asked for only on request.

#[cfg(test)]
mod tests;

use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, Div, IntoElement, Render, Role, SharedString, Stateful, Window, div,
    prelude::*, px,
};
use kingfisher_app::find_fide_player::{FideError, FidePlayer, FideState};

use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::report_problem::{Problem, problem_box, request_problem};
use crate::translate_text::{Language, format_plain_integer, tr, tr_args};

/// What the rating list asks of the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FindFidePlayerEvent {
    /// Look the shown player up.
    Find,
    /// Show this page in the browser.
    OpenPage(String),
}

type EventHandler = Rc<dyn Fn(FindFidePlayerEvent, &mut App)>;

/// Shows the entries of the rating list with the name of a player.
pub struct FindFidePlayerView {
    state: FideState,
    handler: EventHandler,
}

impl FindFidePlayerView {
    /// Creates a view that sends its events to `handler`.
    pub fn new(handler: impl Fn(FindFidePlayerEvent, &mut App) + 'static) -> Self {
        Self {
            state: FideState::NotAsked,
            handler: Rc::new(handler),
        }
    }

    /// Shows how far the question is.
    pub fn set_state(&mut self, state: FideState, cx: &mut Context<Self>) {
        self.state = state;
        cx.notify();
    }
}

fn note(id: &'static str, text: &'static str, theme: Theme) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .role(Role::Status)
        .aria_label(text)
        .text_size(px(theme.text.sm))
        .text_color(theme.palette.muted_text)
        .child(text)
}

fn error_problem(language: Language, error: &FideError) -> Problem {
    match error {
        FideError::Request(error) => request_problem(language, error),
        FideError::InvalidResponse { .. } => Problem::new(
            tr!(language, "network.error.unusable"),
            tr!(language, "network.action.wait"),
        ),
    }
}

/// Title and name of an entry.
fn entry_name(player: &FidePlayer) -> String {
    let title = player.title.as_deref();
    let parts: Vec<&str> = title.into_iter().chain([player.name.as_str()]).collect();
    parts.join(" ")
}

/// What tells players of the same name apart.
fn entry_person(language: Language, player: &FidePlayer) -> String {
    let born = player.year.map(|year| {
        let year = format_plain_integer(i64::from(year));
        tr_args!(language, "player.fide.born", "year" => year)
    });
    let inactive = tr!(language, "player.fide.inactive").to_owned();
    let parts = [
        player.federation.clone(),
        born,
        player.inactive.then_some(inactive),
    ];
    let parts: Vec<String> = parts.into_iter().flatten().collect();
    parts.join(" · ")
}

/// The ratings the player has.
fn entry_ratings(language: Language, player: &FidePlayer) -> Vec<String> {
    let ratings = [
        (tr!(language, "online.speed.classical"), player.standard),
        (tr!(language, "online.speed.rapid"), player.rapid),
        (tr!(language, "online.speed.blitz"), player.blitz),
    ];
    let rated = |(speed, rating): (&str, Option<u16>)| {
        rating.map(|rating| format!("{speed} {}", format_plain_integer(i64::from(rating))))
    };
    ratings.into_iter().filter_map(rated).collect()
}

/// A muted line whose parts wrap as a whole.
fn details(parts: Vec<String>, theme: Theme) -> Div {
    div()
        .flex()
        .flex_wrap()
        .gap_x(px(theme.spacing.md))
        .text_color(theme.palette.muted_text)
        .children(parts)
}

impl Render for FindFidePlayerView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (theme, language) = (Theme::current(cx), Language::current(cx));
        let part = div().flex().flex_col().gap(px(theme.spacing.xs));
        match &self.state {
            FideState::NotAsked => {
                part.child(self.render_ask(tr!(language, "player.fide.find"), cx))
            }
            FideState::Asking => {
                let text = tr!(language, "player.fide.asking");
                part.child(note("player-fide-asking", text, theme))
            }
            FideState::Found(players) if players.is_empty() => {
                let text = tr!(language, "player.fide.none");
                part.child(note("player-fide-none", text, theme))
            }
            FideState::Found(players) => part
                .gap(px(theme.spacing.md))
                .children(self.render_entries(players, cx)),
            FideState::Failed(error) => {
                let problem = error_problem(language, error);
                part.child(problem_box(cx, "player-fide-problem", &problem))
                    .child(self.render_ask(tr!(language, "online.retry"), cx))
            }
        }
    }
}

impl FindFidePlayerView {
    fn render_ask(&self, label: &'static str, cx: &mut Context<Self>) -> Div {
        let ask = Button::new("player-fide-find", label, ButtonKind::Secondary)
            .on_click(cx.listener(|view, _, _, cx| {
                (view.handler)(FindFidePlayerEvent::Find, cx);
            }))
            .render(cx);
        div().flex().child(ask)
    }

    fn render_entries(&self, players: &[FidePlayer], cx: &mut Context<Self>) -> Vec<AnyElement> {
        let entry = |(index, player)| self.render_entry(index, player, cx).into_any_element();
        players.iter().enumerate().map(entry).collect()
    }

    fn render_entry(
        &self,
        index: usize,
        player: &FidePlayer,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (theme, language) = (Theme::current(cx), Language::current(cx));
        let name = entry_name(player);
        let person = entry_person(language, player);
        let ratings = entry_ratings(language, player);
        let spoken = [name.clone(), person.clone(), ratings.join(", ")];
        let spoken: Vec<String> = spoken.into_iter().filter(|it| !it.is_empty()).collect();
        let id = format!("player-fide-entry-{index}");
        div()
            .id(SharedString::from(id.clone()))
            .debug_selector(move || id)
            .role(Role::Group)
            .aria_label(spoken.join(", "))
            .text_size(px(theme.text.sm))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(theme.spacing.sm))
                    .child(
                        div()
                            .min_w_0()
                            .child(name)
                            .child(details(vec![person], theme)),
                    )
                    .child(self.render_open(index, player, cx)),
            )
            .child(details(ratings, theme))
    }

    fn render_open(
        &self,
        index: usize,
        player: &FidePlayer,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let language = Language::current(cx);
        let (name, page) = (entry_name(player), player.page());
        let spoken = tr_args!(language, "player.fide.open", "name" => name);
        let id = format!("player-fide-open-{index}");
        let label = tr!(language, "help.project.open");
        Button::new(id, label, ButtonKind::Secondary)
            .on_click(cx.listener(move |view, _, _, cx| {
                (view.handler)(FindFidePlayerEvent::OpenPage(page.clone()), cx);
            }))
            .render(cx)
            .aria_label(spoken)
            .flex_none()
    }
}
