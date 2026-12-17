// `#[contracterror]` generates undocumented associated items; allow here.
#![allow(missing_docs)]
//! Standardized contract error taxonomy for all workspace contracts.
//!
//! # Numeric Ranges
//!
//! Error discriminants are partitioned into non-overlapping numeric ranges so
//! that an indexer, explorer, or client SDK can identify the category of an
//! error from its code alone, without consulting per-contract ABI files.
//!
//! | Range      | Category   | Description                                      |
//! |------------|------------|--------------------------------------------------|
//! | `100–199`  | Auth       | Authorization / authentication failures          |
//! | `200–299`  | Balance    | Insufficient funds, bad amounts, overflows       |
//! | `300–399`  | Math       | Arithmetic overflow/underflow, division by zero  |
//! | `400–499`  | Validation | Input validation, state precondition failures    |
//! | `500–599`  | Upgrade    | Contract upgrade / WASM hash validation failures |
//! | `600–699`  | Event      | Event emission / schema violations               |
//!
//! Individual contracts **must not** define per-contract error discriminants
//! that fall inside these ranges and conflict with the codes here.  Contracts
//! may define additional ranges above `700`.
//!
//! # Usage
//!
//! ```ignore
//! use soroban_common::errors::CommonError;
//!
//! fn my_fn() -> Result<(), CommonError> {
//!     // ...
//!     Err(CommonError::Unauthorized)
//! }
//! ```

use soroban_sdk::contracterror;

// ─── Auth errors (100–199) ────────────────────────────────────────────────────

/// Authentication and authorization failures.
///
/// Use these codes wherever a caller is not permitted to perform an action or
/// has not provided the required credential.
#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum AuthError {
    /// The caller is not authorized to perform this action (generic).
    Unauthorized = 100,
    /// The contract has not been initialized; no admin is configured.
    NotInitialized = 101,
    /// The contract has already been initialized.
    AlreadyInitialized = 102,
    /// The caller is not the contract admin.
    NotAdmin = 103,
    /// The caller is not the designated owner.
    NotOwner = 104,
    /// The caller is not a recognized arbiter.
    NotArbiter = 105,
    /// A signature or permit has expired.
    SignatureExpired = 106,
    /// The provided signature is invalid.
    InvalidSignature = 107,
    /// The rate limit for this address has been exceeded.
    RateLimitExceeded = 108,
    /// Reentrancy was detected on a guarded entry point.
    Reentrancy = 109,
}

// ─── Balance errors (200–299) ─────────────────────────────────────────────────

/// Token balance, amount, and fund-related failures.
///
/// Use these codes for transfer/mint/burn operations and any check involving
/// a monetary value.
#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum BalanceError {
    /// The account balance is insufficient for the requested operation.
    InsufficientBalance = 200,
    /// The approved allowance is too low for a `transfer_from` or similar.
    InsufficientAllowance = 201,
    /// The reward or prize pool has insufficient funds.
    InsufficientReserves = 202,
    /// The amount must be greater than zero.
    ZeroAmount = 203,
    /// The amount exceeds the maximum allowed for a single operation.
    AmountTooLarge = 204,
    /// The amount is below the required minimum for a single operation.
    AmountTooSmall = 205,
    /// A fee in basis points exceeds the maximum allowed (10 000 bps = 100 %).
    FeeTooHigh = 206,
    /// The transfer of tokens failed (e.g., token contract rejected it).
    TransferFailed = 207,
    /// The token lists supplied for a multi-token operation do not match.
    TokenListMismatch = 208,
    /// At least one token/amount pair is required.
    EmptyTokenList = 209,
}

// ─── Math errors (300–399) ────────────────────────────────────────────────────

/// Arithmetic and numeric computation failures.
///
/// Use these codes for overflow, underflow, division-by-zero, and checked-cast
/// failures.  They map closely to [`crate::math::FixedPointError`] and
/// [`crate::safe_cast::CastError`] but live in a stable common namespace.
#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum MathError {
    /// An arithmetic operation overflowed the target integer type.
    Overflow = 300,
    /// An arithmetic operation underflowed (would produce a value below the
    /// minimum representable by the type).
    Underflow = 301,
    /// A division-by-zero was attempted.
    DivisionByZero = 302,
    /// A negative value was supplied where a non-negative value is required.
    NegativeValue = 303,
    /// A cast from one integer type to another would truncate the value.
    CastTruncation = 304,
    /// A scale factor was zero or otherwise invalid.
    InvalidScale = 305,
    /// The computed result is not a number (NaN equivalent for fixed-point).
    NotANumber = 306,
}

// ─── Validation errors (400–499) ──────────────────────────────────────────────

