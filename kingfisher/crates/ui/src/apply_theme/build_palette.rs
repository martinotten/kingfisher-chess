//! Semantic colour tokens for the light and dark themes.

use gpui::{Rgba, rgb};

use super::{Accent, BoardColours, ResolvedTheme};

/// Semantic colours. Views must use one of these instead of literal colours.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    /// Window background.
    pub background: Rgba,
    /// Card and sidebar background.
    pub panel: Rgba,
    /// Hover background on a panel.
    pub panel_hover: Rgba,
    /// Primary text.
    pub text: Rgba,
    /// Secondary text.
    pub muted_text: Rgba,
    /// Dividers and control borders.
    pub border: Rgba,
    /// Solid accent fill for primary actions.
    pub accent: Rgba,
    /// Hovered solid accent fill.
    pub accent_hover: Rgba,
    /// Text drawn on the solid accent fill.
    pub accent_text: Rgba,
    /// Accent-coloured text and icons on background or panel.
    pub accent_foreground: Rgba,
    /// Danger text, icon and solid fill.
    pub danger: Rgba,
    /// Text drawn on the solid danger fill.
    pub danger_text: Rgba,
    /// Hovered solid danger fill.
    pub danger_hover: Rgba,
    /// Background of an error notice.
    pub danger_surface: Rgba,
    /// Success text, icon and solid fill.
    pub success: Rgba,
    /// Text drawn on the solid success fill.
    pub success_text: Rgba,
    /// Background of a success notice.
    pub success_surface: Rgba,
    /// Selected text background.
    pub selection: Rgba,
    /// Text drawn on the selected background.
    pub selection_text: Rgba,
    /// The move the board shows, and nothing else: the one orange thing in the window.
    pub current: Rgba,
    /// Text drawn on the current move.
    pub current_text: Rgba,
    /// Keyboard focus ring.
    pub focus_ring: Rgba,
    /// Light board square.
    pub board_light: Rgba,
    /// Dark board square.
    pub board_dark: Rgba,
    /// Board coordinates on a light square.
    pub board_coordinate_on_light: Rgba,
    /// Board coordinates on a dark square.
    pub board_coordinate_on_dark: Rgba,
    /// Last-move highlight overlay.
    pub board_last_move: Rgba,
    /// Selected-square highlight overlay.
    pub board_selected: Rgba,
    /// King-in-check highlight overlay.
    pub board_check: Rgba,
    /// Legal destination dot overlay.
    pub board_destination: Rgba,
    /// Green circle or arrow.
    pub shape_green: Rgba,
    /// Red circle or arrow.
    pub shape_red: Rgba,
    /// Yellow circle or arrow.
    pub shape_yellow: Rgba,
    /// Blue circle or arrow.
    pub shape_blue: Rgba,
    /// Engine arrow colour.
    pub shape_engine: Rgba,
    /// White-win segment fill in result share bars.
    pub result_white: Rgba,
    /// Drawn-game segment fill in result share bars.
    pub result_draw: Rgba,
    /// Black-win segment fill in result share bars.
    pub result_black: Rgba,
    /// Text drawn on light result segments.
    pub result_light_text: Rgba,
    /// Text drawn on dark result segments.
    pub result_dark_text: Rgba,
    /// Border around result share bars.
    pub result_border: Rgba,
}

fn accent_colours(resolved: ResolvedTheme, accent: Accent) -> (u32, u32, Rgba) {
    let (base, hover, foreground) = match (resolved, accent) {
        (ResolvedTheme::Dark, Accent::Blue) => (0x0B6FA8, 0x095D8E, 0x7CCBF0),
        (ResolvedTheme::Dark, Accent::Teal) => (0x0A7566, 0x086156, 0x63E6BE),
        (ResolvedTheme::Dark, Accent::Violet) => (0x6240D8, 0x5434C0, 0xB197FC),
        (ResolvedTheme::Light, Accent::Blue) => (0x006BA6, 0x00578A, 0x005A8C),
        (ResolvedTheme::Light, Accent::Teal) => (0x0B7466, 0x095F54, 0x0A6459),
        (ResolvedTheme::Light, Accent::Violet) => (0x5F3DC4, 0x4F31A8, 0x5F3DC4),
    };
    (base, hover, rgb(foreground))
}

