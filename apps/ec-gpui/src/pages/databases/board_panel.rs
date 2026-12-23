//! Database panel of the analysis board: source and reference selection, and
//! the Stats, Games and Options tabs.

use super::panel_games::{GamesPage, panel_empty_state};
use super::panel_notices::{panel_auth_warning, panel_no_database_warning};
use super::panel_state::{DatabasePanelState, DbPanelSource, DbPanelTab, PANEL_PAGE_SIZE};
use super::panel_stats::{format_count, opening_rows_from_positions};
use super::widgets::dimmed_text;
use super::{DatabaseEntry, alert_box, chip_button};
use crate::Workspace;
use crate::i18n::text as t;
use crate::theme;
use crate::ui::{segment, segment_group, select_option, select_trigger};
use gpui::{Context, Div, Stateful, div, prelude::*, px, relative};

impl DatabasePanelState {
    fn is_loading(&self) -> bool {
        match (self.source, self.tab) {
            (_, DbPanelTab::Options) => false,
            (DbPanelSource::Local, DbPanelTab::Stats) => self.loading_stats,
            (DbPanelSource::Local, DbPanelTab::Games) => self.loading_games,
            _ => self.explorer_loading,
        }
    }
}

impl Workspace {
    pub(crate) fn database_panel(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let panel = &self.databases.panel;
        let reference_open =
            panel.source == DbPanelSource::Local && self.databases.panel_reference_open;
        div()
            .id("db-panel")
            .debug_selector(|| "db-panel".into())
            .flex()
            .flex_col()
            .gap(px(8.))
            .flex_1()
            .min_h_0()
            .min_w_0()
            .w_full()
            .child(self.panel_header(cx))
            .when(reference_open, |d| d.child(self.panel_reference_list(cx)))
            .child(panel_loader(panel.is_loading()))
            .child(panel_tabs(panel.tab, cx))
            .child(self.panel_body(cx))
    }

    fn panel_reference_options(&self) -> impl Iterator<Item = &DatabaseEntry> {
        let entries = self.databases.entries.iter();
        entries.filter(|entry| entry.ready().is_some())
    }

    fn panel_header(&self, cx: &mut Context<Self>) -> Div {
        let panel = &self.databases.panel;
        let mut left = div()
            .flex()
            .items_center()
            .flex_wrap()
            .content_start()
            .gap(px(8.))
            .min_w_0()
            .child(panel_sources(panel.source, cx));
        if panel.source == DbPanelSource::Local {
            left = left.child(self.panel_reference_select(cx));
        }
        let mut header = div()
            .flex()
            .items_center()
            .justify_between()
            .flex_wrap()
            .content_start()
            .gap(px(8.))
            .w_full()
            .min_w_0()
            .child(left);
        if panel.tab != DbPanelTab::Options {
            let matches = format_count(panel.match_count());
            header = header.child(
                div()
                    .whitespace_nowrap()
                    .text_size(px(theme::scaled_font(theme::FONT_SM)))
                    .text_color(theme::text())
                    .child(format!("{matches} {}", t("matches"))),
            );
        }
        header
    }

    fn panel_reference_select(&self, cx: &mut Context<Self>) -> Div {
        let reference = self.databases.panel.reference.as_ref();
        let title = self
            .panel_reference_options()
            .find(|entry| Some(&entry.path) == reference)
            .map(DatabaseEntry::title)
            .unwrap_or_else(|| t("add a database").to_string());
        let trigger = select_trigger(
            "db-panel-reference-select",
            t("Reference database"),
            title,
            self.databases.panel_reference_open,
        )
        .debug_selector(|| "db-panel-reference-select".into())
        .w(px(190.))
        .on_click(cx.listener(|view, _, _, cx| {
            view.databases.panel_reference_open = !view.databases.panel_reference_open;
            cx.notify();
        }));
        div().w(px(190.)).flex_none().child(trigger)
    }