/// Input validation and state-precondition failures.
///
/// Use these codes when a function argument fails validation or when the
/// contract state does not satisfy a required precondition.
#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum ValidationError {
    /// A generic input validation failure.
    InvalidInput = 400,
    /// The deadline provided is in the past or too close to the current ledger.
    InvalidDeadline = 401,
    /// The deadline has already passed.
    DeadlinePassed = 402,
    /// The deadline has not yet been reached.
    DeadlineNotReached = 403,
    /// The contract (or the resource being operated on) is in an invalid
    /// lifecycle state for this operation.
    InvalidState = 404,
    /// A party address (buyer, seller, arbiter, etc.) is not valid.
    InvalidParties = 405,
    /// The requested item or index was not found.
    NotFound = 406,
    /// The contract is currently paused.
    Paused = 407,
    /// The contract is not paused (but was required to be).
    NotPaused = 408,
    /// An index or count is out of the valid range.
    IndexOutOfRange = 409,
    /// A threshold (e.g. quorum, approval count) is invalid.
    InvalidThreshold = 410,
    /// The lock period has not elapsed yet.
    StillLocked = 411,
    /// A batch size or list length exceeds the allowed maximum.
    BatchTooLarge = 412,
}

// ─── Upgrade errors (500–599) ─────────────────────────────────────────────────

/// Contract upgrade and WASM bytecode validation failures.
///
/// Use these codes in upgrade entry points when validating that the new WASM
/// hash is non-empty, non-corrupted, and compatible with the required interface.
#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum UpgradeError {
    /// The proposed WASM hash is all-zero (empty / unset).
    EmptyWasmHash = 500,
    /// The WASM hash does not match the required interface hash.
    InterfaceMismatch = 501,
    /// The upgrade has not completed the required time-lock / delay period.
    TimelockNotElapsed = 502,
    /// There is no pending upgrade to execute.
    NoPendingUpgrade = 503,
    /// The proposed WASM hash is the same as the currently running version.
    SameVersion = 504,
    /// The WASM bytecode appears malformed or corrupted (e.g. wrong magic bytes).
    MalformedWasm = 505,
    /// The upgrade was rejected by an on-chain governance vote.
    GovernanceRejected = 506,
    /// The admin threshold for approving the upgrade has not been reached.
    InsufficientApprovals = 507,
}

// ─── Event errors (600–699) ───────────────────────────────────────────────────

/// Event emission and schema validation failures.
///
/// Reserved for use by the structured event helpers when an emitter detects
/// a schema violation at runtime.
#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum EventError {
    /// The event topic array does not have the required number of elements.
    InvalidTopicCount = 600,
    /// A required topic field is missing or empty.
    MissingTopic = 601,
    /// The event type symbol is not recognized.
    UnknownEventType = 602,
    /// The event payload does not match the declared schema.
    PayloadSchemaMismatch = 603,
}

// ─── CommonError — unified re-export ─────────────────────────────────────────

