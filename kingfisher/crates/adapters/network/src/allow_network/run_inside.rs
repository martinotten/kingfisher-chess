//! Sockets and timers for callers that wait outside of the runtime.

use std::future::poll_fn;
use std::pin::pin;

use tokio::runtime::Handle;

/// Waits for `future` as if on `runtime`; without one the caller must be on a runtime itself.
pub(crate) async fn run_inside<F: Future>(runtime: Option<&Handle>, future: F) -> F::Output {
    let mut future = pin!(future);
    poll_fn(|context| {
        let _inside = runtime.map(Handle::enter);
        future.as_mut().poll(context)
    })
    .await
}

#[cfg(test)]
#[allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "the test is the caller and owns both runtimes; production runtimes belong to desktop"
)]
mod tests {
    use std::time::Duration;

    use tokio::runtime::Builder;

    use super::*;

    #[test]
    fn timers_and_blocking_work_run_for_a_caller_outside_of_the_runtime() {
        let mut builder = Builder::new_multi_thread();
        let runtime = builder.worker_threads(1).enable_all().build();
        let runtime = runtime.expect("runtime");
        // It has no timers of its own.
        let elsewhere = Builder::new_current_thread().build().expect("caller");
        let answer = elsewhere.block_on(run_inside(Some(runtime.handle()), async {
            tokio::time::sleep(Duration::from_millis(1)).await;
            tokio::task::spawn_blocking(|| 7).await.expect("joined")
        }));
        assert_eq!(answer, 7);
    }
}
