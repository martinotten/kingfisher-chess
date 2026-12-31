//! Play engine activity wiring, fake runtime and window tests.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use futures_channel::oneshot;
use futures_util::future::BoxFuture;
use kingfisher_app::arrange_tabs::{ActivityKind, TabContent, TabId, TabTitle};
use kingfisher_app::play_engine::{
    BackgroundEvent, ClockFace, EngineFailureChoice, GameContent, GameEvent, GameResult, GameSetup,
    GameSnapshot, GameState, GameUpdate, Millis, MoveSnapshot, PlayError, PlayEventStream,
    PlaySession, PlayTab, PlayerSnapshot, StartedGame, Takeback, Timestamp, WinReason,
};
use kingfisher_domain::count_material::MaterialPoints;
use kingfisher_domain::game_tree::{GameTree, NodeId, StartPosition, Step};
use shakmaty::san::SanPlus;
use shakmaty::uci::UciMove;
use shakmaty::{Color, Move, Position, Square};

use super::super::start_environment::{PlayRequest, PlayRuntime};
use super::*;
use crate::draw_board::{BoardGeometry, Orientation as BoardOrientation};

#[derive(Clone)]
pub(super) enum FakeStartState {
    Fresh,
    Over(GameResult),
}

#[derive(Clone)]
pub(super) struct FakeGameSpec {
    pub(super) timed_ms: Option<u64>,
    pub(super) start_state: FakeStartState,
    pub(super) tree: Option<GameTree>,
}

impl Default for FakeGameSpec {
    fn default() -> Self {
        Self {
            timed_ms: None,
            start_state: FakeStartState::Fresh,
            tree: None,
        }
    }
}

impl FakeGameSpec {
    pub(super) fn timed(millis: u64) -> Self {
        Self {
            timed_ms: Some(millis),
            ..Self::default()
        }
    }

    pub(super) fn finished(result: GameResult) -> Self {
        let mut tree = GameTree::new(StartPosition::standard());
        let root = tree.root();
        let mv = start_move();
        drop(tree.add_step(root, Step::Move(mv)));
        Self {
            timed_ms: None,
            start_state: FakeStartState::Over(result),
            tree: Some(tree),
        }
    }
}

enum FakeResponse {
    Error(PlayError),
    Ready(FakeGameSpec),
    Delayed(oneshot::Receiver<()>, FakeGameSpec),
}

pub(super) struct FakePlay {
    starts: Mutex<usize>,
    closes: Arc<Mutex<usize>>,
    responses: Mutex<VecDeque<FakeResponse>>,
    setups: Mutex<Vec<GameSetup>>,
}

impl FakePlay {
    pub(super) fn new() -> Arc<Self> {
        Arc::new(Self {
            starts: Mutex::new(0),
            closes: Arc::new(Mutex::new(0)),
            responses: Mutex::new(VecDeque::new()),
            setups: Mutex::new(Vec::new()),
        })
    }

    pub(super) fn starts(&self) -> usize {
        *lock(&self.starts)
    }

    pub(super) fn closes(&self) -> usize {
        *lock(&self.closes)
    }

    pub(super) fn setups(&self) -> Vec<GameSetup> {
        lock(&self.setups).clone()
    }

    pub(super) fn queue_error(&self, error: PlayError) {
        lock(&self.responses).push_back(FakeResponse::Error(error));
    }

    pub(super) fn queue_game(&self, spec: FakeGameSpec) {
        lock(&self.responses).push_back(FakeResponse::Ready(spec));
    }

    pub(super) fn queue_delayed_game(&self, spec: FakeGameSpec) -> oneshot::Sender<()> {
        let (sender, receiver) = oneshot::channel();
        lock(&self.responses).push_back(FakeResponse::Delayed(receiver, spec));
        sender
    }
}

