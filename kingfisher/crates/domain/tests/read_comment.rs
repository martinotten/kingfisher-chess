//! Reading, writing and editing commands inside PGN comments.

use std::time::Duration;

use kingfisher_domain::position_score::Score;
use kingfisher_domain::read_comment::{
    Arrow, Circle, CommentParts, ShapeBrush, UnknownCommand, read, set_clock,
    set_elapsed_move_time, set_eval, set_shapes, write,
};
use proptest::prelude::*;
use shakmaty::Square;

fn cp(value: f64) -> Score {
    Score::Centipawns(value as i32)
}

fn circle(color: ShapeBrush, square: Square) -> Circle {
    Circle {
        brush: color,
        square,
    }
}

fn arrow(color: ShapeBrush, from: Square, to: Square) -> Arrow {
    Arrow {
        brush: color,
        from,
        to,
    }
}

#[test]
fn hides_markup_and_keeps_readable_text_layout() {
    assert_eq!(read("[%eval 0.25]").text, "");
    let strong = read("[%eval 0.25] strong move [%clk 0:01:00]  here");
    assert_eq!(strong.text, "strong move here");
    assert_eq!(strong.eval, Some(cp(25.0)));
    assert_eq!(strong.clock, Some(Duration::from_secs(60)));
    assert_eq!(read("unclosed [%eval").text, "unclosed [%eval");
    let markdown =
        read("[%eval 0.25] # Heading\n\n- one [%clk 0:01:00]  two\n  - nested  \n> quote");
    assert_eq!(
        markdown.text,
        "# Heading\n\n- one two\n  - nested  \n> quote"
    );
    assert_eq!(
        read("[%eval 1]\n## Heading\n[%clk 0:01:00]").text,
        "## Heading"
    );
    assert_eq!(read("  plain  ").text, "plain");
    assert_eq!(read("[%eval 1]   ").text, "");
}

#[test]
fn parses_eval_numbers_mate_and_depth_suffix() {
    let cases = [
        ("[%eval +0.35,18]", cp(35.0)),
        ("[%eval -1.25]", cp(-125.0)),
        ("[%eval -1]", cp(-100.0)),
        ("[%eval #3]", Score::Mate(3)),
        ("[%eval #-3]", Score::Mate(-3)),
        ("[%eval #0]", Score::Mate(0)),
        ("[%eval +0.3][%eval 0.75]", cp(75.0)),
    ];
    for (comment, expected) in cases {
        let parts = read(comment);
        assert_eq!(parts.eval, Some(expected), "{comment}");
        assert_eq!(parts.text, "", "{comment}");
    }
}

#[test]
fn malformed_known_commands_are_kept_as_unknown_commands() {
    for comment in [
        "[%eval nonsense]",
        "[%eval NaN]",
        "[%eval #]",
        "[%clk 0:01:00]",
    ] {
        let parts = read(comment);
        assert_eq!(parts.eval, None, "{comment}");
        if comment.contains("clk") {
            assert_eq!(parts.clock, Some(Duration::from_secs(60)));
        } else {
            assert_eq!(parts.unknown.len(), 1, "{comment}");
            assert_eq!(parts.text, "", "{comment}");
        }
    }
    let invalid = read("[%eval nonsense]");
    assert_eq!(invalid.unknown[0].name, "eval");
    assert_eq!(invalid.unknown[0].value, "nonsense");
    assert_eq!(write(&invalid), "[%eval nonsense]");
}

#[test]
fn parses_clock_and_elapsed_time_with_fractional_seconds() {
    let parts = read("[%clk 0:04:59.125] [%emt 0:00:00.875] move");
    assert_eq!(parts.clock, Some(Duration::from_millis(299_125)));
    assert_eq!(parts.elapsed_move_time, Some(Duration::from_millis(875)));
    assert_eq!(parts.text, "move");
    assert_eq!(write(&parts), "[%clk 0:04:59.125] [%emt 0:00:00.875] move");
    assert_eq!(
        read("[%clk 1:02:03]").clock,
        Some(Duration::from_secs(3_723))
    );
    assert_eq!(read("[%clk 1:02]").clock, Some(Duration::from_secs(62)));
    assert_eq!(
        read("[%clk 0:00:00.5]").clock,
        Some(Duration::from_millis(500))
    );
    assert_eq!(
        read("[%clk 0:00:00.05]").clock,
        Some(Duration::from_millis(50))
    );
}

#[test]
fn malformed_durations_are_kept_as_unknown_commands() {
    for value in [
        "0:61:00",
        "0:00:60",
        "1:2:3:4",
        "0:00:00.",
        "0:00:00.1234",
        "0:00:00.abc",
        "a:00:00",
        "0:00:xx:",
    ] {
        let comment = format!("[%clk {value}]");
        let parts = read(&comment);
        assert_eq!(parts.clock, None, "{comment}");
        assert_eq!(parts.unknown.len(), 1, "{comment}");
    }
    let huge = read("[%clk 99999999999999999999:00:00]");
    assert_eq!(huge.clock, None);
    assert_eq!(huge.unknown.len(), 1);
}

