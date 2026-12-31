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
                bytes_total: 2,
                games: 2,
                damaged_games: 0,
                phase: ImportPhase::Sorting,
            },
            1.0,
        )
        .contains("index")
    );
    let mut state = ImportGamesState::default();
    let (generation, _) = state.begin(request(), Instant::now());
    state.apply_update(
        generation,
        ImportUpdate::Progress(ImportProgress {
            bytes_read: 100,
            bytes_total: 10_000,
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
    );
    timed.apply_update(
        timed_generation,
        ImportUpdate::Progress(ImportProgress {
            bytes_read: 100,
            bytes_total: 10_000,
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
    let (generation, _) = failed.begin(request(), Instant::now());
    failed.apply_update(
        generation,
        ImportUpdate::Finished(Err(ImportGamesError::Cancelled)),
    );
    view.update(visual, |view, cx| view.set_state(failed, cx));
    draw(visual);
    assert!(visual.debug_bounds("manage-import-error").is_some());
    assert!(!view.read_with(visual, |view, _| view.state().is_running()));
}

fn progress(bytes_read: u64, bytes_total: u64) -> ImportProgress {
    ImportProgress {
        bytes_read,
        bytes_total,
        games: 50,
        damaged_games: 0,
        phase: ImportPhase::Reading,
    }
}

#[test]
fn the_remaining_time_follows_the_bytes_still_unread() {
    let seconds = |read, total, elapsed| {
        remaining_time(progress(read, total), elapsed).map(|time| time.as_secs())
    };
    assert_eq!(seconds(100, 400, 5.0), Some(15));
    assert_eq!(seconds(400, 400, 5.0), None, "everything is read");
    assert_eq!(seconds(0, 400, 5.0), None, "nothing to measure yet");
    assert_eq!(seconds(100, 400, 0.0), None, "no time has passed");
    assert_eq!(seconds(100, 0, 5.0), None, "the size is unknown");
}

#[test]
fn durations_are_shown_in_seconds_and_minutes() {
    let shown = |seconds| format_duration(Language::English, Duration::from_secs(seconds));
    assert_eq!(shown(45), "45 s");
    assert_eq!(shown(125), "2 min 5 s");
}

#[test]
fn the_progress_bar_shows_the_share_of_the_bytes_read() {
    let started = Instant::now();
    let mut view = ImportGamesView::new();
    view.state.begin(request(), started);
    let after = |read, total| {
        view.progress_details(
            Language::English,
            progress(read, total),
            started + Duration::from_secs(5),
        )
    };
    let (details, fraction) = after(100, 400);
    assert_eq!(fraction, 0.25);
    assert!(details.contains("10 games/s"), "{details}");
    assert!(details.ends_with("about 15 s left"), "{details}");
    assert_eq!(after(100, 0).1, 0.0);
}
