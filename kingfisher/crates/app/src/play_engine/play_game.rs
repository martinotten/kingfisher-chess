//! The async facade owning one game, its engine workers and book job.

use std::sync::Arc;

use super::run_clock::{ClockTimes, Timestamp};
use shakmaty::uci::UciMove;
use shakmaty::{Color, Move, Position};
use tokio::runtime::Handle;

use crate::run_engine::{EngineLauncher, SearchRequest};
use crate::run_jobs::{Cancel, JobSlot};
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::watch;

use super::choose_random::RandomSource;
use super::collect_events::GameEvents;
use super::create_game::{PrepareStart, WorkerSpawn, launch_sessions, prepare_start};
use super::describe_game::{
    BackgroundEvent, DrawReason, EngineFailureChoice, GameState, GameUpdate, SearchToken, Takeback,
};
use super::describe_setup::GameSetup;
use super::error::PlayError;
use super::port::OpeningBookFiles;
use super::resolve_setup::resolve_setup;
use super::run_engine_worker::EngineWorker;
use super::run_game::GameCore;

/// Everything the outside world provides to start and run one game.
pub struct PlayDeps {
    /// Launches engine processes.
    pub launcher: Arc<dyn EngineLauncher>,
    /// Reads opening book files.
    pub books: Arc<dyn OpeningBookFiles>,
    /// The runtime for engine and book jobs.
    pub runtime: Handle,
    /// The randomness for colours and book choices.
    pub random: RandomSource,
}

impl PlayDeps {
    /// Bundles the services needed by one game.
    pub fn new(
        launcher: Arc<dyn EngineLauncher>,
        books: Arc<dyn OpeningBookFiles>,
        runtime: Handle,
        random: RandomSource,
    ) -> Self {
        Self {
            launcher,
            books,
            runtime,
            random,
        }
    }
}

/// A running or finished game, including its clocks and engine workers.
pub struct PlayGame {
    pub(super) core: GameCore,
    pub(super) books: Arc<dyn OpeningBookFiles>,
    pub(super) runtime: Handle,
    pub(super) random: RandomSource,
    pub(super) white_worker: Option<EngineWorker>,
    pub(super) black_worker: Option<EngineWorker>,
    pub(super) book_slot: JobSlot<()>,
    pub(super) book_pending: Option<PendingBook>,
    pub(super) active_cancel: Option<(SearchToken, Cancel)>,
    pub(super) events: Option<UnboundedSender<BackgroundEvent>>,
    pub(super) lifecycle: watch::Sender<bool>,
}

/// A book lookup waiting for its reply.
pub(super) struct PendingBook {
    pub(super) token: SearchToken,
    pub(super) side: Color,
    pub(super) request: SearchRequest,
}

async fn close_launched(launched: super::create_game::Launched) {
    if let Some(white) = launched.white {
        super::run_engine_worker::close_session_bounded(white).await;
    }
    if let Some(black) = launched.black {
        super::run_engine_worker::close_session_bounded(black).await;
    }
}

struct PreparedStart {
    core: GameCore,
    launcher: Arc<dyn EngineLauncher>,
    books: Arc<dyn OpeningBookFiles>,
    runtime: Handle,
    random: RandomSource,
    launched: super::create_game::Launched,
}

async fn launch_start(
    setup: GameSetup,
    deps: PlayDeps,
    cancel: &Cancel,
) -> Result<PreparedStart, PlayError> {
    setup.validate()?;
    let PlayDeps {
        launcher,
        books,
        runtime,
        mut random,
    } = deps;
    let resolved = resolve_setup(setup, &mut random);
    let content = prepare_start(PrepareStart {
        resolved: &resolved,
        runtime: &runtime,
        books: Arc::clone(&books),
        random: &mut random,
        cancel,
    })
    .await?;
    let core = GameCore::new(resolved, content)?;
    let launched = launch_sessions(&core, &launcher, cancel).await?;
    if cancel.is_cancelled() {
        close_launched(launched).await;
        return Err(PlayError::StartCancelled);
    }
    Ok(PreparedStart {
        core,
        launcher,
        books,
        runtime,
        random,
        launched,
    })
}

