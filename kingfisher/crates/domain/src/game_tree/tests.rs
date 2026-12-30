use shakmaty::{CastlingMode, Chess, Color, Position};

use super::*;

fn same<A: PartialEq<B> + std::fmt::Debug, B: std::fmt::Debug>(actual: A, expected: B) {
    let equal = actual == expected;
    assert!(equal, "{actual:?} != {expected:?}");
    drop(actual);
    drop(expected);
}

fn truth(value: bool) {
    assert!(value);
}

fn play(tree: &mut GameTree, parent: NodeId, text: &str) -> NodeId {
    let pos = tree.node(parent).unwrap().position().clone();
    let mv = shakmaty::uci::UciMove::from_ascii(text.as_bytes())
        .unwrap()
        .to_move(&pos)
        .unwrap();
    tree.add_step(parent, Step::Move(mv)).unwrap()
}

#[test]
fn new_tree_has_only_a_root_and_standard_start() {
    let tree = GameTree::new(StartPosition::standard());
    same(tree.root(), NodeId(0));
    same(tree.node(tree.root()).map(Node::is_root), Some(true));
    truth(tree.node(tree.root()).is_some_and(|n| n.step().is_none()));
    same(tree.tags(), &[]);
    same(tree.outcome(), Outcome::Unknown);
    same(tree.main_line().collect::<Vec<_>>(), vec![tree.root()]);
    same(tree.depth(tree.root()), Some(0));
}

#[test]
fn add_step_reuses_existing_child_and_keeps_ids_unique() {
    let mut tree = GameTree::new(StartPosition::standard());
    let root = tree.root();
    let e4 = play(&mut tree, root, "e2e4");
    let again = play(&mut tree, root, "e2e4");
    same(e4, again);
    same(tree.children(root), Some(&[e4][..]));
    let child = tree.node(e4).unwrap();
    same(child.parent(), Some(root));
    truth(matches!(child.step(), Some(Step::Move(_))));
    same(child.position().turn(), Color::Black);
    same(tree.path_to(e4), Some(vec![root, e4]));
    same(tree.depth(e4), Some(1));
    same(tree.ply(e4), Some(1));
}

#[test]
fn remove_and_restore_keep_ids_and_never_reuse_them() {
    let mut tree = GameTree::new(StartPosition::standard());
    let root = tree.root();
    let e4 = play(&mut tree, root, "e2e4");
    let e5 = play(&mut tree, e4, "e7e5");
    let d4 = play(&mut tree, root, "d2d4");
    let removed = tree.remove(e4).unwrap();
    same(removed.root(), e4);
    same(removed.parent(), root);
    same(removed.slot(), 0);
    same(removed.len(), 2);
    truth(!removed.is_empty());
    truth(tree.node(e4).is_none());
    truth(tree.node(e5).is_none());
    let restored = tree.restore(removed).unwrap();
    same(restored, e4);
    same(tree.depth(e5), Some(2));
    same(tree.children(root), Some(&[e4, d4][..]));
    let next = play(&mut tree, d4, "d7d5");
    truth(next != e4 && next != e5 && next != d4);
}

#[test]
fn remove_rejects_root_and_unknown_nodes() {
    let mut tree = GameTree::new(StartPosition::standard());
    let root = tree.root();
    same(tree.remove(root).unwrap_err(), TreeError::RootNotRemovable);
    let missing = NodeId(42);
    same(
        tree.remove(missing).unwrap_err(),
        TreeError::UnknownNode(missing),
    );
    same(
        tree.add_step(missing, Step::Null).unwrap_err(),
        TreeError::UnknownNode(missing),
    );
}

