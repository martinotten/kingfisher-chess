use shakmaty::{CastlingMode, Chess, Color, Position};

use super::*;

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
    assert_eq!(tree.root(), NodeId(0));
    assert_eq!(tree.node(tree.root()).map(Node::is_root), Some(true));
    assert!(tree.node(tree.root()).is_some_and(|n| n.step().is_none()));
    assert_eq!(tree.tags(), &[]);
    assert_eq!(tree.outcome(), Outcome::Unknown);
    assert_eq!(tree.main_line().collect::<Vec<_>>(), vec![tree.root()]);
    assert_eq!(tree.depth(tree.root()), Some(0));
}

#[test]
fn add_step_reuses_existing_child_and_keeps_ids_unique() {
    let mut tree = GameTree::new(StartPosition::standard());
    let root = tree.root();
    let e4 = play(&mut tree, root, "e2e4");
    let again = play(&mut tree, root, "e2e4");
    assert_eq!(e4, again);
    assert_eq!(tree.children(root), Some(&[e4][..]));
    let child = tree.node(e4).unwrap();
    assert_eq!(child.parent(), Some(root));
    assert!(matches!(child.step(), Some(Step::Move(_))));
    assert_eq!(child.position().turn(), Color::Black);
    assert_eq!(tree.path_to(e4), Some(vec![root, e4]));
    assert_eq!(tree.depth(e4), Some(1));
    assert_eq!(tree.ply(e4), Some(1));
}

#[test]
fn remove_and_restore_keep_ids_and_never_reuse_them() {
    let mut tree = GameTree::new(StartPosition::standard());
    let root = tree.root();
    let e4 = play(&mut tree, root, "e2e4");
    let e5 = play(&mut tree, e4, "e7e5");
    let d4 = play(&mut tree, root, "d2d4");
    let removed = tree.remove(e4).unwrap();
    assert_eq!(removed.root(), e4);
    assert_eq!(removed.parent(), root);
    assert_eq!(removed.slot(), 0);
    assert_eq!(removed.len(), 2);
    assert!(!removed.is_empty());
    assert!(tree.node(e4).is_none());
    assert!(tree.node(e5).is_none());
    let restored = tree.restore(removed).unwrap();
    assert_eq!(restored, e4);
    assert_eq!(tree.depth(e5), Some(2));
    assert_eq!(tree.children(root), Some(&[e4, d4][..]));
    let next = play(&mut tree, d4, "d7d5");
    assert!(next != e4 && next != e5 && next != d4);
}

#[test]
fn remove_rejects_root_and_unknown_nodes() {
    let mut tree = GameTree::new(StartPosition::standard());
    let root = tree.root();
    assert_eq!(tree.remove(root).unwrap_err(), TreeError::RootNotRemovable);
    let missing = NodeId(42);
    assert_eq!(
        tree.remove(missing).unwrap_err(),
        TreeError::UnknownNode(missing)
    );
    assert_eq!(
        tree.add_step(missing, Step::Null).unwrap_err(),
        TreeError::UnknownNode(missing)
    );
}

