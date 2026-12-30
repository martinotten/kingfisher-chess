//! Internal commands, effects and shared notifications between the pure state
//! machine and the asynchronous driver.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

use shakmaty::Chess;
use tokio::sync::Notify;

use crate::run_engine::{EngineError, OptionValue, SearchLine, SearchRequest};
use crate::run_jobs::Cancel;

use super::describe_analysis::{EngineId, EngineProgram, SearchSettings};

/// Names one search a decision started so stale results can be dropped.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) struct SearchToken(pub(super) u64);

/// A user command applied to the pure state machine.
pub(super) enum Command {
    Navigate(Chess),
    SetEnabled {
        engine: EngineId,
        enabled: bool,
    },
    Toggle {
        engine: EngineId,
    },
    SetAllEnabled(bool),
    ToggleAll,
    SetSettings {
        engine: EngineId,
        settings: SearchSettings,
    },
    SetPermission(bool),
}

/// Names one search by engine and token.
#[derive(Clone)]
pub(super) struct EngineSearch {
    pub(super) engine: EngineId,
    pub(super) token: SearchToken,
}

/// Lines reported for one search.
pub(super) struct LineReport {
    pub(super) engine: EngineId,
    pub(super) token: SearchToken,
    pub(super) lines: Vec<SearchLine>,
}

/// Everything the pure state machine reacts to.
pub(super) enum Event {
    Command(Command),
    SearchStarted(EngineSearch),
    Lines(LineReport),
    SearchEnded(EngineSearch),
    SearchFailed {
        engine: EngineId,
        error: EngineError,
    },
    Tick,
}

/// A request to the driver to change running engine work.
pub(super) enum Effect {
    StartSearch(Box<StartSearchEffect>),
    CancelSearch {
        engine: EngineId,
        token: SearchToken,
    },
    CloseActor {
        engine: EngineId,
    },
}

/// Everything the driver needs to start one search.
pub(super) struct StartSearchEffect {
    pub(super) engine: EngineId,
    pub(super) token: SearchToken,
    pub(super) program: EngineProgram,
    pub(super) request: SearchRequest,
    pub(super) options: Vec<OptionValue>,
}

/// What an engine actor reports back to the driver.
pub(super) enum ActorEvent {
    Started(SearchToken),
    Lines {
        token: SearchToken,
        lines: Vec<SearchLine>,
    },
    Ended {
        token: SearchToken,
    },
    Failed(EngineError),
}

/// One command sent to an engine actor.
#[derive(Clone)]
pub(super) struct ActorCommand {
    pub(super) token: SearchToken,
    pub(super) request: SearchRequest,
    pub(super) options: Vec<OptionValue>,
}

struct ControlState {
    desired: Option<SearchToken>,
    current: Option<(SearchToken, Cancel)>,
}

/// Shared between the driver and one engine actor to cancel or supersede work.
pub(super) struct ActorControl {
    state: Mutex<ControlState>,
}

impl ActorControl {
    pub(super) fn new() -> Self {
        Self {
            state: Mutex::new(ControlState {
                desired: None,
                current: None,
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, ControlState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub(super) fn set_desired(&self, token: SearchToken) {
        self.lock().desired = Some(token);
    }

    pub(super) fn is_desired(&self, token: SearchToken) -> bool {
        self.lock().desired == Some(token)
    }

    pub(super) fn begin(&self, token: SearchToken, cancel: Cancel) -> bool {
        let mut state = self.lock();
        if state.desired != Some(token) {
            return false;
        }
        state.current = Some((token, cancel));
        true
    }

    pub(super) fn cancel(&self, token: SearchToken) {
        let mut state = self.lock();
        if state.desired == Some(token) {
            state.desired = None;
        }
        if let Some((current_token, cancel)) = &state.current
            && *current_token == token
        {
            cancel.cancel();
        }
    }

    pub(super) fn finish(&self, token: SearchToken) {
        let mut state = self.lock();
        if state
            .current
            .as_ref()
            .is_some_and(|(current, _)| *current == token)
        {
            state.current = None;
        }
    }
}

/// Coalesced wake-up signal for the UI, usable on any executor.
pub(super) struct Notifier {
    version: AtomicU64,
    seen: Mutex<u64>,
    wake: Notify,
}

impl Notifier {
    pub(super) fn new() -> Self {
        Self {
            version: AtomicU64::new(0),
            seen: Mutex::new(0),
            wake: Notify::new(),
        }
    }

    pub(super) fn notify(&self) {
        self.version.fetch_add(1, Ordering::SeqCst);
        self.wake.notify_one();
    }

    pub(super) async fn changed(&self) {
        loop {
            if self.consume_version() {
                return;
            }
            self.wake.notified().await;
        }
    }

    fn consume_version(&self) -> bool {
        let current = self.version.load(Ordering::SeqCst);
        let mut seen = self
            .seen
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if *seen == current {
            return false;
        }
        *seen = current;
        true
    }
}

#[cfg(test)]
mod tests;
