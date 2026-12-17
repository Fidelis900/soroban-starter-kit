//! Instance-storage TTL bump helper (issue #1506).
//!
//! A contract's instance storage (its code reference plus every
//! `env.storage().instance()` key) shares a single TTL. If no invocation bumps
//! it, the instance is archived and every call fails until it is restored.
//!
//! Every state-mutating entry point in the templates therefore finishes with
//! a call to [`extend_instance_ttl`] (usually through a crate-local
//! `bump_instance` / `bump` wrapper or [`bump_instance_default`]). An
//! actively used contract keeps itself alive, and an idle one only pays rent
//! for the remaining bumped window.
//!
//! `extend_ttl(threshold, extend_to)` is a no-op while the current TTL is above
//! `threshold`, so calling it on every mutation is cheap: the ledger entry is
//! only rewritten roughly once per `extend_to - threshold` ledgers.

use soroban_sdk::Env;

/// Default instance TTL threshold: bump once fewer than ~7 days remain.
pub const INSTANCE_TTL_THRESHOLD: u32 = crate::LEDGER_LIFETIME_THRESHOLD;

/// Default instance TTL target: extend to ~30 days.
pub const INSTANCE_TTL_EXTEND_TO: u32 = crate::LEDGER_BUMP_AMOUNT;

/// Extend the current contract's instance storage TTL to `extend_to` ledgers
/// if it is at or below `threshold`.
///
/// Calls `env.storage().instance().extend_ttl(threshold, extend_to)`.
/// `extend_to` must not exceed the network's maximum entry TTL, and should be
/// greater than `threshold` so that a bump actually buys headroom.
///
/// # Examples
///
/// ```ignore
/// use soroban_common::ttl::{extend_instance_ttl, INSTANCE_TTL_THRESHOLD, INSTANCE_TTL_EXTEND_TO};
///
/// pub fn deposit(env: Env, from: Address, amount: i128) {
///     // ... mutate state ...
///     extend_instance_ttl(&env, INSTANCE_TTL_THRESHOLD, INSTANCE_TTL_EXTEND_TO);
/// }
/// ```
pub fn extend_instance_ttl(env: &Env, threshold: u32, extend_to: u32) {
    env.storage().instance().extend_ttl(threshold, extend_to);
}

/// [`extend_instance_ttl`] with [`INSTANCE_TTL_THRESHOLD`] and
/// [`INSTANCE_TTL_EXTEND_TO`].
pub fn bump_instance_default(env: &Env) {
    extend_instance_ttl(env, INSTANCE_TTL_THRESHOLD, INSTANCE_TTL_EXTEND_TO);
}

#[cfg(test)]
mod tests {
    #![allow(clippy::arithmetic_side_effects)]

    use super::*;
    use soroban_sdk::{
        Address, contract,
        testutils::{Ledger as _, storage::Instance as _},
    };

    #[contract]
    struct TtlHost;

    fn setup() -> (Env, Address) {
        let env = Env::default();
        env.ledger().with_mut(|l| {
            l.sequence_number = 1_000;
            l.min_persistent_entry_ttl = 4_096;
            l.max_entry_ttl = 6_312_000;
        });
        let id = env.register(TtlHost, ());
        (env, id)
    }

    fn instance_ttl(env: &Env, id: &Address) -> u32 {
        env.as_contract(id, || env.storage().instance().get_ttl())
    }

    #[test]
    fn bumps_when_ttl_at_or_below_threshold() {
        let (env, id) = setup();
        assert!(instance_ttl(&env, &id) < INSTANCE_TTL_THRESHOLD);

        env.as_contract(&id, || {
            extend_instance_ttl(&env, INSTANCE_TTL_THRESHOLD, INSTANCE_TTL_EXTEND_TO);
        });
        assert_eq!(instance_ttl(&env, &id), INSTANCE_TTL_EXTEND_TO);
    }

    #[test]
    fn no_op_when_ttl_above_threshold() {
        let (env, id) = setup();
        env.as_contract(&id, || extend_instance_ttl(&env, 10_000, 50_000));
        assert_eq!(instance_ttl(&env, &id), 50_000);

        // 50_000 > 1_000: the second call must not shorten or rewrite the TTL.
        env.as_contract(&id, || extend_instance_ttl(&env, 1_000, 2_000));
        assert_eq!(instance_ttl(&env, &id), 50_000);
    }

    #[test]
    fn re_bumps_after_ledgers_elapse() {
        let (env, id) = setup();
        env.as_contract(&id, || extend_instance_ttl(&env, 1_000, 5_000));
        assert_eq!(instance_ttl(&env, &id), 5_000);

        // Let the TTL decay below the threshold, then bump again.
        env.ledger().with_mut(|l| l.sequence_number += 4_500);
        assert_eq!(instance_ttl(&env, &id), 500);
        env.as_contract(&id, || extend_instance_ttl(&env, 1_000, 5_000));
        assert_eq!(instance_ttl(&env, &id), 5_000);
    }

    #[test]
    fn default_bump_uses_shared_constants() {
        let (env, id) = setup();
        env.as_contract(&id, || bump_instance_default(&env));
        assert_eq!(instance_ttl(&env, &id), INSTANCE_TTL_EXTEND_TO);
        assert!(INSTANCE_TTL_THRESHOLD < INSTANCE_TTL_EXTEND_TO);
    }

    #[test]
    fn legacy_helpers_delegate_to_extend_instance_ttl() {
        let (env, id) = setup();
        env.as_contract(&id, || crate::bump_instance(&env));
        assert_eq!(instance_ttl(&env, &id), INSTANCE_TTL_EXTEND_TO);

        let (env, id) = setup();
        env.as_contract(&id, || crate::extend_ttl_instance(&env, 10_000, 20_000));
        assert_eq!(instance_ttl(&env, &id), 20_000);
    }
}
