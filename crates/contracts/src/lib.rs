//! Authoritative native contract primitives. Full game wire contracts are not implemented.
use std::{fmt, str::FromStr};

use num_bigint::BigInt;
use serde::{Deserialize, Serialize};

#[cfg(test)]
extern crate self as spellwake_contracts;

pub mod catalogue_policy;
pub mod creature_types;
pub mod digital_tabletop_errata;
pub mod names;
pub mod teaching_profile;

/// Standard response envelope shared by HTTP and command-line consumers.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "lowercase", deny_unknown_fields)]
pub enum ApiResponse<T, F = std::collections::BTreeMap<String, String>> {
    Success { data: T },
    Fail { data: F },
    Error { message: String, code: String },
}

/// Exact signed rules quantity, encoded as a canonical decimal JSON string.
/// This is not a timestamp, revision or coin balance.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RulesInteger(BigInt);

/// Invalid canonical decimal representation at a contract boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidRulesInteger;

impl fmt::Display for InvalidRulesInteger {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("expected a canonical decimal integer string")
    }
}
impl std::error::Error for InvalidRulesInteger {}

impl TryFrom<String> for RulesInteger {
    type Error = InvalidRulesInteger;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let parsed = BigInt::from_str(&value).map_err(|_| InvalidRulesInteger)?;
        if parsed.to_string() != value {
            return Err(InvalidRulesInteger);
        }
        Ok(Self(parsed))
    }
}
impl From<RulesInteger> for String {
    fn from(value: RulesInteger) -> Self {
        value.0.to_string()
    }
}
impl From<i64> for RulesInteger {
    fn from(value: i64) -> Self {
        Self(BigInt::from(value))
    }
}
impl RulesInteger {
    /// Convert a cardinality exactly, without narrowing to a signed machine integer.
    pub fn from_usize(value: usize) -> Self {
        Self(BigInt::from(value))
    }

    /// Convert an exact nonnegative quantity into a machine-sized cardinality.
    ///
    /// Returns `None` for negative values or values greater than [`usize::MAX`].
    /// Rules operations that do as much as possible must first bound their
    /// amount by the available domain instead of treating a large amount as zero.
    pub fn to_usize(&self) -> Option<usize> {
        usize::try_from(&self.0).ok()
    }

    /// Add without machine-integer overflow or floating-point rounding.
    pub fn plus(&self, other: &Self) -> Self {
        Self(&self.0 + &other.0)
    }

    /// Subtract exact quantities without narrowing either operand.
    pub fn minus(&self, other: &Self) -> Self {
        Self(&self.0 - &other.0)
    }

    /// Multiply exact signed quantities without narrowing either operand.
    pub fn times(&self, other: &Self) -> Self {
        Self(&self.0 * &other.0)
    }

    /// Check a complete division without converting the total or shares to machine integers.
    pub fn is_divided_between(&self, recipients: usize, shares: &[Self]) -> bool {
        recipients == shares.len()
            && shares.iter().all(Self::is_positive)
            && shares
                .iter()
                .fold(Self::from(0), |sum, share| sum.plus(share))
                == *self
    }

    /// Allocate a positive share to each recipient, assigning the remainder to the first.
    /// Callers supply a count bounded by the actual target domain.
    pub fn positive_shares(&self, recipients: usize) -> Option<Vec<Self>> {
        if recipients == 0 || *self < Self::from_usize(recipients) {
            return None;
        }
        let mut shares = vec![Self::from(1); recipients];
        shares[0] = self.minus(&Self::from_usize(recipients - 1));
        Some(shares)
    }

    /// Divide a nonnegative amount evenly, assigning the remainder to the first recipient.
    /// Callers supply a count bounded by the actual recipient domain.
    pub fn even_shares(&self, recipients: usize) -> Vec<Self> {
        if recipients == 0 || !self.is_positive() {
            return Vec::new();
        }
        let mut shares = vec![Self(&self.0 / recipients); recipients];
        shares[0] = Self(&shares[0].0 + (&self.0 % recipients));
        shares
    }

    /// Half a nonnegative quantity rounded down. Negative quantities contribute zero.
    pub fn nonnegative_half_rounded_down(&self) -> Self {
        if self.is_positive() {
            Self(&self.0 / 2)
        } else {
            Self::from(0)
        }
    }

    /// Half a nonnegative quantity rounded up. Negative quantities contribute zero.
    pub fn nonnegative_half_rounded_up(&self) -> Self {
        if self.is_positive() {
            Self((&self.0 + 1) / 2)
        } else {
            Self::from(0)
        }
    }

    pub fn is_positive(&self) -> bool {
        self.0 > BigInt::from(0)
    }

