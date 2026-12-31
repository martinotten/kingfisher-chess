//! Asking one source about the position on the board: only the newest answer counts, and the old one
//! stays visible, marked as stale, until the new one arrives.

/// The state of asking about one position after the other.
#[derive(Clone, Debug, PartialEq)]
pub struct PositionQuery<R, A, E> {
    request: Option<R>,
    answer: Option<A>,
    previous: Option<A>,
    error: Option<E>,
    running: bool,
    stale: bool,
    generation: u64,
}

impl<R, A, E> Default for PositionQuery<R, A, E> {
    fn default() -> Self {
        Self {
            request: None,
            answer: None,
            previous: None,
            error: None,
            running: false,
            stale: false,
            generation: 0,
        }
    }
}

impl<R, A, E> PositionQuery<R, A, E> {
    /// Creates a state that has not asked yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// What was asked last.
    pub fn request(&self) -> Option<&R> {
        self.request.as_ref()
    }

    /// The answer when it belongs to the shown position.
    pub fn answer(&self) -> Option<&A> {
        self.answer.as_ref()
    }

    /// The answer to draw: the current one, or the old one while it is stale.
    pub fn visible_answer(&self) -> Option<&A> {
        if self.stale {
            self.previous.as_ref()
        } else {
            self.answer.as_ref()
        }
    }

    /// Whether the visible answer belongs to an earlier position.
    pub fn is_stale(&self) -> bool {
        self.stale
    }

    /// Whether an answer is awaited.
    pub fn is_running(&self) -> bool {
        self.running
    }

    /// Why the last question was not answered.
    pub fn error(&self) -> Option<&E> {
        self.error.as_ref()
    }

    /// Asks something new and returns the number that its answer must carry.
    pub fn begin(&mut self, request: R) -> u64 {
        self.generation = self.generation.wrapping_add(1);
        if let Some(answer) = self.answer.take() {
            self.previous = Some(answer);
        }
        self.request = Some(request);
        self.error = None;
        self.running = true;
        self.stale = true;
        self.generation
    }

    /// Takes in a result and returns whether it answers the newest question.
    pub fn finish(&mut self, generation: u64, result: Result<A, E>) -> bool {
        if generation != self.generation || !self.running {
            return false;
        }
        self.running = false;
        match result {
            Ok(answer) => {
                self.answer = Some(answer);
                self.previous = None;
                self.stale = false;
            }
            Err(error) => self.error = Some(error),
        }
        true
    }

    /// Stops waiting; an answer that still arrives is ignored.
    pub fn stop(&mut self) {
        self.running = false;
    }

    /// Clears the last error without changing the shown position.
    pub fn dismiss_error(&mut self) {
        self.error = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Query = PositionQuery<&'static str, u32, &'static str>;

    #[test]
    fn a_new_question_keeps_the_old_answer_stale_until_it_is_answered() {
        let mut query = Query::new();
        assert_eq!(query, Query::default());
        assert_eq!((query.request(), query.visible_answer()), (None, None));
        let first = query.begin("start");
        assert!(query.is_running() && query.is_stale());
        assert!(query.finish(first, Ok(1)));
        assert_eq!(
            (query.answer(), query.visible_answer()),
            (Some(&1), Some(&1))
        );
        assert!(!query.is_running() && !query.is_stale());

        query.begin("after e4");
        assert_eq!(query.request(), Some(&"after e4"));
        assert_eq!((query.answer(), query.visible_answer()), (None, Some(&1)));
        assert!(query.is_stale());
    }

    #[test]
    fn only_the_newest_question_can_be_answered_and_only_once() {
        let mut query = Query::new();
        let first = query.begin("start");
        let second = query.begin("after e4");
        assert_ne!(first, second);
        assert!(!query.finish(first, Ok(7)), "too late");
        assert!(query.finish(second, Ok(2)));
        assert_eq!(query.visible_answer(), Some(&2));
        assert!(!query.finish(second, Ok(3)), "answered already");
        assert_eq!(query.visible_answer(), Some(&2));
    }

    #[test]
    fn a_failure_keeps_the_old_answer_and_a_new_question_clears_it() {
        let mut query = Query::new();
        let first = query.begin("start");
        query.finish(first, Ok(1));
        let second = query.begin("after e4");
        assert!(query.finish(second, Err("offline")));
        assert_eq!(query.error(), Some(&"offline"));
        assert_eq!((query.answer(), query.visible_answer()), (None, Some(&1)));
        assert!(query.is_stale() && !query.is_running());
        query.dismiss_error();
        assert_eq!(query.error(), None);
        let third = query.begin("start");
        query.finish(third, Err("offline"));
        query.begin("start");
        assert_eq!(query.error(), None);
    }

    #[test]
    fn a_stopped_question_ignores_its_answer() {
        let mut query = Query::new();
        let first = query.begin("start");
        query.stop();
        assert!(!query.is_running());
        assert!(!query.finish(first, Ok(1)));
        assert_eq!(query.visible_answer(), None);
    }
}
