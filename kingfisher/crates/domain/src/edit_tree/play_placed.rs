//! Planning a played step with an explicit placement as one atomic edit.

use crate::game_tree::{GameTree, NodeId, Step};

use super::apply_change::Change;
use super::build_plan::{
    Planned, SelectionPlan, absorb_unread_changes, normalize_comments_changes, promote_changes,
    require_node,
};
use super::{EditError, PlayPlace};

fn step_of(tree: &GameTree, node: NodeId) -> Option<Step> {
    tree.node(node).and_then(|item| item.step())
}

fn existing_child(tree: &GameTree, parent: NodeId, step: Step) -> Option<NodeId> {
    tree.children(parent)?
        .iter()
        .copied()
        .find(|child| step_of(tree, *child) == Some(step))
}

fn select(node: NodeId) -> Planned {
    Planned {
        changes: Vec::new(),
        selection: SelectionPlan::Node(node),
        created: None,
        merge_node: None,
    }
}

fn new_step_changes(tree: &GameTree, parent: NodeId, step: Step) -> Result<Vec<Change>, EditError> {
    let mut changes = Vec::new();
    absorb_unread_changes(tree, parent, &mut changes)?;
    changes.push(Change::AddStep { parent, step });
    Ok(changes)
}

pub(super) fn plan_play(
    tree: &GameTree,
    selected: NodeId,
    step: Step,
) -> Result<Planned, EditError> {
    plan_variation(tree, selected, step)
}

pub(super) fn plan_play_placed(
    tree: &GameTree,
    selected: NodeId,
    step: Step,
    place: PlayPlace,
) -> Result<Planned, EditError> {
    match place {
        PlayPlace::Variation => plan_variation(tree, selected, step),
        PlayPlace::MainLine => plan_main_line(tree, selected, step),
        PlayPlace::Overwrite => plan_overwrite(tree, selected, step),
    }
}

fn plan_variation(tree: &GameTree, selected: NodeId, step: Step) -> Result<Planned, EditError> {
    require_node(tree, selected)?;
    if let Some(existing) = existing_child(tree, selected, step) {
        return Ok(select(existing));
    }
    let new_id = NodeId(tree.next_id);
    Ok(Planned {
        changes: new_step_changes(tree, selected, step)?,
        selection: SelectionPlan::Node(new_id),
        created: Some(new_id),
        merge_node: None,
    })
}

fn plan_main_line(tree: &GameTree, selected: NodeId, step: Step) -> Result<Planned, EditError> {
    require_node(tree, selected)?;
    if let Some(existing) = existing_child(tree, selected, step) {
        let mut changes = Vec::new();
        promote_changes(tree, selected, existing, &mut changes)?;
        return Ok(Planned {
            changes,
            selection: SelectionPlan::Node(existing),
            created: None,
            merge_node: None,
        });
    }
    let new_id = NodeId(tree.next_id);
    let mut changes = new_step_changes(tree, selected, step)?;
    let mut children = vec![new_id];
    children.extend(tree.children(selected).unwrap_or(&[]).iter().copied());
    changes.push(Change::Children {
        parent: selected,
        children,
    });
    Ok(Planned {
        changes,
        selection: SelectionPlan::Node(new_id),
        created: Some(new_id),
        merge_node: None,
    })
}

struct OverwriteTarget<'a> {
    tree: &'a GameTree,
    selected: NodeId,
    main_child: NodeId,
    remaining: &'a [NodeId],
    step: Step,
}

impl OverwriteTarget<'_> {
    fn finish(self) -> Result<Planned, EditError> {
        if self
            .remaining
            .iter()
            .any(|child| step_of(self.tree, *child) == Some(self.step))
        {
            self.existing()
        } else {
            self.fresh()
        }
    }

    fn existing(self) -> Result<Planned, EditError> {
        let existing = self
            .remaining
            .iter()
            .copied()
            .find(|child| step_of(self.tree, *child) == Some(self.step))
            .ok_or(EditError::UnknownNode(self.main_child))?;
        let mut changes = vec![Change::Remove {
            node: self.main_child,
        }];
        if self.remaining.first() != Some(&existing) {
            let mut children = self.remaining.to_vec();
            children.retain(|child| *child != existing);
            children.insert(0, existing);
            changes.push(Change::Children {
                parent: self.selected,
                children,
            });
        }
        normalize_comments_changes(self.tree, existing, &mut changes)?;
        Ok(Planned {
            changes,
            selection: SelectionPlan::Node(existing),
            created: None,
            merge_node: None,
        })
    }

    fn fresh(self) -> Result<Planned, EditError> {
        let new_id = NodeId(self.tree.next_id);
        let mut changes = vec![Change::Remove {
            node: self.main_child,
        }];
        absorb_unread_changes(self.tree, self.selected, &mut changes)?;
        changes.push(Change::AddStep {
            parent: self.selected,
            step: self.step,
        });
        let mut children = vec![new_id];
        children.extend(self.remaining.iter().copied());
        changes.push(Change::Children {
            parent: self.selected,
            children,
        });
        Ok(Planned {
            changes,
            selection: SelectionPlan::Node(new_id),
            created: Some(new_id),
            merge_node: None,
        })
    }
}

fn plan_overwrite(tree: &GameTree, selected: NodeId, step: Step) -> Result<Planned, EditError> {
    require_node(tree, selected)?;
    let children = tree.children(selected).unwrap_or(&[]);
    let Some(&main_child) = children.first() else {
        return plan_variation(tree, selected, step);
    };
    if step_of(tree, main_child) == Some(step) {
        return plan_variation(tree, selected, step);
    }
    let remaining: Vec<NodeId> = children
        .iter()
        .copied()
        .filter(|child| *child != main_child)
        .collect();
    OverwriteTarget {
        tree,
        selected,
        main_child,
        remaining: &remaining,
        step,
    }
    .finish()
}
