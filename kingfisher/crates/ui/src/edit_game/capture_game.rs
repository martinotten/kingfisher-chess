//! Snapshot and access closures for one edited game.

use std::rc::Rc;
use std::sync::Arc;

use gpui::App;
use kingfisher_app::edit_game::{EditedGame, GameOrigin, NotationItem, Orientation};
use kingfisher_domain::edit_tree::Revision;
use kingfisher_domain::game_tree::{GameTree, Node, NodeId, Step};
use kingfisher_domain::name_opening::OpeningName;
use shakmaty::{Chess, Square};

/// One immutable view of the edited game, cheap to share between renders.
#[derive(Clone, Debug)]
pub struct GameSnapshot {
    /// The current game tree.
    pub tree: Arc<GameTree>,
    /// The flat notation list built for the current revision.
    pub notation: Arc<Vec<NotationItem>>,
    /// Opening of the last named position up to the selected move.
    pub opening: Option<OpeningName>,
    /// Zero-based number of the game in its PGN file, if it is in one.
    pub file_game: Option<usize>,
    /// The selected node.
    pub selected: NodeId,
    /// Board orientation.
    pub orientation: Orientation,
    /// Current content revision.
    pub revision: Revision,
    /// Revision that was last saved.
    pub saved_revision: Option<Revision>,
    /// Whether an undo step is available.
    pub can_undo: bool,
    /// Whether a redo step is available.
    pub can_redo: bool,
}

impl GameSnapshot {
    /// Captures the visible state of an edited game.
    pub fn capture(game: &EditedGame) -> Self {
        Self {
            tree: Arc::new(game.tree().clone()),
            notation: game.notation(),
            opening: game.opening(),
            file_game: match game.origin() {
                GameOrigin::File(place) => Some(place.index),
                GameOrigin::New | GameOrigin::Database(_) => None,
            },
            selected: game.selected(),
            orientation: game.orientation(),
            revision: game.revision(),
            saved_revision: game.saved_revision(),
            can_undo: game.can_undo(),
            can_redo: game.can_redo(),
        }
    }

    /// The selected node.
    pub fn selected_node(&self) -> Option<&Node> {
        self.tree.node(self.selected)
    }

    /// The position at the selected node.
    pub fn position(&self) -> &Chess {
        self.selected_node()
            .map(Node::position)
            .unwrap_or_else(|| self.tree.start().position())
    }

    /// From and to squares of the selected move, if it is a move.
    pub fn last_move(&self) -> Option<(Square, Square)> {
        match self.selected_node().and_then(Node::step)? {
            Step::Move(mv) => Some((mv.from()?, mv.to())),
            Step::Null => None,
        }
    }

    /// Whether the root is selected.
    pub fn at_root(&self) -> bool {
        self.selected == self.tree.root()
    }
}

/// Closure that reads the state of the view's tab.
pub(crate) type GameReader = Rc<dyn Fn(&App) -> Option<GameSnapshot>>;

/// Closure that changes the view's tab and returns its new state.
pub(crate) type GameUpdater =
    Rc<dyn Fn(&mut App, &mut dyn FnMut(&mut EditedGame)) -> Option<GameSnapshot>>;

/// The read and update closures that connect a view to its owner.
pub struct GameAccess {
    read: GameReader,
    update: GameUpdater,
}

impl GameAccess {
    /// Creates an access from a reader and an updater.
    pub fn new(
        read: impl Fn(&App) -> Option<GameSnapshot> + 'static,
        update: impl Fn(&mut App, &mut dyn FnMut(&mut EditedGame)) -> Option<GameSnapshot> + 'static,
    ) -> Self {
        Self {
            read: Rc::new(read),
            update: Rc::new(update),
        }
    }

    /// Reads the tab's current snapshot, or `None` when the tab is gone.
    pub fn read(&self, cx: &App) -> Option<GameSnapshot> {
        (self.read)(cx)
    }

    /// Applies a change to the tab's game and returns the new snapshot.
    pub(crate) fn update(
        &self,
        cx: &mut App,
        change: &mut dyn FnMut(&mut EditedGame),
    ) -> Option<GameSnapshot> {
        (self.update)(cx, change)
    }
}