fn dark_palette(accent: Accent, board: BoardColours) -> Palette {
    let (board_light, board_dark) = board.colors();
    let (base, hover, foreground) = accent_colours(ResolvedTheme::Dark, accent);
    Palette {
        background: rgb(0x0D181E),
        panel: rgb(0x152229),
        panel_hover: rgb(0x20313A),
        text: rgb(0xEAF2F5),
        muted_text: rgb(0x9FB3BD),
        border: rgb(0x2F444F),
        accent: rgb(base),
        accent_hover: rgb(hover),
        accent_text: rgb(0xFFFFFF),
        accent_foreground: foreground,
        danger: rgb(0xFF8787),
        danger_text: rgb(0x1C0D0D),
        danger_hover: rgb(0xFFA3A3),
        danger_surface: rgb(0x3A1D20),
        success: rgb(0x69DB7C),
        success_text: rgb(0x0B1F0F),
        success_surface: rgb(0x17342A),
        selection: rgb(0x1B435A),
        selection_text: rgb(0xF2F8FA),
        current: rgb(0xF08A3C),
        current_text: rgb(0x24130A),
        focus_ring: rgb(0x7CCBF0),
        board_light: rgb(board_light),
        board_dark: rgb(board_dark),
        board_coordinate_on_light: rgb(0x1A1D21),
        board_coordinate_on_dark: rgb(0x1F1408),
        board_last_move: rgb(0xF7E36B).opacity(0.55),
        board_selected: rgb(0x4DABF7).opacity(0.55),
        board_check: rgb(0xE03131).opacity(0.65),
        board_destination: rgb(0x4DABF7).opacity(0.45),
        shape_green: rgb(0x2F9E44),
        shape_red: rgb(0xE13F34),
        shape_yellow: rgb(0xF5C62A),
        shape_blue: rgb(0x4DABF7),
        shape_engine: rgb(0x22B8CF),
        result_white: rgb(0xF1F3F5),
        result_draw: rgb(0xADB5BD),
        result_black: rgb(0x343A40),
        result_light_text: rgb(0x141517),
        result_dark_text: rgb(0xF1F3F5),
        result_border: rgb(0x868E96),
    }
}

fn light_palette(accent: Accent, board: BoardColours) -> Palette {
    let (board_light, board_dark) = board.colors();
    let (base, hover, foreground) = accent_colours(ResolvedTheme::Light, accent);
    Palette {
        background: rgb(0xF1F6F8),
        panel: rgb(0xFFFFFF),
        panel_hover: rgb(0xE3EDF1),
        text: rgb(0x10222B),
        muted_text: rgb(0x4A5E68),
        border: rgb(0xCBD9DF),
        accent: rgb(base),
        accent_hover: rgb(hover),
        accent_text: rgb(0xFFFFFF),
        accent_foreground: foreground,
        danger: rgb(0xC92A2A),
        danger_text: rgb(0xFFFFFF),
        danger_hover: rgb(0xB02525),
        danger_surface: rgb(0xFDE8E8),
        success: rgb(0x237032),
        success_text: rgb(0xFFFFFF),
        success_surface: rgb(0xE6F4EA),
        selection: rgb(0xD3E8F4),
        selection_text: rgb(0x0B2A3A),
        current: rgb(0xF08A3C),
        current_text: rgb(0x24130A),
        focus_ring: rgb(0x006BA6),
        board_light: rgb(board_light),
        board_dark: rgb(board_dark),
        board_coordinate_on_light: rgb(0x1A1D21),
        board_coordinate_on_dark: rgb(0x1F1408),
        board_last_move: rgb(0xF7E36B).opacity(0.55),
        board_selected: rgb(0x4DABF7).opacity(0.55),
        board_check: rgb(0xE03131).opacity(0.65),
        board_destination: rgb(0x4DABF7).opacity(0.45),
        shape_green: rgb(0x2F9E44),
        shape_red: rgb(0xE13F34),
        shape_yellow: rgb(0xF5C62A),
        shape_blue: rgb(0x4DABF7),
        shape_engine: rgb(0x22B8CF),
        result_white: rgb(0xF8F9FA),
        result_draw: rgb(0xADB5BD),
        result_black: rgb(0x212529),
        result_light_text: rgb(0x1A1D21),
        result_dark_text: rgb(0xF8F9FA),
        result_border: rgb(0x495057),
    }
}

/// Returns the palette for an appearance, accent and board colour scheme.
pub fn palette_with_board(resolved: ResolvedTheme, accent: Accent, board: BoardColours) -> Palette {
    match resolved {
        ResolvedTheme::Light => light_palette(accent, board),
        ResolvedTheme::Dark => dark_palette(accent, board),
    }
}
