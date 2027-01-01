//! Building the understandable choices for save, close and quit decisions.

use kingfisher_app::locate_game::TabIssue;
use kingfisher_app::save_game::SaveGameError;

use crate::apply_theme::ButtonKind;
use crate::translate_text::{Language, tr, tr_args, tr_plural};

/// One button in a decision dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DialogChoice {
    /// Stable id the owner reacts to.
    pub id: &'static str,
    /// Translated button text.
    pub label: String,
    /// Visual weight of the button.
    pub kind: ButtonKind,
    /// Optional sentence explaining what this choice does.
    pub description: String,
}

/// What a decision dialog shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DialogSpec {
    /// Dialog heading.
    pub title: String,
    /// Explanation of the problem.
    pub message: String,
    /// Choices in display order.
    pub choices: Vec<DialogChoice>,
    /// Choice that receives focus when the dialog opens.
    pub preferred: Option<&'static str>,
}

impl DialogSpec {
    fn new(title: String, message: String, choices: Vec<DialogChoice>) -> Self {
        Self {
            title,
            message,
            choices,
            preferred: None,
        }
    }

    fn preferred(mut self, id: &'static str) -> Self {
        self.preferred = Some(id);
        self
    }
}

fn choice(id: &'static str, label: String, kind: ButtonKind) -> DialogChoice {
    DialogChoice {
        id,
        label,
        kind,
        description: String::new(),
    }
}

fn explained(
    id: &'static str,
    label: String,
    kind: ButtonKind,
    description: String,
) -> DialogChoice {
    DialogChoice {
        id,
        label,
        kind,
        description,
    }
}

fn cancel_choice(language: Language) -> DialogChoice {
    choice(
        "cancel",
        tr!(language, "common.cancel").to_owned(),
        ButtonKind::Quiet,
    )
}

/// Builds the understandable choices for a save error that needs a decision.
pub fn save_error_spec(language: Language, error: &SaveGameError) -> DialogSpec {
    let title = tr!(language, "save.title").to_owned();
    match error {
        SaveGameError::ChangedElsewhere(path) => changed_spec(language, title, path),
        SaveGameError::ReadOnly(path) => read_only_spec(language, title, path),
        SaveGameError::AlreadyExists(path) => exists_spec(language, title, path),
        SaveGameError::EncodingUnsupported(path) => encoding_spec(language, title, path),
        SaveGameError::UnrepresentableCharacter { path, character } => {
            character_spec(language, title, path, *character)
        }
        SaveGameError::AmbiguousGame { path, index } => missing_spec(
            language,
            title,
            tr_args!(
                language,
                "save.error.ambiguous",
                "path" => path.to_string_lossy(),
                "index" => (index.saturating_add(1)).to_string()
            ),
            path,
        ),
        SaveGameError::GameMissing { path, index } => missing_spec(
            language,
            title,
            tr_args!(
                language,
                "save.error.gone",
                "path" => path.to_string_lossy(),
                "index" => (index.saturating_add(1)).to_string()
            ),
            path,
        ),
        SaveGameError::Io { path, .. } => io_spec(language, title, path),
    }
}

fn changed_spec(language: Language, title: String, path: &std::path::Path) -> DialogSpec {
    let message = tr_args!(language, "save.error.changed", "path" => path.to_string_lossy());
    let overwrite = explained(
        "overwrite",
        tr!(language, "save.overwrite").to_owned(),
        ButtonKind::Danger,
        tr!(language, "save.choice.overwrite").to_owned(),
    );
    let reload = explained(
        "reload",
        tr!(language, "save.reload").to_owned(),
        ButtonKind::Secondary,
        tr!(language, "save.choice.reload").to_owned(),
    );
    let save_as = explained(
        "save_as",
        tr!(language, "save.save_as").to_owned(),
        ButtonKind::Primary,
        tr!(language, "save.choice.save_as").to_owned(),
    );
    let cancel = explained(
        "cancel",
        tr!(language, "common.cancel").to_owned(),
        ButtonKind::Quiet,
        tr!(language, "save.choice.cancel").to_owned(),
    );
    DialogSpec::new(title, message, vec![overwrite, reload, save_as, cancel]).preferred("save_as")
}

