//! Requests that failed, whichever server was asked.

use kingfisher_app::allow_network::RequestError;

use super::Problem;
use crate::translate_text::{Language, tr, tr_args};

/// Says why a request failed and what helps.
pub(crate) fn request_problem(language: Language, error: &RequestError) -> Problem {
    let wait = tr!(language, "network.action.wait");
    match error {
        RequestError::NotAllowed => Problem::new(
            tr!(language, "network.error.not_allowed"),
            tr!(language, "network.action.allow"),
        ),
        RequestError::Offline => Problem::new(
            tr!(language, "network.error.offline"),
            tr!(language, "network.action.check_connection"),
        ),
        RequestError::TimedOut => Problem::new(tr!(language, "network.error.timed_out"), wait),
        RequestError::RateLimited { .. } => {
            Problem::new(tr!(language, "network.error.rate_limited"), wait)
        }
        RequestError::Status(code) => {
            let code = code.to_string();
            Problem::new(
                tr_args!(language, "network.error.status", "code" => code),
                wait,
            )
        }
        RequestError::Cancelled => Problem::new(
            tr!(language, "network.error.cancelled"),
            tr!(language, "network.action.retry"),
        ),
        RequestError::TooLarge | RequestError::Malformed => {
            Problem::new(tr!(language, "network.error.unusable"), wait)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_failure_has_its_own_words() {
        let errors = [
            RequestError::NotAllowed,
            RequestError::Offline,
            RequestError::TimedOut,
            RequestError::RateLimited { retry_after: None },
            RequestError::Status(503),
            RequestError::Cancelled,
            RequestError::TooLarge,
        ];
        for language in [Language::English, Language::German] {
            let mut messages: Vec<_> = errors
                .iter()
                .map(|error| request_problem(language, error).message)
                .collect();
            assert!(messages[4].contains("503"));
            messages.sort();
            messages.dedup();
            assert_eq!(messages.len(), errors.len());
        }
        let network = request_problem(Language::English, &RequestError::NotAllowed);
        assert!(network.action.contains("Settings"), "{}", network.action);
    }
}
