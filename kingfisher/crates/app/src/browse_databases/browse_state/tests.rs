#![allow(
    clippy::cognitive_complexity,
    clippy::excessive_nesting,
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "tests walk user scenarios and assert several results in sequence"
)]

use std::path::{Path, PathBuf};

use super::*;
use crate::browse_databases::{
    DatabaseFile, DatabaseInfo, DatabaseLabels, DatabaseName, ManageDatabasesError,
};

fn file(path: &str) -> DatabaseFile {
    DatabaseFile {
        path: PathBuf::from(path),
        bytes: 2048,
    }
}

fn info(title: &str) -> DatabaseInfo {
    DatabaseInfo {
        title: title.into(),
        description: "Test".into(),
        games: 4,
        players: 3,
        first_year: Some(2023),
        last_year: Some(2024),
    }
}

fn listed() -> ManageDatabasesState {
    let mut state = ManageDatabasesState::new(PathBuf::from("/tmp/db"));
    let generation = state.begin_list();
    assert!(state.finish_list(
        generation,
        Ok(vec![file("/tmp/db/a.duckdb"), file("/tmp/db/b.duckdb")])
    ));
    state
}

#[test]
fn list_starts_files_without_metadata_and_fills_each_entry() {
    let mut state = ManageDatabasesState::new(PathBuf::from("/tmp"));
    assert_eq!(state.folder(), Path::new("/tmp"));
    assert!(state.entries().is_empty());
    assert!(state.selected_entry().is_none());
    assert!(!state.loading());
    assert!(state.error().is_none());
    assert!(!state.finish_list(9, Ok(vec![])));
    let generation = state.begin_list();
    assert!(state.loading());
    assert!(state.finish_list(
        generation,
        Ok(vec![file("/tmp/a.duckdb"), file("/tmp/b.duckdb")])
    ));
    assert_eq!(state.entries().len(), 2);
    assert!(state.entries()[0].info.is_none());
    assert!(!state.loading());
    let first = state.next_inspection().expect("first inspection");
    let second = state.next_inspection().expect("second inspection");
    assert_eq!(first.path, PathBuf::from("/tmp/a.duckdb"));
    assert_eq!(second.path, PathBuf::from("/tmp/b.duckdb"));
    assert!(state.next_inspection().is_none());
    assert!(state.finish_inspection(&first, Ok(info("Alpha"))));
    assert!(state.finish_inspection(
        &second,
        Err(ManageDatabasesError::DatabaseUnreadable {
            path: PathBuf::from("/tmp/b.duckdb"),
            reason: "older".into(),
        })
    ));
    assert_eq!(
        state.entries()[0]
            .info
            .as_ref()
            .map(|item| item.title.as_str()),
        Some("Alpha")
    );
    assert!(state.entries()[1].problem.is_some());
    assert!(!state.entries()[1].is_usable());
    assert!(state.entries()[0].is_usable());
    assert_eq!(state.next_inspection(), None);
    assert!(state.ask_remove(Path::new("/tmp/b.duckdb")));
    assert_eq!(
        state
            .remove_question()
            .map(|question| question.title.as_str()),
        Some("b")
    );
}

#[test]
fn stale_inspections_and_new_lists_are_ignored() {
    let mut state = listed();
    let inspection = state.next_inspection().expect("inspection");
    let generation = state.begin_list();
    assert!(state.finish_list(generation, Ok(vec![file("/tmp/c.duckdb")])));
    assert!(!state.finish_inspection(&inspection, Ok(info("Old"))));
    let current = state.next_inspection().expect("current");
    assert!(state.finish_inspection(&current, Ok(info("New"))));
    assert!(!state.finish_inspection(
        &DatabaseInspection {
            generation,
            path: PathBuf::from("/tmp/missing.duckdb"),
        },
        Ok(info("Missing"))
    ));
}

