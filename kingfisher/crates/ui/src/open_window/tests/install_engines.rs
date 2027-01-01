//! Adding, setting up and removing engines.

use super::*;

#[gpui::test]
async fn installing_an_engine_adds_it_to_the_stored_list_and_restarts_analysis(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    open_empty_game(&mut visual, &harness, &handle);
    assert!(visual.debug_bounds("analysis-no-engines").is_some());
    let engine_path = PathBuf::from("/engines/stockfish");
    harness.prompts.push_paths(Ok(Some(vec![engine_path])));
    press_install(&handle, &mut visual, &harness);
    draw(&mut visual);
    assert_eq!(harness.analysis.starts(), 2);
    let engine_id = stable_engine_id(Path::new("/engines/stockfish"));
    assert_eq!(harness.analysis.last_engine_ids(), vec![engine_id.clone()]);
    let stored = harness.choices.read(INSTALLED_ENGINES_KEY).expect("stored");
    assert!(stored.contains("/engines/stockfish"));
    let card_id: &'static str = Box::leak(format!("analysis-engine-{engine_id}").into_boxed_str());
    let switch_id: &'static str =
        Box::leak(format!("analysis-switch-{engine_id}").into_boxed_str());
    assert!(visual.debug_bounds(card_id).is_some());
    click_debug(&mut visual, switch_id);
    settle(&mut visual, &harness);
    let snap = harness.analysis.last_snapshot().expect("snapshot");
    assert!(lock(&snap).engines[0].enabled);
    draw(&mut visual);
    let copied = |visual: &mut VisualTestContext| {
        settle(visual, &harness);
        visual.read_from_clipboard().and_then(|item| item.text())
    };
    let copy: &'static str = Box::leak(format!("analysis-copy-log-{engine_id}").into_boxed_str());
    click_debug(&mut visual, copy);
    let log = Some(format!("< info string {engine_id}\n"));
    assert_eq!(copied(&mut visual), log);
    click_debug(&mut visual, switch_id);
    settle(&mut visual, &harness);
    assert!(!lock(&snap).engines[0].enabled);
    draw(&mut visual);
    click_debug(&mut visual, copy);
    assert_eq!(
        copied(&mut visual),
        log,
        "nothing to copy keeps the clipboard"
    );
}

#[gpui::test]
async fn installing_engines_deduplicates_and_reports_prompt_problems(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    open_empty_game(&mut visual, &harness, &handle);
    let first = PathBuf::from("/engines/stockfish");
    harness.prompts.push_paths(Ok(Some(vec![first.clone()])));
    press_install(&handle, &mut visual, &harness);
    let starts_before = harness.analysis.starts();
    harness.prompts.push_paths(Ok(Some(vec![first])));
    press_install(&handle, &mut visual, &harness);
    assert_eq!(harness.analysis.starts(), starts_before);
    let second = PathBuf::from("/other/stockfish");
    harness
        .prompts
        .push_paths(Ok(Some(vec![second, PathBuf::new()])));
    press_install(&handle, &mut visual, &harness);
    let ids = harness.analysis.last_engine_ids();
    assert_eq!(ids.len(), 2);
    assert_ne!(ids[0], ids[1]);
    harness.prompts.push_paths(Err("no dialog".to_owned()));
    press_install(&handle, &mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    clear_problems(&handle, &mut visual);
    harness.prompts.push_paths(Ok(None));
    press_install(&handle, &mut visual, &harness);
    assert!(
        handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.is_empty())
    );
}

