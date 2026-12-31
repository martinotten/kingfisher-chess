//! Runs blocking jobs on the desktop Tokio runtime.

use kingfisher_ui::open_window::SpawnJobs;
use tokio::runtime::Handle;

/// Runs each job as one detached task on the desktop runtime.
pub struct BlockingJobs {
    runtime: Handle,
}

impl BlockingJobs {
    /// Creates a runner on the desktop runtime.
    pub fn new(runtime: Handle) -> Self {
        Self { runtime }
    }
}

impl SpawnJobs for BlockingJobs {
    fn spawn_blocking(&self, work: Box<dyn FnOnce() + Send + 'static>) {
        drop(self.runtime.spawn_blocking(work));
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
        jobs.spawn_blocking(Box::new(move || {
            drop(sender.send(std::thread::current().name().map(str::to_owned)));
        }));
        let name = receiver
            .recv_timeout(std::time::Duration::from_secs(2))
            .expect("job result");
        assert_eq!(name.as_deref(), Some("kingfisher-worker"));
        stop_runtime(runtime);
    }

    #[test]
    fn finished_jobs_do_not_accumulate_in_a_runner_map() {
        let runtime = start_runtime().expect("runtime");
        let jobs = BlockingJobs::new(runtime.handle().clone());
        let (sender, receiver) = mpsc::channel();
        for _ in 0..100 {
            let sender = sender.clone();
            jobs.spawn_blocking(Box::new(move || {
                assert!(sender.send(1).is_ok());
            }));
        }
        for _ in 0..100 {
            receiver
                .recv_timeout(std::time::Duration::from_secs(2))
                .expect("job finished");
        }
        assert_eq!(std::mem::size_of_val(&jobs), std::mem::size_of::<Handle>());
        stop_runtime(runtime);
    }
}
