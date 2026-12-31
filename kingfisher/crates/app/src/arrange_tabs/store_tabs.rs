//! Tab identity, content, pending restored games and language-free titles.

use std::fmt;
use std::path::PathBuf;

use kingfisher_domain::game_tree::Tag;
use kingfisher_domain::parse_pgn::read_tags;

use crate::edit_game::{EditedGame, GameOrigin, Orientation};
use crate::locate_game::{FilePlace, SavedUpdate, TabIssue};

/// Identity of one tab. Never reused inside one [`Tabs`](super::Tabs).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TabId(u64);

impl TabId {
    pub(super) const fn new(value: u64) -> Self {
        Self(value)
    }

    /// The numeric value, for persistence and tests.
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl fmt::Display for TabId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

/// The kind of long-running activity shown by an activity tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ActivityKind {
    /// Playing a game against an engine or on one board.
    PlayEngine,
    /// Solving puzzles from a puzzle database.
    SolvePuzzles,
    /// Practising the moves of an opening repertoire.
    PracticeOpenings,
}

impl ActivityKind {
    /// Stable key stored in the session file.
    pub const fn key(self) -> &'static str {
        match self {
            Self::PlayEngine => "play_engine",
            Self::SolvePuzzles => "solve_puzzles",
            Self::PracticeOpenings => "practice_openings",
        }
    }

    /// Reads a stored key; unknown keys from a newer version yield `None`.
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "play_engine" => Some(Self::PlayEngine),
            "solve_puzzles" => Some(Self::SolvePuzzles),
            "practice_openings" => Some(Self::PracticeOpenings),
            _ => None,
        }
    }
}

/// Language-free tab title. The UI turns these values into text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TabTitle {
    /// The empty start page.
    Start,
    /// A new game without a file.
    NewGame,
    /// A game without a file that names White and Black.
    Players([String; 2]),
    /// An activity tab of one kind.
    Activity(ActivityKind),
    /// A game at an index in a file.
    File {
        /// Path of the file.
        path: PathBuf,
        /// Zero-based game index.
        index: usize,
    },
    /// A game inside a database.
    Database {
        /// Path of the database file.
        path: PathBuf,
        /// Identifier of the game in the database.
        game_id: u64,
        /// White and Black, when the game names both.
        players: Option<[String; 2]>,
    },
}

impl TabTitle {
    /// Derives a language-free title from a game's origin and tags.
    pub(super) fn for_game(origin: &GameOrigin, tags: &[Tag]) -> Self {
        match origin {
            GameOrigin::New => players(tags).map_or(Self::NewGame, Self::Players),
            GameOrigin::File(place) => Self::File {
                path: place.path.clone(),
                index: place.index,
            },
            GameOrigin::Database(place) => Self::Database {
                path: place.path.clone(),
                game_id: place.game_id,
                players: players(tags),
            },
        }
    }
}

fn players(tags: &[Tag]) -> Option<[String; 2]> {
    let name = |side: &str| {
        let tag = tags.iter().find(|tag| tag.name == side)?;
        let name = tag.value.trim();
        (!name.is_empty() && name != "?").then(|| name.to_owned())
    };
    Some([name("White")?, name("Black")?])
}

/// A restored game that is parsed only when its tab is activated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingGame {
    /// Stored PGN text.
    pub pgn: String,
    /// Where the game came from.
    pub origin: GameOrigin,
    /// Board orientation.
    pub orientation: Orientation,
    /// Selected node path.
    pub selected: Vec<usize>,
    /// Whether the stored PGN had unsaved changes.
    pub unsaved: bool,
    /// Whether the restored game should be selected at its last move.
    pub select_end: bool,
    /// File problem found during restore or a file check, if any.
    pub issue: Option<TabIssue>,
}

impl PendingGame {
    /// The title this game keeps once it is parsed.
    pub(crate) fn title(&self) -> TabTitle {
        TabTitle::for_game(&self.origin, &read_tags(&self.pgn))
    }
}

