//! Adding an account: signing in through the browser or looking for a player.

use gpui::{ClipboardItem, Context, Div, Role, Stateful, div, prelude::*, px};
use kingfisher_app::connect_account::{AccountKey, Contact, Provider};

use super::translate_errors::account_problem;
use super::{ConnectAccountEvent, ConnectAccountView};
use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::report_problem::problem_box;
use crate::translate_text::{Language, tr, tr_args};

/// The button and server of each way to look for a player.
const LOOK_UPS: [(&str, Provider); 2] = [
    ("accounts-add-lichess", Provider::Lichess),
    ("accounts-add-chess-com", Provider::ChessCom),
];

/// The name of a server, the same in every language.
pub(crate) fn provider_name(provider: Provider) -> &'static str {
    match provider {
        Provider::Lichess => "Lichess",
        Provider::ChessCom => "Chess.com",
    }
}

fn hint(text: &'static str, theme: Theme) -> Div {
    div()
        .text_size(px(theme.text.sm))
        .text_color(theme.palette.muted_text)
        .child(text)
}

impl ConnectAccountView {
    pub(super) fn look_up_first(&self, name: &str, cx: &mut Context<Self>) {
        self.look_up(Provider::Lichess, name, cx);
    }

    fn look_up(&self, provider: Provider, name: &str, cx: &mut Context<Self>) {
        let name = name.trim();
        if !name.is_empty() && self.state.contact().is_none() {
            let account = AccountKey::new(provider, name);
            self.emit(ConnectAccountEvent::LookUp(account), cx);
        }
    }

    pub(super) fn render_add(&self, language: Language, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let title = tr!(language, "accounts.add.title");
        let area = div()
            .id("accounts-add")
            .role(Role::Group)
            .aria_label(title)
            .flex()
            .flex_col()
            .items_start()
            .gap(px(theme.spacing.sm))
            .w_full();
        let area = match self.state.contact() {
            Some(contact) => area.child(self.render_contact(contact, language, cx)),
            None => area
                .child(self.render_sign_in(language, cx))
                .child(self.render_look_up(language, cx)),
        };
        area.children(self.state.contact_error().map(|error| {
            let problem = account_problem(language, error);
            problem_box(cx, "accounts-problem", &problem)
        }))
    }

    fn render_sign_in(&self, language: Language, cx: &mut Context<Self>) -> Div {
        let theme = Theme::current(cx);
        let sign_in = Button::new(
            "accounts-sign-in",
            tr!(language, "accounts.sign_in"),
            ButtonKind::Primary,
        )
        .on_click(cx.listener(|view, _, _, cx| {
            view.emit(ConnectAccountEvent::SignIn(None), cx);
        }))
        .render(cx);
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(theme.spacing.xs))
            .child(sign_in)
            .child(hint(tr!(language, "accounts.sign_in.hint"), theme))
    }

    fn render_look_up(&self, language: Language, cx: &mut Context<Self>) -> Div {
        let theme = Theme::current(cx);
        let empty = self.name.read(cx).text().trim().is_empty();
        let buttons = LOOK_UPS.map(|(id, provider)| {
            let server = provider_name(provider);
            let label = tr_args!(language, "accounts.add.from", "server" => server);
            Button::new(id, label, ButtonKind::Secondary)
                .disabled(empty)
                .on_click(cx.listener(move |view, _, _, cx| {
                    let name = view.name.read(cx).text();
                    view.look_up(provider, &name, cx);
                }))
                .render(cx)
        });
        let name = div()
            .debug_selector(|| "accounts-name".to_owned())
            .flex_1()
            .min_w(px(theme.text.md * 12.0))
            .child(self.name.clone());
        div()
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .child(hint(tr!(language, "accounts.look_up.hint"), theme))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_end()
                    .gap(px(theme.spacing.sm))
                    .w_full()
                    .child(name)
                    .children(buttons),
            )
    }

    fn render_contact(
        &self,
        contact: &Contact,
        language: Language,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let text = match contact {
            Contact::SigningIn { .. } => tr!(language, "accounts.signing_in").to_owned(),
            Contact::LookingUp(account) => tr_args!(
                language,
                "accounts.looking_up",
                "name" => account.username,
                "server" => provider_name(account.provider)
            ),
        };
        let cancel = Button::new(
            "accounts-cancel",
            tr!(language, "common.cancel"),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _, _, cx| view.emit(ConnectAccountEvent::CancelContact, cx)))
        .render(cx);
        let pages = match contact {
            Contact::SigningIn { url } => page_buttons(url, language, cx),
            Contact::LookingUp(_) => Vec::new(),
        };
        div()
            .id("accounts-contact")
            .debug_selector(|| "accounts-contact".to_owned())
            .role(Role::Status)
            .aria_label(text.clone())
            .flex()
            .flex_col()
            .items_start()
            .gap(px(theme.spacing.sm))
            .w_full()
            .text_size(px(theme.text.sm))
            .child(text)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(theme.spacing.sm))
                    .children(pages)
                    .child(cancel),
            )
    }
}

/// For a browser that did not open or is not the right one.
fn page_buttons(
    url: &str,
    language: Language,
    cx: &Context<ConnectAccountView>,
) -> Vec<Stateful<Div>> {
    let open = url.to_owned();
    let copy = url.to_owned();
    vec![
        Button::new(
            "accounts-open-page",
            tr!(language, "accounts.open_page"),
            ButtonKind::Secondary,
        )
        .on_click(move |_, _, cx| cx.open_url(&open))
        .render(cx),
        Button::new(
            "accounts-copy-link",
            tr!(language, "accounts.copy_link"),
            ButtonKind::Secondary,
        )
        .on_click(move |_, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
        })
        .render(cx),
    ]
}