#[test]
fn null_move_switches_side_and_clears_en_passant_and_rejects_check() {
    let mut tree = GameTree::new(StartPosition::standard());
    let root = tree.root();
    let e4 = play(&mut tree, root, "e2e4");
    let null = tree.add_step(e4, Step::Null).unwrap();
    let pos = tree.node(null).unwrap().position();
    same(pos.turn(), Color::White);
    truth(pos.maybe_ep_square().is_none());
    same(pos.halfmoves(), 1);
    same(pos.fullmoves().get(), 2);
    let e5 = play(&mut tree, e4, "e7e5");
    truth(
        tree.node(e5)
            .unwrap()
            .position()
            .maybe_ep_square()
            .is_some(),
    );
    let null2 = tree.add_step(e5, Step::Null).unwrap();
    truth(
        tree.node(null2)
            .unwrap()
            .position()
            .maybe_ep_square()
            .is_none(),
    );
    let check_fen = "4k3/8/8/8/8/8/4r3/4K3 w - - 0 1";
    let mut checked = GameTree::new(StartPosition::from_fen(check_fen).unwrap());
    let root = checked.root();
    same(
        checked.add_step(root, Step::Null).unwrap_err(),
        TreeError::IllegalStep(Step::Null),
    );
    let illegal = checked.add_step(
        root,
        Step::Move(shakmaty::Move::Normal {
            role: shakmaty::Role::Pawn,
            from: shakmaty::Square::A1,
            capture: None,
            to: shakmaty::Square::A3,
            promotion: None,
        }),
    );
    truth(matches!(illegal, Err(TreeError::IllegalStep(_))));
}

#[test]
fn start_position_reads_fen_and_detects_castling_modes() {
    let standard = StartPosition::from_fen(INITIAL_FEN).unwrap();
    truth(standard.is_standard());
    same(standard.castling_mode(), CastlingMode::Standard);
    same(StartPosition::default(), standard);
    let fen = "r3k2r/8/8/8/8/8/8/R3K2R b KQkq - 0 7";
    let custom = StartPosition::from_fen(fen).unwrap();
    truth(!custom.is_standard());
    same(custom.fen(), fen);
    same(custom.position().turn(), Color::Black);
    same(custom.tags_for_writing().len(), 2);
    let chess960 =
        StartPosition::from_fen("bqnbrkrn/pppppppp/8/8/8/8/PPPPPPPP/BQNBRKRN w KQkq - 0 1")
            .unwrap();
    same(chess960.castling_mode(), CastlingMode::Chess960);
    truth(StartPosition::from_fen("not a fen").is_err());
    truth(StartPosition::from_fen("").is_err());
    let forced = StartPosition::from_fen_with_mode(INITIAL_FEN, CastlingMode::Chess960).unwrap();
    truth(!forced.is_standard());
    truth(
        forced
            .tags_for_writing()
            .iter()
            .any(|tag| tag.name == "Variant"),
    );
}

#[test]
fn navigation_helpers_follow_tree_links() {
    let mut tree = GameTree::new(StartPosition::standard());
    let root = tree.root();
    let e4 = play(&mut tree, root, "e2e4");
    let e5 = play(&mut tree, e4, "e7e5");
    let c5 = play(&mut tree, e4, "c7c5");
    let d4 = play(&mut tree, root, "d2d4");
    same(tree.main_line().collect::<Vec<_>>(), vec![root, e4, e5]);
    same(tree.variations(e4), Some(&[c5][..]));
    same(tree.variations(e5), Some(&[] as &[NodeId]));
    same(tree.next_sibling(e5), Some(c5));
    same(tree.previous_sibling(c5), Some(e5));
    same(tree.previous_sibling(e5), None);
    same(tree.next_sibling(d4), None);
    same(tree.children(e5), Some(&[][..]));
    same(tree.children(NodeId(99)), None);
    same(tree.next_sibling(NodeId(99)), None);
    same(tree.previous_sibling(NodeId(99)), None);
    let descendants: Vec<_> = tree.descendants(e4).unwrap().collect();
    same(descendants, vec![e5, c5]);
    same(tree.descendants(root).unwrap().count(), 4);
    truth(tree.descendants(NodeId(99)).is_none());
    truth(tree.path_to(NodeId(99)).is_none());
    same(
        tree.position_fen(e4).unwrap().split(' ').next(),
        Some("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR"),
    );
}