impl PlayRuntime for FakePlay {
    fn start(&self, request: PlayRequest) -> BoxFuture<'static, Result<StartedGame, PlayError>> {
        *lock(&self.starts) += 1;
        lock(&self.setups).push(request.setup.clone());
        let response = lock(&self.responses).pop_front();
        let setup = request.setup;
        let closes = Arc::clone(&self.closes);
        match response {
            None => Box::pin(async {
                Err(PlayError::EngineStart {
                    side: shakmaty::Color::Black,
                    source: EngineError::Silent,
                })
            }),
            Some(FakeResponse::Error(error)) => Box::pin(async move { Err(error) }),
            Some(FakeResponse::Ready(spec)) => Box::pin(async move {
                let session = FakeSession::new(spec, setup, closes);
                Ok(StartedGame::new(session, EmptyEvents))
            }),
            Some(FakeResponse::Delayed(receiver, spec)) => Box::pin(async move {
                receiver.await.unwrap_or(());
                let session = FakeSession::new(spec, setup, closes);
                Ok(StartedGame::new(session, EmptyEvents))
            }),
        }
    }

    fn close(&self, _tab: PlayTab) -> BoxFuture<'static, ()> {
        *lock(&self.closes) += 1;
        Box::pin(async {})
    }

    fn close_game(&self, _game: Box<dyn PlaySession>) -> BoxFuture<'static, ()> {
        *lock(&self.closes) += 1;
        Box::pin(async {})
    }
}

struct EmptyEvents;

impl PlayEventStream for EmptyEvents {
    fn next_event(&mut self) -> BoxFuture<'_, Option<BackgroundEvent>> {
        Box::pin(async { None })
    }
}

struct FakeSession {
    tree: GameTree,
    node: NodeId,
    state: GameState,
    content: GameContent,
    revision: u64,
    setup: GameSetup,
    timed_ms: Option<u64>,
    started_at: Option<Timestamp>,
    closes: Arc<Mutex<usize>>,
    initial_over: bool,
}

impl FakeSession {
    fn new(spec: FakeGameSpec, setup: GameSetup, closes: Arc<Mutex<usize>>) -> Self {
        let tree = spec
            .tree
            .unwrap_or_else(|| GameTree::new(StartPosition::standard()));
        let node = tree.main_line().last().unwrap_or_else(|| tree.root());
        let content = content_for(&setup, &tree);
        let (state, initial_over) = match spec.start_state {
            FakeStartState::Fresh => (GameState::SettingUp, false),
            FakeStartState::Over(result) => (GameState::Over(result), true),
        };
        let revision = if initial_over { 1 } else { 0 };
        Self {
            tree,
            node,
            state,
            content,
            revision,
            setup,
            timed_ms: spec.timed_ms,
            started_at: None,
            closes,
            initial_over,
        }
    }

    fn active_side(&self) -> Option<Color> {
        match self.state {
            GameState::WhoseTurn(side) => Some(side),
            GameState::EngineThinking { side, paused: None } => Some(side),
            _ => None,
        }
    }

    fn snapshot_for(&self, now: Timestamp, flipped: bool, content: &GameContent) -> GameSnapshot {
        let active = self.active_side();
        let mut white_clock = None;
        let mut black_clock = None;
        let mut next_clock_change = None;
        if let Some(limit) = self.timed_ms
            && let Some(started) = self.started_at
        {
            let elapsed = now.0.saturating_sub(started.0);
            let remaining = limit.saturating_sub(elapsed);
            let active_white = active == Some(Color::White);
            let active_black = active == Some(Color::Black);
            white_clock = Some(clock_face(remaining, active_white));
            black_clock = Some(clock_face(remaining, active_black));
            if active.is_some() && remaining > 0 {
                next_clock_change = Some(Millis(remaining));
            }
        }
        let white_engine = content.white.engine;
        let black_engine = content.black.engine;
        let base = if white_engine && !black_engine {
            Color::Black
        } else {
            Color::White
        };
        let bottom = if flipped { !base } else { base };
        let resign_side = active;
        GameSnapshot {
            state: self.state.clone(),
            white: content.white.clone(),
            black: content.black.clone(),
            position: content.position.clone(),
            last_move: content.last_move,
            moves: Arc::clone(&content.moves),
            material: content.material,
            white_clock,
            black_clock,
            next_clock_change,
            premove: None,
            premove_allowed: false,
            bottom,
            can_take_back: !content.moves.is_empty(),
            resign_side,
            claimable_draw: None,
            draw_offer: None,
            can_offer_draw: false,
            abort_asks: content.moves.len() >= 2,
        }
    }

