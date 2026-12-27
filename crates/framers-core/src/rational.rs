use crate::error::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rational {
    pub num: i64,
    pub den: i64,
}

impl Rational {
    pub const ZERO: Self = Self { num: 0, den: 1 };
    pub const ONE: Self = Self { num: 1, den: 1 };

    pub fn new(num: i64, den: i64) -> Result<Self> {
        if den == 0 {
            return Err(Error::InvalidRational { num, den });
        }
        Ok(Self { num, den })
    }

    pub const fn new_unchecked(num: i64, den: i64) -> Self {
        Self { num, den }
    }

    pub fn is_valid(self) -> bool {
        self.den != 0
    }

    pub fn to_f64(self) -> f64 {
        if self.den == 0 {
            0.0
        } else {
            self.num as f64 / self.den as f64
        }
    }

    pub fn reduced(self) -> Result<Self> {
        if self.den == 0 {
            return Err(Error::InvalidRational {
                num: self.num,
                den: self.den,
            });
        }
        if self.num == 0 {
            return Ok(Self::ZERO);
        }
        let sign = if self.den < 0 { -1 } else { 1 };
        let g = gcd(self.num.unsigned_abs(), self.den.unsigned_abs()) as i64;
        let num = self
            .num
            .checked_div(g)
            .and_then(|v| v.checked_mul(sign))
            .ok_or(Error::Overflow("rational reduction"))?;
        let den = self
            .den
            .checked_div(g)
            .and_then(|v| v.checked_mul(sign))
            .ok_or(Error::Overflow("rational reduction"))?;
        Ok(Self { num, den })
    }

    pub fn from_f64_scaled(value: f64, scale: i64) -> Result<Self> {
        if !value.is_finite() || scale <= 0 {
            return Err(Error::InvalidRational { num: 0, den: scale });
        }
        let num = (value * scale as f64).round();
        if num < i64::MIN as f64 || num > i64::MAX as f64 {
            return Err(Error::Overflow("rational scaling"));
        }
        Ok(Self {
            num: num as i64,
            den: scale,
        })
    }

    pub fn write_json(&self, out: &mut String) {
        use core::fmt::Write;
        let _ = write!(out, "{{\"num\":{},\"den\":{}}}", self.num, self.den);
    }
}

const fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}
