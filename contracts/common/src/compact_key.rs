//! Compact storage keys with single-byte discriminants (issue #1514).
//!
//! # Why
//!
//! A `#[contracttype]` enum key serializes its variant **name** as an XDR
//! `Symbol` wrapped in an `ScVec`. Every storage entry carries its full key,
//! so the variant name is paid for in ledger bytes, and therefore in rent, on
//! every entry, for as long as the entry lives:
//!
//! ```text
//! DataKey::TotalSupply          ScVal::Vec(Some([ScVal::Symbol("TotalSupply")]))
//!   = 4 (Vec tag) + 4 (Option) + 4 (len) + 4 (Symbol tag) + 4 (len) + 12 (11 B padded)
//!   = 32 bytes
//!
//! compact_tag(NS, 0x01)         ScVal::U32(0x0101)
//!   = 4 (U32 tag) + 4 (value)
//!   =  8 bytes                  -> 24 bytes (75 %) saved per entry
//! ```
//!
//! For per-account keys the saving is the same absolute amount:
//! `DataKey::Balance(addr)` encodes `[Symbol("Balance"), Address]` while the
//! compact `(tag, addr)` encodes `[U32, Address]`. The symbol costs
//! `4 + 4 + pad4(len)` bytes against a flat 8 for the tag, which saves 8 bytes
//! for `Balance` (5–8 chars) and 12 for `Allowance` (9–12 chars). That multiplies across
//! every holder. The tests in this module measure these sizes with
//! `to_xdr`, so the numbers stay honest if the SDK encoding changes.
//!
//! # Encoding
//!
//! The identity of a key is one byte (`tag`), namespaced by a second byte
//! (`namespace`) so that independent modules can never collide. Both are packed
//! into the smallest XDR scalar, a `u32` (`namespace << 8 | tag`). XDR has no
//! sub-4-byte scalar, so this is the minimum possible footprint.
//!
//! # Backwards compatibility
//!
//! Existing deployments keep their legacy enum keys readable:
//!
//! - [`get_compat`] reads the compact key and falls back to the legacy key
//!   without writing (safe in read-only views).
//! - [`migrate_key`] moves a value from the legacy key to the compact key
//!   (and removes the legacy entry). Call it lazily from a state-mutating
//!   entry point, or in a one-off admin migration.
//! - [`get_or_migrate`] combines both: read compact, else migrate-on-read.
//!
//! New code should write compact keys only. Each module should freeze its tag
//! table: tags, like enum discriminants in `#[contracterror]`, are part of the
//! storage ABI and must never be renumbered.

use soroban_sdk::{Address, Env, IntoVal, TryFromVal, Val};

/// Namespace for keys shared through `soroban-common` itself.
pub const NS_COMMON: u8 = 0x01;
/// First namespace available to application contracts.
pub const NS_APP: u8 = 0x10;

/// Compact tag for the shared admin slot (legacy: `CommonKey::Admin` /
/// `AdminKey::Admin`).
pub const COMMON_ADMIN: u32 = compact_tag(NS_COMMON, 0x01);
/// Compact tag for the shared token slot (legacy: `CommonKey::Token`).
pub const COMMON_TOKEN: u32 = compact_tag(NS_COMMON, 0x02);

/// Pack a one-byte `namespace` and one-byte `tag` into a compact key.
#[must_use]
pub const fn compact_tag(namespace: u8, tag: u8) -> u32 {
    // Lossless widening; `as` is not usable through `From` in a const fn.
    #[allow(clippy::as_conversions)]
    let ns = namespace as u32;
    #[allow(clippy::as_conversions)]
    let t = tag as u32;
    (ns << 8) | t
}

/// Split a compact key back into `(namespace, tag)`.
#[must_use]
pub const fn split_tag(key: u32) -> (u8, u8) {
    let [_, _, ns, tag] = key.to_be_bytes();
    (ns, tag)
}

/// Compact key for a per-account entry, e.g. a balance or allowance.
#[must_use]
pub fn account_key(namespace: u8, tag: u8, account: &Address) -> (u32, Address) {
    (compact_tag(namespace, tag), account.clone())
}

