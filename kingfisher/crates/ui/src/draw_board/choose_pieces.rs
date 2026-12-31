//! The piece sets a person can choose from. Each has its licence in `assets/NOTICE-<set>`.

use serde::{Deserialize, Serialize};

/// How the pieces look.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PieceSet {
    /// By Colin Burnett, the usual pieces of many sites.
    #[default]
    Cburnett,
    /// By Armando Hernandez Marroquin.
    Merida,
    /// By Alexis Luengas.
    Chessnut,
    /// By Maurizio Monge.
    Fantasy,
    /// By Maurizio Monge.
    Spatial,
    /// By Philatype.
    Kosal,
    /// By the authors of lila.
    Governor,
    /// Letters instead of figures, by usolando.
    Letter,
}

impl PieceSet {
    /// All sets in the order of the settings page.
    pub const ALL: [Self; 8] = [
        Self::Cburnett,
        Self::Merida,
        Self::Chessnut,
        Self::Fantasy,
        Self::Spatial,
        Self::Kosal,
        Self::Governor,
        Self::Letter,
    ];

    /// Stable identifier, part of the element ids.
    pub fn id(self) -> &'static str {
        match self {
            Self::Cburnett => "cburnett",
            Self::Merida => "merida",
            Self::Chessnut => "chessnut",
            Self::Fantasy => "fantasy",
            Self::Spatial => "spatial",
            Self::Kosal => "kosal",
            Self::Governor => "governor",
            Self::Letter => "letter",
        }
    }

    /// The name its author gave it, the same in every language.
    pub fn name(self) -> &'static str {
        match self {
            Self::Cburnett => "Cburnett",
            Self::Merida => "Merida",
            Self::Chessnut => "Chessnut",
            Self::Fantasy => "Fantasy",
            Self::Spatial => "Spatial",
            Self::Kosal => "Kosal",
            Self::Governor => "Governor",
            Self::Letter => "Letter",
        }
    }
}
