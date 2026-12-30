//! Writing tags, outcomes and clock comments into the game tree.

use std::time::Duration;

use kingfisher_domain::edit_tree::Edit;
use kingfisher_domain::game_tree::{NodeId, Outcome};
use kingfisher_domain::read_comment::set_clock;
use kingfisher_domain::run_clock::{Millis, Period, TimeControl};

use super::describe_game::{GameResult, WinReason};
use super::error::PlayError;
use super::run_game::GameCore;

impl GameCore {
    pub(super) fn set_move_clock(
        &mut self,
        node: NodeId,
        clock: Option<Millis>,
    ) -> Result<(), PlayError> {
        let Some(clock) = clock else {
            return Ok(());
        };
        let comment = set_clock("", Some(Duration::from_millis(clock.0)));
        if comment.is_empty() {
            return Ok(());
        }
        self.edit(Edit::SetComment { node, text: comment })
    }

    pub(super) fn set_result_tags(&mut self, result: GameResult) -> Result<(), PlayError> {
        self.edit(Edit::SetOutcome(outcome_of(result)))?;
        let termination = termination_of(result);
        self.edit(Edit::SetTag {
            name: "Termination".into(),
            value: termination.into(),
        })?;
        Ok(())
    }

    pub(super) fn clear_result_tags(&mut self) -> Result<(), PlayError> {
        self.edit(Edit::SetOutcome(Outcome::Unknown))?;
        self.edit(Edit::RemoveTag {
            name: "Termination".into(),
        })?;
        Ok(())
    }
}

fn outcome_of(result: GameResult) -> Outcome {
    match result {
        GameResult::WhiteWins(_) => Outcome::WhiteWins,
        GameResult::BlackWins(_) => Outcome::BlackWins,
        GameResult::Draw(_) => Outcome::Draw,
        GameResult::Aborted => Outcome::Unknown,
    }
}

fn termination_of(result: GameResult) -> &'static str {
    match result {
        GameResult::Aborted => "Abandoned",
        GameResult::WhiteWins(WinReason::Timeout) | GameResult::BlackWins(WinReason::Timeout) => {
            "Time forfeit"
        }
        GameResult::WhiteWins(WinReason::IllegalMove)
        | GameResult::BlackWins(WinReason::IllegalMove) => "Rules infraction",
        GameResult::WhiteWins(WinReason::Abandonment)
        | GameResult::BlackWins(WinReason::Abandonment) => "Abandoned",
        _ => "Normal",
    }
}

pub(super) fn format_time_control_tag(white: &TimeControl, black: &TimeControl) -> String {
    if white == black {
        return format_control(white);
    }
    format!("{}/{}", format_control(white), format_control(black))
}

fn format_control(control: &TimeControl) -> String {
    match control {
        TimeControl::Unlimited => "-".into(),
        TimeControl::Timed(periods) => periods
            .iter()
            .map(period_tag)
            .collect::<Vec<_>>()
            .join(":"),
    }
}

fn period_tag(period: &Period) -> String {
    let time = seconds(period.time);
    let increment = seconds(period.increment);
    match period.moves {
        Some(moves) => format!("{moves}/{time}+{increment}"),
        None => format!("{time}+{increment}"),
    }
}

fn seconds(millis: Millis) -> String {
    let whole = millis.0 / 1_000;
    let rest = millis.0 % 1_000;
    if rest == 0 {
        whole.to_string()
    } else {
        format!("{whole}.{rest:03}")
    }
}
