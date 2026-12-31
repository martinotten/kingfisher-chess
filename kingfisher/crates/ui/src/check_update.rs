//! Describing the running version and newer releases for the settings page.

use kingfisher_app::check_update::{UpdateError, UpdateOutcome, UpdateState};

use crate::describe_settings::{Control, Row};
use crate::report_problem::{Problem, request_problem};
use crate::translate_text::{Language, tr, tr_args};

/// What the user asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateAction {
    /// Ask whether there is a newer release.
    Check,
    /// Show the page of the newer release in the browser.
    OpenRelease,
}

/// The row with the version `current` and what is known about newer ones.
pub fn rows(current: &str, state: &UpdateState, language: Language) -> Vec<Row<UpdateAction>> {
    let mut description = tr!(language, "update.description");
    let mut action = Some((tr!(language, "update.check"), UpdateAction::Check));
    let value = match state {
        UpdateState::NotChecked => current.to_owned(),
        UpdateState::Checking => {
            action = None;
            tr!(language, "update.checking").to_owned()
        }
        UpdateState::Checked(UpdateOutcome::Available { version, .. }) => {
            action = Some((tr!(language, "update.open"), UpdateAction::OpenRelease));
            tr_args!(language, "update.available", "current" => current, "version" => version)
        }
        UpdateState::Checked(UpdateOutcome::UpToDate { .. } | UpdateOutcome::NoRelease) => {
            tr_args!(language, "update.newest", "current" => current)
        }
        UpdateState::Failed(error) => {
            let problem = update_problem(language, error);
            description = problem.action;
            problem.message
        }
    };
    let control = match action {
        Some((label, change)) => Control::Button {
            value,
            label,
            change,
        },
        None => Control::Text(value),
    };
    vec![Row::new(
        "version",
        tr!(language, "update.version"),
        description,
        control,
    )]
}

fn update_problem(language: Language, error: &UpdateError) -> Problem {
    match error {
        UpdateError::Request(error) => request_problem(language, error),
        UpdateError::InvalidRepository
        | UpdateError::InvalidVersion { .. }
        | UpdateError::InvalidResponse { .. } => Problem::new(
            tr!(language, "network.error.unusable"),
            tr!(language, "network.action.wait"),
        ),
    }
}

#[cfg(test)]
mod tests {
    use kingfisher_app::allow_network::RequestError;

    use super::*;

    /// The shown text and the label and meaning of the button.
    fn shown(state: &UpdateState) -> (String, Option<(&'static str, UpdateAction)>) {
        let mut rows = rows("0.1.0", state, Language::English);
        assert_eq!(rows.len(), 1);
        match rows.remove(0).control {
            Control::Button {
                value,
                label,
                change,
            } => (value, Some((label, change))),
            Control::Text(value) => (value, None),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_row_tells_what_is_known_and_what_can_be_done() {
        let check = Some(("Check for updates", UpdateAction::Check));
        assert_eq!(shown(&UpdateState::NotChecked), ("0.1.0".to_owned(), check));
        assert_eq!(
            shown(&UpdateState::Checking),
            ("Checking…".to_owned(), None)
        );
        let newest = UpdateOutcome::UpToDate {
            current: "0.1.0".to_owned(),
        };
        for outcome in [newest, UpdateOutcome::NoRelease] {
            let (text, action) = shown(&UpdateState::Checked(outcome));
            assert_eq!(
                (text.as_str(), action),
                ("0.1.0 is the newest version", check)
            );
        }
        let available = UpdateOutcome::Available {
            version: "0.2.0".to_owned(),
            release_url: "https://github.com/a/b/releases/tag/c".to_owned(),
        };
        let (text, action) = shown(&UpdateState::Checked(available));
        assert_eq!(text, "0.1.0, newer: 0.2.0");
        assert_eq!(
            action,
            Some(("Open release page", UpdateAction::OpenRelease))
        );
    }

    #[test]
    fn a_failure_says_what_to_do_and_can_be_tried_again() {
        let broken = UpdateError::InvalidResponse {
            message: "no list".to_owned(),
        };
        let mut told = Vec::new();
        for error in [RequestError::Offline.into(), broken] {
            let state = UpdateState::Failed(error);
            let (text, action) = shown(&state);
            assert_eq!(action.map(|(_, action)| action), Some(UpdateAction::Check));
            let rows = rows("0.1.0", &state, Language::English);
            told.push((text, rows[0].description));
        }
        let usual = rows("0.1.0", &UpdateState::NotChecked, Language::English)[0].description;
        assert_ne!(told[0], told[1]);
        assert!(told.iter().all(|(_, action)| *action != usual));
    }
}
