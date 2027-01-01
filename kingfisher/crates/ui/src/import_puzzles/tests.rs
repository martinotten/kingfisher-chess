//! Tests of the puzzle import view wired to the app import flow.

#![allow(
    clippy::cognitive_complexity,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    clippy::too_many_lines,
    reason = "view tests drive complete import journeys with real clicks and flow updates"
)]

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use gpui::{Context, Entity, Modifiers, TestAppContext, VisualTestContext, px, size};
use kingfisher_app::allow_network::RequestError;
use kingfisher_app::import_puzzles::{
    ImportAction, ImportEffect, ImportEvent, ImportJob, ImportProgress, ImportPuzzlesError,
    ImportPuzzlesFlow, ImportPuzzlesPort, ImportRequest, ImportSummary, ImportTabPhase,
    ImportUpdate, InvalidLine, InvalidLineReason, ListDownload, ListJob, PuzzleListPort,
    PuzzleSource,
};
use kingfisher_app::run_jobs::Cancel;

use super::{ImportAccess, ImportPuzzlesEvent, ImportPuzzlesView};
use crate::apply_theme::{ThemeMode, ThemeSettings, apply_theme};
use crate::translate_text::Language;

struct NoPort;

impl ImportPuzzlesPort for NoPort {
    fn import_puzzles(&self, _job: ImportJob<'_>) -> Result<ImportSummary, ImportPuzzlesError> {
        Ok(ImportSummary::default())
    }
}

impl PuzzleListPort for NoPort {
    fn download(&self, _: ListJob) -> BoxFuture<'static, Result<(), ImportPuzzlesError>> {
        Box::pin(std::future::ready(Ok(())))
    }

    fn discard(&self, _: &Path) {}
}

struct Harness {
    flow: Rc<RefCell<ImportPuzzlesFlow>>,
    effects: Rc<RefCell<Vec<ImportEffect>>>,
    events: Rc<RefCell<Vec<ImportPuzzlesEvent>>>,
}

impl Harness {
    fn new() -> Self {
        Self {
            flow: Rc::new(RefCell::new(ImportPuzzlesFlow::new(
                Arc::new(NoPort),
                Arc::new(NoPort),
            ))),
            effects: Rc::new(RefCell::new(Vec::new())),
            events: Rc::new(RefCell::new(Vec::new())),
        }
    }

    fn access(&self) -> ImportAccess {
        let flow_reader = Rc::clone(&self.flow);
        let flow_writer = Rc::clone(&self.flow);
        let effects = Rc::clone(&self.effects);
        ImportAccess::new(
            move |_| Some(flow_reader.borrow().snapshot()),
            move |_, action, now| {
                let mut flow = flow_writer.borrow_mut();
                let produced = flow.apply(action, now);
                effects.borrow_mut().extend(produced);
                Some(flow.snapshot())
            },
        )
    }

    fn feed(&self, job: u64, update: ImportUpdate) {
        let mut flow = self.flow.borrow_mut();
        let produced = flow.apply(ImportAction::Update { job, update }, Duration::ZERO);
        self.effects.borrow_mut().extend(produced);
    }
}

fn request() -> ImportRequest {
    ImportRequest {
        source: PuzzleSource::File(PathBuf::from("/tmp/list.csv")),
        target: PathBuf::from("/tmp/new-puzzles.duckdb"),
    }
}

fn choose_paths(view: &mut ImportPuzzlesView, cx: &mut Context<ImportPuzzlesView>) {
    view.set_source(PathBuf::from("/tmp/list.csv"), cx);
    view.set_target(PathBuf::from("/tmp/new-puzzles.duckdb"), cx);
}

fn shown_percent(tree: &str) -> Option<f64> {
    let tree: serde_json::Value = serde_json::from_str(tree).ok()?;
    percent_below(&tree)
}

fn percent_below(node: &serde_json::Value) -> Option<f64> {
    match node {
        serde_json::Value::Object(fields) => fields
            .iter()
            .find_map(|(name, value)| value.as_f64().filter(|_| name == "numeric_value"))
            .or_else(|| fields.values().find_map(percent_below)),
        serde_json::Value::Array(items) => items.iter().find_map(percent_below),
        _ => None,
    }
}

fn open<'a>(
    cx: &'a mut TestAppContext,
    harness: &Harness,
) -> (Entity<ImportPuzzlesView>, &'a mut VisualTestContext) {
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::English.apply(cx);
    });
    let access = harness.access();
    let events = Rc::clone(&harness.events);
    let (view, visual) = cx.add_window_view(move |_, cx| {
        let mut view = ImportPuzzlesView::new(access, cx);
        view.set_event_handler(move |event, _| events.borrow_mut().push(event));
        view
    });
    visual.simulate_accessibility_activation();
    visual.update(|window, _| {
        window.refresh();
        window.activate_window();
    });
    visual.simulate_resize(size(px(520.0), px(700.0)));
    settle(&view, visual);
    (view, visual)
}

