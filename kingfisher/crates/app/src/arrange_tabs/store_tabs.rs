//! Tab identity, content, pending restored games and language-free titles.

use std::fmt;
use std::path::PathBuf;

use crate::edit_game::{EditedGame, GameOrigin, Orientation};
use kingfisher_domain::edit_tree::Revision;

use crate::locate_game::FilePlace;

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

/// A file problem found when restoring a tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TabIssue {
    /// The file exists but has different content than when the tab was saved.
    FileChanged {
        /// Path of the game file.
        path: PathBuf,
    },
    /// The game file no longer exists.
    FileMissing {
        /// Path of the vanished game file.
        path: PathBuf,
    },
    /// The game file could not be inspected.
    FileUnreadable {
        /// Path that could not be read.
        path: PathBuf,
    },
}

/// Language-free tab title. The UI turns these values into text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TabTitle {
    /// The empty start page.
    Start,
    /// A new game without a file.
    NewGame,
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
    },
}

impl TabTitle {
    /// Derives a language-free title from a game origin.
    pub fn for_origin(origin: &GameOrigin) -> Self {
        match origin {
            GameOrigin::New => Self::NewGame,
            GameOrigin::File(place) => Self::File {
                path: place.path.clone(),
                index: place.index,
            },
            GameOrigin::Database(place) => Self::Database {
                path: place.path.clone(),
                game_id: place.game_id,
            },
        }
    }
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
    /// File problem found during restore, if any.
    pub issue: Option<TabIssue>,
    /// Whether the file metadata changed and still needs a content hash.
    pub needs_hash: bool,
}

/// What a tab shows. Other flows add their own variants over time.
pub enum TabContent {
    /// The empty start page of a new tab.
    Start,
    /// One editable game.
    Game(Box<EditedGame>),
    /// A restored game waiting to be parsed on activation.
    Pending(PendingGame),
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
            Self::Start | Self::Pending(_) => None,
        }
    }

    /// Mutable access to the edited game when this tab shows one.
    pub fn as_game_mut(&mut self) -> Option<&mut EditedGame> {
        match self {
            Self::Game(game) => Some(game),
            Self::Start | Self::Pending(_) => None,
        }
    }

    /// The pending restored game, if this tab is still lazy.
    pub fn as_pending(&self) -> Option<&PendingGame> {
        match self {
            Self::Pending(pending) => Some(pending),
            Self::Start | Self::Game(_) => None,
        }
    }

    /// Mutable access to the pending restored game.
    pub fn as_pending_mut(&mut self) -> Option<&mut PendingGame> {
        match self {
            Self::Pending(pending) => Some(pending),
            Self::Start | Self::Game(_) => None,
        }
    }

    /// Whether this tab has unsaved edits that need a decision before closing.
    pub fn is_unsaved(&self) -> bool {
        match self {
            Self::Start => false,
            Self::Game(game) => game.is_unsaved(),
            Self::Pending(pending) => pending.unsaved,
        }
    }

    pub(super) fn file_place(&self) -> Option<&FilePlace> {
        let origin = match self {
            Self::Start => return None,
            Self::Game(game) => game.origin(),
            Self::Pending(pending) => &pending.origin,
        };
        match origin {
            GameOrigin::File(place) => Some(place),
            _ => None,
        }
    }

    /// Language-free title derived from what the tab shows.
    pub fn title(&self) -> TabTitle {
        match self {
            Self::Start => TabTitle::Start,
            Self::Game(game) => TabTitle::for_origin(game.origin()),
            Self::Pending(pending) => TabTitle::for_origin(&pending.origin),
        }
    }

    pub(super) fn apply_saved(&mut self, revision: Revision, place: &FilePlace, initiating: bool) {
        match self {
            Self::Start => {}
            Self::Game(game) if initiating => {
                let current = game.revision();
                let stale = game
                    .saved_revision()
                    .is_some_and(|saved_at| revision < saved_at && current != revision);
                if !stale {
                    game.set_origin(GameOrigin::File(place.clone()));
                    game.mark_saved(revision);
                }
            }
            Self::Game(game) => update_stamp(game.origin_mut(), place),
            Self::Pending(pending) => update_stamp(&mut pending.origin, place),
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

    /// Whether this tab is a lazily restored placeholder whose content has
    /// not been parsed yet.
    pub fn is_pending(&self) -> bool {
        matches!(self.content, TabContent::Pending(_))
    }
}
