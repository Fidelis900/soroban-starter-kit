// `#[contracterror]` generates undocumented associated items; allow here.
#![allow(missing_docs)]
//! Checked integer casts that return [`CastError`] instead of silently truncating.
//!
//! # Design
//!
//! Soroban contracts work primarily with `u32`, `u64`, `u128`, and `i128`.
//! Raw `as` casts silently truncate or reinterpret bit patterns, introducing
//! subtle bugs at integer boundaries.  This module provides two layers:
//!
//! 1. **Free functions** (`to_i128`, `to_u32`, `to_u64`, `to_u128`,
//!    `u128_to_i128`, etc.) — the original API, retained for compatibility.
//! 2. **[`SafeCast`] trait** — ergonomic method syntax on each primitive type,
//!    allowing `val.safe_into_u128()?` or `val.safe_into_u64()?` at call
//!    sites instead of `safe_cast::to_u128(val)?`.
//!
//! All conversions use checked arithmetic and return `Err(CastError::…)` when
//! the value cannot be represented in the target type.

use soroban_sdk::contracterror;

// ─── Error type ──────────────────────────────────────────────────────────────

/// Errors returned by checked integer-cast operations.
///
/// These are compatible with Soroban's `#[contracterror]` derive, so they can
/// be propagated directly from contract entry points.
#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum CastError {
    /// The source value is negative and cannot be represented in an unsigned
    /// type.  For example, `-1i128` cannot become a `u64`.
    Negative = 1,
    /// The source value exceeds the maximum of the target type.  For example,
    /// `u64::MAX as u128 + 1` cannot become a `u64`.
    Overflow = 2,
    /// The source value is outside the representable range of the target type
    /// (covers both underflow and overflow where the distinction is not useful).
    OutOfRange = 3,
}

// ─── SafeCast trait ───────────────────────────────────────────────────────────

/// Explicit checked conversions between primitive integer types.
///
/// Implement this trait for each numeric primitive to provide ergonomic,
/// name-explicit cast methods that return `Result<_, CastError>` instead of
/// silently truncating.
///
/// # Example
///
/// ```ignore
/// use soroban_common::safe_cast::SafeCast;
///
/// let x: i128 = 42;
/// let y: u64 = x.safe_into_u64()?;  // Ok(42)
///
/// let neg: i128 = -1;
/// let _ = neg.safe_into_u64();  // Err(CastError::Negative)
///
/// let big: u128 = u64::MAX as u128 + 1;
/// let _ = big.safe_into_u64();  // Err(CastError::Overflow)
/// ```
pub trait SafeCast {
    /// Converts `self` into a `u64`, returning `Err` on negative values or
    /// values that exceed `u64::MAX`.
    fn safe_into_u64(self) -> Result<u64, CastError>;

    /// Converts `self` into a `u128`, returning `Err` on negative values or
    /// values that exceed `u128::MAX` (only possible from signed types).
    fn safe_into_u128(self) -> Result<u128, CastError>;

    /// Converts `self` into an `i128`, returning `Err` when the value exceeds
    /// `i128::MAX` (only possible from `u128`).
    fn safe_into_i128(self) -> Result<i128, CastError>;

    /// Converts `self` into a `u32`, returning `Err` on negative values or
    /// values that exceed `u32::MAX`.
    fn safe_into_u32(self) -> Result<u32, CastError>;
}

// ─── impl SafeCast for i128 ───────────────────────────────────────────────────

impl SafeCast for i128 {
    /// Converts an `i128` to `u64`.
    ///
    /// # Errors
    ///
    /// - [`CastError::Negative`] if `self < 0`.
    /// - [`CastError::Overflow`] if `self > u64::MAX`.
    #[inline]
    fn safe_into_u64(self) -> Result<u64, CastError> {
        to_u64(self)
    }

    /// Converts an `i128` to `u128`.
    ///
    /// # Errors
    ///
    /// - [`CastError::Negative`] if `self < 0`.
    #[inline]
    fn safe_into_u128(self) -> Result<u128, CastError> {
        to_u128(self)
    }

