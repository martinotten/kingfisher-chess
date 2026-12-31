//! Why a text leads to no game, in the language of the window.

use kingfisher_app::paste_game::PasteError;

use crate::report_problem::{Problem, request_problem};
use crate::translate_text::{Language, tr};

/// Says why nothing was opened and what helps.
pub(super) fn problem(language: Language, error: &PasteError) -> Problem {
    let (message, action) = match error {
        PasteError::Request(error) => return request_problem(language, error),
        PasteError::NoGame => (
            tr!(language, "paste.error.no_game"),
            tr!(language, "paste.action.formats"),
        ),
        PasteError::InvalidFen => (
            tr!(language, "paste.error.fen"),
            tr!(language, "paste.action.check"),
        ),
        PasteError::UnknownLink => (
            tr!(language, "paste.error.link"),
            tr!(language, "paste.action.link"),
        ),
        PasteError::GameNotFound => (
            tr!(language, "paste.error.not_found"),
            tr!(language, "paste.action.check"),
        ),
        PasteError::UnreadableAnswer => (
            tr!(language, "paste.error.unreadable"),
            tr!(language, "paste.action.copy"),
        ),
    };
    Problem::new(message, action)
}

#[cfg(test)]
mod tests {
    use kingfisher_app::allow_network::RequestError;

    use super::*;

    #[test]
    fn every_refusal_has_its_own_words() {
        let errors = [
            PasteError::NoGame,
            PasteError::InvalidFen,
            PasteError::UnknownLink,
            PasteError::GameNotFound,
            PasteError::UnreadableAnswer,
            PasteError::Request(RequestError::Offline),
        ];
        for language in [Language::English, Language::German] {
            let words = |error| problem(language, error).message;
            let mut messages: Vec<_> = errors.iter().map(words).collect();
            messages.sort();
            messages.dedup();
            assert_eq!(messages.len(), errors.len());
        }
    }
}
