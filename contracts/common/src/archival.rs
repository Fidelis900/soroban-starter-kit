//! Persistent-storage archival inspection and recovery helpers (issue #1508).
//!
//! When a **persistent** entry's TTL lapses it is *archived*, not deleted.
//! The value still exists in the archival state but cannot be used until it
//! is restored. (Temporary entries are simply deleted; see `temp_storage`.)
//!
//! Restoration is a ledger operation, not something contract code can do on
//! its own. A transaction must carry the archived key in its **restoration
//! footprint**, either with
//!
//! 1. an explicit `RestoreFootprintOp` whose read-write footprint lists the
//!    archived ledger keys, or
//! 2. protocol 23+ automatic restoration, where an `InvokeHostFunctionOp`
//!    declares the archived keys (the RPC `simulateTransaction` response
//!    lists them) and the network restores them before running the call.
//!
//! Either way the entry comes back with only the *minimum* persistent TTL, so
//! it is at risk of re-archiving almost immediately. This module provides:
//!
//! - **Inspection** ([`entry_status`], [`ttl_remaining`]): classify an entry
//!   as `Live`, `ExpiringSoon` or `Archived` from its `liveUntilLedgerSeq`
//!   (as returned by RPC `getLedgerEntries`) and the current ledger. These
//!   are pure functions, so off-chain keepers and on-chain code share the
//!   same rule.
//! - **Recovery** ([`restore_persistent`], [`restore_persistent_batch`]): run
//!   inside the restoring invocation (e.g. a `restore_keys` entry point that
//!   is called with auto-restoration). They touch each key, which is the
//!   access that the restoration footprint authorizes, and extend its TTL to a
//!   safe horizon so it does not lapse again.
//!
//! The step-by-step operator procedure lives in
//! `docs/storage-ttl-runbook.md` ("Archived persistent key recovery").

use soroban_sdk::{Env, IntoVal, Val, Vec};

/// TTL state of a persistent ledger entry.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EntryStatus {
    /// Live with more than the warning threshold of TTL left.
    Live {
        /// Ledgers until the entry is archived.
        ttl: u32,
    },
    /// Live, but at or below the warning threshold: extend it now.
    ExpiringSoon {
        /// Ledgers until the entry is archived.
        ttl: u32,
    },
    /// `live_until_ledger < current_ledger`: archived, needs restoration.
    Archived {
        /// Ledgers elapsed since the entry was last live.
        ledgers_since_archival: u32,
    },
}

impl EntryStatus {
    /// Whether the entry must be restored before use.
    #[must_use]
    pub const fn needs_restore(self) -> bool {
        matches!(self, Self::Archived { .. })
    }

    /// Whether the entry should be restored or extended.
    #[must_use]
    pub const fn needs_attention(self) -> bool {
        !matches!(self, Self::Live { .. })
    }
}

/// Ledgers of TTL left (the entry is usable up to and including
/// `live_until_ledger`), or `None` if it is archived.
#[must_use]
pub const fn ttl_remaining(current_ledger: u32, live_until_ledger: u32) -> Option<u32> {
    live_until_ledger.checked_sub(current_ledger)
}

/// Classify an entry from its `live_until_ledger` at `current_ledger`.
/// Entries with `ttl <= warn_threshold` are reported as `ExpiringSoon`.
#[must_use]
pub const fn entry_status(current_ledger: u32, live_until_ledger: u32, warn_threshold: u32) -> EntryStatus {
    match ttl_remaining(current_ledger, live_until_ledger) {
        Some(ttl) if ttl > warn_threshold => EntryStatus::Live { ttl },
        Some(ttl) => EntryStatus::ExpiringSoon { ttl },
        None => EntryStatus::Archived {
            // `current_ledger > live_until_ledger` here, so this cannot wrap.
            ledgers_since_archival: current_ledger.wrapping_sub(live_until_ledger),
        },
    }
}

/// Bring a persistent `key` back to a safe lifetime from inside the
/// restoring invocation.
///
/// Touches the key (authorized by the transaction's restoration footprint)
/// and extends its TTL to at least `extend_to` ledgers. Returns `false`,
/// without trapping, if no entry exists under `key`.
pub fn restore_persistent<K>(env: &Env, key: &K, extend_to: u32) -> bool
where
    K: IntoVal<Env, Val>,
{
    let storage = env.storage().persistent();
    if !storage.has(key) {
        return false;
    }
    storage.extend_ttl(key, extend_to, extend_to);
    true
}

