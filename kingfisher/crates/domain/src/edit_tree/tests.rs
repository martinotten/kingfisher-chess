use crate::game_tree::{GameTree, StartPosition};

use super::*;

#[test]
fn new_editor_starts_at_root() {
    let editor = Editor::new(GameTree::new(StartPosition::standard()));
    assert_eq!(editor.selected(), NodeId::root());
    assert_eq!(editor.revision(), Revision(0));
}

mod edit_details {
    use crate::game_tree::{
        GameTree, Glyph, NodeId, Outcome, RemovedBranch, StartPosition, Step, Tag,
    };

    use super::super::apply_change::{Change, apply_change};
    use super::super::build_plan::{SelectionPlan, build_plan};
    use super::super::run_editor::MAX_HISTORY_BYTES;
    use super::super::{Edit, EditError, Editor, Revision, Shape, ShapeBrush};
    use crate::read_comment::{extract_markups, replace_shapes};

    fn same<A: PartialEq<B> + std::fmt::Debug, B: std::fmt::Debug>(actual: A, expected: B) {
        let equal = actual == expected;
        assert!(equal, "{actual:?} != {expected:?}");
        drop(actual);
        drop(expected);
    }

    fn truth(value: bool) {
        assert!(value);
    }

    fn standard() -> GameTree {
        GameTree::new(StartPosition::standard())
    }

    #[test]
    fn revision_conversion_displays_and_getters() {
        let revision = Revision::from(42);
        same(revision.get(), 42);
        same(revision.to_string(), "42");
    }

    #[test]
    fn change_weights_for_text_and_tags() {
        let source = standard();
        let root = source.root();
        same(
            Change::Comments {
                node: root,
                starting: false,
                comments: vec!["abc".into()],
            }
            .weight(),
            67,
        );
        same(
            Change::Comments {
                node: root,
                starting: false,
                comments: vec![],
            }
            .weight(),
            64,
        );
        same(
            Change::Glyphs {
                node: root,
                glyphs: vec![Glyph(1)],
            }
            .weight(),
            65,
        );
        same(
            Change::Glyphs {
                node: root,
                glyphs: vec![Glyph(1), Glyph(2)],
            }
            .weight(),
            66,
        );
        same(
            Change::Tags {
                tags: vec![Tag::new("Event", "value")],
                outcome: Outcome::Unknown,
            }
            .weight(),
            74,
        );
    }

    #[test]
    fn change_weights_for_structure_and_steps() {
        let source = standard();
        let root = source.root();
        same(
            Change::Children {
                parent: root,
                children: vec![],
            }
            .weight(),
            64,
        );
        same(
            Change::Children {
                parent: root,
                children: vec![NodeId(1)],
            }
            .weight(),
            72,
        );
        same(
            Change::AddStep {
                parent: root,
                step: Step::Null,
            }
            .weight(),
            64,
        );
        same(Change::Remove { node: NodeId(9) }.weight(), 64);
        same(
            Change::Unread {
                node: root,
                unread: "abc".into(),
            }
            .weight(),
            67,
        );
        same(
            Change::Start {
                start: StartPosition::standard(),
            }
            .weight(),
            64,
        );
    }

    #[test]
    fn change_weights_are_exact_for_branches_and_root_states() {
        let mut source = standard();
        source.add_step(source.root(), Step::Null).unwrap();
        let state =
            source.replace_start(StartPosition::from_fen("8/8/8/8/8/8/4K3/7k w - - 0 1").unwrap());
        let branch = {
            let mut t = standard();
            t.add_step(t.root(), Step::Null).unwrap();
            let first = t.node(t.root()).unwrap().children()[0];
            t.add_step(first, Step::Null).unwrap();
            t.remove(first).unwrap()
        };
        same(branch.len(), 2);
        same(
            Change::Restore {
                branch: Box::new(branch),
            }
            .weight(),
            640,
        );
        same(
            Change::Root {
                state: Box::new(state),
            }
            .weight(),
            568,
        );
        let empty_branch = RemovedBranch {
            parent: NodeId(0),
            slot: 0,
            root: NodeId(9),
            nodes: Vec::new(),
        };
        same(
            Change::Restore {
                branch: Box::new(empty_branch),
            }
            .weight(),
            128,
        );
    }