#[test]
fn attach_checks_slot_conflicts_and_positions() {
    let mut tree = GameTree::new(StartPosition::standard());
    let root = tree.root();
    let e4 = play(&mut tree, root, "e2e4");
    let e5 = play(&mut tree, e4, "e7e5");
    let branch = tree.remove(e4).unwrap();
    let conflict = tree.attach(NodeId(77), 0, branch.clone()).unwrap_err();
    same(conflict, TreeError::UnknownNode(NodeId(77)));
    let bad_slot = tree.attach(root, 2, branch).unwrap_err();
    same(bad_slot, TreeError::BranchConflict);
    let mut wrong = GameTree::new(StartPosition::standard());
    let mut lone = GameTree::new(StartPosition::from_fen("4k3/8/8/8/8/8/8/4K3 w - - 0 1").unwrap());
    let king = lone
        .add_step(
            lone.root(),
            Step::Move(
                shakmaty::uci::UciMove::from_ascii(b"e1e2")
                    .unwrap()
                    .to_move(lone.start().position())
                    .unwrap(),
            ),
        )
        .unwrap();
    let branch = lone.remove(king).unwrap();
    same(
        wrong.attach(wrong.root(), 0, branch.clone()).unwrap_err(),
        TreeError::IncompatiblePosition,
    );
    same(lone.attach(lone.root(), 0, branch).unwrap(), king);
    same(
        lone.attach(
            lone.root(),
            0,
            RemovedBranch {
                parent: lone.root(),
                slot: 0,
                root: NodeId(88),
                nodes: vec![],
            },
        )
        .unwrap_err(),
        TreeError::BranchConflict,
    );
    let _ = e5;
}

#[test]
fn replace_start_swaps_root_state_and_restores_it() {
    let mut tree = GameTree::new(StartPosition::standard());
    let root = tree.root();
    let e4 = play(&mut tree, root, "e2e4");
    tree.node_mut(e4).unwrap().comments.push("note".into());
    let fen = "8/8/8/8/8/8/4K3/7k w - - 0 1";
    let saved = tree.replace_start(StartPosition::from_fen(fen).unwrap());
    truth(tree.node(e4).is_none());
    same(tree.start().fen(), fen);
    let restored = tree.swap_root_state(saved);
    same(
        tree.node(e4).unwrap().comments().to_vec(),
        vec!["note".to_string()],
    );
    same(restored.start.fen(), fen);
    truth(restored.nodes.is_empty());
    same(saved_nodes_len(&restored), 0);
}

fn saved_nodes_len(state: &store_tree::RootState) -> usize {
    state.nodes.len()
}

#[test]
fn errors_display_and_outcomes() {
    let errs = [
        (TreeError::UnknownNode(NodeId(3)), "unknown node 3"),
        (TreeError::RootNotRemovable, "the root cannot be removed"),
        (TreeError::InvalidFen("x".into()), "invalid FEN: x"),
        (TreeError::BranchConflict, "branch conflicts with this tree"),
        (
            TreeError::InvalidChildOrder,
            "child order does not match the children",
        ),
        (
            TreeError::IncompatiblePosition,
            "branch does not fit its new parent",
        ),
    ];
    for (err, text) in errs {
        same(err.to_string(), text.to_string());
    }
    truth(
        TreeError::IllegalStep(Step::Null)
            .to_string()
            .contains("illegal step"),
    );
    same(Outcome::from_token("1-0"), Some(Outcome::WhiteWins));
    same(Outcome::from_token("0-1"), Some(Outcome::BlackWins));
    same(Outcome::from_token("1/2-1/2"), Some(Outcome::Draw));
    same(Outcome::from_token("½-½"), Some(Outcome::Draw));
    same(Outcome::from_token("*"), Some(Outcome::Unknown));
    same(Outcome::from_token("x"), None);
    same(Outcome::WhiteWins.as_str(), "1-0");
    same(Outcome::BlackWins.as_str(), "0-1");
    same(Outcome::Draw.as_str(), "1/2-1/2");
    same(Outcome::Unknown.as_str(), "*");
    let tag = Tag::new("A", "B");
    same((tag.name.as_str(), tag.value.as_str()), ("A", "B"));
    same(NodeId::root().to_string(), "0".to_string());
    same(INITIAL_FEN.split(' ').count(), 6);
}

