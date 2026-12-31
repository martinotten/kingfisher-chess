#![allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "review view tests drive complete screens and full error tables"
)]
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    Focusable, KeyDownEvent, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, TestAppContext, VisualTestContext, point, px,
};
use kingfisher_app::review_game::{
    GameReport, MoveReport, OpeningExit, PartialReview, PhaseReport, ReviewError, ReviewFailure,
    ReviewLimit, ReviewOptions, ReviewProgress, ReviewSettings, ReviewSnapshot, ReviewStatus,
};
use kingfisher_app::run_engine::{EngineError, EngineId, OptionRejection};
use kingfisher_domain::edit_tree::{Edit, EditError, Revision};
use kingfisher_domain::game_tree::{NodeId, Step};
use kingfisher_domain::name_opening::find_opening;
use kingfisher_domain::parse_pgn::parse_game;
use kingfisher_domain::position_score::Score;
use kingfisher_domain::rate_moves::{
    Accuracy, Centipawns, GamePhase, GamePhases, GameRating, MoveContext, MoveQuality, RatedMove,
    build_chart_series, harmonic_mean, judge_move_with, mean, rate_move,
};
use shakmaty::san::SanPlus;
use shakmaty::uci::UciMove;
use shakmaty::{Chess, Color, Position};

use super::build_commands::{CommandId, build_commands};
use super::draw_chart::{
    Chances, ChartGeometry, ChartInk, ChartSample, ChartScene, ChartShape, chart_shapes,
};
use super::format_score::{format_accuracy, format_loss, format_score, phase_name};
use super::read_limit::parse_limit;
use super::read_state::{ReviewEngineChoice, ReviewGameState, needs_engine, start_ready};
use super::render_chart::next_chart_index;
use super::render_mistakes::move_text;
use super::render_rating::{accuracy_text, loss_text};
use super::render_start::{option_label, option_value};
use super::render_status::progress_fraction;
use super::translate_errors::{error_problem, failure_problem};
use super::{Command, ReviewAccess, ReviewAction, ReviewGameEvent, ReviewGameView};
use crate::apply_theme::{ThemeSettings, apply_theme};
use crate::translate_text::{Language, translate};

struct Fixture {
    view: gpui::Entity<ReviewGameView>,
    state: Rc<RefCell<Option<ReviewGameState>>>,
    error: Rc<RefCell<Option<ReviewError>>>,
    actions: Rc<RefCell<Vec<ReviewAction>>>,
    events: Rc<RefCell<Vec<ReviewGameEvent>>>,
}

fn rating_of(moves: &[MoveReport]) -> GameRating {
    let mut rating = GameRating::default();
    for report in moves {
        let qualities = match report.side {
            Color::White => &mut rating.white_qualities,
            Color::Black => &mut rating.black_qualities,
        };
        if let Some(quality) = report.quality {
            qualities[quality.index()] += 1;
        }
    }
    let of = |side| moves.iter().filter(move |report| report.side == side);
    let loss = |side| {
        let losses: Vec<f64> = of(side)
            .filter_map(|report| Some(report.centipawn_loss?.value()))
            .collect();
        mean(&losses).and_then(Centipawns::new)
    };
    let accuracy = |side| {
        let accuracies: Vec<f64> = of(side)
            .filter_map(|report| Some(report.accuracy?.value()))
            .collect();
        harmonic_mean(&accuracies).and_then(Accuracy::from_percent)
    };
    rating.white_centipawn_loss = loss(Color::White);
    rating.black_centipawn_loss = loss(Color::Black);
    rating.white_accuracy = accuracy(Color::White);
    rating.black_accuracy = accuracy(Color::Black);
    rating
}

