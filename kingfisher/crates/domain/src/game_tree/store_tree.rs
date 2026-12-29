use std::collections::HashMap;
use std::fmt;
use std::str::FromStr;

use shakmaty::fen::Fen;
use shakmaty::{CastlingMode, Chess, Move};

/// The standard starting position in FEN notation.
pub const INITIAL_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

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

/// The position a game starts from, with the castling rules it uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartPosition {
    fen: String,
    position: Chess,
    castling_mode: CastlingMode,
    standard: bool,
}

impl StartPosition {
    /// The ordinary initial chess position.
    pub fn standard() -> Self {
        let position = Chess::new();
        Self {
            fen: INITIAL_FEN.to_owned(),
            position,
            castling_mode: CastlingMode::Standard,
            standard: true,
        }
    }

    /// Parses a FEN and detects whether standard or Chess960 castling applies.
    ///
    /// # Errors
    ///
    /// Returns [`TreeError::InvalidFen`] when the FEN is not a playable
    /// standard chess position.
    pub fn from_fen(fen: &str) -> Result<Self, TreeError> {
        let trimmed = fen.trim();
        let parsed = Fen::from_str(trimmed).map_err(|_| TreeError::InvalidFen(trimmed.into()))?;
        let mode = CastlingMode::detect(parsed.as_setup());
        Self::build(trimmed, parsed, mode)
    }

    /// Parses a FEN with an explicit castling mode.
    ///
    /// # Errors
    ///
    /// Returns [`TreeError::InvalidFen`] when the FEN is not a playable
    /// position under `mode`.
    pub fn from_fen_with_mode(fen: &str, mode: CastlingMode) -> Result<Self, TreeError> {
        let trimmed = fen.trim();
        let parsed = Fen::from_str(trimmed).map_err(|_| TreeError::InvalidFen(trimmed.into()))?;
        Self::build(trimmed, parsed, mode)
    }

    fn build(trimmed: &str, parsed: Fen, mode: CastlingMode) -> Result<Self, TreeError> {
        let position = parsed
            .clone()
            .into_position::<Chess>(mode)
            .map_err(|_| TreeError::InvalidFen(trimmed.to_owned()))?;
        let standard = mode == CastlingMode::Standard && parsed.as_setup() == &initial_setup();
        Ok(Self {
            fen: if standard {
                INITIAL_FEN.to_owned()
            } else {
                trimmed.to_owned()
            },
            position,
            castling_mode: mode,
            standard,
        })
    }

    /// The FEN this position was built from.
    pub fn fen(&self) -> &str {
        &self.fen
    }

    /// The starting position.
    pub fn position(&self) -> &Chess {
        &self.position
    }

    /// The castling rules used for this game.
    pub const fn castling_mode(&self) -> CastlingMode {
        self.castling_mode
    }

    /// Whether this is the ordinary initial position with standard castling.
    pub const fn is_standard(&self) -> bool {
        self.standard
    }

    pub(crate) fn tags_for_writing(&self) -> Vec<Tag> {
        if self.standard {
            return Vec::new();
        }
        let mut tags = vec![Tag::new("SetUp", "1"), Tag::new("FEN", &self.fen)];
        if self.castling_mode.is_chess960() && self.fen == INITIAL_FEN {
            tags.push(Tag::new("Variant", "Chess960"));
        }
        tags
    }
}

impl Default for StartPosition {
    fn default() -> Self {
        Self::standard()
    }
}

