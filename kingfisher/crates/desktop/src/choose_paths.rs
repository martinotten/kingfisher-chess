//! File dialogs through the GPUI platform window.

use std::path::{Path, PathBuf};

use futures_util::future::{BoxFuture, FutureExt};
use gpui::{App, PathPromptOptions};
use kingfisher_ui::open_window::{NewPathPrompt, PromptError, PromptPaths};

/// Maps a platform file-dialog result into the workspace prompt result.
pub fn map_prompt_result<T, E, F>(result: Result<Result<T, E>, F>) -> Result<T, PromptError>
where
    E: std::fmt::Display,
    F: std::fmt::Display,
{
    match result {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => Err(PromptError::new(error.to_string())),
        Err(error) => Err(PromptError::new(error.to_string())),
    }
}

/// GPUI's platform file dialogs.
pub struct GpuiPrompts;

impl PromptPaths for GpuiPrompts {
    fn prompt_for_paths(
        &self,
        cx: &App,
        title: &str,
        _directory: &Path,
    ) -> BoxFuture<'static, Result<Option<Vec<PathBuf>>, PromptError>> {
        let options = PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(title.to_owned().into()),
        };
        let receiver = cx.prompt_for_paths(options);
        Box::pin(receiver.map(map_prompt_result))
    }

    fn prompt_for_new_path(
        &self,
        cx: &App,
        prompt: NewPathPrompt<'_>,
    ) -> BoxFuture<'static, Result<Option<PathBuf>, PromptError>> {
        let receiver = cx.prompt_for_new_path(prompt.directory, prompt.suggested_name);
        Box::pin(receiver.map(map_prompt_result))
    }

    fn prompt_for_folder(
        &self,
        cx: &App,
        title: &str,
        _directory: &Path,
    ) -> BoxFuture<'static, Result<Option<PathBuf>, PromptError>> {
        let options = PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(title.to_owned().into()),
        };
        let receiver = cx.prompt_for_paths(options);
        Box::pin(receiver.map(|result| {
            map_prompt_result(result).map(|paths| paths.and_then(|items| items.into_iter().next()))
        }))
    }
}

#[cfg(test)]
mod tests;
