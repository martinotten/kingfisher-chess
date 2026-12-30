//! Playing a step with the user's choice of how it joins the tree.

use kingfisher_domain::edit_tree::{Applied, Edit, EditError, Editor};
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

/// Plays `step` below the selected node using `choice`.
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
    match choice {
        PlayChoice::NewVariation => editor.apply(Edit::Play(step)).map_err(Into::into),
        PlayChoice::NewMainLine => play_new_main(editor, step),
        PlayChoice::Overwrite => overwrite_next(editor, step),
    }
}

fn play_new_main(editor: &mut Editor, step: Step) -> Result<Applied, EditGameError> {
    let parent = editor.selected();
    let applied = editor.apply(Edit::Play(step))?;
    let child = editor.selected();
    if editor
        .tree()
        .children(parent)
        .and_then(|children| children.first())
        != Some(&child)
    {
        editor.apply(Edit::Promote(child))?;
    }
    Ok(applied)
}

fn overwrite_next(editor: &mut Editor, step: Step) -> Result<Applied, EditGameError> {
    let parent = editor.selected();
    let Some(children) = editor.tree().children(parent) else {
        return Err(EditError::UnknownNode(parent).into());
    };
    let Some(main_child) = children.first().copied() else {
        return editor.apply(Edit::Play(step)).map_err(Into::into);
    };
    if editor.tree().node(main_child).and_then(|node| node.step()) == Some(step) {
        return editor.apply(Edit::Play(step)).map_err(Into::into);
    }
    let applied = editor.apply_all(vec![Edit::Delete(main_child), Edit::Play(step)])?;
    let child = editor.selected();
    if editor
        .tree()
        .children(parent)
        .and_then(|children| children.first())
        != Some(&child)
    {
        editor.apply(Edit::Promote(child))?;
    }
    Ok(applied)
}