    #[test]
    fn apply_change_handles_steps_comments_glyphs_and_tags() {
        let mut tree = standard();
        let root = tree.root();
        let undo = apply_change(
            &mut tree,
            vec![Change::AddStep {
                parent: root,
                step: Step::Null,
            }],
        )
        .unwrap();
        same(tree.node(root).unwrap().children().len(), 1);
        let undo = apply_change(&mut tree, undo).unwrap();
        same(tree.node(root).unwrap().children().len(), 0);
        let undo = apply_change(&mut tree, undo).unwrap();
        same(tree.node(root).unwrap().children().len(), 1);
        let _ = undo;
        let changes = vec![
            Change::Comments {
                node: root,
                starting: true,
                comments: vec!["s".into()],
            },
            Change::Glyphs {
                node: root,
                glyphs: vec![Glyph(2)],
            },
            Change::Unread {
                node: root,
                unread: "u".into(),
            },
            Change::Tags {
                tags: vec![Tag::new("A", "B")],
                outcome: Outcome::Draw,
            },
        ];
        let inv = apply_change(&mut tree, changes).unwrap();
        same(tree.node(root).unwrap().starting_comments(), ["s"]);
        same(tree.node(root).unwrap().glyphs(), [Glyph(2)]);
        same(tree.node(root).unwrap().unread(), "u");
        same(tree.tags(), &[Tag::new("A", "B")]);
        same(tree.outcome(), Outcome::Draw);
        let _ = apply_change(&mut tree, inv).unwrap();
    }

    #[test]
    fn apply_change_reorders_children_and_rolls_back_on_failure() {
        let mut tree = standard();
        let root = tree.root();
        let inv = apply_change(
            &mut tree,
            vec![Change::AddStep {
                parent: root,
                step: Step::Null,
            }],
        )
        .unwrap();
        let restore = apply_change(&mut tree, inv).unwrap();
        let _ = apply_change(&mut tree, restore).unwrap();
        let children = tree.node(root).unwrap().children().to_vec();
        let inv = apply_change(
            &mut tree,
            vec![Change::Children {
                parent: root,
                children,
            }],
        )
        .unwrap();
        let _ = apply_change(&mut tree, inv).unwrap();
        let err = apply_change(
            &mut tree,
            vec![
                Change::Glyphs {
                    node: root,
                    glyphs: vec![Glyph(9)],
                },
                Change::Comments {
                    node: NodeId(99),
                    starting: false,
                    comments: vec![],
                },
            ],
        );
        truth(matches!(err, Err(EditError::UnknownNode(NodeId(99)))));
        same(tree.node(root).unwrap().glyphs(), [] as [Glyph; 0]);
    }

    #[test]
    fn change_rejects_invalid_children_and_unknown_nodes() {
        let mut tree = standard();
        let root = tree.root();
        let bad_len = apply_change(
            &mut tree,
            vec![Change::Children {
                parent: root,
                children: vec![NodeId(1)],
            }],
        );
        truth(matches!(bad_len, Err(EditError::InvalidChildren)));
        let bad_unknown = apply_change(
            &mut tree,
            vec![Change::Children {
                parent: NodeId(99),
                children: vec![],
            }],
        );
        truth(matches!(
            bad_unknown,
            Err(EditError::UnknownNode(NodeId(99)))
        ));
        let bad_perm = {
            let mut other = standard();
            let mv = shakmaty::uci::UciMove::from_ascii(b"e2e4")
                .unwrap()
                .to_move(other.start().position())
                .unwrap();
            let id = other.add_step(other.root(), Step::Move(mv)).unwrap();
            other.node_mut(other.root()).unwrap().children = vec![id, id];
            let other_root = other.root();
            apply_change(
                &mut other,
                vec![Change::Children {
                    parent: other_root,
                    children: vec![id, NodeId(5)],
                }],
            )
        };
        truth(matches!(bad_perm, Err(EditError::InvalidChildren)));
        let glyph_err = apply_change(
            &mut tree,
            vec![Change::Glyphs {
                node: NodeId(99),
                glyphs: vec![],
            }],
        );
        truth(matches!(glyph_err, Err(EditError::UnknownNode(NodeId(99)))));
    }

