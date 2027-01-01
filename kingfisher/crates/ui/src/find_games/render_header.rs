use gpui::{ClickEvent, Context, Role, Stateful, div, prelude::*, px};
use kingfisher_app::find_games::{FindGamesState, FindGamesTab};

use super::render_progress::render_header_progress;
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
                    ButtonKind::Chosen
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
        let loading = state.loading() || state.progress().is_some();
        let mut head = div()
            .id("find-header")
            .debug_selector(|| "find-header".to_owned())
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .child(header_line(language, state, theme, cx));
        if loading {
            head = head.child(progress_line(theme));
        }
        head
    }
}

fn progress_line(theme: Theme) -> Stateful<gpui::Div> {
    div()
        .id("find-progress-bar")
        .debug_selector(|| "find-progress-bar".to_owned())
        .h(px(2.0))
        .w_full()
        .rounded(px(theme.radius.full))
        .bg(theme.palette.accent)
}

fn title_with_back(
    language: Language,
    state: &FindGamesState,
    theme: Theme,
    cx: &mut Context<FindGamesView>,
) -> gpui::Div {
    let name = state.database().file_stem().unwrap_or_default();
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme.spacing.sm))
        .min_w_0()
        .child(
            Button::new(
                "find-back",
                tr!(language, "find.back"),
                ButtonKind::Secondary,
            )
            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                view.emit(FindGamesEvent::Back, cx);
            }))
            .render(cx),
        )
        .child(
            div()
                .id("find-title")
                .role(Role::Heading)
                .aria_level(2)
                .text_size(px(theme.text.lg))
                .text_color(theme.palette.text)
                .child(tr!(language, "find.title")),
        )
        .child(
            div()
                .id("find-database")
                .debug_selector(|| "find-database".to_owned())
                .truncate()
                .text_size(px(theme.text.md))
                .text_color(theme.palette.muted_text)
                .child(name.to_string_lossy().into_owned()),
        )
}

fn count_label(count: String, theme: Theme) -> Stateful<gpui::Div> {
    div()
        .id("find-count")
        .debug_selector(|| "find-count".to_owned())
        .role(Role::Status)
        .aria_label(count.clone())
        .text_size(px(theme.text.sm))
        .text_color(theme.palette.muted_text)
        .child(count)
}

/// Changes to the found games, so they are only there while the games are shown.
fn game_buttons(
    language: Language,
    state: &FindGamesState,
    cx: &mut Context<FindGamesView>,
) -> Vec<Stateful<gpui::Div>> {
    if state.tab() != FindGamesTab::Games {
        return Vec::new();
    }
    let selected = state.selected_game();
    let none_found = state.total().unwrap_or(0) == 0;
    let export = Button::new(
        "find-export",
        tr!(language, "find.export"),
        ButtonKind::Quiet,
    )
    .disabled(none_found)
    .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
        view.emit(FindGamesEvent::ExportFound, cx);
    }));
    let copy = Button::new("find-copy", tr!(language, "find.copy"), ButtonKind::Quiet)
        .disabled(none_found)
        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
            view.emit(FindGamesEvent::CopyFound, cx);
        }));
    let label = tr!(language, "clean.game.button");
    let delete = Button::new("find-delete", label, ButtonKind::DangerQuiet)
        .disabled(selected.is_none())
        .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
            if let Some(id) = selected {
                view.emit(FindGamesEvent::AskDelete(id), cx);
            }
        }));
    // Without a filter it would empty the database; removing that is on the other page.
    let delete_found = state.is_filtered().then(|| {
        let label = tr!(language, "clean.found.button");
        Button::new("find-delete-found", label, ButtonKind::DangerQuiet)
            .disabled(none_found)
            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                view.emit(FindGamesEvent::AskDeleteFound, cx);
            }))
    });
    let buttons = [Some(copy), Some(export), Some(delete), delete_found].into_iter();
    buttons.flatten().map(|button| button.render(cx)).collect()
}

fn header_line(
    language: Language,
    state: &FindGamesState,
    theme: Theme,
    cx: &mut Context<FindGamesView>,
) -> Stateful<gpui::Div> {
    let loading = state.loading() || state.progress().is_some();
    let right = if loading {
        render_header_progress(language, state, cx).into_any_element()
    } else {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(theme.spacing.sm))
            .children(tab_count(language, state).map(|count| count_label(count, theme)))
            .children(game_buttons(language, state, cx))
            .into_any_element()
    };
    div()
        .id("find-header-line")
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(theme.spacing.md))
        .min_h(px(theme.grow(32.0)))
        .w_full()
        .min_w_0()
        .child(title_with_back(language, state, theme, cx))
        .child(right)
}

fn tab_count(language: Language, state: &FindGamesState) -> Option<String> {
    match state.tab() {
        FindGamesTab::Games => state.total().map(|total| {
            tr_plural!(
                language,
                "find.games.count.one",
                "find.games.count.other",
                total
            )
        }),
        FindGamesTab::Players => state.player_total().map(|total| {
            tr_plural!(
                language,
                "find.players.count.one",
                "find.players.count.other",
                total
            )
        }),
        FindGamesTab::Tournaments => state.tournament_total().map(|total| {
            tr_plural!(
                language,
                "find.tournaments.count.one",
                "find.tournaments.count.other",
                total
            )
        }),
    }
}
