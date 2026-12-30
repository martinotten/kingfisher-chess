//! The async facade owning one game, its engine workers and book job.

use std::io;
use std::sync::Arc;

use kingfisher_domain::run_clock::{ClockTimes, Timestamp};
use shakmaty::uci::UciMove;
use shakmaty::{Color, Move};
use tokio::runtime::Handle;

use crate::run_engine::{EngineLauncher, EngineSession, SearchRequest};
use crate::run_jobs::{Cancel, JobSlot, Updates};

use super::choose_book_start::list_book_starts;
use super::choose_random::RandomSource;
use super::create_start;
use super::describe_game::{
    BackgroundEvent, BookReply, DrawReason, EngineFailureChoice, GameState, GameUpdate,
    SearchToken, Takeback,
};
use super::describe_setup::{GameSetup, SidePlayer, StartChoice};
use super::error::{BookError, PlayError, SetupError, SetupField, SetupProblem};
use super::port::OpeningBookFiles;
use super::resolve_setup::{resolve_setup, ResolvedSetup, StartContent};
use super::run_engine_worker::{
    close_session_bounded, launch_configured, EngineWorker, WorkerSetup,
};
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
    pub(super) book_slot: JobSlot<BookReply>,
    pub(super) book_updates: Option<Updates<BookReply>>,
    pub(super) book_pending: Option<PendingBook>,
    pub(super) active_cancel: Option<(SearchToken, Cancel)>,
}

/// A book lookup waiting for its reply.
pub(super) struct PendingBook {
    pub(super) token: SearchToken,
    pub(super) side: Color,
    pub(super) request: SearchRequest,
}

struct Launched {
    white: Option<Box<dyn EngineSession>>,
    black: Option<Box<dyn EngineSession>>,
}

struct WorkerSpawn<'a> {
    core: &'a GameCore,
    launcher: &'a Arc<dyn EngineLauncher>,
    runtime: &'a Handle,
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
    pub async fn prepare(setup: GameSetup, deps: PlayDeps) -> Result<Self, PlayError> {
        setup.validate()?;
        let PlayDeps {
            launcher,
            books,
            runtime,
            mut random,
        } = deps;
        let resolved = resolve_setup(setup, &mut random);
        let content =
            prepare_start(&resolved, &runtime, Arc::clone(&books), &mut random).await?;
        let core = GameCore::new(resolved, content)?;
        let launched = launch_sessions(&core, &launcher).await?;
        let spawn = WorkerSpawn {
            core: &core,
            launcher: &launcher,
            runtime: &runtime,
        };
        let white_worker = spawn.optional(Color::White, launched.white)?;
        let black_worker = match spawn.optional(Color::Black, launched.black) {
            Ok(worker) => worker,
            Err(error) => {
                if let Some(worker) = white_worker {
                    worker.close().await;
                }
                return Err(error);
            }
        };
        Ok(Self {
            core,
            books,
            runtime,
            random,
            white_worker,
            black_worker,
            book_slot: JobSlot::new(),
            book_updates: None,
            book_pending: None,
            active_cancel: None,
        })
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
    ) -> Result<Self, PlayError> {
        let mut game = Self::prepare(setup, deps).await?;
        game.begin(now)?;
        Ok(game)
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
    pub fn take_back(
        &mut self,
        amount: Takeback,
        now: Timestamp,
    ) -> Result<GameUpdate, PlayError> {
        let result = self.core.take_back(amount, now)?;
        self.process_core_result(result, now)
    }

    /// Resigns for `side`.
    ///
    /// # Errors
    ///
    /// Returns a typed error when the game is not active.
    pub fn resign(&mut self, side: Color) -> Result<GameUpdate, PlayError> {
        let result = self.core.resign(side)?;
        self.process_core_result(result, Timestamp(0))
    }

    /// Offers a draw for `side`.
    ///
    /// # Errors
    ///
    /// Returns a typed error when a draw offer is pending or the game is not
    /// active.
    pub fn offer_draw(&mut self, side: Color) -> Result<GameUpdate, PlayError> {
        let result = self.core.offer_draw(side)?;
        self.process_core_result(result, Timestamp(0))
    }

    /// Accepts the opponent's pending draw offer.
    ///
    /// # Errors
    ///
    /// Returns a typed error when there is no offer from the other side.
    pub fn accept_draw(&mut self, side: Color) -> Result<GameUpdate, PlayError> {
        let result = self.core.accept_draw(side)?;
        self.process_core_result(result, Timestamp(0))
    }

    /// Claims a threefold repetition or fifty-move draw.
    ///
    /// # Errors
    ///
    /// Returns a typed error when no claim is available for `side`.
    pub fn claim_draw(&mut self, side: Color) -> Result<GameUpdate, PlayError> {
        let result = self.core.claim_draw(side)?;
        self.process_core_result(result, Timestamp(0))
    }

    /// Aborts the game before a result is decided.
    ///
    /// # Errors
    ///
    /// Returns a typed error when the game is not active.
    pub fn abort(&mut self) -> Result<GameUpdate, PlayError> {
        let result = self.core.abort()?;
        self.process_core_result(result, Timestamp(0))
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

    /// Waits for the next book lookup or engine search reply.
    pub async fn next_background(&mut self) -> Option<BackgroundEvent> {
        self.next_background_impl().await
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
        if let Some((_, cancel)) = self.active_cancel.take() {
            cancel.cancel();
        }
        self.book_slot.cancel();
        self.book_updates = None;
        self.book_pending = None;
    }
}

impl Drop for PlayGame {
    fn drop(&mut self) {
        self.stop_jobs();
    }
}

impl WorkerSpawn<'_> {
    fn optional(
        &self,
        side: Color,
        session: Option<Box<dyn EngineSession>>,
    ) -> Result<Option<EngineWorker>, PlayError> {
        let Some(session) = session else {
            return Ok(None);
        };
        let SidePlayer::Engine(engine) = self.core.side_player(side) else {
            return Err(PlayError::History);
        };
        Ok(Some(EngineWorker::spawn(
            self.runtime,
            WorkerSetup {
                side,
                launcher: Arc::clone(self.launcher),
                binary: engine.binary.clone(),
                options: engine.options.clone(),
                session,
            },
        )))
    }
}