#[test]
fn parses_circles_and_arrows_in_their_order() {
    let parts = read("note [%csl Gc3,Ra1] [%cal Bd2d4,Ge2e4] end");
    assert_eq!(
        parts.circles,
        vec![
            circle(ShapeBrush::Green, Square::C3),
            circle(ShapeBrush::Red, Square::A1),
        ]
    );
    assert_eq!(
        parts.arrows,
        vec![
            arrow(ShapeBrush::Blue, Square::D2, Square::D4),
            arrow(ShapeBrush::Green, Square::E2, Square::E4),
        ]
    );
    assert_eq!(parts.text, "note end");
    assert_eq!(write(&parts), "[%csl Gc3,Ra1] [%cal Bd2d4,Ge2e4] note end");
    for (code, color) in [
        ('G', ShapeBrush::Green),
        ('R', ShapeBrush::Red),
        ('Y', ShapeBrush::Yellow),
        ('B', ShapeBrush::Blue),
    ] {
        assert_eq!(ShapeBrush::from_code(code), Some(color));
        assert_eq!(color.code(), code);
    }
    assert_eq!(ShapeBrush::from_code('X'), None);
}

#[test]
fn malformed_shapes_are_kept_as_unknown_commands() {
    for comment in [
        "[%csl]",
        "[%csl Xa1]",
        "[%csl Ga9]",
        "[%csl Gaa]",
        "[%csl Ga1bb]",
        "[%cal]",
        "[%cal ]",
        "[%cal Ge2e]",
        "[%cal Ge2e4x]",
        "[%cal Xe2e4]",
        "[%emt nonsense]",
    ] {
        let parts = read(comment);
        assert!(parts.circles.is_empty(), "{comment}");
        assert!(parts.arrows.is_empty(), "{comment}");
        assert_eq!(parts.unknown.len(), 1, "{comment}");
    }
}

#[test]
fn unknown_commands_survive_in_order_with_known_commands() {
    let comment = "[%clk 0:01:00] [%foo x] [%eval 0.35] [%bar] [%cal Ge2e4] [%csl Ra1] note";
    let parts = read(comment);
    assert_eq!(write(&parts), comment);
    assert_eq!(read(&write(&parts)), parts);
    assert_eq!(
        parts.unknown,
        vec![
            UnknownCommand {
                name: "foo".to_string(),
                value: "x".to_string(),
            },
            UnknownCommand {
                name: "bar".to_string(),
                value: String::new(),
            },
        ]
    );
    let weird = read("[% foo  a  b] [%] [%custom]");
    assert_eq!(weird.unknown[0].name, "foo");
    assert_eq!(weird.unknown[0].value, "a  b");
    assert_eq!(weird.unknown[1].name, "");
    assert_eq!(write(&weird), "[%foo a  b] [%] [%custom]");
    assert_eq!(read(&write(&weird)), weird);
}

#[test]
fn write_uses_canonical_order_for_fresh_parts() {
    let mut parts = CommentParts::new("note");
    parts.arrows = vec![arrow(ShapeBrush::Green, Square::E2, Square::E4)];
    parts.circles = vec![circle(ShapeBrush::Red, Square::A1)];
    parts.eval = Some(Score::Mate(-3));
    parts.elapsed_move_time = Some(Duration::from_millis(875));
    parts.clock = Some(Duration::from_secs(60));
    parts.unknown = vec![UnknownCommand {
        name: "custom".to_string(),
        value: "keep".to_string(),
    }];
    assert_eq!(
        write(&parts),
        "[%eval #-3] [%clk 0:01:00] [%emt 0:00:00.875] [%csl Ra1] [%cal Ge2e4] [%custom keep] note"
    );
    assert_eq!(read(&write(&parts)), parts);
    assert_eq!(write(&CommentParts::default()), "");
}

