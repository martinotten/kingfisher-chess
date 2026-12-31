//! Connecting the game explorer panel to the explore-position flow.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{AppContext as _, Context, Entity};
use kingfisher_app::arrange_tabs::TabId;
use kingfisher_app::explore_position::{
    ExplorePositionError, ExplorePositionFlow, ExplorePositionRequest, ExplorePositionState,
    load_database,
};
use kingfisher_app::filter_games::GameFilter;
use kingfisher_app::remember_choice::ChoiceStore;
use kingfisher_app::run_jobs::Cancel;
use shakmaty::{Chess, Move};

use super::report_problems::job_failure_problem;
use super::{JobFailure, Workspace};
use crate::edit_game::GamePanel;
use crate::explore_position::{ExploreAccess, ExplorePositionEvent, ExplorePositionView};
use crate::translate_text::Language;

#[derive(Clone, PartialEq, Eq)]
struct ExploreKey {
    database: PathBuf,
    position: Chess,
}

pub(super) struct ExplorerPage {
    pub(super) flow: Arc<ExplorePositionFlow>,
    pub(super) database: Option<PathBuf>,
    pub(super) tab_id: Option<TabId>,
    pub(super) state: Arc<ExplorePositionState>,
    pub(super) slot: Rc<RefCell<Option<Arc<ExplorePositionState>>>>,
    pub(super) view: Option<Entity<ExplorePositionView>>,
    pub(super) cancel: Option<Cancel>,
    pub(super) active_request: Option<u64>,
    pub(super) request_seq: u64,
    pub(super) request_key: Option<ExploreKey>,
    pub(super) panel_visible: bool,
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
            tab_id: None,
            state: Arc::new(ExplorePositionState::new()),
            slot: Rc::new(RefCell::new(None)),
            view: None,
            cancel: None,
            active_request: None,
            request_seq: 0,
            request_key: None,
            panel_visible: false,
        }
    }
}

impl Workspace {
    pub(super) fn ensure_explorer_runtime(
        &mut self,
        tab_id: TabId,
        cx: &mut Context<Self>,
    ) -> Entity<ExplorePositionView> {
        if self.databases.explorer.tab_id == Some(tab_id)
            && let Some(view) = self.databases.explorer.view.clone()
        {
            return view;
        }
        if let Some(cancel) = self.databases.explorer.cancel.take() {
            cancel.cancel();
        }
        let owner_weak = cx.weak_entity();
        let explorer = &mut self.databases.explorer;
        explorer.tab_id = Some(tab_id);
        explorer.state = Arc::new(ExplorePositionState::new());
        explorer.active_request = None;
        explorer.request_key = None;
        explorer.panel_visible = false;
        explorer.slot.borrow_mut().replace(Arc::clone(&explorer.state));
        let read_slot = Rc::clone(&explorer.slot);
        let access = ExploreAccess::new(move |_| read_slot.borrow().clone());
        let view = cx.new(|cx| {
            let mut view = ExplorePositionView::new(access, cx);
            view.set_event_handler(move |event, cx| {
                let weak = owner_weak.clone();
                cx.defer(move |cx| {
                    drop(weak.update(cx, |workspace, cx| {
                        workspace.on_explore_event(tab_id, event, cx);
                    }));
                });
            });
            view
        });
        self.databases.explorer.view = Some(view.clone());
        view
    }

    pub(super) fn set_explorer_database(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let changed = self.databases.explorer.database.as_ref() != Some(&path);
        self.databases.explorer.database = Some(path.clone());
        self.save_explorer_database_in_order(path, cx);
        if changed {
            self.databases.explorer.request_key = None;
            self.cancel_explorer_job();
            self.refresh_explorer(cx);
        }
    }

    pub(super) fn refresh_explorer(&mut self, cx: &mut Context<Self>) {
        let Some(tab_id) = self.databases.explorer.tab_id else {
            return;
        };
        if !self.explorer_visible(tab_id, cx) {
            self.cancel_explorer_job();
            return;
        }
        let Some(database) = self.databases.explorer.database.clone() else {
            self.cancel_explorer_job();
            return;
        };
        let Some(position) = self
            .tabs
            .active_tab()
            .and_then(|tab| tab.content().as_game())
            .map(|game| game.position().clone())
        else {
            self.cancel_explorer_job();
            return;
        };
        let key = ExploreKey { database, position };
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
        let (generation, request) = next.begin(request);
        explorer.state = Arc::new(next);
        self.publish_explorer(cx);
        let flow = Arc::clone(&self.databases.explorer.flow);
        self.spawn_job(
            cx,
            move || flow.explore(&request, &cancel),
            move |workspace, result, cx| {
                workspace.finish_explorer(tab_id, request_id, generation, result, cx);
            },
        );
    }

