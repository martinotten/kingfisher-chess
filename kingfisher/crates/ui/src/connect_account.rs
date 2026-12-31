//! The accounts page: adding accounts, their ratings, and loading their games.

mod choose_account;
mod render_accounts;
mod render_card;
mod translate_errors;

#[cfg(test)]
mod tests;

pub(crate) use self::choose_account::provider_name;

use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, AppContext as _, Context, Entity, FocusHandle, Focusable};
use kingfisher_app::connect_account::{AccountKey, AccountsState};

use crate::enter_text::TextInputView;
use crate::translate_text::{Language, tr};

/// What the user decided.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectAccountEvent {
    /// Sign in to Lichess in the browser, as this user if a name is given.
    SignIn(Option<String>),
    /// Look for a player and add the account.
    LookUp(AccountKey),
    /// Stop waiting for a server.
    CancelContact,
    /// Load the games that are not in the database yet.
    LoadGames(AccountKey),
    /// Stop loading; what arrived is kept.
    StopLoading,
    /// Show the games that were loaded.
    ShowGames(AccountKey),
    /// Show ratings over time, results and openings of the loaded games.
    ShowProfile(AccountKey),
    /// End the sign-in but keep the account on the list.
    SignOut(AccountKey),
    /// Take the account off the list.
    Remove(AccountKey),
}

type EventHandler = Rc<dyn Fn(ConnectAccountEvent, &mut App)>;

/// The accounts page.
pub struct ConnectAccountView {
    state: Arc<AccountsState>,
    name: Entity<TextInputView>,
    focus: FocusHandle,
    handler: EventHandler,
}

impl ConnectAccountView {
    /// Creates the page; `handler` receives what the user decides.
    pub fn new(
        handler: impl Fn(ConnectAccountEvent, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        let language = Language::current(cx);
        let changed = cx.weak_entity();
        let entered = cx.weak_entity();
        let label = tr!(language, "accounts.name.label");
        let name = cx.new(|cx| {
            TextInputView::new(cx, tr!(language, "accounts.name.placeholder"), label, false)
                .on_change(move |_, cx| {
                    let _gone = changed.update(cx, |_, cx| cx.notify());
                })
                .on_submit(move |name, _, cx| {
                    let _gone = entered.update(cx, |view, cx| view.look_up_first(&name, cx));
                })
        });
        Self {
            state: Arc::default(),
            name,
            focus: cx.focus_handle(),
            handler: Rc::new(handler),
        }
    }

    /// Shows what is known about the accounts now.
    pub fn show(&mut self, state: Arc<AccountsState>, cx: &mut Context<Self>) {
        let added = state.known().list().len() > self.state.known().list().len();
        if added {
            self.name.update(cx, |name, cx| name.set_text("", cx));
        }
        self.state = state;
        cx.notify();
    }

    fn emit(&self, event: ConnectAccountEvent, cx: &mut App) {
        (self.handler)(event, cx);
    }
}

impl Focusable for ConnectAccountView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
