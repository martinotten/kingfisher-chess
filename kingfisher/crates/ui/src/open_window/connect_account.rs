//! Connecting the accounts page to the servers, the key store and the databases.

mod load_games;
mod start_sign_in;

use std::path::Path;
use std::sync::Arc;

use gpui::{App, AppContext as _, Context, Entity, WeakEntity};
use kingfisher_app::connect_account::{ACCOUNTS_KEY, AccountKey, AccountsState, KnownAccounts};
use kingfisher_app::remember_choice::ChoiceStore;
use kingfisher_app::run_jobs::Cancel;

use super::Workspace;
use super::start_workspace::defer_update;
use crate::connect_account::{ConnectAccountEvent, ConnectAccountView};

/// The accounts and their page.
pub(super) struct AccountsPage {
    pub(super) view: Entity<ConnectAccountView>,
    pub(super) state: AccountsState,
    /// Ends the contact with a server.
    contact: Cancel,
    /// Ends the arrival of games.
    receiving: Cancel,
}

impl AccountsPage {
    pub(super) fn load(choices: &dyn ChoiceStore, cx: &mut Context<Workspace>) -> Self {
        let weak = cx.weak_entity();
        let decide = move |event, cx: &mut App| defer_event(weak.clone(), event, cx);
        Self {
            view: cx.new(|cx| ConnectAccountView::new(decide, cx)),
            state: AccountsState::new(KnownAccounts::load(choices).0),
            contact: Cancel::new(),
            receiving: Cancel::new(),
        }
    }
}

fn defer_event(weak: WeakEntity<Workspace>, event: ConnectAccountEvent, cx: &mut App) {
    defer_update(cx, weak, move |workspace, cx| {
        workspace.on_account_event(event, cx);
    });
}

impl Workspace {
    fn on_account_event(&mut self, event: ConnectAccountEvent, cx: &mut Context<Self>) {
        match event {
            ConnectAccountEvent::SignIn(name) => self.sign_in(name.as_deref(), cx),
            ConnectAccountEvent::LookUp(account) => self.look_up_account(account, cx),
            ConnectAccountEvent::CancelContact => {
                self.accounts.contact.cancel();
                self.accounts.state.cancel_contact();
                self.publish_accounts(cx);
            }
            ConnectAccountEvent::LoadGames(account) => self.load_account_games(&account, cx),
            ConnectAccountEvent::StopLoading => self.stop_receiving(),
            ConnectAccountEvent::ShowGames(account) => self.show_account_games(&account, cx),
            ConnectAccountEvent::ShowProfile(account) => self.show_account_profile(&account, cx),
            ConnectAccountEvent::SignOut(account) => self.sign_out(&account, cx),
            ConnectAccountEvent::Remove(account) => self.remove_account(&account, cx),
        }
    }

    /// Ends the arrival of games; those that arrived are still stored.
    pub(super) fn stop_receiving(&mut self) {
        self.accounts.receiving.cancel();
    }

    pub(super) fn publish_accounts(&mut self, cx: &mut Context<Self>) {
        let state = Arc::new(self.accounts.state.clone());
        self.accounts
            .view
            .update(cx, |view, cx| view.show(state, cx));
    }

    /// Shows the accounts and writes the list.
    pub(super) fn accounts_changed(&mut self, cx: &mut Context<Self>) {
        let known = self.accounts.state.known().clone();
        self.save_setting_in_order(ACCOUNTS_KEY, move |store| known.save(store), cx);
        self.publish_accounts(cx);
    }

    fn remove_account(&mut self, account: &AccountKey, cx: &mut Context<Self>) {
        let download = self.accounts.state.download();
        if download.is_some_and(|download| download.account.is_same(account)) {
            self.stop_receiving();
        }
        let known = self.accounts.state.known().find(account);
        if known.is_some_and(|known| known.signed_in()) {
            self.sign_out(account, cx);
        }
        self.accounts.state.forget(account);
        self.accounts_changed(cx);
    }

    /// Follows a database that was renamed to `renamed` or removed.
    pub(super) fn move_account_database(
        &mut self,
        database: &Path,
        renamed: Option<&Path>,
        cx: &mut Context<Self>,
    ) {
        self.accounts.state.move_database(database, renamed);
        self.accounts_changed(cx);
    }
}