fn review_snapshot(pgn: &str, scores: impl Fn(usize) -> i32) -> ReviewSnapshot {
    let tree = parse_game(pgn).tree;
    let root_position = tree.start().position().clone();
    let root = tree.node(tree.root()).expect("root node");
    let _ = root;
    let nodes: Vec<NodeId> = tree.main_line().skip(1).collect();
    let mut moves = Vec::with_capacity(nodes.len());
    let mut positions: Vec<Chess> = vec![root_position];
    for (index, node_id) in nodes.iter().enumerate() {
        let node = tree.node(*node_id).expect("mainline node");
        let parent = node
            .parent()
            .and_then(|id| tree.node(id))
            .expect("parent node");
        let side = parent.position().turn();
        let (san, is_null) = match node.step() {
            Some(Step::Move(played)) => (
                SanPlus::from_move(parent.position().clone(), played).to_string(),
                false,
            ),
            Some(Step::Null) => ("--".to_owned(), true),
            None => ("".to_owned(), false),
        };
        let before = Score::Centipawns(scores(index));
        let after = Score::Centipawns(scores(index + 1));
        let rating = if is_null {
            None
        } else {
            rate_move(before, after, side)
        };
        let (accuracy, centipawn_loss) = rating.map_or((None, None), |rating| {
            (Some(rating.accuracy), Some(rating.centipawn_loss))
        });
        let context = MoveContext {
            two_moves_ago: index
                .checked_sub(1)
                .map(|earlier| Score::Centipawns(scores(earlier))),
            previous: Some(before),
            current: after,
            mover: side,
            previous_best: &[],
            sacrifice: false,
            played_san: Some(&san),
        };
        let quality = if is_null {
            None
        } else {
            judge_move_with(&context, || false)
        };
        let best_move = (!is_null).then(|| san.clone());
        moves.push(MoveReport {
            node: *node_id,
            side,
            san,
            is_null,
            score_before: Some(before),
            score_after: Some(after),
            best_move,
            quality,
            accuracy,
            centipawn_loss,
            phase: GamePhase::Opening,
        });
        positions.push(node.position().clone());
    }
    let rated: Vec<RatedMove<'_>> = moves
        .iter()
        .enumerate()
        .map(|(index, report)| RatedMove {
            side: report.side,
            score: report.score_after,
            wdl: None,
            position: positions.get(index + 1),
        })
        .collect();
    let chart = build_chart_series(&rated);
    for (index, report) in moves.iter_mut().enumerate() {
        report.phase = chart.phases.phase_at(index);
    }
    let rating = rating_of(&moves);
    let mut phases = Vec::new();
    for phase in [
        GamePhase::Opening,
        GamePhase::Middlegame,
        GamePhase::Endgame,
    ] {
        let indices: Vec<usize> = (0..moves.len())
            .filter(|&index| chart.phases.phase_at(index) == phase)
            .collect();
        let Some(&first) = indices.first() else {
            continue;
        };
        let Some(&last) = indices.last() else {
            continue;
        };
        phases.push(PhaseReport {
            phase,
            plies: last - first + 1,
            rating: rating_of(&moves[first..=last]),
        });
    }
    let last_named = positions
        .iter()
        .rposition(|position| find_opening(position).is_some());
    let opening_left = last_named.and_then(|last| {
        (last + 1 < positions.len()).then_some(OpeningExit {
            ply: last,
            move_number: u32::try_from(last / 2 + 1).unwrap_or(u32::MAX),
        })
    });
    let count = moves.len();
    let edits = moves.first().map_or_else(Vec::new, |first| {
        vec![Edit::SetComment {
            node: first.node,
            text: "Reviewed".to_owned(),
        }]
    });
    let report = GameReport {
        revision: Revision::from(0),
        rating,
        phases,
        chart,
        opening_left,
        moves,
        edits,
    };
    ReviewSnapshot {
        status: ReviewStatus::Finished,
        progress: ReviewProgress {
            completed: count,
            total: count,
        },
        partial: PartialReview::default(),
        report: Some(report),
        applied: None,
    }
}

fn small_report() -> ReviewSnapshot {
    review_snapshot("1. e4 e5 2. Ke2 Nc6 *", |index| {
        if (1..=3).contains(&index) { -500 } else { 0 }
    })
}

fn inaccuracy_report() -> ReviewSnapshot {
    review_snapshot(
        "1. e4 e5 2. Nf3 Nc6 *",
        |index| {
            if index == 0 { 20 } else { -60 }
        },
    )
}

fn long_report(plies: usize) -> ReviewSnapshot {
    let pgn = long_pgn(plies);
    review_snapshot(&pgn, |index| if index % 2 == 0 { 0 } else { -500 })
}

fn chart_point(visual: &mut VisualTestContext, index: usize, count: usize) -> Point<Pixels> {
    let bounds = visual.debug_bounds("review-chart").expect("chart bounds");
    let geometry = ChartGeometry::new(f32::from(bounds.size.width));
    let x = geometry.x_for_index(index, count);
    let y = geometry.zero_y();
    point(bounds.origin.x + px(x), bounds.origin.y + px(y))
}

fn key_event(key: &str) -> KeyDownEvent {
    KeyDownEvent {
        keystroke: Keystroke {
            modifiers: Modifiers::none(),
            key: key.to_owned(),
            key_char: None,
        },
        is_held: false,
        prefer_character_input: false,
    }
}

