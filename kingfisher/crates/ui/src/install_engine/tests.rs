#![allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "UI tests drive several states through real key and mouse events"
)]

use std::sync::{Arc, Mutex};

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use kingfisher_app::install_engine::{EngineEntry, InstalledEngine, InstalledEngines};
use kingfisher_app::run_engine::{EngineBinary, EngineDescription, EngineOption, OptionValue};

use super::*;
use crate::apply_theme::{ThemeSettings, apply_theme};
use crate::report_problem::Problem;
use crate::translate_text::Language;

fn draw(visual: &mut VisualTestContext) {
    visual.update(|window, cx| {
        window.draw(cx).clear(cx);
        window.refresh();
    });
    visual.run_until_parked();
}

fn a11y(visual: &mut VisualTestContext) -> String {
    visual.update(|window, _| window.refresh());
    visual
        .update(|window, _| window.debug_a11y_tree_json())
        .unwrap_or_default()
}

fn described() -> InstalledEngine {
    let mut engines = InstalledEngines::default();
    let description = EngineDescription {
        name: "Stockfish".to_owned(),
        author: "Author".to_owned(),
        options: vec![
            EngineOption::Spin {
                name: "MultiPV".to_owned(),
                default: 1,
                min: 1,
                max: 5,
            },
            EngineOption::Spin {
                name: "Hash".to_owned(),
                default: 16,
                min: 1,
                max: 256,
            },
            EngineOption::Spin {
                name: "Threads".to_owned(),
                default: 1,
                min: 1,
                max: 64,
            },
            EngineOption::Check {
                name: "UCI_ShowWDL".to_owned(),
                default: true,
            },
            EngineOption::Combo {
                name: "Style".to_owned(),
                default: "Solid".to_owned(),
                choices: vec!["Solid".to_owned(), "Sharp".to_owned()],
            },
            EngineOption::String {
                name: "Book".to_owned(),
                default: "book.bin".to_owned(),
            },
            EngineOption::String {
                name: "Empty".to_owned(),
                default: String::new(),
            },
            EngineOption::Button {
                name: "Clear Hash".to_owned(),
            },
        ],
    };
    engines
        .add_described(EngineBinary::new("/engines/stockfish"), &description)
        .expect("engine")
}

fn configured() -> InstalledEngine {
    let mut engines = InstalledEngines::default();
    let engine = engines
        .add_described(
            EngineBinary::new("/engines/stockfish"),
            &EngineDescription {
                name: "Stockfish".to_owned(),
                author: "Author".to_owned(),
                options: described().options().to_vec(),
            },
        )
        .expect("engine");
    engines
        .set_option(
            engine.id(),
            OptionValue::Spin {
                name: "Hash".to_owned(),
                value: 64,
            },
        )
        .expect("hash");
    engines
        .set_option(
            engine.id(),
            OptionValue::Check {
                name: "UCI_ShowWDL".to_owned(),
                value: false,
            },
        )
        .expect("check");
    engines.entries()[0].clone()
}

fn entry(index: usize) -> EngineEntry {
    EngineEntry {
        name: format!("Engine {index}"),
        version: if index == 0 {
            "17".to_owned()
        } else {
            String::new()
        },
        os: "linux".to_owned(),
        bmi2: false,
        image: None,
        download_url: "https://example.test/a".to_owned(),
        path: "engine".to_owned(),
        elo: (index == 0).then_some(3600),
        download_size: Some(if index == 0 { 2_000_000 } else { 512 }),
        checksum: None,
    }
}

fn state(engine: InstalledEngine, missing: bool) -> InstallEngineState {
    InstallEngineState {
        engines: vec![EngineRow { engine, missing }],
        network_allowed: true,
        catalogue: CatalogueView::default(),
        download: None,
        failure: None,
        notice: None,
    }
}

fn open_view(
    cx: &mut TestAppContext,
    initial: InstallEngineState,
) -> (
    Entity<InstallEngineView>,
    &mut VisualTestContext,
    Arc<Mutex<Vec<InstallEngineEvent>>>,
) {
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::English.apply(cx);
    });
    let events = Arc::new(Mutex::new(Vec::new()));
    let handler = Arc::clone(&events);
    let (view, visual) = cx.add_window_view(|_, cx| {
        let mut view = InstallEngineView::new(cx);
        view.set_event_handler(move |event, _| {
            handler.lock().expect("events").push(event);
        });
        view.set_state(initial, cx);
        view
    });
    visual.simulate_accessibility_activation();
    visual.simulate_resize(gpui::size(gpui::px(1200.0), gpui::px(1600.0)));
    draw(visual);
    (view, visual, events)
}