#[gpui::test]
async fn stored_engines_are_loaded_and_an_invalid_list_is_reset_with_a_report(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    seed_installed_engines(&harness, &[("/engines/lc0", "Leela")]);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    open_empty_game(&mut visual, &harness, &handle);
    assert_eq!(
        harness.analysis.last_engine_ids(),
        vec![stable_engine_id(Path::new("/engines/lc0"))]
    );
    // Invalid JSON resets to the default and reports the reset.
    let harness2 = Harness::new();
    harness2
        .choices
        .write(INSTALLED_ENGINES_KEY, "\"broken\"")
        .expect("seed broken engine list");
    let (handle2, mut visual2) = open_workspace(cx, harness2.services()).await;
    settle(&mut visual2, &harness2);
    draw(&mut visual2);
    assert!(visual2.debug_bounds("workspace-problem").is_some());
    let root2 = handle2.root(cx).expect("root2");
    assert!(root2.read_with(cx, |ws, _| ws.install_flow.engines().is_empty()));
    assert!(root2.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|p| p.message.contains("engine") || p.message.contains("Engine"))
    }));
}

#[gpui::test]
async fn choosing_an_engine_rejects_non_uci_files_and_keeps_the_uci_name(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    open_empty_game(&mut visual, &harness, &handle);
    let bad = PathBuf::from("/engines/not-uci.txt");
    harness.probe.set(&bad, Err(EngineError::NotAnEngine));
    harness.prompts.push_paths(Ok(Some(vec![bad])));
    press_install(&handle, &mut visual, &harness);
    draw(&mut visual);
    assert_eq!(harness.analysis.starts(), 1);
    assert!(
        handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.install_flow.engines().is_empty())
    );
    let tree = a11y(&mut visual);
    assert!(tree.contains("not a UCI") || tree.contains("not be an engine"));
    clear_problems(&handle, &mut visual);
    let good = PathBuf::from("/engines/stockfish");
    harness.probe.set(&good, Ok("Stockfish 17.1"));
    harness.prompts.push_paths(Ok(Some(vec![good])));
    press_install(&handle, &mut visual, &harness);
    draw(&mut visual);
    let snapshot = harness.analysis.last_snapshot().expect("snapshot");
    assert_eq!(lock(&snapshot).engines[0].name, "Stockfish 17.1");
    let tree = a11y(&mut visual);
    assert!(tree.contains("Engine Stockfish 17.1"), "{tree}");
}

#[gpui::test]
async fn restored_missing_engine_path_is_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    seed_installed_engines(&harness, &[("/engines/gone", "Gone Engine")]);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    let message = handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .map(|problem| problem.message.clone())
            .collect::<Vec<_>>()
            .join(" ")
    });
    assert!(message.contains("/engines/gone"), "{message}");
}

#[gpui::test]
async fn engine_probe_and_persist_job_failures_are_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    open_empty_game(&mut visual, &harness, &handle);
    harness
        .prompts
        .push_paths(Ok(Some(vec![PathBuf::from("/engines/probe")])));
    harness.jobs.drop_next_job();
    press_install(&handle, &mut visual, &harness);
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| ws.install_flow.engines().is_empty()));
    assert!(root.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("background task failed"))
    }));
    clear_problems(&handle, &mut visual);
    harness.jobs.drop_next_job();
    workspace_click(&handle, &mut visual, |ws, cx| ws.persist_engines(cx));
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("background task failed"))
    }));
}

