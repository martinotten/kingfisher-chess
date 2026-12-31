//! One question at a time to a server, about the position on the board.

use std::sync::Arc;
use std::time::Duration;

use gpui::{Context, Task};
use kingfisher_app::query_position::PositionQuery;
use kingfisher_app::run_jobs::Cancel;

use super::Workspace;

/// How long a position must stay on the board before a server is asked about it.
pub(super) const ASK_DELAY: Duration = Duration::from_millis(300);

/// Waits for `answer` after `pause` and hands it to the workspace.
pub(super) fn wait_for<T: 'static>(
    pause: Duration,
    answer: impl Future<Output = T> + 'static,
    take: impl FnOnce(&mut Workspace, T, &mut Context<Workspace>) + 'static,
    cx: &mut Context<Workspace>,
) -> Task<()> {
    let pause = cx.background_executor().timer(pause);
    cx.spawn(async move |workspace, cx| {
        pause.await;
        let answer = answer.await;
        drop(workspace.update(cx, |workspace, cx| take(workspace, answer, cx)));
    })
}

/// What is known and what is still asked.
pub(super) struct Question<R, A, E> {
    state: Arc<PositionQuery<R, A, E>>,
    cancel: Cancel,
    asking: Task<()>,
}

impl<R: Clone + PartialEq, A: Clone, E: Clone> Question<R, A, E> {
    pub(super) fn new() -> Self {
        Self {
            state: Arc::new(PositionQuery::new()),
            cancel: Cancel::new(),
            asking: Task::ready(()),
        }
    }

    pub(super) fn state(&self) -> Arc<PositionQuery<R, A, E>> {
        Arc::clone(&self.state)
    }

    /// Whether `request` was neither answered nor refused, and nobody waits for it.
    pub(super) fn is_open(&self, request: &R) -> bool {
        let state = &self.state;
        let settled = state.is_running() || state.answer().is_some() || state.error().is_some();
        state.request() != Some(request) || !settled
    }

    /// Replaces the last question by `request`.
    pub(super) fn begin(&mut self, request: R) -> (u64, Cancel) {
        self.stop();
        self.cancel = Cancel::new();
        let number = Arc::make_mut(&mut self.state).begin(request);
        (number, self.cancel.clone())
    }

    /// Keeps the task that waits for the answer; it ends with the question.
    pub(super) fn wait_with(&mut self, asking: Task<()>) {
        self.asking = asking;
    }

    pub(super) fn finish(&mut self, number: u64, result: Result<A, E>) -> bool {
        Arc::make_mut(&mut self.state).finish(number, result)
    }

    /// Stops asking and forgets a failure, so that the same question can be asked again.
    pub(super) fn stop(&mut self) {
        self.cancel.cancel();
        self.asking = Task::ready(());
        let state = Arc::make_mut(&mut self.state);
        state.stop();
        state.dismiss_error();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_question_is_asked_again_only_after_it_was_stopped() {
        let mut question = Question::<&str, u32, &str>::new();
        assert!(question.is_open(&"e4"));
        let (first, cancel) = question.begin("e4");
        assert!(!question.is_open(&"e4") && question.is_open(&"d4"));
        assert!(question.finish(first, Err("offline")));
        assert!(!question.is_open(&"e4"), "no endless attempts");
        question.stop();
        assert!(cancel.is_cancelled());
        assert_eq!(question.state().error(), None);
        assert!(question.is_open(&"e4"));
    }

    #[test]
    fn an_answer_stays_known_when_the_question_is_stopped() {
        let mut question = Question::<&str, u32, &str>::new();
        let (number, cancel) = question.begin("e4");
        assert!(!cancel.is_cancelled());
        assert!(question.finish(number, Ok(1)));
        question.stop();
        assert!(!question.is_open(&"e4"), "the answer is still known");
        assert_eq!(question.state().answer(), Some(&1));
    }

    #[test]
    fn a_new_question_cancels_the_last_one() {
        let mut question = Question::<&str, u32, &str>::new();
        let (first, cancel) = question.begin("e4");
        question.begin("d4");
        assert!(cancel.is_cancelled());
        assert!(!question.finish(first, Ok(1)));
        assert!(question.state().is_running());
    }
}
