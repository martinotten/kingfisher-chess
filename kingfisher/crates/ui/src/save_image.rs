//! What a failed picture of the board says.

use kingfisher_app::save_image::SaveImageError;

use crate::report_problem::Problem;
use crate::translate_text::{Language, tr, tr_args};

pub(crate) fn error_problem(language: Language, error: &SaveImageError) -> Problem {
    let elsewhere = tr!(language, "image.action.elsewhere");
    match error {
        SaveImageError::ReadOnly(path) => Problem::new(
            tr_args!(language, "image.error.read_only", "path" => path.display().to_string()),
            elsewhere,
        ),
        SaveImageError::DiskFull(path) => Problem::new(
            tr_args!(language, "image.error.disk_full", "path" => path.display().to_string()),
            tr!(language, "image.action.free_space"),
        ),
        SaveImageError::Failed(detail) => Problem::new(
            tr_args!(language, "image.error.failed", "detail" => detail.clone()),
            elsewhere,
        ),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn every_failure_names_the_place_or_the_reason() {
        let path = || PathBuf::from("/tmp/board.png");
        for language in [Language::English, Language::German] {
            let read_only = error_problem(language, &SaveImageError::ReadOnly(path()));
            let full = error_problem(language, &SaveImageError::DiskFull(path()));
            assert!(read_only.message.contains("/tmp/board.png"));
            assert!(full.message.contains("/tmp/board.png"));
            assert_ne!(read_only.message, full.message);
            assert_ne!(read_only.action, full.action);
            let failed = error_problem(language, &SaveImageError::Failed("odd".to_owned()));
            assert!(failed.message.contains("odd"));
        }
    }
}
