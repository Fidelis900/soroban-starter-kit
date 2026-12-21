#![no_std]
#![deny(missing_docs)]
//! Shared helpers for the Soroban contract templates.
//!
//! Provides admin-storage helpers, TTL/lifetime constants, deadline validation,
//! basis-point fee calculation, commit-reveal hashing, Merkle single- and
//! multi-proof verification ([`merkle`]), the [`AdminKey`] storage key reused
//! across the contract crates, and the audited fixed-point arithmetic helpers
//! ([`math`]) used for checked multiplication, division, and scale conversion.
//!
//! The [`math`] module exposes [`FixedPoint128`] along with the free functions
//! [`mul_div`], [`mul_div_up`], [`mul_div_nearest`], [`to_scale`], and
//! [`from_scale`], all of which perform overflow-checked arithmetic and return
//! [`FixedPointError`] on failure.
//!
//! Additional standardized helpers:
//!
//! - [`errors`] — standardized error taxonomy partitioned into numeric ranges
//!   (`100–199` Auth, `200–299` Balance, `300–399` Math, `400–499` Validation,
//!   `500–599` Upgrade, `600–699` Event) and exported as [`CommonError`].
//! - [`events`] — structured event-emitting helpers enforcing the 3-topic
//!   schema `(CONTRACT_ID, EVENT_TYPE, ENTITY_ID)`.  Use [`emit_event!`] for
//!   ergonomic emission at call sites.
//! - [`pausable`] — unified pause flag storage, events, and guard enforcement.
//! - [`safe_cast`] — checked integer casts returning [`CastError`] instead of
//!   silently truncating.  Also provides the [`SafeCast`] trait for
//!   `.safe_into_u64()`, `.safe_into_u128()`, etc.
//! - [`time`] — ledger/seconds conversion helpers with ceiling rounding.
//! - [`ownable`] — two-step ownership transfer with standard events.
//! - [`reentrancy`] — [`non_reentrant!`] macro and [`NonReentrantLock`] RAII
//!   guard that releases on success, error and panic paths.
//! - [`access_control`] — role-based access control (`Admin`, `Minter`,
//!   `Pauser`, `Auditor`, …) with governance-safe role renunciation.
//! - [`compact_key`] — single-byte-discriminant storage keys with
//!   backwards-compatible migration from legacy enum keys.
//! - [`archival`] — archived persistent entry inspection and restoration
//!   helpers.
//! - [`temp_storage`] — `env.storage().temporary()` helpers for ephemeral
//!   nonces, locks and session keys, with the rent-savings rationale.
//! - [`ttl`] — [`extend_instance_ttl`], the instance-storage TTL bump called
//!   from every state-mutating entry point.
//! - [`upgrade`] — WASM hash validation guards for contract upgrades.

#[cfg(test)]
extern crate std;

use soroban_sdk::{Address, Bytes, BytesN, Env, contracttype, crypto::Hash};

#[allow(missing_docs)] // `#[contracterror]` / `#[contracttype]` generate undocumented items
pub mod access_control;
pub mod archival;
pub mod compact_key;
/// Standardized error taxonomy for all workspace contracts.
#[allow(missing_docs)] // `#[contracterror]` generates undocumented items
pub mod errors;
/// Structured event-emitting helpers (3-topic schema: contract_id, event_type, entity_id).
#[allow(missing_docs)] // macro-generated items in this module lack doc comments
pub mod events;
pub mod math;
pub mod merkle;
#[allow(missing_docs)] // `#[contracterror]` generates undocumented items
pub mod reentrancy;
#[allow(missing_docs)] // `#[contracterror]` generates undocumented items
pub mod ownable;
#[allow(missing_docs)] // `#[contracterror]` generates undocumented items
pub mod pausable;
/// Checked numeric conversions.
#[allow(missing_docs)] // `#[contracterror]` generates undocumented items
pub mod safe_cast;
pub mod temp_storage;
pub mod time;
pub mod ttl;
/// Contract upgrade validation helpers.
#[allow(missing_docs)] // `#[contracttype]` generates undocumented items
pub mod upgrade;

pub use math::{
    FixedPoint128, FixedPointError, fixed_sqrt, fixed_sqrt_scaled, from_scale, mul_div, mul_div_nearest, mul_div_up,
    to_scale,
};
pub use merkle::{hash_pair_sorted, verify_merkle_multi_proof, verify_merkle_proof};
pub use ownable::{
    OwnableError, accept_ownership, get_owner, init_owner, transfer_ownership,
};
pub use pausable::{PausableError, is_paused, require_not_paused, set_paused};
pub use safe_cast::{CastError, to_i128, to_u32, to_u64};
pub use temp_storage::{
    TEMP_DEFAULT_TTL, TEMP_LOCK_TTL, TEMP_SESSION_TTL, consume_nonce, extend_temp_ttl, get_temp,
    has_temp, release_lock, remove_temp, set_temp, try_acquire_lock,
};
pub use errors::CommonError;
pub use events::{emit_burn, emit_initialized, emit_mint, emit_paused, emit_transfer, emit_unpaused, emit_upgraded};
pub use safe_cast::{CastError, SafeCast, to_i128, to_u32, to_u64, to_u128, u128_to_i128, u128_to_u64, u64_to_i128, u64_to_u128};
pub use upgrade::{commit_wasm_hash, get_current_wasm_hash, get_interface_hash, set_interface_hash, validate_wasm_hash};
pub use time::{LEDGER_SECONDS, ledgers_to_seconds, seconds_to_ledgers};
pub use access_control::{
    AccessControlError, Role, get_role_admin, grant_role, has_role, init_access_control,
    renounce_admin_permanently, renounce_role, require_role, revoke_role, role_member_count,
    set_role_admin,
};
pub use archival::{EntryStatus, entry_status, restore_persistent, restore_persistent_batch, ttl_remaining};
pub use compact_key::{account_key, compact_tag, get_compat, get_or_migrate, indexed_key, migrate_key, split_tag};
pub use reentrancy::{NonReentrantLock, ReentrancyError, non_reentrant};
pub use ttl::{
    INSTANCE_TTL_EXTEND_TO, INSTANCE_TTL_THRESHOLD, bump_instance_default, extend_instance_ttl,
};

