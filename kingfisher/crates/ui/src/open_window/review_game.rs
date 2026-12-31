//! Reviewing whole games in the background, one review per game tab.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{App, AppContext as _, Context, Entity, Task, WeakEntity};
use kingfisher_app::arrange_tabs::TabId;
use kingfisher_app::edit_game::EditedGame;
use kingfisher_app::remember_choice::ChoiceStore;
use kingfisher_app::review_game::{
    GameReview, ReviewEngine, ReviewError, ReviewRequest, ReviewSettings, ReviewSnapshot,
};
use kingfisher_domain::game_tree::NodeId;

use super::analyse_engines::settings_of;
use super::start_workspace::defer_update;
use super::{Page, Workspace};
use crate::review_game::{
    ReviewAccess, ReviewAction, ReviewEngineChoice, ReviewGameEvent, ReviewGameState,
    ReviewGameView,
};

const SETTINGS_KEY: &str = "review_game";

/// The start form settings shared by all tabs and the review of each tab.
pub(super) struct Reviews {
    settings: ReviewSettings,
    tabs: HashMap<TabId, TabReview>,
}

struct TabReview {
    /// Created with the first start.
    review: Option<GameReview>,
    view: Entity<ReviewGameView>,
    slot: Rc<RefCell<Option<ReviewGameState>>>,
    /// Shows the progress while the review runs.
    follow: Task<()>,
}

impl Reviews {
    pub(super) fn load(choices: &dyn ChoiceStore) -> Self {
        Self {
            settings: ReviewSettings::load(choices).settings,
            tabs: HashMap::new(),
        }
    }

    /// The review of a tab that was started before.
    fn started(&mut self, tab_id: TabId) -> Option<&mut GameReview> {
        self.tabs.get_mut(&tab_id)?.review.as_mut()
    }
}

fn defer_review_event(
    weak: WeakEntity<Workspace>,
    tab_id: TabId,
    event: ReviewGameEvent,
    cx: &mut App,
) {
    defer_update(cx, weak, move |workspace, cx| match event {
        ReviewGameEvent::ShowNode(node) => workspace.show_reviewed_node(tab_id, node, cx),
        ReviewGameEvent::InstallEngine => workspace.show_page(Page::Engines, cx),
    });
}

impl Workspace {
    /// The review view of a game tab, created on first use.
    pub(super) fn ensure_review(
        &mut self,
        tab_id: TabId,
        cx: &mut Context<Self>,
    ) -> Entity<ReviewGameView> {
        if let Some(open) = self.reviews.tabs.get(&tab_id) {
            return open.view.clone();
        }
        let slot = Rc::new(RefCell::new(None));
        let view = create_view(tab_id, &slot, cx);
        let review = TabReview {
            review: None,
            view: view.clone(),
            slot,
            follow: Task::ready(()),
        };
        self.reviews.tabs.insert(tab_id, review);
        self.publish_review(tab_id, cx);
        view
    }

    /// Reviews the game of `tab_id` with the remembered settings.
    pub(super) fn start_review(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        let view = self.ensure_review(tab_id, cx);
        cx.defer(move |cx| view.update(cx, |view, cx| view.start(cx)));
    }

    /// Stops and forgets the review of a closed tab.
    pub(super) fn end_review(&mut self, tab_id: TabId) {
        let open = self.reviews.tabs.remove(&tab_id);
        if let Some(review) = open.and_then(|open| open.review) {
            self.active.remember_closing(review.shutdown());
        }
    }

    /// Stops all reviews before the window closes.
    pub(super) fn end_reviews(&mut self) {
        let ids: Vec<TabId> = self.reviews.tabs.keys().copied().collect();
        for id in ids {
            self.end_review(id);
        }
    }

    fn apply_review_action(
        &mut self,
        tab_id: TabId,
        action: &ReviewAction,
        cx: &mut Context<Self>,
    ) -> Result<Option<ReviewGameState>, ReviewError> {
        match action {
            ReviewAction::UpdateSettings(settings) => {
                self.reviews.settings = settings.clone();
                let settings = settings.clone();
                self.save_setting_in_order(SETTINGS_KEY, move |store| settings.save(store), cx);
            }
            ReviewAction::Start => self.begin_review(tab_id, cx)?,
            ReviewAction::Cancel => {
                if let Some(review) = self.reviews.started(tab_id) {
                    review.cancel();
                }
            }
            ReviewAction::Resume => {
                if let Some(review) = self.reviews.started(tab_id) {
                    review.resume()?;
                    self.follow_review(tab_id, cx);
                }
            }
            ReviewAction::ApplyReport => self.apply_report(tab_id, cx)?,
        }
        Ok(self.publish_review(tab_id, cx))
    }