#[test]
fn setting_eval_changes_only_the_eval_command() {
    let original = "note [%clk 0:01:00] [%foo keep] [%cal Ge2e4] tail";
    let inserted = set_eval(original, Some(cp(35.0)));
    assert_eq!(
        inserted,
        "[%eval 0.35] note [%clk 0:01:00] [%foo keep] [%cal Ge2e4] tail"
    );
    let changed = set_eval(&inserted, Some(Score::Mate(-3)));
    assert_eq!(
        changed,
        "[%eval #-3] note [%clk 0:01:00] [%foo keep] [%cal Ge2e4] tail"
    );
    assert_eq!(set_eval(&changed, None), original);
    let middle = "before [%eval 0.25] after";
    assert_eq!(
        set_eval(middle, Some(cp(35.0))),
        "before [%eval 0.35] after"
    );
    assert_eq!(set_eval(middle, None), "before after");
    assert_eq!(
        set_eval("[%eval 0.1] text [%eval 0.2]", Some(cp(30.0))),
        "[%eval 0.3] text"
    );
    assert_eq!(set_eval("[%eval 0.1][%eval 0.2]", None), "");
    assert_eq!(
        set_eval("unclosed [%eval", Some(cp(35.0))),
        "[%eval 0.35] unclosed [%eval"
    );
    assert_eq!(set_eval("unclosed [%eval", None), "unclosed [%eval");
}

#[test]
fn setting_clock_and_elapsed_time_changes_only_that_command() {
    let original = "note [%clk 0:01:00] [%foo keep] tail";
    let updated = set_clock(original, Some(Duration::from_millis(12_500)));
    assert_eq!(updated, "note [%clk 0:00:12.500] [%foo keep] tail");
    assert_eq!(set_clock(&updated, None), "note [%foo keep] tail");
    assert_eq!(
        set_clock("", Some(Duration::from_secs(60))),
        "[%clk 0:01:00]"
    );
    assert_eq!(
        set_clock("note", Some(Duration::from_secs(5))),
        "[%clk 0:00:05] note"
    );
    assert_eq!(set_clock("note", None), "note");
    let with_elapsed = set_elapsed_move_time(original, Some(Duration::from_millis(875)));
    assert_eq!(
        with_elapsed,
        "[%emt 0:00:00.875] note [%clk 0:01:00] [%foo keep] tail"
    );
    assert_eq!(set_elapsed_move_time(&with_elapsed, None), original);
    assert_eq!(
        set_elapsed_move_time("old [%emt 0:00:01] tail", Some(Duration::from_secs(2))),
        "old [%emt 0:00:02] tail"
    );
}

#[test]
fn setting_shapes_changes_only_the_shape_commands() {
    let original = "note [%csl Ba1] [%clk 0:01:00] [%cal Ge2e4] [%foo x] tail";
    let new_circles = [circle(ShapeBrush::Red, Square::H8)];
    let new_arrows = [arrow(ShapeBrush::Yellow, Square::A2, Square::A4)];
    let updated = set_shapes(original, &new_circles, &new_arrows);
    assert_eq!(
        updated,
        "note [%csl Rh8] [%clk 0:01:00] [%cal Ya2a4] [%foo x] tail"
    );
    assert_eq!(
        set_shapes(&updated, &[], &[]),
        "note [%clk 0:01:00] [%foo x] tail"
    );
    assert_eq!(
        set_shapes("note", &new_circles, &new_arrows),
        "[%csl Rh8] [%cal Ya2a4] note"
    );
    assert_eq!(set_shapes("note", &new_circles, &[]), "[%csl Rh8] note");
    assert_eq!(set_shapes("note", &[], &new_arrows), "[%cal Ya2a4] note");
    assert_eq!(set_shapes("note", &[], &[]), "note");
    assert_eq!(set_shapes("", &new_circles, &[]), "[%csl Rh8]");
    assert_eq!(
        set_shapes("[%csl Ra1] [%cal Ge2e4]", &new_circles, &new_arrows),
        "[%csl Rh8] [%cal Ya2a4]"
    );
}

#[test]
fn multiple_commands_of_one_kind_merge_and_keep_positions() {
    let parts = read("[%csl Ra1] [%foo x] [%csl Gb2] note");
    assert_eq!(
        parts.circles,
        vec![
            circle(ShapeBrush::Red, Square::A1),
            circle(ShapeBrush::Green, Square::B2),
        ]
    );
    assert_eq!(write(&parts), "[%csl Ra1,Gb2] [%foo x] note");
    let clocks = read("[%clk 0:01:00] [%clk 0:02:00]");
    assert_eq!(clocks.clock, Some(Duration::from_secs(120)));
    assert_eq!(write(&clocks), "[%clk 0:02:00]");
}

fn reference_parts() -> CommentParts {
    let mut parts = CommentParts::new("text");
    parts.eval = Some(cp(35.0));
    parts.clock = Some(Duration::from_secs(60));
    parts.elapsed_move_time = Some(Duration::from_millis(25));
    parts.circles = vec![circle(ShapeBrush::Green, Square::A1)];
    parts.arrows = vec![arrow(ShapeBrush::Red, Square::B1, Square::B2)];
    parts.unknown = vec![UnknownCommand {
        name: "foo".to_string(),
        value: "bar".to_string(),
    }];
    parts
}

