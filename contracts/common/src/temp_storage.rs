//! Temporary-storage helpers for short-lived, ephemeral state (issue #1507).
//!
//! Soroban offers three storage tiers:
//!
//! | Tier         | Survives expiry?            | Rent          | Typical use                         |
//! |--------------|-----------------------------|---------------|-------------------------------------|
//! | `instance`   | archived, restorable        | persistent    | config shared by every invocation   |
//! | `persistent` | archived, restorable        | persistent    | balances, ownership, long-lived data|
//! | `temporary`  | **deleted** permanently     | **cheapest**  | nonces, locks, sessions, caches     |
//!
//! # Why move transient keys to temporary storage
//!
//! Ledger rent is charged per byte per ledger of TTL. Persistent entries are
//! priced on the persistent rent schedule and, once their TTL lapses, are
//! *archived* rather than deleted, so they keep occupying the archival state
//! and must be restored (with a fee) before they can be touched again.
//!
//! Temporary entries are charged on a lower rent rate, and when their TTL
//! lapses the network simply drops them. For data whose value is only
//! meaningful for a bounded window, such as a replay-protection nonce that only
//! has to outlive its signature's expiry, an execution lock that only has to
//! outlive one transaction, or a session key with a fixed lifetime, this is
//! strictly cheaper:
//!
//! - **Lower rent rate**: each ledger of TTL costs less than the persistent
//!   equivalent.
//! - **No restore fees, no archival bloat**: expiry is the clean-up, so
//!   contracts never pay to resurrect or explicitly delete stale entries.
//! - **Shorter TTLs**: callers pick a TTL matched to the data's lifetime
//!   instead of the long default bumps used for durable state (see
//!   [`crate::LEDGER_BUMP_AMOUNT`]).
//!
//! **Do not** store anything whose loss would cost users funds or break an
//! invariant (balances, escrowed amounts, ownership). An expired temporary
//! entry is indistinguishable from one that was never written.
//!
//! # Usage
//!
//! All helpers run inside a contract invocation (they use
//! `env.storage().temporary()` of the current contract) and are generic over
//! any `#[contracttype]` key.
//!
//! ```ignore
//! use soroban_common::temp_storage::{consume_nonce, try_acquire_lock, release_lock, TEMP_LOCK_TTL};
//!
//! // Replay protection: reject a nonce that was already used within its window.
//! if !consume_nonce(&env, &DataKey::Nonce(signer.clone(), nonce), TEMP_DEFAULT_TTL) {
//!     return Err(Error::NonceReused);
//! }
//!
//! // Cross-invocation execution lock.
//! if !try_acquire_lock(&env, &DataKey::Lock, TEMP_LOCK_TTL) {
//!     return Err(Error::Locked);
//! }
//! // ... critical section ...
//! release_lock(&env, &DataKey::Lock);
//! ```

use soroban_sdk::{Env, IntoVal, TryFromVal, Val};

/// Default TTL for ephemeral entries: ~1 day at 5 s per ledger.
pub const TEMP_DEFAULT_TTL: u32 = 17_280;

/// Default TTL for execution locks: ~1 hour at 5 s per ledger. Long enough to
/// cover a multi-step flow, short enough that a stuck lock frees itself.
pub const TEMP_LOCK_TTL: u32 = 720;

/// Default TTL for session keys: ~7 days at 5 s per ledger.
pub const TEMP_SESSION_TTL: u32 = 120_960;

/// Write `val` under `key` in temporary storage and keep it alive for at least
/// `ttl_ledgers` ledgers.
///
/// The TTL is only ever raised: an entry whose TTL already exceeds
/// `ttl_ledgers` keeps its longer lifetime. `ttl_ledgers` must not exceed the
/// network's maximum entry TTL.
pub fn set_temp<K, V>(env: &Env, key: &K, val: &V, ttl_ledgers: u32)
where
    K: IntoVal<Env, Val>,
    V: IntoVal<Env, Val>,
{
    let storage = env.storage().temporary();
    storage.set(key, val);
    storage.extend_ttl(key, ttl_ledgers, ttl_ledgers);
}

/// Read `key` from temporary storage. Returns `None` if the entry was never
/// written, was removed, or has expired.
#[must_use]
pub fn get_temp<K, V>(env: &Env, key: &K) -> Option<V>
where
    K: IntoVal<Env, Val>,
    V: TryFromVal<Env, Val>,
{
    env.storage().temporary().get(key)
}