#[gpui::test]
async fn engines_page_adds_options_removes_reports_missing_and_catalogues(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let engine_path = harness.path("stockfish");
    harness.probe.set_description(
        &engine_path,
        EngineDescription {
            name: "Stockfish".to_owned(),
            author: "Author".to_owned(),
            options: vec![
                EngineOption::Spin {
                    name: "Hash".to_owned(),
                    default: 16,
                    min: 1,
                    max: 128,
                },
                EngineOption::Check {
                    name: "UCI_ShowWDL".to_owned(),
                    default: true,
                },
                EngineOption::Button {
                    name: "Clear Hash".to_owned(),
                },
            ],
        },
    );
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-engines");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("engines-page").is_some());
    assert!(visual.debug_bounds("engines-empty").is_some());
    harness
        .prompts
        .push_paths(Ok(Some(vec![engine_path.clone()])));
    click_debug(&mut visual, "engine-add");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("engine-detail").is_some());
    assert_eq!(harness.probe.button_calls().len(), 0);
    click_debug(&mut visual, "engine-option-spin-inc-hash");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    click_debug(&mut visual, "engine-option-check-uci-showwdl");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    click_debug(&mut visual, "engine-button-clear-hash");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert_eq!(
        harness.probe.button_calls(),
        vec![(engine_path.clone(), "Clear Hash".to_owned())]
    );
    // Rename through the name field.
    click_debug(&mut visual, "engine-name-field");
    visual.simulate_keystrokes("ctrl-a");
    visual.simulate_input("Renamed");
    visual.simulate_keystrokes("enter");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    let stored = InstalledEngines::load(harness.choices.as_ref()).0;
    assert_eq!(stored.entries()[0].name(), "Renamed");
    assert!(stored.entries()[0].value("Hash").is_some());
    assert!(stored.entries()[0].value("UCI_ShowWDL").is_some());
    // Reset one option and all options.
    click_debug(&mut visual, "engine-option-reset-hash");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(
        InstalledEngines::load(harness.choices.as_ref()).0.entries()[0]
            .value("Hash")
            .is_none()
    );
    click_debug(&mut visual, "engine-reset");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(
        InstalledEngines::load(harness.choices.as_ref()).0.entries()[0]
            .values()
            .is_empty()
    );
    let stored_id = InstalledEngines::load(harness.choices.as_ref()).0.entries()[0]
        .id()
        .clone();
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_install_engine_event(
            crate::install_engine::InstallEngineEvent::SetOption {
                id: stored_id.clone(),
                value: OptionValue::Spin {
                    name: "Missing".to_owned(),
                    value: 1,
                },
            },
            cx,
        );
    });
    assert!(
        handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| { !ws.problems.is_empty() })
    );
    clear_problems(&handle, &mut visual);
    // Catalogue requires permission.
    click_debug(&mut visual, "engine-network-allowed");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("engine-network-disabled").is_some());
    click_debug(&mut visual, "engine-catalogue-load");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert_eq!(harness.downloads.catalogue_calls(), 0);
    clear_problems(&handle, &mut visual);
    click_debug(&mut visual, "engine-network-allowed");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    let catalogue_entry = EngineEntry {
        name: "Engine Zero".to_owned(),
        version: "1".to_owned(),
        os: "linux".to_owned(),
        bmi2: false,
        image: None,
        download_url: "https://example.test/e".to_owned(),
        path: "engine".to_owned(),
        elo: Some(3500),
        download_size: Some(10),
        checksum: None,
    };
    harness.downloads.push_catalogue(Ok(vec![catalogue_entry]));
    click_debug(&mut visual, "engine-catalogue-load");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert_eq!(harness.downloads.catalogue_calls(), 1);
    assert!(visual.debug_bounds("engine-catalogue-entry-0").is_some());
    click_debug(&mut visual, "engine-download-0");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("engine-download-result").is_some());
    assert_eq!(harness.downloads.download_calls(), 1);
    // Cancelling a running download reaches the port and shows the result.
    click_debug(&mut visual, "engine-download-0");
    pump_ui(&mut visual);
    draw(&mut visual);
    assert!(visual.debug_bounds("engine-download-cancel").is_some());
    click_debug(&mut visual, "engine-download-cancel");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    let cancelled = handle.root(cx).expect("root").read_with(cx, |ws, cx| {
        ws.install_view
            .read(cx)
            .state()
            .download
            .as_ref()
            .and_then(|download| download.message.clone())
            .unwrap_or_default()
    });
    assert!(cancelled.contains("cancelled"), "{cancelled}");
    // Catalogue failure and download failure are displayed.
    harness
        .downloads
        .push_catalogue(Err(CatalogueError::InvalidTarget));
    click_debug(&mut visual, "engine-catalogue-load");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("engine-catalogue-failure").is_some());
    harness
        .downloads
        .push_catalogue(Err(CatalogueError::Request(RequestError::Cancelled)));
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_install_engine_event(crate::install_engine::InstallEngineEvent::LoadCatalogue, cx);
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    let catalogue_cleared = handle.root(cx).expect("root").read_with(cx, |ws, cx| {
        ws.install_view.read(cx).state().catalogue.failure.is_none()
    });
    assert!(catalogue_cleared);
    harness
        .downloads
        .push_download(Err(CatalogueError::Storage));
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_install_engine_event(crate::install_engine::InstallEngineEvent::Download(0), cx);
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    let failed_download = handle.root(cx).expect("root").read_with(cx, |ws, cx| {
        ws.install_view
            .read(cx)
            .state()
            .download
            .as_ref()
            .and_then(|download| download.failure.as_ref())
            .is_some()
    });
    assert!(failed_download);
    // Remove asks and removes engines until none remain.
    loop {
        let count = handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, cx| ws.install_view.read(cx).state().engines.len());
        if count == 0 {
            break;
        }
        draw(&mut visual);
        click_debug(&mut visual, "engine-remove");
        draw(&mut visual);
        assert!(visual.debug_bounds("engine-remove-question").is_some());
        click_debug(&mut visual, "engine-remove-confirm");
        pump_ui(&mut visual);
        settle(&mut visual, &harness);
    }
    assert!(
        InstalledEngines::load(harness.choices.as_ref())
            .0
            .is_empty()
    );
    // A missing engine path is reported when the page opens.
    let missing = PathBuf::from("/missing/engine");
    let harness2 = Harness::new();
    seed_installed_engines(
        &harness2,
        &[(missing.to_string_lossy().as_ref(), "Missing")],
    );
    let (handle2, mut visual2) = open_workspace(cx, harness2.services()).await;
    settle(&mut visual2, &harness2);
    click_debug(&mut visual2, "sidebar-engines");
    settle(&mut visual2, &harness2);
    draw(&mut visual2);
    assert!(visual2.debug_bounds("engine-missing").is_some());
    let _ = handle2;
}

