//! Sets the PGN starting tags, using question marks for empty player names.

use kingfisher_domain::edit_tree::Edit;

use super::describe_setup::SideSetup;
use super::edit_move_tree::format_time_control_tag;
use super::error::PlayError;
use super::run_game::GameCore;

impl GameCore {
    pub(super) fn set_initial_tags(&mut self) -> Result<(), PlayError> {
        let time_control =
            format_time_control_tag(&self.setup.white.clock, &self.setup.black.clock);
        let white = pgn_name(&self.setup.white);
        let black = pgn_name(&self.setup.black);
        let date = self.setup.date.clone();
        self.edit(Edit::SetTag {
            name: "White".into(),
            value: white,
        })?;
        self.edit(Edit::SetTag {
            name: "Black".into(),
            value: black,
        })?;
        self.edit(Edit::SetTag {
            name: "Date".into(),
            value: date,
        })?;
        self.edit(Edit::SetOutcome(
            kingfisher_domain::game_tree::Outcome::Unknown,
        ))?;
        self.edit(Edit::SetTag {
            name: "TimeControl".into(),
            value: time_control,
        })?;
        Ok(())
    }
}

fn pgn_name(side: &SideSetup) -> String {
    if side.name.trim().is_empty() {
        "?".into()
    } else {
        side.name.clone()
    }
}