    /// An `i128` is already `i128`; this is the identity conversion.
    ///
    /// Never fails, but is provided for generic call sites.
    #[inline]
    fn safe_into_i128(self) -> Result<i128, CastError> {
        Ok(self)
    }

    /// Converts an `i128` to `u32`.
    ///
    /// # Errors
    ///
    /// - [`CastError::Negative`] if `self < 0`.
    /// - [`CastError::Overflow`] if `self > u32::MAX`.
    #[inline]
    fn safe_into_u32(self) -> Result<u32, CastError> {
        to_u32(self)
    }
}

// ─── impl SafeCast for u128 ───────────────────────────────────────────────────

impl SafeCast for u128 {
    /// Converts a `u128` to `u64`.
    ///
    /// # Errors
    ///
    /// - [`CastError::Overflow`] if `self > u64::MAX`.
    #[inline]
    fn safe_into_u64(self) -> Result<u64, CastError> {
        u128_to_u64(self)
    }

    /// A `u128` is already a `u128`; identity conversion, never fails.
    #[inline]
    fn safe_into_u128(self) -> Result<u128, CastError> {
        Ok(self)
    }

    /// Converts a `u128` to `i128`.
    ///
    /// # Errors
    ///
    /// - [`CastError::Overflow`] if `self > i128::MAX`.
    #[inline]
    fn safe_into_i128(self) -> Result<i128, CastError> {
        u128_to_i128(self)
    }

    /// Converts a `u128` to `u32`.
    ///
    /// # Errors
    ///
    /// - [`CastError::Overflow`] if `self > u32::MAX`.
    #[inline]
    fn safe_into_u32(self) -> Result<u32, CastError> {
        if self > u32::MAX as u128 {
            return Err(CastError::Overflow);
        }
        #[allow(clippy::cast_possible_truncation, clippy::as_conversions)]
        Ok(self as u32)
    }
}

// ─── impl SafeCast for u64 ────────────────────────────────────────────────────

impl SafeCast for u64 {
    /// A `u64` is already a `u64`; identity conversion, never fails.
    #[inline]
    fn safe_into_u64(self) -> Result<u64, CastError> {
        Ok(self)
    }

    /// Converts a `u64` to `u128`; always succeeds because `u64 ⊆ u128`.
    #[inline]
    fn safe_into_u128(self) -> Result<u128, CastError> {
        Ok(u64_to_u128(self))
    }

    /// Converts a `u64` to `i128`; always succeeds because `u64 ⊆ i128`.
    #[inline]
    fn safe_into_i128(self) -> Result<i128, CastError> {
        Ok(u64_to_i128(self))
    }

    /// Converts a `u64` to `u32`.
    ///
    /// # Errors
    ///
    /// - [`CastError::Overflow`] if `self > u32::MAX`.
    #[inline]
    fn safe_into_u32(self) -> Result<u32, CastError> {
        if self > u32::MAX as u64 {
            return Err(CastError::Overflow);
        }
        #[allow(clippy::cast_possible_truncation, clippy::as_conversions)]
        Ok(self as u32)
    }
}

// ─── impl SafeCast for u32 ────────────────────────────────────────────────────

impl SafeCast for u32 {
    /// Converts a `u32` to `u64`; always succeeds because `u32 ⊆ u64`.
    #[inline]
    fn safe_into_u64(self) -> Result<u64, CastError> {
        Ok(u64::from(self))
    }

    /// Converts a `u32` to `u128`; always succeeds because `u32 ⊆ u128`.
    #[inline]
    fn safe_into_u128(self) -> Result<u128, CastError> {
        Ok(u128::from(self))
    }

    /// Converts a `u32` to `i128`; always succeeds because `u32 ⊆ i128`.
    #[inline]
    fn safe_into_i128(self) -> Result<i128, CastError> {
        Ok(i128::from(self))
    }