    fn end_if_timed_out(&mut self, now: Timestamp) -> Result<(), PlayError> {
        let Some(limit) = self.timed_ms else {
            return Ok(());
        };
        let Some(started) = self.started_at else {
            return Ok(());
        };
        let Some(active) = self.active_side() else {
            return Ok(());
        };
        if now.0.saturating_sub(started.0) >= limit {
            let result = if active == Color::White {
                GameResult::BlackWins(WinReason::Timeout)
            } else {
                GameResult::WhiteWins(WinReason::Timeout)
            };
            self.state = GameState::Over(result);
            self.revision += 1;
        }
        Ok(())
    }
}

fn clock_face(remaining: u64, active: bool) -> ClockFace {
    let seconds = remaining / 1000;
    let tenths = (remaining % 1000) / 100;
    ClockFace {
        remaining: Millis(remaining),
        text: format!("{:02}:{:02}.{tenths}", seconds / 60, seconds % 60),
        low: remaining < 20_000,
        active,
    }
}

fn content_for(setup: &GameSetup, tree: &GameTree) -> GameContent {
    let white_setup = match setup.colours {
        kingfisher_app::play_engine::ColourChoice::FirstWhite
        | kingfisher_app::play_engine::ColourChoice::Random => &setup.first,
        kingfisher_app::play_engine::ColourChoice::FirstBlack => &setup.second,
    };
    let black_setup = match setup.colours {
        kingfisher_app::play_engine::ColourChoice::FirstWhite
        | kingfisher_app::play_engine::ColourChoice::Random => &setup.second,
        kingfisher_app::play_engine::ColourChoice::FirstBlack => &setup.first,
    };
    let position = tree.start().position().clone();
    GameContent {
        moves: Arc::new(Vec::new()),
        position,
        last_move: None,
        material: MaterialPoints(0),
        white: PlayerSnapshot {
            name: white_setup.name.clone(),
            engine: matches!(
                white_setup.player,
                kingfisher_app::play_engine::SidePlayer::Engine(_)
            ),
        },
        black: PlayerSnapshot {
            name: black_setup.name.clone(),
            engine: matches!(
                black_setup.player,
                kingfisher_app::play_engine::SidePlayer::Engine(_)
            ),
        },
    }
}

impl PlaySession for FakeSession {
    fn content(&self) -> GameContent {
        self.content.clone()
    }

    fn revision(&self) -> kingfisher_domain::edit_tree::Revision {
        self.revision.into()
    }

    fn state(&self) -> &GameState {
        &self.state
    }

    fn tree(&self) -> GameTree {
        self.tree.clone()
    }

    fn snapshot_with(&self, now: Timestamp, flipped: bool, content: &GameContent) -> GameSnapshot {
        self.snapshot_for(now, flipped, content)
    }

    fn begin(&mut self, now: Timestamp) -> Result<GameUpdate, PlayError> {
        if self.initial_over {
            return Ok(GameUpdate::from_events(Vec::new()));
        }
        self.state = GameState::WhoseTurn(Color::White);
        self.started_at = Some(now);
        Ok(GameUpdate::from_events(Vec::new()))
    }

    fn make_move(&mut self, mv: Move, now: Timestamp) -> Result<GameUpdate, PlayError> {
        self.end_if_timed_out(now)?;
        let GameState::WhoseTurn(side) = self.state else {
            return Err(PlayError::NotPlayersTurn);
        };
        let before = self.content.position.clone();
        let Ok(node) = self.tree.add_step(self.node, Step::Move(mv)) else {
            return Err(PlayError::IllegalMove);
        };
        self.node = node;
        let after = self
            .tree
            .node(node)
            .map(|node| node.position().clone())
            .unwrap_or_else(|| before.clone());
        let san = SanPlus::from_move(before.clone(), mv).to_string();
        let mut moves = self.content.moves.as_ref().clone();
        moves.push(MoveSnapshot {
            side,
            number: before.fullmoves().get(),
            san: san.clone(),
        });
        self.content = GameContent {
            moves: Arc::new(moves),
            position: after,
            last_move: mv.from().map(|from| (from, mv.to())),
            material: MaterialPoints(0),
            white: self.content.white.clone(),
            black: self.content.black.clone(),
        };
        self.revision += 1;
        self.state = GameState::WhoseTurn(!side);
        Ok(GameUpdate::from_events(vec![GameEvent::MovePlayed {
            side,
            mv,
            san,
        }]))
    }

