use std::collections::VecDeque;

use crate::game_tree::{GameTree, NodeId};

use super::apply_change::{Change, apply_change};
use super::build_plan::{SelectionPlan, build_plan};
use super::{Applied, Edit, EditError, Revision};

const MAX_UNDO_STEPS: usize = 500;
const MAX_HISTORY_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone, Copy)]
struct CursorState {
    revision: Revision,
    selection: NodeId,
}

struct HistoryEntry {
    ops: Vec<Change>,
    before: CursorState,
    after: CursorState,
    merge_key: Option<NodeId>,
    bytes: usize,
}

impl HistoryEntry {
    fn bytes(ops: &[Change]) -> usize {
        ops.iter().map(Change::weight).sum()
    }

    fn new(
        ops: Vec<Change>,
        before: CursorState,
        after: CursorState,
        merge_key: Option<NodeId>,
    ) -> Self {
        let bytes = Self::bytes(&ops);
        Self {
            ops,
            before,
            after,
            merge_key,
            bytes,
        }
    }
}

struct RawApplied {
    undo: Option<Vec<Change>>,
    created: Option<NodeId>,
    merge_node: Option<NodeId>,
}

/// An editable tree with selection, revision and undo history.
pub struct Editor {
    tree: GameTree,
    selected: NodeId,
    revision: Revision,
    next_revision: u64,
    undo_stack: VecDeque<HistoryEntry>,
    redo_stack: Vec<HistoryEntry>,
    history_bytes: usize,
    merge_target: Option<NodeId>,
}

impl Editor {
    /// Creates an editor on `tree` with the root selected.
    pub fn new(tree: GameTree) -> Self {
        let selected = tree.root();
        Self {
            tree,
            selected,
            revision: Revision(0),
            next_revision: 1,
            undo_stack: VecDeque::new(),
            redo_stack: Vec::new(),
            history_bytes: 0,
            merge_target: None,
        }
    }

    /// The current tree.
    pub const fn tree(&self) -> &GameTree {
        &self.tree
    }

    /// Consumes the editor and returns its tree.
    pub fn into_tree(self) -> GameTree {
        self.tree
    }

    /// The selected node.
    pub const fn selected(&self) -> NodeId {
        self.selected
    }

    /// Names the current content. Undo returns to the old value.
    pub const fn revision(&self) -> Revision {
        self.revision
    }

    /// Selects a node. Returns false for an unknown node.
    pub fn select(&mut self, id: NodeId) -> bool {
        if self.tree.node(id).is_none() {
            return false;
        }
        self.selected = id;
        self.merge_target = None;
        true
    }

    /// Applies one edit as one undo step.
    pub fn apply(&mut self, edit: Edit) -> Result<Applied, EditError> {
        self.apply_with(edit, false)
    }

    /// Applies an edit, merging a consecutive edit of the same comment into
    /// the previous undo step when the caller asks for it.
    pub fn apply_merged(&mut self, edit: Edit) -> Result<Applied, EditError> {
        self.apply_with(edit, true)
    }

    fn apply_with(&mut self, edit: Edit, merge_requested: bool) -> Result<Applied, EditError> {
        let before = self.cursor();
        let raw = self.apply_raw(edit)?;
        let Some(undo_ops) = raw.undo else {
            self.merge_target = if merge_requested {
                raw.merge_node
            } else {
                None
            };
            return Ok(Applied {
                changed: false,
                created: raw.created,
            });
        };
        let merge = self.can_merge(raw.merge_node, merge_requested);
        let new_revision = self.next_revision();
        self.revision = new_revision;
        self.clear_redo();
        if merge {
            self.update_merged_entry(new_revision);
        } else {
            let key = if merge_requested {
                raw.merge_node
            } else {
                None
            };
            let entry = HistoryEntry::new(undo_ops, before, self.cursor(), key);
            self.push_undo(entry);
        }
        self.merge_target = if merge_requested {
            raw.merge_node
        } else {
            None
        };
        Ok(Applied {
            changed: true,
            created: raw.created,
        })
    }

    fn apply_raw(&mut self, edit: Edit) -> Result<RawApplied, EditError> {
        let planned = build_plan(&self.tree, self.selected, edit)?;
        let selection = planned.selection;
        if planned.changes.is_empty() {
            self.apply_selection(selection);
            return Ok(RawApplied {
                undo: None,
                created: planned.created,
                merge_node: planned.merge_node,
            });
        }
        let undo = apply_change(&mut self.tree, planned.changes)?;
        self.apply_selection(selection);
        Ok(RawApplied {
            undo: Some(undo),
            created: planned.created,
            merge_node: planned.merge_node,
        })
    }

