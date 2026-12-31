//! FSRS scheduling behaviour and comparison with the committed fixture.

use kingfisher_domain::practice_openings::schedule_review::{
    CardState, Days, ReviewCard, ReviewGrade, ReviewItem, ReviewLog, ReviewParameters, Scheduler,
    Timestamp, date_diff_days, get_fuzz_range, new_card,
};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct Fixture {
    params: FixtureParams,
    cases: Vec<FixtureCase>,
}

#[derive(Debug, Deserialize)]
struct FixtureParams {
    request_retention: f64,
    maximum_interval: i64,
    w: Vec<f64>,
}

#[derive(Debug, Deserialize)]
struct FixtureCase {
    name: String,
    created: i64,
    initial: ReviewCard,
    steps: Vec<FixtureStep>,
}

#[derive(Debug, Deserialize)]
struct FixtureStep {
    at: i64,
    grade: String,
    result: ReviewCard,
    log: ReviewLog,
    options: FixtureOptions,
}

#[derive(Debug, Deserialize)]
struct FixtureOptions {
    again: ReviewCard,
    hard: ReviewCard,
    good: ReviewCard,
    easy: ReviewCard,
}

impl FixtureOptions {
    fn card_for(&self, grade: ReviewGrade) -> &ReviewCard {
        match grade {
            ReviewGrade::Again => &self.again,
            ReviewGrade::Hard => &self.hard,
            ReviewGrade::Good => &self.good,
            ReviewGrade::Easy => &self.easy,
        }
    }
}

fn approx_eq(actual: f64, expected: f64, context: &str) {
    let difference = (actual - expected).abs();
    let scale = expected.abs().max(1.0);
    assert!(
        difference <= 1e-6 * scale,
        "{context}: expected {expected:?}, got {actual:?} (difference {difference:?})"
    );
}

fn assert_card_formula(actual: &ReviewCard, expected: &ReviewCard, context: &str) {
    assert_eq!(actual.state, expected.state, "{context}: state");
    assert_eq!(
        actual.elapsed_days, expected.elapsed_days,
        "{context}: elapsed_days"
    );
    assert_eq!(actual.reps, expected.reps, "{context}: reps");
    assert_eq!(actual.lapses, expected.lapses, "{context}: lapses");
    assert_eq!(
        actual.last_review, expected.last_review,
        "{context}: last_review"
    );
    approx_eq(
        actual.stability,
        expected.stability,
        &format!("{context}: stability"),
    );
    approx_eq(
        actual.difficulty,
        expected.difficulty,
        &format!("{context}: difficulty"),
    );
}

fn assert_log(actual: &ReviewLog, expected: &ReviewLog, context: &str) {
    assert_eq!(actual.rating, expected.rating, "{context}: log rating");
    assert_eq!(actual.state, expected.state, "{context}: log state");
    assert_eq!(actual.due, expected.due, "{context}: log due");
    assert_eq!(actual.review, expected.review, "{context}: log review");
    assert_eq!(
        actual.elapsed_days, expected.elapsed_days,
        "{context}: log elapsed_days"
    );
    assert_eq!(
        actual.last_elapsed_days, expected.last_elapsed_days,
        "{context}: log last_elapsed_days"
    );
    assert_eq!(
        actual.scheduled_days, expected.scheduled_days,
        "{context}: log scheduled_days"
    );
    approx_eq(
        actual.stability,
        expected.stability,
        &format!("{context}: log stability"),
    );
    approx_eq(
        actual.difficulty,
        expected.difficulty,
        &format!("{context}: log difficulty"),
    );
}

fn apply_step(
    card: &ReviewCard,
    step: &FixtureStep,
    context: &str,
    scheduler: &Scheduler,
) -> ReviewCard {
    let grade = ReviewGrade::parse(&step.grade).unwrap_or(ReviewGrade::Good);
    let choices = scheduler.schedule(card, Timestamp(step.at));
    for candidate in ReviewGrade::ALL {
        assert_card_formula(
            &choices.get(candidate).card,
            step.options.card_for(candidate),
            &format!("{context} option {candidate:?}"),
        );
    }
    let chosen = choices.get(grade);
    assert_card_formula(
        &chosen.card,
        &step.result,
        &format!("{context} chosen result"),
    );
    assert_log(&chosen.log, &step.log, context);
    step.result.clone()
}

