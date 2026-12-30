//! Desktop end-to-end tests with real adapters in a temporary profile.

#![allow(
    clippy::disallowed_methods,
    clippy::expect_used,
    reason = "integration helpers seed real files and assert real adapter setup in temporary folders"
)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui::{TestAppContext, VisualTestContext};
use kingfisher_app::analyse_position::{
    EngineConfig, EngineId, EngineStatus, PositionPath, SearchSettings,
};
use kingfisher_app::run_engine::EngineBinary;
use kingfisher_desktop::build_services::build_services;
use kingfisher_desktop::start_analysis::LocalAnalysis;
use kingfisher_desktop::start_runtime::{start_runtime, stop_runtime};
use kingfisher_engine::run_engine::{EngineTimeouts, UciEngineLauncher};
use kingfisher_ui::open_window::{Launch, Services, StartAnalysis, open_window};
use shakmaty::Chess;
use tempfile::tempdir;
use tokio::runtime::Handle;

const PGN: &str = "[Event \"E2E\"]\n[White \"Real\"]\n[Black \"Adapter\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 Nc6 1-0\n";

fn pump(visual: &mut VisualTestContext) {
    std::thread::sleep(Duration::from_millis(10));
    visual.run_until_parked();
    visual.update(|window, cx| {
        window.draw(cx).clear(cx);
        window.refresh();
    });
    visual.run_until_parked();
}

fn wait_for(mut check: impl FnMut() -> bool) -> bool {
    for _ in 0..300 {
        if check() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

async fn open_real_workspace(
    cx: &mut TestAppContext,
    profile: &Path,
    pgn: PathBuf,
    runtime: &Handle,
) -> (
    gpui::WindowHandle<kingfisher_ui::open_window::Workspace>,
    VisualTestContext,
) {
    let mut services: Services = build_services(
        profile.to_path_buf(),
        Launch {
            paths: vec![pgn],
            errors: Vec::new(),
        },
        runtime.clone(),
    );
    let elapsed = Arc::new(std::sync::Mutex::new(Duration::ZERO));
    let clock = Arc::clone(&elapsed);
    services.clock = Arc::new(move || *clock.lock().expect("clock"));
    let async_app = cx.to_async();
    let handle = open_window(&async_app, services)
        .await
        .expect("real window opens");
    let mut visual = VisualTestContext::from_window(handle.into(), cx);
    visual.simulate_accessibility_activation();
    visual.update(|window, _| {
        window.activate_window();
        window.refresh();
    });
    visual.run_until_parked();
    (handle, visual)
}

fn edit_save_and_close(
    cx: &mut TestAppContext,
    handle: &gpui::WindowHandle<kingfisher_ui::open_window::Workspace>,
    visual: &mut VisualTestContext,
    pgn: &Path,
) {
    assert!(wait_for(|| {
        pump(visual);
        visual.debug_bounds("edit-game-view").is_some()
    }));
    visual.simulate_keystrokes("right 1");
    pump(visual);
    visual.simulate_keystrokes("ctrl-s");
    assert!(wait_for(|| {
        pump(visual);
        std::fs::read_to_string(pgn)
            .map(|text| text.contains("$3") || text.contains("!!"))
            .unwrap_or(false)
    }));
    assert!(!visual.simulate_close());
    for _ in 0..300 {
        visual.run_until_parked();
        if cx.windows().is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
        visual.update(|window, cx| {
            window.draw(cx).clear(cx);
            window.refresh();
        });
        visual.run_until_parked();
    }
    assert!(cx.windows().is_empty(), "window removes after flush");
    let _ = handle;
}

#[gpui::test]
async fn workspace_opens_edits_saves_and_flushes_the_session_with_real_adapters(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let profile = tempdir().expect("profile");
    let files = tempdir().expect("files");
    let pgn_path = files.path().join("game.pgn");
    std::fs::write(&pgn_path, PGN).expect("seed pgn");
    let runtime = start_runtime().expect("runtime");
    let (handle, mut visual) =
        open_real_workspace(cx, profile.path(), pgn_path.clone(), runtime.handle()).await;
    edit_save_and_close(cx, &handle, &mut visual, &pgn_path);
    let session = profile.path().join("tabs.json");
    let bytes = std::fs::read_to_string(&session).expect("session flushed");
    assert!(bytes.contains("\"version\": 1"), "{bytes}");
    assert!(
        bytes.contains("Real") || bytes.contains("game.pgn"),
        "{bytes}"
    );
    stop_runtime(runtime);
}

fn engine_config(path: PathBuf, id: &str) -> EngineConfig {
    EngineConfig::new(
        EngineId::new(id),
        EngineBinary::new(path),
        SearchSettings::default(),
    )
}

fn write_bad_engines(directory: &Path) -> Vec<EngineConfig> {
    let text = directory.join("not-an-engine.txt");
    std::fs::write(&text, "this is plain text, not UCI\n").expect("text file");
    let dies = directory.join("dies.sh");
    std::fs::write(&dies, "#!/bin/sh\nexit 0\n").expect("dies script");
    let silent = directory.join("silent.sh");
    std::fs::write(&silent, "#!/bin/sh\nwhile true; do sleep 1; done\n").expect("silent script");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for path in [&dies, &silent] {
            let mut permissions = std::fs::metadata(path).expect("meta").permissions();
            permissions.set_mode(0o755);
            std::fs::set_permissions(path, permissions).expect("chmod");
        }
    }
    vec![
        engine_config(text, "text"),
        engine_config(dies, "dies"),
        engine_config(silent, "silent"),
    ]
}

#[test]
fn real_engine_launcher_reports_bad_engines_without_hanging() {
    let runtime = start_runtime().expect("runtime");
    let timeouts = EngineTimeouts {
        handshake: Duration::from_millis(120),
        ready: Duration::from_millis(120),
        stop: Duration::from_millis(120),
        close: Duration::from_millis(120),
    };
    let factory = LocalAnalysis::new(
        runtime.handle().clone(),
        Arc::new(UciEngineLauncher::with_timeouts(timeouts)),
    );
    let position = PositionPath::new(Chess::new(), Vec::new()).expect("position");
    let directory = tempdir().expect("engine dir");
    let control = factory
        .start(position, write_bad_engines(directory.path()))
        .expect("analysis starts");
    for id in ["text", "dies", "silent"] {
        control
            .set_engine_enabled(&EngineId::new(id), true)
            .expect("toggle");
    }
    let all_failed = wait_for(|| {
        control
            .snapshot()
            .engines
            .iter()
            .all(|engine| matches!(engine.status, EngineStatus::Failed(_)))
    });
    assert!(all_failed, "{:?}", control.snapshot());
    drop(control);
    stop_runtime(runtime);
}
