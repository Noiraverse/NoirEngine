//! A number for counting.

use std::fmt;
use std::ops::Add;

use crate::fields::FieldData;
use crate::scene::{FieldValue, Fields};

/// A number that counts exactly: whole numbers up to 9,007,199,254,740,992,
/// where an `f32` stops at 16,777,216. With a fraction it is an `f32`, and
/// adds and prints as one.
///
/// ```
/// use noir_core::Amount;
/// let score = Amount::from(16_777_216.0_f32) + Amount::from(1.0_f32);
/// assert_eq!(score.to_string(), "16777217");
/// ```
#[derive(Clone, Copy, Default, PartialEq, PartialOrd)]
pub struct Amount(f64);

impl Amount {
    fn is_whole(self) -> bool {
        self.0.fract() == 0.0
    }
}

impl Amount {
    /// The number for a player to read: with up to two digits after the dot, like `text(n)` in
    /// rules. So 600 and ten times 0.1 don't show as 601.0002.
    pub fn short(self) -> String {
        if self.is_whole() || !self.0.is_finite() {
            return self.to_string();
        }
        // Exact: an `f32` with a fraction has few enough digits for this.
        let hundredths = (self.0.abs() * 100.0 + 0.5).floor();
        let rounded = hundredths / 100.0;
        format!(
            "{}",
            if self.0 < 0.0 && hundredths > 0.0 {
                -rounded
            } else {
                rounded
            }
        )
    }
}

impl From<f64> for Amount {
    /// Keeps a whole number as it is, and rounds any other to an `f32`.
    fn from(v: f64) -> Self {
        let a = Amount(v);
        if a.is_whole() {
            a
        } else {
            Amount(f64::from(v as f32))
        }
    }
}

impl From<f32> for Amount {
    fn from(v: f32) -> Self {
        Amount(f64::from(v))
    }
}

impl From<u32> for Amount {
    fn from(v: u32) -> Self {
        Amount(f64::from(v))
    }
}

impl From<Amount> for f64 {
    fn from(v: Amount) -> f64 {
        v.0
    }
}

impl From<Amount> for f32 {
    /// The nearest `f32`. Whole numbers past 16,777,216 may be rounded.
    fn from(v: Amount) -> f32 {
        v.0 as f32
    }
}

impl Add for Amount {
    type Output = Amount;
    fn add(self, n: Amount) -> Amount {
        if self.is_whole() && n.is_whole() {
            Amount(self.0 + n.0)
        } else {
            Amount::from(f32::from(self) + f32::from(n))
        }
    }
}

impl PartialEq<f32> for Amount {
    fn eq(&self, other: &f32) -> bool {
        self.0 == f64::from(*other)
    }
}

impl PartialOrd<f32> for Amount {
    fn partial_cmp(&self, other: &f32) -> Option<std::cmp::Ordering> {
        self.0.partial_cmp(&f64::from(*other))
    }
}

// Both print a fraction as the `f32` it is. State hashes see the `Debug` text.
impl fmt::Display for Amount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_whole() {
            fmt::Display::fmt(&self.0, f)
        } else {
            fmt::Display::fmt(&(self.0 as f32), f)
        }
    }
}

impl fmt::Debug for Amount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_whole() {
            fmt::Debug::fmt(&self.0, f)
        } else {
            fmt::Debug::fmt(&(self.0 as f32), f)
        }
    }
}

impl FieldValue for Amount {
    fn read(f: &mut Fields, key: &str, default: Self) -> Result<Self, String> {
        f.amount(key, default)
    }
    fn write(&self) -> String {
        self.to_string()
    }
    fn data(&self) -> FieldData {
        FieldData::Amount(*self)
    }
    fn from_data(data: &FieldData) -> Option<Self> {
        match data {
            FieldData::Amount(v) => Some(*v),
            FieldData::Number(v) => Some((*v).into()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Rng;

    #[test]
    fn counts_like_an_f32_until_that_runs_out() {
        let mut rng = Rng::new(5);
        for game in 0..2_000 {
            let (mut old, mut new) = (0.0_f32, Amount::default());
            for _ in 0..50 {
                let n = rng.next_u32();
                let n = match n % 5 {
                    0 => 1.0,
                    1 => -((n / 5 % 1000) as f32),
                    2 if game % 2 == 0 => (n / 5 % 100) as f32 / 10.0,
                    _ => (n / 5 % 5000) as f32,
                };
                old += n;
                new = new + n.into();
                assert_eq!(new.to_string(), old.to_string());
                assert_eq!(format!("{new:?}"), format!("{old:?}"));
                assert!(new == old && f32::from(new) == old);
            }
        }
    }

    #[test]
    fn counts_on_past_an_f32() {
        let mut a = Amount::from(16_777_215_u32);
        for _ in 0..3 {
            a = a + 1.0_f32.into();
        }
        assert_eq!(
            (a.to_string(), format!("{a:?}")),
            ("16777218".into(), "16777218.0".into())
        );
        assert_eq!(f64::from(a), 16_777_218.0);
        // A fraction makes it an f32 again.
        assert_eq!((a + 0.5_f32.into()).to_string(), "16777218");
        assert_eq!(Amount::from(0.1_f64), Amount::from(0.1_f32));
    }

    #[test]
    fn a_player_reads_two_digits_after_the_dot() {
        let short = |v: f32| Amount::from(v).short();
        let mut n = Amount::from(600.0_f32);
        for _ in 0..10 {
            n = n + Amount::from(0.1_f32);
        }
        assert_eq!((n.short(), n == 601.0), ("601".into(), false));
        for (v, says) in [
            (0.5, "0.5"),
            (0.125, "0.13"),
            (-0.125, "-0.13"),
            (-0.001, "0"),
            (1234.567, "1234.57"),
            (8388607.5, "8388607.5"),
            (99.999, "100"),
            (3.0, "3"),
            (f32::INFINITY, "inf"),
        ] {
            assert_eq!(short(v), says);
        }
    }
}
