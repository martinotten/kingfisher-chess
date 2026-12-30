//! Runs blocking jobs on the desktop Tokio runtime.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use kingfisher_app::run_jobs::JobSlot;
use kingfisher_ui::open_window::SpawnJobs;
use tokio::runtime::Handle;

/// A job runner that keeps every slot alive until the application exits.
pub struct BlockingJobs {
    runtime: Handle,
    slots: Arc<Mutex<HashMap<u64, JobSlot<()>>>>,
}

impl BlockingJobs {
    /// Creates a runner on the desktop runtime.
    pub fn new(runtime: Handle) -> Self {
        Self {
            runtime,
            slots: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<u64, JobSlot<()>>> {
        match self.slots.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

impl SpawnJobs for BlockingJobs {
    fn spawn_blocking(&self, key: u64, work: Box<dyn FnOnce() + Send + 'static>) {
        let mut slot = JobSlot::new();
        let _updates = slot.start_blocking(&self.runtime, move |_cancel, _report| work());
        self.lock().insert(key, slot);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::start_runtime::{start_runtime, stop_runtime};
    use std::sync::mpsc;

    #[test]
    fn blocking_work_runs_on_the_runtime_and_delivers_results() {
        let runtime = start_runtime().expect("runtime");
        let jobs = BlockingJobs::new(runtime.handle().clone());
        let (sender, receiver) = mpsc::channel();
        jobs.spawn_blocking(
            1,
            Box::new(move || {
                drop(sender.send(std::thread::current().name().map(str::to_owned)));
            }),
        );
        let name = receiver
            .recv_timeout(std::time::Duration::from_secs(2))
            .expect("job result");
        assert_eq!(name.as_deref(), Some("kingfisher-worker"));
        stop_runtime(runtime);
    }
}