fn settle(view: &Entity<ImportPuzzlesView>, visual: &mut VisualTestContext) {
    for _ in 0..3 {
        visual.update(|window, _| window.refresh());
        let _ = view;
    }
}

fn a11y(visual: &mut VisualTestContext) -> String {
    visual.update(|window, _| window.refresh());
    visual
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("a11y tree")
}

fn click(visual: &mut VisualTestContext, id: &'static str) {
    let bounds = visual
        .debug_bounds(id)
        .unwrap_or_else(|| panic!("no bounds for {id}"));
    visual.simulate_click(bounds.center(), Modifiers::none());
}

#[gpui::test]
fn import_view_reports_choices_progress_mb_cancel_finish_and_errors(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (view, visual) = open(cx, &harness);
    let tree = a11y(visual);
    assert!(tree.contains("Get puzzles"));
    assert!(tree.contains("Choose list"));
    assert!(tree.contains("Choose database path"));
    click(visual, "import-choose-source");
    click(visual, "import-choose-target");
    assert_eq!(
        *harness.events.borrow(),
        vec![
            ImportPuzzlesEvent::ChooseSource,
            ImportPuzzlesEvent::ChooseTarget
        ]
    );
    view.update(visual, |view, cx| {
        choose_paths(view, cx);
    });
    settle(&view, visual);
    click(visual, "import-start");
    settle(&view, visual);
    assert!(matches!(
        harness.effects.borrow().as_slice(),
        [ImportEffect::Start { job: 1, .. }]
    ));
    let running = harness.flow.borrow().snapshot();
    assert_eq!(running.phase, ImportTabPhase::Importing);

    harness.feed(
        1,
        ImportUpdate::Progress(ImportProgress {
            bytes_read: 2 * 1024 * 1024,
            source_bytes: 8 * 1024 * 1024,
            puzzles: 12_000,
            invalid_lines: 1,
        }),
    );
    harness.feed(
        1,
        ImportUpdate::InvalidLine(InvalidLine {
            line: 7,
            reason: InvalidLineReason::IllegalMove,
        }),
    );
    view.update(visual, |view, cx| view.reload(cx));
    settle(&view, visual);
    let progress_tree = a11y(visual);
    assert!(progress_tree.contains("12,000 puzzles · 2.0 MB"));
    assert!(progress_tree.contains("Skipped invalid lines: 1"));

    click(visual, "import-cancel");
    settle(&view, visual);
    assert_eq!(
        harness.flow.borrow().snapshot().phase,
        ImportTabPhase::Cancelled
    );
    let cancelled = a11y(visual);
    assert!(cancelled.contains("Import cancelled"));

    click(visual, "import-start");
    settle(&view, visual);
    assert!(matches!(
        harness.effects.borrow().last(),
        Some(ImportEffect::Start { job: 2, .. })
    ));
    let summary = ImportSummary {
        bytes_read: 3 * 1024 * 1024,
        puzzles: 20,
        invalid_lines: 2,
    };
    harness.feed(
        2,
        ImportUpdate::InvalidLine(InvalidLine {
            line: 7,
            reason: InvalidLineReason::IllegalMove,
        }),
    );
    harness.feed(
        2,
        ImportUpdate::InvalidLine(InvalidLine {
            line: 8,
            reason: InvalidLineReason::BrokenFen,
        }),
    );
    harness.feed(2, ImportUpdate::Finished(Ok(summary)));
    view.update(visual, |view, cx| view.reload(cx));
    settle(&view, visual);
    assert_eq!(
        harness.effects.borrow().last(),
        Some(&ImportEffect::OpenDatabase(PathBuf::from(
            "/tmp/new-puzzles.duckdb"
        )))
    );
    assert_eq!(
        harness.flow.borrow().snapshot().phase,
        ImportTabPhase::Succeeded(summary)
    );
    let done = a11y(visual);
    assert!(done.contains("Imported 20 puzzles"));
    assert!(done.contains("Opening the new database with 20 puzzles"));
    assert!(done.contains("Line 7: A move is not legal."), "{done}");
    assert!(
        done.contains("Line 8: The board position is invalid."),
        "{done}"
    );
    assert!(!done.contains("Showing the first"), "all are listed");
    assert!(done.contains("Solve puzzles"), "{done}");
    assert!(done.contains("Import another list"), "{done}");
    assert!(visual.debug_bounds("import-start").is_none());
    click(visual, "import-solve");
    settle(&view, visual);
    assert_eq!(
        harness.events.borrow().last(),
        Some(&ImportPuzzlesEvent::SolvePuzzles)
    );

    click(visual, "import-another");
    settle(&view, visual);
    assert_eq!(harness.flow.borrow().snapshot().phase, ImportTabPhase::Idle);
    assert!(visual.debug_bounds("import-start").is_some());
    view.update(visual, |view, cx| {
        choose_paths(view, cx);
    });
    settle(&view, visual);
    click(visual, "import-start");
    settle(&view, visual);
    harness.feed(
        3,
        ImportUpdate::Finished(Err(ImportPuzzlesError::DiskFull(PathBuf::from(
            "/tmp/new-puzzles.duckdb",
        )))),
    );
    view.update(visual, |view, cx| view.reload(cx));
    settle(&view, visual);
    let failed = a11y(visual);
    assert!(failed.contains("The disk is full"));
    assert_eq!(failed.matches("Free disk space").count(), 1, "{failed}");
    assert!(matches!(
        harness.flow.borrow().snapshot().phase,
        ImportTabPhase::Failed(ImportPuzzlesError::DiskFull(_))
    ));

    visual.simulate_resize(size(px(900.0), px(700.0)));
    settle(&view, visual);
    let column = visual
        .debug_bounds("import-puzzles-view")
        .expect("centered column");
    assert!(f32::from(column.size.width) <= 560.0);
    let window = visual.debug_bounds("import-scroll").expect("import page");
    let left_gap = f32::from(column.origin.x) - f32::from(window.origin.x);
    let right_gap = f32::from(window.origin.x + window.size.width)
        - f32::from(column.origin.x + column.size.width);
    assert!(
        (left_gap - right_gap).abs() < 2.0,
        "{left_gap} vs {right_gap}"
    );
    for (row_id, button_id) in [
        ("import-picker-source", "import-choose-source"),
        ("import-picker-target", "import-choose-target"),
    ] {
        let row = visual.debug_bounds(row_id).expect("picker row");
        let button = visual.debug_bounds(button_id).expect("picker button");
        assert!(f32::from(button.size.width) < f32::from(row.size.width));
    }
    let start = visual.debug_bounds("import-start").expect("start button");
    assert!(f32::from(start.size.width) < f32::from(column.size.width));
}

