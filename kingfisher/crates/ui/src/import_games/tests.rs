#![allow(
    clippy::cognitive_complexity,
    clippy::excessive_nesting,
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "tests walk user scenarios and assert several results in sequence"
)]

use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use kingfisher_app::import_games::{
    Damage, DamageKind, ImportGamesError, ImportGamesState, ImportPhase, ImportProgress,
    ImportRequest, ImportSummary, ImportUpdate,
};

use super::{ImportGamesEvent, ImportGamesView, format_duration, progress_text, remaining_time};
use crate::apply_theme::{ThemeSettings, apply_theme};
use crate::translate_text::Language;

fn request() -> ImportRequest {
    ImportRequest {
        database: PathBuf::from("/tmp/db/a.duckdb"),
        sources: Vec::new(),
    }
}

fn open(
    cx: &mut TestAppContext,
) -> (
    Entity<ImportGamesView>,
    Rc<std::cell::RefCell<Vec<ImportGamesEvent>>>,
    &mut VisualTestContext,
) {
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::English.apply(cx);
    });
    let events = Rc::new(std::cell::RefCell::new(Vec::new()));
    let sink = Rc::clone(&events);
    let (view, visual) = cx.add_window_view(move |_, _cx| {
        let mut view = ImportGamesView::new();
        view.set_event_handler(move |event, _| sink.borrow_mut().push(event));
        view
    });
    visual.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    visual.run_until_parked();
    (view, events, visual)
}

fn draw(visual: &mut VisualTestContext) {
    visual.update(|window, cx| {
        window.draw(cx).clear(cx);
        window.refresh();
    });
    visual.run_until_parked();
}

#[gpui::test]
async fn import_view_renders_running_summary_damage_cancel_and_error(cx: &mut TestAppContext) {
    let (view, events, visual) = open(cx);
    assert!(view.read_with(visual, |view, _| !view.is_running()));
    assert!(!view.read_with(visual, |view, _| view.state().is_running()));
    assert!(!ImportGamesView::default().is_running());
    assert!(
        progress_text(
            Language::English,
            ImportProgress {
                bytes_read: 1,
                games: 2,
                damaged_games: 0,
                phase: ImportPhase::Sorting,
            },
            1.0,
        )
        .contains("index")
    );
    let mut state = ImportGamesState::default();
    let (generation, _) = state.begin(request(), Instant::now(), None);
    state.apply_update(
        generation,
        ImportUpdate::Progress(ImportProgress {
            bytes_read: 100,
            games: 10,
            damaged_games: 1,
            phase: ImportPhase::Reading,
        }),
    );
    view.update(visual, |view, cx| view.set_state(state.clone(), cx));
    draw(visual);
    assert!(visual.debug_bounds("manage-import-progress").is_some());
    let started = visual.update(|_, cx| cx.background_executor().now() - Duration::from_secs(5));
    let mut timed = ImportGamesState::default();
    let (timed_generation, _) = timed.begin(
        ImportRequest {
            database: PathBuf::from("/tmp/db/a.duckdb"),
            sources: vec![PathBuf::from("/tmp/a.pgn")],
        },
        started,
        Some(10_000),
    );
    timed.apply_update(
        timed_generation,
        ImportUpdate::Progress(ImportProgress {
            bytes_read: 100,
            games: 10,
            damaged_games: 1,
            phase: ImportPhase::Reading,
        }),
    );
    view.update(visual, |view, cx| view.set_state(timed.clone(), cx));
    draw(visual);
    let progress = visual
        .debug_bounds("manage-import-progress")
        .expect("progress row");
    let cancel = visual.debug_bounds("manage-cancel-import").expect("cancel");
    assert!(cancel.size.width < progress.size.width / 2.0);
    assert!(cancel.origin.x > progress.origin.x);
    visual.simulate_click(cancel.center(), Modifiers::none());
    assert_eq!(events.borrow().last(), Some(&ImportGamesEvent::Cancel));
    for (game, kind) in [
        (1, DamageKind::InvalidFen),
        (2, DamageKind::UnsupportedVariant),
        (3, DamageKind::IllegalMove),
        (4, DamageKind::UnterminatedComment),
        (5, DamageKind::TooLarge),
    ] {
        state.apply_update(
            generation,
            ImportUpdate::Damaged(Damage {
                source: PathBuf::from("/tmp/a.pgn"),
                game,
                byte_offset: 10,
                kind,
            }),
        );
    }
    state.apply_update(
        generation,
        ImportUpdate::Finished(Ok(ImportSummary {
            bytes_read: 100,
            games: 10,
            skipped_games: 1,
            damaged_games: 5,
        })),
    );
    view.update(visual, |view, cx| view.set_state(state.clone(), cx));
    draw(visual);
    assert!(visual.debug_bounds("manage-import-summary").is_some());
    let mut failed = ImportGamesState::default();
    let (generation, _) = failed.begin(request(), Instant::now(), None);
    failed.apply_update(
        generation,
        ImportUpdate::Finished(Err(ImportGamesError::Cancelled)),
    );
    view.update(visual, |view, cx| view.set_state(failed, cx));
    draw(visual);
    assert!(visual.debug_bounds("manage-import-error").is_some());
    assert!(!view.read_with(visual, |view, _| view.state().is_running()));
}

