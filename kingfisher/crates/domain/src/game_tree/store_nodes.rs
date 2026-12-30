use std::fmt;

use shakmaty::{Chess, Move};

/// Identity of a node inside one [`GameTree`]. Never reused in that tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub(crate) u64);

impl NodeId {
    /// The root id, which is always zero.
    pub const fn root() -> Self {
        Self(0)
    }
}

impl fmt::Display for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// One step in a move tree: a legal chess move or a null move.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Step {
    /// A legal move in the parent position.
    Move(Move),
    /// A null move: the turn passes without touching the board.
    Null,
}

/// A numeric annotation glyph.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Glyph(pub u8);

/// A PGN tag pair. Order and duplicates are preserved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tag {
    /// Tag name as written between the brackets.
    pub name: String,
    /// Decoded tag value.
    pub value: String,
}

impl Tag {
    /// Creates a tag pair.
    pub fn new(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
        }
    }
}

/// The result of a game.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Outcome {
    /// White won.
    WhiteWins,
    /// Black won.
    BlackWins,
    /// The game was drawn.
    Draw,
    /// The game is unfinished or the result is unknown.
    Unknown,
}

impl Outcome {
    /// The PGN result token for this outcome.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::WhiteWins => "1-0",
            Self::BlackWins => "0-1",
            Self::Draw => "1/2-1/2",
            Self::Unknown => "*",
        }
    }

    /// Parses a PGN result token.
    pub fn from_token(token: &str) -> Option<Self> {
        match token {
            "1-0" => Some(Self::WhiteWins),
            "0-1" => Some(Self::BlackWins),
            "1/2-1/2" | "½-½" => Some(Self::Draw),
            "*" => Some(Self::Unknown),
            _ => None,
        }
    }
}

/// One node of a [`GameTree`].
#[derive(Clone, Debug)]
pub struct Node {
    pub(crate) parent: Option<NodeId>,
    pub(crate) children: Vec<NodeId>,
    pub(crate) step: Option<Step>,
    pub(crate) position: Chess,
    pub(crate) comments: Vec<String>,
    pub(crate) starting_comments: Vec<String>,
    pub(crate) glyphs: Vec<Glyph>,
    pub(crate) unread: String,
}

impl Node {
    /// The parent node, or `None` for the root.
    pub const fn parent(&self) -> Option<NodeId> {
        self.parent
    }

    /// Children in order; the first child is the main line.
    pub fn children(&self) -> &[NodeId] {
        &self.children
    }

    /// The step leading to this node, or `None` for the root.
    pub const fn step(&self) -> Option<Step> {
        self.step
    }

    /// The position after this node's step.
    pub const fn position(&self) -> &Chess {
        &self.position
    }

    /// Comments attached to this node, in source order.
    pub fn comments(&self) -> &[String] {
        &self.comments
    }

    /// Comments before the move of a variation's first node.
    pub fn starting_comments(&self) -> &[String] {
        &self.starting_comments
    }

    /// Numeric annotation glyphs attached to this node.
    pub fn glyphs(&self) -> &[Glyph] {
        &self.glyphs
    }

    /// Unread source text following this node.
    pub fn unread(&self) -> &str {
        &self.unread
    }
}

/// A removed subtree together with where it hung in its parent.
#[derive(Clone, Debug)]
pub struct RemovedBranch {
    pub(crate) parent: NodeId,
    pub(crate) slot: usize,
    pub(crate) root: NodeId,
    pub(crate) nodes: Vec<(NodeId, Node)>,
}

impl RemovedBranch {
    /// The parent the branch was removed from.
    pub const fn parent(&self) -> NodeId {
        self.parent
    }

    /// Position among the parent's children where the branch hung.
    pub const fn slot(&self) -> usize {
        self.slot
    }

    /// The root id of the removed subtree.
    pub const fn root(&self) -> NodeId {
        self.root
    }

    /// Number of nodes in the removed subtree.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Whether the branch has no nodes.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
}

/// Errors from tree construction and mutation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TreeError {
    /// The referenced node does not exist.
    UnknownNode(NodeId),
    /// The root node cannot be removed.
    RootNotRemovable,
    /// A step is not legal in the parent position.
    IllegalStep(Step),
    /// A FEN could not be read as a playable position.
    InvalidFen(String),
    /// Restoring or attaching would collide with existing nodes or slots.
    BranchConflict,
    /// The node order is not a permutation of the current children.
    InvalidChildOrder,
    /// The attached branch's step does not fit its new parent.
    IncompatiblePosition,
}

impl fmt::Display for TreeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownNode(id) => write!(f, "unknown node {id}"),
            Self::RootNotRemovable => f.write_str("the root cannot be removed"),
            Self::IllegalStep(step) => write!(f, "illegal step {step:?}"),
            Self::InvalidFen(fen) => write!(f, "invalid FEN: {fen}"),
            Self::BranchConflict => f.write_str("branch conflicts with this tree"),
            Self::InvalidChildOrder => f.write_str("child order does not match the children"),
            Self::IncompatiblePosition => f.write_str("branch does not fit its new parent"),
        }
    }
}

impl std::error::Error for TreeError {}

/// The root id used by every tree.
pub(crate) const ROOT: NodeId = NodeId::root();
