//! FSRS scheduling behaviour and parity with the committed fixture.

use kingfisher_domain::schedule_review::{
    CardState, ReviewCard, ReviewError, ReviewGrade, ReviewLog, ReviewParameters, ReviewRating,
    Scheduler, date_diff_days, date_scheduler, get_fuzz_range, new_card,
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
    enable_fuzz: bool,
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
        difference <= 1e-9 * scale,
        "{context}: expected {expected:?}, got {actual:?} (difference {difference:?})"
    );
}

fn assert_card(actual: &ReviewCard, expected: &ReviewCard, context: &str) {
    assert_eq!(actual.due, expected.due, "{context}: due");
    assert_eq!(actual.state, expected.state, "{context}: state");
    assert_eq!(
        actual.elapsed_days, expected.elapsed_days,
        "{context}: elapsed_days"
    );
    assert_eq!(
        actual.scheduled_days, expected.scheduled_days,
        "{context}: scheduled_days"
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
    let parsed = ReviewGrade::parse(&step.grade);
    assert!(parsed.is_some());
    let grade = parsed.unwrap_or(ReviewGrade::Good);
    let choices = scheduler.schedule(card, step.at);
    for candidate in ReviewGrade::ALL {
        assert_card(
            &choices.get(candidate).card,
            step.options.card_for(candidate),
            &format!("{context} option {candidate:?}"),
        );
    }
    let chosen = choices.get(grade);
    assert_card(
        &chosen.card,
        &step.result,
        &format!("{context} chosen result"),
    );
    assert_log(&chosen.log, &step.log, context);
    chosen.card.clone()
}

#[test]
fn matches_committed_ts_fsrs_fixture_exactly() {
    let fixture: Fixture = serde_json::from_str(include_str!("fixtures/fsrs.json")).unwrap();
    let weights: [f64; 17] = fixture.params.w.as_slice().try_into().expect("17 weights");
    let parameters = ReviewParameters {
        request_retention: fixture.params.request_retention,
        maximum_interval: fixture.params.maximum_interval,
        w: weights,
        enable_fuzz: fixture.params.enable_fuzz,
    };
    assert_eq!(parameters, ReviewParameters::app_defaults());
    let scheduler = Scheduler::new(parameters);
    assert_eq!(scheduler.parameters(), &ReviewParameters::app_defaults());
    for case in &fixture.cases {
        let mut card = new_card(case.created);
        assert_card(&card, &case.initial, &format!("{}: initial", case.name));
        for (index, step) in case.steps.iter().enumerate() {
            let context = format!("{} step {index}", case.name);
            card = apply_step(&card, step, &context, &scheduler);
        }
    }
}

#[test]
fn rollback_restores_a_new_card_and_rejects_manual_reset() {
    let scheduler = Scheduler::app_defaults();
    let start = 1_768_478_400_000_i64;
    let card = new_card(start);
    let log = scheduler.schedule_grade(&card, start, ReviewGrade::Good);
    assert_eq!(log.card.state, CardState::Learning);
    assert_eq!(scheduler.rollback(&log.card, &log.log).unwrap(), card);
    let forgotten = scheduler.forget(&log.card, start + 60_000, true);
    assert!(matches!(
        scheduler.rollback(&forgotten.card, &forgotten.log),
        Err(ReviewError::ManualRollback)
    ));
    assert_eq!(
        ReviewError::ManualRollback.to_string(),
        "cannot roll back a manual rating"
    );
}

#[test]
fn manual_forget_resets_card_and_marks_the_log_manual() {
    let scheduler = Scheduler::app_defaults();
    let start = 1_768_478_400_000_i64;
    let log = scheduler.schedule_grade(&new_card(start), start, ReviewGrade::Good);
    let forgotten = scheduler.forget(&log.card, start + 60_000, true);
    assert_eq!(forgotten.log.rating, ReviewRating::Manual);
    assert_eq!(forgotten.card.state, CardState::New);
    assert_eq!(forgotten.card.reps, 0);
    assert_eq!(forgotten.card.lapses, 0);
    assert_eq!(forgotten.card.due, start + 60_000);
    assert_eq!(forgotten.card.last_review, Some(start));
}

#[test]
fn rollback_restores_learning_and_review_cards_and_lapses() {
    let scheduler = Scheduler::new(ReviewParameters::default());
    let start = 1_768_478_400_000_i64;
    let card = ReviewCard {
        due: start,
        stability: 10.0,
        difficulty: 5.0,
        elapsed_days: 2,
        scheduled_days: 10,
        reps: 2,
        lapses: 1,
        state: CardState::Review,
        last_review: Some(start - 5 * 86_400_000),
    };
    let again = scheduler.schedule_grade(&card, start, ReviewGrade::Again);
    assert_eq!(again.card.state, CardState::Relearning);
    let restored = scheduler.rollback(&again.card, &again.log).unwrap();
    assert_eq!(restored.state, CardState::Review);
    assert_eq!(restored.lapses, 1);
    let good = scheduler.schedule_grade(&again.card, start + 86_400_000, ReviewGrade::Good);
    let from_relearning = scheduler.rollback(&good.card, &good.log).unwrap();
    assert_eq!(from_relearning.state, CardState::Relearning);
    assert_eq!(from_relearning.last_review, Some(start));
}

#[test]
fn rollback_keeps_lapses_when_again_was_not_a_review_lapse() {
    let scheduler = Scheduler::default();
    let start = 1_768_478_400_000_i64;
    let card = ReviewCard {
        due: start,
        stability: 2.0,
        difficulty: 5.0,
        elapsed_days: 1,
        scheduled_days: 1,
        reps: 2,
        lapses: 3,
        state: CardState::Learning,
        last_review: Some(start - 86_400_000),
    };
    let item = scheduler.schedule_grade(&card, start, ReviewGrade::Again);
    let restored = scheduler.rollback(&item.card, &item.log).unwrap();
    assert_eq!(restored.lapses, 3);
    assert_eq!(restored.state, CardState::Learning);
}

#[test]
fn forget_without_reset_keeps_reps_and_lapses() {
    let scheduler = Scheduler::default();
    let start = 1_768_478_400_000_i64;
    let card = ReviewCard {
        due: start,
        stability: 4.0,
        difficulty: 6.0,
        elapsed_days: 2,
        scheduled_days: 4,
        reps: 3,
        lapses: 2,
        state: CardState::Learning,
        last_review: Some(start - 2 * 86_400_000),
    };
    let outcome = scheduler.forget(&card, start, false);
    assert_eq!(outcome.card.reps, 3);
    assert_eq!(outcome.card.lapses, 2);
    assert_eq!(outcome.log.scheduled_days, 2);
    assert_eq!(outcome.log.last_elapsed_days, 2);
    let fresh = new_card(start);
    let forgotten_new = scheduler.forget(&fresh, start, true);
    assert_eq!(forgotten_new.log.elapsed_days, 0);
    assert_eq!(forgotten_new.log.scheduled_days, 0);
}

#[test]
fn retrievability_only_applies_to_review_cards() {
    let scheduler = Scheduler::app_defaults();
    let start = 1_768_478_400_000_i64;
    let new = new_card(start);
    assert_eq!(scheduler.retrievability(&new, start), None);
    let review_card = ReviewCard {
        due: start,
        stability: 10.0,
        difficulty: 5.0,
        elapsed_days: 0,
        scheduled_days: 10,
        reps: 2,
        lapses: 0,
        state: CardState::Review,
        last_review: Some(start - 5 * 86_400_000),
    };
    let value = scheduler.retrievability(&review_card, start).unwrap();
    assert!((50.0..=100.0).contains(&value));
    let mut without_review = review_card.clone();
    without_review.last_review = None;
    let from_due = scheduler.retrievability(&without_review, start).unwrap();
    assert!((99.0..=100.0).contains(&from_due));
    let late = scheduler.retrievability(&review_card, start + 86_400_000);
    assert!(late.unwrap() < value);
}

#[test]
fn default_parameters_match_ts_fsrs_defaults() {
    let parameters = ReviewParameters::default();
    assert_eq!(parameters.request_retention, 0.9);
    assert_eq!(parameters.maximum_interval, 36_500);
    assert!(!parameters.enable_fuzz);
    assert_eq!(parameters.w.len(), 17);
    assert!(ReviewParameters::app_defaults().enable_fuzz);
}

#[test]
fn default_scheduler_schedules_a_good_new_card_in_ten_minutes() {
    let scheduler = Scheduler::default();
    assert_eq!(scheduler.parameters(), &ReviewParameters::default());
    let start = 1_768_478_400_000_i64;
    let result = scheduler.schedule_grade(&new_card(start), start, ReviewGrade::Good);
    assert_eq!(result.card.due, start + 10 * 60_000);
    assert_eq!(result.log.rating, ReviewRating::Good);
    assert_eq!(result.card.scheduled_days, 0);
    assert!(!scheduler.parameters().enable_fuzz);
}

#[test]
fn app_defaults_enables_fuzzing() {
    assert!(Scheduler::app_defaults().parameters().enable_fuzz);
    assert!(Scheduler::app_defaults().parameters() != &ReviewParameters::default());
}

#[test]
fn custom_retention_changes_intervals_and_is_reported_back() {
    let mut parameters = ReviewParameters::app_defaults();
    parameters.request_retention = 0.8;
    let scheduler = Scheduler::new(parameters.clone());
    assert_eq!(scheduler.parameters(), &parameters);
    let start = 1_768_478_400_000_i64;
    let card = ReviewCard {
        due: start,
        stability: 10.0,
        difficulty: 5.0,
        elapsed_days: 5,
        scheduled_days: 10,
        reps: 2,
        lapses: 0,
        state: CardState::Review,
        last_review: Some(start - 5 * 86_400_000),
    };
    let item = scheduler.schedule_grade(&card, start, ReviewGrade::Good);
    assert!(item.card.scheduled_days > 10);
}

#[test]
fn choices_expose_all_four_grades_in_order() {
    let scheduler = Scheduler::default();
    let start = 1_768_478_400_000_i64;
    let choices = scheduler.schedule(&new_card(start), start);
    let array = choices.clone().into_array();
    assert_eq!(array.len(), 4);
    for (index, grade) in ReviewGrade::ALL.into_iter().enumerate() {
        assert_eq!(array[index], *choices.get(grade));
    }
}

#[test]
fn grade_rating_and_serialization_round_trip() {
    for grade in ReviewGrade::ALL {
        assert_eq!(ReviewGrade::from_u8(grade as u8), Some(grade));
        assert_eq!(ReviewGrade::parse(&format!("{grade:?}")), Some(grade));
        let json = serde_json::to_string(&grade).unwrap();
        assert_eq!(json, (grade as u8).to_string());
        assert_eq!(serde_json::from_str::<ReviewGrade>(&json).unwrap(), grade);
        let rating = grade.rating();
        assert_eq!(ReviewRating::from_u8(rating as u8), Some(rating));
        let rating_json = serde_json::to_string(&rating).unwrap();
        let parsed: ReviewRating = serde_json::from_str(&rating_json).unwrap();
        assert_eq!(parsed, rating);
    }
}

#[test]
fn grade_parser_accepts_lowercase_and_numeric_names() {
    assert_eq!(ReviewGrade::parse("again"), Some(ReviewGrade::Again));
    assert_eq!(ReviewGrade::parse("hard"), Some(ReviewGrade::Hard));
    assert_eq!(ReviewGrade::parse("good"), Some(ReviewGrade::Good));
    assert_eq!(ReviewGrade::parse("easy"), Some(ReviewGrade::Easy));
    assert_eq!(ReviewGrade::parse("1"), Some(ReviewGrade::Again));
    assert_eq!(ReviewGrade::parse("2"), Some(ReviewGrade::Hard));
    assert_eq!(ReviewGrade::parse("3"), Some(ReviewGrade::Good));
    assert_eq!(ReviewGrade::parse("4"), Some(ReviewGrade::Easy));
    assert_eq!(ReviewGrade::parse("5"), None);
}

#[test]
fn invalid_numeric_enum_values_are_rejected() {
    assert_eq!(ReviewRating::from_u8(0), Some(ReviewRating::Manual));
    let json = serde_json::to_string(&ReviewRating::Manual).unwrap();
    assert_eq!(
        serde_json::from_str::<ReviewRating>(&json).unwrap(),
        ReviewRating::Manual
    );
    assert_eq!(ReviewRating::from_u8(9), None);
    assert_eq!(ReviewGrade::from_u8(9), None);
    assert_eq!(CardState::from_u8(9), None);
    assert!(serde_json::from_str::<ReviewGrade>("9").is_err());
    assert!(serde_json::from_str::<ReviewRating>("9").is_err());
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
    let card = new_card(100);
    let json = serde_json::to_value(&card).unwrap();
    assert_eq!(json["state"], 0);
    assert!(json.get("last_review").is_none());
    let roundtrip: ReviewCard = serde_json::from_value(json).unwrap();
    assert_eq!(roundtrip, card);
    let scheduler = Scheduler::default();
    let item = scheduler.schedule_grade(&card, 100, ReviewGrade::Easy);
    let item_json = serde_json::to_string(&item).unwrap();
    let back: kingfisher_domain::schedule_review::ReviewItem =
        serde_json::from_str(&item_json).unwrap();
    assert_eq!(back, item);
}

#[test]
fn date_helpers_convert_days_and_minutes() {
    assert_eq!(date_scheduler(1_000, 2, true), 1_000 + 2 * 86_400_000);
    assert_eq!(date_scheduler(1_000, 5, false), 1_000 + 5 * 60_000);
    assert_eq!(date_diff_days(1_000 + 3 * 86_400_000, 1_000), 3);
    assert_eq!(date_diff_days(1_000 + 3 * 86_400_000 + 1, 1_000), 3);
    assert_eq!(date_diff_days(1_000, 1_000 + 86_400_000), -1);
}

#[test]
fn fuzz_ranges_cover_all_interval_buckets_and_limits() {
    assert_eq!(get_fuzz_range(2.0, 0.0, 36_500), (2, 3));
    assert_range(5.0, 0.0, 36_500, (2, 100));
    assert_range(10.0, 0.0, 36_500, (2, 100));
    assert_range(30.0, 0.0, 36_500, (2, 100));
    assert_range(30.0, 20.0, 36_500, (21, 100));
    assert_range(100.0, 0.0, 50, (2, 50));
    assert_range(2.0, 5.6, 36_500, (2, 100));
    assert_eq!(get_fuzz_range(5.0, 4.9, 36_500), (5, 6));
}

fn assert_range(interval: f64, elapsed: f64, maximum: i64, bounds: (i64, i64)) {
    let (min, max) = get_fuzz_range(interval, elapsed, maximum);
    let (min_floor, max_ceiling) = bounds;
    assert!(min >= min_floor, "{min} < {min_floor}");
    assert!(max <= max_ceiling, "{max} > {max_ceiling}");
    assert!(min <= max, "{min} > {max}");
}