/// Minimum number of ledgers the deadline must be ahead of the current ledger
/// when initializing an escrow. Enforced by the contract; tests must respect
/// this value to avoid generating deadlines the contract would reject.
pub const MIN_DEADLINE_BUFFER: u32 = 10;

/// Storage key for the contract administrator address.
///
/// Used in instance storage to persist the admin [`Address`] across invocations.
///
/// # Examples
///
/// ```ignore
/// use soroban_sdk::{Env, Address};
/// use soroban_common::AdminKey;
///
/// let env = Env::default();
/// let admin_address = Address::generate(&env);
/// env.storage().instance().set(&AdminKey::Admin, &admin_address);
/// ```
pub use admin_key::AdminKey;

// `#[contracttype]` generates an undocumented public associated item; confine
// the missing_docs allowance to this module and re-export `AdminKey` above.
mod admin_key {
    #![allow(missing_docs)]
    use super::contracttype;

    #[contracttype]
    #[derive(Clone)]
    pub enum AdminKey {
        /// Instance-storage slot holding the administrator [`Address`].
        Admin,
    }
}

/// Reads `AdminKey::Admin` from instance storage, panicking if unset.
///
/// # Panics
///
/// Panics with `"admin not set"` if the admin has not been stored yet.
///
/// # Examples
///
/// ```ignore
/// use soroban_sdk::{Env, Address};
/// use soroban_common::{AdminKey, get_admin};
///
/// let env = Env::default();
/// let admin_address = Address::generate(&env);
/// env.storage().instance().set(&AdminKey::Admin, &admin_address);
///
/// let admin: Address = get_admin(&env);
/// assert_eq!(admin, admin_address);
/// ```
#[must_use]
pub fn get_admin(env: &Env) -> Address {
    #[allow(clippy::expect_used)] // intentional panic: contract invariant
    env.storage()
        .instance()
        .get(&AdminKey::Admin)
        .expect("admin not set")
}

/// Reads `AdminKey::Admin` from instance storage, returning `None` if unset.
///
/// # Examples
///
/// ```ignore
/// use soroban_sdk::{Env, Address};
/// use soroban_common::{AdminKey, try_get_admin};
///
/// let env = Env::default();
///
/// // Before setting admin
/// assert_eq!(try_get_admin(&env), None);
///
/// // After setting admin
/// let admin_address = Address::generate(&env);
/// env.storage().instance().set(&AdminKey::Admin, &admin_address);
/// assert_eq!(try_get_admin(&env), Some(admin_address));
/// ```
#[must_use]
pub fn try_get_admin(env: &Env) -> Option<Address> {
    env.storage().instance().get(&AdminKey::Admin)
}

/// Reads a value from instance storage by key, panicking if missing.
///
/// # Panics
///
/// Panics with `"key not found"` if the key does not exist in instance storage.
///
/// # Examples
///
/// ```ignore
/// use soroban_sdk::{contracttype, Env};
/// use soroban_common::get_instance;
///
/// #[contracttype]
/// #[derive(Clone)]
/// enum DataKey {
///     Amount,
/// }
///
/// let env = Env::default();
/// let amount: i128 = 1000;
/// env.storage().instance().set(&DataKey::Amount, &amount);
///
/// let retrieved: i128 = get_instance(&env, &DataKey::Amount);
/// assert_eq!(retrieved, 1000);
/// ```
pub fn get_instance<K, V>(env: &Env, key: &K) -> V
where
    K: soroban_sdk::TryIntoVal<Env, soroban_sdk::Val> + soroban_sdk::IntoVal<Env, soroban_sdk::Val>,
    V: soroban_sdk::TryFromVal<Env, soroban_sdk::Val>,
{
    #[allow(clippy::expect_used)] // intentional panic: contract invariant
    env.storage().instance().get(key).expect("key not found")
}

