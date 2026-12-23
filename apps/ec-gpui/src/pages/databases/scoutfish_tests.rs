//! Drives the Advanced Search dialog: every kind of rule, the steps of the
//! ordered modes and the query preview.

use super::page_tests::{Ui, check, expect, update};
use super::tests::click_id;
use super::view_tests::open_view;
use super::*;
use ec_db::scoutfish::ConditionRule;
use gpui::TestAppContext;

fn open_search<'a>(cx: &'a mut TestAppContext, dir: &Path) -> Ui<'a> {
    let mut ui = open_view(cx, dir, DbTab::Games);
    update(&mut ui, |view, cx| {
        view.database_open_scoutfish_modal(cx);
        view.scoutfish_toggle_json(cx);
    });
    ui
}

fn click(ui: &mut Ui, id: String) {
    click_id(ui.1, Box::leak(id.into_boxed_str()));
}

fn modal<T>(ui: &Ui, read: impl FnOnce(&ScoutfishModalState) -> T) -> T {
    check(ui, |view| read(view.databases.scoutfish.as_ref().unwrap()))
}

/// The values of rule 0 of condition 0.
fn values(ui: &Ui) -> Vec<String> {
    modal(ui, |modal| {
        modal.state.conditions[0].rules[0].values.clone()
    })
}

fn choose_type(ui: &mut Ui, name: &str) {
    click_id(ui.1, "scoutfish-rule-type-0-0");
    click(ui, format!("scoutfish-type-option-0-0-{name}"));
}

fn type_value(ui: &mut Ui, text: &str) {
    let id = modal(ui, |modal| modal.state.conditions[0].id.clone());
    click(ui, format!("scoutfish-field-{id}:0"));
    ui.1.simulate_input(text);
    ui.1.run_until_parked();
}

fn rule_types(ui: &Ui, condition: usize) -> Vec<&'static str> {
    modal(ui, |modal| {
        let rules = &modal.state.conditions[condition].rules;
        rules.iter().map(|rule| rule.rule_type.as_str()).collect()
    })
}

#[gpui::test]
fn piece_counts_are_edited_per_side(cx: &mut TestAppContext) {
    let profile = tempfile::tempdir().unwrap();
    let mut ui = open_search(cx, profile.path());
    let ui = &mut ui;
    // The king is not counted, and an empty query can't be applied.
    let king = "scoutfish-count-0-0-white-K-plus";
    expect(ui, &["scoutfish-count-0-0-white-Q-plus"], &[king]);
    click_id(ui.1, "scoutfish-apply");
    expect(ui, &["scoutfish-modal"], &[]);
    click_id(ui.1, "scoutfish-count-0-0-white-Q-plus");
    click_id(ui.1, "scoutfish-count-0-0-white-Q-plus");
    click_id(ui.1, "scoutfish-count-0-0-white-Q-minus");
    click_id(ui.1, "scoutfish-count-0-0-black-R-plus");
    assert_eq!(values(ui), ["KQKR"]);
    expect(ui, &["scoutfish-json"], &[]);
    click_id(ui.1, "scoutfish-count-clear-0-0");
    assert!(values(ui).is_empty());

    choose_type(ui, "imbalance");
    click_id(ui.1, "scoutfish-count-0-0-black-N-plus");
    assert_eq!(values(ui), ["vN"]);
    click_id(ui.1, "scoutfish-count-0-0-black-N-minus");
    assert!(values(ui).is_empty());
    expect(ui, &["scoutfish-count-clear-0-0"], &[]);
}

