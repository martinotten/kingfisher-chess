//! Translated failures of signing in, looking for players and loading games.

use kingfisher_app::connect_account::AccountError;

use crate::report_problem::{Problem, request_problem};
use crate::translate_text::{Language, tr};

pub(crate) fn account_problem(language: Language, error: &AccountError) -> Problem {
    let again = tr!(language, "accounts.action.again");
    let (message, action) = match error {
        AccountError::Request(error) => return request_problem(language, error),
        AccountError::InvalidUsername => (
            tr!(language, "accounts.error.name"),
            tr!(language, "accounts.action.check_name"),
        ),
        AccountError::UnknownPlayer => (
            tr!(language, "accounts.error.unknown"),
            tr!(language, "accounts.action.check_name"),
        ),
        AccountError::SignedOut => (
            tr!(language, "accounts.error.signed_out"),
            tr!(language, "accounts.action.sign_in"),
        ),
        AccountError::Denied => (tr!(language, "accounts.error.denied"), again),
        AccountError::CallbackUnavailable
        | AccountError::OAuthStateMismatch
        | AccountError::InvalidToken => (tr!(language, "accounts.error.sign_in"), again),
        AccountError::KeyStore => (
            tr!(language, "accounts.error.key_store"),
            tr!(language, "accounts.action.key_store"),
        ),
        AccountError::Storage => (
            tr!(language, "accounts.error.storage"),
            tr!(language, "accounts.action.storage"),
        ),
        AccountError::InvalidResponse { .. } | AccountError::GameTooLarge => (
            tr!(language, "network.error.unusable"),
            tr!(language, "network.action.wait"),
        ),
    };
    Problem::new(message, action)
}
