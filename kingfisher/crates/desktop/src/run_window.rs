//! Reads arguments, wires services and runs the window until shutdown.

use std::ffi::OsString;
use std::path::PathBuf;

use gpui::QuitMode;
use kingfisher_app::open_game::parse_command_line;
use kingfisher_ui::open_window::{Launch, open_window};

use crate::build_services::build_services;
use crate::find_data_dir::find_data_dir;
use crate::start_runtime::{start_runtime, stop_runtime};

/// Runs the desktop application.
pub fn run_app() {
    let runtime = match start_runtime() {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("could not start Kingfisher jobs: {error}");
            std::process::exit(1);
        }
    };
    let data_dir = find_data_dir();
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let launch = launch_from(&args, std::env::current_dir().ok());
    let services = build_services(data_dir, launch, runtime.handle().clone());
    let app = gpui_platform::application().with_quit_mode(QuitMode::LastWindowClosed);
    app.run(|cx| {
        cx.spawn(async move |cx| {
            if let Err(error) = open_window(cx, services).await {
                eprintln!("{error}");
                std::process::exit(1);
            }
        })
        .detach();
        cx.activate(true);
    });
    stop_runtime(runtime);
}

fn launch_from(args: &[OsString], cwd: Option<PathBuf>) -> Launch {
    let cwd = cwd.unwrap_or_default();
    let parsed = parse_command_line(args, &cwd);
    Launch {
        paths: parsed.paths,
        errors: parsed.errors,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_arguments_become_paths_and_errors() {
        let args = [
            OsString::from("game.pgn"),
            OsString::from("https://example.com/x"),
            OsString::from("--unknown"),
        ];
        let launch = launch_from(&args, Some(PathBuf::from("/work")));
        assert_eq!(launch.paths, vec![PathBuf::from("/work/game.pgn")]);
        assert_eq!(launch.errors.len(), 1);
        let empty = launch_from(&[], None);
        assert!(empty.paths.is_empty() && empty.errors.is_empty());
    }
}