fn click(visual: &mut VisualTestContext, id: &str) {
    draw(visual);
    let id: &'static str = Box::leak(id.to_owned().into_boxed_str());
    let bounds = visual
        .debug_bounds(id)
        .unwrap_or_else(|| panic!("missing bounds {id}"));
    visual.simulate_click(bounds.center(), Modifiers::none());
    visual.run_until_parked();
}

#[gpui::test]
async fn engine_rows_select_rename_add_refresh_and_remove_with_question(cx: &mut TestAppContext) {
    let engine = described();
    let id = engine.id().clone();
    let (view, visual, events) = open_view(cx, state(engine, false));
    draw(visual);
    assert!(visual.debug_bounds("engines-page").is_some());
    let row_id: &'static str = Box::leak(format!("engine-row-{}", id.as_str()).into_boxed_str());
    assert!(visual.debug_bounds(row_id).is_some());
    click(visual, "engine-add");
    assert_eq!(
        events.lock().expect("events").last(),
        Some(&InstallEngineEvent::AddFromFile)
    );
    click(visual, "engine-refresh");
    assert_eq!(
        events.lock().expect("events").last(),
        Some(&InstallEngineEvent::Refresh)
    );
    // Rename via the name field.
    click(visual, "engine-name-field");
    visual.simulate_keystrokes("ctrl-a");
    visual.simulate_input("New Name");
    visual.simulate_keystrokes("enter");
    visual.run_until_parked();
    assert_eq!(
        events.lock().expect("events").last(),
        Some(&InstallEngineEvent::Rename {
            id: id.clone(),
            name: "New Name".to_owned()
        })
    );
    // Remove asks first; cancel keeps the engine, confirm emits Remove.
    click(visual, "engine-remove");
    draw(visual);
    assert!(visual.debug_bounds("engines-dialog").is_some());
    click(visual, "engine-remove-cancel");
    assert!(view.read_with(visual, |view, _| view.remove_target.is_none()));
    click(visual, "engine-remove");
    click(visual, "engine-remove-confirm");
    assert_eq!(
        events.lock().expect("events").last(),
        Some(&InstallEngineEvent::Remove(id.clone()))
    );
    assert_eq!(
        view.read_with(visual, |view, _| view.selected().cloned()),
        Some(id)
    );
}

