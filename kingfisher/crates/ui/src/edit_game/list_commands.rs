//! The one list of editor commands: identity, name, default key and glyph.

use kingfisher_domain::game_tree::Glyph;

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
    pub(super) slug: &'static str,
    pub(super) key: &'static str,
    pub(super) glyph: Option<Glyph>,
    pub(super) name: fn(Language) -> &'static str,
}

/// The one table of editor commands: name, default key, slug and glyph.
pub(super) const COMMAND_TABLE: [CommandSpec; 37] = [
    CommandSpec {
        id: CommandId::Previous,
        slug: "previous",
        key: "Left",
        glyph: None,
        name: |language| tr!(language, "edit.command.previous"),
    },
    CommandSpec {
        id: CommandId::Next,
        slug: "next",
        key: "Right",
        glyph: None,
        name: |language| tr!(language, "edit.command.next"),
    },
    CommandSpec {
        id: CommandId::PreviousVariation,
        slug: "previous-variation",
        key: "X",
        glyph: None,
        name: |language| tr!(language, "edit.command.previous_variation"),
    },
    CommandSpec {
        id: CommandId::NextVariation,
        slug: "next-variation",
        key: "C",
        glyph: None,
        name: |language| tr!(language, "edit.command.next_variation"),
    },
    CommandSpec {
        id: CommandId::Start,
        slug: "start",
        key: "Home, Shift+Up",
        glyph: None,
        name: |language| tr!(language, "edit.command.start"),
    },
    CommandSpec {
        id: CommandId::End,
        slug: "end",
        key: "End, Shift+Down",
        glyph: None,
        name: |language| tr!(language, "edit.command.end"),
    },
    CommandSpec {
        id: CommandId::VariationStart,
        slug: "variation-start",
        key: "Up",
        glyph: None,
        name: |language| tr!(language, "edit.command.variation_start"),
    },
    CommandSpec {
        id: CommandId::VariationEnd,
        slug: "variation-end",
        key: "Down",
        glyph: None,
        name: |language| tr!(language, "edit.command.variation_end"),
    },
    CommandSpec {
        id: CommandId::PreviousBranchingPoint,
        slug: "previous-branching",
        key: "Shift+Left",
        glyph: None,
        name: |language| tr!(language, "edit.command.previous_branching"),
    },
    CommandSpec {
        id: CommandId::NextBranchingPoint,
        slug: "next-branching",
        key: "Shift+Right",
        glyph: None,
        name: |language| tr!(language, "edit.command.next_branching"),
    },
    CommandSpec {
        id: CommandId::Flip,
        slug: "flip",
        key: "F",
        glyph: None,
        name: |language| tr!(language, "edit.command.flip"),
    },
    CommandSpec {
        id: CommandId::Undo,
        slug: "undo",
        key: "Z",
        glyph: None,
        name: |language| tr!(language, "edit.command.undo"),
    },
    CommandSpec {
        id: CommandId::Redo,
        slug: "redo",
        key: "Shift+Z",
        glyph: None,
        name: |language| tr!(language, "edit.command.redo"),
    },
    CommandSpec {
        id: CommandId::Delete,
        slug: "delete",
        key: "Delete",
        glyph: None,
        name: |language| tr!(language, "edit.command.delete"),
    },
    CommandSpec {
        id: CommandId::Comment,
        slug: "comment",
        key: "D",
        glyph: None,
        name: |language| tr!(language, "edit.command.comment"),
    },
    CommandSpec {
        id: CommandId::Glyph1,
        slug: "glyph1",
        key: "1",
        glyph: Some(Glyph(3)),
        name: |language| tr!(language, "edit.command.glyph1"),
    },
    CommandSpec {
        id: CommandId::Glyph2,
        slug: "glyph2",
        key: "2",
        glyph: Some(Glyph(1)),
        name: |language| tr!(language, "edit.command.glyph2"),
    },
    CommandSpec {
        id: CommandId::Glyph3,
        slug: "glyph3",
        key: "3",
        glyph: Some(Glyph(5)),
        name: |language| tr!(language, "edit.command.glyph3"),
    },
    CommandSpec {
        id: CommandId::Glyph4,
        slug: "glyph4",
        key: "4",
        glyph: Some(Glyph(6)),
        name: |language| tr!(language, "edit.command.glyph4"),
    },
    CommandSpec {
        id: CommandId::Glyph5,
        slug: "glyph5",
        key: "5",
        glyph: Some(Glyph(2)),
        name: |language| tr!(language, "edit.command.glyph5"),
    },
    CommandSpec {
        id: CommandId::Glyph6,
        slug: "glyph6",
        key: "6",
        glyph: Some(Glyph(4)),
        name: |language| tr!(language, "edit.command.glyph6"),
    },
    CommandSpec {
        id: CommandId::Promote,
        slug: "promote",
        key: "",
        glyph: None,
        name: |language| tr!(language, "edit.command.promote"),
    },
    CommandSpec {
        id: CommandId::MakeMain,
        slug: "make-main",
        key: "",
        glyph: None,
        name: |language| tr!(language, "edit.command.make_main"),
    },
    CommandSpec {
        id: CommandId::ClearShapes,
        slug: "clear-shapes",
        key: "L",
        glyph: None,
        name: |language| tr!(language, "edit.command.clear_shapes"),
    },
    CommandSpec {
        id: CommandId::CopyPgn,
        slug: "copy-pgn",
        key: "K",
        glyph: None,
        name: |language| tr!(language, "edit.command.copy_pgn"),
    },
    CommandSpec {
        id: CommandId::CopyFen,
        slug: "copy-fen",
        key: "Shift+K",
        glyph: None,
        name: |language| tr!(language, "edit.command.copy_fen"),
    },
    CommandSpec {
        id: CommandId::OpenMenu,
        slug: "open-menu",
        key: "Shift+F10",
        glyph: None,
        name: |language| tr!(language, "edit.command.open_menu"),
    },
    CommandSpec {
        id: CommandId::ShowMoves,
        slug: "show-moves",
        key: "A",
        glyph: None,
        name: |language| tr!(language, "edit.command.show_moves"),
    },
    CommandSpec {
        id: CommandId::ShowExplorer,
        slug: "show-explorer",
        key: "B",
        glyph: None,
        name: |language| tr!(language, "edit.command.show_explorer"),
    },
    CommandSpec {
        id: CommandId::ShowReport,
        slug: "show-report",
        key: "R",
        glyph: None,
        name: |language| tr!(language, "edit.command.show_report"),
    },
    CommandSpec {
        id: CommandId::ShowInfo,
        slug: "show-info",
        key: "I",
        glyph: None,
        name: |language| tr!(language, "edit.command.show_info"),
    },
    CommandSpec {
        id: CommandId::ReviewGame,
        slug: "review-game",
        key: "F12",
        glyph: None,
        name: |language| tr!(language, "edit.command.review_game"),
    },
    CommandSpec {
        id: CommandId::ToggleEvaluation,
        slug: "toggle-evaluation",
        key: "Z",
        glyph: None,
        name: |language| tr!(language, "edit.command.toggle_evaluation"),
    },
    CommandSpec {
        id: CommandId::ToggleEngines,
        slug: "toggle-engines",
        key: "A",
        glyph: None,
        name: |language| tr!(language, "edit.command.toggle_engines"),
    },
    CommandSpec {
        id: CommandId::ToggleMoves,
        slug: "toggle-moves",
        key: "B",
        glyph: None,
        name: |language| tr!(language, "edit.command.toggle_moves"),
    },
    CommandSpec {
        id: CommandId::PreviousGame,
        slug: "previous-game",
        key: "PageUp",
        glyph: None,
        name: |language| tr!(language, "edit.command.previous_game"),
    },
    CommandSpec {
        id: CommandId::NextGame,
        slug: "next-game",
        key: "PageDown",
        glyph: None,
        name: |language| tr!(language, "edit.command.next_game"),
    },
];
