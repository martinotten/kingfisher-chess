//! One owner for the database pages, their flows and the explorer panel.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use futures_util::StreamExt;
use gpui::{
    AnyElement, AnyView, App, Context, Div, FocusHandle, Focusable, IntoElement, WeakEntity, div,
    prelude::*, px,
};

use kingfisher_app::browse_databases::ManageDatabasesState;
use kingfisher_app::clean_database::{CleanDatabasePort, CleanDatabaseState};
use kingfisher_app::create_database::CreateDatabaseState;
use kingfisher_app::export_games::ExportGamesState;
use kingfisher_app::find_games::FindGamesTab;
use kingfisher_app::import_games::ImportGamesState;
use kingfisher_app::insert_game::InsertGamePort;
use kingfisher_app::remember_choice::ChoiceStore;

use super::browse_databases::BrowseDatabasesPage;
use super::create_database::CreateDatabasePage;
use super::explore_position::ExplorerPage;
use super::export_games::ExportGamesPage;
use super::find_games::{FindGamesPage, FoundJob};
use super::import_games::ImportGamesPage;
use super::report_problems::job_failure_problem;
use super::start_environment::DatabasePorts;
use super::summarize_player::PlayerProfile;
use super::{DialogState, JobFailure, Workspace};
use crate::apply_theme::Theme;
use crate::browse_databases::BrowseDatabasesState;
use crate::save_game::database_running_spec;
use crate::translate_text::Language;

/// Room for the profile of a player.
const PLAYER_WIDTH: f32 = 400.0;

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
    pub(super) insert: Arc<dyn InsertGamePort>,
    /// The database that took the last single game.
    pub(super) last_filled: Option<PathBuf>,
    pub(super) player: PlayerProfile,
    pub(super) clean: Arc<dyn CleanDatabasePort>,
    pub(super) route: DatabaseRoute,
    pub(super) started: bool,
    /// The user chose to stop the running jobs and quit.
    stopping: bool,
}

impl DatabasePage {
    pub(super) fn new(
        ports: &DatabasePorts,
        choices: &dyn ChoiceStore,
        weak: &WeakEntity<Workspace>,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let initial = BrowseDatabasesState {
            catalog: ManageDatabasesState::new(ports.folder.clone()),
            create: CreateDatabaseState::default(),
            import: ImportGamesState::default(),
            export: ExportGamesState::default(),
            clean: CleanDatabaseState::default(),
        };
        let browse =
            BrowseDatabasesPage::new(Arc::clone(&ports.catalog), initial, weak.clone(), cx);
        let find = FindGamesPage::new(Arc::clone(&ports.find), weak.clone(), cx);
        let explorer = ExplorerPage::new(Arc::clone(&ports.explore), choices);
        let create = CreateDatabasePage::new(Arc::clone(&ports.create));
        let import = ImportGamesPage::new(Arc::clone(&ports.import));
        let export =
            ExportGamesPage::new(Arc::clone(&ports.export), Arc::clone(&ports.export_target));
        Self {
            browse,
            find,
            explorer,
            create,
            import,
            export,
            insert: Arc::clone(&ports.insert),
            last_filled: None,
            player: PlayerProfile::new(Arc::clone(&ports.players), weak.clone(), cx),
            clean: Arc::clone(&ports.clean),
            route: DatabaseRoute::Catalogue,
            started: false,
            stopping: false,
        }
    }

    fn busy(&self) -> bool {
        self.browse.state.create.is_running()
            || self.browse.state.import.is_running()
            || self.browse.state.export.is_running()
            || self.browse.state.clean.is_running()
    }

    pub(super) fn focus(&self, cx: &App) -> FocusHandle {
        match self.route {
            DatabaseRoute::Catalogue => self.browse.view.read(cx).focus_handle(cx),
            DatabaseRoute::Find(_) => self.find.view.read(cx).focus_handle(cx),
        }
    }

