//! Play engine activity wiring, fake runtime and window tests.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use futures_channel::oneshot;
use futures_util::future::BoxFuture;
use kingfisher_app::arrange_tabs::{ActivityKind, TabContent, TabId, TabTitle};
use kingfisher_app::play_engine::{PlayError, PlayGame, PlayTab, StartedGame};
use shakmaty::Square;

use super::super::start_environment::{PlayRequest, PlayRuntime};
use super::*;
use crate::draw_board::{BoardGeometry, Orientation as BoardOrientation};

enum FakeResponse {
    Error(PlayError),
    Delayed(oneshot::Receiver<()>, PlayError),
}

pub(super) struct FakePlay {
    starts: Mutex<usize>,
    closes: Arc<Mutex<usize>>,
    responses: Mutex<VecDeque<FakeResponse>>,
}

impl FakePlay {
    pub(super) fn new() -> Arc<Self> {
        Arc::new(Self {
            starts: Mutex::new(0),
            closes: Arc::new(Mutex::new(0)),
            responses: Mutex::new(VecDeque::new()),
        })
    }

    pub(super) fn starts(&self) -> usize {
        *lock(&self.starts)
    }

    pub(super) fn closes(&self) -> usize {
        *lock(&self.closes)
    }

    pub(super) fn queue_error(&self, error: PlayError) {
        lock(&self.responses).push_back(FakeResponse::Error(error));
    }

    pub(super) fn queue_delayed_error(&self, error: PlayError) -> oneshot::Sender<()> {
        let (sender, receiver) = oneshot::channel();
        lock(&self.responses).push_back(FakeResponse::Delayed(receiver, error));
        sender
    }
}

impl PlayRuntime for FakePlay {
    fn start(&self, request: PlayRequest) -> BoxFuture<'static, Result<StartedGame, PlayError>> {
        *lock(&self.starts) += 1;
        drop(request.setup);
        let response = lock(&self.responses).pop_front();
        match response {
            None => Box::pin(async { Err(PlayError::StartFailed) }),
            Some(FakeResponse::Error(error)) => Box::pin(async move { Err(error) }),
            Some(FakeResponse::Delayed(receiver, error)) => Box::pin(async move {
                receiver.await.unwrap_or(());
                Err(error)
            }),
        }
    }

    fn close(&self, _tab: PlayTab) -> BoxFuture<'static, ()> {
        *lock(&self.closes) += 1;
        Box::pin(async {})
    }

    fn close_game(&self, _game: PlayGame) -> BoxFuture<'static, ()> {
        *lock(&self.closes) += 1;
        Box::pin(async {})
    }
}

pub(super) fn click_square(visual: &mut VisualTestContext, square: &str) {
    draw(visual);
    let board = visual.debug_bounds("enter-move-hit").expect("play board");
    let geometry = BoardGeometry::new(f32::from(board.size.width), BoardOrientation::WhiteBottom);
    let square: Square = square.parse().expect("square");
    let (x, y) = geometry.square_center(square).expect("square centre");
    let point = gpui::point(board.origin.x + gpui::px(x), board.origin.y + gpui::px(y));
    visual.simulate_click(point, Modifiers::none());
    pump_ui(visual);
}

fn open_play_tab(
    handle: &WindowHandle<Workspace>,
    visual: &mut VisualTestContext,
    harness: &Harness,
) -> TabId {
    draw(visual);
    click_debug(visual, "start-play-engine");
    settle(visual, harness);
    draw(visual);
    workspace_click(handle, visual, |ws, _| ws.tabs.active().expect("play tab"))
}

#[gpui::test]
async fn start_page_opens_setup_installs_an_engine_immediately_and_sidebar_selects_idle_tab(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("start-play-engine").is_some());
    let play_tab = open_play_tab(&handle, &mut visual, &harness);
    assert!(visual.debug_bounds("play-setup").is_some());
    assert!(visual.debug_bounds("play-engines-empty").is_some());
    workspace_click(&handle, &mut visual, |ws, _| {
        assert_eq!(ws.tabs.len(), 1);
        assert!(matches!(
            ws.tabs.active_tab().unwrap().content(),
            TabContent::Activity(ActivityKind::PlayEngine)
        ));
        assert_eq!(
            ws.tabs.active_tab().unwrap().title(),
            TabTitle::Activity(ActivityKind::PlayEngine)
        );
        assert!(ws.activities.contains_key(&play_tab));
    });
    click_debug(&mut visual, "play-install-engine");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert_eq!(
        workspace_click(&handle, &mut visual, |ws, _| ws.page()),
        super::super::Page::Engines
    );
    assert!(visual.debug_bounds("engines-page").is_some());
    let engine_path = PathBuf::from("/engines/immediate");
    harness.prompts.push_paths(Ok(Some(vec![engine_path])));
    click_debug(&mut visual, "engine-add");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    workspace_click(&handle, &mut visual, |ws, _| {
        assert_eq!(ws.play_engine_choices().len(), 1);
        assert_eq!(ws.play_engine_choices()[0].name, "immediate");
    });
    click_debug(&mut visual, "sidebar-board");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("play-setup").is_some());
    click_debug(&mut visual, "play-second-engine");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("play-second-engine-0").is_some());
    assert!(a11y(&mut visual).contains("immediate"));
    workspace_click(&handle, &mut visual, |ws, cx| ws.new_tab(cx));
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "sidebar-play");
    settle(&mut visual, &harness);
    draw(&mut visual);
    workspace_click(&handle, &mut visual, |ws, _| {
        assert_eq!(ws.tabs.len(), 2);
        assert_eq!(ws.tabs.active(), Some(play_tab));
    });
    assert!(visual.debug_bounds("play-setup").is_some());
}