fn focused_element(visual: &mut VisualTestContext) -> String {
    let tree = a11y(visual);
    let value: serde_json::Value = serde_json::from_str(&tree).unwrap_or_default();
    let key = value
        .get("gpui_focus")
        .and_then(|item| item.as_str())
        .unwrap_or("");
    value
        .get("nodes")
        .and_then(|nodes| nodes.get(key))
        .and_then(|node| node.get("element_id"))
        .and_then(|item| item.as_str())
        .unwrap_or("")
        .to_owned()
}

fn aria_selected_for_label(visual: &mut VisualTestContext, needle: &str) -> Option<bool> {
    let tree = a11y(visual);
    let value: serde_json::Value = serde_json::from_str(&tree).unwrap_or_default();
    let nodes = value.get("nodes")?.as_object()?;
    for node in nodes.values() {
        let aria = node.get("aria")?;
        let label = aria
            .get("label")
            .and_then(|item| item.as_str())
            .unwrap_or("");
        if (label == needle || label.contains(needle))
            && let Some(selected) = aria.get("selected").and_then(|item| item.as_bool())
        {
            return Some(selected);
        }
    }
    None
}

fn round_quad_background(
    visual: &mut VisualTestContext,
    center: (f32, f32),
    radius: f32,
) -> Option<gpui::Background> {
    let scale = visual.update(|window, _| window.scale_factor());
    let quads = visual.update(|window, _| window.painted_quads());
    quads
        .iter()
        .find(|quad| {
            let width = quad.bounds.size.width.as_f32();
            let height = quad.bounds.size.height.as_f32();
            let cx = quad.bounds.origin.x.as_f32() + width / 2.0;
            let cy = quad.bounds.origin.y.as_f32() + height / 2.0;
            (width - radius * 4.0).abs() < 0.9
                && (height - radius * 4.0).abs() < 0.9
                && (cx - center.0 * scale).abs() < 2.5 * scale
                && (cy - center.1 * scale).abs() < 2.5 * scale
        })
        .map(|quad| quad.background)
}

fn review_style(cx: &mut TestAppContext) {
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::English.apply(cx);
    });
}

fn open(
    cx: &mut TestAppContext,
    initial: Option<ReviewGameState>,
) -> (Fixture, &mut VisualTestContext) {
    review_style(cx);
    let state = Rc::new(RefCell::new(initial));
    let error = Rc::new(RefCell::new(None));
    let actions = Rc::new(RefCell::new(Vec::new()));
    let events = Rc::new(RefCell::new(Vec::new()));
    let access = build_access(&state, &error, &actions);
    let events_handle = Rc::clone(&events);
    let (view, visual) = cx.add_window_view(move |_, cx| {
        let mut view = ReviewGameView::new(access, cx);
        view.set_event_handler(move |event, _| events_handle.borrow_mut().push(event));
        view
    });
    visual.simulate_accessibility_activation();
    visual.update(|window, _| {
        window.refresh();
        window.activate_window();
    });
    visual.run_until_parked();
    (
        Fixture {
            view,
            state,
            error,
            actions,
            events,
        },
        visual,
    )
}

fn build_access(
    state: &Rc<RefCell<Option<ReviewGameState>>>,
    error: &Rc<RefCell<Option<ReviewError>>>,
    actions: &Rc<RefCell<Vec<ReviewAction>>>,
) -> ReviewAccess {
    let reader = Rc::clone(state);
    let writer = Rc::clone(state);
    let error = Rc::clone(error);
    let actions = Rc::clone(actions);
    ReviewAccess::new(
        move |_| reader.borrow().clone(),
        move |_, action| {
            actions.borrow_mut().push(action.clone());
            if let Some(failure) = error.borrow().clone() {
                return Err(failure);
            }
            let mut guard = writer.borrow_mut();
            let Some(current) = guard.as_mut() else {
                return Ok(None);
            };
            match action {
                ReviewAction::UpdateSettings(settings) => {
                    current.settings = settings.clone();
                }
                ReviewAction::Start => {
                    current.snapshot.status = ReviewStatus::Running;
                    current.snapshot.report = None;
                    current.snapshot.partial = PartialReview::default();
                    if current.snapshot.progress.total == 0 {
                        current.snapshot.progress = ReviewProgress {
                            completed: 0,
                            total: 3,
                        };
                    }
                }
                ReviewAction::Cancel => {
                    current.snapshot.status = ReviewStatus::Cancelled;
                }
                ReviewAction::Resume => {
                    current.snapshot.status = ReviewStatus::Running;
                }
                ReviewAction::ApplyReport => {
                    current.game_revision = Revision::from(1);
                    current.snapshot.applied = Some(current.game_revision);
                }
            }
            Ok(guard.clone())
        },
    )
}

