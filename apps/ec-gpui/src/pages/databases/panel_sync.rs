//! Keeps the Database panel in step with the board: follows the position and
//! the active document, and pages through and opens the games it lists.

use super::panel_state::{DbPanelSource, DbPanelTab, PANEL_DEBOUNCE_MS, PANEL_PAGE_SIZE};
use crate::i18n::text as t;
use crate::{Document, Page, PanelTab, Workspace};
use ec_db::NormalizedGame;
use ec_domain::Tree;
use gpui::Context;
use std::path::PathBuf;
use std::time::Duration;

impl Workspace {
    pub(crate) fn databases_cancel_panel(&mut self) {
        self.databases.panel.cancel_requests();
    }

    /// Requests what the panel shows for the current position. Requests are
    /// cancelled while the panel is hidden, and delayed after a move so that
    /// stepping through a game doesn't query every position.
    pub(crate) fn sync_database_panel(&mut self, cx: &mut Context<Self>) {
        if !self.database_panel_active(cx) {
            if self.databases.panel.is_busy() {
                self.databases_cancel_panel();
            }
            return;
        }
        self.adopt_document_panel_state(cx);
        let fen = self.tree(cx).fen();
        let reference = self.panel_ready_reference();
        let panel = &mut self.databases.panel;
        if panel.fen != fen {
            panel.reset_local();
            panel.reset_explorer();
            panel.fen = fen;
            panel.reference = reference;
            self.start_panel_requests_after_pause(cx);
            return;
        }
        if panel.reference != reference {
            panel.reset_local();
            panel.reference = reference;
        }
        self.start_database_panel_requests(cx);
    }

    fn database_panel_active(&self, cx: &Context<Self>) -> bool {
        self.page == Page::Board
            && self.panel_tab == PanelTab::Database
            && self
                .documents
                .get(self.game)
                .is_some_and(|doc| !doc.read(cx).is_play())
    }

    /// Takes over the source, tab and filters stored in the active document.
    fn adopt_document_panel_state(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.documents.get(self.game) else {
            return;
        };
        let doc = doc.read(cx);
        let panel = &mut self.databases.panel;
        let source_changed = panel.source != doc.database_source;
        let local_changed = panel.local != doc.database_local;
        panel.source = doc.database_source;
        panel.tab = doc.database_tab;
        if local_changed {
            panel.local = doc.database_local.clone();
            self.load_panel_local_fields(cx);
            self.databases.panel.reset_local();
        }
        if source_changed {
            self.databases.panel.reset_local();
            self.databases.panel.reset_explorer();
        }
    }

    /// The reference database, unless it is missing or can't be opened.
    fn panel_ready_reference(&self) -> Option<PathBuf> {
        let reference = self.databases.reference.as_ref()?;
        let mut entries = self.databases.entries.iter();
        entries
            .any(|entry| entry.path == *reference && entry.ready().is_some())
            .then(|| reference.clone())
    }

    fn start_panel_requests_after_pause(&mut self, cx: &mut Context<Self>) {
        let panel = &mut self.databases.panel;
        panel.debounce_generation += 1;
        let generation = panel.debounce_generation;
        let pause = Duration::from_millis(PANEL_DEBOUNCE_MS);
        let timer = cx.background_executor().timer(pause);
        cx.spawn(async move |this, cx| {
            timer.await;
            this.update(cx, |view, cx| view.panel_pause_elapsed(generation, cx))
                .ok();
        })
        .detach();
    }

    fn panel_pause_elapsed(&mut self, generation: u64, cx: &mut Context<Self>) {
        let current = self.databases.panel.debounce_generation == generation;
        if current && self.database_panel_active(cx) {
            self.start_database_panel_requests(cx);
            cx.notify();
        }
    }

    fn start_database_panel_requests(&mut self, cx: &mut Context<Self>) {
        if self.databases.panel.source.is_explorer() {
            self.request_explorer_panel(cx);
        } else {
            self.request_local_panel(cx);
        }
    }

    pub(crate) fn database_panel_tab(&mut self, tab: DbPanelTab, cx: &mut Context<Self>) {
        {
            let panel = &mut self.databases.panel;
            if panel.tab == tab {
                return;
            }
            panel.tab = tab;
        }
        let game = self.game;
        if let Some(doc) = self.documents.get(game) {
            doc.update(cx, |doc, _| doc.database_tab = tab);
        }
        self.sync_database_panel(cx);
        cx.notify();
    }

    pub(crate) fn database_panel_set_source(
        &mut self,
        source: DbPanelSource,
        cx: &mut Context<Self>,
    ) {
        if self.databases.panel.source == source {
            return;
        }
        self.databases.panel.source = source;
        self.databases.panel_reference_open = false;
        let game = self.game;
        if let Some(doc) = self.documents.get(game) {
            doc.update(cx, |doc, _| doc.database_source = source);
        }
        self.databases.panel.reset_local();
        self.databases.panel.reset_explorer();
        self.sync_database_panel(cx);
        cx.notify();
    }

    pub(crate) fn database_panel_page(&mut self, page: i32, cx: &mut Context<Self>) {
        let page = page.max(1);
        let panel = &mut self.databases.panel;
        if panel.source.is_explorer() {
            if panel.explorer_games_page != page {
                panel.explorer_games_page = page;
                panel.selected_game = None;
                cx.notify();
            }
            return;
        }
        if panel.games_page == page {
            return;
        }
        panel.games_page = page;
        panel.games_done = None;
        panel.loading_games = false;
        panel.games_generation += 1;
        self.sync_database_panel(cx);
        cx.notify();
    }

    /// The game in row `index` of the visible page.
    fn panel_game(&self, index: usize) -> Option<&NormalizedGame> {
        let panel = &self.databases.panel;
        if !panel.source.is_explorer() {
            return panel.games.get(index);
        }
        let page = panel.explorer_games_page.max(1) as usize;
        let first = (page - 1) * PANEL_PAGE_SIZE as usize;
        panel.explorer_games.get(first + index)
    }

    pub(crate) fn database_panel_select_game(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(id) = self.panel_game(index).map(|game| game.id) {
            self.databases.panel.selected_game = Some(index);
            self.databases.panel.selected_game_id = Some(id);
        }
        cx.notify();
    }

    pub(crate) fn database_panel_open_game(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(game) = self.panel_game(index).cloned() else {
            return;
        };
        if self.databases.panel.source.is_explorer() {
            self.open_explorer_game(&game, cx);
            return;
        }
        let Some(path) = self.databases.panel.reference.clone() else {
            return;
        };
        let mut entries = self.databases.entries.iter();
        let Some(entry) = entries.find(|entry| entry.path == path) else {
            return;
        };
        let (title, managed) = (entry.title(), entry.managed);
        self.open_database_game(&path, &game, managed, &title, cx);
    }

    fn open_explorer_game(&mut self, game: &NormalizedGame, cx: &mut Context<Self>) {
        let tree = match Tree::parse(&game.moves) {
            Ok(tree) => tree,
            Err(error) => {
                self.databases.error = format!("{}: {error}", t("Could not load game"));
                cx.notify();
                return;
            }
        };
        let mut doc = Document::new(tree, None, 0, None);
        doc.custom_title = Some(format!(
            "{} - {}",
            player_name(&game.white),
            player_name(&game.black)
        ));
        self.add_tab(doc, cx);
    }
}

/// `?` for a player without a name.
pub(super) fn player_name(name: &str) -> &str {
    match name.trim() {
        "" => "?",
        name => name,
    }
}
