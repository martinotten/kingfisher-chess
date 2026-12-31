//! Line icons, drawn in the text colour of the place that shows them.

use std::borrow::Cow;

use gpui::{AssetSource, SharedString, Svg, prelude::*, px, svg};

/// A symbol for a part of the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Icon {
    Board,
    Play,
    Puzzles,
    Openings,
    Files,
    Databases,
    Accounts,
    Engines,
    Settings,
}

impl Icon {
    const ALL: [Self; 9] = [
        Self::Board,
        Self::Play,
        Self::Puzzles,
        Self::Openings,
        Self::Files,
        Self::Databases,
        Self::Accounts,
        Self::Engines,
        Self::Settings,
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