#[gpui::test]
async fn options_cover_all_uci_types_defaults_reset_and_button(cx: &mut TestAppContext) {
    let engine = configured();
    let id = engine.id().clone();
    let (view, visual, events) = open_view(cx, state(engine, false));
    draw(visual);
    assert!(visual.debug_bounds("engine-lines-hash-threads").is_some());
    // Reset controls exist for modified options.
    click(visual, "engine-option-reset-hash");
    assert_eq!(
        events.lock().expect("events").last(),
        Some(&InstallEngineEvent::ResetOption {
            id: id.clone(),
            name: "Hash".to_owned()
        })
    );
    click(visual, "engine-reset");
    assert_eq!(
        events.lock().expect("events").last(),
        Some(&InstallEngineEvent::ResetOptions(id.clone()))
    );
    // Spin increment and decrement.
    click(visual, "engine-option-spin-inc-hash");
    assert!(matches!(
        events.lock().expect("events").last(),
        Some(InstallEngineEvent::SetOption {
            value: OptionValue::Spin { name, value: 65 },
            ..
        }) if name == "Hash"
    ));
    click(visual, "engine-option-spin-dec-hash");
    assert!(matches!(
        events.lock().expect("events").last(),
        Some(InstallEngineEvent::SetOption {
            value: OptionValue::Spin { name, value: 63 },
            ..
        }) if name == "Hash"
    ));
    // Checkbox toggles.
    click(visual, "engine-option-check-uci-showwdl");
    assert!(matches!(
        events.lock().expect("events").last(),
        Some(InstallEngineEvent::SetOption {
            value: OptionValue::Check { name, value: true },
            ..
        }) if name == "UCI_ShowWDL"
    ));
    // Combo choices select a value.
    click(visual, "engine-option-combo-style-sharp");
    assert!(matches!(
        events.lock().expect("events").last(),
        Some(InstallEngineEvent::SetOption {
            value: OptionValue::Combo { name, value },
            ..
        }) if name == "Style" && value == "Sharp"
    ));
    // Button option emits PressButton.
    click(visual, "engine-button-clear-hash");
    assert_eq!(
        events.lock().expect("events").last(),
        Some(&InstallEngineEvent::PressButton {
            id: id.clone(),
            name: "Clear Hash".to_owned()
        })
    );
    // String option edits through the dialog.
    click(visual, "engine-option-edit-book");
    draw(visual);
    assert!(visual.debug_bounds("engine-edit-field").is_some());
    click(visual, "engine-edit-field");
    visual.simulate_keystrokes("ctrl-a");
    visual.simulate_input("new.bin");
    visual.run_until_parked();
    click(visual, "engine-edit-save");
    assert_eq!(
        events.lock().expect("events").last(),
        Some(&InstallEngineEvent::SetOption {
            id: id.clone(),
            value: OptionValue::String {
                name: "Book".to_owned(),
                value: "new.bin".to_owned()
            }
        })
    );
    // Submitting the edit field with Enter emits the option value too.
    click(visual, "engine-option-edit-book");
    click(visual, "engine-edit-field");
    visual.simulate_keystrokes("ctrl-a");
    visual.simulate_input("entered.bin");
    visual.simulate_keystrokes("enter");
    visual.run_until_parked();
    assert_eq!(
        events.lock().expect("events").last(),
        Some(&InstallEngineEvent::SetOption {
            id: id.clone(),
            value: OptionValue::String {
                name: "Book".to_owned(),
                value: "entered.bin".to_owned()
            }
        })
    );
    // Edit cancel closes without an event.
    click(visual, "engine-option-edit-book");
    click(visual, "engine-edit-cancel");
    assert!(view.read_with(visual, |view, _| view.edit_target.is_none()));
    // A second engine can be selected through its row and updates the name field.
    let mut engines = InstalledEngines::default();
    let edge = engines
        .add_described(
            EngineBinary::new("/engines/edge"),
            &EngineDescription {
                name: "Edge Engine".to_owned(),
                author: "Author".to_owned(),
                options: vec![
                    EngineOption::Check {
                        name: "Quiet".to_owned(),
                        default: false,
                    },
                    EngineOption::Spin {
                        name: "A--B  C!!".to_owned(),
                        default: 1,
                        min: 1,
                        max: 2,
                    },
                ],
            },
        )
        .expect("edge");
    let edge_id = edge.id().clone();
    let mut two = state(described(), false);
    two.engines.push(EngineRow {
        engine: edge,
        missing: true,
    });
    view.update(visual, |view, cx| view.set_state(two, cx));
    draw(visual);
    let edge_row: &'static str =
        Box::leak(format!("engine-row-{}", edge_id.as_str()).into_boxed_str());
    click(visual, edge_row);
    assert_eq!(
        view.read_with(visual, |view, _| view.selected().cloned()),
        Some(edge_id)
    );
    assert_eq!(
        view.read_with(visual, |view, cx| view.name_input.read(cx).text()),
        "Edge Engine"
    );
    // Handlers and actions without a selection are safe.
    view.update(visual, |view, cx| {
        view.handler = None;
        view.emit(InstallEngineEvent::Refresh, cx);
        view.set_state(InstallEngineState::default(), cx);
        view.submit_name_text("Ignored".to_owned(), cx);
        view.confirm_remove(cx);
        view.submit_edit_text("Ignored".to_owned(), cx);
    });
    assert_eq!(
        events.lock().expect("events").last(),
        Some(&InstallEngineEvent::SetOption {
            id,
            value: OptionValue::String {
                name: "Book".to_owned(),
                value: "entered.bin".to_owned()
            }
        })
    );
}

#[gpui::test]
async fn catalogue_entries_without_meta_and_empty_version_render(cx: &mut TestAppContext) {
    let mut bare = entry(0);
    bare.name = "Bare".to_owned();
    bare.version = String::new();
    bare.elo = None;
    bare.download_size = None;
    let mut initial = state(described(), false);
    initial.catalogue.entries = vec![bare];
    initial.catalogue.loaded = true;
    let (view, visual, events) = open_view(cx, initial);
    draw(visual);
    assert!(visual.debug_bounds("engine-catalogue-entry-0").is_some());
    click(visual, "engine-download-0");
    assert_eq!(
        events.lock().expect("events").last(),
        Some(&InstallEngineEvent::Download(0))
    );
    assert!(view.read_with(visual, |view, _| view.state().catalogue.loaded));
}