#[test]
fn installed_engine_errors_map_to_translated_problems() {
    use kingfisher_app::install_engine::InstalledEngineError;
    use kingfisher_app::run_engine::OptionRejection;
    let errors = [
        InstalledEngineError::EmptyPath,
        InstalledEngineError::MissingName,
        InstalledEngineError::DuplicatePath,
        InstalledEngineError::UnknownEngine,
        InstalledEngineError::UnknownOption {
            name: "Hash".to_owned(),
        },
        InstalledEngineError::InvalidOptionValue {
            name: "Hash".to_owned(),
            reason: OptionRejection::OutOfRange,
        },
    ];
    let mut messages = std::collections::BTreeSet::new();
    for error in &errors {
        let problem =
            crate::open_window::install_engine::installed_error_problem(Language::English, error);
        assert!(!problem.message.is_empty());
        assert!(!problem.action.is_empty());
        messages.insert(problem.message);
    }
    assert_eq!(messages.len(), errors.len());
}

#[test]
fn engine_settings_take_lines_from_multipv_and_keep_other_options() {
    let values = vec![
        OptionValue::Spin {
            name: "MultiPV".to_owned(),
            value: 4,
        },
        OptionValue::Spin {
            name: "Hash".to_owned(),
            value: 128,
        },
        OptionValue::Check {
            name: "UCI_ShowWDL".to_owned(),
            value: true,
        },
    ];
    let settings = crate::open_window::analyse_engines::settings_of(&values);
    assert_eq!(settings.lines.get(), 4);
    assert_eq!(settings.options.len(), 2);
    assert!(
        settings
            .options
            .iter()
            .all(|value| value.name() != "MultiPV")
    );
    let zero = crate::open_window::analyse_engines::settings_of(&[OptionValue::Spin {
        name: "MultiPV".to_owned(),
        value: 0,
    }]);
    assert_eq!(zero.lines.get(), 1);
    let huge = crate::open_window::analyse_engines::settings_of(&[OptionValue::Spin {
        name: "MultiPV".to_owned(),
        value: 100_000,
    }]);
    assert_eq!(huge.lines.get(), 1);
}