#[test]
fn import_remaining_time_and_duration_cover_branches() {
    let progress = ImportProgress {
        bytes_read: 100,
        games: 2,
        damaged_games: 0,
        phase: ImportPhase::Sorting,
    };
    assert!(remaining_time(None, progress, 1.0, 2.0).is_none());
    assert!(remaining_time(Some(100), progress, 1.0, 2.0).is_none());
    assert!(remaining_time(Some(200), progress, 1.0, 0.0).is_none());
    assert!(remaining_time(Some(200), progress, 1.0, 2.0).is_some());
    assert!(format_duration(Language::English, Duration::from_secs(45)).contains("45"));
    assert!(format_duration(Language::English, Duration::from_secs(125)).contains("2"));
}

#[test]
fn rebuilt_import_view_reads_elapsed_and_total_bytes_from_state() {
    let started = Instant::now() - Duration::from_secs(5);
    let now = started + Duration::from_secs(5);
    let mut state = ImportGamesState::default();
    let request = ImportRequest {
        database: PathBuf::from("/tmp/db/a.duckdb"),
        sources: vec![PathBuf::from("/tmp/a.pgn")],
    };
    let (generation, _) = state.begin(request.clone(), started, Some(10_000));
    let progress = ImportProgress {
        bytes_read: 100,
        games: 50,
        damaged_games: 0,
        phase: ImportPhase::Reading,
    };
    state.apply_update(generation, ImportUpdate::Progress(progress));
    let mut first = ImportGamesView::new();
    let mut rebuilt = ImportGamesView::new();
    first.state = state.clone();
    rebuilt.state = state;
    let (first_details, first_fraction) = first.progress_details(Language::English, progress, now);
    let (rebuilt_details, rebuilt_fraction) =
        rebuilt.progress_details(Language::English, progress, now);
    assert_eq!(first_details, rebuilt_details);
    assert_eq!(first_fraction, rebuilt_fraction);
    assert!(rebuilt_details.contains("10"), "{rebuilt_details}");
    assert!(rebuilt_details.contains(" · "), "{rebuilt_details}");
    assert!((rebuilt_fraction - 0.01).abs() < f32::EPSILON * 100.0);
    let mut zero = ImportGamesState::default();
    let (zero_generation, _) = zero.begin(request, started, Some(0));
    zero.apply_update(zero_generation, ImportUpdate::Progress(progress));
    let mut zero_view = ImportGamesView::new();
    zero_view.state = zero;
    let (_, zero_fraction) = zero_view.progress_details(Language::English, progress, now);
    assert_eq!(zero_fraction, 0.0);
}
