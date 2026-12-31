//! How each editing action changes the setup state.

use kingfisher_domain::set_up_position::SetupPosition;

use super::describe_actions::SetupAction;
use super::describe_fields::parse_count;
use super::describe_snapshot::FenError;
use super::run_flow::SetupPositionFlow;

pub(super) fn edit_position(flow: &mut SetupPositionFlow, action: &SetupAction) {
    match action {
        SetupAction::SelectBrush(_)
        | SetupAction::PlacePiece { .. }
        | SetupAction::RemovePiece(_)
        | SetupAction::MovePiece { .. }
        | SetupAction::Clear
        | SetupAction::ResetStart
        | SetupAction::Flip
        | SetupAction::SetTurn(_)
        | SetupAction::ToggleCastling { .. }
        | SetupAction::SetEnPassant(_) => edit_board_action(flow, action),
        SetupAction::SetHalfmove(_)
        | SetupAction::SetFullmove(_)
        | SetupAction::SetFen(_)
        | SetupAction::UseOpening(_) => edit_field_action(flow, action),
        SetupAction::Apply
        | SetupAction::ConfirmApply
        | SetupAction::DismissConfirm
        | SetupAction::Cancel => {}
    }
}

fn edit_board_action(flow: &mut SetupPositionFlow, action: &SetupAction) {
    match action {
        SetupAction::SelectBrush(brush) => flow.brush = *brush,
        SetupAction::PlacePiece { square, piece } => {
            flow.position.set_piece(*square, Some(*piece));
            position_changed(flow);
        }
        SetupAction::RemovePiece(square) => {
            flow.position.set_piece(*square, None);
            position_changed(flow);
        }
        SetupAction::MovePiece { from, to } => {
            flow.position.move_piece(*from, *to);
            position_changed(flow);
        }
        SetupAction::Clear => {
            flow.position.clear();
            // An empty board needs a king first; erasing has nothing left to do.
            flow.brush = Some(shakmaty::Color::White.king());
            position_replaced(flow);
        }
        SetupAction::ResetStart => {
            flow.position.reset_to_start();
            position_replaced(flow);
        }
        SetupAction::Flip => flow.flipped = !flow.flipped,
        SetupAction::SetTurn(turn) => {
            flow.position.set_turn(*turn);
            position_changed(flow);
        }
        SetupAction::ToggleCastling { color, side } => {
            flow.position.toggle_castling(*color, *side);
            position_changed(flow);
        }
        SetupAction::SetEnPassant(square) => {
            flow.position.set_en_passant(*square);
            position_changed(flow);
        }
        _ => {}
    }
}

fn edit_field_action(flow: &mut SetupPositionFlow, action: &SetupAction) {
    match action {
        SetupAction::SetHalfmove(text) => edit_halfmove(flow, text),
        SetupAction::SetFullmove(text) => edit_fullmove(flow, text),
        SetupAction::SetFen(text) => load_fen(flow, text),
        SetupAction::UseOpening(opening) => {
            flow.position = SetupPosition::from_opening(opening.position.clone());
            flow.fen_error = None;
            position_replaced(flow);
        }
        _ => {}
    }
}

fn edit_halfmove(flow: &mut SetupPositionFlow, text: &str) {
    flow.halfmove_text = text.to_owned();
    if let Some(value) = parse_count(&flow.halfmove_text) {
        flow.position.set_halfmoves(value);
        flow.fen_text = flow.position.fen();
    }
    flow.fen_error = None;
}

fn edit_fullmove(flow: &mut SetupPositionFlow, text: &str) {
    flow.fullmove_text = text.to_owned();
    if let Some(value) = parse_count(&flow.fullmove_text) {
        flow.position.set_fullmoves(value);
    }
    flow.fen_text = flow.position.fen();
    flow.fen_error = None;
}

fn load_fen(flow: &mut SetupPositionFlow, text: &str) {
    flow.fen_text = text.to_owned();
    match SetupPosition::from_fen(text) {
        Err(problem) => flow.fen_error = Some(FenError::Syntax(problem)),
        Ok(position) => {
            let problems = position.problems();
            if problems.is_empty() {
                flow.position = position;
                flow.halfmove_text = flow.position.halfmoves().to_string();
                flow.fullmove_text = flow.position.fullmoves().to_string();
                flow.fen_error = None;
            } else {
                flow.fen_error = Some(FenError::Illegal(problems));
            }
        }
    }
}

fn position_changed(flow: &mut SetupPositionFlow) {
    flow.fen_text = flow.position.fen();
    flow.fen_error = None;
}

fn position_replaced(flow: &mut SetupPositionFlow) {
    flow.fen_text = flow.position.fen();
    flow.halfmove_text = flow.position.halfmoves().to_string();
    flow.fullmove_text = flow.position.fullmoves().to_string();
    flow.fen_error = None;
}
