//! Opening repertoire training: cards, sessions, coverage and progress.

mod error;
mod find_gaps;
mod open_repertoire;
mod play_session;
mod port;
mod practice_flow;
mod read_repertoire;
mod schedule_progress;

#[cfg(test)]
mod tests;

pub use kingfisher_domain::schedule_review::{ReviewGrade, Timestamp};
pub use shakmaty::Color;

pub use self::error::PracticeError;
pub use self::find_gaps::{CoverageGap, CoverageReport};
pub use self::open_repertoire::OpenedRepertoire;
pub use self::play_session::{
    AnswerOutcome, CardView, Hint, HintLevel, PracticeSession, SessionMode, SessionOptions,
    SessionTotals,
};
pub use self::port::{
    MovePopularity, PROGRESS_VERSION, PlayedMove, PracticeNotice, PracticeStore, ProgressLoad,
    RepertoireRef,
};
pub use self::practice_flow::{
    PracticeAction, PracticeFeedback, PracticeFlow, PracticeOpenRequest, PracticeOpenResult,
    PracticeResult, PracticeSaveRequest, PracticeSaveResult, PracticeSaveState, PracticeScreen,
    PracticeTraining, PracticeViewState,
};
pub use self::read_repertoire::{Card, ExpectedMove, Repertoire};
pub use self::schedule_progress::{
    CardProgress, DailyLimit, DailyNewCount, DifficultLine, PracticeStats, PracticeTime,
    RepertoireProgress, UtcOffset, day_of, is_due, is_learned, is_new,
};
pub use kingfisher_domain::compare_position::PositionKey;
