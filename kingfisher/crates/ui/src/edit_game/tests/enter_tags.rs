//! The Info panel: entering tags, the result and further fields.

use kingfisher_domain::game_tree::Outcome;

use super::*;
use crate::edit_game::GamePanel;

/// Stands for the evaluation bar of the analysis.
struct Bar;

impl Render for Bar {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui::div()
    }
}

fn tag(fixture: &Fixture, name: &str) -> Option<String> {
    let game = fixture.game.borrow();
    let tag = game.tree().tags().iter().find(|tag| tag.name == name)?;
    Some(tag.value.clone())
}

fn click(visual: &mut VisualTestContext, id: &str) {
    draw(visual);
    let bounds = visual
        .debug_bounds(leak_id(id.to_owned()))
        .expect("element");
    visual.simulate_click(bounds.center(), Modifiers::none());
}

/// Clicks into the field below its label.
fn click_field(visual: &mut VisualTestContext, id: &str) {
    draw(visual);
    let bounds = visual.debug_bounds(leak_id(id.to_owned())).expect("field");
    let input = point(bounds.center().x, bounds.bottom() - px(12.0));
    visual.simulate_click(input, Modifiers::none());
}

fn field_text(fixture: &Fixture, visual: &mut VisualTestContext, name: &str) -> String {
    draw(visual);
    fixture.view.read_with(visual, |view, cx| {
        let tags = view.tags.as_ref().expect("fields");
        let field = tags.fields.iter().find(|field| field.name == name);
        field.expect("field").input.read(cx).text()
    })
}

fn open_info<'a>(cx: &'a mut TestAppContext, pgn: &str) -> (Fixture, &'a mut VisualTestContext) {
    let (fixture, visual) = open(cx, pgn);
    visual.simulate_keystrokes("i");
    draw(visual);
    assert!(visual.debug_bounds("edit-info-panel").is_some());
    (fixture, visual)
}

#[gpui::test]
async fn a_typed_name_becomes_one_undoable_change_when_the_field_is_left(cx: &mut TestAppContext) {
    let (fixture, visual) = open_info(cx, GAME);
    assert_eq!(field_text(&fixture, visual, "White"), "Garry Kasparov");
    click_field(visual, "edit-tag-White");
    visual.simulate_keystrokes("ctrl-a");
    visual.simulate_input("  Judit Polgar ");
    assert_eq!(tag(&fixture, "White").as_deref(), Some("Garry Kasparov"));
    click_field(visual, "edit-tag-Event");
    assert_eq!(tag(&fixture, "White").as_deref(), Some("Judit Polgar"));
    assert_eq!(field_text(&fixture, visual, "White"), "Judit Polgar");
    fixture.view.update(visual, |view, cx| {
        view.update_game(cx, |game| {
            game.undo();
        });
    });
    assert_eq!(tag(&fixture, "White").as_deref(), Some("Garry Kasparov"));
    assert_eq!(field_text(&fixture, visual, "White"), "Garry Kasparov");
    assert!(!fixture.game.borrow().can_undo());
}

#[gpui::test]
async fn enter_applies_a_field_and_escape_gives_it_up(cx: &mut TestAppContext) {
    let (fixture, visual) = open_info(cx, GAME);
    click_field(visual, "edit-tag-Date");
    visual.simulate_input("3.5.2024");
    visual.simulate_keystrokes("enter");
    assert_eq!(tag(&fixture, "Date").as_deref(), Some("2024.05.03"));
    assert_eq!(field_text(&fixture, visual, "Date"), "2024.05.03");
    visual.simulate_input("99");
    visual.simulate_keystrokes("escape");
    assert_eq!(field_text(&fixture, visual, "Date"), "2024.05.03");
    // The keys of the game work again.
    visual.simulate_keystrokes("a");
    draw(visual);
    assert!(visual.debug_bounds("edit-notation-panel").is_some());
    assert_eq!(tag(&fixture, "Date").as_deref(), Some("2024.05.03"));
}

#[gpui::test]
async fn letters_typed_into_a_field_are_no_commands(cx: &mut TestAppContext) {
    let (fixture, visual) = open_info(cx, GAME);
    click_field(visual, "edit-tag-Site");
    visual.simulate_keystrokes("a b f 1 delete pagedown");
    draw(visual);
    assert!(visual.debug_bounds("edit-info-panel").is_some());
    assert_eq!(fixture.game.borrow().orientation(), Orientation::White);
}