#[test]
fn trees_compare_structurally_ignoring_ids() {
    let mut first = GameTree::new(StartPosition::standard());
    let root = first.root();
    let a = play(&mut first, root, "e2e4");
    let mut second = GameTree::new(StartPosition::standard());
    let sr = second.root();
    let b = play(&mut second, sr, "e2e4");
    same(&first, &second);
    second.node_mut(b).unwrap().comments.push("x".into());
    assert_ne!(first, second);
    let mut third = GameTree::new(StartPosition::standard());
    let tr = third.root();
    play(&mut third, tr, "d2d4");
    assert_ne!(first, third);
    let mut no_child = GameTree::new(StartPosition::standard());
    let nr = no_child.root();
    let c = play(&mut no_child, nr, "e2e4");
    no_child.remove(c).unwrap();
    assert_ne!(first, no_child);
    let mut changed_start =
        GameTree::new(StartPosition::from_fen("4k3/8/8/8/8/8/8/4K3 w - - 0 1").unwrap());
    assert_ne!(first, changed_start);
    changed_start.set_tags(vec![Tag::new("A", "B")]);
    first.tags.push(Tag::new("A", "B"));
    assert_ne!(first, changed_start);
    let _ = a;
    let _ = Chess::new();
}

#[test]
fn start_position_error_branches_and_tag_ensuring() {
    truth(StartPosition::from_fen_with_mode("not a fen", CastlingMode::Standard).is_err());
    truth(StartPosition::from_fen("8/8/8/8/8/8/8/8 w - - 0 1").is_err());
    let start = StartPosition::from_fen_with_mode(INITIAL_FEN, CastlingMode::Chess960).unwrap();
    let mut tags = vec![Tag::new("SetUp", "1"), Tag::new("FEN", INITIAL_FEN)];
    start.ensure_tags(&mut tags);
    same(tags.last().map(|tag| tag.name.as_str()), Some("Variant"));
    let custom = StartPosition::from_fen("8/8/8/8/8/8/4K3/7k w - - 0 1").unwrap();
    let mut tags = vec![Tag::new("FEN", "old")];
    custom.ensure_tags(&mut tags);
    same(tags.len(), 2);
    same(tags[0].name.as_str(), "SetUp");
    same(tags[1].name.as_str(), "FEN");
}

#[test]
fn root_state_equality_checks_each_field() {
    let mut tree = GameTree::new(StartPosition::standard());
    let root = tree.root();
    let e4 = play(&mut tree, root, "e2e4");
    let state =
        tree.replace_start(StartPosition::from_fen("8/8/8/8/8/8/4K3/7k w - - 0 1").unwrap());
    truth(state == state.clone());
    let mut changed = state.clone();
    changed.movetext_unread = true;
    truth(state != changed);
    let mut changed = state.clone();
    changed.start = StartPosition::from_fen("8/8/8/8/8/8/4K3/7k w - - 0 1").unwrap();
    truth(state != changed);
    let mut changed = state.clone();
    changed.root.comments.push("x".into());
    truth(state != changed);
    let mut changed = state.clone();
    changed.nodes.clear();
    truth(state != changed);
    let mut changed = state.clone();
    if let Some((_, node)) = changed.nodes.first_mut() {
        node.comments.push("different".into());
    }
    truth(state != changed);
    let mut changed = state.clone();
    if let Some((id, _)) = changed.nodes.first_mut() {
        *id = NodeId(77);
    }
    truth(state != changed);
    let _ = e4;
}