    #[test]
    fn start_and_root_changes_swap_back_and_forth() {
        let mut tree = standard();
        let start = StartPosition::from_fen("8/8/8/8/8/8/4K3/7k w - - 0 1").unwrap();
        let inv = apply_change(&mut tree, vec![Change::Start { start }]).unwrap();
        same(tree.start().fen(), "8/8/8/8/8/8/4K3/7k w - - 0 1");
        let inv = apply_change(&mut tree, inv).unwrap();
        same(tree.start().is_standard(), true);
        let inv = apply_change(&mut tree, inv).unwrap();
        same(tree.start().is_standard(), false);
        let _ = inv;
        let root = tree.root();
        let err = apply_change(&mut tree, vec![Change::Remove { node: root }]);
        truth(matches!(
            err,
            Err(EditError::Tree(
                crate::game_tree::TreeError::RootNotRemovable
            ))
        ));
    }

    #[test]
    fn plan_edit_reports_missing_node_errors() {
        let tree = standard();
        let root = tree.root();
        let missing = NodeId(99);
        let expected = Some(EditError::UnknownNode(NodeId(99)));
        let cases = [
            Edit::Play {
                step: Step::Null,
                place: crate::edit_tree::PlayPlace::Variation,
            },
            Edit::SetComment {
                node: missing,
                text: "x".into(),
            },
            Edit::ToggleGlyph {
                node: missing,
                glyph: Glyph(1),
            },
            Edit::SetShapes {
                node: missing,
                shapes: Vec::new(),
            },
        ];
        for edit in cases {
            let selected = if matches!(edit, Edit::Play { .. }) {
                missing
            } else {
                root
            };
            truth(build_plan(&tree, selected, edit).err() == expected);
        }
    }

    #[test]
    fn plan_edit_reports_missing_targets_and_root_errors() {
        let tree = standard();
        let root = tree.root();
        let missing = NodeId(99);
        let expected = Some(EditError::UnknownNode(NodeId(99)));
        truth(build_plan(&tree, root, Edit::Promote(missing)).err() == expected);
        truth(build_plan(&tree, root, Edit::MakeMain(missing)).err() == expected);
        truth(build_plan(&tree, root, Edit::Delete(missing)).err() == expected);
        let attach = Edit::Attach {
            parent: missing,
            slot: 0,
            branch: empty_branch(root),
        };
        truth(build_plan(&tree, root, attach).err() == expected);
        truth(
            build_plan(&tree, root, Edit::Delete(root)).err() == Some(EditError::RootNotRemovable),
        );
    }

    fn empty_branch(root: NodeId) -> RemovedBranch {
        RemovedBranch {
            parent: root,
            slot: 0,
            root: NodeId(99),
            nodes: Vec::new(),
        }
    }

    #[test]
    fn promote_changes_include_comments_only_when_starting_comments_exist() {
        let mut tree = standard();
        tree.add_step(tree.root(), Step::Null).unwrap();
        let first = tree.node(tree.root()).unwrap().children()[0];
        let second = tree.add_step_distinct(tree.root(), Step::Null).unwrap();
        let planned = build_plan(&tree, tree.root(), Edit::Promote(second)).unwrap();
        same(planned.changes.len(), 1);
        tree.node_mut(second)
            .unwrap()
            .starting_comments
            .push("s".into());
        let planned = build_plan(&tree, tree.root(), Edit::Promote(second)).unwrap();
        same(planned.changes.len(), 3);
        let _ = first;
    }

