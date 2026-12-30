//! Unit tests for deterministic permutation of puzzle indices.

use super::shuffle_cursor::shuffle_index;

#[test]
fn shuffle_is_a_deterministic_full_cycle_for_each_seed() {
    assert_eq!(shuffle_index(99, 1, 42), 0);
    assert_eq!(
        (0..5)
            .map(|cursor| shuffle_index(cursor, 5, 42))
            .collect::<Vec<_>>(),
        vec![2, 4, 0, 1, 3]
    );
    assert_eq!(
        (0..9)
            .map(|cursor| shuffle_index(cursor, 9, 42))
            .collect::<Vec<_>>(),
        vec![2, 4, 8, 7, 3, 5, 6, 1, 0]
    );
    assert_eq!(
        (0..8)
            .map(|cursor| shuffle_index(cursor, 17, 42))
            .collect::<Vec<_>>(),
        vec![6, 5, 4, 7, 3, 2, 10, 15]
    );
    assert_eq!(
        (0..5)
            .map(|cursor| shuffle_index(cursor, 1000, 7))
            .collect::<Vec<_>>(),
        vec![851, 58, 441, 744, 346]
    );
    assert_eq!(
        shuffle_index(7, (1_u64 << 62) + 1, 3),
        1_420_637_508_561_119_117
    );
    let mut seen: Vec<u64> = (0..17)
        .map(|cursor| shuffle_index(cursor, 17, 99))
        .collect();
    seen.sort_unstable();
    assert_eq!(seen, (0..17).collect::<Vec<_>>());
}