#[gpui::test]
async fn missing_program_empty_states_and_disabled_edges_render(cx: &mut TestAppContext) {
    let engine = described();
    let mut missing = state(engine, true);
    missing.notice = Some("Ready".to_owned());
    let (view, visual, events) = open_view(cx, missing);
    draw(visual);
    assert!(visual.debug_bounds("engine-missing").is_some());
    assert!(visual.debug_bounds("engine-notice").is_some());
    // There is nothing to undo while an option has its default.
    let reset = visual.debug_bounds("engine-option-reset-uci-showwdl");
    assert!(reset.is_none());
    assert!(events.lock().expect("events").is_empty());
    // Empty engine list and detail.
    view.update(visual, |view, cx| {
        view.set_state(InstallEngineState::default(), cx);
    });
    draw(visual);
    assert!(visual.debug_bounds("engines-empty").is_some());
    assert!(visual.debug_bounds("engine-detail-empty").is_some());
    assert!(visual.debug_bounds("engine-catalogue-empty").is_none());
    // State with no options hides option groups and shows empty text.
    let mut bare = InstalledEngines::default();
    let simple = bare
        .add(EngineBinary::new("/engines/bare"), "Bare")
        .expect("simple");
    let mut bare_state = state(simple, false);
    bare_state.catalogue.loaded = true;
    bare_state.catalogue.entries.clear();
    view.update(visual, |view, cx| view.set_state(bare_state, cx));
    draw(visual);
    assert!(visual.debug_bounds("engine-options-empty").is_some());
    assert!(visual.debug_bounds("engine-catalogue-empty").is_some());
    // Deliberate failure and commands.
    let mut failed = state(described(), false);
    failed.failure = Some(Problem::new("Broken engine", "Try again."));
    failed.catalogue.failure = Some(Problem::new("Offline", "Try again."));
    failed.catalogue.loading = true;
    failed.download = Some(DownloadView {
        name: "Stockfish".to_owned(),
        received: 512,
        total: None,
        active: true,
        failure: Some(Problem::new("Download failed", "Try again.")),
        message: None,
    });
    view.update(visual, |view, cx| view.set_state(failed, cx));
    draw(visual);
    assert!(visual.debug_bounds("engine-failure").is_some());
    assert!(visual.debug_bounds("engine-catalogue-failure").is_some());
    assert!(visual.debug_bounds("engine-catalogue-loading").is_some());
    let commands = view.read_with(visual, |view, cx| view.commands(Language::current(cx)));
    assert_eq!(commands.len(), 4);
    assert!(
        commands
            .iter()
            .any(|command| command.id == InstallEngineCommandId::CancelDownload && command.enabled)
    );
}