    fn set_premove(&mut self, _premove: UciMove) -> Result<GameUpdate, PlayError> {
        Err(PlayError::InvalidPremove)
    }

    fn cancel_premove(&mut self) -> Result<GameUpdate, PlayError> {
        Err(PlayError::NoPremove)
    }

    fn take_back(&mut self, _amount: Takeback, _now: Timestamp) -> Result<GameUpdate, PlayError> {
        Err(PlayError::NothingToTakeBack)
    }

    fn resign_now(&mut self, now: Timestamp) -> Result<GameUpdate, PlayError> {
        self.end_if_timed_out(now)?;
        let Some(side) = self.active_side() else {
            return Err(PlayError::NotStarted);
        };
        let result = if side == Color::White {
            GameResult::BlackWins(WinReason::Resignation)
        } else {
            GameResult::WhiteWins(WinReason::Resignation)
        };
        self.state = GameState::Over(result);
        self.revision += 1;
        Ok(GameUpdate::from_events(vec![GameEvent::GameOver {
            result,
        }]))
    }

    fn abort(&mut self, _now: Timestamp) -> Result<GameUpdate, PlayError> {
        let result = GameResult::Aborted;
        self.state = GameState::Over(result);
        self.revision += 1;
        Ok(GameUpdate::from_events(vec![GameEvent::GameOver {
            result,
        }]))
    }

    fn offer_draw_now(&mut self, _now: Timestamp) -> Result<GameUpdate, PlayError> {
        Ok(GameUpdate::from_events(Vec::new()))
    }

    fn accept_draw_now(&mut self, _now: Timestamp) -> Result<GameUpdate, PlayError> {
        Err(PlayError::NoDrawOffer)
    }

    fn claim_draw_now(&mut self, _now: Timestamp) -> Result<GameUpdate, PlayError> {
        Err(PlayError::DrawNotClaimable)
    }

    fn resolve_engine_failure(
        &mut self,
        choice: EngineFailureChoice,
        _now: Timestamp,
    ) -> Result<GameUpdate, PlayError> {
        let GameState::EngineThinking { side, paused } = self.state.clone() else {
            return Err(PlayError::NoEngineFailure);
        };
        if paused.is_none() {
            return Err(PlayError::NoEngineFailure);
        }
        match choice {
            EngineFailureChoice::Restart => {
                self.state = GameState::WhoseTurn(side);
            }
            EngineFailureChoice::End => {
                let result = if side == Color::White {
                    GameResult::BlackWins(WinReason::IllegalMove)
                } else {
                    GameResult::WhiteWins(WinReason::IllegalMove)
                };
                self.state = GameState::Over(result);
                self.revision += 1;
            }
        }
        Ok(GameUpdate::from_events(Vec::new()))
    }

    fn tick(&mut self, now: Timestamp) -> Result<GameUpdate, PlayError> {
        if matches!(self.state, GameState::Over(_) | GameState::SettingUp) {
            return Err(PlayError::GameOver);
        }
        self.end_if_timed_out(now)?;
        Ok(GameUpdate::from_events(Vec::new()))
    }

    fn apply_background(
        &mut self,
        _event: BackgroundEvent,
        _now: Timestamp,
    ) -> Result<GameUpdate, PlayError> {
        Ok(GameUpdate::from_events(Vec::new()))
    }

    fn rematch_setup(&self, date: String) -> GameSetup {
        let mut setup = self.setup.clone();
        setup.date = date;
        setup
    }

    fn close(self: Box<Self>) -> BoxFuture<'static, ()> {
        *lock(&self.closes) += 1;
        Box::pin(async {})
    }
}

fn start_move() -> Move {
    Move::Normal {
        role: shakmaty::Role::Pawn,
        from: Square::E2,
        capture: None,
        to: Square::E4,
        promotion: None,
    }
}