#[test]
fn list_and_selection_clear_and_errors_are_kept() {
    let mut state = listed();
    assert!(state.select(Path::new("/tmp/db/a.duckdb")));
    assert!(!state.select(Path::new("/tmp/db/missing.duckdb")));
    let selected = state.selected_entry().map(|entry| entry.path.clone());
    assert_eq!(selected, Some(PathBuf::from("/tmp/db/a.duckdb")));
    let generation = state.begin_list();
    assert!(state.finish_list(
        generation,
        Ok(vec![file("/tmp/db/a.duckdb"), file("/tmp/db/new.duckdb")])
    ));
    assert_eq!(state.selected(), Some(Path::new("/tmp/db/a.duckdb")));
    assert!(!state.is_stale());
    state.mark_stale();
    assert!(state.is_stale());
    let generation = state.begin_list();
    assert!(state.finish_list(generation, Ok(vec![file("/tmp/db/new.duckdb")])));
    assert!(state.selected().is_none(), "the selected file is gone");
    assert!(state.select(Path::new("/tmp/db/new.duckdb")));
    state.clear_selection();
    assert!(state.selected().is_none());
    let generation = state.begin_list();
    assert!(state.finish_list(
        generation,
        Err(ManageDatabasesError::FolderUnreadable(PathBuf::from(
            "/tmp/db"
        )))
    ));
    assert!(state.error().is_some());
    state.dismiss_error();
    assert!(state.is_stale(), "the list may be out of date");
    assert!(state.error().is_none());
    let generation = state.begin_list();
    assert!(state.finish_list(generation, Ok(vec![file("/tmp/db/only.duckdb")])));
    assert!(state.selected().is_none());
    let _ = info("Ignored");
}

#[test]
fn remove_jobs_keep_the_path_for_selection_and_ignore_late_results() {
    let mut state = listed();
    let generation = state.begin_list();
    state.finish_list(
        generation,
        Ok(vec![file("/tmp/db/a.duckdb"), file("/tmp/db/b.duckdb")]),
    );
    let first = state.next_inspection().expect("inspect");
    state.finish_inspection(&first, Ok(info("")));
    let second = state.next_inspection().expect("inspect");
    state.finish_inspection(&second, Ok(info("Beta")));
    assert!(state.select(Path::new("/tmp/db/a.duckdb")));
    assert!(!state.ask_remove(Path::new("/tmp/db/missing.duckdb")));
    assert!(state.ask_remove(Path::new("/tmp/db/a.duckdb")));
    assert_eq!(
        state
            .remove_question()
            .map(|question| question.title.as_str()),
        Some("a")
    );
    state.cancel_remove();
    assert!(state.confirm_remove().is_none());
    assert!(state.ask_remove(Path::new("/tmp/db/a.duckdb")));
    let job = state.confirm_remove().expect("remove job");
    assert!(state.remove_question().is_none());
    assert!(state.finish_remove(&job, Ok(())));
    assert_eq!(state.entries().len(), 1);
    assert!(state.selected().is_none());
    assert!(!state.finish_remove(&job, Ok(())));

    assert!(state.select(Path::new("/tmp/db/b.duckdb")));
    assert!(state.ask_remove(Path::new("/tmp/db/b.duckdb")));
    let job = state.confirm_remove().expect("second remove");
    assert!(state.finish_remove(
        &job,
        Err(ManageDatabasesError::InUse(PathBuf::from(
            "/tmp/db/b.duckdb"
        )))
    ));
    assert!(state.error().is_some());
    assert_eq!(state.selected(), Some(Path::new("/tmp/db/b.duckdb")));
}

