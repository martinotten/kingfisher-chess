//! Board column: interactive board, side to move, result, hints and solution.

use gpui::{AnyElement, Context, Div, Role, Stateful, div, prelude::*, px};
use kingfisher_app::solve_puzzles::{HintStep, PuzzleBoardSnapshot, PuzzleOutcome, PuzzleSnapshot};
use shakmaty::Color;

use super::SolvePuzzlesView;
use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::enter_move::square_name;
use crate::translate_text::{Language, tr, tr_args};

impl SolvePuzzlesView {
    pub(super) fn render_board_area(
        &self,
        snapshot: &PuzzleSnapshot,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let Some(board) = snapshot.board.as_ref() else {
            return self.render_no_board(snapshot, language, cx);
        };
        let board_box = div()
            .id("puzzle-board")
            .debug_selector(|| "puzzle-board".to_owned())
            .role(Role::Group)
            .aria_label(board_aria(language, snapshot, board))
            .aria_description(board_description(language, snapshot, board))
            .flex()
            .items_center()
            .justify_center()
            .min_w_0()
            .flex_1()
            .child(self.board.clone());
        let status = self.render_board_status(snapshot, board, cx);
        div()
            .id("puzzle-board-panel")
            .debug_selector(|| "puzzle-board-panel".to_owned())
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .size_full()
            .min_w_0()
            .min_h_0()
            .rounded(px(theme.radius.md))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel)
            .p(px(theme.spacing.sm))
            .child(board_box)
            .child(status)
    }

    fn render_no_board(
        &self,
        snapshot: &PuzzleSnapshot,
        language: Language,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let text = if snapshot.loading_next || snapshot.loading_open {
            tr!(language, "solve.loading.puzzle")
        } else {
            tr!(language, "solve.no_puzzle")
        };
        div()
            .id("puzzle-board-empty")
            .debug_selector(|| "puzzle-board-empty".to_owned())
            .role(Role::Group)
            .aria_label(text)
            .flex()
            .items_center()
            .justify_center()
            .size_full()
            .rounded(px(theme.radius.md))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel)
            .child(text)
    }

    fn render_board_status(
        &self,
        snapshot: &PuzzleSnapshot,
        board: &PuzzleBoardSnapshot,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let style = StatusStyle { language, theme };
        let mut children = status_lines(snapshot, board, style);
        if snapshot.loading_next {
            children.push(
                div()
                    .id("solve-loading-next")
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "solve.loading.next"))
                    .into_any_element(),
            );
        }
        if board.outcome.is_some() {
            children.push(
                self.render_solution_controls(language, cx)
                    .into_any_element(),
            );
        }
        div()
            .id("solve-status")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .children(children)
    }

    fn render_solution_controls(
        &self,
        language: Language,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let back = Button::new(
            "solve-replay-back",
            tr!(language, "solve.replay.back"),
            ButtonKind::Quiet,
        )
        .disabled(!super::build_commands::command_enabled(
            super::CommandId::ReplayBack,
            self.snapshot.as_deref(),
        ))
        .on_click(cx.listener(|view, _, _, cx| {
            view.dispatch(kingfisher_app::solve_puzzles::PuzzleAction::ReplayBack, cx);
        }))
        .render(cx);
        let forward = Button::new(
            "solve-replay-forward",
            tr!(language, "solve.replay.forward"),
            ButtonKind::Quiet,
        )
        .disabled(!super::build_commands::command_enabled(
            super::CommandId::ReplayForward,
            self.snapshot.as_deref(),
        ))
        .on_click(cx.listener(|view, _, _, cx| {
            view.dispatch(
                kingfisher_app::solve_puzzles::PuzzleAction::ReplayForward,
                cx,
            );
        }))
        .render(cx);
        div()
            .id("solve-solution-controls")
            .flex()
            .items_center()
            .gap(px(theme.spacing.xs))
            .child(back)
            .child(forward)
    }
}

#[derive(Clone, Copy)]
struct StatusStyle {
    language: Language,
    theme: Theme,
}

fn status_lines(
    snapshot: &PuzzleSnapshot,
    board: &PuzzleBoardSnapshot,
    style: StatusStyle,
) -> Vec<AnyElement> {
    let language = style.language;
    let theme = style.theme;
    let mut lines = vec![
        div()
            .id("solve-side-to-move")
            .text_size(px(theme.text.md))
            .text_color(theme.palette.text)
            .child(side_text(language, board.turn))
            .into_any_element(),
    ];
    if snapshot.opponent_moving {
        lines.push(
            div()
                .id("solve-opponent-moving")
                .debug_selector(|| "solve-opponent-moving".to_owned())
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.accent)
                .child(tr!(language, "solve.opponent_moving"))
                .into_any_element(),
        );
    }
    if let Some(queued) = &snapshot.queued_move {
        lines.push(
            div()
                .id("solve-move-queued")
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.muted_text)
                .child(tr_args!(language, "solve.move_queued", "move" => queued.clone()))
                .into_any_element(),
        );
    }
    append_outcome_lines(board, style, &mut lines);
    lines
}

