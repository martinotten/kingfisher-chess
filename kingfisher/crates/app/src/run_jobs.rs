//! Shared cancellation and freshness rules for background jobs.

use std::collections::VecDeque;
use std::fmt;
use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::sync::{Arc, Mutex, MutexGuard};

use futures_util::FutureExt;
use tokio::runtime::Handle;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// A cheap-to-clone signal that asks running work to stop.
#[derive(Clone)]
pub struct Cancel {
    token: CancellationToken,
}

impl Cancel {
    /// Creates a fresh signal that is not cancelled yet.
    pub fn new() -> Self {
        Self {
            token: CancellationToken::new(),
        }
    }

    /// Requests cancellation of this signal and all of its children.
    pub fn cancel(&self) {
        self.token.cancel();
    }

    /// Returns whether cancellation has been requested.
    pub fn is_cancelled(&self) -> bool {
        self.token.is_cancelled()
    }

    /// Resolves once cancellation has been requested.
    pub async fn cancelled(&self) {
        self.token.cancelled().await;
    }

    /// Creates a signal that is cancelled whenever this one is.
    pub fn child(&self) -> Self {
        Self {
            token: self.token.child_token(),
        }
    }
}

impl Default for Cancel {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for Cancel {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Cancel")
            .field("cancelled", &self.is_cancelled())
            .finish()
    }
}

/// How the work of one run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobEnd {
    /// The work returned normally.
    Completed,
    /// The work panicked.
    Failed,
}

/// The receiving side of one run, polled by its owner.
pub struct Updates<T> {
    shared: Arc<Shared<T>>,
    run: u64,
    changed: watch::Receiver<()>,
}

impl<T> Updates<T> {
    /// Waits for the next result, or returns `None` when the run ended,
    /// was cancelled or was superseded by a newer run.
    ///
    /// This does not need a Tokio runtime context.
    pub async fn next(&mut self) -> Option<T> {
        loop {
            if let Some(next) = self.ready_next() {
                return next;
            }
            if self.changed.changed().await.is_err() {
                return None;
            }
        }
    }

    /// Returns how the work ended, unless the run was cancelled or superseded.
    pub fn end(&self) -> Option<JobEnd> {
        let state = self.shared.lock();
        if state.run != self.run {
            return None;
        }
        match state.status {
            Status::Finished(end) => Some(end),
            _ => None,
        }
    }

    fn ready_next(&mut self) -> Option<Option<T>> {
        let mut state = self.shared.lock();
        if state.run != self.run || matches!(state.status, Status::Cancelled | Status::Idle) {
            return Some(None);
        }
        if let Some(pending) = state.queue.pop_front() {
            return Some(Some(pending.value()));
        }
        if matches!(state.status, Status::Finished(_)) {
            Some(None)
        } else {
            None
        }
    }
}

/// The reporting side handed to the work of one run.
pub struct Reporter<T> {
    shared: Arc<Shared<T>>,
    run: u64,
}

impl<T> Reporter<T> {
    /// Queues a result that must be delivered to the owner of the run.
    pub fn report(&self, value: T) {
        self.push(value, ReportKind::Each);
    }

    /// Queues progress where only the newest pending value matters.
    pub fn report_latest(&self, value: T) {
        self.push(value, ReportKind::Latest);
    }

    fn push(&self, value: T, kind: ReportKind) {
        let mut state = self.shared.lock();
        if state.run != self.run || !matches!(state.status, Status::Running) {
            return;
        }
        match kind {
            ReportKind::Each => state.queue.push_back(Pending::Item(value)),
            ReportKind::Latest => {
                replace_latest(&mut state.queue, value);
            }
        }
        if let Some(wake) = &state.wake {
            wake.send_replace(());
        }
    }
}

fn replace_latest<T>(queue: &mut VecDeque<Pending<T>>, value: T) {
    if let Some(index) = queue
        .iter()
        .position(|pending| matches!(pending, Pending::Latest(_)))
    {
        queue.remove(index);
    }
    queue.push_back(Pending::Latest(value));
}

#[derive(Clone, Copy)]
enum ReportKind {
    Each,
    Latest,
}

enum Pending<T> {
    Item(T),
    Latest(T),
}

impl<T> Pending<T> {
    fn value(self) -> T {
        match self {
            Self::Item(value) | Self::Latest(value) => value,
        }
    }
}

