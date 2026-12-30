//! Aggregates per-move accuracy, loss and quality counts per side and phase.

use kingfisher_domain::rate_moves::{
    Accuracy, Centipawns, ChartSeries, GamePhase, GameRating, harmonic_mean, mean,
};

use super::{MoveReport, PhaseReport};

pub(super) fn aggregate_rating(moves: &[MoveReport]) -> GameRating {
    let mut rating = GameRating::default();
    let mut white_cpl = Vec::new();
    let mut black_cpl = Vec::new();
    let mut white_accuracy = Vec::new();
    let mut black_accuracy = Vec::new();
    for report in moves {
        count_quality(&mut rating, report);
        let Some(accuracy) = report.accuracy else {
            continue;
        };
        let Some(centipawn_loss) = report.centipawn_loss else {
            continue;
        };
        let (cpl, accuracies) = match report.side {
            shakmaty::Color::White => (&mut white_cpl, &mut white_accuracy),
            shakmaty::Color::Black => (&mut black_cpl, &mut black_accuracy),
        };
        cpl.push(centipawn_loss.value());
        accuracies.push(accuracy.value());
    }
    rating.white_centipawn_loss = mean(&white_cpl).and_then(Centipawns::new);
    rating.black_centipawn_loss = mean(&black_cpl).and_then(Centipawns::new);
    rating.white_accuracy = harmonic_mean(&white_accuracy).and_then(Accuracy::from_percent);
    rating.black_accuracy = harmonic_mean(&black_accuracy).and_then(Accuracy::from_percent);
    rating
}

fn count_quality(rating: &mut GameRating, report: &MoveReport) {
    let Some(quality) = report.quality else {
        return;
    };
    let counts = match report.side {
        shakmaty::Color::White => &mut rating.white_qualities,
        shakmaty::Color::Black => &mut rating.black_qualities,
    };
    let slot = quality.index();
    for (index, count) in counts.iter_mut().enumerate() {
        if index == slot {
            *count += 1;
        }
    }
}

pub(super) fn build_phases(moves: &[MoveReport], chart: &ChartSeries) -> Vec<PhaseReport> {
    let mut phases = Vec::new();
    for phase in [
        GamePhase::Opening,
        GamePhase::Middlegame,
        GamePhase::Endgame,
    ] {
        let Some((start, end)) = phase_range(chart, moves.len(), phase) else {
            continue;
        };
        let slice = moves.get(start..end).unwrap_or(&[]);
        phases.push(PhaseReport {
            phase,
            plies: slice.len(),
            rating: aggregate_rating(slice),
        });
    }
    phases
}

fn phase_range(chart: &ChartSeries, len: usize, phase: GamePhase) -> Option<(usize, usize)> {
    let mut start = None;
    let mut end = None;
    for index in 0..len {
        if chart.phases.phase_at(index) == phase {
            start.get_or_insert(index);
            end = Some(index + 1);
        }
    }
    Some((start?, end?))
}