/// Return `true` if a live (non-expired) temporary entry exists for `key`.
#[must_use]
pub fn has_temp<K>(env: &Env, key: &K) -> bool
where
    K: IntoVal<Env, Val>,
{
    env.storage().temporary().has(key)
}

/// Delete `key` from temporary storage. A no-op if the entry is absent.
pub fn remove_temp<K>(env: &Env, key: &K)
where
    K: IntoVal<Env, Val>,
{
    env.storage().temporary().remove(key);
}

/// Extend the TTL of temporary entry `key` to `extend_to` ledgers if its
/// current TTL is at or below `threshold`.
///
/// # Panics
///
/// The host traps if `key` does not exist; guard with [`has_temp`] when the
/// entry may have expired.
pub fn extend_temp_ttl<K>(env: &Env, key: &K, threshold: u32, extend_to: u32)
where
    K: IntoVal<Env, Val>,
{
    env.storage()
        .temporary()
        .extend_ttl(key, threshold, extend_to);
}

/// Try to take an execution lock stored under `key`.
///
/// Returns `true` and records the lock (alive for `ttl_ledgers`) if no live
/// lock exists, or `false` if one is already held. A lock that is never
/// released expires on its own after `ttl_ledgers`, so a failed flow cannot
/// wedge the contract permanently.
pub fn try_acquire_lock<K>(env: &Env, key: &K, ttl_ledgers: u32) -> bool
where
    K: IntoVal<Env, Val>,
{
    if has_temp(env, key) {
        return false;
    }
    set_temp(env, key, &true, ttl_ledgers);
    true
}

/// Release an execution lock taken with [`try_acquire_lock`].
pub fn release_lock<K>(env: &Env, key: &K)
where
    K: IntoVal<Env, Val>,
{
    remove_temp(env, key);
}

