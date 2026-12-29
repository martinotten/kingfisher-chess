//! Feeds the newest search line per MultiPV rank to the caller's sink.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use kingfisher_app::run_engine::{LineSink, SearchLine};
use tokio::sync::Notify;
use tokio::task::JoinHandle;

use super::spawn_engine::lock_state;

/// A coalescing mailbox that never blocks the engine reader.
#[derive(Clone)]
pub(super) struct LineFeed {
    inner: Arc<Inner>,
}

struct Inner {
    state: Mutex<FeedState>,
    notify: Notify,
}

#[derive(Default)]
struct FeedState {
    pending: BTreeMap<u16, SearchLine>,
    closed: bool,
}

impl LineFeed {
    /// Creates an empty feed.
    pub(super) fn new() -> Self {
        Self {
            inner: Arc::new(Inner {
                state: Mutex::new(FeedState::default()),
                notify: Notify::new(),
            }),
        }
    }

    /// Replaces the pending line of the same rank.
    pub(super) fn push(&self, line: SearchLine) {
        let mut state = lock_state(&self.inner.state);
        state.pending.insert(line.multipv.get(), line);
        drop(state);
        self.inner.notify.notify_one();
    }

    /// Marks the stream as finished after all pending lines are delivered.
    pub(super) fn close(&self) {
        lock_state(&self.inner.state).closed = true;
        self.inner.notify.notify_one();
    }

    /// Waits for the next batch of newest lines, or none after close.
    pub(super) async fn next_batch(&self) -> Option<Vec<SearchLine>> {
        loop {
            match self.poll_batch() {
                FeedStep::Lines(lines) => return Some(lines),
                FeedStep::Done => return None,
                FeedStep::Wait => self.inner.notify.notified().await,
            }
        }
    }

    fn poll_batch(&self) -> FeedStep {
        let mut state = lock_state(&self.inner.state);
        if !state.pending.is_empty() {
            let pending = std::mem::take(&mut state.pending);
            FeedStep::Lines(pending.into_values().collect())
        } else if state.closed {
            FeedStep::Done
        } else {
            FeedStep::Wait
        }
    }
}

enum FeedStep {
    Lines(Vec<SearchLine>),
    Wait,
    Done,
}

/// Spawns the consumer task that calls the line sink on its own schedule.
pub(super) fn spawn_line_consumer(feed: LineFeed, mut on_line: LineSink) -> JoinHandle<()> {
    tokio::spawn(async move {
        while let Some(lines) = feed.next_batch().await {
            for line in lines {
                on_line.call(line);
            }
        }
    })
}
