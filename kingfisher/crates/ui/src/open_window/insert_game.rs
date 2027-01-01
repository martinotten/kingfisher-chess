//! Saving a game into a database, or back into the one it came from.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{AppContext as _, Context, Entity};
use kingfisher_app::arrange_tabs::{Page, TabId};
use kingfisher_app::edit_game::{DatabasePlace, EditedGame, GameOrigin};
use kingfisher_app::find_games::FindGamesRequest;
use kingfisher_app::insert_game::{InsertGameError, InsertGameRequest};
use kingfisher_domain::edit_tree::Revision;

use super::arrange_workspace::{WaitingSave, WaitingSaveKind};
use super::show_overlay::Overlay;
use super::show_page::Section;
use super::{SaveContinuation, Workspace};
use crate::insert_game::{DatabaseChoice, InsertEvent, InsertGameView, Inserted, error_problem};
use crate::translate_text::Language;

/// The open dialog and what it puts into the chosen database.
pub(super) struct InsertState {
    pub(super) view: Entity<InsertGameView>,
    subject: InsertSubject,
}

pub(super) enum InsertSubject {
    /// The game of this tab.
    Tab(TabId),
    /// Everything this search finds.
    Found(Box<FindGamesRequest>),
}

impl InsertSubject {
    fn is_from(&self, database: &Path) -> bool {
        matches!(self, Self::Found(search) if search.database == database)
    }
}

/// Writing the game of a tab into a database.
pub(super) struct Insertion {
    pub(super) tab_id: TabId,
    pub(super) database: PathBuf,
    /// The stored game it replaces; without one the game is added.
    pub(super) replaces: Option<u64>,
    pub(super) continuation: SaveContinuation,
}

impl Workspace {
    pub(super) fn ask_for_database(&mut self, cx: &mut Context<Self>) {
        let Some(tab_id) = self.tabs.active().filter(|_| self.active_game_present()) else {
            return;
        };
        self.ask_database_for(InsertSubject::Tab(tab_id), cx);
    }

    pub(super) fn ask_database_for(&mut self, subject: InsertSubject, cx: &mut Context<Self>) {
        let inserted = match &subject {
            InsertSubject::Tab(_) => Inserted::Game,
            InsertSubject::Found(_) => Inserted::FoundGames,
        };
        let weak = cx.weak_entity();
        let handler = move |event, cx: &mut gpui::App| {
            super::start_workspace::defer_update(cx, weak.clone(), move |workspace, cx| {
                workspace.on_insert_event(event, cx);
            });
        };
        let view = cx.new(|cx| InsertGameView::new(inserted, handler, cx));
        self.show_overlay(Overlay::Insert(InsertState { view, subject }), cx);
        if self.databases.started {
            self.offer_databases(cx);
        } else {
            self.databases.started = true;
            self.refresh_catalogue(cx);
        }
    }

    /// Tells the open dialog which databases there are, the last used one first.
    pub(super) fn offer_databases(&mut self, cx: &mut Context<Self>) {
        let Some(Overlay::Insert(state)) = &self.overlay else {
            return;
        };
        let catalog = &self.databases.browse.state.catalog;
        if catalog.loading() && catalog.entries().is_empty() {
            return;
        }
        let usable = catalog.entries().iter().filter(|entry| entry.is_usable());
        let usable = usable.filter(|entry| !state.subject.is_from(&entry.path));
        let mut choices: Vec<_> = usable
            .map(|entry| DatabaseChoice {
                path: entry.path.clone(),
                title: entry.title(),
                games: entry.info.as_ref().map(|info| info.games),
            })
            .collect();
        let last = self.databases.last_filled.as_deref();
        choices.sort_by_key(|choice| Some(choice.path.as_path()) != last);
        state.view.update(cx, |view, cx| view.show(choices, cx));
        self.focus_active(cx);
    }

