#![allow(
    clippy::cognitive_complexity,
    clippy::excessive_nesting,
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "tests walk user scenarios and assert several results in sequence"
)]

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use kingfisher_app::create_database::{
    CreateDatabaseError, CreateDatabaseRequest, CreateDatabaseState, CreatedDatabase,
};

use super::{CreateDatabaseEvent, CreateDatabaseView};
use crate::apply_theme::{ThemeSettings, apply_theme};
use crate::translate_text::Language;

fn open(
    cx: &mut TestAppContext,
    initial: CreateDatabaseState,
) -> (
    Entity<CreateDatabaseView>,
    Rc<RefCell<Vec<CreateDatabaseEvent>>>,
    &mut VisualTestContext,
) {
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::English.apply(cx);
    });
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&events);
    let (view, visual) = cx.add_window_view(move |_, cx| {
        let mut view = CreateDatabaseView::new(cx);
        view.set_state(initial, cx);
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
async fn create_databases_form_writes_external_state_and_reports_typing(cx: &mut TestAppContext) {
    let state = CreateDatabaseState::default();
    let (view, events, visual) = open(cx, state.clone());
    let title = visual
        .debug_bounds("manage-create-title-field")
        .expect("title");
    visual.simulate_click(title.center(), Modifiers::none());
    visual.simulate_input("My games");
    visual.run_until_parked();
    assert!(matches!(
        events.borrow().last(),
        Some(CreateDatabaseEvent::Edited(CreateDatabaseRequest { title, .. }))
            if title == "My games"
    ));
    visual.simulate_keystrokes("enter");
    visual.run_until_parked();
    assert!(matches!(
        events.borrow().last(),
        Some(CreateDatabaseEvent::Submit(CreateDatabaseRequest { title, .. }))
            if title == "My games"
    ));
    let submit = visual.debug_bounds("manage-create-submit").expect("submit");
    visual.simulate_click(submit.center(), Modifiers::none());
    assert!(matches!(
        events.borrow().last(),
        Some(CreateDatabaseEvent::Submit(CreateDatabaseRequest { title, .. }))
            if title == "My games"
    ));

    let mut external = state;
    external.edit(CreateDatabaseRequest {
        target: PathBuf::from("/tmp/db/new.duckdb"),
        title: "External".into(),
        description: "Description".into(),
    });
    view.update(visual, |view, cx| view.set_state(external.clone(), cx));
    draw(visual);
    assert_eq!(
        view.read_with(visual, |view, cx| view.request(cx).title),
        "External"
    );
    let (generation, _) = external.begin();
    view.update(visual, |view, cx| view.set_state(external.clone(), cx));
    draw(visual);
    assert!(visual.debug_bounds("manage-create-progress").is_some());
    let cancel = visual.debug_bounds("manage-cancel-create").expect("cancel");
    visual.simulate_click(cancel.center(), Modifiers::none());
    assert_eq!(events.borrow().last(), Some(&CreateDatabaseEvent::Cancel));

    external.finish(
        generation,
        Ok(CreatedDatabase {
            path: PathBuf::from("/tmp/db/new.duckdb"),
            title: "External".into(),
            description: "Description".into(),
        }),
    );
    view.update(visual, |view, cx| view.set_state(external.clone(), cx));
    draw(visual);
    let emptied = view.read_with(visual, |view, cx| view.request(cx).title);
    assert_eq!(emptied, "");

    let mut failed = external;
    failed.edit(CreateDatabaseRequest {
        target: PathBuf::from("/tmp/db/new2.duckdb"),
        title: "Broken".into(),
        description: String::new(),
    });
    let (generation, _) = failed.begin();
    failed.finish(generation, Err(CreateDatabaseError::Failed));
    view.update(visual, |view, cx| view.set_state(failed, cx));
    draw(visual);
    assert!(visual.debug_bounds("manage-create-error").is_some());
    view.update(visual, |view, _| assert!(!view.is_running()));
}

#[gpui::test]
async fn create_form_ignores_events_without_handler(cx: &mut TestAppContext) {
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::English.apply(cx);
    });
    let (view, visual) = cx.add_window_view(|_, cx| {
        let view = CreateDatabaseView::new(cx);
        view.emit(CreateDatabaseEvent::Cancel, cx);
        view
    });
    visual.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    visual.run_until_parked();
    view.update(visual, |view, cx| {
        view.emit(CreateDatabaseEvent::Cancel, cx)
    });
}
