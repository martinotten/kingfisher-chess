//! Searching the chosen database for the position on the board.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, AppContext as _, Context, Entity, WeakEntity};
use kingfisher_app::arrange_tabs::TabId;
use kingfisher_app::explore_position::{
    DATABASE_KEY, ExplorePositionError, ExplorePositionFlow, ExplorePositionRequest,
    ExplorePositionState, load_database, save_database,
};
use kingfisher_app::filter_games::GameFilter;
use kingfisher_app::remember_choice::ChoiceStore;
use kingfisher_app::run_jobs::Cancel;
use shakmaty::Chess;

use super::start_workspace::defer_update;
use super::{JobFailure, Workspace};
use crate::explore_position::{ExploreAccess, ExplorePositionEvent, ExplorePositionView};

#[derive(Clone, PartialEq, Eq)]
pub(super) struct ExploreKey {
    database: PathBuf,
    position: Chess,
}

pub(super) struct ExplorerPage {
    pub(super) flow: Arc<ExplorePositionFlow>,
    pub(super) database: Option<PathBuf>,
    pub(super) state: Arc<ExplorePositionState>,
    pub(super) slot: Rc<RefCell<Option<Arc<ExplorePositionState>>>>,
    pub(super) cancel: Option<Cancel>,
    pub(super) active_request: Option<u64>,
    pub(super) request_seq: u64,
    pub(super) request_key: Option<ExploreKey>,
}

impl ExplorerPage {
    pub(super) fn new(
        port: Arc<dyn kingfisher_app::explore_position::ExplorePositionPort>,
        choices: &dyn ChoiceStore,
    ) -> Self {
        let (database, _) = load_database(choices);
        Self {
            flow: Arc::new(ExplorePositionFlow::new(port)),
            database,
            state: Arc::new(ExplorePositionState::new()),
            slot: Rc::new(RefCell::new(None)),
            cancel: None,
            active_request: None,
            request_seq: 0,
            request_key: None,
        }
    }
}

fn defer_event(
    weak: WeakEntity<Workspace>,
    tab_id: TabId,
    event: ExplorePositionEvent,
    cx: &mut App,
) {
    defer_update(cx, weak, move |workspace, cx| {
        workspace.on_explore_event(tab_id, &event, cx);
    });
}

/// The running search of the explorer.
#[derive(Clone, Copy)]
struct ExploreRun {
    request: u64,
    generation: u64,
}

impl Workspace {
    pub(super) fn create_database_explorer(
        &mut self,
        tab_id: TabId,
        cx: &mut Context<Self>,
    ) -> Entity<ExplorePositionView> {
        self.cancel_explorer_job();
        let explorer = &mut self.databases.explorer;
        explorer.state = Arc::new(ExplorePositionState::new());
        explorer
            .slot
            .borrow_mut()
            .replace(Arc::clone(&explorer.state));
        let read_slot = Rc::clone(&explorer.slot);
        let access = ExploreAccess::new(move |_| read_slot.borrow().clone());
        let owner_weak = cx.weak_entity();
        cx.new(|cx| {
            let mut view = ExplorePositionView::new(access, cx);
            view.set_event_handler(move |event, cx| {
                defer_event(owner_weak.clone(), tab_id, event, cx);
            });
            view
        })
    }

    pub(super) fn set_explorer_database(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.databases.explorer.database == path {
            return;
        }
        self.databases.explorer.database.clone_from(&path);
        self.save_setting_in_order(
            DATABASE_KEY,
            move |store| save_database(store, path.as_deref()),
            cx,
        );
        self.renew_explorer(cx);
    }

    /// Searches again although the position is the same: the games changed.
    pub(super) fn renew_explorer(&mut self, cx: &mut Context<Self>) {
        self.cancel_explorer_job();
        self.refresh_database_explorer(cx);
    }

    /// What the visible explorer should show, or `None` while it is hidden.
    fn explorer_target(&self) -> Option<ExploreKey> {
        if self.explorer.online.settings.source.is_some() {
            return None;
        }
        Some(ExploreKey {
            database: self.databases.explorer.database.clone()?,
            position: self.explorer_position()?,
        })
    }

    pub(super) fn refresh_database_explorer(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self.explorer_target() else {
            self.cancel_explorer_job();
            return;
        };
        if self.databases.explorer.request_key.as_ref() == Some(&key) {
            return;
        }
        if let Some(cancel) = self.databases.explorer.cancel.take() {
            cancel.cancel();
        }
        let request = ExplorePositionRequest {
            database: key.database.clone(),
            position: key.position.clone(),
            filter: GameFilter::default(),
        };
        let explorer = &mut self.databases.explorer;
        explorer.request_seq = explorer.request_seq.wrapping_add(1);
        let request_id = explorer.request_seq;
        let cancel = Cancel::new();
        explorer.cancel = Some(cancel.clone());
        explorer.request_key = Some(key);
        explorer.active_request = Some(request_id);
        let mut next = (*explorer.state).clone();
        let generation = next.begin(request.clone());
        explorer.state = Arc::new(next);
        self.publish_explorer(cx);
        let run = ExploreRun {
            request: request_id,
            generation,
        };
        let flow = Arc::clone(&self.databases.explorer.flow);
        self.spawn_job(
            cx,
            move || flow.explore(&request, &cancel),
            move |workspace, result, cx| {
                workspace.finish_explorer(run, result, cx);
            },
        );
    }

    pub(super) fn cancel_explorer_job(&mut self) {
        if let Some(cancel) = self.databases.explorer.cancel.take() {
            cancel.cancel();
        }
        self.databases.explorer.active_request = None;
        self.databases.explorer.request_key = None;
    }

    fn publish_explorer(&mut self, cx: &mut Context<Self>) {
        let state = Arc::clone(&self.databases.explorer.state);
        self.databases.explorer.slot.borrow_mut().replace(state);
        self.update_explorer_panel(cx, |panel, cx| panel.refresh_database(cx));
        cx.notify();
    }

    fn finish_explorer(
        &mut self,
        run: ExploreRun,
        result: Result<
            Result<kingfisher_app::explore_position::PositionStats, ExplorePositionError>,
            JobFailure,
        >,
        cx: &mut Context<Self>,
    ) {
        if self.databases.explorer.active_request != Some(run.request) {
            return;
        }
        self.databases.explorer.active_request = None;
        let lost = ExplorePositionError::DatabaseFailed("explorer job did not finish".into());
        let result = self.finished_job(result, lost, cx);
        let mut next = (*self.databases.explorer.state).clone();
        if next.finish(run.generation, result) {
            self.databases.explorer.state = Arc::new(next);
            self.publish_explorer(cx);
        }
    }

    pub(super) fn on_explore_event(
        &mut self,
        tab_id: TabId,
        event: &ExplorePositionEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            ExplorePositionEvent::PlayMove(mv) => self.play_explorer_move(tab_id, *mv, cx),
            ExplorePositionEvent::Cancel => {
                if let Some(cancel) = self.databases.explorer.cancel.take() {
                    cancel.cancel();
                }
                self.databases.explorer.request_key = None;
            }
            ExplorePositionEvent::DismissError => {
                let mut next = (*self.databases.explorer.state).clone();
                next.dismiss_error();
                self.databases.explorer.state = Arc::new(next);
                self.publish_explorer(cx);
            }
        }
    }
}