    /// Exact Euclidean division by 2: returns `(floor(self / 2), self mod 2 != 0)`.
    /// Works identically for positive, zero, and negative values (e.g. `-1 -> (-1, true)`).
    pub fn div_rem_euclid_two(&self) -> (Self, bool) {
        let two = BigInt::from(2);
        let q = &self.0 / &two;
        let r = &self.0 % &two;
        if r == BigInt::from(0) {
            (Self(q), false)
        } else if r < BigInt::from(0) {
            (Self(q - BigInt::from(1)), true)
        } else {
            (Self(q), true)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn divisions_preserve_totals_beyond_machine_width() {
        let total =
            RulesInteger::try_from("1000000000000000000000000000000000".to_owned()).unwrap();
        let shares = total.positive_shares(3).unwrap();
        assert!(total.is_divided_between(3, &shares));
        assert!(total.is_divided_between(3, &total.even_shares(3)));
        assert!(!total.is_divided_between(4, &shares));
        assert!(!total.is_divided_between(2, &[total.clone(), 0.into()]));
        assert!(!total.is_divided_between(2, &[total.plus(&1.into()), (-1).into()]));
        assert!(RulesInteger::from(1).positive_shares(2).is_none());
        assert_eq!(
            RulesInteger::from(5).even_shares(3),
            vec![3.into(), 1.into(), 1.into()]
        );
    }

    #[test]
    fn converts_cardinalities_exactly() {
        assert_eq!(String::from(RulesInteger::from_usize(0)), "0");
        assert_eq!(String::from(RulesInteger::from_usize(324)), "324");
    }

    #[test]
    fn converts_nonnegative_cardinalities_through_machine_maximum() {
        for value in [0, 1, 324, usize::MAX] {
            assert_eq!(RulesInteger::from_usize(value).to_usize(), Some(value));
        }
    }

    #[test]
    fn rejects_negative_and_out_of_range_cardinalities_without_truncation() {
        let above_max = RulesInteger::from_usize(usize::MAX).plus(&1.into());
        let huge: RulesInteger =
            "100000000000000000000000000000000000000000000000000000000000000000000000000000000"
                .to_owned()
                .try_into()
                .unwrap();
        for value in [RulesInteger::from(-1), above_max, huge] {
            assert_eq!(value.to_usize(), None);
        }
    }

    #[cfg(target_pointer_width = "64")]
    #[test]
    fn converts_large_64_bit_cardinalities_without_narrowing() {
        assert_eq!(
            String::from(RulesInteger::from_usize(9_007_199_254_740_993)),
            "9007199254740993"
        );
        assert_eq!(
            String::from(RulesInteger::from_usize(usize::MAX)),
            "18446744073709551615"
        );
    }

    #[test]
    fn preserves_numbers_far_beyond_javascript_precision() {
        let wire = "\"900719925474099312345678901234567890\"";
        let number: RulesInteger = serde_json::from_str(wire).unwrap();
        assert_eq!(serde_json::to_string(&number).unwrap(), wire);
        let incremented = number.plus(&RulesInteger::from(1));
        assert_eq!(
            String::from(incremented),
            "900719925474099312345678901234567891"
        );
    }

    #[test]
    fn rejects_numbers_and_noncanonical_or_fractional_strings() {
        for wire in [
            "3", "null", "\"03\"", "\"+3\"", "\"-0\"", "\" 3\"", "\"3.0\"", "\"1e3\"", "\"\"",
            "\"٣\"",
        ] {
            assert!(
                serde_json::from_str::<RulesInteger>(wire).is_err(),
                "{wire}"
            );
        }
        assert_eq!(
            serde_json::from_str::<RulesInteger>("\"-123\"").unwrap(),
            RulesInteger::from(-123)
        );
    }

    #[test]
    fn multiplies_large_signed_quantities_exactly() {
        let huge: RulesInteger = "900719925474099312345678901234567890"
            .to_owned()
            .try_into()
            .unwrap();
        assert_eq!(
            String::from(huge.times(&(-3).into())),
            "-2702159776422297937037036703703703670"
        );
        assert_eq!(huge.times(&0.into()), 0.into());
        assert_eq!(
            RulesInteger::from(-3),
            RulesInteger::from(-1).times(&3.into())
        );
    }

    #[test]
    fn serializes_standard_envelope_variants() {
        let success: ApiResponse<RulesInteger> = ApiResponse::Success { data: 3.into() };
        assert_eq!(
            serde_json::to_string(&success).unwrap(),
            r#"{"status":"success","data":"3"}"#
        );
        let fail: ApiResponse<()> = ApiResponse::Fail {
            data: std::collections::BTreeMap::from([("choice".into(), "invalid-choice".into())]),
        };
        assert_eq!(serde_json::to_value(fail).unwrap()["status"], "fail");
        let error: ApiResponse<()> = ApiResponse::Error {
            message: "Unavailable".into(),
            code: "unavailable".into(),
        };
        assert_eq!(serde_json::to_value(error).unwrap()["status"], "error");
    }
}
