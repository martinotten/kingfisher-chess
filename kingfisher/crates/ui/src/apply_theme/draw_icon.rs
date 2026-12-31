//! Line icons, drawn in the text colour of the place that shows them.

use std::borrow::Cow;

use gpui::{AssetSource, SharedString, Svg, prelude::*, px, svg};

/// A symbol for a part of the app or for an action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    /// The board page.
    Board,
    /// Playing a game.
    Play,
    /// Solving puzzles.
    Puzzles,
    /// Practising openings.
    Openings,
    /// Files and folders.
    Files,
    /// Game databases.
    Databases,
    /// Online accounts.
    Accounts,
    /// Chess engines.
    Engines,
    /// The settings.
    Settings,
    /// Close or remove.
    Close,
    /// To the first move.
    First,
    /// One move back.
    Previous,
    /// One move on.
    Next,
    /// To the last move.
    Last,
    /// Take the last change back.
    Undo,
    /// Make the change again.
    Redo,
    /// Turn the board.
    Flip,
    /// Write about a move.
    Comment,
    /// Delete for good.
    Delete,
    /// Change something.
    Edit,
    /// Lower a number.
    Less,
    /// Raise a number.
    More,
}

impl Icon {
    const ALL: [Self; 22] = [
        Self::Board,
        Self::Play,
        Self::Puzzles,
        Self::Openings,
        Self::Files,
        Self::Databases,
        Self::Accounts,
        Self::Engines,
        Self::Settings,
        Self::Close,
        Self::First,
        Self::Previous,
        Self::Next,
        Self::Last,
        Self::Undo,
        Self::Redo,
        Self::Flip,
        Self::Comment,
        Self::Delete,
        Self::Edit,
        Self::Less,
        Self::More,
    ];

    fn path(self) -> &'static str {
        match self {
            Self::Board => "icons/board.svg",
            Self::Play => "icons/play.svg",
            Self::Puzzles => "icons/puzzles.svg",
            Self::Openings => "icons/openings.svg",
            Self::Files => "icons/files.svg",
            Self::Databases => "icons/databases.svg",
            Self::Accounts => "icons/accounts.svg",
            Self::Engines => "icons/engines.svg",
            Self::Settings => "icons/settings.svg",
            Self::Close => "icons/close.svg",
            Self::First => "icons/first.svg",
            Self::Previous => "icons/previous.svg",
            Self::Next => "icons/next.svg",
            Self::Last => "icons/last.svg",
            Self::Undo => "icons/undo.svg",
            Self::Redo => "icons/redo.svg",
            Self::Flip => "icons/flip.svg",
            Self::Comment => "icons/comment.svg",
            Self::Delete => "icons/delete.svg",
            Self::Edit => "icons/edit.svg",
            Self::Less => "icons/less.svg",
            Self::More => "icons/more.svg",
        }
    }

    fn bytes(self) -> &'static [u8] {
        match self {
            Self::Board => include_bytes!("../../assets/icons/board.svg"),
            Self::Play => include_bytes!("../../assets/icons/play.svg"),
            Self::Puzzles => include_bytes!("../../assets/icons/puzzles.svg"),
            Self::Openings => include_bytes!("../../assets/icons/openings.svg"),
            Self::Files => include_bytes!("../../assets/icons/files.svg"),
            Self::Databases => include_bytes!("../../assets/icons/databases.svg"),
            Self::Accounts => include_bytes!("../../assets/icons/accounts.svg"),
            Self::Engines => include_bytes!("../../assets/icons/engines.svg"),
            Self::Settings => include_bytes!("../../assets/icons/settings.svg"),
            Self::Close => include_bytes!("../../assets/icons/close.svg"),
            Self::First => include_bytes!("../../assets/icons/first.svg"),
            Self::Previous => include_bytes!("../../assets/icons/previous.svg"),
            Self::Next => include_bytes!("../../assets/icons/next.svg"),
            Self::Last => include_bytes!("../../assets/icons/last.svg"),
            Self::Undo => include_bytes!("../../assets/icons/undo.svg"),
            Self::Redo => include_bytes!("../../assets/icons/redo.svg"),
            Self::Flip => include_bytes!("../../assets/icons/flip.svg"),
            Self::Comment => include_bytes!("../../assets/icons/comment.svg"),
            Self::Delete => include_bytes!("../../assets/icons/delete.svg"),
            Self::Edit => include_bytes!("../../assets/icons/edit.svg"),
            Self::Less => include_bytes!("../../assets/icons/less.svg"),
            Self::More => include_bytes!("../../assets/icons/more.svg"),
        }
    }

    /// The icon as an element of the given width and height.
    pub(crate) fn draw(self, size: f32) -> Svg {
        svg().path(self.path()).size(px(size)).flex_none()
    }
}

/// Hands the built-in icons to GPUI. The application must be started with it.
pub struct IconAssets;

impl AssetSource for IconAssets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        let icon = Icon::ALL.into_iter().find(|icon| icon.path() == path);
        Ok(icon.map(|icon| Cow::Borrowed(icon.bytes())))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        let paths = Icon::ALL.into_iter().map(Icon::path);
        Ok(paths
            .filter(|known| known.starts_with(path))
            .map(SharedString::from)
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_built_in_and_a_different_picture() {
        let paths = IconAssets.list("icons/").unwrap();
        assert_eq!(paths.len(), Icon::ALL.len());
        let mut pictures: Vec<_> = paths
            .iter()
            .map(|path| IconAssets.load(path).unwrap().expect("built in"))
            .collect();
        for picture in &pictures {
            assert!(picture.starts_with(b"<svg "));
        }
        pictures.sort();
        pictures.dedup();
        assert_eq!(pictures.len(), Icon::ALL.len());
    }

    #[test]
    fn an_unknown_picture_is_not_there() {
        assert_eq!(IconAssets.load("icons/queen.svg").unwrap(), None);
        assert!(IconAssets.list("pieces/").unwrap().is_empty());
    }
}