#[test]
fn import_error_descriptions_cover_every_failure_in_both_languages() {
    let path = PathBuf::from("/tmp/puzzles.duckdb");
    let errors = [
        ImportPuzzlesError::InvalidTarget,
        ImportPuzzlesError::SourceNotFound(path.clone()),
        ImportPuzzlesError::SourceUnreadable(path.clone()),
        ImportPuzzlesError::DamagedSource(path.clone()),
        ImportPuzzlesError::NoPuzzles(path.clone()),
        ImportPuzzlesError::AlreadyExists(path.clone()),
        ImportPuzzlesError::MissingFolder(path.clone()),
        ImportPuzzlesError::ReadOnlyFolder(path.clone()),
        ImportPuzzlesError::DiskFull(path),
        ImportPuzzlesError::Cancelled,
        ImportPuzzlesError::DatabaseFailed("broken".into()),
    ];
    for language in [Language::English, Language::German] {
        for error in &errors {
            let problem = super::translate_errors::import_problem(language, error);
            assert!(!problem.message.is_empty());
            assert!(!problem.action.is_empty());
        }
    }
}

#[gpui::test]
fn import_view_controls_and_missing_snapshot_paths_are_safe(cx: &mut TestAppContext) {
    let flow = Rc::new(RefCell::new(ImportPuzzlesFlow::new(
        Arc::new(NoPort),
        Arc::new(NoPort),
    )));
    let reader = Rc::clone(&flow);
    let writer = Rc::clone(&flow);
    let access = ImportAccess::new(
        move |_| Some(reader.borrow().snapshot()),
        move |_, action, now| {
            let mut guard = writer.borrow_mut();
            guard.apply(action, now);
            Some(guard.snapshot())
        },
    );
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::English.apply(cx);
    });
    let (view, visual) = cx.add_window_view(move |_, cx| {
        let mut view = ImportPuzzlesView::new(access, cx);
        view.set_event_handler(|_, _| {});
        view
    });
    visual.simulate_accessibility_activation();
    visual.update(|window, _| {
        window.refresh();
        window.activate_window();
    });
    visual.simulate_resize(size(px(720.0), px(600.0)));
    settle(&view, visual);
    view.update(visual, |view, cx| {
        assert!(view.snapshot().is_some());
        view.start(cx);
        choose_paths(view, cx);
        view.start(cx);
        view.reload(cx);
    });
    visual.update(|window, cx| {
        view.update(cx, |view, cx| view.focus(window, cx));
    });
    settle(&view, visual);
    assert_eq!(flow.borrow().snapshot().phase, ImportTabPhase::Importing);
    assert_eq!(flow.borrow().snapshot().source, Some(request().source));
    let tree = a11y(visual);
    assert!(tree.contains("Get puzzles"));
}