fn initial_setup() -> shakmaty::Setup {
    shakmaty::Setup::initial()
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

/// The complete root contents of a tree, used to undo a start replacement.
#[derive(Clone, Debug)]
pub(crate) struct RootState {
    pub(crate) start: StartPosition,
    pub(crate) root: Node,
    pub(crate) nodes: Vec<(NodeId, Node)>,
}

impl PartialEq for RootState {
    fn eq(&self, other: &Self) -> bool {
        self.start == other.start
            && self.root == other.root
            && self.nodes.len() == other.nodes.len()
            && self.nodes.iter().all(|(id, node)| {
                other
                    .nodes
                    .iter()
                    .find(|(other_id, _)| other_id == id)
                    .is_some_and(|(_, other_node)| node == other_node)
            })
    }
}

impl Eq for RootState {}

/// A tree of chess positions with stable node ids.
#[derive(Clone, Debug)]
pub struct GameTree {
    pub(crate) nodes: HashMap<NodeId, Node>,
    pub(crate) start: StartPosition,
    pub(crate) tags: Vec<Tag>,
    pub(crate) outcome: Outcome,
    pub(crate) next_id: u64,
}

impl GameTree {
    /// Creates a tree with only a root at `start`.
    pub fn new(start: StartPosition) -> Self {
        let root = Node::root(&start.position);
        let mut nodes = HashMap::new();
        nodes.insert(ROOT, root);
        Self {
            nodes,
            tags: start.tags_for_writing(),
            start,
            outcome: Outcome::Unknown,
            next_id: 1,
        }
    }

    /// Creates a tree with an explicit tag list, preserving the order.
    pub(crate) fn from_parts(start: StartPosition, tags: Vec<Tag>, outcome: Outcome) -> Self {
        let mut tree = Self {
            nodes: HashMap::new(),
            tags,
            start,
            outcome,
            next_id: 1,
        };
        let node = Node::root(tree.start.position());
        tree.nodes.insert(ROOT, node);
        tree
    }

    /// The root id.
    pub const fn root(&self) -> NodeId {
        ROOT
    }

    /// Looks up a node by id.
    pub fn node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(&id)
    }

    pub(crate) fn node_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        self.nodes.get_mut(&id)
    }

    /// The starting position of the game.
    pub const fn start(&self) -> &StartPosition {
        &self.start
    }

    /// All tags in source order, including duplicates.
    pub fn tags(&self) -> &[Tag] {
        &self.tags
    }

    /// Sets the complete tag list, used by the editor and parser.
    pub(crate) fn set_tags(&mut self, tags: Vec<Tag>) {
        self.tags = tags;
    }

    /// The outcome of the game.
    pub const fn outcome(&self) -> Outcome {
        self.outcome
    }

    /// Sets the outcome, used by the editor and parser.
    pub(crate) fn set_outcome(&mut self, outcome: Outcome) {
        self.outcome = outcome;
    }

    /// Adds `step` below `parent`, returning an existing child for the same
    /// step or creating a new node.
    ///
    /// # Errors
    ///
    /// Returns [`TreeError::UnknownNode`] for a missing parent and
    /// [`TreeError::IllegalStep`] when the step is not legal there.
    pub fn add_step(&mut self, parent: NodeId, step: Step) -> Result<NodeId, TreeError> {
        let node = self
            .nodes
            .get(&parent)
            .ok_or(TreeError::UnknownNode(parent))?;
        if let Some(existing) = node
            .children
            .iter()
            .copied()
            .find(|child| self.nodes.get(child).and_then(Node::step) == Some(step))
        {
            return Ok(existing);
        }
        self.add_step_distinct(parent, step)
    }

    /// Adds `step` as a new child even when a sibling has the same step.
    pub(crate) fn add_step_distinct(
        &mut self,
        parent: NodeId,
        step: Step,
    ) -> Result<NodeId, TreeError> {
        let parent_node = self
            .nodes
            .get(&parent)
            .ok_or(TreeError::UnknownNode(parent))?;
        let position = super::play_step::next_position(&parent_node.position, step)?;
        let id = NodeId(self.next_id);
        self.next_id = self.next_id.saturating_add(1);
        let node = Node {
            parent: Some(parent),
            children: Vec::new(),
            step: Some(step),
            position,
            comments: Vec::new(),
            starting_comments: Vec::new(),
            glyphs: Vec::new(),
            unread: String::new(),
        };
        self.nodes.insert(id, node);
        if let Some(parent_node) = self.nodes.get_mut(&parent) {
            parent_node.children.push(id);
        }
        Ok(id)
    }

    /// Appends a prepared node branch, used when restoring and attaching.
    pub(crate) fn insert_node(&mut self, id: NodeId, node: Node) {
        if id.0 >= self.next_id {
            self.next_id = id.0.saturating_add(1);
        }
        self.nodes.insert(id, node);
    }

    /// Replaces the start position and empties the tree, returning the old
    /// root state so the change can be undone.
    pub(crate) fn replace_start(&mut self, start: StartPosition) -> RootState {
        let old_start = std::mem::replace(&mut self.start, start);
        let old_root = self
            .nodes
            .remove(&ROOT)
            .unwrap_or_else(|| Node::root(self.start.position()));
        let old_nodes: Vec<(NodeId, Node)> = self.nodes.drain().collect();
        self.nodes.insert(ROOT, Node::root(self.start.position()));
        RootState {
            start: old_start,
            root: old_root,
            nodes: old_nodes,
        }
    }

    /// Swaps the complete root state with `state`, returning the old one.
    pub(crate) fn swap_root_state(&mut self, state: RootState) -> RootState {
        let current = self.replace_start(state.start);
        self.nodes.extend(state.nodes);
        self.nodes.insert(ROOT, state.root);
        for id in self.nodes.keys().copied().collect::<Vec<_>>() {
            if id.0 >= self.next_id {
                self.next_id = id.0.saturating_add(1);
            }
        }
        current
    }
}