#[test]
fn equality_observes_every_field() {
    let base = reference_parts();
    assert_eq!(base, reference_parts());
    let mut different = base.clone();
    different.text = "other".to_string();
    assert_ne!(base, different);
    different = base.clone();
    different.eval = Some(cp(36.0));
    assert_ne!(base, different);
    different = base.clone();
    different.clock = Some(Duration::from_secs(61));
    assert_ne!(base, different);
    different = base.clone();
    different.elapsed_move_time = None;
    assert_ne!(base, different);
    different = base.clone();
    different.circles.clear();
    assert_ne!(base, different);
    different = base.clone();
    different.arrows.clear();
    assert_ne!(base, different);
    different = base.clone();
    different.unknown.clear();
    assert_ne!(base, different);
}

fn text_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec("[a-z0-9]{1,5}", 0..4).prop_map(|words| words.join(" "))
}

fn eval_strategy() -> impl Strategy<Value = Score> {
    prop_oneof![
        (-10_000i32..=10_000).prop_map(Score::Centipawns),
        (-20i32..=20).prop_map(Score::Mate),
    ]
}

fn duration_strategy() -> impl Strategy<Value = Duration> {
    (0u64..100_000, 0u64..1_000)
        .prop_map(|(seconds, millis)| Duration::from_millis(seconds * 1_000 + millis))
}

fn square_strategy() -> impl Strategy<Value = Square> {
    (0u32..64).prop_map(Square::new)
}

fn color_strategy() -> impl Strategy<Value = ShapeBrush> {
    prop_oneof![
        Just(ShapeBrush::Green),
        Just(ShapeBrush::Red),
        Just(ShapeBrush::Yellow),
        Just(ShapeBrush::Blue),
    ]
}

fn shapes_of_circles() -> impl Strategy<Value = Vec<Circle>> {
    prop::collection::vec((color_strategy(), square_strategy()), 0..3).prop_map(|items| {
        items
            .into_iter()
            .map(|(brush, square)| Circle { brush, square })
            .collect()
    })
}

fn shapes_of_arrows() -> impl Strategy<Value = Vec<Arrow>> {
    prop::collection::vec(
        (color_strategy(), square_strategy(), square_strategy()),
        0..3,
    )
    .prop_map(|items| {
        items
            .into_iter()
            .map(|(brush, from, to)| Arrow { brush, from, to })
            .collect()
    })
}

fn unknown_strategy() -> impl Strategy<Value = Vec<UnknownCommand>> {
    let name = "[a-z]{1,6}".prop_filter("not a known command", |name| {
        !matches!(name.as_str(), "eval" | "clk" | "emt" | "csl" | "cal")
    });
    let value = "[a-z0-9 ]{0,8}".prop_map(|text| text.trim().to_string());
    prop::collection::vec((name, value), 0..3).prop_map(|items| {
        items
            .into_iter()
            .map(|(name, value)| UnknownCommand { name, value })
            .collect()
    })
}

fn parts_strategy() -> impl Strategy<Value = CommentParts> {
    (
        text_strategy(),
        prop::option::of(eval_strategy()),
        prop::option::of(duration_strategy()),
        prop::option::of(duration_strategy()),
        shapes_of_circles(),
        shapes_of_arrows(),
        unknown_strategy(),
    )
        .prop_map(|(text, eval, clock, elapsed, circles, arrows, unknown)| {
            let mut parts = CommentParts::new(text);
            parts.eval = eval;
            parts.clock = clock;
            parts.elapsed_move_time = elapsed;
            parts.circles = circles;
            parts.arrows = arrows;
            parts.unknown = unknown;
            parts
        })
}

proptest! {
    #[test]
    fn reading_writing_and_reading_any_parts_recovers_them(parts in parts_strategy()) {
        prop_assert_eq!(read(&write(&parts)), parts);
    }

    #[test]
    fn reading_writing_and_reading_any_comment_text_recovers_it(
        comment in prop::collection::vec(
            prop_oneof![
                Just('a'), Just(' '), Just('\n'), Just('['), Just('%'), Just(']'),
                Just(':'), Just(','), Just('#'), Just('.'), Just('0'), Just('1'),
            ],
            0..80,
        ).prop_map(|characters| characters.into_iter().collect::<String>())
    ) {
        let parts = read(&comment);
        prop_assert_eq!(read(&write(&parts)), parts);
    }

    #[test]
    fn setting_eval_never_changes_other_commands(
        comment in Just(String::from("[%clk 0:01:00] note")),
        eval in eval_strategy(),
    ) {
        let updated = set_eval(&comment, Some(eval));
        let parts = read(&updated);
        prop_assert_eq!(parts.eval, Some(eval));
        prop_assert_eq!(parts.clock, Some(Duration::from_secs(60)));
        prop_assert_eq!(parts.text, "note");
    }
}