    fn begin_review(&mut self, tab_id: TabId, cx: &mut Context<Self>) -> Result<(), ReviewError> {
        let settings = self.review_settings();
        let engine = self
            .install_flow
            .engines()
            .entries()
            .iter()
            .find(|engine| Some(engine.id()) == settings.engine.as_ref())
            .map(|engine| ReviewEngine {
                binary: engine.binary().clone(),
                options: settings_of(engine.values()).options,
            })
            .ok_or(ReviewError::EmptyEngine)?;
        let Some(game) = self.game(tab_id) else {
            return Ok(());
        };
        let request = ReviewRequest {
            tree: game.tree().clone(),
            revision: game.revision(),
            engine,
            limit: settings.limit,
            options: settings.options,
        };
        let create = &self.services.reviews.create;
        if let Some(open) = self.reviews.tabs.get_mut(&tab_id) {
            open.review.get_or_insert_with(|| create()).start(request)?;
            self.follow_review(tab_id, cx);
        }
        Ok(())
    }

    fn apply_report(&mut self, tab_id: TabId, cx: &mut Context<Self>) -> Result<(), ReviewError> {
        let open = self.reviews.tabs.get_mut(&tab_id);
        let Some(review) = open.and_then(|open| open.review.take()) else {
            return Err(ReviewError::NoReport);
        };
        let mut applied = Ok(());
        self.apply_game_update(
            tab_id,
            &mut |game| applied = review.apply_report(game).map(drop),
            cx,
        );
        if let Some(open) = self.reviews.tabs.get_mut(&tab_id) {
            open.review = Some(review);
        }
        self.reload_active_game_view(cx);
        applied
    }

    fn show_reviewed_node(&mut self, tab_id: TabId, node: NodeId, cx: &mut Context<Self>) {
        self.apply_game_update(
            tab_id,
            &mut |game| {
                let _ = game.go_to(node);
            },
            cx,
        );
        self.reload_active_game_view(cx);
        self.on_position_changed(tab_id, cx);
    }

    /// Hands the current state of a review to its view.
    pub(super) fn publish_review(
        &mut self,
        tab_id: TabId,
        cx: &mut Context<Self>,
    ) -> Option<ReviewGameState> {
        let state = self.review_state(tab_id);
        let open = self.reviews.tabs.get(&tab_id)?;
        open.slot.borrow_mut().clone_from(&state);
        let view = open.view.clone();
        cx.defer(move |cx| view.update(cx, |view, cx| view.refresh(cx)));
        state
    }

    /// Shows changed engines or settings in every open review.
    pub(super) fn publish_reviews(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<TabId> = self.reviews.tabs.keys().copied().collect();
        for id in ids {
            self.publish_review(id, cx);
        }
    }

    fn review_state(&self, tab_id: TabId) -> Option<ReviewGameState> {
        let game = self.game(tab_id)?;
        let engines = self.install_flow.engines().entries().iter();
        let review = self.reviews.tabs.get(&tab_id)?.review.as_ref();
        Some(ReviewGameState {
            snapshot: review.map_or_else(ReviewSnapshot::idle, GameReview::snapshot),
            settings: self.review_settings(),
            engines: engines
                .map(|engine| ReviewEngineChoice::new(engine.id().clone(), engine.name()))
                .collect(),
            selected_node: game.selected(),
            game_revision: game.revision(),
            has_moves: game.tree().main_line().nth(1).is_some(),
        })
    }

    fn review_settings(&self) -> ReviewSettings {
        let engines = self.install_flow.engines().entries().iter();
        self.reviews
            .settings
            .clone()
            .for_installed(engines.map(|engine| engine.id()))
    }

    /// Shows every change of a running review until it ends.
    fn follow_review(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        let Some(open) = self.reviews.tabs.get_mut(&tab_id) else {
            return;
        };
        open.follow = cx.spawn(async move |weak, cx| {
            let next = |workspace: &mut Self, cx: &mut Context<Self>| {
                // What was shown decides, not the job: its last result may still be on the way.
                let shown = workspace.publish_review(tab_id, cx)?;
                let review = workspace.reviews.started(tab_id)?;
                shown.snapshot.is_running().then(|| review.changed())
            };
            while let Ok(Some(changed)) = weak.update(cx, next) {
                changed.await;
            }
        });
    }

    fn game(&self, tab_id: TabId) -> Option<&EditedGame> {
        self.tabs.tab(tab_id)?.content().as_game()
    }
}

fn create_view(
    tab_id: TabId,
    slot: &Rc<RefCell<Option<ReviewGameState>>>,
    cx: &mut Context<Workspace>,
) -> Entity<ReviewGameView> {
    let event_weak = cx.weak_entity();
    let action_weak = event_weak.clone();
    let read_slot = Rc::clone(slot);
    let access = ReviewAccess::new(
        move |_| read_slot.borrow().clone(),
        move |cx, action| {
            action_weak
                .update(cx, |workspace, cx| {
                    workspace.apply_review_action(tab_id, action, cx)
                })
                .unwrap_or(Ok(None))
        },
    );
    cx.new(|cx| {
        let mut view = ReviewGameView::new(access, cx);
        view.set_event_handler(move |event, cx| {
            defer_review_event(event_weak.clone(), tab_id, event, cx);
        });
        view
    })
}
