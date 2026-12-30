//! A deterministic full-cycle permutation of row indices without storage.

const ROUNDS: u32 = 4;

/// Maps a cursor position to a shuffled row index in `0..total`.
pub(crate) fn shuffle_index(cursor: u64, total: u64, seed: u64) -> u64 {
    if total <= 1 {
        return 0;
    }
    let bits = even_bits(total);
    let half = bits / 2;
    let mask = half_mask(half);
    let mut value = cursor % total;
    loop {
        value = feistel(value, half, mask, seed);
        if value < total {
            return value;
        }
    }
}

fn even_bits(total: u64) -> u32 {
    let needed = u64::BITS - (total - 1).leading_zeros();
    let even = needed + (needed & 1);
    even.min(62)
}

fn half_mask(half: u32) -> u64 {
    match half {
        0 => 0,
        bits if bits >= 64 => u64::MAX,
        bits => (1_u64 << bits) - 1,
    }
}

fn feistel(mut value: u64, half: u32, mask: u64, seed: u64) -> u64 {
    let mut left = (value >> half) & mask;
    let mut right = value & mask;
    for round in 0..ROUNDS {
        let mixed = mix(right ^ seed ^ u64::from(round).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let next_left = right;
        let next_right = left ^ (mixed & mask);
        left = next_left & mask;
        right = next_right & mask;
    }
    value = (left << half) | right;
    value
}

fn mix(input: u64) -> u64 {
    let mut value = input.wrapping_add(0x9E37_79B9_7F4A_7C15);
    value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^ (value >> 31)
}