#[test]
fn tree_internal_mutations_and_corruption_branches() {
    let mut tree = GameTree::new(StartPosition::standard());
    truth(tree.add_step_distinct(NodeId(99), Step::Null).is_err());
    let node = Node::root(StartPosition::standard().position());
    tree.insert_node(NodeId(5), node);
    same(tree.next_id, 6);
    tree.insert_node(NodeId(1), Node::root(StartPosition::standard().position()));
    same(tree.next_id, 6);
    let state = tree.replace_start(StartPosition::standard());
    tree.next_id = 1;
    let swapped = tree.swap_root_state(state);
    truth(tree.next_id >= 6);
    let _ = swapped;

    let mut corrupt = GameTree::new(StartPosition::standard());
    let corrupt_root = corrupt.root();
    let e4 = play(&mut corrupt, corrupt_root, "e2e4");
    corrupt
        .node_mut(corrupt.root())
        .unwrap()
        .children
        .push(NodeId(88));
    let ids: Vec<_> = corrupt.descendants(corrupt.root()).unwrap().collect();
    same(ids.len(), 2);
    corrupt
        .node_mut(corrupt.root())
        .unwrap()
        .children
        .truncate(1);
    corrupt.node_mut(e4).unwrap().parent = Some(NodeId(88));
    same(corrupt.next_sibling(e4), None);
    same(corrupt.previous_sibling(e4), None);
    corrupt.node_mut(e4).unwrap().parent = Some(corrupt.root());
    corrupt.node_mut(corrupt.root()).unwrap().children.clear();
    same(corrupt.next_sibling(e4), None);
    same(corrupt.previous_sibling(e4), None);
    corrupt.nodes.remove(&corrupt.root());
    let other = GameTree::new(StartPosition::standard());
    truth(!super::navigate_tree::same_structure(&corrupt, &other));
}
#[test]
fn remove_branch_conflicts_and_attach_errors() {
    let mut tree = GameTree::new(StartPosition::standard());
    let root = tree.root();
    let e4 = play(&mut tree, root, "e2e4");
    let e5 = play(&mut tree, e4, "e7e5");
    let mut orphan = Node::root(StartPosition::standard().position());
    orphan.parent = None;
    tree.insert_node(NodeId(50), orphan);
    same(
        tree.remove(NodeId(50)).unwrap_err(),
        TreeError::RootNotRemovable,
    );
    tree.node_mut(e4).unwrap().parent = Some(NodeId(77));
    same(tree.remove(e4).unwrap_err(), TreeError::BranchConflict);
    tree.node_mut(e4).unwrap().parent = Some(root);
    tree.node_mut(root).unwrap().children.clear();
    same(tree.remove(e4).unwrap_err(), TreeError::BranchConflict);
    tree.node_mut(root).unwrap().children.push(e4);
    let branch = tree.remove(e4).unwrap();
    same(branch.len(), 2);
    same(tree.attach(root, 0, branch.clone()).unwrap(), e4);
    same(
        tree.attach(root, 0, branch).unwrap_err(),
        TreeError::BranchConflict,
    );
    let _ = e5;
}

#[test]
fn attach_rejects_empty_mismatched_and_stepless_branches() {
    let mut tree = GameTree::new(StartPosition::standard());
    let root = tree.root();
    let empty = RemovedBranch {
        parent: root,
        slot: 0,
        root: NodeId(70),
        nodes: Vec::new(),
    };
    same(
        tree.attach(root, 0, empty).unwrap_err(),
        TreeError::BranchConflict,
    );
    let missing = RemovedBranch {
        parent: root,
        slot: 0,
        root: NodeId(70),
        nodes: vec![(NodeId(71), Node::root(StartPosition::standard().position()))],
    };
    same(
        tree.attach(root, 0, missing).unwrap_err(),
        TreeError::BranchConflict,
    );
    let no_step = RemovedBranch {
        parent: root,
        slot: 0,
        root: NodeId(72),
        nodes: vec![(NodeId(72), Node::root(StartPosition::standard().position()))],
    };
    same(
        tree.attach(root, 0, no_step).unwrap_err(),
        TreeError::IncompatiblePosition,
    );
}

#[test]
fn collect_subtree_skips_missing_child_ids() {
    let mut tree = GameTree::new(StartPosition::standard());
    let root = tree.root();
    let e4 = play(&mut tree, root, "e2e4");
    tree.node_mut(e4).unwrap().children.push(NodeId(90));
    let branch = tree.remove(e4).unwrap();
    same(branch.len(), 1);
}

