//! Report identity used to reset the applied state when a new report arrives.

use kingfisher_app::review_game::GameReport;

use super::read_state::ReviewGameState;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ReportKey {
    rendered: String,
}

pub(super) fn report_key(state: &ReviewGameState) -> Option<ReportKey> {
    state.snapshot.report.as_ref().map(key_for)
}

fn key_for(report: &GameReport) -> ReportKey {
    ReportKey {
        rendered: format!("{report:?}"),
    }
}