    /// A `u32` is already a `u32`; identity conversion, never fails.
    #[inline]
    fn safe_into_u32(self) -> Result<u32, CastError> {
        Ok(self)
    }
}

// ─── Free functions (original API, kept for backwards compatibility) ──────────

/// Infallibly widens a `u32` to an `i128`.
///
/// Every `u32` fits in an `i128`; this conversion can never fail.
#[inline]
pub fn to_i128(val: u32) -> i128 {
    i128::from(val)
}

/// Converts an `i128` to a `u32`.
///
/// # Errors
///
/// - [`CastError::Negative`] if `val < 0`.
/// - [`CastError::Overflow`] if `val > u32::MAX`.
pub fn to_u32(val: i128) -> Result<u32, CastError> {
    if val < 0 {
        return Err(CastError::Negative);
    }
    if val > i128::from(u32::MAX) {
        return Err(CastError::Overflow);
    }
    #[allow(clippy::cast_possible_truncation, clippy::as_conversions)]
    Ok(val as u32)
}

/// Converts an `i128` to a `u64`.
///
/// # Errors
///
/// - [`CastError::Negative`] if `val < 0`.
/// - [`CastError::Overflow`] if `val > u64::MAX`.
pub fn to_u64(val: i128) -> Result<u64, CastError> {
    if val < 0 {
        return Err(CastError::Negative);
    }
    if val > u64::MAX as i128 {
        return Err(CastError::Overflow);
    }
    #[allow(clippy::cast_possible_truncation, clippy::as_conversions)]
    Ok(val as u64)
}

/// Converts an `i128` to a `usize`.
///
/// # Errors
///
/// - [`CastError::Negative`] if `val < 0`.
/// - [`CastError::Overflow`] if `val > usize::MAX`.
pub fn to_usize(val: i128) -> Result<usize, CastError> {
    if val < 0 {
        return Err(CastError::Negative);
    }
    if val > usize::MAX as i128 {
        return Err(CastError::Overflow);
    }
    #[allow(clippy::cast_possible_truncation, clippy::as_conversions)]
    Ok(val as usize)
}

/// Converts an `i128` to a `u128`.
///
/// Every non-negative `i128` fits in a `u128`, so only the sign can fail.
///
/// # Errors
///
/// - [`CastError::Negative`] if `val < 0`.
pub fn to_u128(val: i128) -> Result<u128, CastError> {
    if val < 0 {
        return Err(CastError::Negative);
    }
    #[allow(clippy::cast_sign_loss, clippy::as_conversions)]
    Ok(val as u128)
}

/// Converts a `u128` to an `i128`.
///
/// # Errors
///
/// - [`CastError::Overflow`] if `val > i128::MAX`.
pub fn u128_to_i128(val: u128) -> Result<i128, CastError> {
    if val > i128::MAX as u128 {
        return Err(CastError::Overflow);
    }
    #[allow(clippy::cast_possible_wrap, clippy::as_conversions)]
    Ok(val as i128)
}

/// Widens a `u64` to an `i128`.
///
/// Every `u64` fits in an `i128`; this conversion can never fail.
#[inline]
pub fn u64_to_i128(val: u64) -> i128 {
    i128::from(val)
}

/// Converts a `u128` to a `u64`.
///
/// # Errors
///
/// - [`CastError::Overflow`] if `val > u64::MAX`.
pub fn u128_to_u64(val: u128) -> Result<u64, CastError> {
    if val > u64::MAX as u128 {
        return Err(CastError::Overflow);
    }
    #[allow(clippy::cast_possible_truncation, clippy::as_conversions)]
    Ok(val as u64)
}

/// Widens a `u64` to a `u128`.
///
/// Every `u64` fits in a `u128`; this conversion can never fail.
#[inline]
pub fn u64_to_u128(val: u64) -> u128 {
    u128::from(val)
}

