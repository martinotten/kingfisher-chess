//! Interrupts running DuckDB SQL when a search is cancelled.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, JoinHandle, Thread};
use std::time::Duration;

use duckdb::Connection;
use kingfisher_app::run_jobs::Cancel;

/// Pause between two interrupts of the same cancelled job.
const INTERRUPT_AGAIN: Duration = Duration::from_millis(5);

/// Only a live interrupt guard whose own cancel token fired may interrupt SQL.
pub(super) fn should_interrupt(stopped: bool, cancelled: bool) -> bool {
    !stopped && cancelled
}

/// Keeps interrupting one connection's running SQL while `cancel` is set.
pub(crate) struct QueryInterrupt {
    stop: Option<Arc<StopSignal>>,
    thread: Option<JoinHandle<()>>,
}

impl QueryInterrupt {
    pub(crate) fn start(connection: &Connection, cancel: &Cancel) -> Self {
        let interrupt = connection.interrupt_handle();
        if cancel.is_cancelled() {
            interrupt.interrupt();
            return Self {
                stop: None,
                thread: None,
            };
        }
        let stop = Arc::new(StopSignal::default());
        let worker_stop = Arc::clone(&stop);
        let worker_cancel = cancel.clone();
        let thread = thread::spawn(move || {
            let cancel_future = worker_cancel.cancelled();
            let stop_future = worker_stop.wait();
            wait_for(WaitEither {
                left: Box::pin(cancel_future),
                right: Box::pin(stop_future),
            });
            // DuckDB forgets an interrupt that arrives between two statements, so one is not enough.
            while should_interrupt(worker_stop.is_stopped(), worker_cancel.is_cancelled()) {
                interrupt.interrupt();
                thread::park_timeout(INTERRUPT_AGAIN);
            }
        });
        Self {
            stop: Some(stop),
            thread: Some(thread),
        }
    }
}

impl Drop for QueryInterrupt {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            stop.stop();
        }
        if let Some(thread) = self.thread.take() {
            drop(thread.join());
        }
    }
}

/// Runs `work` while a cancellation interrupts `connection`'s SQL queries.
pub(crate) fn interruptible<T, E>(
    connection: &Connection,
    cancel: &Cancel,
    work: impl FnOnce() -> Result<T, E>,
    cancelled: impl FnOnce() -> E,
) -> Result<T, E> {
    let guard = QueryInterrupt::start(connection, cancel);
    let result = work();
    drop(guard);
    if result.is_err() && cancel.is_cancelled() {
        Err(cancelled())
    } else {
        result
    }
}

#[derive(Default)]
struct StopState {
    stopped: bool,
    waker: Option<Waker>,
}

#[derive(Default)]
struct StopSignal {
    state: Mutex<StopState>,
}

impl StopSignal {
    fn stop(&self) {
        let mut state = lock_state(self);
        state.stopped = true;
        if let Some(waker) = state.waker.take() {
            waker.wake();
        }
    }

    fn is_stopped(&self) -> bool {
        lock_state(self).stopped
    }

    fn wait(self: &Arc<Self>) -> StopFuture {
        StopFuture {
            signal: Arc::clone(self),
        }
    }
}

fn lock_state(signal: &StopSignal) -> MutexGuard<'_, StopState> {
    signal
        .state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

struct StopFuture {
    signal: Arc<StopSignal>,
}

impl Future for StopFuture {
    type Output = ();

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<()> {
        let mut state = lock_state(&self.signal);
        if state.stopped {
            Poll::Ready(())
        } else {
            state.waker = Some(context.waker().clone());
            Poll::Pending
        }
    }
}

struct WaitEither<A, B> {
    left: Pin<Box<A>>,
    right: Pin<Box<B>>,
}

impl<A: Future, B: Future> Future for WaitEither<A, B> {
    type Output = ();

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<()> {
        let this = self.get_mut();
        if this.left.as_mut().poll(context).is_ready() {
            return Poll::Ready(());
        }
        if this.right.as_mut().poll(context).is_ready() {
            return Poll::Ready(());
        }
        Poll::Pending
    }
}

struct ThreadWake(Thread);

impl Wake for ThreadWake {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

fn wait_for<F: Future>(future: F) -> F::Output {
    let waker = Waker::from(Arc::new(ThreadWake(thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = std::pin::pin!(future);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => thread::park(),
        }
    }
}
