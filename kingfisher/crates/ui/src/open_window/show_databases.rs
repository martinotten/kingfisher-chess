//! One owner for the database pages, their flows and the explorer panel.

use std::path::PathBuf;
use std::sync::Arc;

use futures_util::StreamExt;
use gpui::{AnyElement, Context, FocusHandle, Focusable, WeakEntity, div, prelude::*};

use kingfisher_app::browse_databases::ManageDatabasesState;
use kingfisher_app::create_database::CreateDatabaseState;
use kingfisher_app::export_games::ExportGamesState;
use kingfisher_app::import_games::ImportGamesState;
use kingfisher_app::remember_choice::ChoiceStore;

use super::browse_databases::BrowseDatabasesPage;
use super::create_database::CreateDatabasePage;
use super::export_games::ExportGamesPage;
use super::explore_position::ExplorerPage;
use super::find_games::FindGamesPage;
use super::import_games::ImportGamesPage;
use super::start_environment::DatabasePorts;
use super::{DialogState, Workspace};
use crate::browse_databases::BrowseDatabasesState;
use crate::save_game::database_running_spec;
use crate::translate_text::Language;

/// Which databases screen is shown inside the Databases page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum DatabaseRoute {
    /// The database catalogue with create, import and export.
    Catalogue,
    /// Game search for one database.
    Find(PathBuf),
}

/// State and views owned by the Databases page.
pub(super) struct DatabasePage {
    pub(super) browse: BrowseDatabasesPage,
    pub(super) find: FindGamesPage,
    pub(super) explorer: ExplorerPage,
    pub(super) create: CreateDatabasePage,
    pub(super) import: ImportGamesPage,
    pub(super) export: ExportGamesPage,
    pub(super) route: DatabaseRoute,
    pub(super) folder: PathBuf,
    pub(super) started: bool,
}

impl DatabasePage {
    pub(super) fn new(
        ports: &DatabasePorts,
        choices: &dyn ChoiceStore,
        weak: WeakEntity<Workspace>,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let initial = BrowseDatabasesState {
            catalog: ManageDatabasesState::new(ports.folder.clone()),
            create: CreateDatabaseState::default(),
            import: ImportGamesState::default(),
            export: ExportGamesState::default(),
        };
        let browse = BrowseDatabasesPage::new(
            Arc::clone(&ports.catalog),
            initial,
            weak.clone(),
            cx,
        );
        let find = FindGamesPage::new(Arc::clone(&ports.find), weak.clone(), cx);
        let explorer = ExplorerPage::new(Arc::clone(&ports.explore), choices);
        let create = CreateDatabasePage::new(Arc::clone(&ports.create));
        let import = ImportGamesPage::new(Arc::clone(&ports.import));
        let export = ExportGamesPage::new(
            Arc::clone(&ports.export),
            Arc::clone(&ports.export_target),
        );
        Self {
            browse,
            find,
            explorer,
            create,
            import,
            export,
            route: DatabaseRoute::Catalogue,
            folder: ports.folder.clone(),
            started: false,
        }
    }

    pub(super) fn busy(&self) -> bool {
        self.browse.state.create.is_running()
            || self.browse.state.import.is_running()
            || self.browse.state.export.is_running()
    }

    pub(super) fn focus(&self, cx: &Context<Workspace>) -> FocusHandle {
        match self.route {
            DatabaseRoute::Catalogue => {
                self.browse.view.read(cx).focus_handle(cx)
            }
            DatabaseRoute::Find(_) => self.find.view.read(cx).focus_handle(cx),
        }
    }

    pub(super) fn render(&self, _cx: &mut Context<Workspace>) -> AnyElement {
        match self.route {
            DatabaseRoute::Catalogue => div()
                .size_full()
                .child(self.browse.view.clone())
                .into_any_element(),
            DatabaseRoute::Find(_) => div()
                .size_full()
                .child(self.find.view.clone())
                .into_any_element(),
        }
    }
}

impl Workspace {
    pub(super) fn show_databases_page(&mut self, cx: &mut Context<Self>) {
        if !self.databases.started {
            self.databases.started = true;
            self.refresh_catalogue(cx);
        }
        self.focus_active(cx);
        cx.notify();
    }

    pub(super) fn publish_databases(&mut self, cx: &mut Context<Self>) {
        let snapshot = Arc::new(self.databases.browse.state.clone());
        *self.databases.browse.slot.borrow_mut() = Some(snapshot);
        let view = self.databases.browse.view.clone();
        view.update(cx, |view, cx| view.refresh(cx));
        cx.notify();
    }

    pub(super) fn show_database_catalogue(&mut self, cx: &mut Context<Self>) {
        self.databases.route = DatabaseRoute::Catalogue;
        self.publish_databases(cx);
        self.focus_active(cx);
        cx.notify();
    }

    pub(super) fn show_database_find(&mut self, database: PathBuf, cx: &mut Context<Self>) {
        self.databases.route = DatabaseRoute::Find(database.clone());
        self.open_find_games_database(database, cx);
        self.focus_active(cx);
        cx.notify();
    }

    pub(super) fn show_database_quit_dialog(&mut self, cx: &mut Context<Self>) {
        let language = Language::current(cx);
        let spec = database_running_spec(language);
        self.decision_dialog
            .update(cx, |view, cx| view.show(spec, cx));
        self.dialogs.dialog = Some(DialogState::DatabaseRunning);
        self.focus_active(cx);
        cx.notify();
    }

    pub(super) fn handle_database_quit_choice(
        &mut self,
        choice: &str,
        cx: &mut Context<Self>,
    ) {
        self.hide_decision_dialog(cx);
        if choice == "quit_database" {
            self.cancel_database_jobs(cx);
            self.begin_quit_flush(cx);
        } else {
            self.focus_active(cx);
        }
        cx.notify();
    }

    pub(super) fn cancel_database_jobs(&mut self, cx: &mut Context<Self>) {
        self.cancel_database_create(cx);
        self.cancel_database_import(cx);
        self.cancel_database_export(cx);
        self.hide_explorer(cx);
    }
}

/// Forwards a stream of job updates from a worker thread to the window.
pub(super) fn forward_updates<T: Send + 'static>(
    cx: &mut Context<Workspace>,
    mut receiver: futures_channel::mpsc::UnboundedReceiver<T>,
    apply: impl Fn(&mut Workspace, T, &mut Context<Workspace>) + 'static,
) {
    let weak = cx.weak_entity();
    cx.spawn(async move |_, cx| {
        while let Some(update) = receiver.next().await {
            let updated = weak.update(cx, |workspace, cx| apply(workspace, update, cx));
            if updated.is_err() {
                break;
            }
        }
    })
    .detach();
}