#[gpui::test]
async fn unknown_values_are_empty_and_stay_as_they_are_until_changed(cx: &mut TestAppContext) {
    let pgn = "[White \"?\"]\n[Date \"????.??.??\"]\n[Round \"1.2\"]\n\n1. e4 *";
    let (fixture, visual) = open_info(cx, pgn);
    assert_eq!(field_text(&fixture, visual, "White"), "");
    assert_eq!(field_text(&fixture, visual, "Date"), "");
    assert_eq!(field_text(&fixture, visual, "Round"), "1.2");
    click_field(visual, "edit-tag-White");
    click_field(visual, "edit-tag-Date");
    click_field(visual, "edit-tag-Round");
    assert_eq!(tag(&fixture, "White").as_deref(), Some("?"));
    assert!(!fixture.game.borrow().can_undo());
}

#[gpui::test]
async fn a_change_from_outside_does_not_take_away_what_is_being_typed(cx: &mut TestAppContext) {
    let (fixture, visual) = open_info(cx, GAME);
    click_field(visual, "edit-tag-White");
    visual.simulate_input("!");
    for (name, value) in [("White", "Anna"), ("Black", "Ben")] {
        let edit = kingfisher_domain::edit_tree::Edit::SetTag {
            name: name.into(),
            value: value.into(),
        };
        fixture.game.borrow_mut().apply(edit).expect("tag");
    }
    fixture.view.update(visual, |view, cx| view.reload(cx));
    assert!(field_text(&fixture, visual, "White").contains("!"));
    assert_eq!(field_text(&fixture, visual, "Black"), "Ben");
}

#[gpui::test]
async fn the_result_is_chosen_with_one_click(cx: &mut TestAppContext) {
    let (fixture, visual) = open_info(cx, GAME);
    let chosen = |visual: &mut VisualTestContext| {
        draw(visual);
        crate::apply_theme::selected_labels(visual)
    };
    assert!(chosen(visual).contains(&"1-0".to_owned()));
    click(visual, "edit-result-draw");
    assert_eq!(fixture.game.borrow().tree().outcome(), Outcome::Draw);
    assert_eq!(tag(&fixture, "Result").as_deref(), Some("1/2-1/2"));
    assert!(chosen(visual).contains(&"½-½".to_owned()));
    assert!(!chosen(visual).contains(&"1-0".to_owned()));
}

#[gpui::test]
async fn further_fields_are_added_edited_and_removed(cx: &mut TestAppContext) {
    let (fixture, visual) = open_info(cx, "[Annotator \"Anna\"]\n\n1. e4 *");
    assert_eq!(field_text(&fixture, visual, "Annotator"), "Anna");
    click_field(visual, "edit-tag-new-name");
    visual.simulate_input("TimeControl");
    click(visual, "edit-tag-add");
    assert_eq!(tag(&fixture, "TimeControl"), None);
    click_field(visual, "edit-tag-new-value");
    visual.simulate_input("300+3");
    visual.simulate_keystrokes("enter");
    assert_eq!(tag(&fixture, "TimeControl").as_deref(), Some("300+3"));
    assert_eq!(field_text(&fixture, visual, "TimeControl"), "300+3");
    assert!(
        !fixture
            .view
            .read_with(visual, |view, cx| view.can_add_tag(cx))
    );
    click(visual, "edit-tag-remove-Annotator");
    assert_eq!(tag(&fixture, "Annotator"), None);
    draw(visual);
    assert!(visual.debug_bounds("edit-tag-Annotator").is_none());
}

#[gpui::test]
async fn a_further_field_never_doubles_a_tag_and_says_what_is_wrong(cx: &mut TestAppContext) {
    let (fixture, visual) = open_info(cx, GAME);
    let mut add = |name: &str, value: &str| {
        click_field(visual, "edit-tag-new-name");
        visual.simulate_keystrokes("ctrl-a");
        visual.simulate_input(name);
        click_field(visual, "edit-tag-new-value");
        visual.simulate_keystrokes("ctrl-a");
        visual.simulate_input(value);
        click(visual, "edit-tag-add");
        draw(visual);
        visual.debug_bounds("edit-error").is_some()
    };
    assert!(!add("white", "Anna"));
    assert_eq!(tag(&fixture, "White").as_deref(), Some("Anna"));
    assert_eq!(tag(&fixture, "white"), None);
    assert!(add("fen", "8/8/8/8/8/8/8/8 w - - 0 1"));
    assert!(add("My tag", "x"));
    assert!(add("result", "won"));
    assert!(!add("result", "0-1"));
    assert_eq!(fixture.game.borrow().tree().outcome(), Outcome::BlackWins);
}

