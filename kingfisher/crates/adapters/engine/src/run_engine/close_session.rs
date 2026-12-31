//! Exposes the session through the app port and shuts it down.

use futures_util::future::BoxFuture;
use kingfisher_app::run_engine::{
    EngineDescription, EngineError, EngineLog, EngineSession, LineSink, OptionValue, SearchEnd,
    SearchRequest,
};
use kingfisher_app::run_jobs::Cancel;
use tokio::time::timeout;

use super::run_session::{UciEngineSession, finish_stderr_task};

impl EngineSession for UciEngineSession {
    fn description(&self) -> &EngineDescription {
        self.description()
    }

    fn configure<'a>(
        &'a mut self,
        options: &'a [OptionValue],
    ) -> BoxFuture<'a, Result<(), EngineError>> {
        Box::pin(async move { self.configure_options(options).await })
    }

    fn search<'a>(
        &'a mut self,
        request: SearchRequest,
        cancel: Cancel,
        on_line: LineSink,
    ) -> BoxFuture<'a, Result<SearchEnd, EngineError>> {
        Box::pin(async move { self.run_search(request, cancel, on_line).await })
    }

    fn log(&self) -> EngineLog {
        self.log_handle()
    }

    fn close(self: Box<Self>) -> BoxFuture<'static, ()> {
        Box::pin(async move {
            let mut session = *self;
            session.shutdown().await;
        })
    }
}

impl UciEngineSession {
    async fn shutdown(&mut self) {
        if self.control.is_alive() {
            let _quit = self.write_line("quit").await;
        }
        self.stdin.take();
        let Some(mut child) = self.control.take() else {
            self.terminate().await;
            return;
        };
        let close = self.timeouts.close;
        if timeout(close, child.wait()).await.is_err() {
            drop(child.start_kill());
            drop(timeout(close, child.wait()).await);
        } else {
            // The leader may have exited while helpers still run in its group.
            drop(child.start_kill());
        }
        finish_stderr_task(self.stderr_task.take(), self.timeouts.close).await;
    }
}

impl Drop for UciEngineSession {
    fn drop(&mut self) {
        self.stdin.take();
        self.control.kill_and_reap_background();
        if let Some(task) = self.stderr_task.take() {
            task.abort();
        }
    }
}
