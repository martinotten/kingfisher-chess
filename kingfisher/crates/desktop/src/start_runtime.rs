//! Starts the one Tokio runtime owned by the desktop process.

use std::io;
use std::time::Duration;

use tokio::runtime::{Builder, Runtime};

/// Builds the multi-threaded job runtime.
///
/// # Errors
///
/// Returns an IO error when the runtime cannot be built.
pub fn start_runtime() -> Result<Runtime, io::Error> {
    Builder::new_multi_thread()
        .enable_all()
        .thread_name("kingfisher-worker")
        .build()
        .map_err(build_failure)
}

fn build_failure(error: io::Error) -> io::Error {
    let message = error.to_string();
    drop(error);
    io::Error::other(message)
}

/// Stops the runtime with a bounded wait for running jobs.
pub fn stop_runtime(runtime: Runtime) {
    runtime.shutdown_timeout(Duration::from_secs(2));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_build_failures_keep_their_message() {
        let mapped = build_failure(io::Error::other("builder broke"));
        assert_eq!(mapped.to_string(), "builder broke");
    }

    #[test]
    fn runtime_starts_and_stops() {
        let runtime = start_runtime().expect("runtime starts");
        let value = runtime.block_on(async { 42 });
        assert_eq!(value, 42);
        stop_runtime(runtime);
    }
}
