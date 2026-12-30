use gpui::{ClickEvent, Context, Role, Stateful, div, prelude::*, px};
use kingfisher_app::find_games::{FindGamesState, FindGamesTab};

use super::{FindGamesEvent, FindGamesView};
use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::translate_text::{Language, tr, tr_plural};

impl FindGamesView {
    pub(super) fn render_tabs(
        &self,
        language: Language,
        state: &FindGamesState,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let mut tabs = div()
            .id("find-tabs")
            .flex()
            .flex_row()
            .items_center()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0();
        for (tab, label) in [
            (FindGamesTab::Games, tr!(language, "find.tab.games")),
            (FindGamesTab::Players, tr!(language, "find.tab.players")),
            (
                FindGamesTab::Tournaments,
                tr!(language, "find.tab.tournaments"),
            ),
        ] {
            let selected = state.tab() == tab;
            let id = match tab {
                FindGamesTab::Games => "find-tab-games",
                FindGamesTab::Players => "find-tab-players",
                FindGamesTab::Tournaments => "find-tab-tournaments",
            };
            let button = Button::new(
                id,
                label,
                if selected {
                    ButtonKind::Primary
                } else {
                    ButtonKind::Quiet
                },
            )
            .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                view.emit(FindGamesEvent::Tab(tab), cx);
            }))
            .render(cx);
            tabs = tabs.child(button);
        }
        tabs
    }

    pub(super) fn render_header(
        &self,
        language: Language,
        state: &FindGamesState,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let count = if state.tab() == FindGamesTab::Games {
            state.total().map(|total| {
                tr_plural!(
                    language,
                    "find.games.count.one",
                    "find.games.count.other",
                    total
                )
            })
        } else if state.tab() == FindGamesTab::Players {
            state.player_total().map(|total| {
                tr_plural!(
                    language,
                    "find.players.count.one",
                    "find.players.count.other",
                    total
                )
            })
        } else {
            state.tournament_total().map(|total| {
                tr_plural!(
                    language,
                    "find.tournaments.count.one",
                    "find.tournaments.count.other",
                    total
                )
            })
        };
        let mut head = div()
            .id("find-header")
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(theme.spacing.md))
            .w_full()
            .min_w_0()
            .child(
                div()
                    .id("find-title")
                    .role(Role::Heading)
                    .aria_level(2)
                    .text_size(px(theme.text.lg))
                    .text_color(theme.palette.text)
                    .child(tr!(language, "find.title")),
            );
        if let Some(count) = count {
            head = head.child(
                div()
                    .id("find-count")
                    .debug_selector(|| "find-count".to_owned())
                    .role(Role::Status)
                    .aria_label(count.clone())
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(count),
            );
        }
        head
    }
}
