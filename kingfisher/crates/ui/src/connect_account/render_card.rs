//! One account with its ratings and what can be done with its games.

use gpui::{Context, Div, Role, SharedString, Stateful, div, prelude::*, px};
use kingfisher_app::allow_network::RequestError;
use kingfisher_app::connect_account::{
    AccountError, AccountKey, Download, DownloadPhase, DownloadResult, KnownAccount, Provider,
    Ratings,
};

use super::choose_account::provider_name;
use super::translate_errors::account_problem;
use super::{ConnectAccountEvent, ConnectAccountView};
use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::report_problem::problem_box;
use crate::translate_text::{Language, tr, tr_args, tr_plural};

/// For example `Blitz 2100 · Rapid 2200`.
fn ratings_text(language: Language, ratings: &Ratings) -> String {
    let rated = [
        (tr!(language, "online.speed.bullet"), ratings.bullet),
        (tr!(language, "online.speed.blitz"), ratings.blitz),
        (tr!(language, "online.speed.rapid"), ratings.rapid),
        (tr!(language, "online.speed.classical"), ratings.classical),
        (
            tr!(language, "online.speed.correspondence"),
            ratings.correspondence,
        ),
        (tr!(language, "accounts.rating.puzzles"), ratings.puzzle),
    ];
    let known = rated.into_iter().filter_map(|(name, rating)| {
        let rating = rating?;
        Some(format!("{name} {rating}"))
    });
    let known: Vec<_> = known.collect();
    if known.is_empty() {
        return tr!(language, "accounts.rating.none").to_owned();
    }
    known.join(" · ")
}

fn title_text(known: &KnownAccount) -> String {
    let profile = known.profile();
    match &profile.title {
        Some(title) => format!("{title} {}", profile.username),
        None => profile.username.clone(),
    }
}

fn download_text(language: Language, download: &Download) -> String {
    let games = tr_plural!(
        language,
        "accounts.games.one",
        "accounts.games.other",
        download.games as u64
    );
    match download.phase {
        DownloadPhase::Receiving => {
            tr_args!(language, "accounts.receiving", "games" => games)
        }
        DownloadPhase::Storing => tr_args!(language, "accounts.storing", "games" => games),
    }
}

fn result_text(language: Language, result: &DownloadResult) -> String {
    if result.new_games == 0 {
        return tr!(language, "accounts.no_new_games").to_owned();
    }
    tr_plural!(
        language,
        "accounts.new_games.one",
        "accounts.new_games.other",
        result.new_games
    )
}

/// A download the user stopped has not failed.
fn failure(result: &DownloadResult) -> Option<&AccountError> {
    let stopped = AccountError::Request(RequestError::Cancelled);
    result.error.as_ref().filter(|error| **error != stopped)
}

/// One account at its place on the page.
#[derive(Clone, Copy)]
pub(super) struct Card<'a> {
    pub(super) index: usize,
    pub(super) known: &'a KnownAccount,
    pub(super) language: Language,
}

/// A button and what it decides.
struct Action {
    button: Button,
    event: ConnectAccountEvent,
}