fn test_catalogue_entry(name: &str, version: &str) -> EngineEntry {
    EngineEntry {
        name: name.to_owned(),
        version: version.to_owned(),
        os: "linux".to_owned(),
        bmi2: false,
        image: None,
        download_url: "https://example.test/engine".to_owned(),
        path: "engine".to_owned(),
        elo: Some(3500),
        download_size: Some(10),
        checksum: None,
    }
}

#[gpui::test]
async fn engines_page_covers_job_failures_guards_and_empty_versions(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let engine_path = harness.path("stockfish");
    harness.probe.set_description(
        &engine_path,
        EngineDescription {
            name: "Stockfish".to_owned(),
            author: "Author".to_owned(),
            options: vec![EngineOption::Button {
                name: "Clear Hash".to_owned(),
            }],
        },
    );
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-engines");
    settle(&mut visual, &harness);
    // Refresh, unknown engine events, missing catalogue entries and no cancellation.
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_install_engine_event(crate::install_engine::InstallEngineEvent::Refresh, cx);
        ws.on_install_engine_event(
            crate::install_engine::InstallEngineEvent::Remove(EngineId::new("ghost")),
            cx,
        );
        ws.on_install_engine_event(
            crate::install_engine::InstallEngineEvent::PressButton {
                id: EngineId::new("ghost"),
                name: "Clear".to_owned(),
            },
            cx,
        );
        ws.on_install_engine_event(
            crate::install_engine::InstallEngineEvent::CancelDownload,
            cx,
        );
        ws.on_install_engine_event(crate::install_engine::InstallEngineEvent::Download(0), cx);
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(
        handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.is_empty())
    );
    // Add a button option engine, then report probe errors and dropped jobs.
    harness
        .prompts
        .push_paths(Ok(Some(vec![engine_path.clone()])));
    click_debug(&mut visual, "engine-add");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    harness
        .probe
        .set_button_error(Some(EngineError::NotAnEngine));
    click_debug(&mut visual, "engine-button-clear-hash");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.is_empty())
    );
    clear_problems(&handle, &mut visual);
    harness.probe.set_button_error(None);
    harness.jobs.drop_next_job();
    click_debug(&mut visual, "engine-button-clear-hash");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.is_empty())
    );
    clear_problems(&handle, &mut visual);
    // With network disabled both catalogue load and download report the denial.
    draw(&mut visual);
    click_debug(&mut visual, "engine-network-allowed");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_install_engine_event(crate::install_engine::InstallEngineEvent::LoadCatalogue, cx);
        ws.on_install_engine_event(crate::install_engine::InstallEngineEvent::Download(0), cx);
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(
        handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.len() >= 2)
    );
    clear_problems(&handle, &mut visual);
    draw(&mut visual);
    click_debug(&mut visual, "engine-network-allowed");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    // A dropped catalogue job reports a catalogue failure.
    harness.jobs.drop_next_job();
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_install_engine_event(crate::install_engine::InstallEngineEvent::LoadCatalogue, cx);
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(handle.root(cx).expect("root").read_with(cx, |ws, cx| {
        ws.install_view.read(cx).state().catalogue.failure.is_some()
    }));
    clear_problems(&handle, &mut visual);
    // A second load while loading is ignored, and an empty version keeps the name.
    harness
        .downloads
        .push_catalogue(Ok(vec![test_catalogue_entry("Empty Version", "")]));
    draw(&mut visual);
    click_debug(&mut visual, "engine-catalogue-load");
    pump_ui(&mut visual);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_install_engine_event(crate::install_engine::InstallEngineEvent::LoadCatalogue, cx);
    });
    settle(&mut visual, &harness);
    assert_eq!(harness.downloads.catalogue_calls(), 1);
    draw(&mut visual);
    harness.jobs.drop_next_job();
    click_debug(&mut visual, "engine-download-0");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(handle.root(cx).expect("root").read_with(cx, |ws, cx| {
        ws.install_view
            .read(cx)
            .state()
            .download
            .as_ref()
            .is_some_and(|download| download.failure.is_some())
    }));
    // A successful download of an entry without version uses its bare name.
    click_debug(&mut visual, "engine-download-0");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    let titled = handle
        .root(cx)
        .expect("root")
        .read_with(cx, |ws, cx| {
            ws.install_view
                .read(cx)
                .state()
                .download
                .as_ref()
                .map(|download| download.name.clone())
        })
        .unwrap_or_default();
    assert_eq!(titled, "Empty Version");
}