    fn on_insert_event(&mut self, event: InsertEvent, cx: &mut Context<Self>) {
        let Some(Overlay::Insert(state)) = self.close_overlay(cx) else {
            return;
        };
        match event {
            InsertEvent::Save(database) => match state.subject {
                InsertSubject::Tab(tab_id) => {
                    let insertion = Insertion {
                        tab_id,
                        database,
                        replaces: None,
                        continuation: SaveContinuation::Manual,
                    };
                    self.insert_game(insertion, cx);
                }
                InsertSubject::Found(search) => self.copy_found_games(*search, database, cx),
            },
            InsertEvent::ShowDatabases => self.show_section(Section::Page(Page::Databases), cx),
            InsertEvent::Cancel => self.drain_pending_closes(cx),
        }
    }

    /// Adds the game of a tab to a database, once running saves of it are over.
    pub(super) fn insert_game(&mut self, insertion: Insertion, cx: &mut Context<Self>) {
        if self.saving.saving.contains_key(&insertion.tab_id) {
            self.saving.queue_waiting(WaitingSave {
                tab_id: insertion.tab_id,
                continuation: insertion.continuation,
                kind: WaitingSaveKind::Database(insertion.database),
            });
            return;
        }
        self.databases.last_filled = Some(insertion.database.clone());
        self.write_into_database(insertion, cx);
    }

    /// Writes a game that came from a database back into its place there.
    pub(super) fn save_into_origin(
        &mut self,
        tab_id: TabId,
        continuation: SaveContinuation,
        cx: &mut Context<Self>,
    ) -> bool {
        let game = self.game_of(tab_id);
        let Some(GameOrigin::Database(place)) = game.map(EditedGame::origin) else {
            return false;
        };
        let insertion = Insertion {
            tab_id,
            database: place.path.clone(),
            replaces: Some(place.game_id),
            continuation,
        };
        self.write_into_database(insertion, cx);
        true
    }

    pub(super) fn game_of(&self, tab_id: TabId) -> Option<&EditedGame> {
        self.tabs.tab(tab_id)?.content().as_game()
    }

    fn write_into_database(&mut self, insertion: Insertion, cx: &mut Context<Self>) {
        let Some(game) = self.game_of(insertion.tab_id) else {
            return;
        };
        let revision = game.revision();
        let request = InsertGameRequest {
            database: insertion.database.clone(),
            replaces: insertion.replaces,
            pgn: game.pgn(),
        };
        self.saving.begin_saving(insertion.tab_id);
        self.saving.inserting.insert(insertion.tab_id);
        let port = Arc::clone(&self.databases.insert);
        self.spawn_job(
            cx,
            move || port.insert_game(&request),
            move |workspace, result, cx| {
                let result = workspace.finished_job(result, InsertGameError::Interrupted, cx);
                let written = result.map(|game_id| (game_id, revision));
                workspace.game_inserted(insertion, written, cx);
            },
        );
    }

    fn game_inserted(
        &mut self,
        insertion: Insertion,
        written: Result<(u64, Revision), InsertGameError>,
        cx: &mut Context<Self>,
    ) {
        let Insertion {
            tab_id,
            database,
            continuation,
            ..
        } = insertion;
        self.saving.finish_saving(tab_id);
        self.saving.inserting.remove(&tab_id);
        match written {
            Ok((game_id, revision)) => {
                self.database_changed(&database, cx);
                self.refresh_catalogue(cx);
                let place = DatabasePlace {
                    path: database,
                    game_id,
                };
                self.tabs.apply_inserted(tab_id, place, revision);
                self.sync_tabs(cx);
                self.reload_active_game_view(cx);
                self.schedule_session(cx);
                self.continue_after_save(tab_id, continuation, cx);
            }
            Err(error) => {
                let problem = error_problem(Language::current(cx), &error);
                self.emit_problem(problem, cx);
                self.abort_continuation(continuation, cx);
            }
        }
        self.resume_waiting_saves(cx);
        self.drain_pending_closes(cx);
    }
}