#[gpui::test]
async fn catalogue_respects_permission_lists_downloads_progress_and_cancel(
    cx: &mut TestAppContext,
) {
    let mut initial = state(described(), false);
    initial.network_allowed = false;
    let (view, visual, events) = open_view(cx, initial);
    draw(visual);
    assert!(visual.debug_bounds("engine-network-disabled").is_some());
    click(visual, "engine-catalogue-load");
    assert!(events.lock().expect("events").is_empty());
    // Toggle permission through the checkbox.
    click(visual, "engine-network-allowed");
    assert_eq!(
        events.lock().expect("events").last(),
        Some(&InstallEngineEvent::SetNetworkAllowed(true))
    );
    let mut allowed = state(described(), false);
    allowed.network_allowed = true;
    allowed.catalogue.entries = vec![entry(0), entry(1)];
    allowed.catalogue.loaded = true;
    view.update(visual, |view, cx| view.set_state(allowed, cx));
    draw(visual);
    click(visual, "engine-catalogue-load");
    assert_eq!(
        events.lock().expect("events").last(),
        Some(&InstallEngineEvent::LoadCatalogue)
    );
    click(visual, "engine-download-0");
    assert_eq!(
        events.lock().expect("events").last(),
        Some(&InstallEngineEvent::Download(0))
    );
    click(visual, "engine-download-1");
    assert_eq!(
        events.lock().expect("events").last(),
        Some(&InstallEngineEvent::Download(1))
    );
    let mut active = state(described(), false);
    active.catalogue.entries = vec![entry(0), entry(1)];
    active.catalogue.loaded = true;
    active.download = Some(DownloadView::active("Engine 0".to_owned(), Some(2_000_000)));
    active.download.as_mut().expect("download").received = 1_000_000;
    view.update(visual, |view, cx| view.set_state(active, cx));
    draw(visual);
    assert!(visual.debug_bounds("engine-download-progress").is_some());
    click(visual, "engine-download-cancel");
    assert_eq!(
        events.lock().expect("events").last(),
        Some(&InstallEngineEvent::CancelDownload)
    );
    let mut done = state(described(), false);
    done.catalogue.entries = vec![entry(0)];
    done.catalogue.loaded = true;
    done.download = Some(DownloadView {
        name: "Engine 0".to_owned(),
        received: 5,
        total: Some(10),
        active: false,
        failure: None,
        message: Some("Downloaded".to_owned()),
    });
    view.update(visual, |view, cx| view.set_state(done, cx));
    draw(visual);
    assert!(visual.debug_bounds("engine-download-result").is_some());
    assert_eq!(
        view.read_with(visual, |view, _| view
            .state()
            .download
            .as_ref()
            .map(|d| d.fraction())),
        Some(0.5)
    );
    // Cancelled catalogue and download failures are visible states.
    let mut failed = state(described(), false);
    failed.catalogue.failure = Some(Problem::new("Offline", "Retry."));
    failed.download = Some(DownloadView {
        name: "Engine 0".to_owned(),
        received: 0,
        total: Some(0),
        active: false,
        failure: Some(Problem::new("No archive", "Check folder.")),
        message: None,
    });
    view.update(visual, |view, cx| view.set_state(failed, cx));
    draw(visual);
    assert!(visual.debug_bounds("engine-download-failure").is_some());
    // Switching state to another engine updates the selection and name field.
    let mut other = InstalledEngines::default();
    let second = other
        .add(EngineBinary::new("/engines/other"), "Other")
        .expect("other");
    let second_id = second.id().clone();
    view.update(visual, |view, cx| {
        view.set_state(state(second, false), cx);
    });
    assert_eq!(
        view.read_with(visual, |view, _| view.selected().cloned()),
        Some(second_id)
    );
    assert_eq!(
        view.read_with(visual, |view, cx| view.name_input.read(cx).text()),
        "Other"
    );
}

#[gpui::test]
async fn catalogue_marks_installed_engines_and_switches_load_to_reload(cx: &mut TestAppContext) {
    let mut initial = state(described(), false);
    initial.catalogue.entries = vec![entry(0), entry(1)];
    initial.catalogue.installed = vec![true, false];
    initial.catalogue.loaded = false;
    let (view, visual, events) = open_view(cx, initial);
    draw(visual);
    let tree = a11y(visual);
    assert!(tree.contains("Installed"), "{tree}");
    assert!(tree.contains("Load catalogue"), "{tree}");
    click(visual, "engine-download-0");
    assert!(events.lock().expect("events").is_empty());
    click(visual, "engine-download-1");
    assert_eq!(
        events.lock().expect("events").last(),
        Some(&InstallEngineEvent::Download(1))
    );
    view.update(visual, |view, cx| {
        let mut state = view.state().clone();
        state.catalogue.loaded = true;
        view.set_state(state, cx);
    });
    draw(visual);
    let tree = a11y(visual);
    assert!(tree.contains("Reload"), "{tree}");
    assert!(!tree.contains("Load catalogue"), "{tree}");
    let command_name = view.read_with(visual, |view, cx| {
        view.commands(Language::current(cx))
            .into_iter()
            .find(|command| command.id == InstallEngineCommandId::LoadCatalogue)
            .map(|command| command.name)
    });
    assert_eq!(command_name, Some("Reload"));
    events.lock().expect("events").clear();
    click(visual, "engine-catalogue-load");
    assert_eq!(
        events.lock().expect("events").last(),
        Some(&InstallEngineEvent::LoadCatalogue)
    );
}