/// Requires `caller` to be the stored admin and to have authorized the call.
///
/// Compares `caller` against [`get_admin`] and returns the caller-supplied
/// `err` when they differ, so every contract keeps its own error type.
/// On match, `caller.require_auth()` is invoked.
///
/// # Panics
///
/// Panics if no admin has been stored (see [`get_admin`]).
///
/// # Examples
///
/// ```ignore
/// use soroban_common::require_admin;
///
/// pub fn set_fee(env: Env, caller: Address, bps: u32) -> Result<(), MyError> {
///     require_admin(&env, &caller, MyError::Unauthorized)?;
///     // ... privileged logic ...
///     Ok(())
/// }
/// ```
pub fn require_admin<E>(env: &Env, caller: &Address, err: E) -> Result<(), E> {
    if *caller != get_admin(env) {
        return Err(err);
    }
    caller.require_auth();
    Ok(())
}

/// Extends the TTL of instance storage by `extend_to` ledgers if the current
/// TTL is below `threshold`.
///
/// # Examples
///
/// ```ignore
/// use soroban_sdk::Env;
/// use soroban_common::extend_ttl_instance;
///
/// let env = Env::default();
/// // Keep instance storage alive for ~30 days if TTL drops below ~7 days.
/// extend_ttl_instance(&env, 120_960, 518_400);
/// ```
pub fn extend_ttl_instance(env: &Env, threshold: u32, extend_to: u32) {
    extend_instance_ttl(env, threshold, extend_to);
}

/// Extends the TTL of a persistent storage entry if the current TTL is below
/// `threshold`.
///
/// # Examples
///
/// ```ignore
/// use soroban_sdk::{contracttype, Env, Address};
/// use soroban_common::extend_ttl_persistent;
///
/// #[contracttype]
/// #[derive(Clone)]
/// enum DataKey {
///     Balance(Address),
/// }
///
/// let env = Env::default();
/// let addr = Address::generate(&env);
/// extend_ttl_persistent(&env, &DataKey::Balance(addr), 120_960, 518_400);
/// ```
pub fn extend_ttl_persistent<K>(env: &Env, key: &K, threshold: u32, extend_to: u32)
where
    K: soroban_sdk::TryIntoVal<Env, soroban_sdk::Val> + soroban_sdk::IntoVal<Env, soroban_sdk::Val>,
{
    env.storage()
        .persistent()
        .extend_ttl(key, threshold, extend_to);
}

/// Ledger threshold for TTL extension (~7 days at `LEDGER_SECONDS` seconds per ledger).
/// When remaining TTL falls below this, storage is extended to `LEDGER_BUMP_AMOUNT`.
pub const LEDGER_LIFETIME_THRESHOLD: u32 = 120_960;

/// Target TTL (in ledgers) after each extension (~30 days at `LEDGER_SECONDS` seconds per ledger).
pub const LEDGER_BUMP_AMOUNT: u32 = 518_400;

/// Generates a `core::fmt::Display` implementation for a `#[contracterror]` enum.
///
/// Soroban contracts are compiled with `#![no_std]`, so `thiserror` (which
/// requires `std`) cannot be used. This macro eliminates the repetitive
/// `match` arms that would otherwise appear in every error module.
///
/// # Usage
///
/// ```ignore
/// use soroban_common::impl_display_error;
///
/// #[contracterror]
/// #[derive(Clone, Copy, Debug)]
/// pub enum MyError {
///     Foo = 1,
///     Bar = 2,
/// }
///
/// impl_display_error!(MyError, Foo => "foo happened", Bar => "bar happened");
/// ```
#[macro_export]
macro_rules! impl_display_error {
    ($err:ty, $($variant:ident => $msg:literal),+ $(,)?) => {
        impl core::fmt::Display for $err {
            fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                match self {
                    $( <$err>::$variant => f.write_str($msg), )+
                }
            }
        }
    };
}

/// Validates that a deadline is sufficiently far in the future.
///
/// Returns `Ok(())` if `deadline >= current_ledger + MIN_DEADLINE_BUFFER`.
/// Returns an error otherwise.
///
/// # Examples
///
/// ```ignore
/// use soroban_common::validate_deadline;
/// use soroban_sdk::Env;
///
/// let env = Env::default();
/// let deadline = env.ledger().sequence() + 10;
/// validate_deadline(&env, deadline)?; // Ok if MIN_DEADLINE_BUFFER <= 10
/// ```
pub fn validate_deadline<E>(env: &Env, deadline: u32) -> Result<(), E>
where
    E: From<()>,
{
    if deadline < env.ledger().sequence() + MIN_DEADLINE_BUFFER {
        Err(E::from(()))
    } else {
        Ok(())
    }
}

// ─── Basis-point fee calculation (#884) ───────────────────────────────────────

/// Basis-point denominator (10 000 = 100 %).
pub const BPS_DENOMINATOR: i128 = 10_000;

