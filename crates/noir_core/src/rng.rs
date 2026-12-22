/// Seeded PCG32 (XSH RR) random number generator.
///
/// The same seed always yields the same sequence on every platform.
#[derive(Debug, Clone)]
pub struct Rng {
    state: u64,
    inc: u64,
}

impl Rng {
    const MUL: u64 = 6364136223846793005;

    /// Creates a generator from a seed.
    pub fn new(seed: u64) -> Self {
        let mut rng = Rng {
            state: 0,
            inc: (0xda3e_39cb_94b9_5bdb << 1) | 1,
        };
        rng.next_u32();
        rng.state = rng.state.wrapping_add(seed);
        rng.next_u32();
        rng
    }

    /// The generator's exact state, for save games.
    pub fn state(&self) -> [u64; 2] {
        [self.state, self.inc]
    }

    /// A generator that continues from [`Rng::state`].
    pub fn from_state([state, inc]: [u64; 2]) -> Self {
        Rng { state, inc }
    }

    /// Next uniformly distributed `u32`.
    pub fn next_u32(&mut self) -> u32 {
        let old = self.state;
        self.state = old.wrapping_mul(Self::MUL).wrapping_add(self.inc);
        let xorshifted = (((old >> 18) ^ old) >> 27) as u32;
        xorshifted.rotate_right((old >> 59) as u32)
    }

    /// Uniform `f32` in `[0, 1)`.
    pub fn next_f32(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 / (1u32 << 24) as f32
    }

    /// Uniform `f32` in `[min, max)`.
    pub fn range_f32(&mut self, min: f32, max: f32) -> f32 {
        let v = min + (max - min) * self.next_f32();
        // Rounding can reach `max`, which is outside the range.
        if v >= max && max > min {
            max.next_down()
        } else {
            v
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Rng;

    #[test]
    fn same_seed_same_sequence() {
        let mut a = Rng::new(7);
        let mut b = Rng::new(7);
        for _ in 0..100 {
            assert_eq!(a.next_u32(), b.next_u32());
        }
        assert_ne!(Rng::new(7).next_u32(), Rng::new(8).next_u32());
    }

    #[test]
    fn a_range_never_returns_its_upper_bound() {
        // CORE-12: about one draw in 200,000 rounded up to 101.
        let mut r = Rng::new(1);
        for _ in 0..3_000_000 {
            let x = r.range_f32(100.0, 101.0);
            assert!((100.0..101.0).contains(&x), "{x}");
        }
        assert_eq!(r.range_f32(3.0, 3.0), 3.0);
    }

    #[test]
    fn f32_in_unit_range() {
        let mut r = Rng::new(1);
        for _ in 0..1000 {
            let x = r.next_f32();
            assert!((0.0..1.0).contains(&x));
        }
    }
}

/// Proofs over every state the generator can be in. Run them with
/// `cargo kani -p noir_core`; see docs/testing.md.
#[cfg(kani)]
mod proofs {
    use super::Rng;

    fn any() -> Rng {
        Rng::from_state([kani::any(), kani::any()])
    }

    #[kani::proof]
    fn a_saved_generator_carries_on() {
        let mut a = any();
        let mut b = Rng::from_state(a.state());
        assert_eq!(a.next_u32(), b.next_u32());
        assert_eq!(a.state(), b.state());
    }

    #[kani::proof]
    fn a_fraction_is_at_least_0_and_under_1() {
        let x = any().next_f32();
        assert!((0.0..1.0).contains(&x));
    }

    #[kani::proof]
    fn a_range_holds_its_lower_bound_and_not_its_upper() {
        let (min, max): (f32, f32) = (kani::any(), kani::any());
        kani::assume(min < max && (max - min).is_finite());
        let x = any().range_f32(min, max);
        assert!(min <= x && x < max);
    }
}
