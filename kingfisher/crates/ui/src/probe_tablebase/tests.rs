use std::cell::RefCell;

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, px, size};
use kingfisher_app::allow_network::RequestError;
use kingfisher_app::probe_tablebase::{TablebaseCategory, TablebaseData, TablebaseError};
use shakmaty::fen::Fen;
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Chess};

use super::render_tablebase::{move_text, verdict};
use super::*;
use crate::apply_theme::{ThemeSettings, apply_theme, selected_labels};
use crate::translate_text::Language;
use crate::write_moves::PieceNames;

const WHITE_WINS: &str = "4k3/6KP/8/8/8/8/7p/8 w - - 0 1";
const OTHER_WIN: &str = "3k4/6KP/8/8/8/8/7p/8 w - - 0 1";
const BLACK_LOSES: &str = "4k3/6KP/8/8/8/8/7p/8 b - - 0 1";

fn position(fen: &str) -> Chess {
    let fen: Fen = fen.parse().unwrap();
    fen.into_position(CastlingMode::Standard).unwrap()
}

fn item(position: &Chess, uci: &str, category: TablebaseCategory) -> TablebaseMove {
    let parsed: UciMove = uci.parse().unwrap();
    TablebaseMove {
        chess_move: parsed.to_move(position).unwrap(),
        san: uci.to_owned(),
        category,
        dtm: None,
        dtz: None,
    }
}

fn answered(fen: &str, category: TablebaseCategory, dtm: Option<i64>) -> TablebaseState {
    let position = position(fen);
    let moves = vec![
        item(&position, "h7h8q", TablebaseCategory::Loss),
        item(&position, "g7g8", TablebaseCategory::Win),
    ];
    let mut state = TablebaseState::new();
    let number = state.begin(position);
    let answer = TablebaseData {
        category,
        dtm,
        moves,
    };
    state.finish(number, Ok(answer));
    state
}

#[test]
fn the_verdict_names_the_winner_not_the_side_to_move() {
    let text = |fen: &str, category, dtm| {
        let mut state = TablebaseState::new();
        let number = state.begin(position(fen));
        let moves = Vec::new();
        let answer = TablebaseData {
            category,
            dtm,
            moves,
        };
        state.finish(number, Ok(answer));
        verdict(Language::English, &state).unwrap()
    };
    let win = TablebaseCategory::Win;
    let loss = TablebaseCategory::Loss;
    assert_eq!(text(WHITE_WINS, win, Some(5)), "White wins · mate in 3");
    assert_eq!(text(WHITE_WINS, loss, None), "Black wins");
    assert_eq!(text(BLACK_LOSES, loss, Some(-4)), "White wins · mate in 2");
    assert_eq!(text(BLACK_LOSES, win, None), "Black wins");
    assert_eq!(
        text(WHITE_WINS, win, Some(0)),
        "White wins",
        "mate is on the board"
    );
    assert_eq!(text(WHITE_WINS, TablebaseCategory::Draw, None), "Draw");
    assert_eq!(
        text(WHITE_WINS, TablebaseCategory::Unknown, None),
        "Result unknown"
    );
    assert_eq!(verdict(Language::English, &TablebaseState::new()), None);
}

#[test]
fn a_move_tells_its_result_for_the_player_and_how_far_it_is() {
    let position = position(WHITE_WINS);
    let text = |category, dtm, dtz| {
        let mut item = item(&position, "h7h8q", category);
        (item.dtm, item.dtz) = (dtm, dtz);
        move_text(Language::English, PieceNames::Letters, &item)
    };
    let lost_for_the_opponent = TablebaseCategory::Loss;
    assert_eq!(
        text(lost_for_the_opponent, Some(-6), Some(-2)),
        "h7h8q · wins · mate in 3"
    );
    assert_eq!(
        text(TablebaseCategory::Win, None, Some(7)),
        "h7h8q · loses · capture or pawn move after 7 half-moves"
    );
    assert_eq!(
        text(TablebaseCategory::Draw, None, Some(0)),
        "h7h8q · draws"
    );
    assert_eq!(
        text(TablebaseCategory::Unknown, None, None),
        "h7h8q · unknown"
    );
}

struct Fixture<'a> {
    view: Entity<TablebaseView>,
    events: Rc<RefCell<Vec<TablebaseEvent>>>,
    visual: &'a mut VisualTestContext,
}

fn open(cx: &mut TestAppContext, state: TablebaseState) -> Fixture<'_> {
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::English.apply(cx);
    });
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&events);
    let (view, visual) = cx.add_window_view(move |_, cx| {
        let mut view = TablebaseView::new(move |event, _| sink.borrow_mut().push(event), cx);
        view.show(Arc::new(state), cx);
        view
    });
    visual.simulate_resize(size(px(400.0), px(500.0)));
    visual.run_until_parked();
    Fixture {
        view,
        events,
        visual,
    }
}

#[gpui::test]
async fn mouse_and_keys_play_moves(cx: &mut TestAppContext) {
    let state = answered(WHITE_WINS, TablebaseCategory::Win, Some(5));
    let moves = state.answer().unwrap().moves.clone();
    let play = |index: usize| TablebaseEvent::PlayMove(moves[index].chess_move);
    let fixture = open(cx, state);
    let row = fixture.visual.debug_bounds("tablebase-move-1").unwrap();
    fixture
        .visual
        .simulate_click(row.center(), Modifiers::none());
    let focus = fixture
        .view
        .read_with(fixture.visual, |view, _| view.focus.clone());
    fixture.visual.update(|window, cx| window.focus(&focus, cx));
    fixture.visual.simulate_keystrokes("up enter down enter");
    assert_eq!(*fixture.events.borrow(), [play(1), play(0), play(1)]);

    // The same position keeps the chosen move, another one starts anew.
    let [first, second] = ["h7h8q · wins", "g7g8 · loses"];
    assert_eq!(selected_labels(fixture.visual), [second]);
    for (fen, chosen) in [(WHITE_WINS, second), (OTHER_WIN, first)] {
        let state = answered(fen, TablebaseCategory::Win, Some(5));
        fixture
            .view
            .update(fixture.visual, |view, cx| view.show(Arc::new(state), cx));
        assert_eq!(selected_labels(fixture.visual), [chosen]);
    }
}

#[gpui::test]
async fn a_failure_can_be_tried_again(cx: &mut TestAppContext) {
    let mut state = TablebaseState::new();
    let number = state.begin(position(WHITE_WINS));
    let fixture = open(cx, state.clone());
    assert!(fixture.visual.debug_bounds("tablebase-verdict").is_some());
    assert!(fixture.visual.debug_bounds("tablebase-problem").is_none());
    state.finish(number, Err(TablebaseError::Request(RequestError::Offline)));
    fixture
        .view
        .update(fixture.visual, |view, cx| view.show(Arc::new(state), cx));
    fixture.visual.run_until_parked();
    assert!(fixture.visual.debug_bounds("tablebase-verdict").is_none());
    assert!(fixture.visual.debug_bounds("tablebase-problem").is_some());
    let retry = fixture.visual.debug_bounds("tablebase-retry").unwrap();
    fixture
        .visual
        .simulate_click(retry.center(), Modifiers::none());
    assert_eq!(*fixture.events.borrow(), [TablebaseEvent::Retry]);
}