/// [`restore_persistent`] for many keys. Returns how many keys existed and
/// were extended. Missing keys are skipped.
pub fn restore_persistent_batch<K>(env: &Env, keys: &Vec<K>, extend_to: u32) -> u32
where
    K: IntoVal<Env, Val> + soroban_sdk::TryFromVal<Env, Val> + Clone,
{
    let mut restored: u32 = 0;
    for key in keys.iter() {
        if restore_persistent(env, &key, extend_to) {
            restored = restored.saturating_add(1);
        }
    }
    restored
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]

    use super::*;
    use soroban_sdk::{
        Address, contract, contracttype,
        testutils::{Ledger as _, storage::Instance as _, storage::Persistent as _},
        vec,
    };

    #[contract]
    struct ArchiveHost;

    #[contracttype]
    #[derive(Clone)]
    enum Key {
        Balance(u32),
    }

    const START: u32 = 1_000;
    const MIN_PERSISTENT_TTL: u32 = 50;
    const SAFE_TTL: u32 = 5_000;

    /// A host whose persistent entries start with a short TTL, while the
    /// contract instance itself is kept alive.
    fn setup() -> (Env, Address) {
        let env = Env::default();
        env.ledger().with_mut(|l| {
            l.sequence_number = START;
            l.min_persistent_entry_ttl = MIN_PERSISTENT_TTL;
            l.min_temp_entry_ttl = 16;
            l.max_entry_ttl = 6_312_000;
        });
        let id = env.register(ArchiveHost, ());
        env.as_contract(&id, || env.storage().instance().extend_ttl(100_000, 100_000));
        (env, id)
    }

    fn advance(env: &Env, ledgers: u32) {
        env.ledger().with_mut(|l| l.sequence_number += ledgers);
    }

    #[test]
    fn status_classification_boundaries() {
        assert_eq!(entry_status(100, 200, 50), EntryStatus::Live { ttl: 100 });
        assert_eq!(entry_status(150, 200, 50), EntryStatus::ExpiringSoon { ttl: 50 });
        // Usable on its last ledger...
        assert_eq!(entry_status(200, 200, 50), EntryStatus::ExpiringSoon { ttl: 0 });
        // ...archived one ledger later.
        assert_eq!(
            entry_status(201, 200, 50),
            EntryStatus::Archived { ledgers_since_archival: 1 }
        );
        assert!(entry_status(201, 200, 50).needs_restore());
        assert!(!entry_status(150, 200, 50).needs_restore());
        assert!(entry_status(150, 200, 50).needs_attention());
        assert!(!entry_status(100, 200, 50).needs_attention());
        assert_eq!(ttl_remaining(201, 200), None);
        assert_eq!(ttl_remaining(u32::MAX, 0), None);
    }

    #[test]
    fn archived_entry_is_restored_with_value_and_safe_ttl() {
        let (env, id) = setup();
        let key = Key::Balance(1);

        // Write the entry: it gets the minimum persistent TTL.
        let live_until = env.as_contract(&id, || {
            env.storage().persistent().set(&key, &777i128);
            START + env.storage().persistent().get_ttl(&key)
        });
        assert_eq!(
            entry_status(START, live_until, 10),
            EntryStatus::Live { ttl: MIN_PERSISTENT_TTL - 1 }
        );

        // Let it lapse.
        advance(&env, MIN_PERSISTENT_TTL + 10);
        let now = env.ledger().sequence();
        assert!(entry_status(now, live_until, 10).needs_restore());

        // The restoring invocation: the access is covered by the restoration
        // footprint (in tests, the recording host auto-restores on access),
        // then the helper extends the TTL to a safe horizon.
        env.as_contract(&id, || {
            assert!(restore_persistent(&env, &key, SAFE_TTL));
            assert_eq!(env.storage().persistent().get_ttl(&key), SAFE_TTL);
            // The value survived archival intact...
            assert_eq!(env.storage().persistent().get::<_, i128>(&key), Some(777));
            // ...and the entry is writable again.
            env.storage().persistent().set(&key, &778i128);
        });

        let live_until = now + SAFE_TTL;
        assert_eq!(
            entry_status(now, live_until, 10),
            EntryStatus::Live { ttl: SAFE_TTL }
        );
        env.as_contract(&id, || {
            assert_eq!(env.storage().persistent().get::<_, i128>(&key), Some(778));
        });
    }

    #[test]
    fn restoring_a_live_entry_only_extends_it() {
        let (env, id) = setup();
        let key = Key::Balance(2);
        env.as_contract(&id, || {
            env.storage().persistent().set(&key, &1i128);
            assert!(restore_persistent(&env, &key, SAFE_TTL));
            assert_eq!(env.storage().persistent().get_ttl(&key), SAFE_TTL);
        });
    }

    #[test]
    fn missing_key_is_reported_not_trapped() {
        let (env, id) = setup();
        env.as_contract(&id, || {
            assert!(!restore_persistent(&env, &Key::Balance(404), SAFE_TTL));
        });
    }

    #[test]
    fn batch_restores_archived_keys_and_skips_missing() {
        let (env, id) = setup();
        env.as_contract(&id, || {
            env.storage().persistent().set(&Key::Balance(1), &10i128);
            env.storage().persistent().set(&Key::Balance(2), &20i128);
        });
        advance(&env, MIN_PERSISTENT_TTL + 1);

        env.as_contract(&id, || {
            let keys = vec![&env, Key::Balance(1), Key::Balance(2), Key::Balance(3)];
            assert_eq!(restore_persistent_batch(&env, &keys, SAFE_TTL), 2);
            for (k, v) in [(1u32, 10i128), (2, 20)] {
                let key = Key::Balance(k);
                assert_eq!(env.storage().persistent().get_ttl(&key), SAFE_TTL);
                assert_eq!(env.storage().persistent().get::<_, i128>(&key), Some(v));
            }
        });
    }

    #[test]
    fn instance_stays_live_while_entries_archive() {
        // Sanity check for the setup: only the data entries lapse.
        let (env, id) = setup();
        advance(&env, MIN_PERSISTENT_TTL + 10);
        let ttl = env.as_contract(&id, || env.storage().instance().get_ttl());
        assert!(ttl > 0);
    }
}