#[gpui::test]
async fn a_start_failure_returns_to_the_setup_form_with_a_visible_message(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let _ = open_play_tab(&handle, &mut visual, &harness);
    harness.play.queue_error(PlayError::StartFailed);
    click_debug(&mut visual, "play-start-game");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("play-setup").is_some());
    assert!(visual.debug_bounds("play-starting").is_none());
    let tree = a11y(&mut visual);
    assert!(
        tree.contains("The game could not be started. Please try again."),
        "{tree}"
    );
}

#[gpui::test]
async fn two_play_tabs_keep_independent_start_jobs_across_tab_switches(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let first = open_play_tab(&handle, &mut visual, &harness);
    let first_sender = harness.play.queue_delayed_error(PlayError::StartFailed);
    click_debug(&mut visual, "play-start-game");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("play-starting").is_some());
    workspace_click(&handle, &mut visual, |ws, cx| ws.new_tab(cx));
    settle(&mut visual, &harness);
    let second = open_play_tab(&handle, &mut visual, &harness);
    assert_ne!(first, second);
    let second_sender = harness.play.queue_delayed_error(PlayError::StartFailed);
    click_debug(&mut visual, "play-start-game");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("play-starting").is_some());
    assert_eq!(harness.play.starts(), 2);
    second_sender.send(()).unwrap_or(());
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("play-setup").is_some());
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.activate_tab(first, cx);
    });
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("play-starting").is_some());
    first_sender.send(()).unwrap_or(());
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("play-setup").is_some());
    assert_eq!(harness.play.closes(), 0);
}

#[gpui::test]
async fn a_closed_play_tab_discards_a_late_start_error(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let tab_id = open_play_tab(&handle, &mut visual, &harness);
    let sender = harness.play.queue_delayed_error(PlayError::StartFailed);
    click_debug(&mut visual, "play-start-game");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("play-starting").is_some());
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.request_close_tab(tab_id, Some(tab_id), cx);
    });
    settle(&mut visual, &harness);
    draw(&mut visual);
    workspace_click(&handle, &mut visual, move |ws, _| {
        assert!(ws.tabs.tab(tab_id).is_none());
    });
    assert_eq!(harness.play.closes(), 1);
    sender.send(()).unwrap_or(());
    for _ in 0..5 {
        pump_ui(&mut visual);
    }
    assert_eq!(harness.play.closes(), 1);
    workspace_click(&handle, &mut visual, |ws, _| {
        assert_eq!(ws.tabs.len(), 0);
        assert!(ws.activities.is_empty());
    });
}

#[gpui::test]
async fn quitting_with_unsaved_games_cancelled_keeps_idle_play_tab(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "quit-idle.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    let play_tab = workspace_click(&handle, &mut visual, |ws, cx| {
        ws.show_activity(ActivityKind::PlayEngine, cx);
        ws.tabs.active().expect("play tab")
    });
    settle(&mut visual, &harness);
    let file_tab = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs
            .tabs()
            .iter()
            .find(|tab| tab.id() != play_tab)
            .map(|tab| tab.id())
            .expect("file tab")
    });
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.activate_tab(file_tab, cx);
    });
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(!visual.simulate_close());
    settle(&mut visual, &harness);
    draw(&mut visual);
    let tree = a11y(&mut visual);
    assert!(
        tree.contains("Save all") || tree.contains("Discard all"),
        "{tree}"
    );
    click_debug(&mut visual, "dialog-choice-cancel");
    settle(&mut visual, &harness);
    assert!(!cx.windows().is_empty());
    workspace_click(&handle, &mut visual, move |ws, _| {
        assert!(ws.tabs.tab(play_tab).is_some());
        assert!(ws.activities.contains_key(&play_tab));
    });
    assert_eq!(harness.play.closes(), 0);
}

#[gpui::test]
async fn quitting_an_idle_play_tab_stores_setup_and_stops_it_without_question(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let _play_tab = open_play_tab(&handle, &mut visual, &harness);
    assert!(!visual.simulate_close());
    while harness.jobs.run_next() {
        visual.run_until_parked();
    }
    for _ in 0..10 {
        if cx.windows().is_empty() {
            break;
        }
        visual.run_until_parked();
    }
    assert!(cx.windows().is_empty());
    assert_eq!(harness.play.closes(), 1);
    let session = harness.fs.session().expect("session written");
    let text = String::from_utf8(session).expect("utf8 session");
    assert!(text.contains("play_engine"), "{text}");
    assert!(text.contains("\"pgn\": null"), "{text}");
    let restarted = harness.restarted();
    let (_handle, mut visual) = open_workspace(cx, restarted.services()).await;
    settle(&mut visual, &restarted);
    draw(&mut visual);
    assert!(visual.debug_bounds("play-setup").is_some());
}

#[gpui::test]
async fn play_from_here_opens_a_new_setup_at_the_current_position(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    open_empty_game(&mut visual, &harness, &handle);
    click_square(&mut visual, "e2");
    click_square(&mut visual, "e4");
    settle(&mut visual, &harness);
    draw(&mut visual);
    let before = workspace_click(&handle, &mut visual, |ws, _| ws.tabs.len());
    click_debug(&mut visual, "action-play-from-here");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert_eq!(
        workspace_click(&handle, &mut visual, |ws, _| ws.tabs.len()),
        before + 1
    );
    assert!(visual.debug_bounds("play-setup").is_some());
    assert!(a11y(&mut visual).contains("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq"));
}