#[test]
fn fixture_formulas_match_without_fuzz() {
    let fixture: Fixture = serde_json::from_str(include_str!("fixtures/fsrs.json")).unwrap();
    let weights: [f64; 17] = fixture.params.w.as_slice().try_into().unwrap();
    let scheduler = Scheduler::new(ReviewParameters {
        request_retention: fixture.params.request_retention,
        maximum_interval: Days(fixture.params.maximum_interval),
        w: weights,
        enable_fuzz: false,
    });
    for case in &fixture.cases {
        let mut card = new_card(Timestamp(case.created));
        assert_card_formula(&card, &case.initial, &format!("{}: initial", case.name));
        for (index, step) in case.steps.iter().enumerate() {
            let context = format!("{} step {index}", case.name);
            card = apply_step(&card, step, &context, &scheduler);
        }
    }
}

#[test]
fn fuzz_range_matches_the_formula_and_stays_ordered() {
    assert_eq!(
        get_fuzz_range(2.0, Days(0), Days(36_500)),
        (Days(2), Days(3))
    );
    let (min, max) = get_fuzz_range(5.0, Days(0), Days(36_500));
    assert!(min <= max && min >= Days(2));
    let (min, max) = get_fuzz_range(30.0, Days(20), Days(36_500));
    assert!(min >= Days(21) && min <= max);
    let (min, max) = get_fuzz_range(100.0, Days(0), Days(50));
    assert!(max <= Days(50) && min <= max);
    let (min, max) = get_fuzz_range(5.0, Days(4), Days(36_500));
    assert!(min >= Days(5) && min <= max);
    let (min, max) = get_fuzz_range(1_000.0, Days(0), Days(100));
    assert_eq!(max, Days(100));
    assert!(min <= max && min >= Days(2));
}

#[test]
fn default_new_card_schedule_and_no_fuzz_intervals() {
    let scheduler = Scheduler::default();
    let start = Timestamp(1_768_478_400_000);
    let result = scheduler.schedule_grade(&new_card(start), start, ReviewGrade::Good);
    assert_eq!(result.card.due, Timestamp(start.0 + 10 * 60_000));
    assert_eq!(result.card.scheduled_days, Days(0));
    assert_eq!(result.card.state, CardState::Learning);
    let easy = scheduler.schedule_grade(&new_card(start), start, ReviewGrade::Easy);
    assert!(easy.card.scheduled_days >= Days(1));
    assert_eq!(result.log.review, start);
    assert_eq!(result.log.rating, ReviewGrade::Good);
}

#[test]
fn new_card_delays_use_learning_minutes_and_easy_days() {
    let scheduler = Scheduler::default();
    let start = Timestamp(1_768_478_400_000);
    let choices = scheduler.schedule(&new_card(start), start);
    assert_eq!(choices.again.card.due, Timestamp(start.0 + 60_000));
    assert_eq!(choices.hard.card.due, Timestamp(start.0 + 5 * 60_000));
    assert_eq!(choices.good.card.due, Timestamp(start.0 + 10 * 60_000));
    assert_eq!(choices.easy.card.due, Timestamp(start.0 + 11 * 86_400_000));
}

#[test]
fn learning_reviews_use_minutes_for_again_and_hard_and_days_for_good() {
    let scheduler = Scheduler::default();
    let start = Timestamp(1_768_478_400_000);
    let learning = scheduler.schedule(&new_card(start), start).good.card;
    let next = Timestamp(start.0 + 600_000);
    let again = scheduler.schedule_grade(&learning, next, ReviewGrade::Again);
    assert_eq!(again.card.scheduled_days, Days(0));
    assert_eq!(again.card.due, Timestamp(start.0 + 600_000 + 5 * 60_000));
    let good = scheduler.schedule_grade(&learning, next, ReviewGrade::Good);
    assert_eq!(good.card.scheduled_days, Days(4));
    assert_eq!(good.card.due, Timestamp(start.0 + 600_000 + 4 * 86_400_000));
    let hard = scheduler.schedule_grade(&learning, next, ReviewGrade::Hard);
    assert_eq!(hard.card.scheduled_days, Days(0));
    assert_eq!(hard.card.due, Timestamp(start.0 + 600_000 + 10 * 60_000));
}