impl PlayGame {
    /// Validates the setup, reads the book if needed and launches engines.
    ///
    /// The returned game is still in [`GameState::SettingUp`] until
    /// [`PlayGame::begin`] starts its clock.
    ///
    /// # Errors
    ///
    /// Returns a typed error naming the setup field, book failure or engine
    /// side that prevented the game from being prepared.
    pub async fn prepare(
        setup: GameSetup,
        deps: PlayDeps,
    ) -> Result<(Self, GameEvents), PlayError> {
        let cancel = Cancel::new();
        Self::prepare_with_cancel(setup, deps, &cancel).await
    }

    /// Prepares a game that can be cancelled while books or engines start.
    ///
    /// # Errors
    ///
    /// Returns the same errors as [`PlayGame::prepare`], or
    /// [`PlayError::StartCancelled`].
    pub async fn prepare_with_cancel(
        setup: GameSetup,
        deps: PlayDeps,
        cancel: &Cancel,
    ) -> Result<(Self, GameEvents), PlayError> {
        if cancel.is_cancelled() {
            return Err(PlayError::StartCancelled);
        }
        let PreparedStart {
            core,
            launcher,
            books,
            runtime,
            random,
            launched,
        } = launch_start(setup, deps, cancel).await?;
        let (events_tx, events_rx) = tokio::sync::mpsc::unbounded_channel();
        let (lifecycle, lifecycle_rx) = tokio::sync::watch::channel(false);
        let spawn = WorkerSpawn {
            core: &core,
            launcher: &launcher,
            runtime: &runtime,
            events: &events_tx,
        };
        let white_worker = spawn.optional(Color::White, launched.white);
        let black_worker = spawn.optional(Color::Black, launched.black);
        let events = GameEvents::new(events_rx, lifecycle_rx);
        Ok((
            Self {
                core,
                books,
                runtime,
                random,
                white_worker,
                black_worker,
                book_slot: JobSlot::new(),
                book_pending: None,
                active_cancel: None,
                events: Some(events_tx),
                lifecycle,
            },
            events,
        ))
    }

    /// Prepares and begins a game with its clock running at `now`.
    ///
    /// # Errors
    ///
    /// Returns the same errors as [`PlayGame::prepare`] or [`PlayGame::begin`].
    pub async fn start(
        setup: GameSetup,
        deps: PlayDeps,
        now: Timestamp,
    ) -> Result<(Self, GameEvents), PlayError> {
        let cancel = Cancel::new();
        Self::start_with_cancel(setup, deps, now, &cancel).await
    }

    /// Prepares and begins a game that can be cancelled while starting.
    ///
    /// # Errors
    ///
    /// Returns the same errors as [`PlayGame::start`], or
    /// [`PlayError::StartCancelled`].
    pub async fn start_with_cancel(
        setup: GameSetup,
        deps: PlayDeps,
        now: Timestamp,
        cancel: &Cancel,
    ) -> Result<(Self, GameEvents), PlayError> {
        let (mut game, events) = Self::prepare_with_cancel(setup, deps, cancel).await?;
        if cancel.is_cancelled() {
            game.abort_start_closing().await;
            return Err(PlayError::StartCancelled);
        }
        game.begin(now)?;
        Ok((game, events))
    }

    async fn abort_start_closing(self) {
        self.close().await;
    }

    /// Starts the clock and enters the first turn.
    ///
    /// # Errors
    ///
    /// Returns [`PlayError::AlreadyStarted`] when the game was started before.
    pub fn begin(&mut self, now: Timestamp) -> Result<GameUpdate, PlayError> {
        let result = self.core.begin(now)?;
        self.process_core_result(result, now)
    }