fn draw(visual: &mut VisualTestContext) {
    visual.update(|window, cx| {
        window.draw(cx).clear(cx);
        window.refresh();
    });
}

fn click_debug(visual: &mut VisualTestContext, id: &'static str) {
    draw(visual);
    let bounds = visual
        .debug_bounds(id)
        .unwrap_or_else(|| panic!("missing bounds {id}"));
    visual.simulate_click(bounds.center(), Modifiers::none());
    visual.run_until_parked();
}

fn a11y(visual: &mut VisualTestContext) -> String {
    visual.update(|window, _| window.refresh());
    visual
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("a11y tree")
}

fn focus_view(fixture: &Fixture, visual: &mut VisualTestContext) {
    visual.update(|window, cx| {
        let handle = fixture.view.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
    });
}

fn command(commands: &[Command], id: CommandId) -> &Command {
    commands
        .iter()
        .find(|command| command.id == id)
        .unwrap_or_else(|| panic!("missing command {id:?}"))
}

fn state(idle: bool) -> ReviewGameState {
    let snapshot = if idle {
        ReviewSnapshot {
            status: ReviewStatus::Idle,
            progress: ReviewProgress::default(),
            partial: PartialReview::default(),
            report: None,
            applied: None,
        }
    } else {
        small_report()
    };
    ReviewGameState {
        snapshot,
        settings: ReviewSettings {
            engine: Some(kingfisher_app::run_engine::EngineId::new("sf")),
            limit: ReviewLimit::default(),
            options: ReviewOptions::default(),
        },
        engines: vec![
            ReviewEngineChoice::new(EngineId::new("sf"), "Stockfish 17"),
            ReviewEngineChoice::new(EngineId::new("other"), "Other Engine"),
        ],
        selected_node: NodeId::root(),
        game_revision: Revision::from(0),
        has_moves: true,
    }
}

fn node_after_move() -> NodeId {
    let tree = parse_game("1. e4 *").tree;
    tree.main_line().nth(1).unwrap_or_else(NodeId::root)
}

fn partial_with_move() -> PartialReview {
    PartialReview {
        rating: kingfisher_domain::rate_moves::GameRating {
            white_accuracy: Some(
                kingfisher_domain::rate_moves::Accuracy::from_percent(91.5).unwrap(),
            ),
            black_accuracy: Some(
                kingfisher_domain::rate_moves::Accuracy::from_percent(82.0).unwrap(),
            ),
            white_centipawn_loss: Some(
                kingfisher_domain::rate_moves::Centipawns::new(28.0).unwrap(),
            ),
            black_centipawn_loss: Some(
                kingfisher_domain::rate_moves::Centipawns::new(47.0).unwrap(),
            ),
            ..Default::default()
        },
        moves: vec![MoveReport {
            node: node_after_move(),
            side: Color::White,
            san: "e4".to_owned(),
            is_null: false,
            score_before: Some(Score::Centipawns(20)),
            score_after: Some(Score::Centipawns(30)),
            best_move: Some("e4".to_owned()),
            quality: Some(MoveQuality::Good),
            accuracy: None,
            centipawn_loss: None,
            phase: kingfisher_domain::rate_moves::GamePhase::Opening,
        }],
    }
}

fn long_pgn(plies: usize) -> String {
    let mut position = Chess::default();
    let mut text = String::new();
    for index in 0..plies {
        if index % 2 == 0 {
            text.push_str(&format!("{}. ", index / 2 + 1));
        }
        let uci = match index % 4 {
            0 => "g1f3",
            1 => "g8f6",
            2 => "f3g1",
            _ => "f6g8",
        };
        let parsed: UciMove = uci.parse().expect("uci move");
        let played = parsed.to_move(&position).expect("legal move");
        text.push_str(&shakmaty::san::SanPlus::from_move(position.clone(), played).to_string());
        text.push(' ');
        position = position.play(played).expect("apply move");
    }
    text.push('*');
    text
}

mod draw_chart;
mod press_keys;
mod report;
mod show_status;
mod start_form;
mod verify_domain;
