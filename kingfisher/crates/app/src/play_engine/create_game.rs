//! Preparing a game: start position, book lookup and launching engines.

use std::io;
use std::sync::Arc;

use shakmaty::Color;
use tokio::runtime::Handle;

use crate::run_engine::{EngineLauncher, EngineSession};
use crate::run_jobs::Cancel;

use super::choose_book_start::list_book_starts;
use super::choose_random::RandomSource;
use super::create_start;
use super::describe_game::BackgroundEvent;
use super::describe_setup::{SidePlayer, StartChoice};
use super::error::{BookError, PlayError, SetupError, SetupField, SetupProblem};
use super::port::OpeningBookFiles;
use super::resolve_setup::{ResolvedSetup, StartContent};
use super::run_engine_worker::{
    EngineWorker, WorkerSetup, close_session_bounded, launch_configured,
};
use super::run_game::GameCore;
use tokio::sync::mpsc::UnboundedSender;

pub(super) struct Launched {
    pub(super) white: Option<Box<dyn EngineSession>>,
    pub(super) black: Option<Box<dyn EngineSession>>,
}

pub(super) struct WorkerSpawn<'a> {
    pub(super) core: &'a GameCore,
    pub(super) launcher: &'a Arc<dyn EngineLauncher>,
    pub(super) runtime: &'a Handle,
    pub(super) events: &'a UnboundedSender<BackgroundEvent>,
}

impl WorkerSpawn<'_> {
    pub(super) fn optional(
        &self,
        side: Color,
        session: Option<Box<dyn EngineSession>>,
    ) -> Option<EngineWorker> {
        let SidePlayer::Engine(engine) = self.core.side_player(side) else {
            return None;
        };
        let session = session?;
        Some(EngineWorker::spawn(
            self.runtime,
            WorkerSetup {
                side,
                launcher: Arc::clone(self.launcher),
                binary: engine.binary.clone(),
                options: engine.options.clone(),
                session,
                events: self.events.clone(),
            },
        ))
    }
}

pub(super) struct PrepareStart<'a> {
    pub(super) resolved: &'a ResolvedSetup,
    pub(super) runtime: &'a Handle,
    pub(super) books: Arc<dyn OpeningBookFiles>,
    pub(super) random: &'a mut RandomSource,
    pub(super) cancel: &'a Cancel,
}

pub(super) async fn prepare_start(plan: PrepareStart<'_>) -> Result<StartContent, PlayError> {
    let PrepareStart {
        resolved,
        runtime,
        books,
        random,
        cancel,
    } = plan;
    if !matches!(resolved.start, StartChoice::OpeningBook) {
        return Ok(create_start::build_start(&resolved.start)?);
    }
    let Some(book) = resolved.book.clone() else {
        return Err(
            SetupError::new(SetupField::OpeningBook, SetupProblem::MissingOpeningBook).into(),
        );
    };
    let path = book.path.clone();
    let reading = runtime.spawn_blocking(move || list_book_starts(&book, &*books));
    let starts = tokio::select! {
        biased;
        _ = cancel.cancelled() => return Err(PlayError::StartCancelled),
        result = reading => result
            .map_err(|_| BookError::Io {
                path: path.clone(),
                source: io::Error::other("opening book job failed"),
            })??,
    };
    let index = random.below(starts.len() as u64);
    let selected = usize::try_from(index)
        .ok()
        .and_then(|index| starts.into_iter().nth(index))
        .ok_or(BookError::Empty(path))?;
    Ok(StartContent {
        start: selected.start,
        moves: selected.moves,
    })
}

pub(super) async fn launch_sessions(
    core: &GameCore,
    launcher: &Arc<dyn EngineLauncher>,
    cancel: &Cancel,
) -> Result<Launched, PlayError> {
    let white = launch_side(core, launcher, Color::White, cancel).await?;
    let black = match launch_side(core, launcher, Color::Black, cancel).await {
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
    cancel: &Cancel,
) -> Result<Option<Box<dyn EngineSession>>, PlayError> {
    if cancel.is_cancelled() {
        return Err(PlayError::StartCancelled);
    }
    let SidePlayer::Engine(engine) = core.side_player(side) else {
        return Ok(None);
    };
    let launched = tokio::select! {
        biased;
        _ = cancel.cancelled() => return Err(PlayError::StartCancelled),
        result = launch_configured(launcher.as_ref(), &engine.binary, &engine.options, cancel) => result,
    };
    let session = match launched {
        Ok(session) if cancel.is_cancelled() => {
            close_session_bounded(session).await;
            return Err(PlayError::StartCancelled);
        }
        Ok(session) => session,
        Err(_) if cancel.is_cancelled() => return Err(PlayError::StartCancelled),
        Err(source) => {
            return Err(PlayError::EngineStart { side, source });
        }
    };
    Ok(Some(session))
}