    fn cursor(&self) -> CursorState {
        CursorState {
            revision: self.revision,
            selection: self.selected,
        }
    }

    fn can_merge(&self, merge_node: Option<NodeId>, merge_requested: bool) -> bool {
        if !merge_requested || !self.redo_stack.is_empty() {
            return false;
        }
        let Some(node) = merge_node else {
            return false;
        };
        self.merge_target == Some(node)
            && self
                .undo_stack
                .back()
                .is_some_and(|entry| entry.merge_key == Some(node))
    }

    fn update_merged_entry(&mut self, new_revision: Revision) {
        if let Some(entry) = self.undo_stack.back_mut() {
            entry.after.revision = new_revision;
            entry.after.selection = self.selected;
        }
    }

    fn apply_selection(&mut self, selection: SelectionPlan) {
        if let SelectionPlan::Node(id) = selection {
            self.selected = id;
        }
    }

    fn next_revision(&mut self) -> Revision {
        let current = Revision(self.next_revision);
        self.next_revision = self.next_revision.saturating_add(1);
        current
    }

    fn clear_redo(&mut self) {
        for entry in self.redo_stack.drain(..) {
            self.history_bytes = self.history_bytes.saturating_sub(entry.bytes);
        }
    }

    fn push_undo(&mut self, entry: HistoryEntry) {
        self.history_bytes = self.history_bytes.saturating_add(entry.bytes);
        self.undo_stack.push_back(entry);
        while self.undo_stack.len() > MAX_UNDO_STEPS {
            self.drop_oldest();
        }
        while self.history_bytes > MAX_HISTORY_BYTES {
            if self.drop_oldest().is_none() {
                break;
            }
        }
    }

    fn drop_oldest(&mut self) -> Option<HistoryEntry> {
        let entry = self.undo_stack.pop_front()?;
        self.history_bytes = self.history_bytes.saturating_sub(entry.bytes);
        Some(entry)
    }

    /// Applies edits all or nothing as one undo step.
    pub fn apply_all(&mut self, edits: Vec<Edit>) -> Result<Applied, EditError> {
        let before = self.cursor();
        let mut blocks: Vec<Vec<Change>> = Vec::new();
        let mut created = None;
        for edit in edits {
            match self.apply_raw(edit) {
                Ok(raw) => {
                    created = raw.created.or(created);
                    blocks.extend(raw.undo);
                }
                Err(error) => {
                    self.rollback_blocks(blocks, before.selection);
                    return Err(error);
                }
            }
        }
        self.merge_target = None;
        if blocks.is_empty() {
            return Ok(Applied {
                changed: false,
                created,
            });
        }
        let mut undo_ops = Vec::new();
        for block in blocks.into_iter().rev() {
            undo_ops.extend(block);
        }
        let new_revision = self.next_revision();
        self.revision = new_revision;
        self.clear_redo();
        let entry = HistoryEntry::new(undo_ops, before, self.cursor(), None);
        self.push_undo(entry);
        Ok(Applied {
            changed: true,
            created,
        })
    }

    fn rollback_blocks(&mut self, blocks: Vec<Vec<Change>>, before_selection: NodeId) {
        for block in blocks.into_iter().rev() {
            match apply_change(&mut self.tree, block) {
                Ok(_) | Err(_) => {}
            }
        }
        self.selected = before_selection;
    }

    /// Undoes the last undo step. Returns false when there is none.
    pub fn undo(&mut self) -> bool {
        let Some(entry) = self.undo_stack.pop_back() else {
            return false;
        };
        self.history_bytes = self.history_bytes.saturating_sub(entry.bytes);
        let forward = match apply_change(&mut self.tree, entry.ops) {
            Ok(ops) => ops,
            Err(_) => return false,
        };
        self.revision = entry.before.revision;
        self.selected = entry.before.selection;
        self.merge_target = None;
        let redo = HistoryEntry::new(forward, entry.before, entry.after, None);
        self.history_bytes = self.history_bytes.saturating_add(redo.bytes);
        self.redo_stack.push(redo);
        true
    }

    /// Redoes the last undone step. Returns false when there is none.
    pub fn redo(&mut self) -> bool {
        let Some(entry) = self.redo_stack.pop() else {
            return false;
        };
        self.history_bytes = self.history_bytes.saturating_sub(entry.bytes);
        let backward = match apply_change(&mut self.tree, entry.ops) {
            Ok(ops) => ops,
            Err(_) => return false,
        };
        self.revision = entry.after.revision;
        self.selected = entry.after.selection;
        self.merge_target = None;
        let undo = HistoryEntry::new(backward, entry.before, entry.after, None);
        self.history_bytes = self.history_bytes.saturating_add(undo.bytes);
        self.undo_stack.push_back(undo);
        true
    }
}
