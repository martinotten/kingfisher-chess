//! Opening of the selected line, cached for the current selection and revision.

use kingfisher_domain::edit_tree::Revision;
use kingfisher_domain::game_tree::NodeId;
use kingfisher_domain::name_opening::{OpeningName, find_opening};

use super::EditedGame;

/// The opening computed for one selection of one content revision.
pub(super) struct CachedOpening {
    pub(super) revision: Revision,
    pub(super) selected: NodeId,
    pub(super) opening: Option<OpeningName>,
}

impl EditedGame {
    /// The opening of the last named position up to the selected move.
    ///
    /// A custom start that is not a known opening has none.
    pub fn opening(&self) -> Option<OpeningName> {
        let revision = self.revision();
        let selected = self.selected();
        let mut guard = match self.opening.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some(cached) = guard.as_ref()
            && cached.revision == revision
            && cached.selected == selected
        {
            return cached.opening;
        }
        let opening = opening_at(self);
        *guard = Some(CachedOpening {
            revision,
            selected,
            opening,
        });
        opening
    }
}

fn opening_at(game: &EditedGame) -> Option<OpeningName> {
    let tree = game.tree();
    let mut node = game.selected();
    while let Some(current) = tree.node(node) {
        if let Some(opening) = find_opening(current.position()) {
            return Some(opening);
        }
        node = current.parent()?;
    }
    None
}