/// Compact key for a numerically indexed entry, e.g. a proposal or listing.
#[must_use]
pub const fn indexed_key(namespace: u8, tag: u8, index: u64) -> (u32, u64) {
    (compact_tag(namespace, tag), index)
}

/// Read `compact` from persistent storage, falling back to `legacy` without
/// migrating. Use in read-only paths.
#[must_use]
pub fn get_compat<C, L, V>(env: &Env, compact: &C, legacy: &L) -> Option<V>
where
    C: IntoVal<Env, Val>,
    L: IntoVal<Env, Val>,
    V: TryFromVal<Env, Val>,
{
    let storage = env.storage().persistent();
    storage.get(compact).or_else(|| storage.get(legacy))
}

/// Move a persistent value from `legacy` to `compact`, removing the legacy
/// entry and keeping the value alive for at least `extend_to` ledgers.
///
/// Returns `true` if a value was migrated. A value already present under
/// `compact` always wins, and a stale legacy entry is simply removed.
pub fn migrate_key<C, L, V>(env: &Env, compact: &C, legacy: &L, extend_to: u32) -> bool
where
    C: IntoVal<Env, Val>,
    L: IntoVal<Env, Val>,
    V: IntoVal<Env, Val> + TryFromVal<Env, Val>,
{
    let storage = env.storage().persistent();
    let Some(value) = storage.get::<_, V>(legacy) else {
        return false;
    };
    storage.remove(legacy);
    if storage.has(compact) {
        return false;
    }
    storage.set(compact, &value);
    storage.extend_ttl(compact, extend_to, extend_to);
    true
}