/// Owns one background job and cancels it when replaced or dropped.
pub struct JobSlot<T> {
    shared: Arc<Shared<T>>,
}

impl<T> Default for JobSlot<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> JobSlot<T> {
    /// Creates an idle slot.
    pub fn new() -> Self {
        Self {
            shared: Arc::new(Shared {
                state: Mutex::new(State {
                    run: 0,
                    status: Status::Idle,
                    queue: VecDeque::new(),
                    cancel: Cancel::new(),
                    wake: None,
                }),
            }),
        }
    }

    /// Cancels the active run and discards its pending results.
    pub fn cancel(&mut self) {
        self.invalidate();
    }

    /// Returns whether a run is currently executing.
    pub fn is_running(&self) -> bool {
        matches!(self.shared.lock().status, Status::Running)
    }

    fn invalidate(&self) {
        let mut state = self.shared.lock();
        let cancel = state.cancel.clone();
        let was_active = !matches!(state.status, Status::Idle | Status::Cancelled);
        state.status = Status::Cancelled;
        state.queue.clear();
        state.wake = None;
        drop(state);
        if was_active {
            cancel.cancel();
        }
    }

    fn prepare_run(&self) -> (u64, Cancel, Reporter<T>, Updates<T>) {
        let mut state = self.shared.lock();
        let previous_cancel = state.cancel.clone();
        state.run += 1;
        let run = state.run;
        state.status = Status::Running;
        state.queue.clear();
        let cancel = Cancel::new();
        state.cancel = cancel.clone();
        let (wake, changed) = watch::channel(());
        state.wake = Some(wake);
        drop(state);
        previous_cancel.cancel();
        let reporter = Reporter {
            shared: Arc::clone(&self.shared),
            run,
        };
        let updates = Updates {
            shared: Arc::clone(&self.shared),
            run,
            changed,
        };
        (run, cancel, reporter, updates)
    }
}

impl<T> Drop for JobSlot<T> {
    fn drop(&mut self) {
        self.invalidate();
    }
}

impl<T: Send + 'static> JobSlot<T> {
    /// Starts async work, cancelling the previous run.
    pub fn start<F, Fut>(&mut self, runtime: &Handle, work: F) -> Updates<T>
    where
        F: FnOnce(Cancel, Reporter<T>) -> Fut + Send + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        let (run, cancel, reporter, updates) = self.prepare_run();
        let shared = Arc::clone(&self.shared);
        runtime.spawn(async move {
            let guarded = AssertUnwindSafe(async move {
                work(cancel, reporter).await;
            });
            let end = match guarded.catch_unwind().await {
                Ok(()) => JobEnd::Completed,
                Err(_) => JobEnd::Failed,
            };
            shared.finish(run, end);
        });
        updates
    }

    /// Starts blocking work on the blocking pool, cancelling the previous run.
    pub fn start_blocking<F>(&mut self, runtime: &Handle, work: F) -> Updates<T>
    where
        F: FnOnce(Cancel, Reporter<T>) + Send + 'static,
    {
        let (run, cancel, reporter, updates) = self.prepare_run();
        let shared = Arc::clone(&self.shared);
        runtime.spawn_blocking(move || {
            let end = match std::panic::catch_unwind(AssertUnwindSafe(|| work(cancel, reporter))) {
                Ok(()) => JobEnd::Completed,
                Err(_) => JobEnd::Failed,
            };
            shared.finish(run, end);
        });
        updates
    }
}

struct Shared<T> {
    state: Mutex<State<T>>,
}

impl<T> Shared<T> {
    fn lock(&self) -> MutexGuard<'_, State<T>> {
        match self.state.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    fn finish(&self, run: u64, end: JobEnd) {
        let mut state = self.lock();
        if state.run != run || !matches!(state.status, Status::Running) {
            return;
        }
        state.status = Status::Finished(end);
        if let Some(wake) = &state.wake {
            wake.send_replace(());
        }
    }
}

struct State<T> {
    run: u64,
    status: Status,
    queue: VecDeque<Pending<T>>,
    cancel: Cancel,
    wake: Option<watch::Sender<()>>,
}

