//! Opening of the selected line, cached for the current selection and revision.

use shakmaty::Chess;

use kingfisher_domain::edit_tree::Revision;
use kingfisher_domain::game_tree::NodeId;
use kingfisher_domain::name_opening::{OpeningName, last_named};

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
        let opening = last_named(&path_positions(self));
        *guard = Some(CachedOpening {
            revision,
            selected,
            opening,
        });
        opening
    }
}

fn path_positions(game: &EditedGame) -> Vec<Chess> {
    let tree = game.tree();
    let mut positions = Vec::new();
    let mut node = game.selected();
    while let Some(current) = tree.node(node) {
        positions.push(current.position().clone());
        let Some(parent) = current.parent() else {
            break;
        };
        node = parent;
    }
    positions.reverse();
    positions
}