    /// The current phase of the state machine.
    pub fn state(&self) -> &GameState {
        self.core.state()
    }

    /// The current game as a normal editable tree.
    pub fn tree(&self) -> kingfisher_domain::game_tree::GameTree {
        self.core.tree()
    }

    /// Remaining clock times projected to `now`; frozen while paused.
    pub fn clock_times(&self, now: Timestamp) -> ClockTimes {
        self.core.clock_times(now)
    }

    /// The draw a side to move could claim now, if any.
    pub fn claimable_draw(&self) -> Option<DrawReason> {
        self.core.claimable_draw()
    }

    /// The queued premove, if any.
    pub fn premove(&self) -> Option<UciMove> {
        self.core.premove()
    }

    /// The token of the engine search that can still change the game.
    pub fn active_search_token(&self) -> Option<SearchToken> {
        self.core.active_token
    }

    /// Plays a person's move at `now`.
    ///
    /// # Errors
    ///
    /// Returns a typed error when the move is wrong for the current state or
    /// position.
    pub fn make_move(&mut self, mv: Move, now: Timestamp) -> Result<GameUpdate, PlayError> {
        let result = self.core.player_move(mv, now)?;
        self.process_core_result(result, now)
    }

    /// Queues a premove for the side not to move.
    ///
    /// # Errors
    ///
    /// Returns a typed error in the wrong state or for a non-normal move.
    pub fn set_premove(&mut self, premove: UciMove) -> Result<GameUpdate, PlayError> {
        let result = self.core.set_premove(premove)?;
        self.process_core_result(result, Timestamp(0))
    }

    /// Removes the queued premove.
    ///
    /// # Errors
    ///
    /// Returns [`PlayError::NoPremove`] when no premove is queued.
    pub fn cancel_premove(&mut self) -> Result<GameUpdate, PlayError> {
        let result = self.core.cancel_premove()?;
        self.process_core_result(result, Timestamp(0))
    }

    /// Takes moves back and restores the clocks to before the removed moves.
    ///
    /// # Errors
    ///
    /// Returns a typed error when there is nothing to take back or the target
    /// ply is outside the removable history.
    pub fn take_back(&mut self, amount: Takeback, now: Timestamp) -> Result<GameUpdate, PlayError> {
        let result = self.core.take_back(amount, now)?;
        self.process_core_result(result, now)
    }

    /// Resigns for `side`.
    ///
    /// # Errors
    ///
    /// Returns a typed error when the game is not active.
    pub fn resign(&mut self, side: Color, now: Timestamp) -> Result<GameUpdate, PlayError> {
        let result = self.core.resign(side, now)?;
        self.process_core_result(result, now)
    }

    /// Offers a draw for `side`.
    ///
    /// # Errors
    ///
    /// Returns a typed error when a draw offer is pending or the game is not
    /// active.
    pub fn offer_draw(&mut self, side: Color, now: Timestamp) -> Result<GameUpdate, PlayError> {
        let result = self.core.offer_draw(side, now)?;
        self.process_core_result(result, now)
    }

    /// Accepts the opponent's pending draw offer.
    ///
    /// # Errors
    ///
    /// Returns a typed error when there is no offer from the other side.
    pub fn accept_draw(&mut self, side: Color, now: Timestamp) -> Result<GameUpdate, PlayError> {
        let result = self.core.accept_draw(side, now)?;
        self.process_core_result(result, now)
    }

    /// Claims a threefold repetition or fifty-move draw.
    ///
    /// # Errors
    ///
    /// Returns a typed error when no claim is available for `side`.
    pub fn claim_draw(&mut self, side: Color, now: Timestamp) -> Result<GameUpdate, PlayError> {
        let result = self.core.claim_draw(side, now)?;
        self.process_core_result(result, now)
    }

