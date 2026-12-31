//! Generic activity tabs: rendering, closing questions and hand-over.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::super::{Closing, ClosingQuestion, TabActivity};
use futures_channel::oneshot;
use gpui::{
    AnyView, App, Context, Entity, FocusHandle, Focusable, IntoElement, Render, Window, div,
    prelude::*,
};
use kingfisher_app::arrange_tabs::{ActivityKind, TabContent, TabId};
use kingfisher_app::edit_game::{EditedGame, GameOrigin, Orientation};
use kingfisher_domain::game_tree::{GameTree, StartPosition};

use super::*;

struct ProbeView {
    id: &'static str,
    focus: FocusHandle,
}

impl Focusable for ProbeView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ProbeView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let id = self.id;
        div()
            .debug_selector(move || id.to_owned())
            .size_full()
            .child(id)
    }
}

struct FakeActivity {
    view: Entity<ProbeView>,
    ask_running: bool,
    handover: Option<GameTree>,
    unfinished: Option<GameTree>,
    closed: Rc<Cell<usize>>,
    close_wait: Option<oneshot::Receiver<()>>,
    engines: Rc<Cell<usize>>,
}

impl FakeActivity {
    fn new(
        id: &'static str,
        ask_running: bool,
        handover: Option<GameTree>,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let view = cx.new(|cx| ProbeView {
            id,
            focus: cx.focus_handle(),
        });
        Self {
            view,
            ask_running,
            unfinished: handover.clone(),
            handover,
            closed: Rc::new(Cell::new(0)),
            close_wait: None,
            engines: Rc::new(Cell::new(0)),
        }
    }

    fn with_wait(mut self, receiver: oneshot::Receiver<()>) -> Self {
        self.close_wait = Some(receiver);
        self
    }

    fn hand_over(&mut self) -> Closing {
        match self.handover.clone() {
            Some(tree) => Closing::HandOver(Box::new(EditedGame::from_restored(
                tree,
                GameOrigin::New,
                true,
            ))),
            None => Closing::Ready,
        }
    }
}

impl TabActivity for FakeActivity {
    fn view(&self) -> AnyView {
        self.view.clone().into()
    }

    fn focus(&self, window: &mut Window, cx: &mut App) {
        let handle = self.view.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
    }

    fn shown(&mut self, _cx: &mut App) {}

    fn closing(&mut self, _cx: &mut App) -> Closing {
        if self.ask_running {
            Closing::Ask(ClosingQuestion::RunningGame)
        } else {
            self.hand_over()
        }
    }

    fn end_closing(&mut self, _cx: &mut App) -> Closing {
        self.hand_over()
    }

    fn unfinished_game(&self, _cx: &App) -> Option<kingfisher_app::restore_session::ActivityGame> {
        self.unfinished.clone().map(|tree| {
            kingfisher_app::restore_session::ActivityGame::from_tree(tree, Orientation::White)
        })
    }

    fn is_idle(&self, _cx: &App) -> bool {
        !self.ask_running && self.handover.is_none()
    }

    fn engines_changed(&mut self, _engines: &[super::super::EngineListing], _cx: &mut App) {
        self.engines.set(self.engines.get() + 1);
    }

    fn close(self: Box<Self>, _cx: &mut App) -> BoxFuture<'static, ()> {
        self.closed.set(self.closed.get() + 1);
        match self.close_wait {
            Some(receiver) => Box::pin(async move {
                receiver.await.unwrap_or(());
            }),
            None => Box::pin(async {}),
        }
    }
}

fn tree_with_move() -> GameTree {
    let mut tree = GameTree::new(StartPosition::standard());
    let root = tree.root();
    drop(tree.add_step(root, start_step(start_move())));
    tree
}

fn start_move() -> shakmaty::Move {
    shakmaty::Move::Normal {
        role: shakmaty::Role::Pawn,
        from: shakmaty::Square::E2,
        capture: None,
        to: shakmaty::Square::E4,
        promotion: None,
    }
}

fn start_step(mv: shakmaty::Move) -> kingfisher_domain::game_tree::Step {
    kingfisher_domain::game_tree::Step::Move(mv)
}

fn install_activity(
    handle: &WindowHandle<Workspace>,
    visual: &mut VisualTestContext,
    build: impl FnOnce(&mut Context<Workspace>) -> FakeActivity,
) -> (TabId, Rc<Cell<usize>>, Rc<Cell<usize>>) {
    workspace_click(handle, visual, move |ws, cx| {
        let id = ws.tabs.active().expect("start tab");
        ws.tabs
            .replace_content(id, TabContent::Activity(ActivityKind::PlayEngine))
            .expect("activity tab");
        let activity = build(cx);
        let closed = Rc::clone(&activity.closed);
        let engines = Rc::clone(&activity.engines);
        ws.activities.insert(id, Box::new(activity));
        ws.after_tabs_changed(cx);
        ws.refresh_active_view(cx);
        ws.focus_active(cx);
        (id, closed, engines)
    })
}