#[test]
fn review_hard_interval_uses_days_when_positive() {
    let scheduler = Scheduler::default();
    let start = Timestamp(1_768_478_400_000);
    let card = ReviewCard {
        due: start,
        stability: 10.0,
        difficulty: 5.0,
        elapsed_days: Days(5),
        scheduled_days: Days(10),
        reps: 2,
        lapses: 0,
        state: CardState::Review,
        last_review: Some(Timestamp(start.0 - 5 * 86_400_000)),
    };
    let choices = scheduler.schedule(&card, start);
    assert_eq!(choices.again.card.due, Timestamp(start.0 + 5 * 60_000));
    assert_eq!(choices.again.card.scheduled_days, Days(0));
    for item in [&choices.hard, &choices.good, &choices.easy] {
        assert!(item.card.scheduled_days >= Days(1));
        assert_eq!(
            item.card.due,
            Timestamp(start.0 + item.card.scheduled_days.0 * 86_400_000)
        );
    }
    assert!(choices.hard.card.scheduled_days < choices.good.card.scheduled_days);
    assert!(choices.good.card.scheduled_days < choices.easy.card.scheduled_days);
}

#[test]
fn default_parameters_match_fsrs_defaults() {
    let parameters = ReviewParameters::default();
    assert_eq!(parameters.request_retention, 0.9);
    assert_eq!(parameters.maximum_interval, Days(36_500));
    assert!(!parameters.enable_fuzz);
    assert_eq!(parameters.w.len(), 17);
    assert!(ReviewParameters::app_defaults().enable_fuzz);
    let scheduler = Scheduler::default();
    assert_eq!(scheduler.parameters(), &parameters);
    assert!(Scheduler::app_defaults().parameters().enable_fuzz);
}

#[test]
fn clock_set_back_treats_elapsed_as_zero_days() {
    let scheduler = Scheduler::default();
    let review_time = Timestamp(1_768_478_400_000);
    let card = ReviewCard {
        due: review_time,
        stability: 10.0,
        difficulty: 5.0,
        elapsed_days: Days(5),
        scheduled_days: Days(10),
        reps: 2,
        lapses: 0,
        state: CardState::Review,
        last_review: Some(review_time),
    };
    let earlier = Timestamp(review_time.0 - 86_400_000);
    assert_eq!(date_diff_days(earlier, review_time), Days(0));
    let result = scheduler.schedule_grade(&card, earlier, ReviewGrade::Good);
    assert_eq!(result.log.elapsed_days, Days(0));
    assert!(result.card.stability.is_finite());
    assert!(result.card.difficulty.is_finite());
}

#[test]
fn date_diff_days_counts_whole_days_and_clamps_negative_time() {
    let start = Timestamp(1_000);
    assert_eq!(
        date_diff_days(Timestamp(1_000 + 3 * 86_400_000), start),
        Days(3)
    );
    assert_eq!(
        date_diff_days(Timestamp(1_000 + 3 * 86_400_000 + 1), start),
        Days(3)
    );
    assert_eq!(
        date_diff_days(start, Timestamp(1_000 + 86_400_000)),
        Days(0)
    );
}

#[test]
fn fuzzing_is_deterministic_and_within_range() {
    let scheduler = Scheduler::app_defaults();
    let card = ReviewCard {
        due: Timestamp(1_768_478_400_000),
        stability: 10.0,
        difficulty: 5.0,
        elapsed_days: Days(0),
        scheduled_days: Days(0),
        reps: 2,
        lapses: 0,
        state: CardState::Review,
        last_review: Some(Timestamp(1_768_478_400_000 - 5 * 86_400_000)),
    };
    let first = scheduler.schedule(&card, Timestamp(1_768_478_400_000));
    let second = scheduler.schedule(&card, Timestamp(1_768_478_400_000));
    assert_eq!(first, second);
    assert!(first.good.card.scheduled_days >= Days(1));
}