    /// The current place inside the page.
    pub(super) fn render(&self, cx: &App) -> AnyElement {
        if self.route == DatabaseRoute::Catalogue {
            return self.browse.view.clone().into_any_element();
        }
        let theme = Theme::current(cx);
        let browse = self.browse.view.read(cx);
        let job: Option<AnyView> = self.find.job.map(|job| match job {
            FoundJob::Export => browse.export_progress().into(),
            FoundJob::Copy => browse.import_progress().into(),
        });
        let job = job.map(|view| {
            div()
                .px(px(theme.spacing.lg))
                .pb(px(theme.spacing.sm))
                .child(view)
        });
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(div().flex_1().min_w_0().child(self.find.view.clone()))
                    .children(self.render_player(theme)),
            )
            .children(job)
            .into_any_element()
    }

    /// The chosen player next to the list of players.
    fn render_player(&self, theme: Theme) -> Option<Div> {
        let tab = self.find.state.as_ref()?.tab();
        (tab == FindGamesTab::Players && self.player.is_shown()).then(|| {
            div()
                .w(px(PLAYER_WIDTH))
                .flex_none()
                .border_l_1()
                .border_color(theme.palette.border)
                .child(self.player.view.clone())
        })
    }
}

impl Workspace {
    /// Whether something is still being written into a database.
    pub(super) fn is_filling_databases(&self) -> bool {
        self.databases.busy() || self.accounts.state.download().is_some()
    }

    /// Whether stopped jobs still have to put their files in order.
    pub(super) fn is_stopping_jobs(&self) -> bool {
        self.databases.stopping && self.is_filling_databases()
    }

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
        self.offer_databases(cx);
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
        self.databases.find.job = None;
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

    pub(super) fn handle_database_quit_choice(&mut self, choice: &str, cx: &mut Context<Self>) {
        self.hide_decision_dialog(cx);
        if choice == "quit_database" {
            self.databases.stopping = true;
            self.cancel_database_create();
            self.cancel_database_import();
            self.cancel_database_export();
            self.databases.browse.state.clean.cancel();
            self.stop_receiving();
            // Asks about unsaved games once the jobs have ended.
            self.begin_quit(cx);
        } else {
            self.focus_active(cx);
        }
        cx.notify();
    }

    /// Continues a waiting quit when the last database job is over.
    pub(super) fn database_job_ended(&mut self, cx: &mut Context<Self>) {
        if !self.is_filling_databases() {
            self.databases.stopping = false;
            self.drain_pending_closes(cx);
        }
    }

    /// Lists and statistics of `database` are out of date.
    pub(super) fn database_changed(&mut self, database: &Path, cx: &mut Context<Self>) {
        self.renew_find_games(database, cx);
        self.explored_database_changed(database, cx);
    }

    /// The statistics of `database` are out of date.
    pub(super) fn explored_database_changed(&mut self, database: &Path, cx: &mut Context<Self>) {
        if self.databases.explorer.database.as_deref() == Some(database) {
            self.renew_explorer(cx);
        }
    }

    /// `database` was removed, or renamed to `renamed`.
    pub(super) fn forget_database(
        &mut self,
        database: &Path,
        renamed: Option<&Path>,
        cx: &mut Context<Self>,
    ) {
        self.close_find_games(database);
        if let Some(renamed) = renamed {
            self.tabs.rename_path(database, renamed);
            self.sync_tabs(cx);
            self.schedule_session(cx);
        }
        self.move_account_database(database, renamed, cx);
        if self.databases.explorer.database.as_deref() == Some(database) {
            self.set_explorer_database(renamed.map(Path::to_path_buf), cx);
        }
    }

    /// Reports a job that never came to an end and returns `lost` for it.
    pub(super) fn finished_job<T, E>(
        &mut self,
        result: Result<Result<T, E>, JobFailure>,
        lost: E,
        cx: &mut Context<Self>,
    ) -> Result<T, E> {
        result.unwrap_or_else(|failure| {
            let language = Language::current(cx);
            self.emit_problem(job_failure_problem(language, failure), cx);
            Err(lost)
        })
    }
}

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
