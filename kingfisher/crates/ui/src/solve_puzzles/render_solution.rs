//! The solution line in SAN notation with the played part highlighted.

use gpui::{Stateful, div, prelude::*, px};
use kingfisher_app::solve_puzzles::{HintStep, PuzzleBoardSnapshot, PuzzleOutcome};

use crate::apply_theme::Theme;
use crate::translate_text::{Language, tr, tr_args};
use crate::write_moves::PieceNames;

fn solution_visible(board: &PuzzleBoardSnapshot) -> bool {
    matches!(
        board.outcome,
        Some(PuzzleOutcome::Solved | PuzzleOutcome::SolvedWithHelp)
    ) || board.hint == HintStep::Solution
}

pub(super) fn solution_text(language: Language, board: &PuzzleBoardSnapshot) -> Option<String> {
    if !solution_visible(board) {
        return None;
    }
    let moves = board.solution_san.join(" ");
    Some(tr_args!(language, "solve.solution.line", "moves" => moves))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SolutionToken {
    pub(super) text: String,
    pub(super) played: bool,
}

pub(super) fn solution_tokens(board: &PuzzleBoardSnapshot) -> Vec<SolutionToken> {
    let played = board.played.len().min(board.solution_san.len());
    board
        .solution_san
        .iter()
        .enumerate()
        .map(|(index, text)| SolutionToken {
            text: text.clone(),
            played: index < played,
        })
        .collect()
}

pub(super) fn solution_element(
    language: Language,
    names: PieceNames,
    board: &PuzzleBoardSnapshot,
    theme: Theme,
) -> Option<Stateful<gpui::Div>> {
    let aria = solution_text(language, board)?;
    let mut line = div()
        .id("solve-solution-line")
        .debug_selector(|| "solve-solution-line".to_owned())
        .role(gpui::Role::Group)
        .aria_label(aria)
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(theme.spacing.xs))
        .w_full()
        .min_w_0()
        .text_size(px(theme.text.sm))
        .child(
            div()
                .text_color(theme.palette.muted_text)
                .child(tr!(language, "solve.solution.label")),
        );
    for (index, token) in solution_tokens(board).into_iter().enumerate() {
        let debug_id = format!("solve-solution-move-{index}");
        line = line.child(
            div()
                .id(debug_id.clone())
                .debug_selector(move || debug_id)
                .text_color(if token.played {
                    theme.palette.accent
                } else {
                    theme.palette.muted_text
                })
                .font_weight(if token.played {
                    gpui::FontWeight::SEMIBOLD
                } else {
                    gpui::FontWeight::NORMAL
                })
                .child(names.write(&token.text)),
        );
    }
    Some(line)
}