/// What a tab shows. Other flows add their own variants over time.
pub enum TabContent {
    /// The empty start page of a new tab.
    Start,
    /// One editable game.
    Game(Box<EditedGame>),
    /// A restored game waiting to be parsed on activation.
    Pending(PendingGame),
    /// One long-running activity owned by the window.
    Activity(ActivityKind),
}

impl TabContent {
    /// Wraps an edited game in its tab content.
    pub fn game(game: EditedGame) -> Self {
        Self::Game(Box::new(game))
    }

    /// Wraps a lazily restored game.
    pub fn pending(pending: PendingGame) -> Self {
        Self::Pending(pending)
    }

    /// The edited game when this tab shows one.
    pub fn as_game(&self) -> Option<&EditedGame> {
        match self {
            Self::Game(game) => Some(game),
            Self::Start | Self::Pending(_) | Self::Activity(_) => None,
        }
    }

    /// Mutable access to the edited game when this tab shows one.
    pub fn as_game_mut(&mut self) -> Option<&mut EditedGame> {
        match self {
            Self::Game(game) => Some(game),
            Self::Start | Self::Pending(_) | Self::Activity(_) => None,
        }
    }

    /// The pending restored game, if this tab is still lazy.
    pub fn as_pending(&self) -> Option<&PendingGame> {
        match self {
            Self::Pending(pending) => Some(pending),
            Self::Start | Self::Game(_) | Self::Activity(_) => None,
        }
    }

    /// Mutable access to the pending restored game.
    pub fn as_pending_mut(&mut self) -> Option<&mut PendingGame> {
        match self {
            Self::Pending(pending) => Some(pending),
            Self::Start | Self::Game(_) | Self::Activity(_) => None,
        }
    }

    /// The game origin of an editable or pending game, if this is a game tab.
    pub fn origin(&self) -> Option<&GameOrigin> {
        match self {
            Self::Start | Self::Activity(_) => None,
            Self::Game(game) => Some(game.origin()),
            Self::Pending(pending) => Some(&pending.origin),
        }
    }

    /// The stored PGN of a pending restored game.
    pub fn pending_pgn(&self) -> Option<&str> {
        match self {
            Self::Pending(pending) => Some(&pending.pgn),
            Self::Start | Self::Game(_) | Self::Activity(_) => None,
        }
    }

    /// Sets or clears the file issue, returning whether the tab was a game.
    pub(crate) fn set_file_issue(&mut self, value: Option<TabIssue>) -> bool {
        match self {
            Self::Game(game) => {
                game.set_file_issue(value);
                true
            }
            Self::Pending(pending) => {
                pending.issue = value;
                true
            }
            Self::Start | Self::Activity(_) => false,
        }
    }

    /// Whether this tab has unsaved edits that need a decision before closing.
    pub fn is_unsaved(&self) -> bool {
        match self {
            Self::Start | Self::Activity(_) => false,
            Self::Game(game) => game.is_unsaved(),
            Self::Pending(pending) => pending.unsaved,
        }
    }

    /// Whether the tab's file is missing, changed or unreadable.
    pub fn has_file_issue(&self) -> bool {
        match self {
            Self::Start | Self::Activity(_) => false,
            Self::Game(game) => game.file_issue().is_some(),
            Self::Pending(pending) => pending.issue.is_some(),
        }
    }

    /// Whether closing this tab needs a save or discard decision: either it
    /// has unsaved edits or its file is missing, changed or unreadable.
    pub fn needs_decision(&self) -> bool {
        match self {
            Self::Start | Self::Activity(_) => false,
            Self::Game(game) => game.is_unsaved() || game.file_issue().is_some(),
            Self::Pending(pending) => pending.unsaved || pending.issue.is_some(),
        }
    }

    pub(crate) fn file_place(&self) -> Option<&FilePlace> {
        match self.origin()? {
            GameOrigin::File(place) => Some(place),
            _ => None,
        }
    }

