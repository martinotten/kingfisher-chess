//! Players and tournaments to choose from.

use super::*;

#[test]
fn lists_players_and_tournaments_with_text_and_cursor_paging() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("lists.duckdb");
    create_games(
        &db,
        &[
            "[White \"Carlsen, Magnus\"]\n[Black \"Müller\"]\n[WhiteElo \"2850\"]\n[BlackElo \"2600\"]\n[Event \"Tata Steel\"]\n\n1. e4 *",
            "[White \"Müller\"]\n[Black \"Carlsen, Magnus\"]\n[WhiteElo \"2680\"]\n[BlackElo \"2860\"]\n[Event \"Tata Steel\"]\n\n1. d4 *",
            "[White \"O'Brien\"]\n[Black \"100%_Player\"]\n[WhiteElo \"2200\"]\n[Event \"Open %_\"]\n\n1. c4 *",
        ],
        false,
    );
    let search = super::super::search_database::open_search(&db).unwrap();
    let mut request = ListPlayersRequest::new(db.clone());
    request.sort = PlayerSort::Rating;
    let page =
        super::super::list_players::run_players_with_search(&search, &request, &Cancel::new())
            .unwrap();
    assert_eq!(page.total, 4);
    assert_eq!(page.rows[0].name, "Carlsen, Magnus");
    assert_eq!(page.rows[0].highest_rating, Some(2860));
    assert_eq!(page.rows[0].games, 2);
    request.text = Some("magnus carlsen".into());
    let page =
        super::super::list_players::run_players_with_search(&search, &request, &Cancel::new())
            .unwrap();
    assert_eq!(page.total, 1);
    request.text = Some("muller".into());
    let page =
        super::super::list_players::run_players_with_search(&search, &request, &Cancel::new())
            .unwrap();
    assert_eq!(page.total, 1);
    assert_eq!(page.rows[0].name, "Müller");
    request.text = Some("o'brien".into());
    let page =
        super::super::list_players::run_players_with_search(&search, &request, &Cancel::new())
            .unwrap();
    assert_eq!(page.total, 1);
    request.text = Some("%_".into());
    let page =
        super::super::list_players::run_players_with_search(&search, &request, &Cancel::new())
            .unwrap();
    assert_eq!(page.total, 1);

    let mut request = ListTournamentsRequest::new(db.clone());
    request.sort = TournamentSort::Name;
    request.direction = SortDirection::Ascending;
    request.limit = 1;
    let first = super::super::list_tournaments::run_tournaments_with_search(
        &search,
        &request,
        &Cancel::new(),
    )
    .unwrap();
    assert_eq!(first.total, 2);
    assert_eq!(first.rows[0].name, "Open %_");
    request.after = first.next;
    let second = super::super::list_tournaments::run_tournaments_with_search(
        &search,
        &request,
        &Cancel::new(),
    )
    .unwrap();
    assert_eq!(second.rows.len(), 1);
    assert_eq!(second.rows[0].name, "Tata Steel");
    request.text = Some("tata".into());
    request.after = None;
    let filtered = super::super::list_tournaments::run_tournaments_with_search(
        &search,
        &request,
        &Cancel::new(),
    )
    .unwrap();
    assert_eq!(filtered.total, 1);
    assert_eq!(filtered.rows[0].games, 2);
    for (sort, direction) in [
        (PlayerSort::Name, SortDirection::Ascending),
        (PlayerSort::Rating, SortDirection::Ascending),
        (PlayerSort::Games, SortDirection::Descending),
    ] {
        let mut paged = ListPlayersRequest::new(db.clone());
        paged.sort = sort;
        paged.direction = direction;
        paged.limit = 1;
        let mut seen = Vec::new();
        loop {
            let page = super::super::list_players::run_players_with_search(
                &search,
                &paged,
                &Cancel::new(),
            )
            .unwrap();
            assert_eq!(page.total, 4);
            if page.rows.is_empty() {
                break;
            }
            seen.extend(page.rows.iter().map(|row| row.name.clone()));
            if page.rows.len() < paged.limit {
                break;
            }
            paged.after = page.next;
        }
        assert_eq!(seen.len(), 4);
    }
    for direction in [SortDirection::Ascending, SortDirection::Descending] {
        let mut paged = ListTournamentsRequest::new(db.clone());
        paged.sort = TournamentSort::Games;
        paged.direction = direction;
        paged.limit = 1;
        let first = super::super::list_tournaments::run_tournaments_with_search(
            &search,
            &paged,
            &Cancel::new(),
        )
        .unwrap();
        paged.after = first.next;
        let second = super::super::list_tournaments::run_tournaments_with_search(
            &search,
            &paged,
            &Cancel::new(),
        )
        .unwrap();
        assert_eq!(second.rows.len(), 1);
    }
}