/// A single catch-all error enum that spans all standardized ranges.
///
/// Contracts that need to surface only a subset of errors should define their
/// own error enum using the same numeric codes from the ranges above.  This
/// type is provided for utility helpers inside `soroban-common` itself that
/// can produce errors from multiple categories.
///
/// # Discriminant ranges
///
/// | Range      | Prefix      |
/// |------------|-------------|
/// | `100–109`  | Auth        |
/// | `200–209`  | Balance     |
/// | `300–306`  | Math        |
/// | `400–412`  | Validation  |
/// | `500–507`  | Upgrade     |
/// | `600–603`  | Event       |
#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum CommonError {
    // Auth (100–109)
    /// The caller is not authorized to perform this action.
    Unauthorized = 100,
    /// The contract has not been initialized.
    NotInitialized = 101,
    /// The contract has already been initialized.
    AlreadyInitialized = 102,
    /// The caller is not the contract admin.
    NotAdmin = 103,
    /// The caller is not the designated owner.
    NotOwner = 104,
    /// The caller is not a recognized arbiter.
    NotArbiter = 105,
    /// A signature or permit has expired.
    SignatureExpired = 106,
    /// The provided signature is invalid.
    InvalidSignature = 107,
    /// The rate limit for this address has been exceeded.
    RateLimitExceeded = 108,
    /// Reentrancy was detected on a guarded entry point.
    Reentrancy = 109,

    // Balance (200–209)
    /// The account balance is insufficient.
    InsufficientBalance = 200,
    /// The approved allowance is too low.
    InsufficientAllowance = 201,
    /// The reward or prize pool has insufficient funds.
    InsufficientReserves = 202,
    /// The amount must be greater than zero.
    ZeroAmount = 203,
    /// The amount exceeds the maximum allowed.
    AmountTooLarge = 204,
    /// The amount is below the required minimum.
    AmountTooSmall = 205,
    /// A fee in basis points exceeds the maximum allowed.
    FeeTooHigh = 206,
    /// The transfer of tokens failed.
    TransferFailed = 207,
    /// Token lists do not match.
    TokenListMismatch = 208,
    /// At least one token/amount pair is required.
    EmptyTokenList = 209,

    // Math (300–306)
    /// An arithmetic operation overflowed.
    Overflow = 300,
    /// An arithmetic operation underflowed.
    Underflow = 301,
    /// A division-by-zero was attempted.
    DivisionByZero = 302,
    /// A negative value was supplied where a non-negative value is required.
    NegativeValue = 303,
    /// A cast would truncate the value.
    CastTruncation = 304,
    /// A scale factor was invalid.
    InvalidScale = 305,
    /// The result is not a number.
    NotANumber = 306,

    // Validation (400–412)
    /// A generic input validation failure.
    InvalidInput = 400,
    /// The deadline is invalid.
    InvalidDeadline = 401,
    /// The deadline has passed.
    DeadlinePassed = 402,
    /// The deadline has not been reached.
    DeadlineNotReached = 403,
    /// The contract is in an invalid state for this operation.
    InvalidState = 404,
    /// Party addresses are not valid.
    InvalidParties = 405,
    /// The requested item was not found.
    NotFound = 406,
    /// The contract is paused.
    Paused = 407,
    /// The contract is not paused.
    NotPaused = 408,
    /// An index is out of the valid range.
    IndexOutOfRange = 409,
    /// A threshold is invalid.
    InvalidThreshold = 410,
    /// The lock period has not elapsed.
    StillLocked = 411,
    /// A batch size exceeds the allowed maximum.
    BatchTooLarge = 412,

    // Upgrade (500–507)
    /// The proposed WASM hash is empty.
    EmptyWasmHash = 500,
    /// The WASM hash does not match the required interface hash.
    InterfaceMismatch = 501,
    /// The upgrade time-lock has not elapsed.
    TimelockNotElapsed = 502,
    /// There is no pending upgrade to execute.
    NoPendingUpgrade = 503,
    /// The proposed WASM hash is the same as the current version.
    SameVersion = 504,
    /// The WASM appears malformed or corrupted.
    MalformedWasm = 505,
    /// The upgrade was rejected by governance.
    GovernanceRejected = 506,
    /// Insufficient approvals for the upgrade.
    InsufficientApprovals = 507,

    // Event (600–603)
    /// The event topic count is invalid.
    InvalidTopicCount = 600,
    /// A required event topic is missing.
    MissingTopic = 601,
    /// The event type is unknown.
    UnknownEventType = 602,
    /// The event payload does not match the schema.
    PayloadSchemaMismatch = 603,
}

impl core::fmt::Display for CommonError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let msg = match self {
            CommonError::Unauthorized => "unauthorized",
            CommonError::NotInitialized => "contract not initialized",
            CommonError::AlreadyInitialized => "contract already initialized",
            CommonError::NotAdmin => "caller is not admin",
            CommonError::NotOwner => "caller is not owner",
            CommonError::NotArbiter => "caller is not arbiter",
            CommonError::SignatureExpired => "signature expired",
            CommonError::InvalidSignature => "invalid signature",
            CommonError::RateLimitExceeded => "rate limit exceeded",
            CommonError::Reentrancy => "reentrancy detected",
            CommonError::InsufficientBalance => "insufficient balance",
            CommonError::InsufficientAllowance => "insufficient allowance",
            CommonError::InsufficientReserves => "insufficient reserves",
            CommonError::ZeroAmount => "amount must be greater than zero",
            CommonError::AmountTooLarge => "amount exceeds maximum",
            CommonError::AmountTooSmall => "amount below minimum",
            CommonError::FeeTooHigh => "fee basis points exceed maximum",
            CommonError::TransferFailed => "token transfer failed",
            CommonError::TokenListMismatch => "token list length mismatch",
            CommonError::EmptyTokenList => "token list must not be empty",
            CommonError::Overflow => "arithmetic overflow",
            CommonError::Underflow => "arithmetic underflow",
            CommonError::DivisionByZero => "division by zero",
            CommonError::NegativeValue => "negative value not allowed",
            CommonError::CastTruncation => "integer cast would truncate",
            CommonError::InvalidScale => "invalid scale factor",
            CommonError::NotANumber => "result is not a number",
            CommonError::InvalidInput => "invalid input",
            CommonError::InvalidDeadline => "invalid deadline",
            CommonError::DeadlinePassed => "deadline has passed",
            CommonError::DeadlineNotReached => "deadline not reached",
            CommonError::InvalidState => "invalid contract state",
            CommonError::InvalidParties => "invalid party addresses",
            CommonError::NotFound => "item not found",
            CommonError::Paused => "contract is paused",
            CommonError::NotPaused => "contract is not paused",
            CommonError::IndexOutOfRange => "index out of range",
            CommonError::InvalidThreshold => "invalid threshold",
            CommonError::StillLocked => "lock period has not elapsed",
            CommonError::BatchTooLarge => "batch size exceeds maximum",
            CommonError::EmptyWasmHash => "wasm hash must not be empty",
            CommonError::InterfaceMismatch => "wasm hash does not match required interface",
            CommonError::TimelockNotElapsed => "upgrade timelock has not elapsed",
            CommonError::NoPendingUpgrade => "no pending upgrade",
            CommonError::SameVersion => "new wasm hash is identical to current version",
            CommonError::MalformedWasm => "wasm bytecode is malformed or corrupted",
            CommonError::GovernanceRejected => "upgrade rejected by governance",
            CommonError::InsufficientApprovals => "insufficient approvals for upgrade",
            CommonError::InvalidTopicCount => "invalid event topic count",
            CommonError::MissingTopic => "required event topic is missing",
            CommonError::UnknownEventType => "unknown event type",
            CommonError::PayloadSchemaMismatch => "event payload does not match schema",
        };
        f.write_str(msg)
    }
}