fn read_only_spec(language: Language, title: String, path: &std::path::Path) -> DialogSpec {
    let message = tr_args!(language, "save.error.read_only", "path" => path.to_string_lossy());
    let save_as = choice(
        "save_as",
        tr!(language, "save.save_as").to_owned(),
        ButtonKind::Primary,
    );
    DialogSpec::new(title, message, vec![save_as, cancel_choice(language)])
}

fn exists_spec(language: Language, title: String, path: &std::path::Path) -> DialogSpec {
    let message = tr_args!(language, "save.error.exists", "path" => path.to_string_lossy());
    let append = choice(
        "append",
        tr!(language, "save.append").to_owned(),
        ButtonKind::Primary,
    );
    let replace = choice(
        "replace",
        tr!(language, "save.replace").to_owned(),
        ButtonKind::Danger,
    );
    let save_as = choice(
        "save_as",
        tr!(language, "save.save_as").to_owned(),
        ButtonKind::Secondary,
    );
    DialogSpec::new(
        title,
        message,
        vec![append, replace, save_as, cancel_choice(language)],
    )
}

fn encoding_spec(language: Language, title: String, path: &std::path::Path) -> DialogSpec {
    let message = tr_args!(language, "save.error.encoding", "path" => path.to_string_lossy());
    let convert = choice(
        "convert_utf8",
        tr!(language, "save.convert_utf8").to_owned(),
        ButtonKind::Primary,
    );
    let save_as = choice(
        "save_as",
        tr!(language, "save.save_as").to_owned(),
        ButtonKind::Secondary,
    );
    DialogSpec::new(
        title,
        message,
        vec![convert, save_as, cancel_choice(language)],
    )
}

fn character_spec(
    language: Language,
    title: String,
    path: &std::path::Path,
    character: char,
) -> DialogSpec {
    let message = tr_args!(
        language,
        "save.error.unrepresentable",
        "path" => path.to_string_lossy(),
        "character" => character.to_string()
    );
    let convert = choice(
        "convert_utf8",
        tr!(language, "save.convert_utf8").to_owned(),
        ButtonKind::Primary,
    );
    DialogSpec::new(title, message, vec![convert, cancel_choice(language)])
}

fn missing_spec(
    language: Language,
    title: String,
    message: String,
    _path: &std::path::Path,
) -> DialogSpec {
    let save_as = choice(
        "save_as",
        tr!(language, "save.save_as").to_owned(),
        ButtonKind::Primary,
    );
    DialogSpec::new(title, message, vec![save_as, cancel_choice(language)])
}

fn io_spec(language: Language, title: String, path: &std::path::Path) -> DialogSpec {
    let message = tr_args!(language, "save.error.io", "path" => path.to_string_lossy());
    let save_as = choice(
        "save_as",
        tr!(language, "save.save_as").to_owned(),
        ButtonKind::Primary,
    );
    DialogSpec::new(title, message, vec![save_as, cancel_choice(language)])
}

/// Builds the save/discard/cancel dialog for closing a changed tab.
pub fn close_tab_spec(language: Language, tab_title: &str, issue: Option<&TabIssue>) -> DialogSpec {
    let title = tr!(language, "close.tab.title").to_owned();
    let message = match issue {
        Some(TabIssue::FileMissing { path }) => tr_args!(
            language,
            "close.tab.missing",
            "name" => tab_title,
            "path" => path.to_string_lossy()
        ),
        Some(TabIssue::FileChanged { path }) => tr_args!(
            language,
            "close.tab.changed",
            "name" => tab_title,
            "path" => path.to_string_lossy()
        ),
        Some(TabIssue::FileUnreadable { path }) => tr_args!(
            language,
            "close.tab.unreadable",
            "name" => tab_title,
            "path" => path.to_string_lossy()
        ),
        None => tr_args!(language, "close.tab.unsaved", "name" => tab_title),
    };
    let save = choice(
        "save",
        tr!(language, "save.save").to_owned(),
        ButtonKind::Primary,
    );
    let discard = choice(
        "discard",
        tr!(language, "save.discard").to_owned(),
        ButtonKind::Danger,
    );
    DialogSpec::new(title, message, vec![save, discard, cancel_choice(language)])
}