#[test]
fn rename_validation_keeps_extension_and_late_or_foreign_results_do_not_change_entries() {
    let mut state = listed();
    let generation = state.begin_list();
    state.finish_list(
        generation,
        Ok(vec![file("/tmp/db/a.duckdb"), file("/tmp/db/b.duckdb")]),
    );
    assert!(state.select(Path::new("/tmp/db/a.duckdb")));
    assert!(!state.ask_rename(Path::new("/tmp/db/missing.duckdb")));
    assert!(state.ask_rename(Path::new("/tmp/db/a.duckdb")));
    assert_eq!(
        state
            .rename_question()
            .map(|question| question.labels.name.as_str()),
        Some("a")
    );
    state.edit_rename(named("CON"));
    assert!(state.confirm_rename().is_none());
    assert!(state.rename_problem().is_some());
    assert!(state.rename_question().is_some());
    state.edit_rename(named("x".repeat(260)));
    assert!(state.confirm_rename().is_none());
    state.edit_rename(named(Path::new("/").to_string_lossy().into_owned()));
    assert!(state.confirm_rename().is_none());
    state.cancel_rename();
    assert!(state.rename_question().is_none());
    assert!(state.rename_problem().is_none());

    assert!(state.ask_rename(Path::new("/tmp/db/a.duckdb")));
    state.edit_rename(named("renamed"));
    let job = state.confirm_rename().expect("rename job");
    assert_eq!(job.rename.from, PathBuf::from("/tmp/db/a.duckdb"));
    assert_eq!(job.rename.to, PathBuf::from("/tmp/db/renamed.duckdb"));
    assert!(state.finish_rename(&job, Ok(())));
    assert_eq!(
        state.entries()[0].path,
        PathBuf::from("/tmp/db/renamed.duckdb")
    );
    assert_eq!(state.selected(), Some(Path::new("/tmp/db/renamed.duckdb")));
    assert!(!state.finish_rename(&job, Ok(())));

    assert!(state.ask_rename(Path::new("/tmp/db/b.duckdb")));
    let slow = state.confirm_rename().expect("slow rename");
    assert!(state.ask_rename(Path::new("/tmp/db/renamed.duckdb")));
    state.edit_rename(named("fresh"));
    let fresh = state.confirm_rename().expect("fresh rename");
    assert!(!state.finish_rename(&slow, Err(ManageDatabasesError::File("late".into()))));
    assert!(state.finish_rename(&fresh, Ok(())));
    assert_eq!(
        state.entries()[0].path,
        PathBuf::from("/tmp/db/fresh.duckdb")
    );

    assert!(state.ask_rename(Path::new("/tmp/db/fresh.duckdb")));
    let late = state.confirm_rename().expect("late");
    state.finish_rename(
        &late,
        Err(ManageDatabasesError::InUse(PathBuf::from(
            "/tmp/db/fresh.duckdb",
        ))),
    );
    assert!(state.error().is_some());
    assert!(!state.finish_rename(
        &DatabaseRenameJob {
            id: 99,
            rename: late.rename,
        },
        Ok(())
    ));
    assert!(DatabaseName::new("ok").is_ok());
}

fn named(name: impl Into<String>) -> DatabaseLabels {
    DatabaseLabels {
        name: name.into(),
        ..DatabaseLabels::default()
    }
}

#[test]
fn the_rename_form_starts_with_all_names_and_the_list_shows_the_new_ones() {
    let mut state = listed();
    let path = Path::new("/tmp/db/a.duckdb");
    let inspection = state.next_inspection().expect("first file");
    let info = DatabaseInfo {
        title: "Old".into(),
        description: "For study".into(),
        games: 3,
        players: 2,
        first_year: None,
        last_year: None,
    };
    state.finish_inspection(&inspection, Ok(info));
    assert!(state.ask_rename(path));
    let labels = &state.rename_question().expect("form").labels;
    let shown = [&labels.name, &labels.title, &labels.description];
    assert_eq!(shown, ["a", "Old", "For study"]);
    state.edit_rename(DatabaseLabels {
        name: "a".into(),
        title: " New ".into(),
        description: " ".into(),
    });
    let job = state.confirm_rename().expect("job");
    assert_eq!(job.rename.from, job.rename.to);
    assert!(state.finish_rename(&job, Ok(())));
    let entry = &state.entries()[0];
    let info = entry.info.as_ref().expect("info");
    assert_eq!((entry.path.as_path(), info.games), (path, 3));
    assert_eq!(
        (info.title.as_str(), info.description.as_str()),
        ("New", "")
    );
}