/// Compute a fee as `amount * bps / 10_000` with overflow-safe checked
/// arithmetic.
///
/// Returns `Some(fee)` when `bps <= 10_000` and the multiplication does not
/// overflow. Returns `None` if `bps > 10_000` (a fee above 100 % is invalid)
/// or if `amount * bps` would exceed `i128::MAX`.  Division truncates toward
/// zero, matching the existing convention across the codebase.
///
/// # Examples
///
/// ```ignore
/// use soroban_common::apply_bps_fee;
///
/// // 5 % fee on 1_000_000
/// assert_eq!(apply_bps_fee(1_000_000, 500), Some(50_000));
/// // 0 bps → zero fee
/// assert_eq!(apply_bps_fee(1_000_000, 0), Some(0));
/// // 10 000 bps → full amount
/// assert_eq!(apply_bps_fee(1_000_000, 10_000), Some(1_000_000));
/// // Overflow → None
/// assert_eq!(apply_bps_fee(i128::MAX, 10_000), None);
/// // bps above 10 000 → None
/// assert_eq!(apply_bps_fee(1_000_000, 10_001), None);
/// ```
#[must_use]
pub fn apply_bps_fee(amount: i128, bps: u32) -> Option<i128> {
    if bps as i128 > BPS_DENOMINATOR {
        return None;
    }
    mul_div(amount, bps as i128, BPS_DENOMINATOR).ok()
}

/// Compute `amount * bps / denominator`, saturating instead of panicking.
///
/// # Rounding
///
/// Division truncates toward zero (same as [`apply_bps_fee`]).
///
/// # Saturation
///
/// - If `amount * bps` overflows, the product saturates to `i128::MAX` /
///   `i128::MIN` (by sign) before division.
/// - If `denominator == 0`, returns `i128::MAX` / `i128::MIN` by the sign of
///   `amount * bps`, or `0` when the product is zero.
///
/// Existing fee call sites can use `bps_mul_div(amount, bps, BPS_DENOMINATOR)`
/// where saturation is preferred over the `None` returned by [`apply_bps_fee`].
///
/// # Examples
///
/// ```ignore
/// use soroban_common::{bps_mul_div, BPS_DENOMINATOR};
///
/// assert_eq!(bps_mul_div(1_000_000, 250, BPS_DENOMINATOR), 25_000);
/// assert_eq!(bps_mul_div(999, 1, BPS_DENOMINATOR), 0); // truncates
/// assert_eq!(bps_mul_div(i128::MAX, 10_000, 1), i128::MAX); // saturates
/// ```
#[must_use]
pub fn bps_mul_div(amount: i128, bps: u32, denominator: i128) -> i128 {
    let product = amount.saturating_mul(bps as i128);
    if denominator == 0 {
        return match product.signum() {
            1 => i128::MAX,
            -1 => i128::MIN,
            _ => 0,
        };
    }
    product.checked_div(denominator).unwrap_or(i128::MAX)
}

// ─── Commit-reveal hashing helpers (#887) ────────────────────────────────────

/// Build the SHA-256 preimage for a commit-reveal scheme.
///
/// Concatenates `secret` and `salt` into a single `Bytes` buffer suitable for
/// hashing.  Both inputs are 32-byte values (`BytesN<32>`).
///
/// The returned `Hash<32>` is `SHA-256(secret || salt)`.
///
/// # Examples
///
/// ```ignore
/// use soroban_common::commit_hash;
/// use soroban_sdk::{Env, BytesN};
///
/// let env = Env::default();
/// let secret = BytesN::from_array(&env, &[1u8; 32]);
/// let salt = BytesN::from_array(&env, &[2u8; 32]);
/// let hash = commit_hash(&env, &secret, &salt);
/// ```
#[must_use]
pub fn commit_hash(env: &Env, secret: &BytesN<32>, salt: &BytesN<32>) -> Hash<32> {
    let mut preimage = Bytes::new(env);
    preimage.extend_from_array(&secret.to_array());
    preimage.extend_from_array(&salt.to_array());
    env.crypto().sha256(&preimage)
}

/// Build the entropy input for winner selection in a commit-reveal lottery.
///
/// Concatenates `secret`, `salt`, and an arbitrary-length `extra` byte slice
/// into a single buffer and returns its SHA-256 hash.
///
/// # Examples
///
/// ```ignore
/// use soroban_common::entropy_hash;
/// use soroban_sdk::{Env, BytesN};
///
/// let env = Env::default();
/// let secret = BytesN::from_array(&env, &[1u8; 32]);
/// let salt = BytesN::from_array(&env, &[2u8; 32]);
/// let ledger_bytes = 42u32.to_be_bytes();
/// let hash = entropy_hash(&env, &secret, &salt, &ledger_bytes);
/// ```
#[must_use]
pub fn entropy_hash(env: &Env, secret: &BytesN<32>, salt: &BytesN<32>, extra: &[u8]) -> Hash<32> {
    let mut input = Bytes::new(env);
    input.extend_from_array(&secret.to_array());
    input.extend_from_array(&salt.to_array());
    input.append(&Bytes::from_slice(env, extra));
    env.crypto().sha256(&input)
}