#[gpui::test]
async fn activity_tabs_render_focus_and_close_independently(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let (first, first_closed, _) = install_activity(&handle, &mut visual, |cx| {
        FakeActivity::new("probe-first", false, None, cx)
    });
    draw(&mut visual);
    assert!(visual.debug_bounds("probe-first").is_some());
    let second = workspace_click(&handle, &mut visual, |ws, cx| {
        let id = ws
            .tabs
            .open_new(TabContent::Activity(ActivityKind::PlayEngine));
        let activity = FakeActivity::new("probe-second", false, None, cx);
        ws.activities.insert(id, Box::new(activity));
        ws.after_tabs_changed(cx);
        ws.refresh_active_view(cx);
        ws.focus_active(cx);
        id
    });
    draw(&mut visual);
    assert!(visual.debug_bounds("probe-second").is_some());
    assert!(visual.debug_bounds("probe-first").is_none());
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.activate_tab(first, cx)
    });
    draw(&mut visual);
    assert!(visual.debug_bounds("probe-first").is_some());
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.request_close_tab(first, Some(first), cx);
    });
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert_eq!(first_closed.get(), 1);
    assert!(visual.debug_bounds("probe-second").is_some());
    assert_eq!(
        workspace_click(&handle, &mut visual, |ws, _| ws.tabs.active()),
        Some(second)
    );
}

#[gpui::test]
async fn running_activity_question_keeps_game_or_hands_it_to_the_save_question(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let tree = tree_with_move();
    let (tab_id, closed, _) = install_activity(&handle, &mut visual, |cx| {
        FakeActivity::new("probe-running", true, Some(tree), cx)
    });
    draw(&mut visual);
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.request_close_tab(tab_id, Some(tab_id), cx);
    });
    settle(&mut visual, &harness);
    draw(&mut visual);
    let tree_text = a11y(&mut visual);
    assert!(tree_text.contains("Game is still running"), "{tree_text}");
    click_debug(&mut visual, "dialog-choice-keep_playing");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_none());
    assert_eq!(closed.get(), 0);
    assert!(workspace_click(&handle, &mut visual, |ws, _| ws
        .tabs
        .tab(tab_id)
        .is_some()));
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.request_close_tab(tab_id, Some(tab_id), cx);
    });
    settle(&mut visual, &harness);
    click_debug(&mut visual, "dialog-choice-end_game");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert_eq!(closed.get(), 1);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    let tree_text = a11y(&mut visual);
    assert!(tree_text.contains("Close tab"), "{tree_text}");
    click_debug(&mut visual, "dialog-choice-cancel");
    settle(&mut visual, &harness);
    draw(&mut visual);
    let converted = workspace_click(&handle, &mut visual, move |ws, _| {
        ws.tabs
            .tab(tab_id)
            .is_some_and(|tab| tab.content().as_game().is_some())
    });
    assert!(converted, "the running game stays as an ordinary game tab");
}

#[gpui::test]
async fn quitting_keeps_playing_or_waits_for_the_activity_close_before_closing(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let (sender, receiver) = oneshot::channel();
    let sender = Rc::new(RefCell::new(Some(sender)));
    let tree = tree_with_move();
    let (tab_id, closed, _) = install_activity(&handle, &mut visual, move |cx| {
        FakeActivity::new("probe-quit", true, Some(tree), cx).with_wait(receiver)
    });
    draw(&mut visual);
    assert!(!visual.simulate_close());
    settle(&mut visual, &harness);
    draw(&mut visual);
    let tree_text = a11y(&mut visual);
    assert!(tree_text.contains("Game is still running"), "{tree_text}");
    click_debug(&mut visual, "dialog-choice-keep_playing");
    settle(&mut visual, &harness);
    assert!(!cx.windows().is_empty());
    assert!(workspace_click(&handle, &mut visual, |ws, _| ws
        .tabs
        .tab(tab_id)
        .is_some()));
    assert!(!visual.simulate_close());
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "dialog-choice-end_game");
    settle(&mut visual, &harness);
    draw(&mut visual);
    let tree_text = a11y(&mut visual);
    assert!(
        tree_text.contains("Save all") || tree_text.contains("Discard all"),
        "{tree_text}"
    );
    click_debug(&mut visual, "dialog-choice-discard_all");
    settle(&mut visual, &harness);
    pump_ui(&mut visual);
    assert_eq!(closed.get(), 1);
    assert!(!workspace_click(&handle, &mut visual, |ws, _| ws
        .activities
        .contains_key(&tab_id)));
    while harness.jobs.run_next() {
        pump_ui(&mut visual);
    }
    assert!(
        !cx.windows().is_empty(),
        "window waits for the activity close"
    );
    if let Some(sender) = sender.borrow_mut().take() {
        sender.send(()).unwrap_or(());
    }
    for _ in 0..10 {
        if cx.windows().is_empty() {
            break;
        }
        visual.run_until_parked();
    }
    assert!(cx.windows().is_empty());
}