    fn panel_reference_list(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let reference = self.databases.panel.reference.as_ref();
        let mut list = div()
            .id("db-panel-reference-list")
            .debug_selector(|| "db-panel-reference-list".into())
            .flex()
            .flex_col()
            .gap(px(2.))
            .p(px(4.))
            .rounded(px(theme::RADIUS_SM))
            .border_1()
            .border_color(theme::border())
            .bg(theme::overlay());
        if self.panel_reference_options().next().is_none() {
            list = list.child(dimmed_text(t("No games found")).px(px(6.)).py(px(4.)));
        }
        for (index, entry) in self.panel_reference_options().enumerate() {
            let active = reference == Some(&entry.path);
            let path = entry.path.clone();
            list = list.child(
                select_option(("db-panel-ref-option", index), entry.title(), active)
                    .debug_selector(move || format!("db-panel-ref-{index}"))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        cx.stop_propagation();
                        view.databases.panel_reference_open = false;
                        view.database_set_reference(Some(path.clone()), cx);
                    })),
            );
        }
        list
    }

    fn panel_body(&self, cx: &mut Context<Self>) -> Div {
        let panel = &self.databases.panel;
        let body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .gap(px(8.))
            .w_full();
        if panel.source == DbPanelSource::Local && panel.reference.is_none() {
            return body.child(panel_no_database_warning(cx));
        }
        if panel.source.is_explorer() && self.panel_explorer_token().is_none() {
            return body.child(panel_auth_warning(cx));
        }
        let error = match (panel.source, panel.tab) {
            (_, DbPanelTab::Options) => return body.child(self.panel_options_tab(cx)),
            (DbPanelSource::Local, DbPanelTab::Stats) => &panel.stats_error,
            (DbPanelSource::Local, DbPanelTab::Games) => &panel.games_error,
            _ => &panel.explorer_error,
        };
        if let Some(error) = error {
            return body.child(alert_box(
                error.clone(),
                theme::danger(),
                Some("alert-triangle"),
            ));
        }
        if panel.tab == DbPanelTab::Stats {
            self.panel_stats_tab(body, cx)
        } else {
            body.child(self.panel_games_tab(cx))
        }
    }

    fn panel_options_tab(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id("db-panel-options")
            .debug_selector(|| "db-panel-options".into())
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_y_scroll()
            .pr(px(4.))
            .child(match self.databases.panel.source {
                DbPanelSource::Local => self.panel_local_options(cx),
                DbPanelSource::LichessAll => self.panel_lichess_options(cx),
                DbPanelSource::LichessMasters => self.panel_masters_options(),
            })
    }

    fn panel_stats_tab(&self, body: Div, cx: &mut Context<Self>) -> Div {
        let panel = &self.databases.panel;
        let loading = panel.is_loading();
        let rows = if panel.source == DbPanelSource::Local {
            opening_rows_from_positions(&panel.stats)
        } else {
            panel.explorer_openings.clone()
        };
        let body = body.when(loading, |d| d.child(dimmed_text(t("Searching…"))));
        if !rows.is_empty() {
            body.child(self.panel_stats_table(&rows, cx))
        } else if loading {
            body
        } else {
            body.child(panel_empty_state())
        }
    }

    fn panel_games_tab(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let panel = &self.databases.panel;
        if panel.source == DbPanelSource::Local {
            let games = &panel.games;
            let total = panel
                .games_count
                .map_or(games.len(), |count| count.max(0) as usize);
            let page = GamesPage {
                games,
                page: panel.games_page,
                total,
                loading: panel.loading_games,
            };
            return self.panel_games_table(&page, cx);
        }
        let games = &panel.explorer_games;
        let page_size = PANEL_PAGE_SIZE as usize;
        let pages = games.len().div_ceil(page_size).max(1);
        let page = panel.explorer_games_page.clamp(1, pages as i32);
        let visible = games.chunks(page_size).nth(page as usize - 1);
        let page = GamesPage {
            games: visible.unwrap_or_default(),
            page,
            total: games.len(),
            loading: panel.explorer_loading,
        };
        self.panel_games_table(&page, cx)
    }
}

fn panel_sources(selected: DbPanelSource, cx: &mut Context<Workspace>) -> Div {
    let sources = [
        DbPanelSource::Local,
        DbPanelSource::LichessAll,
        DbPanelSource::LichessMasters,
    ];
    segment_group(sources.into_iter().enumerate().map(|(index, source)| {
        let key = source.key();
        segment(
            ("db-panel-source", index),
            source.label(),
            selected == source,
        )
        .debug_selector(move || format!("db-panel-source-{key}"))
        .on_click(cx.listener(move |view, _, _, cx| {
            view.database_panel_set_source(source, cx);
        }))
    }))
}

/// Thin activity bar that keeps its height while nothing is loading.
fn panel_loader(loading: bool) -> Stateful<Div> {
    let background = if loading {
        theme::surface_hover()
    } else {
        theme::surface_hover().opacity(0.0)
    };
    div()
        .id("db-panel-loader")
        .debug_selector(|| "db-panel-loader".into())
        .h(px(4.))
        .w_full()
        .flex_none()
        .rounded_full()
        .overflow_hidden()
        .bg(background)
        .when(loading, |d| {
            d.child(
                div()
                    .h_full()
                    .w(relative(0.4))
                    .rounded_full()
                    .bg(theme::primary()),
            )
        })
}

fn panel_tabs(selected: DbPanelTab, cx: &mut Context<Workspace>) -> Div {
    let mut row = div().flex().items_center().gap(px(4.)).flex_none();
    for (tab, id) in [
        (DbPanelTab::Stats, "db-panel-tab-stats"),
        (DbPanelTab::Games, "db-panel-tab-games"),
        (DbPanelTab::Options, "db-panel-tab-options"),
    ] {
        let label = t(tab.label()).to_string();
        row = row.child(
            chip_button(id, label, selected == tab)
                .debug_selector(move || id.into())
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.focus.focus(window, cx);
                    view.database_panel_tab(tab, cx);
                })),
        );
    }
    row
}
