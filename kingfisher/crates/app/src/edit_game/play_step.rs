//! Playing a step with the user's choice of how it joins the tree.

use kingfisher_domain::edit_tree::{Applied, Edit, Editor, PlayPlace};
use kingfisher_domain::game_tree::Step;

use super::error::EditGameError;

/// How a played step is placed when the selected node already has a next move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayChoice {
    /// Add the step as an alternative variation.
    NewVariation,
    /// Add the step and make it the first child (main line).
    NewMainLine,
    /// Replace the existing main-line next move and its continuation.
    Overwrite,
}

/// Plays `step` below the selected node using `choice` as one undo step.
///
/// # Errors
///
/// Returns [`EditGameError::Edit`] when the step is not legal at the selected
/// position or the node no longer exists.
pub(super) fn play_step(
    editor: &mut Editor,
    step: Step,
    choice: PlayChoice,
) -> Result<Applied, EditGameError> {
    let place = match choice {
        PlayChoice::NewVariation => PlayPlace::Variation,
        PlayChoice::NewMainLine => PlayPlace::MainLine,
        PlayChoice::Overwrite => PlayPlace::Overwrite,
    };
    editor
        .apply(Edit::PlayPlaced { step, place })
        .map_err(Into::into)
}