/// Read `compact`, migrating from `legacy` on first access.
pub fn get_or_migrate<C, L, V>(env: &Env, compact: &C, legacy: &L, extend_to: u32) -> Option<V>
where
    C: IntoVal<Env, Val>,
    L: IntoVal<Env, Val>,
    V: IntoVal<Env, Val> + TryFromVal<Env, Val>,
{
    if let Some(value) = env.storage().persistent().get(compact) {
        return Some(value);
    }
    migrate_key::<C, L, V>(env, compact, legacy, extend_to);
    env.storage().persistent().get(compact)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use soroban_sdk::{contract, contracttype, testutils::Address as _, xdr::ToXdr};

    #[contract]
    struct KeyHost;

    /// A typical legacy key enum, as used across the templates.
    #[contracttype]
    #[derive(Clone)]
    enum LegacyKey {
        TotalSupply,
        Balance(Address),
        Allowance(Address),
        Proposal(u64),
    }

    const NS_TOKEN: u8 = NS_APP;
    const TOTAL_SUPPLY: u8 = 0x01;
    const BALANCE: u8 = 0x02;
    const ALLOWANCE: u8 = 0x03;
    const PROPOSAL: u8 = 0x04;

    fn xdr_len<K: IntoVal<Env, Val>>(env: &Env, key: K) -> u32 {
        key.to_xdr(env).len()
    }

    #[test]
    fn tag_packing_roundtrips_and_namespaces_do_not_collide() {
        for ns in [0u8, NS_COMMON, NS_APP, u8::MAX] {
            for tag in [0u8, 1, 0x7f, u8::MAX] {
                assert_eq!(split_tag(compact_tag(ns, tag)), (ns, tag));
            }
        }
        assert_ne!(compact_tag(NS_COMMON, 1), compact_tag(NS_APP, 1));
        assert_ne!(COMMON_ADMIN, COMMON_TOKEN);
    }

    #[test]
    fn unit_key_shrinks_from_32_to_8_bytes() {
        let env = Env::default();
        let legacy = xdr_len(&env, LegacyKey::TotalSupply);
        let compact = xdr_len(&env, compact_tag(NS_TOKEN, TOTAL_SUPPLY));
        assert_eq!(compact, 8);
        assert_eq!(legacy, 32);
        assert_eq!(legacy - compact, 24);
    }

    #[test]
    fn account_keys_are_smaller() {
        let env = Env::default();
        let who = Address::generate(&env);

        let legacy = xdr_len(&env, LegacyKey::Balance(who.clone()));
        let compact = xdr_len(&env, account_key(NS_TOKEN, BALANCE, &who));
        // "Balance" (7 B, padded to 8) costs 16 bytes as a symbol vs 8 as a tag.
        assert_eq!(legacy - compact, 8);

        let legacy = xdr_len(&env, LegacyKey::Allowance(who.clone()));
        let compact = xdr_len(&env, account_key(NS_TOKEN, ALLOWANCE, &who));
        // "Allowance" (9 B, padded to 12) costs 20 bytes vs 8.
        assert_eq!(legacy - compact, 12);
    }

    #[test]
    fn indexed_keys_are_smaller() {
        let env = Env::default();
        let legacy = xdr_len(&env, LegacyKey::Proposal(42));
        let compact = xdr_len(&env, indexed_key(NS_TOKEN, PROPOSAL, 42));
        assert!(compact < legacy, "compact {compact} >= legacy {legacy}");
    }

    #[test]
    fn compat_read_falls_back_to_legacy_without_writing() {
        let env = Env::default();
        let id = env.register(KeyHost, ());
        let compact = compact_tag(NS_TOKEN, TOTAL_SUPPLY);
        env.as_contract(&id, || {
            env.storage().persistent().set(&LegacyKey::TotalSupply, &1_000i128);

            assert_eq!(get_compat::<_, _, i128>(&env, &compact, &LegacyKey::TotalSupply), Some(1_000));
            // Still only under the legacy key.
            assert!(!env.storage().persistent().has(&compact));
            assert!(env.storage().persistent().has(&LegacyKey::TotalSupply));

            // A compact value takes precedence.
            env.storage().persistent().set(&compact, &2_000i128);
            assert_eq!(get_compat::<_, _, i128>(&env, &compact, &LegacyKey::TotalSupply), Some(2_000));
        });
    }

    #[test]
    fn migrate_moves_value_and_removes_legacy_entry() {
        let env = Env::default();
        let id = env.register(KeyHost, ());
        let who = Address::generate(&env);
        let compact = account_key(NS_TOKEN, BALANCE, &who);
        let legacy = LegacyKey::Balance(who.clone());
        env.as_contract(&id, || {
            env.storage().persistent().set(&legacy, &500i128);

            assert!(migrate_key::<_, _, i128>(&env, &compact, &legacy, 1_000));
            assert!(!env.storage().persistent().has(&legacy));
            assert_eq!(env.storage().persistent().get::<_, i128>(&compact), Some(500));

            // Idempotent: nothing left to migrate.
            assert!(!migrate_key::<_, _, i128>(&env, &compact, &legacy, 1_000));
            assert_eq!(env.storage().persistent().get::<_, i128>(&compact), Some(500));
        });
    }

    #[test]
    fn migrate_never_overwrites_compact_value() {
        let env = Env::default();
        let id = env.register(KeyHost, ());
        let compact = compact_tag(NS_TOKEN, TOTAL_SUPPLY);
        env.as_contract(&id, || {
            env.storage().persistent().set(&compact, &7i128);
            env.storage().persistent().set(&LegacyKey::TotalSupply, &3i128);

            assert!(!migrate_key::<_, _, i128>(&env, &compact, &LegacyKey::TotalSupply, 1_000));
            assert_eq!(env.storage().persistent().get::<_, i128>(&compact), Some(7));
            // The stale legacy entry is cleaned up.
            assert!(!env.storage().persistent().has(&LegacyKey::TotalSupply));
        });
    }

    #[test]
    fn get_or_migrate_migrates_on_first_read() {
        let env = Env::default();
        let id = env.register(KeyHost, ());
        let compact = compact_tag(NS_TOKEN, TOTAL_SUPPLY);
        env.as_contract(&id, || {
            assert_eq!(
                get_or_migrate::<_, _, i128>(&env, &compact, &LegacyKey::TotalSupply, 1_000),
                None
            );
            env.storage().persistent().set(&LegacyKey::TotalSupply, &9i128);
            assert_eq!(
                get_or_migrate::<_, _, i128>(&env, &compact, &LegacyKey::TotalSupply, 1_000),
                Some(9)
            );
            assert!(!env.storage().persistent().has(&LegacyKey::TotalSupply));
            assert_eq!(
                get_or_migrate::<_, _, i128>(&env, &compact, &LegacyKey::TotalSupply, 1_000),
                Some(9)
            );
        });
    }
}