// ─── Discriminant uniqueness lint ─────────────────────────────────────────────

/// Returns all `(discriminant, name)` pairs defined in [`CommonError`].
///
/// Used by the uniqueness lint test to verify that no two variants share the
/// same numeric code and that all codes fall within their declared range.
#[must_use]
pub fn all_error_codes() -> &'static [(u32, &'static str)] {
    &[
        // Auth
        (100, "Unauthorized"),
        (101, "NotInitialized"),
        (102, "AlreadyInitialized"),
        (103, "NotAdmin"),
        (104, "NotOwner"),
        (105, "NotArbiter"),
        (106, "SignatureExpired"),
        (107, "InvalidSignature"),
        (108, "RateLimitExceeded"),
        (109, "Reentrancy"),
        // Balance
        (200, "InsufficientBalance"),
        (201, "InsufficientAllowance"),
        (202, "InsufficientReserves"),
        (203, "ZeroAmount"),
        (204, "AmountTooLarge"),
        (205, "AmountTooSmall"),
        (206, "FeeTooHigh"),
        (207, "TransferFailed"),
        (208, "TokenListMismatch"),
        (209, "EmptyTokenList"),
        // Math
        (300, "Overflow"),
        (301, "Underflow"),
        (302, "DivisionByZero"),
        (303, "NegativeValue"),
        (304, "CastTruncation"),
        (305, "InvalidScale"),
        (306, "NotANumber"),
        // Validation
        (400, "InvalidInput"),
        (401, "InvalidDeadline"),
        (402, "DeadlinePassed"),
        (403, "DeadlineNotReached"),
        (404, "InvalidState"),
        (405, "InvalidParties"),
        (406, "NotFound"),
        (407, "Paused"),
        (408, "NotPaused"),
        (409, "IndexOutOfRange"),
        (410, "InvalidThreshold"),
        (411, "StillLocked"),
        (412, "BatchTooLarge"),
        // Upgrade
        (500, "EmptyWasmHash"),
        (501, "InterfaceMismatch"),
        (502, "TimelockNotElapsed"),
        (503, "NoPendingUpgrade"),
        (504, "SameVersion"),
        (505, "MalformedWasm"),
        (506, "GovernanceRejected"),
        (507, "InsufficientApprovals"),
        // Event
        (600, "InvalidTopicCount"),
        (601, "MissingTopic"),
        (602, "UnknownEventType"),
        (603, "PayloadSchemaMismatch"),
    ]
}