async fn prepare_start(
    resolved: &ResolvedSetup,
    runtime: &Handle,
    books: Arc<dyn OpeningBookFiles>,
    random: &mut RandomSource,
) -> Result<StartContent, PlayError> {
    if !matches!(resolved.start, StartChoice::OpeningBook) {
        return Ok(create_start::build_start(&resolved.start)?);
    }
    let Some(book) = resolved.book.clone() else {
        return Err(SetupError::new(
            SetupField::OpeningBook,
            SetupProblem::MissingOpeningBook,
        )
        .into());
    };
    let path = book.path.clone();
    let starts = runtime
        .spawn_blocking(move || list_book_starts(&book, &*books))
        .await
        .map_err(|_| BookError::Io {
            path: path.clone(),
            source: io::Error::other("opening book job failed"),
        })??;
    let index = random.below(starts.len() as u64);
    let selected = usize::try_from(index)
        .ok()
        .and_then(|index| starts.into_iter().nth(index))
        .ok_or_else(|| BookError::Empty(path))?;
    Ok(StartContent {
        start: selected.start,
        moves: selected.moves,
    })
}

async fn launch_sessions(
    core: &GameCore,
    launcher: &Arc<dyn EngineLauncher>,
) -> Result<Launched, PlayError> {
    let white = launch_side(core, launcher, Color::White).await?;
    let black = match launch_side(core, launcher, Color::Black).await {
        Ok(session) => session,
        Err(error) => {
            if let Some(session) = white {
                close_session_bounded(session).await;
            }
            return Err(error);
        }
    };
    Ok(Launched { white, black })
}

async fn launch_side(
    core: &GameCore,
    launcher: &Arc<dyn EngineLauncher>,
    side: Color,
) -> Result<Option<Box<dyn EngineSession>>, PlayError> {
    let SidePlayer::Engine(engine) = core.side_player(side) else {
        return Ok(None);
    };
    let cancel = Cancel::new();
    let session = launch_configured(
        launcher.as_ref(),
        &engine.binary,
        &engine.options,
        &cancel,
    )
    .await
    .map_err(|source| PlayError::EngineStart { side, source })?;
    Ok(Some(session))
}

