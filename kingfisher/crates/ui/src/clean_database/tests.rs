use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;

use gpui::{IntoElement, Modifiers, Render, TestAppContext, Window, prelude::*};
use kingfisher_app::clean_database::{CleanDatabaseError, CleanDatabaseState, CleanReport};

use super::{error_problem, render_cleaning, report_text};
use crate::translate_text::Language;

struct Page {
    state: CleanDatabaseState,
    ended: Rc<Cell<usize>>,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ended = Rc::clone(&self.ended);
        let shown = render_cleaning(&self.state, move |_, _, _| ended.set(ended.get() + 1), cx);
        gpui::div().size_full().children(shown)
    }
}

const REPORT: CleanReport = CleanReport {
    empty_games: 1,
    bytes_before: 3 * 1024 * 1024,
    bytes_after: 512 * 1024,
};

#[test]
fn the_report_counts_games_and_tells_the_size_only_when_it_changed() {
    let text = report_text(Language::English, &REPORT);
    assert_eq!(
        text,
        "1 empty game deleted. The file shrank from 3.0 MiB to 512.0 KiB."
    );
    let same = CleanReport {
        empty_games: 1200,
        bytes_after: REPORT.bytes_before,
        ..REPORT
    };
    let text = report_text(Language::German, &same);
    assert_eq!(
        text,
        "1.200 leere Partien gelöscht. Es gab keinen ungenutzten Platz."
    );
}

#[test]
fn every_failure_has_its_own_message_without_technical_details() {
    let errors = [
        CleanDatabaseError::NotFound,
        CleanDatabaseError::NotUsable,
        CleanDatabaseError::InUse,
        CleanDatabaseError::ReadOnly,
        CleanDatabaseError::DiskFull,
        CleanDatabaseError::Cancelled,
        CleanDatabaseError::Failed("technical detail".into()),
    ];
    for language in [Language::English, Language::German] {
        let problems = errors.iter().map(|error| error_problem(language, error));
        let messages: std::collections::HashSet<_> = problems
            .inspect(|problem| assert!(!problem.action.is_empty()))
            .map(|problem| problem.message)
            .collect();
        assert_eq!(messages.len(), errors.len());
        assert!(!messages.iter().any(|text| text.contains("technical")));
    }
}

#[gpui::test]
fn each_state_shows_one_line_that_can_be_ended(cx: &mut TestAppContext) {
    let ended = Rc::new(Cell::new(0));
    let page = Page {
        state: CleanDatabaseState::default(),
        ended: Rc::clone(&ended),
    };
    let (page, visual) = cx.add_window_view(|_, _| page);
    let lines = ["clean-running", "clean-done", "clean-error"];
    assert!(lines.iter().all(|id| visual.debug_bounds(id).is_none()));
    type Change = fn(&mut CleanDatabaseState);
    let changes: [(Change, &str); 3] = [
        (
            |state| drop(state.begin(Path::new("mine.duckdb"))),
            "clean-cancel",
        ),
        (|state| state.finish(Ok(REPORT)), "clean-dismiss"),
        (
            |state| state.finish(Err(CleanDatabaseError::DiskFull)),
            "clean-dismiss",
        ),
    ];
    for (index, (change, button)) in changes.into_iter().enumerate() {
        page.update(visual, |page, cx| {
            change(&mut page.state);
            cx.notify();
        });
        visual.run_until_parked();
        for (other, id) in lines.iter().enumerate() {
            assert_eq!(visual.debug_bounds(id).is_some(), other == index, "{id}");
        }
        let button = visual.debug_bounds(button).expect(button);
        visual.simulate_click(button.center(), Modifiers::none());
        assert_eq!(ended.get(), index + 1);
    }
}
