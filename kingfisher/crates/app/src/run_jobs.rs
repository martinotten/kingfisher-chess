//! A result counts only for the run that asked for it.

use tokio_util::sync::CancellationToken;

/// A cheap-to-clone cancellation signal shared by a job and its children.
#[derive(Clone, Debug, Default)]
pub struct Cancel(CancellationToken);

impl Cancel {
    /// Creates a fresh cancellation signal that is not yet cancelled.
    pub fn new() -> Self {
        Self(CancellationToken::new())
    }

    /// Cancels this signal and every child token derived from it.
    pub fn cancel(&self) {
        self.0.cancel();
    }

    /// Returns whether this signal has been cancelled.
    pub fn is_cancelled(&self) -> bool {
        self.0.is_cancelled()
    }

    /// Resolves as soon as this signal is cancelled.
    pub async fn cancelled(&self) {
        self.0.cancelled().await;
    }

    /// Creates a child signal that is also cancelled when this signal is.
    pub fn child(&self) -> Self {
        Self(self.0.child_token())
    }
}

#[cfg(test)]
#[allow(
    clippy::disallowed_types,
    clippy::disallowed_methods,
    reason = "cancellation tests need a Tokio runtime; production runtimes stay in desktop"
)]
mod tests {
    use super::Cancel;

    #[test]
    fn a_new_cancel_is_not_cancelled() {
        let cancel = Cancel::new();
        assert!(!cancel.is_cancelled());
    }

    #[test]
    fn cancelling_a_parent_cancels_its_child() {
        let parent = Cancel::new();
        let child = parent.child();
        parent.cancel();
        assert!(parent.is_cancelled());
        assert!(child.is_cancelled());
    }

    #[tokio::test]
    async fn cancelled_waits_until_cancel_is_called() {
        let cancel = Cancel::new();
        tokio::select! {
            biased;
            () = cancel.cancelled() => panic!("cancelled resolved before cancel"),
            () = tokio::task::yield_now() => {}
        }
        cancel.cancel();
        cancel.cancelled().await;
        assert!(cancel.is_cancelled());
    }
}
