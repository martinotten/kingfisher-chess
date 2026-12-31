//! Desktop end-to-end tests with real adapters in a temporary profile.

#![allow(
    clippy::disallowed_methods,
    clippy::expect_used,
    reason = "integration helpers seed real files and assert real adapter setup in temporary folders"
)]

use kingfisher_app::run_engine::EngineId;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui::{TestAppContext, VisualTestContext};
use kingfisher_app::analyse_position::{EngineConfig, EngineStatus, PositionPath, SearchSettings};
use kingfisher_app::open_game::Launch;
use kingfisher_app::run_engine::{EngineBinary, EngineError};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_desktop::build_window::build_services;
use kingfisher_desktop::choose_paths::{GpuiPrompts, map_prompt_result};
use kingfisher_desktop::forward_launch::queue_launch;
use kingfisher_desktop::start_analysis::{LocalAnalysis, LocalEngineProbe};
use kingfisher_desktop::start_runtime::{start_runtime, stop_runtime};
use kingfisher_engine::run_engine::{EngineTimeouts, UciEngineLauncher};
use kingfisher_ui::open_window::{
    NewPathPrompt, ProbeEngine, PromptPaths, Services, StartAnalysis, open_window,
};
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
        queue_launch(Launch {
            paths: vec![pgn],
            ..Launch::default()
        })
        .1,
        runtime.clone(),
    );
    assert!((services.workspace.clock)().as_secs() < 60);
    let elapsed = Arc::new(std::sync::Mutex::new(Duration::ZERO));
    let clock = Arc::clone(&elapsed);
    services.workspace.clock = Arc::new(move || *clock.lock().expect("clock"));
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
fn real_probe_reports_the_uci_name_and_rejects_a_text_file() {
    let runtime = start_runtime().expect("runtime");
    let timeouts = EngineTimeouts {
        handshake: Duration::from_millis(200),
        ready: Duration::from_millis(200),
        stop: Duration::from_millis(100),
        close: Duration::from_millis(100),
    };
    let probe = LocalEngineProbe::new(
        runtime.handle().clone(),
        Arc::new(UciEngineLauncher::with_timeouts(timeouts)),
    );
    let directory = tempdir().expect("engine dir");
    let script = directory.path().join("probe-engine.sh");
    std::fs::write(
        &script,
        "#!/bin/sh\nwhile read line; do case \"$line\" in uci) echo 'id name Probe Engine'; echo uciok ;; isready) echo readyok ;; quit) exit 0 ;; esac; done\n",
    )
    .expect("script");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = std::fs::metadata(&script).expect("meta").permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&script, permissions).expect("chmod");
    }
    let name = probe
        .probe(&EngineBinary::new(&script), Cancel::new())
        .expect("valid engine");
    assert_eq!(name, "Probe Engine");
    let text = directory.path().join("plain.txt");
    std::fs::write(&text, "not an engine\n").expect("text");
    assert!(matches!(
        probe.probe(&EngineBinary::new(&text), Cancel::new()),
        Err(EngineError::NotExecutable(_) | EngineError::NotAnEngine)
    ));
    stop_runtime(runtime);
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
    assert_eq!(control.configurations().len(), 3);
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

fn write_pid_engine(directory: &Path) -> (PathBuf, PathBuf) {
    let pid_file = directory.join("engine.pid");
    let script = directory.join("slow-engine.sh");
    let body = format!(
        "#!/bin/sh\necho $$ > \"{}\"\nwhile true; do sleep 1; done\n",
        pid_file.display()
    );
    std::fs::write(&script, body).expect("slow engine script");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = std::fs::metadata(&script).expect("meta").permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&script, permissions).expect("chmod");
    }
    (script, pid_file)
}

#[test]
fn closing_during_engine_start_stops_the_spawned_process() {
    let runtime = start_runtime().expect("runtime");
    let timeouts = EngineTimeouts {
        handshake: Duration::from_secs(5),
        ready: Duration::from_millis(200),
        stop: Duration::from_millis(200),
        close: Duration::from_millis(200),
    };
    let factory = LocalAnalysis::new(
        runtime.handle().clone(),
        Arc::new(UciEngineLauncher::with_timeouts(timeouts)),
    );
    let directory = tempdir().expect("engine dir");
    let (script, pid_file) = write_pid_engine(directory.path());
    let position = PositionPath::new(Chess::new(), Vec::new()).expect("position");
    let control = factory
        .start(position, vec![engine_config(script, "slow")])
        .expect("analysis starts");
    control
        .set_engine_enabled(&EngineId::new("slow"), true)
        .expect("toggle");
    assert!(wait_for(|| pid_file.exists()), "engine starts");
    let pid = std::fs::read_to_string(&pid_file)
        .expect("pid readable")
        .trim()
        .parse::<u32>()
        .expect("pid number");
    drop(control);
    #[cfg(target_os = "linux")]
    assert!(
        wait_for(|| !Path::new(&format!("/proc/{pid}")).exists()),
        "spawned engine process {pid} is gone after drop"
    );
    #[cfg(not(target_os = "linux"))]
    let _ = pid;
    stop_runtime(runtime);
}
#[gpui::test]
async fn platform_prompts_forward_selection_and_cancel_through_the_desktop_library(
    cx: &mut TestAppContext,
) {
    let prompts = GpuiPrompts;
    let selected = PathBuf::from("/tmp/picked.pgn");
    let future = cx.read(|app| prompts.prompt_for_paths(app, "Pick", Path::new("/tmp")));
    cx.simulate_path_prompt_response(|_| Some(vec![selected.clone()]));
    assert_eq!(
        cx.foreground_executor().spawn(future).await.expect("paths"),
        Some(vec![selected])
    );
    let future = cx.read(|app| prompts.prompt_for_paths(app, "Pick", Path::new("/tmp")));
    cx.simulate_path_prompt_response(|_| None);
    assert_eq!(
        cx.foreground_executor()
            .spawn(future)
            .await
            .expect("cancel"),
        None
    );
    let destination = PathBuf::from("/tmp/saved.pgn");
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
    assert_eq!(
        cx.foreground_executor()
            .spawn(future)
            .await
            .expect("new path"),
        Some(destination)
    );
}

#[test]
fn prompt_result_mapping_converts_platform_and_cancel_errors() {
    let accepted: Result<Result<Option<PathBuf>, &str>, &str> =
        Ok(Ok(Some(PathBuf::from("/tmp/ok.pgn"))));
    assert_eq!(
        map_prompt_result(accepted).ok(),
        Some(Some(PathBuf::from("/tmp/ok.pgn")))
    );
    let rejected: Result<Result<Option<PathBuf>, &str>, &str> = Ok(Err("platform"));
    assert_eq!(
        map_prompt_result::<_, &str, &str>(rejected)
            .err()
            .map(|error| error.to_string()),
        Some("platform".to_owned())
    );
    let closed: Result<Result<Option<PathBuf>, &str>, &str> = Err("closed");
    assert_eq!(
        map_prompt_result(closed)
            .err()
            .map(|error| error.to_string()),
        Some("closed".to_owned())
    );
}