impl ConnectAccountView {
    pub(super) fn render_card(&self, card: Card<'_>, cx: &mut Context<Self>) -> Stateful<Div> {
        let Card {
            index,
            known,
            language,
        } = card;
        let theme = Theme::current(cx);
        let title = title_text(known);
        let ratings = ratings_text(language, &known.profile().ratings);
        let origin = self.origin_text(language, known);
        let label = format!("{title}, {origin}, {ratings}");
        let muted = |text: String| {
            div()
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.muted_text)
                .child(text)
        };
        div()
            .id(("account", index))
            .debug_selector(move || format!("account-{index}"))
            .role(Role::Group)
            .aria_label(label)
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .w_full()
            .p(px(theme.spacing.md))
            .rounded(px(theme.radius.md))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(theme.spacing.sm))
                    .child(div().min_w_0().text_size(px(theme.text.md)).child(title))
                    .child(render_action(card.remove_action(), cx)),
            )
            .child(muted(origin))
            .child(div().text_size(px(theme.text.sm)).child(ratings))
            .children(self.render_games(card, cx))
            .child(self.render_actions(card, cx))
    }

    fn origin_text(&self, language: Language, known: &KnownAccount) -> String {
        let server = provider_name(known.provider());
        if !known.signed_in() {
            return server.to_owned();
        }
        let state = if self.state.forgets_sign_in(&known.key()) {
            tr!(language, "accounts.signed_in.until_quit")
        } else {
            tr!(language, "accounts.signed_in")
        };
        format!("{server} · {state}")
    }

    /// The download that runs for this account, or how the last one ended.
    fn render_games(&self, card: Card<'_>, cx: &mut Context<Self>) -> Option<Div> {
        let Card {
            index,
            known,
            language,
        } = card;
        let theme = Theme::current(cx);
        let key = known.key();
        let result = self.state.result(&key);
        let text = match self.running(&key) {
            Some(download) => download_text(language, download),
            None => result_text(language, result?),
        };
        let status = div()
            .id(("account-status", index))
            .debug_selector(move || format!("account-status-{index}"))
            .role(Role::Status)
            .aria_label(text.clone())
            .text_size(px(theme.text.sm))
            .child(text);
        let problem = result.and_then(failure).map(|error| {
            let id = SharedString::from(format!("account-problem-{index}"));
            problem_box(cx, id, &account_problem(language, error))
        });
        let games = div()
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .child(status)
            .children(problem);
        Some(games)
    }

    fn running(&self, account: &AccountKey) -> Option<&Download> {
        let download = self.state.download()?;
        download.account.is_same(account).then_some(download)
    }

    fn render_actions(&self, card: Card<'_>, cx: &mut Context<Self>) -> Div {
        let theme = Theme::current(cx);
        let actions = [
            Some(self.load_action(card)),
            card.show_action(),
            card.profile_action(),
            self.sign_action(card),
        ];
        let buttons: Vec<_> = actions
            .into_iter()
            .flatten()
            .map(|action| render_action(action, cx))
            .collect();
        div()
            .flex()
            .flex_wrap()
            .gap(px(theme.spacing.sm))
            .children(buttons)
    }

    fn load_action(&self, card: Card<'_>) -> Action {
        let key = card.known.key();
        if let Some(download) = self.running(&key) {
            let text = tr!(card.language, "accounts.stop");
            let stop = card.button("stop", text, ButtonKind::Secondary);
            return Action {
                button: stop.disabled(download.phase == DownloadPhase::Storing),
                event: ConnectAccountEvent::StopLoading,
            };
        }
        let text = tr!(card.language, "accounts.load_games");
        let load = card.button("load", text, ButtonKind::Secondary);
        Action {
            button: load.disabled(self.state.download().is_some()),
            event: ConnectAccountEvent::LoadGames(key),
        }
    }

    /// Only Lichess has a sign-in.
    fn sign_action(&self, card: Card<'_>) -> Option<Action> {
        let key = card.known.key();
        if key.provider != Provider::Lichess {
            return None;
        }
        if card.known.signed_in() {
            let text = tr!(card.language, "accounts.sign_out");
            return Some(Action {
                button: card.button("sign-out", text, ButtonKind::Quiet),
                event: ConnectAccountEvent::SignOut(key),
            });
        }
        let text = tr!(card.language, "accounts.sign_in.again");
        let sign_in = card.button("sign-in", text, ButtonKind::Quiet);
        Some(Action {
            button: sign_in.disabled(self.state.contact().is_some()),
            event: ConnectAccountEvent::SignIn(Some(key.username)),
        })
    }
}

fn render_action(action: Action, cx: &mut Context<ConnectAccountView>) -> Stateful<Div> {
    let Action { button, event } = action;
    let emit = cx.listener(move |view, _, _, cx| view.emit(event.clone(), cx));
    button.on_click(emit).render(cx)
}

impl Card<'_> {
    fn button(self, name: &str, text: &'static str, kind: ButtonKind) -> Button {
        Button::new(format!("account-{name}-{}", self.index), text, kind)
    }

    /// There is something to show once games were loaded.
    fn show_action(self) -> Option<Action> {
        self.known.games()?;
        let text = tr!(self.language, "accounts.show_games");
        Some(Action {
            button: self.button("show", text, ButtonKind::Secondary),
            event: ConnectAccountEvent::ShowGames(self.known.key()),
        })
    }

    fn profile_action(self) -> Option<Action> {
        self.known.games()?;
        let text = tr!(self.language, "accounts.show_profile");
        Some(Action {
            button: self.button("profile", text, ButtonKind::Secondary),
            event: ConnectAccountEvent::ShowProfile(self.known.key()),
        })
    }

    fn remove_action(self) -> Action {
        let text = tr!(self.language, "accounts.remove");
        let remove = self.button("remove", text, ButtonKind::DangerQuiet);
        Action {
            button: remove.hint(tr!(self.language, "accounts.remove.hint")),
            event: ConnectAccountEvent::Remove(self.known.key()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_ratings_are_told() {
        let mut ratings = Ratings {
            blitz: Some(2100),
            puzzle: Some(2500),
            ..Ratings::default()
        };
        let english = Language::English;
        assert_eq!(ratings_text(english, &ratings), "Blitz 2100 · Puzzles 2500");
        ratings.blitz = None;
        ratings.puzzle = None;
        assert_eq!(ratings_text(english, &ratings), "No ratings yet");
    }
}
