//! Search limit kinds, parsing and deferred text input updates.

use gpui::App;
use kingfisher_app::review_game::ReviewLimit;

use super::ReviewGameView;

/// The three search limit kinds of the start form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LimitKind {
    /// Milliseconds per position.
    Time,
    /// Plies per position.
    Depth,
    /// Nodes per position.
    Nodes,
}

impl LimitKind {
    pub(super) const ALL: [Self; 3] = [Self::Time, Self::Depth, Self::Nodes];

    pub(super) fn matches(self, limit: ReviewLimit) -> bool {
        matches!(
            (self, limit),
            (Self::Time, ReviewLimit::Time { .. })
                | (Self::Depth, ReviewLimit::Depth { .. })
                | (Self::Nodes, ReviewLimit::Nodes { .. })
        )
    }

    pub(super) fn default_limit(self) -> ReviewLimit {
        match self {
            Self::Time => ReviewLimit::Time { millis: 500 },
            Self::Depth => ReviewLimit::Depth { plies: 12 },
            Self::Nodes => ReviewLimit::Nodes { nodes: 1_000_000 },
        }
    }
}

pub(super) fn limit_text(limit: ReviewLimit) -> String {
    match limit {
        ReviewLimit::Time { millis } => millis.to_string(),
        ReviewLimit::Depth { plies } => plies.to_string(),
        ReviewLimit::Nodes { nodes } => nodes.to_string(),
    }
}

pub(super) fn parse_limit(text: &str, current: ReviewLimit) -> Option<ReviewLimit> {
    let text = text.trim();
    match current {
        ReviewLimit::Time { .. } => text
            .parse::<u64>()
            .ok()
            .filter(|value| *value > 0)
            .map(|millis| ReviewLimit::Time { millis }),
        ReviewLimit::Depth { .. } => text
            .parse::<u32>()
            .ok()
            .filter(|value| *value > 0)
            .map(|plies| ReviewLimit::Depth { plies }),
        ReviewLimit::Nodes { .. } => text
            .parse::<u64>()
            .ok()
            .filter(|value| *value > 0)
            .map(|nodes| ReviewLimit::Nodes { nodes }),
    }
}

pub(super) fn defer_limit_update(
    weak: gpui::WeakEntity<ReviewGameView>,
    text: String,
    cx: &mut App,
) {
    cx.defer(move |cx| {
        drop(weak.update(cx, |view, cx| view.update_limit_text(&text, cx)));
    });
}