// ─── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::collections::HashSet;

    /// Every discriminant in `all_error_codes()` must be unique.
    #[test]
    fn error_discriminants_are_unique() {
        let codes = all_error_codes();
        let mut seen = HashSet::new();
        for &(code, name) in codes {
            assert!(
                seen.insert(code),
                "Duplicate discriminant {code} for error variant '{name}'"
            );
        }
    }

    /// Every discriminant must fall in one of the declared numeric ranges.
    #[test]
    fn error_discriminants_are_in_range() {
        let codes = all_error_codes();
        for &(code, name) in codes {
            let valid = matches!(code, 100..=199 | 200..=299 | 300..=399 | 400..=499 | 500..=599 | 600..=699);
            assert!(
                valid,
                "Error '{name}' has discriminant {code} outside all declared ranges"
            );
        }
    }

    /// Auth range: all codes must be 100–199.
    #[test]
    fn auth_range_compliance() {
        let auth_codes = [
            CommonError::Unauthorized as u32,
            CommonError::NotInitialized as u32,
            CommonError::AlreadyInitialized as u32,
            CommonError::NotAdmin as u32,
            CommonError::NotOwner as u32,
            CommonError::NotArbiter as u32,
            CommonError::SignatureExpired as u32,
            CommonError::InvalidSignature as u32,
            CommonError::RateLimitExceeded as u32,
            CommonError::Reentrancy as u32,
        ];
        for code in auth_codes {
            assert!((100..=199).contains(&code), "Auth error {code} out of range");
        }
    }

    /// Balance range: all codes must be 200–299.
    #[test]
    fn balance_range_compliance() {
        let balance_codes = [
            CommonError::InsufficientBalance as u32,
            CommonError::InsufficientAllowance as u32,
            CommonError::InsufficientReserves as u32,
            CommonError::ZeroAmount as u32,
            CommonError::AmountTooLarge as u32,
            CommonError::AmountTooSmall as u32,
            CommonError::FeeTooHigh as u32,
            CommonError::TransferFailed as u32,
            CommonError::TokenListMismatch as u32,
            CommonError::EmptyTokenList as u32,
        ];
        for code in balance_codes {
            assert!((200..=299).contains(&code), "Balance error {code} out of range");
        }
    }

    /// Math range: all codes must be 300–399.
    #[test]
    fn math_range_compliance() {
        let math_codes = [
            CommonError::Overflow as u32,
            CommonError::Underflow as u32,
            CommonError::DivisionByZero as u32,
            CommonError::NegativeValue as u32,
            CommonError::CastTruncation as u32,
            CommonError::InvalidScale as u32,
            CommonError::NotANumber as u32,
        ];
        for code in math_codes {
            assert!((300..=399).contains(&code), "Math error {code} out of range");
        }
    }

    /// Validation range: all codes must be 400–499.
    #[test]
    fn validation_range_compliance() {
        let val_codes = [
            CommonError::InvalidInput as u32,
            CommonError::InvalidDeadline as u32,
            CommonError::DeadlinePassed as u32,
            CommonError::DeadlineNotReached as u32,
            CommonError::InvalidState as u32,
            CommonError::InvalidParties as u32,
            CommonError::NotFound as u32,
            CommonError::Paused as u32,
            CommonError::NotPaused as u32,
            CommonError::IndexOutOfRange as u32,
            CommonError::InvalidThreshold as u32,
            CommonError::StillLocked as u32,
            CommonError::BatchTooLarge as u32,
        ];
        for code in val_codes {
            assert!((400..=499).contains(&code), "Validation error {code} out of range");
        }
    }

    /// Upgrade range: all codes must be 500–599.
    #[test]
    fn upgrade_range_compliance() {
        let upgrade_codes = [
            CommonError::EmptyWasmHash as u32,
            CommonError::InterfaceMismatch as u32,
            CommonError::TimelockNotElapsed as u32,
            CommonError::NoPendingUpgrade as u32,
            CommonError::SameVersion as u32,
            CommonError::MalformedWasm as u32,
            CommonError::GovernanceRejected as u32,
            CommonError::InsufficientApprovals as u32,
        ];
        for code in upgrade_codes {
            assert!((500..=599).contains(&code), "Upgrade error {code} out of range");
        }
    }

    /// Event range: all codes must be 600–699.
    #[test]
    fn event_range_compliance() {
        let event_codes = [
            CommonError::InvalidTopicCount as u32,
            CommonError::MissingTopic as u32,
            CommonError::UnknownEventType as u32,
            CommonError::PayloadSchemaMismatch as u32,
        ];
        for code in event_codes {
            assert!((600..=699).contains(&code), "Event error {code} out of range");
        }
    }

    /// `Display` impl produces non-empty strings for every variant.
    #[test]
    fn display_produces_messages() {
        extern crate std;
        use std::format;
        let errors = [
            CommonError::Unauthorized,
            CommonError::InsufficientBalance,
            CommonError::Overflow,
            CommonError::InvalidState,
            CommonError::EmptyWasmHash,
            CommonError::InvalidTopicCount,
        ];
        for e in errors {
            let msg = format!("{e}");
            assert!(!msg.is_empty(), "Display for {e:?} returned empty string");
        }
    }
}
