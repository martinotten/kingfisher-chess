//! Deterministic random numbers matching `seedrandom` 3.0.5.
//!
//! Interval fuzzing must produce the same numbers as the JavaScript
//! scheduler, so the ARC4 stream and floating-point assembly follow it.

const WIDTH: usize = 256;
const CHUNKS: usize = 6;
const SIGNIFICANCE: f64 = 4_503_599_627_370_496.0;
const OVERFLOW: f64 = 9_007_199_254_740_992.0;
const START_DENOM: f64 = 281_474_976_710_656.0;

pub(super) struct SeedRandom {
    s: [u8; WIDTH],
    i: u8,
    j: u8,
}

impl SeedRandom {
    pub(super) fn new(seed: &str) -> Self {
        let key = mix_key(seed);
        let mut s = [0u8; WIDTH];
        for (index, byte) in s.iter_mut().enumerate() {
            *byte = index as u8;
        }
        let key_len = key.len();
        let mut j: usize = 0;
        for i in 0..WIDTH {
            let t = s.get(i).copied().unwrap_or(0);
            let key_byte = key.get(i % key_len).copied().unwrap_or(0);
            j = (j + usize::from(key_byte) + usize::from(t)) & (WIDTH - 1);
            s.swap(i, j);
        }
        let mut rng = Self { s, i: 0, j: 0 };
        rng.discard(WIDTH);
        rng
    }

    fn next_byte(&mut self) -> u8 {
        self.i = self.i.wrapping_add(1);
        let ti = self.s.get(usize::from(self.i)).copied().unwrap_or(0);
        self.j = self.j.wrapping_add(ti);
        let i = usize::from(self.i);
        let j = usize::from(self.j);
        let sj = self.s.get(j).copied().unwrap_or(0);
        self.s.swap(i, j);
        self.s
            .get((usize::from(sj) + usize::from(ti)) & (WIDTH - 1))
            .copied()
            .unwrap_or(0)
    }

    fn g(&mut self, count: usize) -> u64 {
        let mut result = 0u64;
        for _ in 0..count {
            result = result * WIDTH as u64 + u64::from(self.next_byte());
        }
        result
    }

    fn discard(&mut self, count: usize) {
        for _ in 0..count {
            self.next_byte();
        }
    }

    pub(super) fn next_f64(&mut self) -> f64 {
        let mut n = self.g(CHUNKS) as f64;
        let mut d = START_DENOM;
        let mut x = 0u32;
        for _ in 0..64 {
            if n >= SIGNIFICANCE {
                break;
            }
            n = (n + f64::from(x)) * WIDTH as f64;
            d *= WIDTH as f64;
            x = self.g(1) as u32;
        }
        let (n, d, x) = normalize_overflow(n, d, x);
        (n + f64::from(x)) / d
    }
}

fn normalize_overflow(mut n: f64, mut d: f64, mut x: u32) -> (f64, f64, u32) {
    for _ in 0..64 {
        if n < OVERFLOW {
            break;
        }
        n /= 2.0;
        d /= 2.0;
        x >>= 1;
    }
    (n, d, x)
}

fn mix_key(seed: &str) -> Vec<u8> {
    let units: Vec<u16> = seed.encode_utf16().collect();
    if units.is_empty() {
        return vec![0];
    }
    let key_len = units.len().min(WIDTH);
    let mut key = vec![0u8; key_len];
    let mut smear: i32 = 0;
    for chunk in units.chunks(WIDTH) {
        for (entry, code) in key.iter_mut().zip(chunk) {
            smear ^= i32::from(*entry) * 19;
            *entry = ((smear + i32::from(*code)) & (WIDTH as i32 - 1)) as u8;
        }
    }
    key
}

#[cfg(test)]
mod tests {
    use super::SeedRandom;

    fn assert_value(seed: &str, expected: f64) {
        let value = SeedRandom::new(seed).next_f64();
        assert_eq!(
            value.to_bits(),
            expected.to_bits(),
            "seed {seed:?}: {value}"
        );
    }

    #[test]
    fn matches_seedrandom_3_0_5_output() {
        assert_value("17672688000001", 0.336_803_878_800_088_2);
    }

    #[test]
    fn seeds_cover_both_significance_rounds_and_overflow_shifts() {
        let cases = [
            ("seed-0", 0.630_593_192_838_238_3),
            ("seed-1", 0.297_069_560_779_319_45),
            ("seed-2", 0.454_751_512_539_544_9),
            ("seed-3", 0.887_268_226_065_295_8),
            ("seed-4", 0.038_465_107_418_031_56),
            ("seed-5", 0.771_556_472_486_375),
            ("seed-6", 0.404_781_741_408_132_56),
            ("seed-7", 0.124_291_741_185_709_24),
            ("seed-8", 0.841_291_991_502_481_8),
            ("seed-9", 0.303_227_216_451_855_7),
            ("seed-10", 0.818_425_575_689_686_4),
            ("seed-11", 0.904_560_817_040_971_8),
            ("seed-12", 0.970_637_965_324_671_5),
            ("seed-13", 0.961_564_839_185_287_2),
            ("seed-14", 0.996_713_574_554_017_1),
            ("seed-15", 0.581_443_450_970_166_6),
            ("seed-16", 0.184_789_357_495_897_64),
            ("seed-17", 0.987_330_772_070_123_4),
            ("seed-18", 0.194_371_248_060_505_99),
            ("seed-19", 0.971_916_958_800_368_8),
            ("seed-20", 0.387_691_219_762_551_1),
            ("seed-21", 0.719_671_011_305_778_2),
            ("seed-22", 0.950_933_778_041_061_5),
            ("seed-23", 0.015_712_529_761_039_786),
        ];
        for (seed, expected) in cases {
            assert_value(seed, expected);
        }
    }

    #[test]
    fn overflow_boundary_shifts_once_at_exactly_two_to_the_fifty_third() {
        let (n, d, x) = super::normalize_overflow(super::OVERFLOW, 1.0, 8);
        assert_eq!((n, d, x), (2.0_f64.powi(52), 0.5, 4));
        assert_eq!(super::normalize_overflow(1.0, 1.0, 8), (1.0, 1.0, 8));
    }

    #[test]
    fn empty_long_and_multibyte_keys_match_seedrandom() {
        assert_value("abc", 0.731_942_807_028_675_3);
        let long = "é".repeat(300);
        assert_value(&long, 0.740_858_456_677_353_1);
        assert_value("", 0.231_440_082_151_798_81);
    }
}
