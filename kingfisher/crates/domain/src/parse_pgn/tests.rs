use super::*;

#[test]
fn parses_a_simple_game() {
    let game = parse_game("1. e4 e5 *");
    assert_eq!(game.notes, vec![]);
    assert_eq!(game.tree.main_line().count(), 3);
}
