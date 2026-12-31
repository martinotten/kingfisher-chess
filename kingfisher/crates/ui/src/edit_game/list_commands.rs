//! The one list of editor commands: identity, name, default key and glyph.

use kingfisher_domain::game_tree::Glyph;

use crate::assign_keys::KeyCommand;
use crate::translate_text::{Language, tr};

/// Identity of one command of the game editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommandId {
    /// Move to the previous move.
    Previous,
    /// Move to the next move.
    Next,
    /// Move to the previous sibling variation.
    PreviousVariation,
    /// Move to the next sibling variation.
    NextVariation,
    /// Go to the start of the line.
    Start,
    /// Go to the end of the main line below the selection.
    End,
    /// Go to the start of the current variation.
    VariationStart,
    /// Go to the end of the current variation.
    VariationEnd,
    /// Go to the previous branching point.
    PreviousBranchingPoint,
    /// Go to the next branching point.
    NextBranchingPoint,
    /// Flip the board.
    Flip,
    /// Undo the last edit.
    Undo,
    /// Redo the last undone edit.
    Redo,
    /// Delete the selected move and its continuation.
    Delete,
    /// Edit the comment of the selected move.
    Comment,
    /// Toggle the brilliant glyph.
    Glyph1,
    /// Toggle the good glyph.
    Glyph2,
    /// Toggle the interesting glyph.
    Glyph3,
    /// Toggle the dubious glyph.
    Glyph4,
    /// Toggle the mistake glyph.
    Glyph5,
    /// Toggle the blunder glyph.
    Glyph6,
    /// Promote the selected move among its siblings.
    Promote,
    /// Make the path to the selected move the main line.
    MakeMain,
    /// Remove all arrows and marked squares of the selected position.
    ClearShapes,
    /// Copy the whole game as PGN.
    CopyPgn,
    /// Copy the shown position as FEN.
    CopyFen,
    /// Save the board as an image.
    SaveImage,
    /// Open the move context menu.
    OpenMenu,
    /// Show the Moves side panel.
    ShowMoves,
    /// Show the Explorer side panel.
    ShowExplorer,
    /// Show the Report side panel.
    ShowReport,
    /// Show the Info side panel.
    ShowInfo,
    /// Review the whole game with an engine.
    ReviewGame,
    /// Show or hide the evaluation bar and the arrows of the engines.
    ToggleEvaluation,
    /// Pause all engines or let them think again.
    ToggleEngines,
    /// Hide the moves, to guess them, or show them again.
    ToggleMoves,
    /// Open the game before this one in the file.
    PreviousGame,
    /// Open the game after this one in the file.
    NextGame,
}

/// What a command is called and which key starts it.
pub(super) struct CommandSpec {
    pub(super) id: CommandId,
    pub(super) key: KeyCommand,
    pub(super) glyph: Option<Glyph>,
    pub(super) name: fn(Language) -> &'static str,
}

const fn game_key(slug: &'static str, keys: &'static str) -> KeyCommand {
    KeyCommand {
        area: "game",
        slug,
        keys,
    }
}