    #[test]
    fn plan_make_main_root_is_a_noop_and_promote_root_errors() {
        let tree = standard();
        let root = tree.root();
        let planned = build_plan(&tree, root, Edit::MakeMain(root)).unwrap();
        truth(planned.changes.is_empty());
        let planned = build_plan(&tree, root, Edit::Promote(root));
        truth(matches!(planned, Err(EditError::RootNotRemovable)));
    }

    #[test]
    fn history_limits_and_boundary_bytes_are_exact() {
        same(MAX_HISTORY_BYTES, 67_108_864);
        let mut editor = Editor::new(standard());
        let root = editor.tree().root();
        let under = "x".repeat(MAX_HISTORY_BYTES - 64);
        editor
            .apply(Edit::SetComment {
                node: root,
                text: under,
            })
            .unwrap();
        editor
            .apply(Edit::SetComment {
                node: root,
                text: "small".into(),
            })
            .unwrap();
        truth(editor.undo());
        same(editor.tree().node(root).unwrap().comments().len(), 1);
        same(
            editor.tree().node(root).unwrap().comments()[0].len(),
            MAX_HISTORY_BYTES - 64,
        );
        let mut editor = Editor::new(standard());
        let root = editor.tree().root();
        let over = "x".repeat(MAX_HISTORY_BYTES - 63);
        let over_len = over.len();
        editor
            .apply(Edit::SetComment {
                node: root,
                text: over,
            })
            .unwrap();
        editor
            .apply(Edit::SetComment {
                node: root,
                text: "small".into(),
            })
            .unwrap();
        truth(editor.undo());
        same(
            editor.tree().node(root).unwrap().comments()[0].len(),
            over_len,
        );
        truth(!editor.undo());
        same(
            editor.tree().node(root).unwrap().comments()[0].len(),
            over_len,
        );
    }

    #[test]
    fn push_undo_keeps_two_entries_at_the_exact_byte_limit() {
        let mut editor = Editor::new(standard());
        let root = editor.tree().root();
        let first_len = MAX_HISTORY_BYTES - 128;
        let first = "x".repeat(first_len);
        editor
            .apply(Edit::SetComment {
                node: root,
                text: first,
            })
            .unwrap();
        editor
            .apply(Edit::SetComment {
                node: root,
                text: "small".into(),
            })
            .unwrap();
        truth(editor.undo());
        same(
            editor.tree().node(root).unwrap().comments()[0].len(),
            first_len,
        );
        truth(editor.undo());
        same(editor.tree().node(root).unwrap().comments().len(), 0);
    }

    #[test]
    fn merging_requires_the_caller_to_ask_each_time() {
        let mut editor = Editor::new(standard());
        let root = editor.tree().root();
        let initial = editor.revision();
        editor
            .apply_merged(Edit::SetComment {
                node: root,
                text: "a".into(),
            })
            .unwrap();
        let rev_a = editor.revision();
        editor
            .apply(Edit::SetComment {
                node: root,
                text: "b".into(),
            })
            .unwrap();
        truth(editor.undo());
        same(editor.revision(), rev_a);
        same(editor.tree().node(root).unwrap().comments(), ["a"]);
        truth(editor.undo());
        same(editor.revision(), initial);
    }

    #[test]
    fn shapes_markup_helpers_cover_all_brushes_and_unclosed_markup() {
        for (brush, code) in [
            (ShapeBrush::Green, 'G'),
            (ShapeBrush::Red, 'R'),
            (ShapeBrush::Yellow, 'Y'),
            (ShapeBrush::Blue, 'B'),
        ] {
            same(brush.code(), code);
            same(ShapeBrush::from_code(code), Some(brush));
        }
        same(ShapeBrush::from_code('x'), None);
        let from = shakmaty::Square::A1;
        let to = shakmaty::Square::H8;
        let shapes = vec![
            Shape {
                from,
                to: Some(to),
                brush: ShapeBrush::Yellow,
            },
            Shape {
                from,
                to: None,
                brush: ShapeBrush::Blue,
            },
        ];
        let result = replace_shapes(
            &["a [%csl unclosed".into(), "b [%cal Ra1h8]".into()],
            &shapes,
        );
        same(result.len(), 3);
        truth(result.iter().any(|item| item.contains("[%csl Ba1]")));
        truth(result.iter().any(|item| item.contains("[%cal Ya1h8]")));
        same(
            extract_markups("x [%a] y [%unclosed"),
            vec!["[%a]".to_string()],
        );
    }