#[gpui::test]
async fn engines_page_installs_downloads_guards_restarts_and_cancels_on_permission_off(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-engines");
    settle(&mut visual, &harness);
    draw(&mut visual);
    harness
        .downloads
        .push_catalogue(Ok(vec![test_catalogue_entry("Poller", "1")]));
    click_debug(&mut visual, "engine-catalogue-load");
    settle(&mut visual, &harness);
    draw(&mut visual);
    // A queued download is active and a second download request is ignored.
    click_debug(&mut visual, "engine-download-0");
    pump_ui(&mut visual);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_install_engine_event(crate::install_engine::InstallEngineEvent::Download(0), cx);
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert_eq!(harness.downloads.download_calls(), 1);
    draw(&mut visual);
    let installed = handle
        .root(cx)
        .expect("root")
        .read_with(cx, |ws, cx| ws.install_view.read(cx).state().engines.len());
    assert_eq!(installed, 1);
    assert!(handle.root(cx).expect("root").read_with(cx, |ws, cx| {
        ws.install_view
            .read(cx)
            .state()
            .download
            .as_ref()
            .and_then(|download| download.message.clone())
            .is_some()
    }));
    // Cancelling and restarting the catalogue makes the older result stale.
    harness
        .downloads
        .push_catalogue(Ok(vec![test_catalogue_entry("First", "1")]));
    harness
        .downloads
        .push_catalogue(Ok(vec![test_catalogue_entry("Second", "2")]));
    click_debug(&mut visual, "engine-catalogue-load");
    pump_ui(&mut visual);
    draw(&mut visual);
    click_debug(&mut visual, "engine-network-allowed");
    pump_ui(&mut visual);
    draw(&mut visual);
    click_debug(&mut visual, "engine-network-allowed");
    pump_ui(&mut visual);
    draw(&mut visual);
    click_debug(&mut visual, "engine-catalogue-load");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    let entries = handle.root(cx).expect("root").read_with(cx, |ws, cx| {
        ws.install_view.read(cx).state().catalogue.entries.clone()
    });
    assert_eq!(entries[0].name, "Second");
    // Turning network off cancels a queued download and shows it as cancelled.
    draw(&mut visual);
    click_debug(&mut visual, "engine-download-0");
    pump_ui(&mut visual);
    click_debug(&mut visual, "engine-network-allowed");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    let message = handle.root(cx).expect("root").read_with(cx, |ws, cx| {
        ws.install_view
            .read(cx)
            .state()
            .download
            .as_ref()
            .and_then(|download| download.message.clone())
    });
    assert!(
        message
            .as_deref()
            .is_some_and(|text| text.contains("cancelled")),
        "{message:?}"
    );
    assert!(harness.downloads.last_cancel_cancelled());
}