fn click_square(visual: &mut VisualTestContext, square: &str) {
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

fn start_game(
    handle: &WindowHandle<Workspace>,
    visual: &mut VisualTestContext,
    harness: &Harness,
    spec: FakeGameSpec,
) -> TabId {
    let tab_id = open_play_tab(handle, visual, harness);
    harness.play.queue_game(spec);
    click_debug(visual, "play-start-game");
    settle(visual, harness);
    draw(visual);
    tab_id
}

fn play_e4(visual: &mut VisualTestContext) {
    click_square(visual, "e2");
    click_square(visual, "e4");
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
async fn closing_a_started_game_without_moves_does_not_ask(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let tab_id = start_game(&handle, &mut visual, &harness, FakeGameSpec::default());
    assert!(visual.debug_bounds("play-game").is_some());
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.request_close_tab(tab_id, Some(tab_id), cx);
    });
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_none());
    workspace_click(&handle, &mut visual, move |ws, _| {
        assert!(ws.tabs.tab(tab_id).is_none());
        assert!(!ws.activities.contains_key(&tab_id));
    });
    assert_eq!(harness.play.closes(), 1);
}

#[gpui::test]
async fn closing_a_running_game_asks_then_hands_it_to_the_save_question(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let tab_id = start_game(&handle, &mut visual, &harness, FakeGameSpec::default());
    play_e4(&mut visual);
    draw(&mut visual);
    assert!(visual.debug_bounds("play-move-0").is_some());
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.request_close_tab(tab_id, Some(tab_id), cx);
    });
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(a11y(&mut visual).contains("Game is still running"));
    click_debug(&mut visual, "dialog-choice-keep_playing");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_none());
    assert_eq!(harness.play.closes(), 0);
    assert!(workspace_click(&handle, &mut visual, move |ws, _| {
        ws.tabs.tab(tab_id).is_some() && ws.activities.contains_key(&tab_id)
    }));
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.request_close_tab(tab_id, Some(tab_id), cx);
    });
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "dialog-choice-end_game");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert_eq!(harness.play.closes(), 1);
    let tree = a11y(&mut visual);
    assert!(tree.contains("Close tab"), "{tree}");
    click_debug(&mut visual, "dialog-choice-cancel");
    settle(&mut visual, &harness);
    draw(&mut visual);
    workspace_click(&handle, &mut visual, move |ws, _| {
        assert!(!ws.activities.contains_key(&tab_id));
        let tab = ws.tabs.tab(tab_id).expect("converted game tab");
        let game = tab.content().as_game().expect("ordinary game");
        assert!(game.is_unsaved());
        assert_eq!(game.tree().main_line().count(), 2);
        assert_eq!(tab.title(), TabTitle::NewGame);
    });
}

#[gpui::test]
async fn finished_game_analyse_selects_adjacent_tab_and_play_again_keeps_focus(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let play_tab = start_game(
        &handle,
        &mut visual,
        &harness,
        FakeGameSpec::finished(GameResult::BlackWins(WinReason::Resignation)),
    );
    assert!(visual.debug_bounds("play-result").is_some());
    click_debug(&mut visual, "play-analyse");
    settle(&mut visual, &harness);
    draw(&mut visual);
    let game_tab = workspace_click(&handle, &mut visual, |ws, _| {
        let ids: Vec<TabId> = ws.tabs.tabs().iter().map(|tab| tab.id()).collect();
        assert_eq!(ids.len(), 2);
        assert_eq!(ids[0], play_tab);
        let game_tab = ids[1];
        assert_eq!(ws.tabs.active(), Some(game_tab));
        let game = ws
            .tabs
            .tab(game_tab)
            .and_then(|tab| tab.content().as_game())
            .expect("handed over game");
        assert!(game.is_unsaved());
        assert_eq!(game.tree().main_line().count(), 2);
        game_tab
    });
    assert_ne!(game_tab, play_tab);
    assert_eq!(harness.play.closes(), 1);
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.activate_tab(play_tab, cx);
    });
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("play-setup").is_some());

    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let play_tab = start_game(
        &handle,
        &mut visual,
        &harness,
        FakeGameSpec::finished(GameResult::WhiteWins(WinReason::Resignation)),
    );
    harness.play.queue_game(FakeGameSpec::default());
    click_debug(&mut visual, "play-play-again");
    settle(&mut visual, &harness);
    draw(&mut visual);
    workspace_click(&handle, &mut visual, |ws, _| {
        let ids: Vec<TabId> = ws.tabs.tabs().iter().map(|tab| tab.id()).collect();
        assert_eq!(ids.len(), 2);
        assert_eq!(ids[0], play_tab);
        assert_eq!(ws.tabs.active(), Some(play_tab));
        let background = ws.tabs.tab(ids[1]).expect("old game tab");
        let game = background.content().as_game().expect("old game");
        assert!(game.is_unsaved());
        assert_eq!(game.tree().main_line().count(), 2);
    });
    assert!(visual.debug_bounds("play-game").is_some());
    assert_eq!(harness.play.closes(), 1);
}