#[gpui::test]
async fn games_of_a_file_offer_their_neighbours(cx: &mut TestAppContext) {
    let (fixture, visual) = open_info(cx, GAME);
    assert!(visual.debug_bounds("edit-next-game").is_none());
    visual.simulate_keystrokes("pagedown");
    let place = kingfisher_app::locate_game::FilePlace {
        path: "games.pgn".into(),
        index: 2,
        key: kingfisher_app::locate_game::GameKey::of_text(""),
        stamp: kingfisher_app::locate_game::FileStamp::new(1, None, [0; 32]),
    };
    let order = kingfisher_app::locate_game::WriteOrder::new(1);
    let revision = fixture.game.borrow().revision();
    assert!(
        fixture
            .game
            .borrow_mut()
            .apply_saved_place(revision, place, order)
    );
    fixture.view.update(visual, |view, cx| view.reload(cx));
    fixture.events.borrow_mut().clear();
    click(visual, "edit-next-game");
    click(visual, "edit-previous-game");
    visual.simulate_keystrokes("pageup");
    assert_eq!(
        *fixture.events.borrow(),
        [
            EditGameEvent::NextGame,
            EditGameEvent::PreviousGame,
            EditGameEvent::PreviousGame
        ]
    );
    let tree = visual.update(|window, _| window.debug_a11y_tree_json());
    assert!(tree.is_some_and(|tree| tree.contains("Previous game")));
}

#[gpui::test]
async fn hidden_moves_come_back_with_the_button_and_leave_the_board(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    let toggle = [EditGameEvent::ToggleMoves];
    draw(visual);
    assert!(visual.debug_bounds("edit-notation-row-0").is_some());
    visual.simulate_keystrokes("ctrl-b");
    assert_eq!(*fixture.events.borrow(), toggle);
    fixture
        .view
        .update(visual, |view, cx| view.hide_moves(true, cx));
    draw(visual);
    assert!(visual.debug_bounds("edit-notation-row-0").is_none());
    assert!(visual.debug_bounds("enter-move-hit").is_some());
    fixture.events.borrow_mut().clear();
    click(visual, "edit-show-moves");
    assert_eq!(*fixture.events.borrow(), toggle);
    fixture
        .view
        .update(visual, |view, cx| view.hide_moves(false, cx));
    draw(visual);
    assert!(visual.debug_bounds("edit-notation-row-0").is_some());
}

#[gpui::test]
async fn the_evaluation_can_be_hidden_with_its_arrows_and_the_board_grows(cx: &mut TestAppContext) {
    use crate::draw_board::{Arrow, BoardChange, BoardDisplay};
    let (fixture, visual) = open(cx, GAME);
    let bar = visual.update(|_, cx| cx.new(|_| Bar));
    let arrow = Arrow::new(square("e2"), square("e4"), ShapeColor::Green);
    fixture.view.update(visual, |view, cx| {
        view.set_eval_bar(bar.into(), cx);
        view.set_analysis_arrows(vec![arrow], cx);
    });
    draw(visual);
    let arrows = |fixture: &Fixture, visual: &mut VisualTestContext| {
        let view = &fixture.view;
        view.read_with(visual, |view, cx| view.board.read(cx).state().arrows.len())
    };
    let with_bar = board_bounds(visual).origin.x;
    assert_eq!(arrows(&fixture, visual), 1);
    visual.simulate_keystrokes("z");
    assert_eq!(*fixture.events.borrow(), [EditGameEvent::ToggleEvaluation]);
    let mut show = |shown: bool| {
        visual.update(|window, cx| {
            let display = BoardDisplay::current(cx).changed(BoardChange::Evaluation(shown));
            display.apply(cx);
            window.refresh();
        });
        visual.run_until_parked();
        draw(visual);
        (board_bounds(visual).origin.x, arrows(&fixture, visual))
    };
    let (without_bar, count) = show(false);
    assert!(without_bar < with_bar);
    assert_eq!(count, 0);
    assert_eq!(show(true), (with_bar, 1));
}

#[gpui::test]
async fn every_side_panel_has_its_own_key_and_name(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, GAME);
    for (key, panel) in ["a", "b", "r", "i"].into_iter().zip(GamePanel::ALL) {
        visual.simulate_keystrokes(key);
        assert_eq!(
            fixture.view.read_with(visual, |view, _| view.panel()),
            panel
        );
    }
}

#[gpui::test]
async fn the_labels_follow_the_language_and_only_the_date_shows_how_to_write_it(
    cx: &mut TestAppContext,
) {
    let (fixture, visual) = open_info(cx, GAME);
    let texts = |visual: &mut VisualTestContext, name: &str| {
        draw(visual);
        fixture.view.read_with(visual, |view, cx| {
            let tags = view.tags.as_ref().expect("fields");
            let field = tags.fields.iter().find(|field| field.name == name);
            field.expect("field").input.read(cx).hints(cx)
        })
    };
    let english = texts(visual, "Date");
    assert!(!english.1.is_empty());
    assert!(texts(visual, "White").1.is_empty());
    visual.update(|_, cx| Language::German.apply(cx));
    fixture.view.update(visual, |_, cx| cx.notify());
    let german = texts(visual, "Date");
    assert_ne!(english, german);
}