/// Derive a deterministic pool index from a 32-byte SHA-256 hash.
///
/// Takes the **last 8 bytes** of `hash` as a big-endian `u64` and reduces it
/// modulo `pool_len`, returning the result as a `u32` index.
///
/// `pool_len` must be greater than zero; the caller is responsible for
/// validating that constraint.
///
/// # Panics
///
/// Panics if `pool_len == 0`.
///
/// # Examples
///
/// ```ignore
/// use soroban_common::entropy_index;
/// use soroban_sdk::{Env, BytesN};
///
/// let env = Env::default();
/// let secret = BytesN::from_array(&env, &[1u8; 32]);
/// let salt = BytesN::from_array(&env, &[2u8; 32]);
/// let hash = soroban_common::commit_hash(&env, &secret, &salt);
/// let idx = entropy_index(&hash, 10); // 0 <= idx < 10
/// ```
#[allow(clippy::indexing_slicing)] // sha256 output is always 32 bytes
#[must_use]
pub fn entropy_index(hash: &Hash<32>, pool_len: u32) -> u32 {
    let bytes = hash.to_array();
    let idx_raw = u64::from_be_bytes([
        bytes[24], bytes[25], bytes[26], bytes[27], bytes[28], bytes[29], bytes[30], bytes[31],
    ]);
    #[allow(
        clippy::cast_possible_truncation,
        clippy::as_conversions,
        clippy::arithmetic_side_effects,
        clippy::integer_division
    )]
    let idx = (idx_raw % pool_len as u64) as u32;
    idx
}

// ─── Per-address rate limiting (#824) ────────────────────────────────────────

/// Check whether `address` has exceeded `max_calls` within a rolling ledger
/// `window` and, if not, record this call.
///
/// ## Storage
///
/// One **persistent** key per `(namespace, address)` pair is written.  The key
/// is a two-element tuple `(namespace, address)` so that callers can isolate
/// multiple independent rate-limit rules on the same address by choosing
/// different `namespace` values.
///
/// ## Window semantics
///
/// The window is **sliding from the first call**: on the first call for an
/// address the current ledger is recorded as `window_start`.  Subsequent calls
/// within `[window_start, window_start + window)` increment the counter.  Once
/// the ledger advances past `window_start + window` the counter resets and a
/// new window begins.
///
/// ## Parameters
///
/// - `env`       — the contract [`Env`].
/// - `namespace` — a `u32` discriminant acting as a namespace for the stored
///                 key.  Use different values to enforce separate rate-limit
///                 rules for the same address (e.g. `1` for deposits, `2` for
///                 withdrawals).
/// - `address`   — the address to throttle.
/// - `window`    — size of the sliding window in ledgers.  Must be ≥ 1.
/// - `max_calls` — maximum number of allowed calls within a single window.
///
/// ## Returns
///
/// `true`  — the call is **allowed** (counter has been incremented).  
/// `false` — the call is **denied** (limit already reached in this window).
///
/// ## Example
///
/// ```ignore
/// use soroban_common::check_and_record;
/// use soroban_sdk::{Address, Env};
///
/// // Allow at most 3 calls per 100 ledgers for a given address.
/// pub fn sensitive_action(env: Env, caller: Address) -> Result<(), MyError> {
///     if !check_and_record(&env, 1u32, &caller, 100, 3) {
///         return Err(MyError::RateLimitExceeded);
///     }
///     // ... action logic ...
///     Ok(())
/// }
/// ```
pub fn check_and_record(
    env: &Env,
    namespace: u32,
    address: &Address,
    window: u32,
    max_calls: u32,
) -> bool {
    // Composite storage key: (namespace, address).
    let key = (namespace, address.clone());

    let current_ledger = env.ledger().sequence();

    // Load existing entry (window_start, call_count) from persistent storage.
    let entry: Option<(u32, u32)> = env.storage().persistent().get(&key);

    let (window_start, call_count) = match entry {
        Some((ws, cc)) => {
            let window_end = ws.saturating_add(window);
            if current_ledger >= window_end {
                // Window has expired — start a fresh window.
                (current_ledger, 0u32)
            } else {
                (ws, cc)
            }
        }
        None => (current_ledger, 0u32),
    };

    if call_count >= max_calls {
        return false;
    }

    let new_count = call_count.saturating_add(1);
    env.storage()
        .persistent()
        .set(&key, &(window_start, new_count));
    env.storage()
        .persistent()
        .extend_ttl(&key, LEDGER_LIFETIME_THRESHOLD, LEDGER_BUMP_AMOUNT);

    true
}

// ─── Cursor-based pagination ──────────────────────────────────────────────────

/// A single page of results produced by [`paginate`].
///
/// `T` is the item type.  `C` is the cursor type (must be `Clone + PartialOrd`).
///
/// # Usage
///
/// ```ignore
/// use soroban_common::Page;
/// use soroban_sdk::{Env, Vec};
///
/// // A page containing two items, with a cursor to fetch the next page.
/// let page: Page<u64, u64> = Page {
///     items: soroban_sdk::Vec::new(&env),
///     next_cursor: Some(10u64),
/// };
/// ```
// Note: `#[contracttype]` does not support generic structs, so `Page` is a
// plain Rust type. Contracts that want to expose a page over the contract
// spec should define a concrete `#[contracttype]` wrapper for their `T`/`C`.
#[derive(Clone)]
pub struct Page<T, C>
where
    T: soroban_sdk::TryFromVal<Env, soroban_sdk::Val>
        + soroban_sdk::IntoVal<Env, soroban_sdk::Val>
        + Clone,
    C: soroban_sdk::TryFromVal<Env, soroban_sdk::Val>
        + soroban_sdk::IntoVal<Env, soroban_sdk::Val>
        + Clone,
{
    /// The items in this page, in the order they were yielded by the iterator.
    pub items: soroban_sdk::Vec<T>,
    /// The cursor value to pass to the next call to continue scanning, or
    /// `None` if the end of the range has been reached.
    pub next_cursor: Option<C>,
}