#[gpui::test]
async fn failed_probe_discards_installed_files_and_reports_cleanup_failures(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-engines");
    settle(&mut visual, &harness);
    harness.probe.set(
        Path::new("/downloaded/engine"),
        Err(EngineError::NotAnEngine),
    );
    harness
        .downloads
        .push_catalogue(Ok(vec![test_catalogue_entry("Broken", "1")]));
    draw(&mut visual);
    click_debug(&mut visual, "engine-catalogue-load");
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "engine-download-0");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert_eq!(harness.downloads.discard_calls(), 1);
    let failure = handle.root(cx).expect("root").read_with(cx, |ws, cx| {
        ws.install_view
            .read(cx)
            .state()
            .download
            .as_ref()
            .is_some_and(|download| download.failure.is_some())
    });
    assert!(failure);
    clear_problems(&handle, &mut visual);
    harness.downloads.fail_discard(CatalogueError::Storage);
    draw(&mut visual);
    click_debug(&mut visual, "engine-download-0");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert_eq!(harness.downloads.discard_calls(), 2);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.is_empty())
    );
    clear_problems(&handle, &mut visual);
    harness.downloads.allow_discard();
    harness.downloads.push_download(Ok(DownloadedEngine::new(
        PathBuf::from("/dropped/engine"),
        4,
    )));
    draw(&mut visual);
    click_debug(&mut visual, "engine-download-0");
    pump_ui(&mut visual);
    harness.jobs.run_one();
    harness.jobs.drop_next_job();
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert_eq!(harness.downloads.discard_calls(), 3);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.is_empty())
    );
}

#[gpui::test]
async fn late_cancelled_download_result_is_discarded(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-engines");
    settle(&mut visual, &harness);
    harness
        .downloads
        .push_catalogue(Ok(vec![test_catalogue_entry("Late", "1")]));
    draw(&mut visual);
    click_debug(&mut visual, "engine-catalogue-load");
    settle(&mut visual, &harness);
    draw(&mut visual);
    harness.downloads.ignore_cancel();
    harness
        .downloads
        .push_download(Ok(DownloadedEngine::new(PathBuf::from("/late/engine"), 3)));
    click_debug(&mut visual, "engine-download-0");
    pump_ui(&mut visual);
    click_debug(&mut visual, "engine-network-allowed");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert_eq!(harness.downloads.discard_calls(), 1);
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| ws.problems.is_empty()));
}

#[gpui::test]
async fn cancelling_during_probe_and_dropped_download_jobs_end_visibly(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-engines");
    settle(&mut visual, &harness);
    harness
        .downloads
        .push_catalogue(Ok(vec![test_catalogue_entry("Probe", "1")]));
    draw(&mut visual);
    click_debug(&mut visual, "engine-catalogue-load");
    settle(&mut visual, &harness);
    draw(&mut visual);
    harness.downloads.push_download(Ok(DownloadedEngine::new(
        PathBuf::from("/probing/engine"),
        5,
    )));
    click_debug(&mut visual, "engine-download-0");
    pump_ui(&mut visual);
    harness.jobs.run_one();
    pump_ui(&mut visual);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_install_engine_event(
            crate::install_engine::InstallEngineEvent::CancelDownload,
            cx,
        );
    });
    settle(&mut visual, &harness);
    assert_eq!(harness.downloads.discard_calls(), 1);
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, cx| {
        ws.install_view.read(cx).state().engines.is_empty()
    }));
    clear_problems(&handle, &mut visual);
    harness.jobs.drop_next_job();
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_install_engine_event(crate::install_engine::InstallEngineEvent::Download(0), cx);
    });
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(!root.read_with(cx, |ws, _| ws.problems.is_empty()));
    assert!(root.read_with(cx, |ws, _| ws.install_flow.download().is_none()));
    clear_problems(&handle, &mut visual);
    harness.downloads.push_download(Ok(DownloadedEngine::new(
        PathBuf::from("/probing/panic"),
        5,
    )));
    click_debug(&mut visual, "engine-download-0");
    pump_ui(&mut visual);
    harness.jobs.run_one();
    pump_ui(&mut visual);
    harness.probe.panic_next_describe();
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_install_engine_event(
            crate::install_engine::InstallEngineEvent::CancelDownload,
            cx,
        );
    });
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| ws.problems.is_empty()));
    assert_eq!(harness.downloads.discard_calls(), 2);
}

