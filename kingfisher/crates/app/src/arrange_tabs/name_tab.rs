//! What tabs are called, and copies of tabs.

use std::path::PathBuf;

use kingfisher_domain::game_tree::Tag;

use super::{ActivityKind, Tab, TabContent, TabId, Tabs};
use crate::edit_game::{EditedGame, GameOrigin};

/// Language-free tab title. The UI turns these values into text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TabTitle {
    /// The name the user gave the tab.
    Named(String),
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

impl Tab {
    /// The name the user gave this tab.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }
}

impl TabContent {
    /// Whether [`Tabs::duplicate`] can copy this content.
    pub const fn can_copy(&self) -> bool {
        !matches!(self, Self::Activity(_))
    }

    /// A game like this one without a file, so both can be changed and saved
    /// on their own. A running activity has no copy.
    fn copy(&self) -> Option<Self> {
        match self {
            Self::Start => Some(Self::Start),
            Self::Game(game) => {
                let mut copy = EditedGame::from_tree(game.tree().clone());
                copy.set_orientation(game.orientation());
                copy.go_to_path(&game.selected_path());
                Some(Self::game(copy))
            }
            Self::Pending(pending) => {
                let mut copy = pending.clone();
                copy.origin = GameOrigin::New;
                copy.unsaved = false;
                copy.issue = None;
                Some(Self::Pending(copy))
            }
            Self::Activity(_) => None,
        }
    }
}

impl Tabs {
    /// Names a tab. An empty name brings back the title of its content.
    ///
    /// Returns whether the tab is called differently now.
    pub fn rename(&mut self, id: TabId, name: &str) -> bool {
        let Some(tab) = self.tab_mut(id) else {
            return false;
        };
        let name = Some(name.trim())
            .filter(|name| !name.is_empty())
            .map(ToOwned::to_owned);
        let changed = tab.name != name;
        tab.name = name;
        changed
    }

    /// Opens a copy of a tab beside it and activates the copy.
    pub fn duplicate(&mut self, id: TabId) -> Option<TabId> {
        let copy = self.tab(id)?.content.copy()?;
        self.open_beside(id, copy, true).ok()
    }
}