/// Advance a cursor through an ordered sequence and collect at most `limit` items.
///
/// This is the shared implementation that every contract's `get_*` endpoint can
/// delegate to instead of reimplementing the same loop.
///
/// # Parameters
///
/// - `env`        — the contract [`Env`].
/// - `cursor`     — the first cursor value to visit.  Pass the value returned
///                  in `Page::next_cursor` from the previous call to continue
///                  paginating; pass the sentinel start value (e.g. `0u64`) to
///                  start from the beginning.
/// - `limit`      — maximum number of items to include in the returned page.
///                  Clamped to `[1, max_page_size]`.
/// - `max_page_size` — hard upper bound on items per page enforced by the
///                  caller's contract.
/// - `next_cursor_fn` — a closure `(C) -> Option<C>` that advances the cursor
///                  by one step. Returning `None` signals the end of the range.
/// - `fetch_fn`   — a closure `(C) -> Option<T>` that loads an item for the
///                  given cursor, or `None` if no item exists at that position
///                  (i.e. the slot is empty or the item should be skipped).
///
/// # Returns
///
/// A [`Page`] whose `items` contains at most `limit` accepted items and whose
/// `next_cursor` contains the cursor that was *not yet visited* when the page
/// filled up, or `None` once the iterator is exhausted.
///
/// # Examples
///
/// Paginate a vector-backed list. The cursor is the index into the vector:
/// `advance` steps to the next index and returns `None` past the last element,
/// and `fetch` loads the item at that index (returning `None` would skip it).
///
/// ```
/// use soroban_common::{Page, paginate};
/// use soroban_sdk::{Env, Vec, vec};
///
/// let env = Env::default();
/// let list: Vec<u64> = vec![&env, 10, 20, 30, 40, 50];
/// let len = list.len();
///
/// let advance = |c: u32| if c + 1 < len { Some(c + 1) } else { None };
/// let fetch = |c: u32| list.get(c);
///
/// // First page: start at cursor 0, page size 2.
/// let first: Page<u64, u32> = paginate(&env, 0u32, 2, 50, advance, fetch);
/// assert_eq!(first.items, vec![&env, 10, 20]);
/// assert_eq!(first.next_cursor, Some(2)); // resume at index 2
///
/// // Continue from the returned cursor.
/// let second: Page<u64, u32> =
///     paginate(&env, first.next_cursor.unwrap(), 2, 50, advance, fetch);
/// assert_eq!(second.items, vec![&env, 30, 40]);
///
/// // Last page: the list is exhausted, so there is no next cursor.
/// let last: Page<u64, u32> =
///     paginate(&env, second.next_cursor.unwrap(), 2, 50, advance, fetch);
/// assert_eq!(last.items, vec![&env, 50]);
/// assert_eq!(last.next_cursor, None);
///
/// // Bounds: `limit` is clamped to `[1, max_page_size]`, so a limit of 0
/// // still yields one item and a limit above the max is capped.
/// let clamped_low: Page<u64, u32> = paginate(&env, 0u32, 0, 50, advance, fetch);
/// assert_eq!(clamped_low.items.len(), 1);
/// let clamped_high: Page<u64, u32> = paginate(&env, 0u32, 100, 3, advance, fetch);
/// assert_eq!(clamped_high.items.len(), 3);
/// ```
pub fn paginate<T, C, AdvanceFn, FetchFn>(
    env: &Env,
    cursor: C,
    limit: u32,
    max_page_size: u32,
    advance_fn: AdvanceFn,
    fetch_fn: FetchFn,
) -> Page<T, C>
where
    T: soroban_sdk::TryFromVal<Env, soroban_sdk::Val>
        + soroban_sdk::IntoVal<Env, soroban_sdk::Val>
        + Clone,
    C: soroban_sdk::TryFromVal<Env, soroban_sdk::Val>
        + soroban_sdk::IntoVal<Env, soroban_sdk::Val>
        + Clone,
    AdvanceFn: Fn(C) -> Option<C>,
    FetchFn: Fn(C) -> Option<T>,
{
    let capped = limit.clamp(1, max_page_size);
    let mut items = soroban_sdk::Vec::new(env);
    let mut current: Option<C> = Some(cursor);
    let mut next_cursor: Option<C> = None;

    loop {
        let c = match current {
            Some(ref v) => v.clone(),
            None => break,
        };

        // Page is full — record where to resume.
        if items.len() >= capped {
            next_cursor = Some(c);
            break;
        }

        if let Some(item) = fetch_fn(c.clone()) {
            items.push_back(item);
        }

        current = advance_fn(c);
    }

    Page { items, next_cursor }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ─── apply_bps_fee tests ──────────────────────────────────────────────

    #[test]
    fn bps_fee_zero_bps() {
        assert_eq!(apply_bps_fee(1_000_000, 0), Some(0));
    }

    #[test]
    fn bps_fee_full_bps() {
        assert_eq!(apply_bps_fee(1_000_000, 10_000), Some(1_000_000));
    }

    #[test]
    fn bps_fee_half() {
        assert_eq!(apply_bps_fee(1_000_000, 5_000), Some(500_000));
    }

    #[test]
    fn bps_fee_typical() {
        // 5 % fee
        assert_eq!(apply_bps_fee(1_000_000, 500), Some(50_000));
    }

    #[test]
    fn bps_fee_truncation() {
        // 1 bp on 1 unit → 0 (integer truncation)
        assert_eq!(apply_bps_fee(1, 1), Some(0));
    }

    #[test]
    fn bps_fee_overflow() {
        assert_eq!(apply_bps_fee(i128::MAX, 10_000), None);
    }

    #[test]
    fn bps_fee_large_amount() {
        // 1_000_000_000_000 * 250 / 10_000 = 25_000_000_000
        assert_eq!(apply_bps_fee(1_000_000_000_000, 250), Some(25_000_000_000));
    }

    #[test]
    fn bps_fee_zero_amount() {
        assert_eq!(apply_bps_fee(0, 500), Some(0));
    }
}

