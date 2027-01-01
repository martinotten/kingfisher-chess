//! Why something could not be written or read, in words that help.

use std::error::Error;
use std::io;

use crate::translate_text::{Language, tr};

/// Whether there was no room left for the data.
pub(crate) fn is_disk_full(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded
    )
}

/// One sentence with the cause behind a failed read or write.
pub(crate) fn storage_cause(language: Language, error: &(dyn Error + 'static)) -> &'static str {
    let mut link = Some(error);
    while let Some(error) = link {
        if let Some(error) = error.downcast_ref::<io::Error>() {
            return file_cause(language, error);
        }
        link = error.source();
    }
    tr!(language, "problem.cause.unknown")
}

fn file_cause(language: Language, error: &io::Error) -> &'static str {
    match error.kind() {
        _ if is_disk_full(error) => tr!(language, "problem.cause.disk_full"),
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
            tr!(language, "problem.cause.denied")
        }
        io::ErrorKind::NotFound => tr!(language, "problem.cause.missing"),
        _ => tr!(language, "problem.cause.unknown"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, thiserror::Error)]
    #[error("outer")]
    struct Outer(#[source] io::Error);

    #[test]
    fn the_cause_is_found_behind_other_errors() {
        for (kind, cause) in [
            (io::ErrorKind::StorageFull, "The disk is full."),
            (io::ErrorKind::QuotaExceeded, "The disk is full."),
            (io::ErrorKind::PermissionDenied, "Access was denied."),
            (io::ErrorKind::ReadOnlyFilesystem, "Access was denied."),
            (io::ErrorKind::NotFound, "The folder is missing."),
            (io::ErrorKind::BrokenPipe, "The system refused it."),
        ] {
            let error = Outer(kind.into());
            assert_eq!(storage_cause(Language::English, &error), cause, "{kind}");
        }
        let other = std::fmt::Error;
        let cause = storage_cause(Language::English, &other);
        assert_eq!(cause, "The system refused it.");
    }
}
