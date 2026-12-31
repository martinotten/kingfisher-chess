//! Opening, selecting and revealing activity tabs.

use std::path::{Path, PathBuf};

use gpui::{App, Context};
use kingfisher_app::arrange_tabs::{ActivityKind, TabContent, TabId};

use super::Workspace;
use super::play_games::PlayActivity;
use super::practice_openings::PracticeActivity;
use super::solve_puzzles::PuzzleActivity;

struct NewActivity {
    kind: ActivityKind,
    start: ActivityStart,
}

/// What a new activity begins with.
enum ActivityStart {
    /// The setup or file used last.
    Remembered,
    /// A game from this position.
    Position(String),
    /// This repertoire file.
    Repertoire(PathBuf),
}

impl Workspace {
    /// The active tab while it shows nothing but the start page.
    pub(in crate::open_window) fn active_start_tab(&self) -> Option<TabId> {
        self.tabs.active().filter(|id| {
            !self.setups.contains_key(id)
                && self
                    .tabs
                    .tab(*id)
                    .is_some_and(|tab| matches!(tab.content(), TabContent::Start))
        })
    }

    fn create_activity(&mut self, tab_id: TabId, activity: NewActivity, cx: &mut Context<Self>) {
        if self.activities.contains_key(&tab_id) {
            return;
        }
        match activity.kind {
            ActivityKind::PlayEngine => {
                let position = match activity.start {
                    ActivityStart::Position(fen) => Some(fen),
                    ActivityStart::Remembered | ActivityStart::Repertoire(_) => None,
                };
                let play = PlayActivity::open(tab_id, self, position, cx);
                self.activities.insert(tab_id, Box::new(play));
            }
            ActivityKind::SolvePuzzles => {
                let puzzles = PuzzleActivity::open(tab_id, self, cx);
                self.activities.insert(tab_id, Box::new(puzzles));
            }
            ActivityKind::PracticeOpenings => {
                let repertoire = match activity.start {
                    ActivityStart::Repertoire(path) => Some(path),
                    ActivityStart::Remembered | ActivityStart::Position(_) => None,
                };
                let practice = PracticeActivity::open(tab_id, self, repertoire, cx);
                self.activities.insert(tab_id, Box::new(practice));
            }
        }
    }

    pub(in crate::open_window) fn ensure_activity(
        &mut self,
        tab_id: TabId,
        cx: &mut Context<Self>,
    ) {
        if self.activities.contains_key(&tab_id) {
            return;
        }
        let kind = self.tabs.tab(tab_id).and_then(|tab| match tab.content() {
            TabContent::Activity(kind) => Some(*kind),
            _ => None,
        });
        if let Some(kind) = kind {
            self.create_activity(
                tab_id,
                NewActivity {
                    kind,
                    start: ActivityStart::Remembered,
                },
                cx,
            );
        }
    }

    /// The activity tab whose results belong to the file `path`.
    pub(in crate::open_window) fn activity_using(&self, path: &Path) -> Option<TabId> {
        self.activities
            .iter()
            .find_map(|(id, activity)| activity.uses_file(path).then_some(*id))
    }

    pub(in crate::open_window) fn reveal_activity(
        &mut self,
        tab_id: TabId,
        cx: &mut Context<Self>,
    ) {
        if self.tabs.active() != Some(tab_id) {
            drop(self.tabs.activate(tab_id));
        }
        if self.pages.page() != super::Page::Board {
            self.finish_active_comment(cx);
            self.pages.show(super::Page::Board);
        }
        self.ensure_activity(tab_id, cx);
        self.sync_tabs(cx);
        self.refresh_active_view(cx);
        self.schedule_session(cx);
        self.focus_active(cx);
        cx.notify();
    }

    fn open_activity(&mut self, kind: ActivityKind, start: ActivityStart, cx: &mut Context<Self>) {
        let tab_id = match self.active_start_tab() {
            Some(id) => {
                drop(self.tabs.replace_content(id, TabContent::Activity(kind)));
                id
            }
            None => self.tabs.open_new(TabContent::Activity(kind)),
        };
        self.create_activity(tab_id, NewActivity { kind, start }, cx);
        self.reveal_activity(tab_id, cx);
    }

    fn activity_tab(&self, kind: ActivityKind) -> Option<TabId> {
        self.tabs
            .active()
            .filter(|id| self.is_activity_tab(*id, kind))
    }

    fn reusable_activity_tab(&self, kind: ActivityKind, cx: &App) -> Option<TabId> {
        self.tabs.tabs().iter().find_map(|tab| {
            if !self.is_activity_tab(tab.id(), kind) {
                return None;
            }
            self.activities
                .get(&tab.id())
                .is_some_and(|activity| activity.is_reusable(cx))
                .then_some(tab.id())
        })
    }

    fn is_activity_tab(&self, tab_id: TabId, kind: ActivityKind) -> bool {
        self.tabs.tab(tab_id).is_some_and(
            |tab| matches!(tab.content(), TabContent::Activity(other) if *other == kind),
        )
    }

    pub(in crate::open_window) fn show_activity(
        &mut self,
        kind: ActivityKind,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = self.activity_tab(kind) {
            self.reveal_activity(id, cx);
            return;
        }
        if let Some(id) = self.reusable_activity_tab(kind, cx) {
            self.reveal_activity(id, cx);
            return;
        }
        self.open_activity(kind, ActivityStart::Remembered, cx);
    }

    pub(in crate::open_window) fn open_solve_puzzles(&mut self, cx: &mut Context<Self>) {
        self.open_activity(ActivityKind::SolvePuzzles, ActivityStart::Remembered, cx);
    }

    pub(in crate::open_window) fn open_practice(&mut self, cx: &mut Context<Self>) {
        self.open_activity(
            ActivityKind::PracticeOpenings,
            ActivityStart::Remembered,
            cx,
        );
    }

    /// Practises the repertoire at `path`, in the tab that already does so if there is one.
    pub(in crate::open_window) fn practice_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        match self.activity_using(&path) {
            Some(tab_id) => self.reveal_activity(tab_id, cx),
            None => self.open_activity(
                ActivityKind::PracticeOpenings,
                ActivityStart::Repertoire(path),
                cx,
            ),
        }
    }

    pub(in crate::open_window) fn open_play_engine(&mut self, cx: &mut Context<Self>) {
        self.open_activity(ActivityKind::PlayEngine, ActivityStart::Remembered, cx);
    }

    pub(in crate::open_window) fn play_from_here(&mut self, fen: String, cx: &mut Context<Self>) {
        self.open_activity(ActivityKind::PlayEngine, ActivityStart::Position(fen), cx);
    }
}