enum Status {
    Idle,
    Running,
    Finished(JobEnd),
    Cancelled,
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::disallowed_methods,
        clippy::disallowed_types,
        reason = "tests create a Tokio runtime to drive jobs; production runtimes belong to desktop"
    )]

    use std::collections::VecDeque;
    use std::sync::mpsc;
    use std::task::{Context, Poll, Wake, Waker};
    use std::thread::{self, Thread};
    use std::time::Duration;

    use futures_util::FutureExt;
    use tokio::sync::{mpsc as tokio_mpsc, oneshot};

    use super::*;

    struct ThreadWaker(Thread);

    impl Wake for ThreadWaker {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }

    fn thread_waker() -> Waker {
        Waker::from(Arc::new(ThreadWaker(thread::current())))
    }

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut future = Box::pin(future);
        let waker = thread_waker();
        let mut context = Context::from_waker(&waker);
        for _ in 0..200 {
            match future.as_mut().poll(&mut context) {
                Poll::Ready(value) => return value,
                Poll::Pending => thread::park_timeout(Duration::from_millis(5)),
            }
        }
        panic!("future did not finish");
    }

    async fn wait<F: Future>(future: F) -> F::Output {
        tokio::time::timeout(Duration::from_secs(1), future)
            .await
            .expect("test future timed out")
    }

    fn receive<T>(receiver: &mpsc::Receiver<T>) -> T {
        receiver
            .recv_timeout(Duration::from_secs(2))
            .expect("message timed out")
    }

    async fn mixed_reports(reporter: Reporter<u32>) {
        reporter.report(1);
        reporter.report_latest(2);
        reporter.report(3);
        reporter.report_latest(4);
    }

    async fn report_latest_range(reporter: Reporter<u32>) {
        for value in 0..1000_u32 {
            reporter.report_latest(value);
        }
    }

    async fn report_range(reporter: Reporter<u32>) {
        for value in 0..1000_u32 {
            reporter.report(value);
        }
    }

    struct WaitJob {
        seen: Arc<Mutex<Option<Cancel>>>,
        ready: tokio_mpsc::UnboundedSender<()>,
        value: u32,
    }

    async fn report_and_wait(cancel: Cancel, reporter: Reporter<u32>, job: WaitJob) {
        reporter.report(job.value);
        *job.seen.lock().unwrap() = Some(cancel.clone());
        job.ready.send(()).unwrap();
        wait(cancel.cancelled()).await;
    }

    async fn two_reports_and_wait(
        cancel: Cancel,
        reporter: Reporter<u32>,
        ready: tokio_mpsc::UnboundedSender<()>,
    ) {
        reporter.report(1);
        reporter.report(2);
        ready.send(()).unwrap();
        wait(cancel.cancelled()).await;
    }

    async fn send_reporter(
        reporter: Reporter<u32>,
        tx: tokio_mpsc::UnboundedSender<Reporter<u32>>,
    ) {
        tx.send(reporter).unwrap();
    }

    #[tokio::test]
    async fn results_arrive_in_order_and_normal_end_is_completed() {
        let runtime = Handle::current();
        let mut slot = JobSlot::<u32>::new();
        let mut updates = slot.start(&runtime, |_, reporter| mixed_reports(reporter));
        let mut values = Vec::new();
        while let Some(value) = wait(updates.next()).await {
            values.push(value);
        }
        assert_eq!(values, vec![1, 3, 4]);
        assert_eq!(updates.end(), Some(JobEnd::Completed));
        assert!(!slot.is_running());
    }

    #[tokio::test]
    async fn report_latest_keeps_only_the_newest_pending_value() {
        let runtime = Handle::current();
        let mut slot = JobSlot::<u32>::new();
        let mut updates = slot.start(&runtime, |_, reporter| report_latest_range(reporter));
        assert_eq!(wait(updates.next()).await, Some(999));
        assert_eq!(wait(updates.next()).await, None);
        assert_eq!(updates.end(), Some(JobEnd::Completed));
    }

    #[tokio::test]
    async fn report_keeps_every_value_in_order() {
        let runtime = Handle::current();
        let mut slot = JobSlot::<u32>::new();
        let mut updates = slot.start(&runtime, |_, reporter| report_range(reporter));
        let mut values = Vec::new();
        while let Some(value) = wait(updates.next()).await {
            values.push(value);
        }
        assert_eq!(values, (0..1000_u32).collect::<Vec<_>>());
        assert_eq!(updates.end(), Some(JobEnd::Completed));
    }

    #[tokio::test]
    async fn starting_a_new_run_cancels_the_old_one_and_drops_queued_results() {
        let runtime = Handle::current();
        let mut slot = JobSlot::<u32>::new();
        let (ready_tx, mut ready_rx) = tokio_mpsc::unbounded_channel();
        let seen = Arc::new(Mutex::new(None));
        let job = WaitJob {
            seen: Arc::clone(&seen),
            ready: ready_tx,
            value: 10,
        };
        let mut first = slot.start(&runtime, move |cancel, reporter| {
            report_and_wait(cancel, reporter, job)
        });
        wait(ready_rx.recv()).await.unwrap();
        let old_cancel = seen.lock().unwrap().clone().unwrap();
        assert!(slot.is_running());
        let mut second = slot.start(&runtime, |_, reporter| async move {
            reporter.report(20);
        });
        assert!(old_cancel.is_cancelled());
        assert_eq!(first.next().now_or_never(), Some(None));
        assert_eq!(first.end(), None);
        assert_eq!(wait(second.next()).await, Some(20));
        assert_eq!(wait(second.next()).await, None);
        assert_eq!(second.end(), Some(JobEnd::Completed));
    }

    #[tokio::test]
    async fn cancelling_the_slot_discards_queued_results_and_reports_no_end() {
        let runtime = Handle::current();
        let mut slot = JobSlot::<u32>::new();
        let (ready_tx, mut ready_rx) = tokio_mpsc::unbounded_channel();
        let mut updates = slot.start(&runtime, move |cancel, reporter| {
            two_reports_and_wait(cancel, reporter, ready_tx)
        });
        wait(ready_rx.recv()).await.unwrap();
        slot.cancel();
        assert!(!slot.is_running());
        assert_eq!(updates.next().now_or_never(), Some(None));
        assert_eq!(wait(updates.next()).await, None);
        assert_eq!(updates.end(), None);
        slot.cancel();
        slot.cancel();
    }

    #[tokio::test]
    async fn dropping_the_slot_cancels_the_run_and_discards_queued_results() {
        let runtime = Handle::current();
        let mut slot = JobSlot::<u32>::new();
        let (ready_tx, mut ready_rx) = tokio_mpsc::unbounded_channel();
        let seen = Arc::new(Mutex::new(None));
        let job = WaitJob {
            seen: Arc::clone(&seen),
            ready: ready_tx,
            value: 5,
        };
        let mut updates = slot.start(&runtime, move |cancel, reporter| {
            report_and_wait(cancel, reporter, job)
        });
        wait(ready_rx.recv()).await.unwrap();
        let cancel = seen.lock().unwrap().clone().unwrap();
        drop(slot);
        assert!(cancel.is_cancelled());
        assert_eq!(updates.next().now_or_never(), Some(None));
        assert_eq!(updates.end(), None);
    }

    #[tokio::test]
    async fn superseded_updates_never_see_a_new_runs_queued_result() {
        let runtime = Handle::current();
        let mut slot = JobSlot::<u32>::new();
        let mut old = slot.start(&runtime, |_, _| async {});
        let (ready_tx, mut ready_rx) = tokio_mpsc::unbounded_channel();
        let mut new = slot.start(&runtime, move |_, reporter| async move {
            reporter.report(20);
            ready_tx.send(()).unwrap();
        });
        wait(ready_rx.recv()).await.unwrap();
        assert_eq!(old.next().now_or_never(), Some(None));
        assert_eq!(wait(new.next()).await, Some(20));
        assert_eq!(wait(new.next()).await, None);
    }

    #[tokio::test]
    async fn a_panicking_async_run_ends_as_failed() {
        let runtime = Handle::current();
        let mut slot = JobSlot::<u32>::new();
        let mut updates = slot.start(&runtime, |_, _| async { panic!("boom") });
        assert_eq!(wait(updates.next()).await, None);
        assert_eq!(updates.end(), Some(JobEnd::Failed));
        assert!(!slot.is_running());
    }

    #[tokio::test]
    async fn a_panicking_blocking_run_ends_as_failed() {
        let runtime = Handle::current();
        let mut slot = JobSlot::<u32>::new();
        let mut updates = slot.start_blocking(&runtime, |_, _| panic!("boom in blocking work"));
        assert_eq!(wait(updates.next()).await, None);
        assert_eq!(updates.end(), Some(JobEnd::Failed));
    }

    #[tokio::test]
    async fn reporting_after_completion_is_dropped() {
        let runtime = Handle::current();
        let mut slot = JobSlot::<u32>::new();
        let (reporters_tx, mut reporters_rx) = tokio_mpsc::unbounded_channel();
        let mut updates = slot.start(&runtime, move |_, reporter| {
            send_reporter(reporter, reporters_tx)
        });
        let reporter = wait(reporters_rx.recv()).await.unwrap();
        assert_eq!(wait(updates.next()).await, None);
        assert_eq!(updates.end(), Some(JobEnd::Completed));
        reporter.report(1);
        reporter.report_latest(2);
        assert_eq!(updates.next().now_or_never(), Some(None));
    }

    #[tokio::test]
    async fn updates_next_does_not_need_a_tokio_context() {
        let runtime = Handle::current();
        let (go_tx, go_rx) = mpsc::channel();
        let mut slot = JobSlot::<u32>::new();
        let updates = slot.start_blocking(&runtime, move |_, reporter| {
            go_rx.recv().unwrap();
            reporter.report(7_u32);
        });
        let result = thread::spawn(move || {
            let mut updates = updates;
            let waker = thread_waker();
            let mut context = Context::from_waker(&waker);
            let mut future = Box::pin(updates.next());
            assert!(future.as_mut().poll(&mut context).is_pending());
            go_tx.send(()).unwrap();
            let first = block_on(future);
            let second = block_on(updates.next());
            (first, second, updates.end())
        })
        .join()
        .unwrap();
        assert_eq!(result, (Some(7), None, Some(JobEnd::Completed)));
    }

    #[tokio::test]
    async fn blocking_work_runs_on_the_pool_and_observes_cancellation() {
        let runtime = Handle::current();
        let caller = thread::current().id();
        let mut slot = JobSlot::<u32>::new();
        let (started_tx, started_rx) = mpsc::channel();
        let (result_tx, result_rx) = mpsc::channel();
        let mut updates = slot.start_blocking(&runtime, move |cancel, _| {
            let same_thread = thread::current().id() == caller;
            started_tx.send(()).unwrap();
            block_on(cancel.cancelled());
            let observed = cancel.is_cancelled();
            result_tx.send((same_thread, observed)).unwrap();
        });
        receive(&started_rx);
        assert!(slot.is_running());
        slot.cancel();
        let (same_thread, observed) = receive(&result_rx);
        assert!(!same_thread);
        assert!(observed);
        assert_eq!(wait(updates.next()).await, None);
        assert_eq!(updates.end(), None);
    }

    #[tokio::test]
    async fn blocking_work_can_report_and_complete() {
        let runtime = Handle::current();
        let mut slot = JobSlot::<u32>::new();
        let mut updates = slot.start_blocking(&runtime, |_, reporter| {
            reporter.report(3_u32);
        });
        assert_eq!(wait(updates.next()).await, Some(3));
        assert_eq!(wait(updates.next()).await, None);
        assert_eq!(updates.end(), Some(JobEnd::Completed));
    }

    async fn notify_after_cancel(cancel_signal: Cancel, tx: oneshot::Sender<()>) {
        wait(cancel_signal.cancelled()).await;
        tx.send(()).unwrap();
    }

    #[tokio::test]
    async fn cancel_signals_parent_child_and_waiters() {
        let cancel = Cancel::new();
        let child = cancel.child();
        assert!(!cancel.is_cancelled());
        assert!(!child.is_cancelled());
        assert!(format!("{cancel:?}").contains("false"));
        child.cancel();
        assert!(child.is_cancelled());
        assert!(!cancel.is_cancelled());
        let sibling = cancel.child();
        let waiting = sibling.clone();
        let (tx, rx) = oneshot::channel();
        let task = tokio::spawn(notify_after_cancel(waiting, tx));
        tokio::task::yield_now().await;
        assert!(!sibling.is_cancelled());
        cancel.cancel();
        assert!(cancel.is_cancelled());
        assert!(sibling.is_cancelled());
        assert!(format!("{cancel:?}").contains("true"));
        wait(rx).await.unwrap();
        wait(task).await.unwrap();
        wait(cancel.cancelled()).await;
    }

    #[tokio::test]
    async fn cancelling_an_idle_or_default_slot_is_harmless() {
        let mut slot = JobSlot::<u32>::default();
        assert!(!slot.is_running());
        slot.cancel();
        assert!(!slot.is_running());
        let mut other = JobSlot::<u32>::new();
        other.cancel();
        assert!(!other.is_running());
        let default = Cancel::default();
        assert!(!default.is_cancelled());
    }

    async fn wait_forever_and_ignore(
        reporter: Reporter<u32>,
        ready: tokio_mpsc::UnboundedSender<()>,
    ) {
        drop(reporter);
        ready.send(()).unwrap();
        std::future::pending::<()>().await;
    }

    #[tokio::test]
    async fn cancelling_wakes_a_waiting_next_with_none() {
        let runtime = Handle::current();
        let mut slot = JobSlot::<u32>::new();
        let (ready_tx, mut ready_rx) = tokio_mpsc::unbounded_channel();
        let mut updates = slot.start(&runtime, move |_, reporter| {
            wait_forever_and_ignore(reporter, ready_tx)
        });
        wait(ready_rx.recv()).await.unwrap();
        let mut next = Box::pin(updates.next());
        assert!(next.as_mut().now_or_never().is_none());
        slot.cancel();
        assert_eq!(wait(next).await, None);
        assert_eq!(updates.end(), None);
    }

    #[tokio::test]
    async fn a_poisoned_shared_lock_recovers() {
        let runtime = Handle::current();
        let mut slot = JobSlot::<u32>::new();
        let poisoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = slot.shared.state.lock().unwrap();
            panic!("poison");
        }));
        assert!(poisoned.is_err());
        let mut updates = slot.start(&runtime, |_, reporter| async move {
            reporter.report(1);
        });
        assert_eq!(wait(updates.next()).await, Some(1));
        assert_eq!(wait(updates.next()).await, None);
    }

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            self.0 >> 33
        }

        fn pick(&mut self, bound: usize) -> usize {
            if bound == 0 {
                return 0;
            }
            (self.next() as usize) % bound
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum ModelStatus {
        Running,
        Finished,
        Cancelled,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum ModelPending {
        Item(u32),
        Latest(u32),
    }

    impl ModelPending {
        fn value(self) -> u32 {
            match self {
                Self::Item(value) | Self::Latest(value) => value,
            }
        }
    }

    async fn controlled_job(
        cancel: Cancel,
        reporter: Reporter<u32>,
        tx: tokio_mpsc::UnboundedSender<(Cancel, Reporter<u32>)>,
        finish_rx: oneshot::Receiver<()>,
    ) {
        tx.send((cancel.clone(), reporter)).unwrap();
        tokio::select! {
            _ = finish_rx => {}
            _ = cancel.cancelled() => {}
        }
    }

    struct Model {
        slot: JobSlot<u32>,
        runtime: Handle,
        reporters: Vec<Reporter<u32>>,
        cancels: Vec<Cancel>,
        finishes: Vec<Option<oneshot::Sender<()>>>,
        updates: Option<Updates<u32>>,
        expected: VecDeque<ModelPending>,
        active: usize,
        status: ModelStatus,
        next_value: u32,
    }

    impl Model {
        fn new(runtime: Handle) -> Self {
            Self {
                slot: JobSlot::new(),
                runtime,
                reporters: Vec::new(),
                cancels: Vec::new(),
                finishes: Vec::new(),
                updates: None,
                expected: VecDeque::new(),
                active: 0,
                status: ModelStatus::Cancelled,
                next_value: 0,
            }
        }

        async fn start(&mut self) {
            let old_updates = self.updates.take();
            let (tx, mut rx) = tokio_mpsc::unbounded_channel();
            let (finish_tx, finish_rx) = oneshot::channel();
            let updates = self.slot.start(&self.runtime, move |cancel, reporter| {
                controlled_job(cancel, reporter, tx, finish_rx)
            });
            if let Some(mut old) = old_updates {
                assert_eq!(old.next().now_or_never(), Some(None));
                assert_eq!(old.end(), None);
            }
            if !self.cancels.is_empty() {
                assert!(self.cancels[self.active].is_cancelled());
            }
            let (cancel, reporter) = wait(rx.recv()).await.unwrap();
            self.reporters.push(reporter);
            self.cancels.push(cancel);
            self.finishes.push(Some(finish_tx));
            self.updates = Some(updates);
            self.active = self.reporters.len() - 1;
            self.expected.clear();
            self.status = ModelStatus::Running;
        }

        fn report(&mut self, index: usize, latest: bool) {
            let value = self.next_value;
            self.next_value += 1;
            let reporter = &self.reporters[index];
            if latest {
                reporter.report_latest(value);
            } else {
                reporter.report(value);
            }
            self.record_expected(index, latest, value);
        }

        fn record_expected(&mut self, index: usize, latest: bool, value: u32) {
            if index != self.active || self.status != ModelStatus::Running {
                return;
            }
            if latest {
                model_replace_latest(&mut self.expected, value);
            } else {
                self.expected.push_back(ModelPending::Item(value));
            }
        }

        fn poll(&mut self) {
            let Some(updates) = self.updates.as_mut() else {
                return;
            };
            match updates.next().now_or_never() {
                None => {
                    assert!(self.expected.is_empty());
                    assert_ne!(self.status, ModelStatus::Cancelled);
                }
                Some(Some(value)) => {
                    let expected = self.expected.pop_front().expect("expected a value");
                    assert_eq!(value, expected.value());
                }
                Some(None) => {
                    assert!(self.expected.is_empty());
                    assert_eq!(self.status, ModelStatus::Finished);
                }
            }
        }

        async fn finish(&mut self, index: usize) {
            if let Some(sender) = self.finishes[index].take() {
                sender.send(()).unwrap_or(());
            }
            if index != self.active || self.status != ModelStatus::Running {
                return;
            }
            wait(self.wait_for_end()).await;
            self.status = ModelStatus::Finished;
        }

        async fn wait_for_end(&self) {
            let updates = self.updates.as_ref().expect("active run has updates");
            while updates.end().is_none() {
                tokio::task::yield_now().await;
            }
        }

        fn cancel(&mut self) {
            self.slot.cancel();
            self.expected.clear();
            self.status = ModelStatus::Cancelled;
            if let Some(mut updates) = self.updates.take() {
                assert_eq!(updates.next().now_or_never(), Some(None));
                assert_eq!(updates.end(), None);
            }
            assert!(!self.slot.is_running());
        }

        async fn step(&mut self, rng: &mut Rng) {
            match rng.pick(7) {
                0 => self.start().await,
                1 | 2 if !self.reporters.is_empty() => {
                    let index = rng.pick(self.reporters.len());
                    self.report(index, rng.pick(2) == 1);
                }
                3 | 6 => self.poll(),
                4 if !self.reporters.is_empty() => {
                    let index = rng.pick(self.reporters.len());
                    self.finish(index).await;
                }
                5 => self.cancel(),
                _ => {}
            }
        }

        async fn finish_and_drain(&mut self) {
            if self.status == ModelStatus::Running {
                let index = self.active;
                self.finish(index).await;
            }
            let Some(mut updates) = self.updates.take() else {
                return;
            };
            while let Some(value) = wait(updates.next()).await {
                let expected = self.expected.pop_front().expect("expected a value");
                assert_eq!(value, expected.value());
            }
            assert!(self.expected.is_empty());
            let expected_end = match self.status {
                ModelStatus::Finished => Some(JobEnd::Completed),
                _ => None,
            };
            assert_eq!(updates.end(), expected_end);
        }
    }

    fn model_replace_latest(queue: &mut VecDeque<ModelPending>, value: u32) {
        if let Some(index) = queue
            .iter()
            .position(|pending| matches!(pending, ModelPending::Latest(_)))
        {
            queue.remove(index);
        }
        queue.push_back(ModelPending::Latest(value));
    }

    async fn run_random_seed(runtime: Handle, seed: u64) {
        let mut model = Model::new(runtime);
        wait(model.start()).await;
        let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        for _ in 0..40 {
            wait(model.step(&mut rng)).await;
        }
        wait(model.finish_and_drain()).await;
    }

    #[tokio::test]
    async fn random_interleavings_never_yield_outdated_or_dropped_results() {
        let runtime = Handle::current();
        let mut zero = Rng(1);
        assert_eq!(zero.pick(0), 0);
        for seed in 1..=64_u64 {
            wait(run_random_seed(runtime.clone(), seed)).await;
        }
    }
}