#[gpui::test]
async fn two_play_tabs_keep_independent_start_jobs_across_tab_switches(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let first = open_play_tab(&handle, &mut visual, &harness);
    let first_sender = harness.play.queue_delayed_game(FakeGameSpec::default());
    click_debug(&mut visual, "play-start-game");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("play-starting").is_some());
    workspace_click(&handle, &mut visual, |ws, cx| ws.new_tab(cx));
    settle(&mut visual, &harness);
    let second = open_play_tab(&handle, &mut visual, &harness);
    assert_ne!(first, second);
    let second_sender = harness.play.queue_delayed_game(FakeGameSpec::default());
    click_debug(&mut visual, "play-start-game");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("play-starting").is_some());
    assert_eq!(harness.play.starts(), 2);
    second_sender.send(()).unwrap_or(());
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("play-game").is_some());
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.activate_tab(first, cx);
    });
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("play-starting").is_some());
    first_sender.send(()).unwrap_or(());
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("play-game").is_some());
    assert_eq!(harness.play.closes(), 0);
}

#[gpui::test]
async fn a_closed_play_tab_discards_and_closes_a_late_start_result(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let tab_id = open_play_tab(&handle, &mut visual, &harness);
    let sender = harness.play.queue_delayed_game(FakeGameSpec::default());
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
    assert_eq!(harness.play.closes(), 2);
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
        ws.show_play_engine(cx);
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
async fn engine_rename_and_removal_during_a_running_game_never_hide_the_game(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    seed_installed_engines(&harness, &[("/engines/used", "Used Engine")]);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let tab_id = start_game(&handle, &mut visual, &harness, FakeGameSpec::default());
    assert_eq!(harness.play.setups()[0].second.name, "Used Engine");
    assert!(visual.debug_bounds("play-game").is_some());
    click_debug(&mut visual, "sidebar-engines");
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "engine-name-field");
    visual.simulate_keystrokes("ctrl-a");
    visual.simulate_input("Renamed");
    visual.simulate_keystrokes("enter");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert_eq!(
        InstalledEngines::load(harness.choices.as_ref()).0.entries()[0].name(),
        "Renamed"
    );
    workspace_click(&handle, &mut visual, |ws, cx| ws.show_play_engine(cx));
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert_eq!(
        workspace_click(&handle, &mut visual, |ws, _| ws.tabs.active()),
        Some(tab_id)
    );
    assert!(visual.debug_bounds("play-game").is_some());
    assert!(visual.debug_bounds("play-engine-failure").is_none());
    assert!(visual.debug_bounds("decision-dialog").is_none());
    click_debug(&mut visual, "sidebar-engines");
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "engine-remove");
    draw(&mut visual);
    click_debug(&mut visual, "engine-remove-confirm");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(
        InstalledEngines::load(harness.choices.as_ref())
            .0
            .entries()
            .is_empty()
    );
    workspace_click(&handle, &mut visual, |ws, cx| ws.show_play_engine(cx));
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("play-game").is_some());
    assert!(visual.debug_bounds("play-engine-failure").is_none());
    assert_eq!(harness.play.closes(), 0);
}

#[gpui::test]
async fn a_background_timed_game_still_loses_on_time(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let tab_id = start_game(&handle, &mut visual, &harness, FakeGameSpec::timed(1_000));
    assert!(visual.debug_bounds("play-game").is_some());
    workspace_click(&handle, &mut visual, |ws, cx| ws.new_tab(cx));
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("start-page").is_some());
    harness.clock.advance(Duration::from_millis(1_100));
    visual
        .executor()
        .advance_clock(Duration::from_millis(1_100));
    visual.run_until_parked();
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.activate_tab(tab_id, cx);
    });
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("play-result").is_some());
    let tree = a11y(&mut visual);
    assert!(tree.contains("Black wins"), "{tree}");
    assert!(tree.contains("time"), "{tree}");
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