#[gpui::test]
async fn dropped_discard_job_reports_a_problem(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-engines");
    settle(&mut visual, &harness);
    harness
        .downloads
        .push_catalogue(Ok(vec![test_catalogue_entry("Discard", "1")]));
    draw(&mut visual);
    click_debug(&mut visual, "engine-catalogue-load");
    settle(&mut visual, &harness);
    draw(&mut visual);
    harness.downloads.push_download(Ok(DownloadedEngine::new(
        PathBuf::from("/discard/engine"),
        5,
    )));
    click_debug(&mut visual, "engine-download-0");
    pump_ui(&mut visual);
    harness.jobs.run_one();
    pump_ui(&mut visual);
    harness.jobs.drop_next_job();
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_install_engine_event(
            crate::install_engine::InstallEngineEvent::CancelDownload,
            cx,
        );
    });
    settle(&mut visual, &harness);
    assert!(
        !handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.is_empty())
    );
}

#[gpui::test]
async fn removing_a_managed_engine_waits_for_its_processes_and_trashes_its_folder(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    harness.analysis.hold_shutdown();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    open_empty_game(&mut visual, &harness, &handle);
    harness
        .downloads
        .push_catalogue(Ok(vec![test_catalogue_entry("Managed", "1")]));
    draw(&mut visual);
    click_debug(&mut visual, "sidebar-engines");
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "engine-catalogue-load");
    settle(&mut visual, &harness);
    let folder = harness.dir.join("engines/Managed-1");
    let binary = folder.join("engine");
    harness
        .downloads
        .push_download(Ok(DownloadedEngine::with_cleanup(
            binary,
            5,
            folder.clone(),
            true,
        )));
    draw(&mut visual);
    click_debug(&mut visual, "engine-download-0");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "engine-remove");
    draw(&mut visual);
    assert!(a11y(&mut visual).contains("trash"), "{}", a11y(&mut visual));
    click_debug(&mut visual, "engine-remove-confirm");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(harness.downloads.trash_calls().is_empty());
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| ws.install_flow.engines().is_empty()));
    harness.analysis.release_shutdowns();
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert_eq!(harness.downloads.trash_calls(), vec![folder.clone()]);

    let user_engine = harness.path("chosen-engine");
    harness.fs.put(&user_engine, "binary");
    harness.probe.set(&user_engine, Ok("Chosen"));
    harness
        .prompts
        .push_paths(Ok(Some(vec![user_engine.clone()])));
    draw(&mut visual);
    click_debug(&mut visual, "engine-add");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "engine-remove");
    draw(&mut visual);
    assert!(a11y(&mut visual).contains("stays"), "{}", a11y(&mut visual));
    click_debug(&mut visual, "engine-remove-confirm");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| ws.install_flow.engines().is_empty()));
    assert_eq!(harness.downloads.trash_calls(), vec![folder]);
    assert!(harness.fs.bytes(&user_engine).is_some());
    assert!(visual.debug_bounds("engines-page").is_some());

    let second_folder = harness.dir.join("engines/Managed-1-2");
    let second_binary = second_folder.join("engine");
    harness
        .downloads
        .push_download(Ok(DownloadedEngine::with_cleanup(
            second_binary,
            5,
            second_folder,
            true,
        )));
    draw(&mut visual);
    click_debug(&mut visual, "engine-download-0");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    harness.downloads.fail_trash(CatalogueError::Trash);
    draw(&mut visual);
    click_debug(&mut visual, "engine-remove");
    draw(&mut visual);
    click_debug(&mut visual, "engine-remove-confirm");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("trash"))
    }));
    assert_eq!(harness.downloads.trash_calls().len(), 2);
}
