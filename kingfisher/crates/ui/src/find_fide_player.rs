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

/// What tells players of the same name apart, and their ratings.
fn entry_details(language: Language, player: &FidePlayer) -> String {
    let number = |number: u16| format_plain_integer(i64::from(number));
    let rating =
        |label: &str, rating: Option<u16>| rating.map(|it| format!("{label} {}", number(it)));
    let born = player.year.map(|year| {
        let year = number(year);
        tr_args!(language, "player.fide.born", "year" => year)
    });
    let inactive = tr!(language, "player.fide.inactive").to_owned();
    let parts = [
        player.federation.clone(),
        born,
        rating(tr!(language, "online.speed.classical"), player.standard),
        rating(tr!(language, "online.speed.rapid"), player.rapid),
        rating(tr!(language, "online.speed.blitz"), player.blitz),
        player.inactive.then_some(inactive),
    ];
    let parts: Vec<String> = parts.into_iter().flatten().collect();
    parts.join(" · ")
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
            FideState::Found(players) => part.children(self.render_entries(players, cx)),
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
        let (theme, language) = (Theme::current(cx), Language::current(cx));
        let entry = |(index, player): (usize, &FidePlayer)| {
            let (name, page) = (entry_name(player), player.page());
            let open = tr_args!(language, "player.fide.open", "name" => name.as_str());
            let id = format!("player-fide-open-{index}");
            let label = tr!(language, "help.project.open");
            let open = Button::new(id, label, ButtonKind::Secondary)
                .on_click(cx.listener(move |view, _, _, cx| {
                    (view.handler)(FindFidePlayerEvent::OpenPage(page.clone()), cx);
                }))
                .render(cx)
                .aria_label(open)
                .flex_none();
            let details = entry_details(language, player);
            let id = format!("player-fide-entry-{index}");
            div()
                .id(SharedString::from(id.clone()))
                .debug_selector(move || id)
                .role(Role::Group)
                .aria_label(format!("{name}, {details}"))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(theme.spacing.sm))
                .child(
                    div().min_w_0().child(name).child(
                        div()
                            .text_size(px(theme.text.sm))
                            .text_color(theme.palette.muted_text)
                            .child(details),
                    ),
                )
                .child(open)
                .into_any_element()
        };
        players.iter().enumerate().map(entry).collect()
    }
}