    pub(super) fn hide_explorer(&mut self, _cx: &mut Context<Self>) {
        self.cancel_explorer_job();
    }

    pub(super) fn forget_explorer_tab(&mut self, tab_id: TabId, _cx: &mut Context<Self>) {
        if self.databases.explorer.tab_id != Some(tab_id) {
            return;
        }
        self.cancel_explorer_job();
        self.databases.explorer.view = None;
        self.databases.explorer.tab_id = None;
        self.databases.explorer.panel_visible = false;
    }

    fn cancel_explorer_job(&mut self) {
        if let Some(cancel) = self.databases.explorer.cancel.take() {
            cancel.cancel();
        }
        self.databases.explorer.active_request = None;
        self.databases.explorer.request_key = None;
    }

    fn explorer_visible(&self, tab_id: TabId, _cx: &Context<Self>) -> bool {
        self.pages.page() == super::Page::Board
            && self.tabs.active() == Some(tab_id)
            && self.databases.explorer.tab_id == Some(tab_id)
            && self.databases.explorer.panel_visible
    }

    fn publish_explorer(&mut self, cx: &mut Context<Self>) {
        let state = Arc::clone(&self.databases.explorer.state);
        self.databases.explorer.slot.borrow_mut().replace(state);
        if let Some(view) = self.databases.explorer.view.clone() {
            view.update(cx, |view, cx| view.refresh(cx));
        }
        cx.notify();
    }

    fn finish_explorer(
        &mut self,
        tab_id: TabId,
        request_id: u64,
        generation: u64,
        result: Result<Result<kingfisher_app::explore_position::PositionStats, ExplorePositionError>, JobFailure>,
        cx: &mut Context<Self>,
    ) {
        if self.databases.explorer.tab_id != Some(tab_id)
            || self.databases.explorer.active_request != Some(request_id)
        {
            return;
        }
        self.databases.explorer.active_request = None;
        let result = match result {
            Ok(result) => result,
            Err(failure) => {
                let language = Language::current(cx);
                self.emit_problem(job_failure_problem(language, failure), cx);
                Err(ExplorePositionError::DatabaseFailed(
                    "explorer job did not finish".into(),
                ))
            }
        };
        let mut next = (*self.databases.explorer.state).clone();
        if next.finish(generation, result) {
            self.databases.explorer.state = Arc::new(next);
            self.publish_explorer(cx);
        }
    }

    pub(super) fn on_game_panel_changed(
        &mut self,
        tab_id: TabId,
        panel: GamePanel,
        cx: &mut Context<Self>,
    ) {
        if self.databases.explorer.tab_id != Some(tab_id) {
            return;
        }
        self.databases.explorer.panel_visible = panel == GamePanel::Explorer;
        if self.databases.explorer.panel_visible {
            self.refresh_explorer(cx);
        } else {
            self.cancel_explorer_job();
        }
    }

    pub(super) fn explorer_position_changed(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        if self.databases.explorer.tab_id != Some(tab_id) {
            return;
        }
        if self.explorer_visible(tab_id, cx) {
            self.refresh_explorer(cx);
        }
    }

    pub(super) fn on_explore_event(
        &mut self,
        tab_id: TabId,
        event: ExplorePositionEvent,
        cx: &mut Context<Self>,
    ) {
        if self.databases.explorer.tab_id != Some(tab_id) {
            return;
        }
        match event {
            ExplorePositionEvent::PlayMove(mv) => self.play_explorer_move(tab_id, mv, cx),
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

    fn play_explorer_move(&mut self, tab_id: TabId, mv: Move, cx: &mut Context<Self>) {
        if self.tabs.active() != Some(tab_id) {
            return;
        }
        let Some(game) = self
            .tabs
            .tab(tab_id)
            .and_then(|tab| tab.content().as_game())
        else {
            return;
        };
        let tree = game.tree();
        let next_step = tree
            .children(game.selected())
            .and_then(|children| children.first().copied())
            .and_then(|node| tree.node(node))
            .and_then(|node| node.step());
        let choice = if next_step.is_some_and(|step| step != kingfisher_domain::game_tree::Step::Move(mv)) {
            kingfisher_app::edit_game::PlayChoice::NewVariation
        } else {
            kingfisher_app::edit_game::PlayChoice::NewMainLine
        };
        let mut applied = false;
        self.apply_game_update(
            tab_id,
            &mut |game| {
                applied = game
                    .play_move(mv, choice)
                    .is_ok_and(|result| result.changed);
            },
            cx,
        );
        if applied {
            self.reload_active_game_view(cx);
            self.on_position_changed(tab_id, cx);
        }
    }
}