    /// Aborts the game before a result is decided.
    ///
    /// # Errors
    ///
    /// Returns a typed error when the game is not active.
    pub fn abort(&mut self, now: Timestamp) -> Result<GameUpdate, PlayError> {
        let result = self.core.abort(now)?;
        self.process_core_result(result, now)
    }

    /// Lets the clock reach `now`, ending the game when a flag fell.
    ///
    /// # Errors
    ///
    /// Returns a typed error before the game starts or after it ended.
    pub fn tick(&mut self, now: Timestamp) -> Result<GameUpdate, PlayError> {
        let result = self.core.tick(now)?;
        self.process_core_result(result, now)
    }

    /// Restarts the failed engine or ends the game after an engine failure.
    ///
    /// # Errors
    ///
    /// Returns [`PlayError::NoEngineFailure`] when the game is not paused by an
    /// engine failure.
    pub fn resolve_engine_failure(
        &mut self,
        choice: EngineFailureChoice,
        now: Timestamp,
    ) -> Result<GameUpdate, PlayError> {
        let result = self.core.resolve_engine_failure(choice, now)?;
        self.process_core_result(result, now)
    }

    /// The pending draw offer, if any.
    pub fn draw_offer(&self) -> Option<Color> {
        self.core.draw_offer
    }

    /// Offers a draw for the side to move.
    ///
    /// # Errors
    ///
    /// Returns a typed error when a draw offer is not allowed or pending.
    pub fn offer_draw_now(&mut self, now: Timestamp) -> Result<GameUpdate, PlayError> {
        let side = self.core.position.turn();
        self.offer_draw(side, now)
    }

    /// Accepts the pending draw offer for the other side.
    ///
    /// # Errors
    ///
    /// Returns [`PlayError::NoDrawOffer`] when no offer is pending.
    pub fn accept_draw_now(&mut self, now: Timestamp) -> Result<GameUpdate, PlayError> {
        let Some(by) = self.core.draw_offer else {
            return Err(PlayError::NoDrawOffer);
        };
        self.accept_draw(!by, now)
    }

    /// Claims a draw for the side to move.
    ///
    /// # Errors
    ///
    /// Returns [`PlayError::DrawNotClaimable`] when nothing can be claimed.
    pub fn claim_draw_now(&mut self, now: Timestamp) -> Result<GameUpdate, PlayError> {
        let side = self.core.position.turn();
        self.claim_draw(side, now)
    }

    /// Resigns for the side that would resign from the board.
    ///
    /// # Errors
    ///
    /// Returns a typed error when the game is not active.
    pub fn resign_now(&mut self, now: Timestamp) -> Result<GameUpdate, PlayError> {
        let Some(side) = self.resign_side() else {
            return Err(if matches!(self.state(), GameState::Over(_)) {
                PlayError::GameOver
            } else {
                PlayError::NotStarted
            });
        };
        self.resign(side, now)
    }

    /// Applies a background reply with the timestamp it arrived at.
    ///
    /// # Errors
    ///
    /// Returns [`PlayError::StaleBackground`] when the reply belongs to an
    /// older search, or a game error if the state no longer accepts it.
    pub fn apply_background(
        &mut self,
        event: BackgroundEvent,
        now: Timestamp,
    ) -> Result<GameUpdate, PlayError> {
        self.apply_background_impl(event, now)
    }

    /// Stops all engine processes and book work within a bounded time.
    pub async fn close(mut self) {
        self.stop_jobs();
        let white = self.white_worker.take();
        let black = self.black_worker.take();
        match (white, black) {
            (Some(white), Some(black)) => {
                tokio::join!(white.close(), black.close());
            }
            (Some(worker), None) | (None, Some(worker)) => worker.close().await,
            (None, None) => {}
        }
    }

    fn stop_jobs(&mut self) {
        self.lifecycle.send_replace(true);
        if let Some((_, cancel)) = self.active_cancel.take() {
            cancel.cancel();
        }
        self.book_slot.cancel();
        self.book_pending = None;
        self.events = None;
    }
}
