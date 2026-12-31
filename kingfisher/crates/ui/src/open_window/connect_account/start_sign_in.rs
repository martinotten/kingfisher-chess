//! Signing in and out, and looking for players.

use std::sync::Arc;
use std::time::Duration;

use gpui::Context;
use kingfisher_app::connect_account::{
    AccessToken, AccountError, AccountKey, AccountSession, CallbackPage, Contact,
};
use kingfisher_app::explore_online::OnlineSource;
use kingfisher_app::run_jobs::Cancel;

use super::super::Workspace;
use super::super::request_online::wait_for;
use crate::report_problem::Problem;
use crate::translate_text::{Language, tr};

impl Workspace {
    /// Asks for the tokens of the accounts that were signed in when the program ended.
    pub(in crate::open_window) fn load_stored_tokens(&mut self, cx: &mut Context<Self>) {
        for account in self.accounts.state.stored_sessions() {
            let flow = Arc::clone(&self.services.accounts.flow);
            let asked = account.clone();
            let answer = async move { flow.stored_token(asked).await };
            let take = move |workspace: &mut Self, answer, cx: &mut Context<Self>| {
                workspace.take_stored_token(&account, answer, cx);
            };
            wait_for(Duration::ZERO, answer, take, cx).detach();
        }
    }

    fn take_stored_token(
        &mut self,
        account: &AccountKey,
        answer: Result<Option<AccessToken>, AccountError>,
        cx: &mut Context<Self>,
    ) {
        // A key store that does not answer now may do so after the next start.
        if let Ok(token) = answer {
            self.accounts.state.take_stored_token(account, token);
            self.accounts_changed(cx);
            self.ask_lichess_again(cx);
        }
    }

    fn begin_contact(&mut self, contact: Contact) -> (u64, Cancel) {
        self.accounts.contact.cancel();
        self.accounts.contact = Cancel::new();
        let number = self.accounts.state.begin_contact(contact);
        (number, self.accounts.contact.clone())
    }

    fn finish_contact(
        &mut self,
        number: u64,
        answer: Result<AccountSession, AccountError>,
        cx: &mut Context<Self>,
    ) {
        if self.accounts.state.finish_contact(number, answer) {
            self.accounts_changed(cx);
            self.ask_lichess_again(cx);
        }
    }

    pub(super) fn sign_in(&mut self, name: Option<&str>, cx: &mut Context<Self>) {
        let language = Language::current(cx);
        let page = CallbackPage::new(
            tr!(language, "accounts.page.done"),
            tr!(language, "accounts.page.failed"),
        );
        let flow = &self.services.accounts.flow;
        match flow.start_lichess_sign_in(name, page) {
            Ok(pending) => {
                let url = pending.auth_url().to_owned();
                cx.open_url(&url);
                let (number, cancel) = self.begin_contact(Contact::SigningIn { url });
                let answer = async move { pending.complete(&cancel).await };
                let take = move |workspace: &mut Self, answer, cx: &mut Context<Self>| {
                    workspace.finish_sign_in(number, answer, cx);
                };
                wait_for(Duration::ZERO, answer, take, cx).detach();
            }
            Err(error) => self.accounts.state.refuse_contact(error),
        }
        self.publish_accounts(cx);
    }

    fn finish_sign_in(
        &mut self,
        number: u64,
        answer: Result<AccountSession, AccountError>,
        cx: &mut Context<Self>,
    ) {
        if answer.is_ok() {
            // The browser is in front.
            cx.activate(true);
        }
        self.finish_contact(number, answer, cx);
    }

    pub(super) fn look_up_account(&mut self, account: AccountKey, cx: &mut Context<Self>) {
        let (number, cancel) = self.begin_contact(Contact::LookingUp(account.clone()));
        let flow = Arc::clone(&self.services.accounts.flow);
        let answer = async move {
            let AccountKey { provider, username } = account;
            flow.look_up(provider, &username, &cancel).await
        };
        let take = move |workspace: &mut Self, answer, cx: &mut Context<Self>| {
            workspace.finish_contact(number, answer, cx);
        };
        wait_for(Duration::ZERO, answer, take, cx).detach();
        self.publish_accounts(cx);
    }

    /// The account counts as signed out at once, whatever the server answers.
    pub(super) fn sign_out(&mut self, account: &AccountKey, cx: &mut Context<Self>) {
        let Some(session) = self.accounts.state.session(account) else {
            return;
        };
        self.accounts.state.end_session(account);
        self.accounts_changed(cx);
        let flow = Arc::clone(&self.services.accounts.flow);
        let answer = async move { flow.sign_out(&session, &Cancel::new()).await };
        let take = |workspace: &mut Self, answer: Result<(), AccountError>, cx: &mut Context<_>| {
            if answer.is_err() {
                let language = Language::current(cx);
                let problem = Problem::new(
                    tr!(language, "accounts.sign_out.kept"),
                    tr!(language, "accounts.sign_out.action"),
                );
                workspace.emit_problem(problem, cx);
            }
        };
        wait_for(Duration::ZERO, answer, take, cx).detach();
    }

    /// Asks again what Lichess refused to tell before the sign-in.
    fn ask_lichess_again(&mut self, cx: &mut Context<Self>) {
        let source = self.explorer.online.settings.source;
        let signed_in = self.accounts.state.lichess_token().is_some();
        if signed_in && source == Some(OnlineSource::Lichess) {
            self.explorer.online.question.stop();
            self.refresh_online(cx);
        }
    }
}