// ─── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    // ── Free-function: to_i128 ────────────────────────────────────────────

    #[test]
    fn to_i128_widens_u32() {
        assert_eq!(to_i128(0), 0i128);
        assert_eq!(to_i128(1), 1i128);
        assert_eq!(to_i128(u32::MAX), i128::from(u32::MAX));
    }

    // ── Free-function: to_u32 ─────────────────────────────────────────────

    #[test]
    fn to_u32_accepts_in_range() {
        assert_eq!(to_u32(0), Ok(0u32));
        assert_eq!(to_u32(1), Ok(1u32));
        assert_eq!(to_u32(i128::from(u32::MAX)), Ok(u32::MAX));
    }

    #[test]
    fn to_u32_rejects_negative() {
        assert_eq!(to_u32(-1), Err(CastError::Negative));
        assert_eq!(to_u32(i128::MIN), Err(CastError::Negative));
    }

    #[test]
    fn to_u32_rejects_overflow() {
        assert_eq!(to_u32(i128::from(u32::MAX) + 1), Err(CastError::Overflow));
        assert_eq!(to_u32(i128::MAX), Err(CastError::Overflow));
    }

    // ── Free-function: to_u64 ─────────────────────────────────────────────

    #[test]
    fn to_u64_accepts_in_range() {
        assert_eq!(to_u64(0), Ok(0u64));
        assert_eq!(to_u64(1), Ok(1u64));
        assert_eq!(to_u64(u64::MAX as i128), Ok(u64::MAX));
    }

    #[test]
    fn to_u64_rejects_negative() {
        assert_eq!(to_u64(-1), Err(CastError::Negative));
        assert_eq!(to_u64(i128::MIN), Err(CastError::Negative));
    }

    #[test]
    fn to_u64_rejects_overflow() {
        assert_eq!(to_u64(u64::MAX as i128 + 1), Err(CastError::Overflow));
        assert_eq!(to_u64(i128::MAX), Err(CastError::Overflow));
    }

    // ── Free-function: to_usize ───────────────────────────────────────────

    #[test]
    fn to_usize_accepts_in_range() {
        assert_eq!(to_usize(0), Ok(0usize));
        assert_eq!(to_usize(1), Ok(1usize));
        assert_eq!(to_usize(usize::MAX as i128), Ok(usize::MAX));
    }

    #[test]
    fn to_usize_rejects_negative() {
        assert_eq!(to_usize(-1), Err(CastError::Negative));
        assert_eq!(to_usize(i128::MIN), Err(CastError::Negative));
    }

    #[test]
    fn to_usize_rejects_overflow() {
        // usize is at least 32 bits; overflow only on 64-bit targets.
        if usize::MAX < u64::MAX as usize {
            // 32-bit target: i128 value above 2^32-1 overflows.
            assert_eq!(to_usize(usize::MAX as i128 + 1), Err(CastError::Overflow));
        }
        assert_eq!(to_usize(i128::MAX), Err(CastError::Overflow));
    }

    // ── Free-function: to_u128 ────────────────────────────────────────────

    #[test]
    fn to_u128_accepts_non_negative() {
        assert_eq!(to_u128(0), Ok(0u128));
        assert_eq!(to_u128(1), Ok(1u128));
        assert_eq!(to_u128(i128::MAX), Ok(i128::MAX as u128));
    }

    #[test]
    fn to_u128_rejects_negative() {
        assert_eq!(to_u128(-1), Err(CastError::Negative));
        assert_eq!(to_u128(i128::MIN), Err(CastError::Negative));
    }

    // ── Free-function: u128_to_i128 ───────────────────────────────────────

    #[test]
    fn u128_to_i128_accepts_in_range() {
        assert_eq!(u128_to_i128(0), Ok(0i128));
        assert_eq!(u128_to_i128(1), Ok(1i128));
        assert_eq!(u128_to_i128(i128::MAX as u128), Ok(i128::MAX));
    }

    #[test]
    fn u128_to_i128_rejects_overflow() {
        assert_eq!(u128_to_i128(i128::MAX as u128 + 1), Err(CastError::Overflow));
        assert_eq!(u128_to_i128(u128::MAX), Err(CastError::Overflow));
    }

    // ── Free-function: u64_to_i128 ────────────────────────────────────────

    #[test]
    fn u64_to_i128_widens() {
        assert_eq!(u64_to_i128(0), 0i128);
        assert_eq!(u64_to_i128(1), 1i128);
        assert_eq!(u64_to_i128(u64::MAX), u64::MAX as i128);
    }

    // ── Free-function: u128_to_u64 ────────────────────────────────────────

    #[test]
    fn u128_to_u64_accepts_in_range() {
        assert_eq!(u128_to_u64(0), Ok(0u64));
        assert_eq!(u128_to_u64(1), Ok(1u64));
        assert_eq!(u128_to_u64(u64::MAX as u128), Ok(u64::MAX));
    }

    #[test]
    fn u128_to_u64_rejects_overflow() {
        assert_eq!(u128_to_u64(u64::MAX as u128 + 1), Err(CastError::Overflow));
        assert_eq!(u128_to_u64(u128::MAX), Err(CastError::Overflow));
    }

    // ── Free-function: u64_to_u128 ────────────────────────────────────────

    #[test]
    fn u64_to_u128_widens() {
        assert_eq!(u64_to_u128(0), 0u128);
        assert_eq!(u64_to_u128(1), 1u128);
        assert_eq!(u64_to_u128(u64::MAX), u64::MAX as u128);
    }

    // ── SafeCast trait: i128 ──────────────────────────────────────────────

    #[test]
    fn safe_cast_i128_to_u64_ok() {
        let x: i128 = 42;
        assert_eq!(x.safe_into_u64(), Ok(42u64));
        assert_eq!((0i128).safe_into_u64(), Ok(0u64));
        assert_eq!((u64::MAX as i128).safe_into_u64(), Ok(u64::MAX));
    }

    #[test]
    fn safe_cast_i128_to_u64_negative() {
        assert_eq!((-1i128).safe_into_u64(), Err(CastError::Negative));
        assert_eq!(i128::MIN.safe_into_u64(), Err(CastError::Negative));
    }

    #[test]
    fn safe_cast_i128_to_u64_overflow() {
        assert_eq!((u64::MAX as i128 + 1).safe_into_u64(), Err(CastError::Overflow));
    }

    #[test]
    fn safe_cast_i128_to_u128_ok() {
        assert_eq!((0i128).safe_into_u128(), Ok(0u128));
        assert_eq!((i128::MAX).safe_into_u128(), Ok(i128::MAX as u128));
    }

    #[test]
    fn safe_cast_i128_to_u128_negative() {
        assert_eq!((-1i128).safe_into_u128(), Err(CastError::Negative));
    }

    #[test]
    fn safe_cast_i128_to_i128_identity() {
        assert_eq!((42i128).safe_into_i128(), Ok(42i128));
        assert_eq!(i128::MIN.safe_into_i128(), Ok(i128::MIN));
        assert_eq!(i128::MAX.safe_into_i128(), Ok(i128::MAX));
    }

    #[test]
    fn safe_cast_i128_to_u32_ok() {
        assert_eq!((0i128).safe_into_u32(), Ok(0u32));
        assert_eq!((i128::from(u32::MAX)).safe_into_u32(), Ok(u32::MAX));
    }

    #[test]
    fn safe_cast_i128_to_u32_negative() {
        assert_eq!((-1i128).safe_into_u32(), Err(CastError::Negative));
    }

    #[test]
    fn safe_cast_i128_to_u32_overflow() {
        assert_eq!((i128::from(u32::MAX) + 1).safe_into_u32(), Err(CastError::Overflow));
    }

    // ── SafeCast trait: u128 ──────────────────────────────────────────────

    #[test]
    fn safe_cast_u128_to_u64_ok() {
        assert_eq!((0u128).safe_into_u64(), Ok(0u64));
        assert_eq!((u64::MAX as u128).safe_into_u64(), Ok(u64::MAX));
    }

    #[test]
    fn safe_cast_u128_to_u64_overflow() {
        assert_eq!((u64::MAX as u128 + 1).safe_into_u64(), Err(CastError::Overflow));
        assert_eq!(u128::MAX.safe_into_u64(), Err(CastError::Overflow));
    }

    #[test]
    fn safe_cast_u128_identity() {
        assert_eq!((42u128).safe_into_u128(), Ok(42u128));
        assert_eq!(u128::MAX.safe_into_u128(), Ok(u128::MAX));
    }

    #[test]
    fn safe_cast_u128_to_i128_ok() {
        assert_eq!((0u128).safe_into_i128(), Ok(0i128));
        assert_eq!((i128::MAX as u128).safe_into_i128(), Ok(i128::MAX));
    }

    #[test]
    fn safe_cast_u128_to_i128_overflow() {
        assert_eq!((i128::MAX as u128 + 1).safe_into_i128(), Err(CastError::Overflow));
        assert_eq!(u128::MAX.safe_into_i128(), Err(CastError::Overflow));
    }

    #[test]
    fn safe_cast_u128_to_u32_ok() {
        assert_eq!((0u128).safe_into_u32(), Ok(0u32));
        assert_eq!((u32::MAX as u128).safe_into_u32(), Ok(u32::MAX));
    }

    #[test]
    fn safe_cast_u128_to_u32_overflow() {
        assert_eq!((u32::MAX as u128 + 1).safe_into_u32(), Err(CastError::Overflow));
    }

    // ── SafeCast trait: u64 ───────────────────────────────────────────────

    #[test]
    fn safe_cast_u64_identity() {
        assert_eq!((42u64).safe_into_u64(), Ok(42u64));
        assert_eq!(u64::MAX.safe_into_u64(), Ok(u64::MAX));
    }

    #[test]
    fn safe_cast_u64_to_u128_ok() {
        assert_eq!((0u64).safe_into_u128(), Ok(0u128));
        assert_eq!(u64::MAX.safe_into_u128(), Ok(u64::MAX as u128));
    }

    #[test]
    fn safe_cast_u64_to_i128_ok() {
        assert_eq!((0u64).safe_into_i128(), Ok(0i128));
        assert_eq!(u64::MAX.safe_into_i128(), Ok(u64::MAX as i128));
    }

    #[test]
    fn safe_cast_u64_to_u32_ok() {
        assert_eq!((0u64).safe_into_u32(), Ok(0u32));
        assert_eq!((u32::MAX as u64).safe_into_u32(), Ok(u32::MAX));
    }

    #[test]
    fn safe_cast_u64_to_u32_overflow() {
        assert_eq!((u32::MAX as u64 + 1).safe_into_u32(), Err(CastError::Overflow));
        assert_eq!(u64::MAX.safe_into_u32(), Err(CastError::Overflow));
    }

    // ── SafeCast trait: u32 ───────────────────────────────────────────────

    #[test]
    fn safe_cast_u32_widens() {
        let v: u32 = 1_000;
        assert_eq!(v.safe_into_u64(), Ok(1_000u64));
        assert_eq!(v.safe_into_u128(), Ok(1_000u128));
        assert_eq!(v.safe_into_i128(), Ok(1_000i128));
        assert_eq!(v.safe_into_u32(), Ok(1_000u32));
    }

    #[test]
    fn safe_cast_u32_max_widens() {
        assert_eq!(u32::MAX.safe_into_u64(), Ok(u64::from(u32::MAX)));
        assert_eq!(u32::MAX.safe_into_u128(), Ok(u128::from(u32::MAX)));
        assert_eq!(u32::MAX.safe_into_i128(), Ok(i128::from(u32::MAX)));
    }

    // ── Proptest: boundary coverage ───────────────────────────────────────

    proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig::with_cases(512))]

        /// Any non-negative `i128` up to `u64::MAX` round-trips via `safe_into_u64`.
        #[test]
        fn prop_i128_to_u64_roundtrip(v in 0i128..=(u64::MAX as i128)) {
            let u = v.safe_into_u64().expect("non-negative in-range must succeed");
            prop_assert_eq!(i128::from(u), v);
        }

        /// Any negative `i128` is rejected by `safe_into_u64`.
        #[test]
        fn prop_i128_negative_rejected_by_to_u64(v in i128::MIN..0i128) {
            prop_assert_eq!(v.safe_into_u64(), Err(CastError::Negative));
        }

        /// Any `i128` above `u64::MAX` is rejected by `safe_into_u64`.
        #[test]
        fn prop_i128_overflow_rejected_by_to_u64(v in (u64::MAX as i128 + 1)..=i128::MAX) {
            prop_assert_eq!(v.safe_into_u64(), Err(CastError::Overflow));
        }

        /// Any non-negative `i128` round-trips via `safe_into_u128`.
        #[test]
        fn prop_i128_to_u128_roundtrip(v in 0i128..=i128::MAX) {
            let u = v.safe_into_u128().expect("non-negative must succeed");
            prop_assert_eq!(u as i128, v);
        }

        /// Any negative `i128` is rejected by `safe_into_u128`.
        #[test]
        fn prop_i128_negative_rejected_by_to_u128(v in i128::MIN..0i128) {
            prop_assert_eq!(v.safe_into_u128(), Err(CastError::Negative));
        }

        /// Any `u128` up to `i128::MAX` round-trips via `safe_into_i128`.
        #[test]
        fn prop_u128_to_i128_roundtrip(v in 0u128..=(i128::MAX as u128)) {
            let i = v.safe_into_i128().expect("in-range must succeed");
            prop_assert!(i >= 0);
            prop_assert_eq!(i as u128, v);
        }

        /// Any `u128` above `i128::MAX` is rejected by `safe_into_i128`.
        #[test]
        fn prop_u128_overflow_rejected_by_to_i128(v in (i128::MAX as u128 + 1)..=u128::MAX) {
            prop_assert_eq!(v.safe_into_i128(), Err(CastError::Overflow));
        }

        /// A `u64` always widens losslessly to `u128` and back via `u128_to_u64`.
        #[test]
        fn prop_u64_roundtrip_through_u128(v in any::<u64>()) {
            let wide = v.safe_into_u128().expect("u64 always fits u128");
            let back = wide.safe_into_u64().expect("original u64 fits back");
            prop_assert_eq!(back, v);
        }

        /// A `u64` always widens losslessly to `i128`.
        #[test]
        fn prop_u64_to_i128_no_overflow(v in any::<u64>()) {
            let i = v.safe_into_i128().expect("u64 always fits i128");
            prop_assert!(i >= 0);
            prop_assert_eq!(i as u64, v);
        }

        /// Any `i128` in `[0, u32::MAX]` safely narrows to `u32`.
        #[test]
        fn prop_i128_to_u32_roundtrip(v in 0i128..=(i128::from(u32::MAX))) {
            let u = v.safe_into_u32().expect("in-range must succeed");
            prop_assert_eq!(i128::from(u), v);
        }

        /// Boundary values for `u32`: 0 and u32::MAX must succeed.
        #[test]
        fn prop_u32_boundary_safe_cast(v in proptest::sample::select(vec![0i128, i128::from(u32::MAX)])) {
            prop_assert!(v.safe_into_u32().is_ok());
        }

        /// `to_u64` and `SafeCast::safe_into_u64` agree for all i128 inputs.
        #[test]
        fn prop_free_fn_and_trait_agree_i128_to_u64(v in any::<i128>()) {
            prop_assert_eq!(to_u64(v), v.safe_into_u64());
        }

        /// `to_u128` and `SafeCast::safe_into_u128` agree for all i128 inputs.
        #[test]
        fn prop_free_fn_and_trait_agree_i128_to_u128(v in any::<i128>()) {
            prop_assert_eq!(to_u128(v), v.safe_into_u128());
        }
    }
}