// ─── Shared instance bump helper ────────────────────────────────────────────

/// Extend instance storage TTL using the default threshold and bump amount.
///
/// This is the standard bump that most contracts call after every state-changing
/// entry point.  Delegates to [`extend_ttl_instance`] with
/// [`LEDGER_LIFETIME_THRESHOLD`] and [`LEDGER_BUMP_AMOUNT`].
///
/// # Examples
///
/// ```ignore
/// use soroban_common::bump_instance;
/// use soroban_sdk::Env;
///
/// let env = Env::default();
/// bump_instance(&env);
/// ```
pub fn bump_instance(env: &Env) {
    extend_instance_ttl(env, LEDGER_LIFETIME_THRESHOLD, LEDGER_BUMP_AMOUNT);
}

// ─── Generic get_required helper ────────────────────────────────────────────

/// Reads a value from instance storage, returning an error if the key is missing.
///
/// This is the generic version that callers can use with any error type that
/// implements `From<()>`.  For contracts that define a `NotInitialized` variant,
/// the pattern is:
///
/// ```ignore
/// fn get_required<T>(env: &Env, key: &DataKey) -> Result<T, MyError> {
///     soroban_common::get_required(env, key)
/// }
/// ```
///
/// # Errors
///
/// Returns `Result::Err(E)` (constructed via `E::from(())`) if the key is not
/// present in instance storage.
///
/// # Examples
///
/// ```ignore
/// use soroban_sdk::{contracttype, Env};
/// use soroban_common::get_required;
///
/// #[contracttype]
/// #[derive(Clone)]
/// enum DataKey {
///     Admin,
/// }
///
/// let env = Env::default();
/// // Assuming admin has been set:
/// // let admin: Address = get_required(&env, &DataKey::Admin)?;
/// ```
pub fn get_required<K, V, E>(env: &Env, key: &K) -> Result<V, E>
where
    K: soroban_sdk::TryIntoVal<Env, soroban_sdk::Val> + soroban_sdk::IntoVal<Env, soroban_sdk::Val>,
    V: soroban_sdk::TryFromVal<Env, soroban_sdk::Val>,
    E: From<()>,
{
    env.storage()
        .instance()
        .get(key)
        .ok_or(E::from(()))
}

// ─── Token storage key ──────────────────────────────────────────────────────

/// Reusable storage key variants shared across contracts.
///
/// Many contracts store an `Admin` and/or a `Token` address in instance
/// storage.  Rather than each crate re-declaring the same enum, they can
/// import the variants from here.
///
/// # Usage
///
/// ```ignore
/// use soroban_common::{CommonKey, get_admin};
///
/// let admin = get_admin(&env);
/// env.storage().instance().set(&CommonKey::Token, &token_address);
/// ```
pub use common_key::CommonKey;

mod common_key {
    #![allow(missing_docs)]
    use super::contracttype;

    /// Shared storage key variants.
    #[contracttype]
    #[derive(Clone)]
    pub enum CommonKey {
        /// Instance-storage slot holding the administrator [`Address`].
        Admin,
        /// Instance-storage slot holding the payment token [`Address`].
        Token,
    }
}

// ─── Reentrancy guard (#1206) ───────────────────────────────────────────────

/// Reentrancy guard backed by an instance-storage boolean flag.
///
/// Construct one with [`ReentrancyGuard::enter`] at the top of any entry point
/// that performs a cross-contract call (`token::Client`, `NftClient`, arbiter
/// calls, …).  The flag is set on entry and cleared automatically when the
/// guard is dropped, so a re-entrant invocation of the same entry point panics
/// instead of corrupting state.
///
/// # Examples
///
/// ```ignore
/// use soroban_common::ReentrancyGuard;
/// use soroban_sdk::Env;
///
/// pub fn transfer(env: Env) {
///     let _guard = ReentrancyGuard::enter(&env);
///     // ... cross-contract call ...
/// } // flag cleared here
/// ```
pub struct ReentrancyGuard<'a> {
    env: &'a Env,
}

