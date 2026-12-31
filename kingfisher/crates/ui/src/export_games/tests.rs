#![allow(
    clippy::cognitive_complexity,
    clippy::excessive_nesting,
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "tests walk user scenarios and assert several results in sequence"
)]

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use kingfisher_app::export_games::{
    ExportGamesError, ExportGamesState, ExportProgress, ExportRequest, ExportSelection,
    ExportSummary, ExportUpdate,
};

use super::{ExportGamesEvent, ExportGamesView, format_bytes};
use crate::apply_theme::{ThemeSettings, apply_theme};
use crate::translate_text::Language;

fn request() -> ExportRequest {
    ExportRequest {
        database: PathBuf::from("/tmp/db/a.duckdb"),
        target: PathBuf::from("/tmp/a.pgn"),
        selection: ExportSelection::All,
    }
}

fn open(
    cx: &mut TestAppContext,
) -> (
    Entity<ExportGamesView>,
    Rc<std::cell::RefCell<Vec<ExportGamesEvent>>>,
    &mut VisualTestContext,
) {
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::English.apply(cx);
    });
    let events = Rc::new(std::cell::RefCell::new(Vec::new()));
    let sink = Rc::clone(&events);
    let (view, visual) = cx.add_window_view(move |_, _cx| {
        let mut view = ExportGamesView::new();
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
async fn export_view_renders_running_done_cancel_and_error(cx: &mut TestAppContext) {
    let (view, events, visual) = open(cx);
    assert!(!view.read_with(visual, |view, _| view.is_running()));
    assert!(!view.read_with(visual, |view, _| view.state().is_running()));
    assert!(!ExportGamesView::default().is_running());
    let mut state = ExportGamesState::default();
    let (generation, _) = state.begin(request());
    state.apply_update(
        generation,
        ExportUpdate::Progress(ExportProgress {
            games: 4,
            bytes: 512,
        }),
    );
    view.update(visual, |view, cx| view.set_state(state.clone(), cx));
    draw(visual);
    assert!(visual.debug_bounds("manage-export-progress").is_some());
    let cancel = visual.debug_bounds("manage-cancel-export").expect("cancel");
    visual.simulate_click(cancel.center(), Modifiers::none());
    assert_eq!(events.borrow().last(), Some(&ExportGamesEvent::Cancel));
    state.apply_update(
        generation,
        ExportUpdate::Finished(Ok(ExportSummary {
            games: 4,
            bytes: 4096,
        })),
    );
    view.update(visual, |view, cx| view.set_state(state.clone(), cx));
    draw(visual);
    assert!(visual.debug_bounds("manage-export-done").is_some());
    let mut failed = ExportGamesState::default();
    let (generation, _) = failed.begin(request());
    failed.apply_update(
        generation,
        ExportUpdate::Finished(Err(ExportGamesError::Cancelled)),
    );
    view.update(visual, |view, cx| view.set_state(failed, cx));
    draw(visual);
    assert!(visual.debug_bounds("manage-export-error").is_some());
    assert!(!view.read_with(visual, |view, _| view.is_running()));
}

#[test]
fn export_bytes_format_units() {
    assert!(format_bytes(Language::English, 512).contains("KiB"));
    assert!(format_bytes(Language::English, 2 * 1024 * 1024).contains("MiB"));
}
