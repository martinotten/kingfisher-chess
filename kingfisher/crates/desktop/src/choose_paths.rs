//! File dialogs through the GPUI platform window.

use std::path::{Path, PathBuf};

use futures_util::future::BoxFuture;
use gpui::{App, PathPromptOptions};
use kingfisher_ui::open_window::{NewPathPrompt, PromptError, PromptPaths};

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
        Box::pin(async move {
            match receiver.await {
                Ok(Ok(paths)) => Ok(paths),
                Ok(Err(error)) => Err(PromptError::new(error.to_string())),
                Err(error) => Err(PromptError::new(error.to_string())),
            }
        })
    }

    fn prompt_for_new_path(
        &self,
        cx: &App,
        prompt: NewPathPrompt<'_>,
    ) -> BoxFuture<'static, Result<Option<PathBuf>, PromptError>> {
        let receiver = cx.prompt_for_new_path(prompt.directory, prompt.suggested_name);
        Box::pin(async move {
            match receiver.await {
                Ok(Ok(path)) => Ok(path),
                Ok(Err(error)) => Err(PromptError::new(error.to_string())),
                Err(error) => Err(PromptError::new(error.to_string())),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use gpui::TestAppContext;

    use super::*;

    #[gpui::test]
    async fn file_and_save_dialogs_forward_selection_cancel_and_errors(cx: &mut TestAppContext) {
        let prompts = GpuiPrompts;
        let selected = PathBuf::from("/tmp/selected.pgn");
        let future = cx.read(|app| prompts.prompt_for_paths(app, "Pick", Path::new("/tmp")));
        cx.simulate_path_prompt_response(|_| Some(vec![selected.clone()]));
        let result = cx.foreground_executor().spawn(future).await;
        assert_eq!(result.expect("paths"), Some(vec![selected.clone()]));
        let future = cx.read(|app| prompts.prompt_for_paths(app, "Pick", Path::new("/tmp")));
        cx.simulate_path_prompt_response(|_| None);
        let result = cx.foreground_executor().spawn(future).await;
        assert_eq!(result.expect("cancel"), None);
        let destination = PathBuf::from("/tmp/new.pgn");
        let future = cx.read(|app| {
            prompts.prompt_for_new_path(
                app,
                NewPathPrompt {
                    title: "Save",
                    directory: Path::new("/tmp"),
                    suggested_name: Some("game.pgn"),
                },
            )
        });
        cx.simulate_new_path_selection(|_| Some(destination.clone()));
        let result = cx.foreground_executor().spawn(future).await;
        assert_eq!(result.expect("new path"), Some(destination));
        let future = cx.read(|app| {
            prompts.prompt_for_new_path(
                app,
                NewPathPrompt {
                    title: "Save",
                    directory: Path::new("/tmp"),
                    suggested_name: None,
                },
            )
        });
        cx.simulate_new_path_selection(|_| None);
        let result = cx.foreground_executor().spawn(future).await;
        assert_eq!(result.expect("cancel new path"), None);
    }
}
