//! Putting the accounts page together.

use gpui::{Context, IntoElement, Render, Role, Window, div, prelude::*, px};

use super::ConnectAccountView;
use super::render_card::Card;
use crate::apply_theme::{EmptyState, Theme};
use crate::translate_text::{Language, tr};

/// The widest useful line on the page in multiples of the text size.
const PAGE_WIDTH: f32 = 52.0;

impl Render for ConnectAccountView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        self.translate(language, cx);
        let title = tr!(language, "accounts.title");
        let accounts = self.state.known().list();
        let cards = accounts.iter().enumerate();
        let cards: Vec<_> = cards
            .map(|(index, known)| {
                let card = Card {
                    index,
                    known,
                    language,
                };
                self.render_card(card, cx)
            })
            .collect();
        let empty = EmptyState::new(
            "accounts-empty",
            tr!(language, "accounts.empty.title"),
            tr!(language, "accounts.empty.description"),
        );
        let page = div()
            .flex()
            .flex_col()
            .gap(px(theme.spacing.lg))
            .w_full()
            .max_w(px(theme.text.md * PAGE_WIDTH))
            .p(px(theme.spacing.lg))
            .child(
                div()
                    .id("accounts-title")
                    .role(Role::Heading)
                    .aria_label(title)
                    .text_size(px(theme.text.lg))
                    .child(title),
            )
            .child(self.render_add(language, cx))
            .when(cards.is_empty(), |page| page.child(empty.render(cx)))
            .children(cards);
        div()
            .id("connect-account-view")
            .debug_selector(|| "connect-account-view".to_owned())
            .role(Role::Main)
            .aria_label(title)
            .track_focus(&self.focus)
            .size_full()
            .overflow_y_scroll()
            .bg(theme.palette.background)
            .text_color(theme.palette.text)
            .child(page)
    }
}

impl ConnectAccountView {
    fn translate(&self, language: Language, cx: &mut Context<Self>) {
        self.name.update(cx, |name, cx| {
            name.set_label(tr!(language, "accounts.name.label"), cx);
            name.set_placeholder(tr!(language, "accounts.name.placeholder"), cx);
        });
    }
}
