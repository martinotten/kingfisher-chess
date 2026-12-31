//! Player names, ratings and captured material around the board.

use gpui::{App, Div, Role, SharedString, Stateful, div, img, prelude::*, px};
use kingfisher_domain::count_material::{
    MaterialBalance, MaterialDisplay, MaterialPoints, MaterialView, count_material,
    select_material_display,
};
use kingfisher_domain::game_tree::GameTree;
use shakmaty::{Chess, Color, Piece, Role as ChessRole};

use super::{EditGameView, GameSnapshot};
use crate::apply_theme::Theme;
use crate::draw_board::{BoardDisplay, PieceSet, piece_image};
use crate::translate_text::{Language, tr, tr_args};

struct PlayerStyle {
    theme: Theme,
    language: Language,
    pieces: PieceSet,
}

fn tag_value(tree: &GameTree, name: &str) -> Option<String> {
    tree.tags()
        .iter()
        .find(|tag| tag.name.eq_ignore_ascii_case(name))
        .map(|tag| tag.value.clone())
        .filter(|value| !value.is_empty())
}

fn player_name(tree: &GameTree, color: Color, language: Language) -> String {
    let tag = match color {
        Color::White => "White",
        Color::Black => "Black",
    };
    tag_value(tree, tag).unwrap_or_else(|| match color {
        Color::White => tr!(language, "edit.player.white").to_owned(),
        Color::Black => tr!(language, "edit.player.black").to_owned(),
    })
}

fn player_rating(tree: &GameTree, color: Color) -> Option<String> {
    let tag = match color {
        Color::White => "WhiteElo",
        Color::Black => "BlackElo",
    };
    tag_value(tree, tag).map(|value| format!("({value})"))
}

fn material_pieces(display: &MaterialDisplay) -> Vec<ChessRole> {
    let mut roles = Vec::new();
    let counts = [
        (ChessRole::Pawn, display.pawns),
        (ChessRole::Knight, display.knights),
        (ChessRole::Bishop, display.bishops),
        (ChessRole::Rook, display.rooks),
        (ChessRole::Queen, display.queens),
    ];
    for (role, count) in counts {
        roles.extend(std::iter::repeat_n(role, count as usize));
    }
    roles
}

fn advantage_text(points: MaterialPoints) -> i32 {
    points.0.abs()
}

fn captured_div(
    balance: &MaterialBalance,
    player: Color,
    style: &PlayerStyle,
) -> Option<Stateful<Div>> {
    let theme = style.theme;
    let display = select_material_display(balance, player, MaterialView::Captured);
    let roles = material_pieces(&display);
    if roles.is_empty() && display.label.is_none() {
        return None;
    }
    let opponent = match player {
        Color::White => Color::Black,
        Color::Black => Color::White,
    };
    let mut pieces = div()
        .flex()
        .items_center()
        .gap(px(1.0))
        .h(px(18.0))
        .px(px(2.0))
        .rounded(px(theme.radius.xs))
        .bg(theme.palette.board_light);
    for role in roles {
        pieces = pieces.child(
            {
                let piece = Piece {
                    color: opponent,
                    role,
                };
                img(gpui::ImageSource::Image(piece_image(style.pieces, piece)))
            }
            .size(px(15.0)),
        );
    }
    let debug_id = format!("edit-material-captured-{}", color_name(player));
    let mut row = div()
        .id("edit-material-captured")
        .debug_selector(move || debug_id)
        .flex()
        .items_center()
        .gap(px(theme.spacing.xs))
        .flex_none()
        .role(Role::Group)
        .aria_label(tr!(style.language, "edit.material.captured"))
        .child(pieces);
    if let Some(points) = display.label {
        row = row.child(
            div()
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.muted_text)
                .child(format!("+{}", advantage_text(points))),
        );
    }
    Some(row)
}

fn player_label(language: Language, name: &str, rating: Option<&str>) -> String {
    if let Some(rating) = rating {
        tr_args!(
            language,
            "edit.player.label_rated",
            "name" => name,
            "rating" => rating
        )
    } else {
        tr_args!(language, "edit.player.label", "name" => name)
    }
}

fn player_row(
    tree: &GameTree,
    position: &Chess,
    color: Color,
    style: &PlayerStyle,
) -> Stateful<Div> {
    let theme = style.theme;
    let name = player_name(tree, color, style.language);
    let rating = player_rating(tree, color);
    let label = player_label(style.language, &name, rating.as_deref());
    let balance = count_material(position);
    let identity = div()
        .flex()
        .items_center()
        .gap(px(theme.spacing.xs))
        .min_w_0()
        .flex_1()
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(theme.text.md))
                .text_color(theme.palette.text)
                .child(name),
        )
        .children(rating.map(|rating| {
            div()
                .flex_none()
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.muted_text)
                .child(rating)
        }));
    let debug_id = format!("edit-player-{}", color_name(color));
    div()
        .id(SharedString::from(debug_id.clone()))
        .debug_selector(move || debug_id)
        .role(Role::Group)
        .aria_label(label)
        .flex()
        .items_center()
        .justify_between()
        .gap(px(theme.spacing.sm))
        .h(px(36.0))
        .w_full()
        .min_w_0()
        .child(identity)
        .children(captured_div(&balance, color, style))
}

fn color_name(color: Color) -> &'static str {
    match color {
        Color::White => "white",
        Color::Black => "black",
    }
}

impl EditGameView {
    pub(super) fn render_player_row(
        &self,
        snapshot: &GameSnapshot,
        color: Color,
        cx: &App,
    ) -> Stateful<Div> {
        let style = PlayerStyle {
            theme: Theme::current(cx),
            language: Language::current(cx),
            pieces: BoardDisplay::current(cx).pieces,
        };
        player_row(&snapshot.tree, snapshot.position(), color, &style)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn material_roles_and_advantage_are_exact() {
        let display = MaterialDisplay {
            pawns: 2,
            knights: 1,
            bishops: 0,
            rooks: 0,
            queens: 1,
            label: Some(MaterialPoints(14)),
        };
        assert_eq!(
            material_pieces(&display),
            vec![
                ChessRole::Pawn,
                ChessRole::Pawn,
                ChessRole::Knight,
                ChessRole::Queen
            ]
        );
        assert_eq!(advantage_text(MaterialPoints(14)), 14);
        assert_eq!(advantage_text(MaterialPoints(1)), 1);
        assert_eq!(advantage_text(MaterialPoints(0)), 0);
    }
}
