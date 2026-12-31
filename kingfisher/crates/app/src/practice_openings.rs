//! Opening repertoire training: cards, sessions, coverage and progress.

mod choose_repertoire;
mod error;
mod find_gaps;
mod locate_position;
mod open_repertoire;
mod play_session;
mod port;
mod practice_flow;
mod read_repertoire;
mod remember_repertoires;
mod schedule_progress;

#[cfg(test)]
mod tests;

pub use kingfisher_domain::practice_openings::schedule_review::{ReviewGrade, Timestamp};

pub use self::choose_repertoire::{
    AUTO_NEXT_DELAY, PracticeTab, RepertoireRequest, RepertoireResult,
};
pub use self::error::PracticeError;
pub use self::find_gaps::{CoverageGap, CoverageReport, PlayedMove};
pub use self::locate_position::{game_with_position, node_with_position};
pub use self::open_repertoire::OpenedRepertoire;
pub use self::play_session::{
    AnswerOutcome, CardView, Hint, HintLevel, PracticeSession, SessionMode, SessionOptions,
    SessionTotals,
};
pub use self::port::{
    PROGRESS_VERSION, PracticeNotice, PracticeStore, ProgressLoad, RepertoireRef,
};
pub use self::practice_flow::{
    ComparisonRequest, GameComparison, PracticeAction, PracticeFeedback, PracticeFlow,
    PracticeOpenRequest, PracticeOpenResult, PracticeResult, PracticeSaveRequest,
    PracticeSaveResult, PracticeSaveState, PracticeScreen, PracticeTraining, PracticeViewState,
};
pub use self::read_repertoire::{Card, ExpectedMove, Repertoire};
pub use self::remember_repertoires::{
    PracticeSettings, RECENT_LIMIT, RecentRepertoire, SETTINGS_KEY,
};
pub use self::schedule_progress::{
    CardProgress, DailyLimit, DailyNewCount, DifficultLine, PracticeStats, PracticeTime,
    RepertoireProgress, UtcOffset, day_of, is_due, is_learned, is_new,
};
pub use kingfisher_domain::compare_position::PositionKey;