    #[test]
    fn editor_merge_paths_for_noops_and_non_comments() {
        let mut editor = Editor::new(standard());
        let root = editor.tree().root();
        editor
            .apply(Edit::SetComment {
                node: root,
                text: "x".into(),
            })
            .unwrap();
        let rev = editor.revision();
        editor
            .apply_merged(Edit::SetComment {
                node: root,
                text: "x".into(),
            })
            .unwrap();
        same(editor.revision(), rev);
        editor
            .apply_merged(Edit::ToggleGlyph {
                node: root,
                glyph: Glyph(1),
            })
            .unwrap();
        truth(editor.revision() > rev);
        truth(editor.undo());
        let root = editor.tree().root();
        editor
            .apply(Edit::SetComment {
                node: root,
                text: "x".into(),
            })
            .unwrap();
        editor.undo();
        editor
            .apply_merged(Edit::ToggleGlyph {
                node: root,
                glyph: Glyph(2),
            })
            .unwrap();
        truth(!editor.redo());
    }

    #[test]
    fn editor_apply_all_rolls_back_on_apply_error() {
        let mut editor = Editor::new(standard());
        let root = editor.tree().root();
        let before = editor.tree().clone();
        let bad_step = Step::Move(shakmaty::Move::Normal {
            role: shakmaty::Role::Pawn,
            from: shakmaty::Square::A1,
            capture: None,
            to: shakmaty::Square::A3,
            promotion: None,
        });
        let result = editor.apply_all(vec![
            Edit::ToggleGlyph {
                node: root,
                glyph: Glyph(1),
            },
            Edit::Play {
                step: bad_step,
                place: crate::edit_tree::PlayPlace::Variation,
            },
        ]);
        truth(result.is_err());
        same(editor.tree(), &before);
        truth(editor.revision() == Revision::from(0));
    }

    #[test]
    fn plan_selection_plan_keeps_or_sets_nodes() {
        let tree = standard();
        let root = tree.root();
        let planned = build_plan(
            &tree,
            root,
            Edit::SetTag {
                name: "Event".into(),
                value: "x".into(),
            },
        )
        .unwrap();
        truth(matches!(planned.selection, SelectionPlan::Keep));
        let planned = build_plan(
            &tree,
            root,
            Edit::Play {
                step: Step::Null,
                place: crate::edit_tree::PlayPlace::Variation,
            },
        )
        .unwrap();
        truth(matches!(planned.selection, SelectionPlan::Node(NodeId(1))));
        truth(planned.created == Some(NodeId(1)));
    }
}

#[test]
fn set_comments_replaces_the_list_without_merging_comments() {
    let mut editor = Editor::new(GameTree::new(StartPosition::standard()));
    let played = editor
        .apply(Edit::Play {
            step: Step::Move(
                shakmaty::uci::UciMove::from_ascii(b"e2e4")
                    .unwrap()
                    .to_move(editor.tree().start().position())
                    .unwrap(),
            ),
            place: PlayPlace::Variation,
        })
        .unwrap();
    let node = played.created.expect("created move");
    editor
        .apply(Edit::SetComments {
            node,
            comments: vec!["gut".into(), "zweiter".into()],
        })
        .unwrap();
    assert_eq!(
        editor.tree().node(node).unwrap().comments(),
        &["gut".to_string(), "zweiter".to_string()]
    );
    let before = editor.revision();
    editor
        .apply(Edit::SetComments {
            node,
            comments: vec!["gut".into(), "zweiter".into()],
        })
        .unwrap();
    assert_eq!(editor.revision(), before);
    editor.undo();
    assert_eq!(
        editor.tree().node(node).unwrap().comments(),
        &[] as &[String]
    );
}
