//! Asking the operating system for files and folders.

use std::path::{Path, PathBuf};

use futures_util::future::BoxFuture;
use gpui::App;

/// A failure while asking the operating system for a path.
#[derive(Debug, thiserror::Error)]
#[error("{message}")]
pub struct PromptError {
    message: String,
}

impl PromptError {
    /// Creates a prompt failure from the platform message.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

/// One prompt asking where a new file should be saved.
#[derive(Clone, Copy, Debug)]
pub struct NewPathPrompt<'a> {
    /// Dialog title.
    pub title: &'a str,
    /// Starting directory.
    pub directory: &'a Path,
    /// Suggested file name.
    pub suggested_name: Option<&'a str>,
}

/// The two file dialogs behind one injected interface.
pub trait PromptPaths: Send + Sync {
    /// Asks for one or more existing files.
    fn prompt_for_paths(
        &self,
        cx: &App,
        title: &str,
        directory: &Path,
    ) -> BoxFuture<'static, Result<Option<Vec<PathBuf>>, PromptError>>;

    /// Asks where a new file should be saved.
    fn prompt_for_new_path(
        &self,
        cx: &App,
        prompt: NewPathPrompt<'_>,
    ) -> BoxFuture<'static, Result<Option<PathBuf>, PromptError>>;

    /// Asks for one folder, optionally starting at `directory`.
    fn prompt_for_folder(
        &self,
        cx: &App,
        title: &str,
        directory: &Path,
    ) -> BoxFuture<'static, Result<Option<PathBuf>, PromptError>> {
        let _ = (cx, title, directory);
        Box::pin(async { Ok(None) })
    }
}