impl<'a> ReentrancyGuard<'a> {
    /// Acquires the guard, panicking if it is already held.
    ///
    /// Reads the lock flag from instance storage.  If it is already `true` a
    /// re-entrant call is in progress and the function panics with
    /// `"reentrancy detected"`.  Otherwise the flag is set to `true` and a
    /// guard is returned; dropping the guard clears the flag.
    ///
    /// # Panics
    ///
    /// Panics with `"reentrancy detected"` when the lock flag is already set.
    #[must_use]
    #[allow(clippy::panic)] // intentional panic: reentrancy intercepted
    pub fn enter(env: &'a Env) -> Self {
        if Self::is_locked(env) {
            panic!("reentrancy detected");
        }
        env.storage().instance().set(&ReentrancyKey::Locked, &true);
        Self { env }
    }

    /// Fallible variant of [`ReentrancyGuard::enter`].
    ///
    /// Returns `Ok(guard)` when the lock was free, or `Err(())` when a
    /// re-entrant call was detected.  Callers can map the error into their own
    /// `#[contracterror]` type.
    pub fn try_enter(env: &'a Env) -> Result<Self, ()> {
        if Self::is_locked(env) {
            return Err(());
        }
        env.storage().instance().set(&ReentrancyKey::Locked, &true);
        Ok(Self { env })
    }

    /// Returns `true` when the lock flag is currently set.
    #[must_use]
    pub fn is_locked(env: &Env) -> bool {
        env.storage()
            .instance()
            .get(&ReentrancyKey::Locked)
            .unwrap_or(false)
    }

    /// Explicitly releases the guard, clearing the lock flag.
    ///
    /// Calling this is optional — [`Drop`] performs the same work — but it
    /// allows the flag to be cleared before the end of the enclosing scope.
    pub fn exit(self) {
        // `self` is consumed; `Drop` runs here and clears the flag.
    }

    /// Alias for [`ReentrancyGuard::exit`].
    pub fn release(self) {
        self.exit();
    }
}

impl Drop for ReentrancyGuard<'_> {
    fn drop(&mut self) {
        self.env
            .storage()
            .instance()
            .set(&ReentrancyKey::Locked, &false);
    }
}

/// Runs `f` while holding a [`ReentrancyGuard`], clearing the flag afterwards.
///
/// Convenience wrapper around [`ReentrancyGuard::enter`] for callers that do
/// not need to hold the guard across statements.
///
/// # Guard ordering
///
/// Enter the guard **before** validation, as the first statement of the
/// entry point (after `require_auth`), and run validation, effects and
/// interactions inside `f`. This keeps every call site consistent and means
/// a reentrant call is rejected before it can observe or act on state.
///
/// The guard is released by [`Drop`] when `f` returns, so early `return`s,
/// `?` and `Err` results inside `f` can never leave the flag set. Use
/// [`try_with_guard`] when the entry point returns a `Result` and reentrancy
/// should map to a contract error instead of a panic.
///
/// # Panics
///
/// Panics with `"reentrancy detected"` if the guard is already held.
///
/// # Examples
///
/// ```ignore
/// use soroban_common::with_guard;
/// use soroban_sdk::Env;
///
/// let env = Env::default();
/// let result = with_guard(&env, || 42u32);
/// assert_eq!(result, 42);
/// ```
pub fn with_guard<R>(env: &Env, f: impl FnOnce() -> R) -> R {
    let _guard = ReentrancyGuard::enter(env);
    f()
}

/// Fallible variant of [`with_guard`] for entry points that return `Result`.
///
/// Returns `Err(on_reentry)` if the guard is already held. Otherwise runs `f`
/// and returns its result; the guard is released on both `Ok` and `Err`
/// (including early returns via `?` inside `f`). See [`with_guard`] for the
/// required ordering.
///
/// # Errors
///
/// `on_reentry` if the guard is already held, otherwise whatever `f` returns.
pub fn try_with_guard<T, E>(
    env: &Env,
    on_reentry: E,
    f: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    let Ok(_guard) = ReentrancyGuard::try_enter(env) else {
        return Err(on_reentry);
    };
    f()
}

// `#[contracttype]` generates an undocumented public associated item; confine
// the missing_docs allowance to this module and re-export the guard above.
mod reentrancy_guard {
    #![allow(missing_docs)]
    use super::contracttype;

    /// Instance-storage key for the reentrancy lock flag.
    #[contracttype]
    #[derive(Clone)]
    pub enum ReentrancyKey {
        /// Boolean slot holding the lock state.
        Locked,
    }
}

use reentrancy_guard::ReentrancyKey;

#[cfg(test)]
mod reentrancy_guard_tests {
    use super::*;

    #[soroban_sdk::contract]
    struct GuardHost;

    #[test]
    fn enter_sets_flag_and_drop_clears_it() {
        let env = Env::default();
        let id = env.register(GuardHost, ());
        env.as_contract(&id, || {
            assert!(!ReentrancyGuard::is_locked(&env));
            {
                let _guard = ReentrancyGuard::enter(&env);
                assert!(ReentrancyGuard::is_locked(&env));
            }
            assert!(!ReentrancyGuard::is_locked(&env));
        });
    }
}
