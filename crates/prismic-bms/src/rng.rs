use std::hash::{BuildHasher, Hasher};

/// SplitMix64. 리플레이가 플랫폼과 의존성 버전에 관계없이 같은 #RANDOM 결과를 내야 해서
/// 알고리즘을 직접 고정한다. 정수 연산만 쓰므로 어느 플랫폼에서든 결과가 같다.
/// 상수나 연산 순서를 바꾸면 저장된 리플레이가 다른 차트를 만든다.
/// 참고: https://prng.di.unimi.it/splitmix64.c
pub(crate) struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    pub(crate) fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    pub(crate) fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// 1..=max 중 하나. 나머지 연산의 치우침은 max가 작아서 무시한다.
    pub(crate) fn next_in_one_to(&mut self, max: u64) -> u64 {
        1 + self.next_u64() % max
    }

    /// 0..bound 중 하나. `bound`는 0이 아니어야 한다. 나머지 연산의 치우침은 bound가 작아서 무시한다.
    pub(crate) fn next_below(&mut self, bound: usize) -> usize {
        (self.next_u64() % bound as u64) as usize
    }
}

pub(crate) fn fresh_seed() -> u64 {
    std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_reference_output_for_seed_zero() {
        let mut rng = SplitMix64::new(0);
        assert_eq!(rng.next_u64(), 0xE220_A839_7B1D_CDAF);
        assert_eq!(rng.next_u64(), 0x6E78_9E6A_A1B9_65F4);
        assert_eq!(rng.next_u64(), 0x06C4_5D18_8009_454F);
    }

    #[test]
    fn values_stay_in_range() {
        let mut rng = SplitMix64::new(42);
        for _ in 0..1000 {
            assert!((1..=3).contains(&rng.next_in_one_to(3)));
        }
    }
}
