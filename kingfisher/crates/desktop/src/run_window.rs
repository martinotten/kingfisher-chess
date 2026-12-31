//! Reads arguments, wires services and runs the window until shutdown.

use gpui::QuitMode;
use kingfisher_app::open_game::Launch;
use kingfisher_files::record_panics::record_panics;
use kingfisher_ui::apply_theme::IconAssets;
use kingfisher_ui::open_window::open_window;

use crate::build_window::build_services;
use crate::find_data_dir::find_data_dir;
use crate::forward_launch::{Role, choose_role, queue_urls};
use crate::start_runtime::{start_runtime, stop_runtime};

/// Runs the desktop application, or hands over to the one that already runs.
pub fn run_app() {
    let runtime = match start_runtime() {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("could not start Kingfisher jobs: {error}");
            std::process::exit(1);
        }
    };
    let data_dir = find_data_dir();
    let arguments = std::env::args_os().skip(1).collect();
    let (queue, launches) = match choose_role(&data_dir, arguments, runtime.handle()) {
        Role::Run(queue, launches) => (queue, launches),
        Role::HandedOver => return,
        Role::Blocked => {
            eprintln!("Kingfisher already runs with this profile but does not answer");
            std::process::exit(1);
        }
    };
    record_panics(&data_dir, env!("CARGO_PKG_VERSION"));
    let services = build_services(data_dir, launches, runtime.handle().clone());
    let app = gpui_platform::application()
        .with_assets(IconAssets)
        .with_quit_mode(QuitMode::LastWindowClosed);
    let reopened = queue.clone();
    app.on_open_urls(move |urls| queue_urls(&queue, urls));
    app.on_reopen(move |_| drop(reopened.unbounded_send(Launch::default())));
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
