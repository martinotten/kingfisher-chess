//! A flat, cache-friendly notation list derived from the tree.

use kingfisher_domain::game_tree::{GameTree, Glyph, Node, NodeId, Outcome, Step};
use shakmaty::san::SanPlus;
use shakmaty::{Color, Position};

/// One drawable row of the move list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotationItem {
    /// A move with its move number, side, SAN and numeric glyphs.
    Move {
        /// Node reached by the move.
        node: NodeId,
        /// Indentation level; the main line is zero.
        depth: usize,
        /// Move number.
        number: u32,
        /// Side that played the move.
        side: Color,
        /// Standard algebraic notation or `--` for a null move.
        san: String,
        /// Numeric annotation glyphs attached to the move.
        glyphs: Vec<Glyph>,
    },
    /// A comment belonging to a node.
    Comment {
        /// Node the comment belongs to.
        node: NodeId,
        /// Indentation level.
        depth: usize,
        /// Comment text.
        text: String,
    },
    /// The start of an alternative variation.
    VariationStart {
        /// Indentation level of the variation.
        depth: usize,
        /// First node of the variation.
        node: NodeId,
    },
    /// The end of an alternative variation.
    VariationEnd {
        /// Indentation level of the variation.
        depth: usize,
    },
    /// The game result at the end of the list.
    Result(Outcome),
    /// Text that could not be understood as a move.
    Unread {
        /// Node after which the text appeared.
        node: NodeId,
        /// Indentation level.
        depth: usize,
        /// Raw source text.
        text: String,
    },
}

enum Action {
    EnterChildren {
        parent: NodeId,
        depth: usize,
    },
    EmitNode {
        node: NodeId,
        parent: NodeId,
        depth: usize,
    },
    EnterVariation {
        parent: NodeId,
        node: NodeId,
        depth: usize,
    },
    EndVariation {
        depth: usize,
    },
}

/// Builds the flat notation list in one iterative pass.
pub(super) fn build_notation(tree: &GameTree) -> Vec<NotationItem> {
    Builder {
        tree,
        output: Vec::new(),
        stack: Vec::new(),
    }
    .run()
}

struct Builder<'a> {
    tree: &'a GameTree,
    output: Vec<NotationItem>,
    stack: Vec<Action>,
}

impl Builder<'_> {
    fn run(mut self) -> Vec<NotationItem> {
        let root = self.tree.root();
        self.emit_comments(root, 0, true);
        self.emit_comments(root, 0, false);
        self.emit_unread(root, 0);
        self.stack.push(Action::EnterChildren {
            parent: root,
            depth: 0,
        });
        while let Some(action) = self.stack.pop() {
            self.step(&action);
        }
        self.output.push(NotationItem::Result(self.tree.outcome()));
        self.output
    }

    fn step(&mut self, action: &Action) {
        match *action {
            Action::EnterChildren { parent, depth } => self.enter_children(parent, depth),
            Action::EmitNode {
                node,
                parent,
                depth,
            } => self.emit_node(node, parent, depth),
            Action::EnterVariation {
                parent,
                node,
                depth,
            } => {
                self.output
                    .push(NotationItem::VariationStart { depth, node });
                self.stack.push(Action::EndVariation { depth });
                self.stack.push(Action::EnterChildren {
                    parent: node,
                    depth,
                });
                self.stack.push(Action::EmitNode {
                    node,
                    parent,
                    depth,
                });
            }
            Action::EndVariation { depth } => {
                self.output.push(NotationItem::VariationEnd { depth });
            }
        }
    }

    fn enter_children(&mut self, parent: NodeId, depth: usize) {
        let Some(children) = self.tree.children(parent) else {
            return;
        };
        let Some((&main, alternatives)) = children.split_first() else {
            return;
        };
        self.stack.push(Action::EnterChildren {
            parent: main,
            depth,
        });
        for alt in alternatives.iter().rev() {
            self.stack.push(Action::EnterVariation {
                parent,
                node: *alt,
                depth: depth.saturating_add(1),
            });
        }
        self.stack.push(Action::EmitNode {
            node: main,
            parent,
            depth,
        });
    }

    fn emit_node(&mut self, node: NodeId, parent: NodeId, depth: usize) {
        self.emit_comments(node, depth, true);
        self.emit_move(node, parent, depth);
        self.emit_comments(node, depth, false);
        self.emit_unread(node, depth);
    }

    fn emit_move(&mut self, node: NodeId, parent: NodeId, depth: usize) {
        let step = self
            .tree
            .node(node)
            .and_then(Node::step)
            .unwrap_or(Step::Null);
        let position = self
            .tree
            .node(parent)
            .map(Node::position)
            .unwrap_or_else(|| self.tree.start().position());
        let san = match step {
            Step::Null => "--".to_owned(),
            Step::Move(mv) => SanPlus::from_move(position.clone(), mv).to_string(),
        };
        let glyphs = self
            .tree
            .node(node)
            .map(|item| item.glyphs().to_vec())
            .unwrap_or_default();
        self.output.push(NotationItem::Move {
            node,
            depth,
            number: position.fullmoves().get(),
            side: position.turn(),
            san,
            glyphs,
        });
    }

    fn emit_comments(&mut self, node: NodeId, depth: usize, starting: bool) {
        let Some(item) = self.tree.node(node) else {
            return;
        };
        let comments = if starting {
            item.starting_comments()
        } else {
            item.comments()
        };
        for text in comments {
            self.output.push(NotationItem::Comment {
                node,
                depth,
                text: text.clone(),
            });
        }
    }

    fn emit_unread(&mut self, node: NodeId, depth: usize) {
        let Some(item) = self.tree.node(node) else {
            return;
        };
        if !item.unread().is_empty() {
            self.output.push(NotationItem::Unread {
                node,
                depth,
                text: item.unread().to_owned(),
            });
        }
    }
}