#[gpui::test]
fn moved_and_captured_pieces_are_toggled(cx: &mut TestAppContext) {
    let profile = tempfile::tempdir().unwrap();
    let mut ui = open_search(cx, profile.path());
    let ui = &mut ui;
    choose_type(ui, "moved");
    click_id(ui.1, "scoutfish-toggle-0-0-K");
    click_id(ui.1, "scoutfish-toggle-0-0-Q");
    assert_eq!(values(ui), ["KQ"]);
    click_id(ui.1, "scoutfish-toggle-0-0-K");
    expect(ui, &["scoutfish-toggle-clear-0-0"], &[]);
    assert_eq!(values(ui), ["Q"]);

    // No captured piece means a quiet move, and kings are never captured.
    choose_type(ui, "captured");
    expect(ui, &["scoutfish-toggle-0-0-Q"], &["scoutfish-toggle-0-0-K"]);
    click_id(ui.1, "scoutfish-toggle-0-0-P");
    expect(ui, &["scoutfish-json"], &[]);
    assert_eq!(values(ui), ["P"]);
    click_id(ui.1, "scoutfish-toggle-clear-0-0");
    assert_eq!(values(ui), [""]);
}

#[gpui::test]
fn text_and_choice_rules_store_their_values(cx: &mut TestAppContext) {
    let profile = tempfile::tempdir().unwrap();
    let mut ui = open_search(cx, profile.path());
    let ui = &mut ui;
    for name in ["white-move", "black-move"] {
        choose_type(ui, name);
        assert!(values(ui).is_empty());
        type_value(ui, "e4, ,Nf6");
        assert_eq!(values(ui), ["e4", "Nf6"]);
        expect(ui, &["scoutfish-json"], &[]);
    }
    choose_type(ui, "stm");
    click_id(ui.1, "scoutfish-stm-0-0-black");
    assert_eq!(values(ui), ["black"]);
    click_id(ui.1, "scoutfish-stm-clear-0-0");
    assert!(values(ui).is_empty());
    choose_type(ui, "pass");
    expect(ui, &[], &["scoutfish-stm-0-0-black"]);
    // Choosing the button again closes the menu.
    click_id(ui.1, "scoutfish-rule-type-0-0");
    expect(ui, &["scoutfish-type-option-0-0-pass"], &[]);
    click_id(ui.1, "scoutfish-rule-type-0-0");
    expect(ui, &[], &["scoutfish-type-option-0-0-pass"]);
}

#[gpui::test]
fn sub_fen_boards_replace_only_the_first_pattern(cx: &mut TestAppContext) {
    let profile = tempfile::tempdir().unwrap();
    let mut ui = open_search(cx, profile.path());
    let ui = &mut ui;
    choose_type(ui, "sub-fen");
    type_value(ui, "8/8, 8/K7");
    click_id(ui.1, "scoutfish-board-toggle-0-0");
    click_id(ui.1, "scoutfish-subfen-start");
    let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR";
    assert!(values(ui)[0].starts_with(start));
    assert_eq!(values(ui)[1], "8/K7");
    click_id(ui.1, "scoutfish-subfen-empty");
    assert_eq!(values(ui), ["8/8/8/8/8/8/8/8", "8/K7"]);
    click_id(ui.1, "scoutfish-subfen-piece-Q");
    click_id(ui.1, "scoutfish-subfen-square-9");
    assert!(values(ui)[0].starts_with("8/1Q6/"));
    assert_eq!(values(ui)[1], "8/K7");
    click_id(ui.1, "scoutfish-board-toggle-0-0");
    expect(ui, &[], &["scoutfish-subfen-square-0"]);
}

