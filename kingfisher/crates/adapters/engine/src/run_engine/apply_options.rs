//! Applies validated engine options through an `isready` barrier.

use kingfisher_app::run_engine::{EngineError, OptionValue};

use super::encode_command::option_commands;
use super::run_session::UciEngineSession;
use super::spawn_engine::Deadline;
use super::wait_ready::wait_ready;

impl UciEngineSession {
    /// Validates all options, sends them and waits for the engine to apply them.
    pub(super) async fn configure_options(
        &mut self,
        options: &[OptionValue],
    ) -> Result<(), EngineError> {
        self.ensure_alive()?;
        let commands = option_commands(&self.description, options)?;
        for command in commands {
            self.write_or_crash(&command).await?;
        }
        self.write_or_crash("isready").await?;
        let deadline = Deadline::after(self.timeouts.handshake);
        match wait_ready(self, None, deadline).await {
            Ok(()) => Ok(()),
            Err(failure) => Err(self.fail_wait(failure).await),
        }
    }
}
