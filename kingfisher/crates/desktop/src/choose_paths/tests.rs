#![allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "one test drives every file, save and folder dialog answer"
)]

use std::path::{Path, PathBuf};

use gpui::TestAppContext;
use kingfisher_ui::open_window::{NewPathPrompt, PromptPaths};

use crate::choose_paths::{GpuiPrompts, map_prompt_result};

#[test]
fn prompt_errors_and_cancelled_channels_become_prompt_errors() {
    let rejected: Result<Option<Vec<PathBuf>>, &str> = Err("platform");
    assert_eq!(
        map_prompt_result::<_, _, &str>(Ok(rejected))
            .unwrap_err()
            .to_string(),
        "platform"
    );
    let cancelled: Result<Result<Option<PathBuf>, &str>, &str> = Err("channel closed");
    assert_eq!(
        map_prompt_result(cancelled).unwrap_err().to_string(),
        "channel closed"
    );
    assert_eq!(
        map_prompt_result::<Option<i32>, &str, &str>(Ok(Ok(Some(1)))).expect("ok"),
        Some(1)
    );
}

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
    let folder = PathBuf::from("/tmp/games");
    let future = cx.read(|app| prompts.prompt_for_folder(app, "Choose folder", Path::new("/tmp")));
    cx.simulate_path_prompt_response(|_| Some(vec![folder.clone()]));
    let result = cx.foreground_executor().spawn(future).await;
    assert_eq!(result.expect("folder"), Some(folder));
    let future = cx.read(|app| prompts.prompt_for_folder(app, "Choose folder", Path::new("/tmp")));
    cx.simulate_path_prompt_response(|_| Some(Vec::new()));
    let result = cx.foreground_executor().spawn(future).await;
    assert_eq!(result.expect("empty"), None);
}