#[test]
fn grade_serialization_round_trip() {
    for grade in ReviewGrade::ALL {
        assert_eq!(ReviewGrade::from_u8(grade as u8), Some(grade));
        assert_eq!(ReviewGrade::parse(&format!("{grade:?}")), Some(grade));
        let json = serde_json::to_string(&grade).unwrap();
        assert_eq!(json, (grade as u8).to_string());
        assert_eq!(serde_json::from_str::<ReviewGrade>(&json).unwrap(), grade);
    }
}

#[test]
fn grade_parser_accepts_lowercase_and_numeric_names() {
    assert_eq!(ReviewGrade::parse("again"), Some(ReviewGrade::Again));
    assert_eq!(ReviewGrade::parse("hard"), Some(ReviewGrade::Hard));
    assert_eq!(ReviewGrade::parse("good"), Some(ReviewGrade::Good));
    assert_eq!(ReviewGrade::parse("easy"), Some(ReviewGrade::Easy));
    assert_eq!(ReviewGrade::parse("5"), None);
    assert_eq!(ReviewGrade::from_u8(9), None);
    assert_eq!(CardState::from_u8(9), None);
    assert!(serde_json::from_str::<ReviewGrade>("9").is_err());
    assert!(serde_json::from_str::<CardState>("9").is_err());
}

#[test]
fn card_state_serializes_as_its_discriminant() {
    for state in [
        CardState::New,
        CardState::Learning,
        CardState::Review,
        CardState::Relearning,
    ] {
        assert_eq!(CardState::from_u8(state as u8), Some(state));
        let json = serde_json::to_string(&state).unwrap();
        assert_eq!(serde_json::from_str::<CardState>(&json).unwrap(), state);
    }
}

#[test]
fn card_and_log_serialization_matches_stored_shape() {
    let start = Timestamp(100);
    let card = new_card(start);
    let json = serde_json::to_value(&card).unwrap();
    assert_eq!(json["state"], 0);
    assert_eq!(json["due"], 100);
    assert_eq!(json["scheduled_days"], 0);
    assert!(json.get("last_review").is_none());
    let roundtrip: ReviewCard = serde_json::from_value(json).unwrap();
    assert_eq!(roundtrip, card);
    let scheduler = Scheduler::default();
    let item = scheduler.schedule_grade(&card, start, ReviewGrade::Easy);
    let item_json = serde_json::to_string(&item).unwrap();
    let back: ReviewItem = serde_json::from_str(&item_json).unwrap();
    assert_eq!(back, item);
}

#[test]
fn custom_retention_changes_intervals_and_is_reported_back() {
    let parameters = ReviewParameters {
        request_retention: 0.8,
        ..Default::default()
    };
    let scheduler = Scheduler::new(parameters.clone());
    assert_eq!(scheduler.parameters(), &parameters);
    let start = Timestamp(1_768_478_400_000);
    let card = ReviewCard {
        due: start,
        stability: 10.0,
        difficulty: 5.0,
        elapsed_days: Days(5),
        scheduled_days: Days(10),
        reps: 2,
        lapses: 0,
        state: CardState::Review,
        last_review: Some(Timestamp(start.0 - 5 * 86_400_000)),
    };
    let item = scheduler.schedule_grade(&card, start, ReviewGrade::Good);
    assert!(item.card.scheduled_days > Days(10));
}

#[test]
fn choices_expose_all_four_grades_in_order() {
    let scheduler = Scheduler::default();
    let start = Timestamp(1_768_478_400_000);
    let choices = scheduler.schedule(&new_card(start), start);
    let array = choices.clone().into_array();
    assert_eq!(array.len(), 4);
    for (index, grade) in ReviewGrade::ALL.into_iter().enumerate() {
        assert_eq!(array[index], *choices.get(grade));
    }
}
