//! Comparing a repertoire with the games of a database.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::Context;
use kingfisher_app::browse_databases::DatabaseCatalogPort;
use kingfisher_app::explore_position::{
    ExplorePositionError, ExplorePositionFlow, ExplorePositionRequest, MoveStats,
};
use kingfisher_app::filter_games::GameFilter;
use kingfisher_app::practice_openings::{
    ComparisonRequest, CoverageReport, PlayedMove, PracticeFlow,
};
use kingfisher_app::run_jobs::Cancel;
use shakmaty::Chess;

use super::super::report_problems::job_failure_problem;
use super::super::show_databases::forward_updates;
use super::super::{JobFailure, Workspace};
use super::PracticeLink;
use crate::explore_position::error_problem;
use crate::report_problem::Problem;
use crate::translate_text::{Language, tr};

/// Why a comparison ended without gaps.
enum CompareError {
    NoDatabase,
    Search(ExplorePositionError),
}

/// Asks a database what was played, until it is cancelled.
struct GameCounter {
    flow: Arc<ExplorePositionFlow>,
    catalogue: Arc<dyn DatabaseCatalogPort>,
    folder: PathBuf,
    /// The database of the explorer. Without one the first database is asked.
    chosen: Option<PathBuf>,
    cancel: Cancel,
}

impl GameCounter {
    /// The name of the database and the gaps its games reveal.
    fn compare(
        &self,
        request: &ComparisonRequest,
        mut counted: impl FnMut(usize),
    ) -> Result<Compared, CompareError> {
        let database = self.database().ok_or(CompareError::NoDatabase)?;
        let mut done = 0;
        let report = request
            .run(|position| {
                let replies = self.replies(&database, position);
                done += 1;
                counted(done);
                replies
            })
            .map_err(CompareError::Search)?;
        let name = database.file_stem().unwrap_or_default().to_string_lossy();
        Ok((name.into_owned(), report))
    }

    fn database(&self) -> Option<PathBuf> {
        self.chosen.clone().or_else(|| {
            // Before the first database there may be no folder either.
            let files = self.catalogue.list(&self.folder, &self.cancel).ok()?;
            files.into_iter().next().map(|file| file.path)
        })
    }

    fn replies(
        &self,
        database: &Path,
        position: &Chess,
    ) -> Result<Vec<PlayedMove>, ExplorePositionError> {
        let request = ExplorePositionRequest {
            database: database.to_path_buf(),
            position: position.clone(),
            filter: GameFilter::default(),
        };
        let stats = self.flow.explore(&request, &self.cancel)?;
        Ok(stats.moves.into_iter().map(played_move).collect())
    }
}

type Compared = (String, CoverageReport);

fn played_move(stats: MoveStats) -> PlayedMove {
    PlayedMove {
        chess_move: stats.chess_move,
        san: stats.san,
        games: stats.games,
    }
}

impl Workspace {
    fn game_counter(&self) -> GameCounter {
        let databases = &self.databases;
        GameCounter {
            flow: Arc::clone(&databases.explorer.flow),
            catalogue: Arc::clone(&databases.browse.port),
            folder: databases.browse.state.catalog.folder().to_path_buf(),
            chosen: databases.explorer.database.clone(),
            cancel: Cancel::new(),
        }
    }

    pub(super) fn compare_repertoire(&mut self, link: &PracticeLink, cx: &mut Context<Self>) {
        let counter = self.game_counter();
        let request = {
            let mut state = link.lock();
            state.comparing.cancel();
            state.comparing = counter.cancel.clone();
            state.tab.flow_mut().map(PracticeFlow::compare_games)
        };
        let Some(request) = request else {
            return;
        };
        let order = request.order();
        let link = link.clone();
        self.reload_practice_later(&link, cx);
        let (sender, receiver) = futures_channel::mpsc::unbounded();
        let shown = link.clone();
        forward_updates(cx, receiver, move |workspace, counted, cx| {
            if let Some(flow) = shown.lock().tab.flow_mut() {
                flow.comparison_goes_on(order, counted);
            }
            workspace.reload_practice_later(&shown, cx);
        });
        self.spawn_job(
            cx,
            move || counter.compare(&request, |counted| drop(sender.unbounded_send(counted))),
            move |workspace, result, cx| {
                let problem = finish_comparison(&link, order, result, Language::current(cx));
                if let Some(problem) = problem {
                    workspace.emit_problem(problem, cx);
                }
                workspace.reload_practice_later(&link, cx);
            },
        );
    }

    pub(super) fn stop_comparing(&mut self, link: &PracticeLink, cx: &mut Context<Self>) {
        {
            let mut state = link.lock();
            state.comparing.cancel();
            if let Some(flow) = state.tab.flow_mut() {
                flow.stop_comparison();
            }
        }
        self.reload_practice_later(link, cx);
    }
}

/// Takes in the gaps and returns what went wrong, unless nobody waits for them.
fn finish_comparison(
    link: &PracticeLink,
    order: u64,
    result: Result<Result<Compared, CompareError>, JobFailure>,
    language: Language,
) -> Option<Problem> {
    let (found, problem) = match result {
        Ok(Ok(found)) => (Some(found), None),
        Ok(Err(error)) => (None, Some(compare_problem(language, &error))),
        Err(failure) => (None, Some(job_failure_problem(language, failure))),
    };
    let mut state = link.open_state()?;
    let wanted = state.tab.flow_mut()?.finish_comparison(order, found);
    problem.filter(|_| wanted)
}

fn compare_problem(language: Language, error: &CompareError) -> Problem {
    match error {
        CompareError::NoDatabase => Problem::new(
            tr!(language, "practice.gap.no_database"),
            tr!(language, "practice.gap.no_database_action"),
        ),
        CompareError::Search(error) => error_problem(language, error),
    }
}