    /// Rewrites the tab's file path after a file or folder rename.
    pub(crate) fn rename_path(&mut self, from: &std::path::Path, to: &std::path::Path) -> bool {
        match self {
            Self::Game(game) => game.rename_file_path(from, to),
            Self::Pending(pending) => {
                let changed = rename_origin(&mut pending.origin, from, to);
                let issue_changed = pending
                    .issue
                    .as_mut()
                    .is_some_and(|issue| rename_issue_path(issue, from, to));
                changed || issue_changed
            }
            Self::Start | Self::Activity(_) => false,
        }
    }

    /// Marks this tab as missing when its file was removed.
    pub(crate) fn mark_missing(&mut self, removed: &std::path::Path) -> bool {
        let Some(origin) = self.origin() else {
            return false;
        };
        let GameOrigin::File(place) = origin else {
            return false;
        };
        if !place.path.starts_with(removed) {
            return false;
        }
        let issue = TabIssue::FileMissing {
            path: place.path.clone(),
        };
        self.set_file_issue(Some(issue))
    }

    /// Language-free title derived from what the tab shows.
    pub fn title(&self) -> TabTitle {
        match self {
            Self::Start => TabTitle::Start,
            Self::Game(game) => TabTitle::for_game(game.origin(), game.tree().tags()),
            Self::Pending(pending) => TabTitle::for_game(&pending.origin, &read_tags(&pending.pgn)),
            Self::Activity(kind) => TabTitle::Activity(*kind),
        }
    }

    pub(super) fn apply_saved(&mut self, saved: &SavedUpdate, initiating: bool) {
        match self {
            Self::Start | Self::Activity(_) => {}
            Self::Game(game) if initiating => {
                let _ = game.apply_saved_place(saved.revision, saved.place.clone(), saved.order);
            }
            Self::Game(game) => game.update_file_stamp(&saved.place),
            Self::Pending(pending) => update_stamp(&mut pending.origin, &saved.place),
        }
    }
}

fn update_stamp(origin: &mut GameOrigin, saved: &FilePlace) {
    if let GameOrigin::File(place) = origin
        && place.path == saved.path
    {
        place.stamp = saved.stamp;
    }
}

fn rename_origin(origin: &mut GameOrigin, from: &std::path::Path, to: &std::path::Path) -> bool {
    let GameOrigin::File(place) = origin else {
        return false;
    };
    if let Some(path) = crate::locate_game::remap_path(&place.path, from, to) {
        place.path = path;
        true
    } else {
        false
    }
}

fn rename_issue_path(issue: &mut TabIssue, from: &std::path::Path, to: &std::path::Path) -> bool {
    let old = match issue {
        TabIssue::FileChanged { path }
        | TabIssue::FileMissing { path }
        | TabIssue::FileUnreadable { path } => path.clone(),
    };
    if let Some(new_path) = crate::locate_game::remap_path(&old, from, to) {
        match issue {
            TabIssue::FileChanged { path }
            | TabIssue::FileMissing { path }
            | TabIssue::FileUnreadable { path } => *path = new_path,
        }
        true
    } else {
        false
    }
}

/// One open tab.
pub struct Tab {
    pub(super) id: TabId,
    pub(super) content: TabContent,
}

impl Tab {
    /// Unique identity of this tab.
    pub const fn id(&self) -> TabId {
        self.id
    }

    /// Language-free title derived from the tab's current content.
    pub fn title(&self) -> TabTitle {
        self.content.title()
    }

    /// What this tab shows.
    pub const fn content(&self) -> &TabContent {
        &self.content
    }

    /// Mutable access to what this tab shows.
    pub fn content_mut(&mut self) -> &mut TabContent {
        &mut self.content
    }

    /// Whether closing this tab needs a save or discard decision.
    pub fn needs_decision(&self) -> bool {
        self.content.needs_decision()
    }

    /// Whether this tab is a lazily restored placeholder whose content has
    /// not been parsed yet.
    pub fn is_pending(&self) -> bool {
        matches!(self.content, TabContent::Pending(_))
    }
}