#[gpui::test]
fn rules_are_added_removed_and_kept_unique(cx: &mut TestAppContext) {
    let profile = tempfile::tempdir().unwrap();
    let mut ui = open_search(cx, profile.path());
    let ui = &mut ui;
    expect(ui, &[], &["scoutfish-remove-rule-0-0"]);
    click_id(ui.1, "scoutfish-add-rule-0");
    assert_eq!(rule_types(ui, 0), ["material", "imbalance"]);
    // Types that are used by another rule are listed but can't be chosen.
    click_id(ui.1, "scoutfish-rule-type-0-1");
    click_id(ui.1, "scoutfish-type-option-0-1-material");
    assert_eq!(rule_types(ui, 0), ["material", "imbalance"]);
    click_id(ui.1, "scoutfish-type-option-0-1-stm");
    assert_eq!(rule_types(ui, 0), ["material", "stm"]);

    let duplicate = ConditionRule::new(ConditionRuleType::Stm, vec!["white".into()]);
    update(ui, |view, _| {
        let modal = view.databases.scoutfish.as_mut().unwrap();
        modal.state.conditions[0].rules.push(duplicate.clone());
    });
    expect(ui, &["scoutfish-remove-rule-0-2"], &[]);
    click_id(ui.1, "scoutfish-apply");
    expect(ui, &["scoutfish-modal"], &[]);
    update(ui, |view, cx| {
        view.scoutfish_set_mode(ScoutfishMode::Streak, cx);
    });
    expect(ui, &["scoutfish-rule-type-0-2"], &[]);
    click_id(ui.1, "scoutfish-remove-rule-0-0");
    click_id(ui.1, "scoutfish-remove-rule-0-0");
    assert_eq!(rule_types(ui, 0), ["stm"]);
    expect(ui, &[], &["scoutfish-remove-rule-0-0"]);

    // Once every type is used, no rule can be added.
    update(ui, |view, _| {
        let modal = view.databases.scoutfish.as_mut().unwrap();
        modal.state.conditions[0].rules = ConditionRuleType::ALL
            .into_iter()
            .map(create_empty_rule)
            .collect();
        modal.show_json = false;
    });
    click_id(ui.1, "scoutfish-add-rule-0");
    assert_eq!(rule_types(ui, 0).len(), ConditionRuleType::ALL.len());
}

#[gpui::test]
fn steps_are_moved_collapsed_and_removed(cx: &mut TestAppContext) {
    let profile = tempfile::tempdir().unwrap();
    let mut ui = open_search(cx, profile.path());
    let ui = &mut ui;
    expect(ui, &[], &["scoutfish-add-step", "scoutfish-collapse-0"]);
    click_id(ui.1, "scoutfish-mode-streak");
    expect(ui, &[], &["scoutfish-remove-condition-0"]);
    click_id(ui.1, "scoutfish-add-step");
    update(ui, |view, _| {
        let modal = view.databases.scoutfish.as_mut().unwrap();
        modal.state.conditions[1].rules = vec![
            ConditionRule::new(ConditionRuleType::Captured, vec![]),
            ConditionRule::new(ConditionRuleType::Stm, vec!["white".into()]),
            ConditionRule::new(ConditionRuleType::Pass, vec![]),
        ];
    });
    click_id(ui.1, "scoutfish-collapse-1");
    expect(
        ui,
        &["scoutfish-condition-1", "scoutfish-rule-type-0-0"],
        &["scoutfish-rule-type-1-0", "scoutfish-add-rule-1"],
    );
    click_id(ui.1, "scoutfish-step-up-0");
    assert_eq!(rule_types(ui, 0), ["material"]);
    click_id(ui.1, "scoutfish-step-up-1");
    assert_eq!(rule_types(ui, 1), ["material"]);
    click_id(ui.1, "scoutfish-step-down-0");
    assert_eq!(rule_types(ui, 0), ["material"]);
    click_id(ui.1, "scoutfish-collapse-1");
    expect(ui, &["scoutfish-rule-type-1-2"], &[]);
    click_id(ui.1, "scoutfish-remove-condition-0");
    assert_eq!(modal(ui, |modal| modal.state.conditions.len()), 1);
    assert_eq!(rule_types(ui, 0).len(), 3);

    click_id(ui.1, "scoutfish-clear-all");
    assert_eq!(rule_types(ui, 0), ["material"]);
    update(ui, |view, _| {
        let modal = view.databases.scoutfish.as_mut().unwrap();
        modal.state.conditions.clear();
        modal.state.mode = ScoutfishMode::Simple;
    });
    expect(ui, &["scoutfish-modal"], &["scoutfish-condition-0"]);
    for button in ["scoutfish-cancel", "scoutfish-close"] {
        update(ui, |view, cx| view.database_open_scoutfish_modal(cx));
        click_id(ui.1, button);
        expect(ui, &[], &["scoutfish-modal"]);
    }
}