#[test]
fn null_move_switches_side_and_clears_en_passant_and_rejects_check() {
    let mut tree = GameTree::new(StartPosition::standard());
    let root = tree.root();
    let e4 = play(&mut tree, root, "e2e4");
    let null = tree.add_step(e4, Step::Null).unwrap();
    let pos = tree.node(null).unwrap().position();
    assert_eq!(pos.turn(), Color::White);
    assert!(pos.maybe_ep_square().is_none());
    assert_eq!(pos.halfmoves(), 1);
    assert_eq!(pos.fullmoves().get(), 2);
    let e5 = play(&mut tree, e4, "e7e5");
    assert!(
        tree.node(e5)
            .unwrap()
            .position()
            .maybe_ep_square()
            .is_some()
    );
    let null2 = tree.add_step(e5, Step::Null).unwrap();
    assert!(
        tree.node(null2)
            .unwrap()
            .position()
            .maybe_ep_square()
            .is_none()
    );
    let check_fen = "4k3/8/8/8/8/8/4r3/4K3 w - - 0 1";
    let mut checked = GameTree::new(StartPosition::from_fen(check_fen).unwrap());
    let root = checked.root();
    assert_eq!(
        checked.add_step(root, Step::Null).unwrap_err(),
        TreeError::IllegalStep(Step::Null)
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
    assert!(matches!(illegal, Err(TreeError::IllegalStep(_))));
}

#[test]
fn start_position_reads_fen_and_detects_castling_modes() {
    let standard = StartPosition::from_fen(INITIAL_FEN).unwrap();
    assert!(standard.is_standard());
    assert_eq!(standard.castling_mode(), CastlingMode::Standard);
    assert_eq!(StartPosition::default(), standard);
    let fen = "r3k2r/8/8/8/8/8/8/R3K2R b KQkq - 0 7";
    let custom = StartPosition::from_fen(fen).unwrap();
    assert!(!custom.is_standard());
    assert_eq!(custom.fen(), fen);
    assert_eq!(custom.position().turn(), Color::Black);
    assert_eq!(custom.tags_for_writing().len(), 2);
    let chess960 =
        StartPosition::from_fen("bqnbrkrn/pppppppp/8/8/8/8/PPPPPPPP/BQNBRKRN w KQkq - 0 1")
            .unwrap();
    assert_eq!(chess960.castling_mode(), CastlingMode::Chess960);
    assert!(StartPosition::from_fen("not a fen").is_err());
    assert!(StartPosition::from_fen("").is_err());
    let forced = StartPosition::from_fen_with_mode(INITIAL_FEN, CastlingMode::Chess960).unwrap();
    assert!(!forced.is_standard());
    assert!(
        forced
            .tags_for_writing()
            .iter()
            .any(|tag| tag.name == "Variant")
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
    assert_eq!(tree.main_line().collect::<Vec<_>>(), vec![root, e4, e5]);
    assert_eq!(tree.variations(e4), Some(&[c5][..]));
    assert_eq!(tree.variations(e5), Some(&[] as &[NodeId]));
    assert_eq!(tree.next_sibling(e5), Some(c5));
    assert_eq!(tree.previous_sibling(c5), Some(e5));
    assert_eq!(tree.previous_sibling(e5), None);
    assert_eq!(tree.next_sibling(d4), None);
    assert_eq!(tree.children(e5), Some(&[][..]));
    assert_eq!(tree.children(NodeId(99)), None);
    assert_eq!(tree.next_sibling(NodeId(99)), None);
    assert_eq!(tree.previous_sibling(NodeId(99)), None);
    let descendants: Vec<_> = tree.descendants(e4).unwrap().collect();
    assert_eq!(descendants, vec![e5, c5]);
    assert_eq!(tree.descendants(root).unwrap().count(), 4);
    assert!(tree.descendants(NodeId(99)).is_none());
    assert!(tree.path_to(NodeId(99)).is_none());
    assert_eq!(
        tree.position_fen(e4).unwrap().split(' ').next(),
        Some("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR")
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
    assert_eq!(conflict, TreeError::UnknownNode(NodeId(77)));
    let bad_slot = tree.attach(root, 2, branch.clone()).unwrap_err();
    assert_eq!(bad_slot, TreeError::BranchConflict);
    let d4_fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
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
    assert_eq!(
        wrong.attach(wrong.root(), 0, branch.clone()).unwrap_err(),
        TreeError::IncompatiblePosition
    );
    assert_eq!(lone.attach(lone.root(), 0, branch.clone()).unwrap(), king);
    assert_eq!(
        lone.attach(
            lone.root(),
            0,
            RemovedBranch {
                parent: lone.root(),
                slot: 0,
                root: NodeId(88),
                nodes: vec![]
            }
        )
        .unwrap_err(),
        TreeError::BranchConflict
    );
    let _ = e5;
    let _ = d4_fen;
    let _ = branch;
}

#[test]
fn replace_start_swaps_root_state_and_restores_it() {
    let mut tree = GameTree::new(StartPosition::standard());
    let root = tree.root();
    let e4 = play(&mut tree, root, "e2e4");
    tree.node_mut(e4).unwrap().comments.push("note".into());
    let fen = "8/8/8/8/8/8/4K3/7k w - - 0 1";
    let saved = tree.replace_start(StartPosition::from_fen(fen).unwrap());
    assert!(tree.node(e4).is_none());
    assert_eq!(tree.start().fen(), fen);
    let restored = tree.swap_root_state(saved);
    assert_eq!(tree.node(e4).unwrap().comments, ["note"]);
    assert_eq!(restored.start.fen(), fen);
    assert!(restored.nodes.is_empty());
    assert_eq!(saved_nodes_len(&restored), 0);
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
        assert_eq!(err.to_string(), text);
    }
    assert!(
        TreeError::IllegalStep(Step::Null)
            .to_string()
            .contains("illegal step")
    );
    assert_eq!(Outcome::from_token("1-0"), Some(Outcome::WhiteWins));
    assert_eq!(Outcome::from_token("0-1"), Some(Outcome::BlackWins));
    assert_eq!(Outcome::from_token("1/2-1/2"), Some(Outcome::Draw));
    assert_eq!(Outcome::from_token("½-½"), Some(Outcome::Draw));
    assert_eq!(Outcome::from_token("*"), Some(Outcome::Unknown));
    assert_eq!(Outcome::from_token("x"), None);
    assert_eq!(Outcome::WhiteWins.as_str(), "1-0");
    assert_eq!(Outcome::BlackWins.as_str(), "0-1");
    assert_eq!(Outcome::Draw.as_str(), "1/2-1/2");
    assert_eq!(Outcome::Unknown.as_str(), "*");
    let tag = Tag::new("A", "B");
    assert_eq!((tag.name.as_str(), tag.value.as_str()), ("A", "B"));
    assert_eq!(NodeId::root().to_string(), "0");
    assert_eq!(INITIAL_FEN.split(' ').count(), 6);
}

#[test]
fn trees_compare_structurally_ignoring_ids() {
    let mut first = GameTree::new(StartPosition::standard());
    let root = first.root();
    let a = play(&mut first, root, "e2e4");
    let mut second = GameTree::new(StartPosition::standard());
    let sr = second.root();
    let b = play(&mut second, sr, "e2e4");
    assert_eq!(first, second);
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