fn append_outcome_lines(
    board: &PuzzleBoardSnapshot,
    style: StatusStyle,
    lines: &mut Vec<AnyElement>,
) {
    let language = style.language;
    let theme = style.theme;
    if let Some(result) = result_text(language, board) {
        lines.push(
            div()
                .id("solve-result")
                .debug_selector(|| "solve-result".to_owned())
                .text_size(px(theme.text.md))
                .text_color(result_colour(board, theme))
                .child(result)
                .into_any_element(),
        );
    }
    if let Some(hint) = hint_text(language, board) {
        lines.push(
            div()
                .id("solve-hint")
                .debug_selector(|| "solve-hint".to_owned())
                .role(Role::Group)
                .aria_label(hint.clone())
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.text)
                .child(hint)
                .into_any_element(),
        );
    }
    if let Some(solution) = solution_text(language, board) {
        lines.push(
            div()
                .id("solve-solution-line")
                .debug_selector(|| "solve-solution-line".to_owned())
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.muted_text)
                .child(solution)
                .into_any_element(),
        );
    }
}

fn side_text(language: Language, turn: Color) -> String {
    let side = match turn {
        Color::White => tr!(language, "solve.colour.white"),
        Color::Black => tr!(language, "solve.colour.black"),
    };
    tr_args!(language, "solve.to_move", "side" => side)
}

fn result_text(language: Language, board: &PuzzleBoardSnapshot) -> Option<String> {
    board.outcome.map(|outcome| match outcome {
        PuzzleOutcome::Solved => tr!(language, "solve.result.solved").to_owned(),
        PuzzleOutcome::SolvedWithHelp => tr!(language, "solve.result.helped").to_owned(),
        PuzzleOutcome::Failed if board.hint == HintStep::Solution => {
            tr!(language, "solve.result.solution").to_owned()
        }
        PuzzleOutcome::Failed => tr!(language, "solve.result.wrong").to_owned(),
    })
}

fn result_colour(board: &PuzzleBoardSnapshot, theme: Theme) -> gpui::Rgba {
    match board.outcome {
        Some(PuzzleOutcome::Solved | PuzzleOutcome::SolvedWithHelp) => theme.palette.accent,
        Some(PuzzleOutcome::Failed) => theme.palette.danger,
        None => theme.palette.text,
    }
}

fn hint_text(language: Language, board: &PuzzleBoardSnapshot) -> Option<String> {
    match board.hint {
        HintStep::Piece => board.hint_piece.map(|square| {
            tr_args!(
                language,
                "solve.hint.piece",
                "square" => square_name(square)
            )
        }),
        HintStep::Target => board.hint_piece.zip(board.hint_target).map(|(from, to)| {
            tr_args!(
                language,
                "solve.hint.target",
                "from" => square_name(from),
                "to" => square_name(to)
            )
        }),
        HintStep::Solution => Some(tr!(language, "solve.hint.solution").to_owned()),
        HintStep::None => None,
    }
}

fn solution_text(language: Language, board: &PuzzleBoardSnapshot) -> Option<String> {
    let show = matches!(
        board.outcome,
        Some(PuzzleOutcome::Solved | PuzzleOutcome::SolvedWithHelp)
    ) || board.hint == HintStep::Solution;
    if !show {
        return None;
    }
    let moves = board.solution.join(" ");
    Some(tr_args!(language, "solve.solution.line", "moves" => moves))
}

fn board_aria(
    language: Language,
    snapshot: &PuzzleSnapshot,
    board: &PuzzleBoardSnapshot,
) -> String {
    let side = side_text(language, board.turn);
    let last = match board.last_move {
        Some((from, to)) => tr_args!(
            language,
            "solve.aria.last_move",
            "from" => square_name(from),
            "to" => square_name(to)
        ),
        None => tr!(language, "solve.aria.no_last_move").to_owned(),
    };
    let mut text = tr_args!(language, "solve.aria.board", "side" => side, "last" => last);
    if let Some(result) = result_text(language, board) {
        text.push(' ');
        text.push_str(&tr_args!(language, "solve.aria.result", "result" => result));
    }
    if let Some(hint) = hint_text(language, board) {
        text.push(' ');
        text.push_str(&hint);
    }
    if snapshot.opponent_moving {
        text.push(' ');
        text.push_str(tr!(language, "solve.opponent_moving"));
    }
    text
}

fn board_description(
    language: Language,
    _snapshot: &PuzzleSnapshot,
    board: &PuzzleBoardSnapshot,
) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(result) = result_text(language, board) {
        parts.push(result);
    }
    if let Some(hint) = hint_text(language, board) {
        parts.push(hint);
    }
    if let Some(solution) = solution_text(language, board) {
        parts.push(solution);
    }
    if parts.is_empty() {
        tr!(language, "solve.aria.empty_description").to_owned()
    } else {
        parts.join(" · ")
    }
}