/// Builds the stop-and-quit / cancel dialog for running database jobs.
pub fn database_running_spec(language: Language) -> DialogSpec {
    let title = tr!(language, "close.database.title").to_owned();
    let message = tr!(language, "close.database.message").to_owned();
    let stop = choice(
        "quit_database",
        tr!(language, "close.database.stop").to_owned(),
        ButtonKind::Danger,
    );
    DialogSpec::new(title, message, vec![stop, cancel_choice(language)]).preferred("cancel")
}

/// Asks before empty games are deleted and a database is written anew.
pub fn clean_database_spec(language: Language, title: &str) -> DialogSpec {
    let title = tr_args!(language, "clean.ask.title", "title" => title);
    let message = tr!(language, "clean.ask.message").to_owned();
    let confirm = tr!(language, "clean.ask.confirm").to_owned();
    let clean = choice("clean", confirm, ButtonKind::Danger);
    DialogSpec::new(title, message, vec![clean, cancel_choice(language)]).preferred("cancel")
}

/// Asks before one game is deleted from a database.
pub fn delete_game_spec(language: Language, white: &str, black: &str) -> DialogSpec {
    let title = tr_args!(language, "clean.game.title", "white" => white, "black" => black);
    let message = tr!(language, "clean.game.message").to_owned();
    let confirm = tr!(language, "clean.game.confirm").to_owned();
    let delete = choice("delete_game", confirm, ButtonKind::Danger);
    DialogSpec::new(title, message, vec![delete, cancel_choice(language)]).preferred("cancel")
}

/// Asks before all games a search found are deleted from the database `title`.
pub fn delete_games_spec(language: Language, count: u64, title: &str) -> DialogSpec {
    let heading = tr_plural!(
        language,
        "clean.found.title.one",
        "clean.found.title.other",
        count
    );
    let message = tr_args!(language, "clean.found.message", "title" => title);
    let confirm = tr!(language, "clean.game.confirm").to_owned();
    let delete = choice("delete_game", confirm, ButtonKind::Danger);
    DialogSpec::new(heading, message, vec![delete, cancel_choice(language)]).preferred("cancel")
}

/// Builds the question for closing or quitting while a game is still running.
pub fn running_game_spec(language: Language) -> DialogSpec {
    let title = tr!(language, "play.close.title").to_owned();
    let message = tr!(language, "play.close.message").to_owned();
    let keep = choice(
        "cancel",
        tr!(language, "play.close.keep").to_owned(),
        ButtonKind::Primary,
    );
    let end = choice(
        "end_game",
        tr!(language, "play.close.end").to_owned(),
        ButtonKind::Danger,
    );
    DialogSpec::new(title, message, vec![end, keep]).preferred("cancel")
}

/// Builds the one save-all/discard-all/cancel dialog for quitting.
pub fn quit_spec(language: Language, count: usize, has_issue: bool) -> DialogSpec {
    let title = tr!(language, "close.quit.title").to_owned();
    let number = count.to_string();
    let message = match (has_issue, count == 1) {
        (true, true) => tr!(language, "close.quit.issue_one").to_owned(),
        (true, false) => tr_args!(language, "close.quit.issue", "count" => number),
        (false, true) => tr!(language, "close.quit.unsaved_one").to_owned(),
        (false, false) => tr_args!(language, "close.quit.unsaved", "count" => number),
    };
    let save_all = choice(
        "save_all",
        tr!(language, "close.save_all").to_owned(),
        ButtonKind::Primary,
    );
    let discard_all = choice(
        "discard_all",
        tr!(language, "close.discard_all").to_owned(),
        ButtonKind::Danger,
    );
    DialogSpec::new(
        title,
        message,
        vec![save_all, discard_all, cancel_choice(language)],
    )
}

/// Builds the dialog when the session could not be written while quitting.
pub fn session_write_failed_spec(language: Language, detail: &str) -> DialogSpec {
    let title = tr!(language, "close.quit.title").to_owned();
    let message = tr_args!(language, "session.error.write_quit", "detail" => detail.to_owned());
    let quit = choice(
        "quit_anyway",
        tr!(language, "close.quit_anyway").to_owned(),
        ButtonKind::Danger,
    );
    let retry = choice(
        "retry",
        tr!(language, "close.try_again").to_owned(),
        ButtonKind::Primary,
    );
    DialogSpec::new(title, message, vec![quit, retry, cancel_choice(language)]).preferred("retry")
}