#[gpui::test]
fn import_view_speaks_german_in_dark_theme_and_fits_narrow_windows(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (view, visual) = open(cx, &harness);
    view.update(visual, |view, cx| {
        choose_paths(view, cx);
    });
    visual.update(|_, cx| {
        Language::German.apply(cx);
        apply_theme(
            cx,
            ThemeSettings {
                mode: ThemeMode::Dark,
                ..ThemeSettings::default()
            },
            true,
        );
    });
    view.update(visual, |view, cx| view.reload(cx));
    settle(&view, visual);
    let tree = a11y(visual);
    assert!(tree.contains("Puzzles laden"));
    assert!(tree.contains("Liste wählen"));
    assert!(tree.contains("Import starten"));
    visual.simulate_resize(size(px(360.0), px(640.0)));
    settle(&view, visual);
    let bounds = visual
        .debug_bounds("import-puzzles-view")
        .expect("view bounds");
    assert!(f32::from(bounds.size.width) <= 360.0);
    // The form is still present after language and size changes.
    assert!(visual.debug_bounds("import-start").is_some());
    let _ = Cancel::new();
    let _ = ImportEvent::Progress(ImportProgress::default());
}

#[gpui::test]
fn a_download_shows_how_much_arrived_and_can_be_cancelled(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (view, visual) = open(cx, &harness);
    click(visual, "import-download");
    let asked = [ImportPuzzlesEvent::DownloadList];
    assert_eq!(*harness.events.borrow(), asked);
    let lichess = ImportRequest {
        source: PuzzleSource::Lichess,
        ..request()
    };
    let start = ImportAction::Start(lichess);
    harness.flow.borrow_mut().apply(start, Duration::ZERO);
    let mut shown = |total| {
        let arrived = ListDownload {
            received: 74 * 1024 * 1024,
            total,
        };
        harness.feed(1, ImportUpdate::Downloading(arrived));
        view.update(visual, |view, cx| view.reload(cx));
        a11y(visual)
    };
    let unknown = shown(None);
    assert!(unknown.contains("Downloading: 74.0 MB"), "{unknown}");
    assert_eq!(shown_percent(&unknown), Some(0.0));
    let known = shown(Some(296 * 1024 * 1024));
    assert!(known.contains("Downloading: 74.0 of 296.0 MB"), "{known}");
    assert_eq!(shown_percent(&known), Some(25.0));
    assert!(!known.contains("Skipped invalid lines"));

    click(visual, "import-cancel");
    settle(&view, visual);
    let form = a11y(visual);
    assert!(form.contains("Import cancelled"), "{form}");
    // The path belongs to the download, not to a list of the user's own.
    assert!(form.contains("Choose database path"), "{form}");
}

#[test]
fn a_failed_download_is_told_like_any_failed_request() {
    let offline = ImportPuzzlesError::Download(RequestError::Offline);
    let told = super::translate_errors::import_problem(Language::English, &offline);
    let request = crate::report_problem::request_problem(Language::English, &RequestError::Offline);
    assert_eq!(
        (told.message, told.action),
        (request.message, request.action)
    );
}

#[gpui::test]
fn a_shortened_list_of_invalid_lines_says_so(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (view, visual) = open(cx, &harness);
    let start = ImportAction::Start(request());
    harness.flow.borrow_mut().apply(start, Duration::ZERO);
    harness.feed(
        1,
        ImportUpdate::InvalidLine(InvalidLine {
            line: 7,
            reason: InvalidLineReason::IllegalMove,
        }),
    );
    let summary = ImportSummary {
        bytes_read: 1,
        puzzles: 20,
        invalid_lines: 3,
    };
    harness.feed(1, ImportUpdate::Finished(Ok(summary)));
    view.update(visual, |view, cx| view.reload(cx));
    settle(&view, visual);
    let tree = a11y(visual);
    assert!(tree.contains("Showing the first 1 of 3."), "{tree}");
}