#[gpui::test]
async fn reset_all_is_right_aligned_natural_width_and_hidden_without_options(
    cx: &mut TestAppContext,
) {
    let (view, visual, _events) = open_view(cx, state(configured(), false));
    draw(visual);
    let section = visual
        .debug_bounds("engine-options")
        .expect("options section");
    let reset = visual.debug_bounds("engine-reset").expect("reset button");
    assert!(f32::from(reset.size.width) < f32::from(section.size.width));
    let reset_right = f32::from(reset.origin.x + reset.size.width);
    let section_right = f32::from(section.origin.x + section.size.width);
    assert!(
        (reset_right - section_right).abs() <= 1.0,
        "reset right {reset_right} vs section right {section_right}"
    );
    assert!(
        f32::from(reset.origin.x) > f32::from(section.origin.x),
        "reset should not span the section"
    );

    let mut installed = InstalledEngines::default();
    let plain = installed
        .add(EngineBinary::new("/engines/plain"), "Plain")
        .expect("plain engine");
    view.update(visual, |view, cx| {
        view.set_state(state(plain, false), cx);
    });
    draw(visual);
    assert!(visual.debug_bounds("engine-options-empty").is_some());
    assert!(visual.debug_bounds("engine-reset").is_none());
}

/// The number events since the last call.
fn numbers(events: &Mutex<Vec<InstallEngineEvent>>) -> Vec<(String, i64)> {
    let taken = std::mem::take(&mut *events.lock().expect("events"));
    let number = |event| match event {
        InstallEngineEvent::SetOption {
            value: OptionValue::Spin { name, value },
            ..
        } => Some((name, value)),
        _ => None,
    };
    taken.into_iter().filter_map(number).collect()
}

fn shown_number(
    view: &Entity<InstallEngineView>,
    visual: &mut VisualTestContext,
    name: &str,
) -> String {
    draw(visual);
    view.read_with(visual, |view, cx| {
        let field = view.number_field(name).expect("field");
        field.input.read(cx).text()
    })
}

#[gpui::test]
async fn numbers_are_typed_and_stay_within_their_limits(cx: &mut TestAppContext) {
    let (view, visual, events) = open_view(cx, state(configured(), false));
    visual.update(|window, _| window.activate_window());
    assert_eq!(shown_number(&view, visual, "Hash"), "64");
    let hash = |value| vec![("Hash".to_owned(), value)];

    // Typing replaces the old number, and Enter confirms it.
    click(visual, "engine-option-spin-value-hash");
    draw(visual);
    visual.simulate_input("128");
    assert!(numbers(&events).is_empty(), "nothing is sent while typing");
    visual.simulate_keystrokes("enter");
    visual.run_until_parked();
    assert_eq!(numbers(&events), hash(128));

    // Leaving the field confirms too, once, and the limit holds.
    visual.simulate_keystrokes("ctrl-a");
    visual.simulate_input("99999");
    click(visual, "engine-option-spin-value-threads");
    draw(visual);
    assert_eq!(numbers(&events), hash(256));
    draw(visual);
    assert!(numbers(&events).is_empty());

    // What is no number changes nothing.
    visual.simulate_input("many");
    visual.simulate_keystrokes("enter");
    visual.run_until_parked();
    assert!(numbers(&events).is_empty());
    assert_eq!(shown_number(&view, visual, "Threads"), "1");
}

#[gpui::test]
async fn numbers_step_from_what_was_typed_and_escape_gives_it_up(cx: &mut TestAppContext) {
    let (view, visual, events) = open_view(cx, state(configured(), false));
    visual.update(|window, _| window.activate_window());
    let hash = |value| ("Hash".to_owned(), value);
    click(visual, "engine-option-spin-value-hash");
    draw(visual);
    visual.simulate_input("100");
    visual.simulate_keystrokes("up");
    assert_eq!(numbers(&events), [hash(101)]);
    // The engine kept its 64, so the next step starts there.
    visual.simulate_keystrokes("down");
    assert_eq!(numbers(&events), [hash(63)]);
    visual.simulate_keystrokes("ctrl-a");
    visual.simulate_input("7");
    visual.simulate_keystrokes("escape");
    draw(visual);
    assert!(numbers(&events).is_empty());

    // The engine says how much it really uses, and the field follows.
    view.update(visual, |view, cx| {
        view.set_state(state(configured(), false), cx);
    });
    assert_eq!(shown_number(&view, visual, "Hash"), "64");
}