#[test]
fn node_accessors_and_field_inequality_are_exact() {
    let mut tree = GameTree::new(StartPosition::standard());
    let root = tree.root();
    let e4 = play(&mut tree, root, "e2e4");
    tree.node_mut(e4).unwrap().comments.push("c".into());
    tree.node_mut(e4)
        .unwrap()
        .starting_comments
        .push("s".into());
    tree.node_mut(e4).unwrap().glyphs.push(Glyph(3));
    tree.node_mut(e4).unwrap().unread.push('u');
    let node = tree.node(e4).unwrap();
    truth(!node.is_root());
    truth(tree.node(root).unwrap().is_root());
    same(node.parent(), Some(root));
    same(node.comments().to_vec(), vec!["c".to_string()]);
    same(node.starting_comments().to_vec(), vec!["s".to_string()]);
    same(node.glyphs().to_vec(), vec![Glyph(3)]);
    same(node.unread(), "u");
    same(node.children().len(), 0);
    same(node.position().turn(), Color::Black);
    let base = tree.clone();
    same(&base, &tree);
    let mut changed = base.clone();
    changed.node_mut(e4).unwrap().step = Some(Step::Null);
    truth(base != changed);
    let mut changed = base.clone();
    changed.node_mut(e4).unwrap().comments.clear();
    truth(base != changed);
    let mut changed = base.clone();
    changed.node_mut(e4).unwrap().starting_comments.clear();
    truth(base != changed);
    let mut changed = base.clone();
    changed.node_mut(e4).unwrap().glyphs.clear();
    truth(base != changed);
    let mut changed = base.clone();
    changed.node_mut(e4).unwrap().unread.clear();
    truth(base != changed);
    let mut changed = base.clone();
    changed.node_mut(e4).unwrap().position = StartPosition::standard().position().clone();
    truth(base != changed);
}

#[test]
fn tree_equality_compares_every_metadata_field() {
    let mut base = GameTree::new(StartPosition::standard());
    let root = base.root();
    let _ = play(&mut base, root, "e2e4");
    let copy = base.clone();
    same(&base, &copy);
    let mut changed = base.clone();
    changed.start = StartPosition::from_fen("8/8/8/8/8/8/4K3/7k w - - 0 1").unwrap();
    truth(base != changed);
    let mut changed = base.clone();
    changed.tags.push(Tag::new("Event", "x"));
    truth(base != changed);
    let mut changed = base.clone();
    changed.outcome = Outcome::Draw;
    truth(base != changed);
    let mut changed = base.clone();
    changed.movetext_unread = true;
    truth(base != changed);
    let mut changed = base.clone();
    changed.node_mut(root).unwrap().comments.push("x".into());
    truth(base != changed);
    let mut changed = base.clone();
    changed.node_mut(root).unwrap().children.clear();
    truth(base != changed);
}

#[test]
fn same_position_compares_boards_and_counters() {
    let standard = StartPosition::standard();
    let custom = StartPosition::from_fen("8/8/8/8/8/8/4K3/7k w - - 0 1").unwrap();
    truth(super::play_step::same_position(
        standard.position(),
        standard.position(),
    ));
    truth(!super::play_step::same_position(
        standard.position(),
        custom.position(),
    ));
}

#[test]
fn chess960_custom_start_writes_only_setup_and_fen() {
    let start = StartPosition::from_fen("bqnbrkrn/pppppppp/8/8/8/8/PPPPPPPP/BQNBRKRN w KQkq - 0 1")
        .unwrap();
    same(start.castling_mode(), CastlingMode::Chess960);
    let tags = start.tags_for_writing();
    same(tags.len(), 2);
    same(tags[0].name.as_str(), "SetUp");
    same(tags[1].name.as_str(), "FEN");
    let chess960_standard =
        StartPosition::from_fen_with_mode(INITIAL_FEN, CastlingMode::Chess960).unwrap();
    same(chess960_standard.tags_for_writing().len(), 3);
    same(
        chess960_standard.tags_for_writing()[2].name.as_str(),
        "Variant",
    );
    let standard_custom = StartPosition::from_fen("8/8/8/8/8/8/4K3/7k w - - 0 1").unwrap();
    same(standard_custom.tags_for_writing().len(), 2);
}