/// Mark the nonce identified by `key` as used for `ttl_ledgers` ledgers.
///
/// Returns `true` the first time a nonce is consumed and `false` if it was
/// already consumed and is still inside its window (a replay). `ttl_ledgers`
/// must be at least as long as the validity window of whatever the nonce
/// protects (e.g. a signature's expiry ledger), otherwise the nonce could be
/// replayed after its entry expires.
pub fn consume_nonce<K>(env: &Env, key: &K, ttl_ledgers: u32) -> bool
where
    K: IntoVal<Env, Val>,
{
    if has_temp(env, key) {
        return false;
    }
    set_temp(env, key, &true, ttl_ledgers);
    true
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]

    use super::*;
    use soroban_sdk::{
        Address, contract, contracttype,
        testutils::{
            Ledger as _,
            storage::{Instance as _, Persistent as _, Temporary as _},
        },
    };

    #[contract]
    struct TempHost;

    #[contracttype]
    #[derive(Clone)]
    enum Key {
        Session(u32),
        Lock,
        Nonce(u64),
    }

    fn setup() -> (Env, Address) {
        let env = Env::default();
        env.ledger().with_mut(|l| {
            l.sequence_number = 1_000;
            l.min_temp_entry_ttl = 16;
            l.min_persistent_entry_ttl = 4_096;
            l.max_entry_ttl = 6_312_000;
        });
        let id = env.register(TempHost, ());
        (env, id)
    }

    #[test]
    fn write_read_has_remove_lifecycle() {
        let (env, id) = setup();
        env.as_contract(&id, || {
            let key = Key::Session(7);
            assert!(!has_temp(&env, &key));
            assert_eq!(get_temp::<_, u64>(&env, &key), None);

            set_temp(&env, &key, &42u64, 500);
            assert!(has_temp(&env, &key));
            assert_eq!(get_temp::<_, u64>(&env, &key), Some(42));

            // Overwrite keeps the latest value.
            set_temp(&env, &key, &43u64, 500);
            assert_eq!(get_temp::<_, u64>(&env, &key), Some(43));

            remove_temp(&env, &key);
            assert!(!has_temp(&env, &key));
            assert_eq!(get_temp::<_, u64>(&env, &key), None);

            // Removing an absent key is a no-op.
            remove_temp(&env, &key);
        });
    }

    #[test]
    fn set_temp_applies_requested_ttl() {
        let (env, id) = setup();
        env.as_contract(&id, || {
            let key = Key::Session(1);
            set_temp(&env, &key, &1u32, 500);
            assert_eq!(env.storage().temporary().get_ttl(&key), 500);
        });
    }

    #[test]
    fn set_temp_never_shortens_existing_ttl() {
        let (env, id) = setup();
        env.as_contract(&id, || {
            let key = Key::Session(2);
            set_temp(&env, &key, &1u32, 1_000);
            set_temp(&env, &key, &2u32, 100);
            assert_eq!(env.storage().temporary().get_ttl(&key), 1_000);
            assert_eq!(get_temp::<_, u32>(&env, &key), Some(2));
        });
    }

    #[test]
    fn extend_temp_ttl_bumps_only_below_threshold() {
        let (env, id) = setup();
        env.as_contract(&id, || {
            let key = Key::Session(3);
            set_temp(&env, &key, &1u32, 100);

            // TTL (100) is above the threshold (50): no change.
            extend_temp_ttl(&env, &key, 50, 2_000);
            assert_eq!(env.storage().temporary().get_ttl(&key), 100);

            // TTL (100) is at/below the threshold (100): bumped.
            extend_temp_ttl(&env, &key, 100, 2_000);
            assert_eq!(env.storage().temporary().get_ttl(&key), 2_000);
        });
    }

    #[test]
    fn entry_expires_after_ttl() {
        let (env, id) = setup();
        let key = Key::Session(4);
        env.as_contract(&id, || set_temp(&env, &key, &9u32, 100));

        // Still alive on the last ledger of its TTL.
        env.ledger().with_mut(|l| l.sequence_number += 100);
        env.as_contract(&id, || assert!(has_temp(&env, &key)));

        // Gone one ledger later: temporary entries are dropped, not archived.
        env.ledger().with_mut(|l| l.sequence_number += 1);
        env.as_contract(&id, || {
            assert!(!has_temp(&env, &key));
            assert_eq!(get_temp::<_, u32>(&env, &key), None);
        });
    }

    #[test]
    fn temporary_storage_is_isolated_from_persistent_and_instance() {
        let (env, id) = setup();
        env.as_contract(&id, || {
            let key = Key::Session(5);
            set_temp(&env, &key, &1u32, 500);

            assert!(!env.storage().persistent().has(&key));
            assert!(!env.storage().instance().has(&key));

            env.storage().persistent().set(&key, &2u32);
            env.storage().instance().set(&key, &3u32);

            assert_eq!(get_temp::<_, u32>(&env, &key), Some(1));
            assert_eq!(env.storage().persistent().get::<_, u32>(&key), Some(2));
            assert_eq!(env.storage().instance().get::<_, u32>(&key), Some(3));

            remove_temp(&env, &key);
            assert!(env.storage().persistent().has(&key));
            assert!(env.storage().instance().has(&key));

            // TTLs are tracked independently per tier.
            set_temp(&env, &key, &1u32, 500);
            assert_eq!(env.storage().temporary().get_ttl(&key), 500);
            assert_ne!(env.storage().persistent().get_ttl(&key), 500);
            assert_ne!(env.storage().instance().get_ttl(), 500);
        });
    }

    #[test]
    fn lock_acquire_release_and_self_expiry() {
        let (env, id) = setup();
        env.as_contract(&id, || {
            assert!(try_acquire_lock(&env, &Key::Lock, TEMP_LOCK_TTL));
            assert!(!try_acquire_lock(&env, &Key::Lock, TEMP_LOCK_TTL));
            release_lock(&env, &Key::Lock);
            assert!(try_acquire_lock(&env, &Key::Lock, 50));
        });

        // A lock that is never released frees itself once its TTL lapses.
        env.ledger().with_mut(|l| l.sequence_number += 51);
        env.as_contract(&id, || assert!(try_acquire_lock(&env, &Key::Lock, 50)));
    }

    #[test]
    fn nonce_is_single_use_within_window() {
        let (env, id) = setup();
        env.as_contract(&id, || {
            assert!(consume_nonce(&env, &Key::Nonce(1), 200));
            assert!(!consume_nonce(&env, &Key::Nonce(1), 200));
            // Distinct nonces are independent.
            assert!(consume_nonce(&env, &Key::Nonce(2), 200));
        });
    }

    #[test]
    fn default_ttls_fit_within_network_max() {
        let (env, _) = setup();
        let max = env.ledger().get().max_entry_ttl;
        assert!(TEMP_LOCK_TTL < TEMP_DEFAULT_TTL);
        assert!(TEMP_DEFAULT_TTL < TEMP_SESSION_TTL);
        assert!(TEMP_SESSION_TTL < max);
    }
}
