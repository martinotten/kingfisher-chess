//! Translated names of the current Lichess puzzle themes.

use crate::translate_text::{Language, tr};

pub(super) fn translated_theme(language: Language, theme: &str) -> Option<&'static str> {
    let key = theme.to_ascii_lowercase();
    theme_group_a(language, &key)
        .or_else(|| theme_group_b(language, &key))
        .or_else(|| theme_group_c(language, &key))
        .or_else(|| theme_group_d(language, &key))
}

fn theme_group_a(language: Language, key: &str) -> Option<&'static str> {
    Some(match key {
        "advancedpawn" => tr!(language, "solve.theme.advanced_pawn"),
        "advantage" => tr!(language, "solve.theme.advantage"),
        "anastasiamate" => tr!(language, "solve.theme.anastasia_mate"),
        "arabianmate" => tr!(language, "solve.theme.arabian_mate"),
        "attackingf2f7" => tr!(language, "solve.theme.attacking_f2_f7"),
        "attraction" => tr!(language, "solve.theme.attraction"),
        "backrankmate" => tr!(language, "solve.theme.back_rank_mate"),
        "balestramate" => tr!(language, "solve.theme.balestra_mate"),
        "blindswinemate" => tr!(language, "solve.theme.blind_swine_mate"),
        "bishopendgame" => tr!(language, "solve.theme.bishop_endgame"),
        "bodenmate" => tr!(language, "solve.theme.boden_mate"),
        "castling" => tr!(language, "solve.theme.castling"),
        "capturingdefender" => tr!(language, "solve.theme.capturing_defender"),
        "collinearmove" => tr!(language, "solve.theme.collinear_move"),
        "cornermate" => tr!(language, "solve.theme.corner_mate"),
        "crushing" => tr!(language, "solve.theme.crushing"),
        "discoveredcheck" => tr!(language, "solve.theme.discovered_check"),
        "doublebishopmate" => tr!(language, "solve.theme.double_bishop_mate"),
        _ => return None,
    })
}

fn theme_group_b(language: Language, key: &str) -> Option<&'static str> {
    Some(match key {
        "dovetailmate" => tr!(language, "solve.theme.dovetail_mate"),
        "equality" => tr!(language, "solve.theme.equality"),
        "kingsideattack" => tr!(language, "solve.theme.kingside_attack"),
        "clearance" => tr!(language, "solve.theme.clearance"),
        "defensivemove" => tr!(language, "solve.theme.defensive_move"),
        "deflection" => tr!(language, "solve.theme.deflection"),
        "discoveredattack" => tr!(language, "solve.theme.discovered_attack"),
        "doublecheck" => tr!(language, "solve.theme.double_check"),
        "endgame" => tr!(language, "solve.theme.endgame"),
        "enpassant" => tr!(language, "solve.theme.en_passant"),
        "epaulettemate" => tr!(language, "solve.theme.epaulette_mate"),
        "exposedking" => tr!(language, "solve.theme.exposed_king"),
        "fork" => tr!(language, "solve.theme.fork"),
        "hangingpiece" => tr!(language, "solve.theme.hanging_piece"),
        "hookmate" => tr!(language, "solve.theme.hook_mate"),
        "interference" => tr!(language, "solve.theme.interference"),
        "intermezzo" => tr!(language, "solve.theme.intermezzo"),
        "killboxmate" => tr!(language, "solve.theme.kill_box_mate"),
        _ => return None,
    })
}

fn theme_group_c(language: Language, key: &str) -> Option<&'static str> {
    Some(match key {
        "pillsburysmate" => tr!(language, "solve.theme.pillsburys_mate"),
        "morphysmate" => tr!(language, "solve.theme.morphys_mate"),
        "swallowstailmate" => tr!(language, "solve.theme.swallowstail_mate"),
        "trianglemate" => tr!(language, "solve.theme.triangle_mate"),
        "vukovicmate" => tr!(language, "solve.theme.vukovic_mate"),
        "knightendgame" => tr!(language, "solve.theme.knight_endgame"),
        "long" => tr!(language, "solve.theme.long"),
        "master" => tr!(language, "solve.theme.master"),
        "mastervsmaster" => tr!(language, "solve.theme.master_vs_master"),
        "mate" => tr!(language, "solve.theme.mate"),
        "matein1" => tr!(language, "solve.theme.mate_in_1"),
        "matein2" => tr!(language, "solve.theme.mate_in_2"),
        "matein3" => tr!(language, "solve.theme.mate_in_3"),
        "matein4" => tr!(language, "solve.theme.mate_in_4"),
        "matein5" => tr!(language, "solve.theme.mate_in_5"),
        "middlegame" => tr!(language, "solve.theme.middlegame"),
        "onemove" => tr!(language, "solve.theme.one_move"),
        "opening" => tr!(language, "solve.theme.opening"),
        _ => return None,
    })
}

fn theme_group_d(language: Language, key: &str) -> Option<&'static str> {
    Some(match key {
        "operamate" => tr!(language, "solve.theme.opera_mate"),
        "pawnendgame" => tr!(language, "solve.theme.pawn_endgame"),
        "pin" => tr!(language, "solve.theme.pin"),
        "promotion" => tr!(language, "solve.theme.promotion"),
        "queenendgame" => tr!(language, "solve.theme.queen_endgame"),
        "queenrookendgame" => tr!(language, "solve.theme.queen_rook_endgame"),
        "queensideattack" => tr!(language, "solve.theme.queenside_attack"),
        "quietmove" => tr!(language, "solve.theme.quiet_move"),
        "rookendgame" => tr!(language, "solve.theme.rook_endgame"),
        "sacrifice" => tr!(language, "solve.theme.sacrifice"),
        "short" => tr!(language, "solve.theme.short"),
        "skewer" => tr!(language, "solve.theme.skewer"),
        "smotheredmate" => tr!(language, "solve.theme.smothered_mate"),
        "supergm" => tr!(language, "solve.theme.super_gm"),
        "trappedpiece" => tr!(language, "solve.theme.trapped_piece"),
        "underpromotion" => tr!(language, "solve.theme.under_promotion"),
        "verylong" => tr!(language, "solve.theme.very_long"),
        "xrayattack" => tr!(language, "solve.theme.x_ray_attack"),
        "zugzwang" => tr!(language, "solve.theme.zugzwang"),
        "mix" => tr!(language, "solve.theme.mix"),
        "playergames" => tr!(language, "solve.theme.player_games"),
        _ => return None,
    })
}