/// The one table of editor commands: name, default key and glyph.
pub(super) const COMMAND_TABLE: [CommandSpec; 38] = [
    CommandSpec {
        id: CommandId::Previous,
        key: game_key("previous", "Left"),
        glyph: None,
        name: |language| tr!(language, "edit.command.previous"),
    },
    CommandSpec {
        id: CommandId::Next,
        key: game_key("next", "Right"),
        glyph: None,
        name: |language| tr!(language, "edit.command.next"),
    },
    CommandSpec {
        id: CommandId::PreviousVariation,
        key: game_key("previous-variation", "X"),
        glyph: None,
        name: |language| tr!(language, "edit.command.previous_variation"),
    },
    CommandSpec {
        id: CommandId::NextVariation,
        key: game_key("next-variation", "C"),
        glyph: None,
        name: |language| tr!(language, "edit.command.next_variation"),
    },
    CommandSpec {
        id: CommandId::Start,
        key: game_key("start", "Home, Shift+Up"),
        glyph: None,
        name: |language| tr!(language, "edit.command.start"),
    },
    CommandSpec {
        id: CommandId::End,
        key: game_key("end", "End, Shift+Down"),
        glyph: None,
        name: |language| tr!(language, "edit.command.end"),
    },
    CommandSpec {
        id: CommandId::VariationStart,
        key: game_key("variation-start", "Up"),
        glyph: None,
        name: |language| tr!(language, "edit.command.variation_start"),
    },
    CommandSpec {
        id: CommandId::VariationEnd,
        key: game_key("variation-end", "Down"),
        glyph: None,
        name: |language| tr!(language, "edit.command.variation_end"),
    },
    CommandSpec {
        id: CommandId::PreviousBranchingPoint,
        key: game_key("previous-branching", "Shift+Left"),
        glyph: None,
        name: |language| tr!(language, "edit.command.previous_branching"),
    },
    CommandSpec {
        id: CommandId::NextBranchingPoint,
        key: game_key("next-branching", "Shift+Right"),
        glyph: None,
        name: |language| tr!(language, "edit.command.next_branching"),
    },
    CommandSpec {
        id: CommandId::Flip,
        key: game_key("flip", "F"),
        glyph: None,
        name: |language| tr!(language, "edit.command.flip"),
    },
    CommandSpec {
        id: CommandId::Undo,
        key: game_key("undo", "Main+Z"),
        glyph: None,
        name: |language| tr!(language, "edit.command.undo"),
    },
    CommandSpec {
        id: CommandId::Redo,
        key: game_key("redo", "Main+Shift+Z"),
        glyph: None,
        name: |language| tr!(language, "edit.command.redo"),
    },
    CommandSpec {
        id: CommandId::Delete,
        key: game_key("delete", "Delete"),
        glyph: None,
        name: |language| tr!(language, "edit.command.delete"),
    },
    CommandSpec {
        id: CommandId::Comment,
        key: game_key("comment", "D"),
        glyph: None,
        name: |language| tr!(language, "edit.command.comment"),
    },
    CommandSpec {
        id: CommandId::Glyph1,
        key: game_key("glyph1", "1"),
        glyph: Some(Glyph(3)),
        name: |language| tr!(language, "edit.command.glyph1"),
    },
    CommandSpec {
        id: CommandId::Glyph2,
        key: game_key("glyph2", "2"),
        glyph: Some(Glyph(1)),
        name: |language| tr!(language, "edit.command.glyph2"),
    },
    CommandSpec {
        id: CommandId::Glyph3,
        key: game_key("glyph3", "3"),
        glyph: Some(Glyph(5)),
        name: |language| tr!(language, "edit.command.glyph3"),
    },
    CommandSpec {
        id: CommandId::Glyph4,
        key: game_key("glyph4", "4"),
        glyph: Some(Glyph(6)),
        name: |language| tr!(language, "edit.command.glyph4"),
    },
    CommandSpec {
        id: CommandId::Glyph5,
        key: game_key("glyph5", "5"),
        glyph: Some(Glyph(2)),
        name: |language| tr!(language, "edit.command.glyph5"),
    },
    CommandSpec {
        id: CommandId::Glyph6,
        key: game_key("glyph6", "6"),
        glyph: Some(Glyph(4)),
        name: |language| tr!(language, "edit.command.glyph6"),
    },
    CommandSpec {
        id: CommandId::Promote,
        key: game_key("promote", ""),
        glyph: None,
        name: |language| tr!(language, "edit.command.promote"),
    },
    CommandSpec {
        id: CommandId::MakeMain,
        key: game_key("make-main", ""),
        glyph: None,
        name: |language| tr!(language, "edit.command.make_main"),
    },
    CommandSpec {
        id: CommandId::ClearShapes,
        key: game_key("clear-shapes", "Main+L"),
        glyph: None,
        name: |language| tr!(language, "edit.command.clear_shapes"),
    },
    CommandSpec {
        id: CommandId::CopyPgn,
        key: game_key("copy-pgn", "Main+K"),
        glyph: None,
        name: |language| tr!(language, "edit.command.copy_pgn"),
    },
    CommandSpec {
        id: CommandId::CopyFen,
        key: game_key("copy-fen", "Main+Shift+K"),
        glyph: None,
        name: |language| tr!(language, "edit.command.copy_fen"),
    },
    CommandSpec {
        id: CommandId::SaveImage,
        key: game_key("save-image", "Main+Shift+I"),
        glyph: None,
        name: |language| tr!(language, "edit.command.save_image"),
    },
    CommandSpec {
        id: CommandId::OpenMenu,
        key: game_key("open-menu", "Shift+F10, Menu"),
        glyph: None,
        name: |language| tr!(language, "edit.command.open_menu"),
    },
    CommandSpec {
        id: CommandId::ShowMoves,
        key: game_key("show-moves", "A"),
        glyph: None,
        name: |language| tr!(language, "edit.command.show_moves"),
    },
    CommandSpec {
        id: CommandId::ShowExplorer,
        key: game_key("show-explorer", "B"),
        glyph: None,
        name: |language| tr!(language, "edit.command.show_explorer"),
    },
    CommandSpec {
        id: CommandId::ShowReport,
        key: game_key("show-report", "R"),
        glyph: None,
        name: |language| tr!(language, "edit.command.show_report"),
    },
    CommandSpec {
        id: CommandId::ShowInfo,
        key: game_key("show-info", "I"),
        glyph: None,
        name: |language| tr!(language, "edit.command.show_info"),
    },
    CommandSpec {
        id: CommandId::ReviewGame,
        key: game_key("review-game", "F12"),
        glyph: None,
        name: |language| tr!(language, "edit.command.review_game"),
    },
    CommandSpec {
        id: CommandId::ToggleEvaluation,
        key: game_key("toggle-evaluation", "Z"),
        glyph: None,
        name: |language| tr!(language, "edit.command.toggle_evaluation"),
    },
    CommandSpec {
        id: CommandId::ToggleEngines,
        key: game_key("toggle-engines", "Main+A"),
        glyph: None,
        name: |language| tr!(language, "edit.command.toggle_engines"),
    },
    CommandSpec {
        id: CommandId::ToggleMoves,
        key: game_key("toggle-moves", "Main+B"),
        glyph: None,
        name: |language| tr!(language, "edit.command.toggle_moves"),
    },
    CommandSpec {
        id: CommandId::PreviousGame,
        key: game_key("previous-game", "PageUp"),
        glyph: None,
        name: |language| tr!(language, "edit.command.previous_game"),
    },
    CommandSpec {
        id: CommandId::NextGame,
        key: game_key("next-game", "PageDown"),
        glyph: None,
        name: |language| tr!(language, "edit.command.next_game"),
    },
];
