#![no_std]
#![deny(missing_docs)]
//! Merkle-proof airdrop contract template.
//!
//! An admin sets a merkle root describing the distribution; eligible accounts
//! claim their allocation by presenting a merkle proof. A single tree may
//! distribute any number of tokens, and claims may optionally be subject to a
//! linear vesting schedule. Duplicate claims are rejected on-chain.
//!
//! # Rate limiting
//!
//! The admin may call `set_rate_limit` to enforce a per-address sliding-window
//! rate limit on `claim` and `claim_batch`. Once configured, an address is
//! allowed at most `max_claims` calls within any `window_ledgers`-wide window.
//! Burst claiming by bots across sub-accounts is therefore limited to the
//! configured throughput regardless of how many accounts they control.
//!
//! # KYC attestation
//!
//! The admin may require KYC attestation by calling `set_kyc_required(true)`.
//! While enabled, `claim` and `claim_batch` reject any address that does not
//! have an on-chain attestation record (set by the admin via
//! `set_kyc_attestation`). The admin can revoke attestations by calling
//! `set_kyc_attestation(address, false)`.
//!
//! # Leaf format
//!
//! Every leaf is bound to the network, to this contract instance, to the
//! token being distributed, and to the allocation tier, so a proof cannot be
//! replayed on another network, another airdrop contract, for another token,
//! or under a different tier:
//!
//! ```text
//! leaf = sha256(
//!     "SOROBAN_AIRDROP_LEAF_V2"      // 23-byte ASCII domain separator
//!  || network_id                     // 32 bytes (sha256 of the network passphrase)
//!  || xdr(ScVal::Address(contract))  // this airdrop contract
//!  || xdr(ScVal::Address(recipient))
//!  || xdr(ScVal::Address(token))
//!  || amount                         // i128, 16-byte big-endian
//!  || tier                           // u32, 4-byte big-endian tier identifier
//! )
//! ```

use soroban_sdk::{
    Address, Bytes, BytesN, Env, Map, Vec, contract, contractimpl, token, xdr::ToXdr,
};

mod errors;
mod events;
mod storage;

pub use errors::AirdropError;
pub use storage::{DataKey, DecayConfig, RateLimitConfig, VestingConfig, VestingSchedule};

use soroban_common::{
    BPS_DENOMINATOR, LEDGER_BUMP_AMOUNT, LEDGER_LIFETIME_THRESHOLD, apply_bps_fee,
    check_and_record, verify_merkle_multi_proof, verify_merkle_proof,
};

/// Domain separator prepended to every leaf preimage.
pub const LEAF_DOMAIN: &[u8] = b"SOROBAN_AIRDROP_LEAF_V2";

/// Namespace discriminant passed to `check_and_record` for airdrop claims.
const RATE_LIMIT_NAMESPACE: u32 = 1;
/// Approximate ledger count for a 6-month vesting duration.
/// Stellar produces ~1 ledger per 5 seconds → 17_280 ledgers/day × 180 days.
pub const SIX_MONTHS_IN_LEDGERS: u32 = 3_110_400;

fn bump_instance(env: &Env) {
    soroban_common::extend_instance_ttl(env, LEDGER_LIFETIME_THRESHOLD, LEDGER_BUMP_AMOUNT);
}

/// Current campaign epoch (0 before the first governance root update).
fn current_epoch(env: &Env) -> u32 {
    env.storage()
        .instance()
        .get::<_, u32>(&DataKey::Epoch)
        .unwrap_or(0)
}

fn bump_persistent(env: &Env, key: &DataKey) {
    env.storage()
        .persistent()
        .extend_ttl(key, LEDGER_LIFETIME_THRESHOLD, LEDGER_BUMP_AMOUNT);
}

/// Compute the merkle leaf for `(recipient, token, amount, tier)` as described
/// in the crate-level docs.
pub fn compute_leaf(
    env: &Env,
    recipient: &Address,
    token: &Address,
    amount: i128,
    tier: u32,
) -> BytesN<32> {
    let mut data = Bytes::from_slice(env, LEAF_DOMAIN);
    data.append(&Bytes::from(env.ledger().network_id()));
    data.append(&env.current_contract_address().to_xdr(env));
    data.append(&recipient.clone().to_xdr(env));
    data.append(&token.clone().to_xdr(env));
    data.extend_from_array(&amount.to_be_bytes());
    data.extend_from_array(&tier.to_be_bytes());
    env.crypto().sha256(&data).into()
}

fn is_claimed(env: &Env, recipient: &Address, token: &Address) -> bool {
    env.storage()
        .persistent()
        .get::<_, bool>(&DataKey::Claimed(recipient.clone(), token.clone()))
        .unwrap_or(false)
}

fn total_locked(env: &Env, token: &Address) -> i128 {
    env.storage()
        .persistent()
        .get(&DataKey::TotalLocked(token.clone()))
        .unwrap_or(0)
}

fn set_total_locked(env: &Env, token: &Address, value: i128) {
    let key = DataKey::TotalLocked(token.clone());
    env.storage().persistent().set(&key, &value);
    bump_persistent(env, &key);
}

/// Ensure the contract holds at least `amount` of `token` beyond what is
/// already locked for existing vesting schedules.
fn ensure_available(env: &Env, token: &Address, amount: i128) -> Result<(), AirdropError> {
    let balance = token::Client::new(env, token).balance(&env.current_contract_address());
    let available = balance
        .checked_sub(total_locked(env, token))
        .ok_or(AirdropError::ArithmeticOverflow)?;
    if available < amount {
        return Err(AirdropError::InsufficientBalance);
    }
    Ok(())
}

/// Reject claims while the airdrop is emergency-paused.
fn require_not_paused(env: &Env) -> Result<(), AirdropError> {
    if env
        .storage()
        .instance()
        .get::<_, bool>(&DataKey::Paused)
        .unwrap_or(false)
    {
        return Err(AirdropError::Paused);
    }
    Ok(())
}

/// Check the per-address rate limit for `recipient`, returning an error if the
/// limit has been reached within the current sliding window.
fn check_rate_limit(env: &Env, recipient: &Address) -> Result<(), AirdropError> {
    let cfg: Option<RateLimitConfig> = env.storage().instance().get(&DataKey::RateLimitConfig);
    let Some(cfg) = cfg else {
        return Ok(());
    };
    if !check_and_record(
        env,
        RATE_LIMIT_NAMESPACE,
        recipient,
        cfg.window_ledgers,
        cfg.max_claims,
    ) {
        return Err(AirdropError::RateLimitExceeded);
    }
    Ok(())
}

/// Verify that `recipient` has a KYC attestation on-chain, if attestation is required.
fn check_kyc(env: &Env, recipient: &Address) -> Result<(), AirdropError> {
    let required: bool = env
        .storage()
        .instance()
        .get::<_, bool>(&DataKey::KycRequired)
        .unwrap_or(false);
    if !required {
        return Ok(());
    }
    let verified: bool = env
        .storage()
        .persistent()
        .get::<_, bool>(&DataKey::KycAttestation(recipient.clone()))
        .unwrap_or(false);
    if !verified {
        return Err(AirdropError::KycNotVerified);
    }
    Ok(())
}

/// Load the root, and reject if the claim window has closed or claims are paused.
fn load_claim_context(env: &Env) -> Result<BytesN<32>, AirdropError> {
    require_not_paused(env)?;
    if !env.storage().instance().has(&DataKey::Admin) {
        return Err(AirdropError::NotInitialized);
    }

    let root_bytes: Bytes = env
        .storage()
        .instance()
        .get(&DataKey::MerkleRoot(current_epoch(env)))
        .ok_or(AirdropError::RootNotSet)?;

    let deadline: u32 = env
        .storage()
        .instance()
        .get(&DataKey::ClaimDeadline)
        .ok_or(AirdropError::NotInitialized)?;
    if env.ledger().sequence() > deadline {
        return Err(AirdropError::ClaimWindowClosed);
    }

    root_bytes.try_into().map_err(|_| AirdropError::RootNotSet)
}

/// Claimable share (in basis points) for a claim at ledger `now`.
fn decay_bps(cfg: &DecayConfig, now: u32) -> u32 {
    if now <= cfg.start_ledger + cfg.full_window_ledgers {
        return BPS_DENOMINATOR as u32;
    }
    let elapsed = now - cfg.start_ledger - cfg.full_window_ledgers;
    let steps = elapsed / cfg.decay_step_ledgers;
    let reduction = steps
        .saturating_mul(cfg.decay_bps_per_step)
        .min(BPS_DENOMINATOR as u32 - cfg.floor_bps);
    (BPS_DENOMINATOR as u32 - reduction).max(cfg.floor_bps)
}

/// Apply the configured time decay to `amount`, returning the claimant's share
/// and the remainder that belongs to the campaign treasury.
fn decayed_amount(env: &Env, amount: i128) -> Result<(i128, i128), AirdropError> {
    let cfg: Option<DecayConfig> = env.storage().instance().get(&DataKey::DecayConfig);
    let Some(cfg) = cfg else {
        return Ok((amount, 0));
    };
    let bps = i128::from(decay_bps(&cfg, env.ledger().sequence()));
    let claimable = amount
        .checked_mul(bps)
        .and_then(|v| v.checked_div(BPS_DENOMINATOR))
        .ok_or(AirdropError::ArithmeticOverflow)?;
    let remainder = amount
        .checked_sub(claimable)
        .ok_or(AirdropError::ArithmeticOverflow)?;
    Ok((claimable, remainder))
}

/// Mark `(recipient, token)` claimed and pay out `amount`.
///
/// Routing logic:
/// - If a `ClaimThreshold` is set and `claimable >= threshold`, the full
///   claimable amount is locked into an internal 6-month linear vesting
///   schedule with no immediate liquid portion (unless a `VestingConfig` is
///   also present, in which case its `initial_unlock_bps` still applies).
/// - If no threshold is set, or `claimable < threshold`, the existing
///   `VestingConfig` split (if configured) is applied.
/// - Small / below-threshold claims are always transferred immediately.
///
/// When a decay schedule is configured, the decayed remainder is sent to the
/// treasury regardless of routing.
///
/// Callers must have already validated the proof, the claimed flag, rate limit,
/// KYC attestation, and the available balance.
fn settle_claim(
    env: &Env,
    recipient: &Address,
    token: &Address,
    amount: i128,
    tier: u32,
) -> Result<(), AirdropError> {
    let (claimable, remainder) = decayed_amount(env, amount)?;

    // Checks-effects-interactions: mark claimed before any transfer.
    let claimed_key = DataKey::Claimed(recipient.clone(), token.clone());
    env.storage().persistent().set(&claimed_key, &true);
    bump_persistent(env, &claimed_key);

    let tier_key = DataKey::ClaimedTier(recipient.clone(), token.clone());
    env.storage().persistent().set(&tier_key, &tier);
    bump_persistent(env, &tier_key);

    // Determine whether this claim is "large" (at or above the whale threshold).
    let threshold: Option<i128> = env.storage().instance().get(&DataKey::ClaimThreshold);
    let is_large = threshold.map_or(false, |t| claimable >= t);

    let (liquid, locked) = if is_large {
        // Large claim: route into 6-month vesting. Apply VestingConfig unlock
        // split if configured; otherwise 0% immediate (fully vested over time).
        let vesting: Option<VestingConfig> = env.storage().instance().get(&DataKey::VestingConfig);
        match vesting {
            Some(cfg) => {
                let liq = apply_bps_fee(claimable, cfg.initial_unlock_bps)
                    .ok_or(AirdropError::ArithmeticOverflow)?;
                let lck = claimable
                    .checked_sub(liq)
                    .ok_or(AirdropError::ArithmeticOverflow)?;
                (liq, lck)
            }
            None => (0i128, claimable),
        }
    } else {
        // Normal / small claim: apply VestingConfig split if configured.
        let vesting: Option<VestingConfig> = env.storage().instance().get(&DataKey::VestingConfig);
        match vesting {
            Some(cfg) => {
                let liq = apply_bps_fee(claimable, cfg.initial_unlock_bps)
                    .ok_or(AirdropError::ArithmeticOverflow)?;
                let lck = claimable
                    .checked_sub(liq)
                    .ok_or(AirdropError::ArithmeticOverflow)?;
                (liq, lck)
            }
            None => (claimable, 0i128),
        }
    };

    // Create vesting schedule for the locked portion.
    if locked > 0 {
        // For large claims without an explicit VestingConfig the duration is the
        // 6-month constant; otherwise use the configured duration.
        let duration = env
            .storage()
            .instance()
            .get::<_, VestingConfig>(&DataKey::VestingConfig)
            .map(|cfg| cfg.vesting_duration_ledgers)
            .unwrap_or(SIX_MONTHS_IN_LEDGERS);

        let schedule_key = DataKey::Vesting(recipient.clone(), token.clone());
        env.storage().persistent().set(
            &schedule_key,
            &VestingSchedule {
                total: locked,
                released: 0,
                start_ledger: env.ledger().sequence(),
                duration_ledgers: duration,
            },
        );
        bump_persistent(env, &schedule_key);

        let new_total = total_locked(env, token)
            .checked_add(locked)
            .ok_or(AirdropError::ArithmeticOverflow)?;
        set_total_locked(env, token, new_total);

        events::locked(env, recipient, token, locked);
    }

    if liquid > 0 {
        token::Client::new(env, token).transfer(
            &env.current_contract_address(),
            recipient,
            &liquid,
        );
    }

    if remainder > 0 {
        let treasury: Address = env
            .storage()
            .instance()
            .get(&DataKey::Treasury)
            .ok_or(AirdropError::NotInitialized)?;
        token::Client::new(env, token).transfer(
            &env.current_contract_address(),
            &treasury,
            &remainder,
        );
        events::decay_remainder(env, &treasury, token, remainder);
    }

    events::claimed(env, recipient, token, amount, tier);
    events::claimed(env, recipient, token, claimable, tier);
    Ok(())
}

/// Amount of `schedule` vested at `now`, clamped to `schedule.total`.
fn vested_amount(schedule: &VestingSchedule, now: u32) -> Result<i128, AirdropError> {
    let elapsed = now.saturating_sub(schedule.start_ledger);
    if schedule.duration_ledgers == 0 || elapsed >= schedule.duration_ledgers {
        return Ok(schedule.total);
    }
    schedule
        .total
        .checked_mul(i128::from(elapsed))
        .and_then(|v| v.checked_div(i128::from(schedule.duration_ledgers)))
        .ok_or(AirdropError::ArithmeticOverflow)
}

fn releasable_amount(schedule: &VestingSchedule, now: u32) -> Result<i128, AirdropError> {
    vested_amount(schedule, now)?
        .checked_sub(schedule.released)
        .ok_or(AirdropError::ArithmeticOverflow)
}

/// Merkle-proof airdrop contract.
///
/// Lifecycle:
/// 1. Admin calls `initialize` with the claim deadline and optional vesting configuration.
/// 2. Admin calls `set_root` with the merkle root of the airdrop distribution tree
///    and funds the contract with every token in the tree.
/// 3. Optionally, admin calls `set_rate_limit` and/or `set_kyc_required` to enforce
///    per-address claiming controls.
/// 4. Each eligible address calls `claim(recipient, token, amount, tier, proof)`, or a
///    relayer calls `claim_batch` with a single multi-proof (each recipient must
///    still authorize their own entry). Duplicate claims are rejected on-chain.
/// 5. If vesting is enabled, recipients call `release` to withdraw vested tokens.
///    still authorize their own entry). Duplicate claims are skipped rather than
///    reverting the whole batch.
/// 4. If vesting is enabled, recipients call `release` to withdraw vested tokens.
/// 5. After the claim deadline passes, the project treasury may call
///    `reclaim_unclaimed` to retrieve any tokens not yet claimed.
pub use contract::*;

mod contract {
    #![allow(missing_docs)]
    use super::*;

    #[contract]
    pub struct AirdropContract;

    #[contractimpl]
    impl AirdropContract {
        /// Initialize the airdrop contract.
        ///
        /// `vesting` is optional: when `Some`, every claim transfers
        /// `initial_unlock_bps` of the amount immediately and locks the rest
        /// in a linear vesting schedule of `vesting_duration_ledgers` ledgers.
        ///
        /// # Errors
        ///
        /// Returns [`AirdropError::AlreadyInitialized`] if already initialized.
        /// Returns [`AirdropError::InvalidVestingConfig`] if `initial_unlock_bps > 10_000`,
        /// or if part of the claim is locked but `vesting_duration_ledgers == 0`.
        pub fn initialize(
            env: Env,
            admin: Address,
            claim_deadline: u32,
            vesting: Option<VestingConfig>,
        ) -> Result<(), AirdropError> {
            if env.storage().instance().has(&DataKey::Admin) {
                return Err(AirdropError::AlreadyInitialized);
            }

            admin.require_auth();

            if let Some(cfg) = &vesting {
                let bps = i128::from(cfg.initial_unlock_bps);
                if bps > BPS_DENOMINATOR
                    || (bps < BPS_DENOMINATOR && cfg.vesting_duration_ledgers == 0)
                {
                    return Err(AirdropError::InvalidVestingConfig);
                }
                env.storage().instance().set(&DataKey::VestingConfig, cfg);
            }

            env.storage().instance().set(&DataKey::Admin, &admin);
            env.storage()
                .instance()
                .set(&DataKey::ClaimDeadline, &claim_deadline);
            bump_instance(&env);
            Ok(())
        }

        /// Set (or replace) the merkle root. Only the admin may call this.
        ///
        /// # Errors
        ///
        /// Returns [`AirdropError::NotInitialized`] if the contract has not been initialized.
        /// Returns [`AirdropError::Unauthorized`] if caller is not the admin.
        pub fn set_root(env: Env, root: BytesN<32>) -> Result<(), AirdropError> {
            let admin: Address = env
                .storage()
                .instance()
                .get(&DataKey::Admin)
                .ok_or(AirdropError::NotInitialized)?;

            admin.require_auth();

            let root_bytes = Bytes::from(root.clone());
            env.storage()
                .instance()
                .set(&DataKey::MerkleRoot(current_epoch(&env)), &root_bytes);
            bump_instance(&env);

            events::root_set(&env, &root_bytes);
            Ok(())
        }

        /// Pause or resume all claims. Only the admin may call this.
        ///
        /// Pausing is an emergency brake for a bad Merkle root or leaf list:
        /// `claim` and `claim_batch` all fail with
        /// [`AirdropError::Paused`] until the admin resumes the airdrop.
        pub fn set_paused(env: Env, paused: bool) -> Result<(), AirdropError> {
            let admin: Address = env
                .storage()
                .instance()
                .get(&DataKey::Admin)
                .ok_or(AirdropError::NotInitialized)?;
            admin.require_auth();
            env.storage().instance().set(&DataKey::Paused, &paused);
            bump_instance(&env);
            events::paused(&env, paused);
            Ok(())
        }

        /// Returns `true` while claims are emergency-paused.
        pub fn is_paused(env: Env) -> bool {
            env.storage()
                .instance()
                .get::<_, bool>(&DataKey::Paused)
                .unwrap_or(false)
        }

        /// Configure time-decaying claim windows and the treasury that receives
        /// the unclaimed decay remainder. Only the admin may call this.
        pub fn set_decay_config(
            env: Env,
            treasury: Address,
            config: DecayConfig,
        ) -> Result<(), AirdropError> {
            let admin: Address = env
                .storage()
                .instance()
                .get(&DataKey::Admin)
                .ok_or(AirdropError::NotInitialized)?;
            admin.require_auth();

            if config.decay_step_ledgers == 0
                || config.full_window_ledgers == 0
                || config.floor_bps > BPS_DENOMINATOR as u32
                || config.decay_bps_per_step > BPS_DENOMINATOR as u32
            {
                return Err(AirdropError::InvalidDecayConfig);
            }

            env.storage().instance().set(&DataKey::Treasury, &treasury);
            env.storage().instance().set(&DataKey::DecayConfig, &config);
            bump_instance(&env);
            events::decay_config_set(&env, &treasury, &config);
            Ok(())
        }

        /// Returns the configured decay schedule, if any.
        pub fn get_decay_config(env: Env) -> Option<DecayConfig> {
            env.storage().instance().get(&DataKey::DecayConfig)
        }

        /// Set the per-claim amount threshold above which claims are automatically
        /// routed into a 6-month internal vesting schedule.
        ///
        /// Claims with a claimable amount strictly below `threshold` are paid out
        /// immediately (or split per the `VestingConfig` if one is set). Claims
        /// at or above `threshold` are fully locked into the vesting schedule (again
        /// subject to any `initial_unlock_bps` in the `VestingConfig`).
        ///
        /// Only the admin may call this.
        pub fn set_claim_threshold(
            env: Env,
            threshold: i128,
        ) -> Result<(), AirdropError> {
            let admin: Address = env
                .storage()
                .instance()
                .get(&DataKey::Admin)
                .ok_or(AirdropError::NotInitialized)?;
            admin.require_auth();
            env.storage()
                .instance()
                .set(&DataKey::ClaimThreshold, &threshold);
            bump_instance(&env);
            Ok(())
        }

        /// Returns the configured claim threshold, if any.
        pub fn get_claim_threshold(env: Env) -> Option<i128> {
            env.storage().instance().get(&DataKey::ClaimThreshold)
        }

        /// Configure the DAO contract authorised to advance Merkle epochs.
        /// Only the admin may call this.
        pub fn set_governance(env: Env, governance: Address) -> Result<(), AirdropError> {
            let admin: Address = env
                .storage()
                .instance()
                .get(&DataKey::Admin)
                .ok_or(AirdropError::NotInitialized)?;
            admin.require_auth();
            env.storage()
                .instance()
                .set(&DataKey::Governance, &governance);
            bump_instance(&env);
            Ok(())
        }

        /// Install a new Merkle root for the next campaign epoch.
        ///
        /// Only the configured governance DAO may call this.
        pub fn update_root_by_governance(
            env: Env,
            new_root: BytesN<32>,
            new_deadline: u32,
        ) -> Result<(), AirdropError> {
            let governance: Address = env
                .storage()
                .instance()
                .get(&DataKey::Governance)
                .ok_or(AirdropError::NotInitialized)?;
            governance.require_auth();

            if !env.storage().instance().has(&DataKey::Admin) {
                return Err(AirdropError::NotInitialized);
            }

            let epoch: u32 = env
                .storage()
                .instance()
                .get::<_, u32>(&DataKey::Epoch)
                .unwrap_or(0)
                .get(&DataKey::Epoch)
                .unwrap_or(0u32)
                .checked_add(1)
                .ok_or(AirdropError::ArithmeticOverflow)?;

            let root_bytes = Bytes::from(new_root);
            // The new root is installed under the new epoch; claims read the
            // root for the current epoch, so this becomes the active root.
            let key = DataKey::MerkleRootEpoch(epoch);
            env.storage().instance().set(&key, &root_bytes);
            env.storage()
                .instance()
                .set(&DataKey::MerkleRoot(epoch), &root_bytes);
            env.storage().instance().set(&DataKey::Epoch, &epoch);
            env.storage()
                .instance()
                .set(&DataKey::ClaimDeadline, &new_deadline);
            bump_instance(&env);

            events::epoch_root_updated(&env, epoch, &root_bytes, new_deadline);
            Ok(())
        }

        /// Returns the current Merkle epoch (0 before the first governance update).
        pub fn get_epoch(env: Env) -> u32 {
            env.storage().instance().get(&DataKey::Epoch).unwrap_or(0)
        }

        /// Returns the configured governance address, if any.
        pub fn get_governance(env: Env) -> Option<Address> {
            env.storage().instance().get(&DataKey::Governance)
        }

        /// Configure per-address claiming rate limits.
        ///
        /// Any address that calls `claim` or is included in a `claim_batch` more than
        /// `max_claims` times within any sliding window of `window_ledgers` ledgers will
        /// have the call rejected with [`AirdropError::RateLimitExceeded`].
        ///
        /// Pass `window_ledgers = 0` to remove the rate limit entirely.
        ///
        /// Only the admin may call this.
        ///
        /// # Errors
        ///
        /// Returns [`AirdropError::NotInitialized`] if not initialized.
        /// Returns [`AirdropError::Unauthorized`] if caller is not the admin.
        pub fn set_rate_limit(
            env: Env,
            window_ledgers: u32,
            max_claims: u32,
        ) -> Result<(), AirdropError> {
            let admin: Address = env
                .storage()
                .instance()
                .get(&DataKey::Admin)
                .ok_or(AirdropError::NotInitialized)?;
            admin.require_auth();

            if window_ledgers == 0 {
                env.storage().instance().remove(&DataKey::RateLimitConfig);
            } else {
                env.storage().instance().set(
                    &DataKey::RateLimitConfig,
                    &RateLimitConfig {
                        window_ledgers,
                        max_claims,
                    },
                );
            }

            bump_instance(&env);
            events::rate_limit_set(&env, window_ledgers, max_claims);
            Ok(())
        }

        /// Returns the current rate-limit configuration, or `None` if none is set.
        pub fn get_rate_limit(env: Env) -> Option<RateLimitConfig> {
            env.storage().instance().get(&DataKey::RateLimitConfig)
        }

        /// Enable or disable the KYC attestation requirement for all claims.
        ///
        /// When `required` is `true`, any address without a verified on-chain KYC
        /// attestation (set via [`set_kyc_attestation`]) will have claims rejected
        /// with [`AirdropError::KycNotVerified`].
        ///
        /// Only the admin may call this.
        ///
        /// # Errors
        ///
        /// Returns [`AirdropError::NotInitialized`] if not initialized.
        /// Returns [`AirdropError::Unauthorized`] if caller is not the admin.
        pub fn set_kyc_required(env: Env, required: bool) -> Result<(), AirdropError> {
            let admin: Address = env
                .storage()
                .instance()
                .get(&DataKey::Admin)
                .ok_or(AirdropError::NotInitialized)?;
            admin.require_auth();
            env.storage()
                .instance()
                .set(&DataKey::KycRequired, &required);
            bump_instance(&env);
            Ok(())
        }

        /// Returns `true` while KYC attestation is required.
        pub fn is_kyc_required(env: Env) -> bool {
            env.storage()
                .instance()
                .get::<_, bool>(&DataKey::KycRequired)
                .unwrap_or(false)
        }

        /// Grant or revoke the KYC attestation for `address`.
        /// Claim `amount` of `token` under allocation `tier` by supplying a
        /// valid merkle proof.
        ///
        /// Only the admin may call this. Setting `verified = false` effectively
        /// revokes a previously granted attestation.
        ///
        /// # Errors
        ///
        /// Returns [`AirdropError::NotInitialized`] if not initialized.
        /// Returns [`AirdropError::Unauthorized`] if caller is not the admin.
        pub fn set_kyc_attestation(
            env: Env,
            address: Address,
            verified: bool,
        ) -> Result<(), AirdropError> {
            let admin: Address = env
                .storage()
                .instance()
                .get(&DataKey::Admin)
                .ok_or(AirdropError::NotInitialized)?;
            admin.require_auth();

            let key = DataKey::KycAttestation(address.clone());
            env.storage().persistent().set(&key, &verified);
            bump_persistent(&env, &key);

            events::kyc_attestation_set(&env, &address, verified);
            Ok(())
        }

        /// Returns `true` if `address` holds a valid KYC attestation.
        pub fn is_kyc_verified(env: Env, address: Address) -> bool {
            env.storage()
                .persistent()
                .get::<_, bool>(&DataKey::KycAttestation(address))
                .unwrap_or(false)
        }

        /// Claim `amount` of `token` under allocation `tier` by supplying a valid merkle proof.
        ///
        /// The tree must contain the leaf `(recipient, token, amount, tier)`. A recipient may
        /// claim each token in the tree once. `recipient` must authorize the call, so a copied
        /// proof cannot be submitted by a front-runner, and tokens are only ever paid to
        /// `recipient`.
        ///
        /// If a rate limit is configured, bursting beyond `max_claims` within the window
        /// returns [`AirdropError::RateLimitExceeded`]. If KYC is required and the recipient
        /// is not attested, returns [`AirdropError::KycNotVerified`].
        ///
        /// Large claims (at or above the configured `ClaimThreshold`) are
        /// automatically routed into a 6-month internal vesting schedule.
        ///
        /// # Errors
        ///
        /// Returns [`AirdropError::NotInitialized`] if not initialized.
        /// Returns [`AirdropError::RootNotSet`] if no merkle root has been set.
        /// Returns [`AirdropError::ClaimWindowClosed`] if the claim deadline has passed.
        /// Returns [`AirdropError::InvalidAmount`] if `amount <= 0`.
        /// Returns [`AirdropError::RateLimitExceeded`] if the per-ledger rate limit is hit.
        /// Returns [`AirdropError::KycNotVerified`] if KYC is required and not verified.
        /// Returns [`AirdropError::AlreadyClaimed`] if this `(recipient, token)` already claimed.
        /// Returns [`AirdropError::InvalidProof`] if the merkle proof does not verify.
        /// Returns [`AirdropError::InsufficientBalance`] if the contract cannot cover the claim.
        pub fn claim(
            env: Env,
            recipient: Address,
            token: Address,
            amount: i128,
            tier: u32,
            proof: Vec<BytesN<32>>,
        ) -> Result<(), AirdropError> {
            recipient.require_auth();

            let root = load_claim_context(&env)?;

            if amount <= 0 {
                return Err(AirdropError::InvalidAmount);
            }

            // Rate limit and KYC checks before proof verification.
            check_rate_limit(&env, &recipient)?;
            check_kyc(&env, &recipient)?;

            if is_claimed(&env, &recipient, &token) {
                return Err(AirdropError::AlreadyClaimed);
            }

            let leaf = compute_leaf(&env, &recipient, &token, amount, tier);
            if !verify_merkle_proof(&env, &leaf, &proof, &root) {
                return Err(AirdropError::InvalidProof);
            }

            ensure_available(&env, &token, amount)?;

            settle_claim(&env, &recipient, &token, amount, tier)?;
            bump_instance(&env);
            Ok(())
        }

        /// Batch-claim for multiple `(recipient, token, amount, tier)` entries using
        /// a single merkle multi-proof.
        ///
        /// A relayer may submit on behalf of recipients, but every recipient must authorize
        /// the invocation (`require_auth`). Rate limit and KYC checks are applied per
        /// recipient before any state change. All-or-nothing: if any entry is invalid,
        /// nothing is claimed.
        /// Unlike the previous all-or-nothing behaviour, this implementation is
        /// **best-effort**: entries that are already claimed, have an invalid amount,
        /// or contain a duplicate `(recipient, token)` pair are silently skipped so
        /// that one bad entry does not roll back valid claims in the same batch.
        ///
        /// The multi-proof is still verified over ALL leaves (including skipped ones)
        /// before any state change, so the Merkle integrity check is not weakened.
        ///
        /// A relayer may submit on behalf of recipients, but every recipient
        /// must authorize the invocation (`require_auth`), so a relayer or a
        /// front-runner cannot force a claim the recipient did not sign for.
        ///
        /// # Errors
        ///
        /// Returns [`AirdropError::NotInitialized`] if not initialized.
        /// Returns [`AirdropError::RootNotSet`] if no merkle root has been set.
        /// Returns [`AirdropError::ClaimWindowClosed`] if the claim deadline has passed.
        /// Returns [`AirdropError::EmptyBatch`] if `entries` is empty.
        /// Returns [`AirdropError::InvalidAmount`] if any entry has `amount <= 0`.
        /// Returns [`AirdropError::DuplicateEntry`] if a `(recipient, token)` pair repeats.
        /// Returns [`AirdropError::RateLimitExceeded`] if any recipient hit the rate limit.
        /// Returns [`AirdropError::KycNotVerified`] if any recipient lacks KYC attestation.
        /// Returns [`AirdropError::AlreadyClaimed`] if any entry has already been claimed.
        /// Returns [`AirdropError::InvalidProof`] if the multi-proof does not verify.
        /// Returns [`AirdropError::InsufficientBalance`] if the contract cannot cover a valid token total.
        pub fn claim_batch(
            env: Env,
            entries: Vec<(Address, Address, i128, u32)>,
            proof: Vec<BytesN<32>>,
            proof_flags: Vec<bool>,
        ) -> Result<(), AirdropError> {
            let root = load_claim_context(&env)?;

            if entries.is_empty() {
                return Err(AirdropError::EmptyBatch);
            }

            // --- Require auth and build leaves for ALL entries (proof covers everything) ---
            let mut authorized: Map<Address, bool> = Map::new(&env);
            let mut leaves: Vec<BytesN<32>> = Vec::new(&env);

            for (recipient, token, amount, tier) in entries.iter() {
                // Every recipient must have signed, even if their entry will be skipped.
                if !authorized.contains_key(recipient.clone()) {
                    recipient.require_auth();
                    authorized.set(recipient.clone(), true);
                }
                leaves.push_back(compute_leaf(&env, &recipient, &token, amount, tier));
            }

            // Verify the multi-proof over all leaves before touching state.
            if !verify_merkle_multi_proof(&env, &leaves, &proof, &proof_flags, &root) {
                return Err(AirdropError::InvalidProof);
            }

            // --- Best-effort settle: skip invalid / already-claimed entries ---
            // Track seen pairs and per-token totals for entries we will actually process.
            let mut seen: Map<(Address, Address), bool> = Map::new(&env);
            let mut totals: Map<Address, i128> = Map::new(&env);
            let mut valid: Vec<(Address, Address, i128, u32)> = Vec::new(&env);

            for (recipient, token, amount, tier) in entries.iter() {
                // Skip zero / negative amounts.
                if amount <= 0 {
                    continue;
                }

                // Per-recipient rate limit and KYC checks (all-or-nothing with the batch).
                check_rate_limit(&env, &recipient)?;
                check_kyc(&env, &recipient)?;

                // Skip duplicate (recipient, token) pairs within this batch.
                let pair = (recipient.clone(), token.clone());
                if seen.contains_key(pair.clone()) {
                    continue;
                }
                seen.set(pair, true);

                // Skip already-claimed entries — do not revert.
                if is_claimed(&env, &recipient, &token) {
                    continue;
                }

                let total = totals
                    .get(token.clone())
                    .unwrap_or(0)
                    .checked_add(amount)
                    .ok_or(AirdropError::ArithmeticOverflow)?;
                totals.set(token.clone(), total);
                valid.push_back((recipient, token, amount, tier));
            }

            // Check available balance per token for the valid subset.
            for (token, total) in totals.iter() {
                ensure_available(&env, &token, total)?;
            }

            // Apply state changes and transfers for valid entries only.
            for (recipient, token, amount, tier) in valid.iter() {
                settle_claim(&env, &recipient, &token, amount, tier)?;
            }

            bump_instance(&env);
            Ok(())
        }

        /// Withdraw all unclaimed (and unlocked) tokens of `token` to the treasury
        /// after the claim deadline has passed.
        ///
        /// Only callable after the claim deadline. No admin auth is required: once
        /// the deadline has passed the reclamation is permissionless so the treasury
        /// address set via `set_decay_config` can recover funds without further
        /// admin involvement.
        ///
        /// The amount transferred is `token_balance - total_locked(token)`, i.e. every
        /// token that has not been claimed and is not already committed to a vesting
        /// schedule.
        ///
        /// # Errors
        ///
        /// Returns [`AirdropError::NotInitialized`] if not initialized.
        /// Returns [`AirdropError::ClaimNotExpired`] if the claim deadline has not yet passed.
        /// Returns [`AirdropError::NotInitialized`] if no treasury address has been configured.
        pub fn reclaim_unclaimed(env: Env, token: Address) -> Result<i128, AirdropError> {
            if !env.storage().instance().has(&DataKey::Admin) {
                return Err(AirdropError::NotInitialized);
            }

            let deadline: u32 = env
                .storage()
                .instance()
                .get(&DataKey::ClaimDeadline)
                .ok_or(AirdropError::NotInitialized)?;

            // Must be strictly after the deadline.
            if env.ledger().sequence() <= deadline {
                return Err(AirdropError::ClaimNotExpired);
            }

            let treasury: Address = env
                .storage()
                .instance()
                .get(&DataKey::Treasury)
                .ok_or(AirdropError::NotInitialized)?;

            let balance =
                token::Client::new(&env, &token).balance(&env.current_contract_address());
            let locked = total_locked(&env, &token);
            let reclaimable = balance
                .checked_sub(locked)
                .ok_or(AirdropError::ArithmeticOverflow)?;

            if reclaimable <= 0 {
                return Ok(0);
            }

            token::Client::new(&env, &token).transfer(
                &env.current_contract_address(),
                &treasury,
                &reclaimable,
            );

            events::reclaimed(&env, &treasury, &token, reclaimable);
            bump_instance(&env);
            Ok(reclaimable)
        }

        /// Release all currently vested tokens of `token` to `recipient`.
        ///
        /// # Errors
        ///
        /// Returns [`AirdropError::NoVestingSchedule`] if `recipient` has no schedule for `token`.
        /// Returns [`AirdropError::NothingToRelease`] if nothing new has vested.
        pub fn release(env: Env, recipient: Address, token: Address) -> Result<i128, AirdropError> {
            recipient.require_auth();

            let key = DataKey::Vesting(recipient.clone(), token.clone());
            let mut schedule: VestingSchedule = env
                .storage()
                .persistent()
                .get(&key)
                .ok_or(AirdropError::NoVestingSchedule)?;

            let amount = releasable_amount(&schedule, env.ledger().sequence())?;
            if amount <= 0 {
                return Err(AirdropError::NothingToRelease);
            }

            schedule.released = schedule
                .released
                .checked_add(amount)
                .ok_or(AirdropError::ArithmeticOverflow)?;
            env.storage().persistent().set(&key, &schedule);
            bump_persistent(&env, &key);

            let remaining_locked = total_locked(&env, &token)
                .checked_sub(amount)
                .ok_or(AirdropError::ArithmeticOverflow)?;
            set_total_locked(&env, &token, remaining_locked);

            token::Client::new(&env, &token).transfer(
                &env.current_contract_address(),
                &recipient,
                &amount,
            );

            events::released(&env, &recipient, &token, amount);
            Ok(amount)
        }

        /// Returns `true` if `address` has already claimed its `token` allocation.
        pub fn is_claimed(env: Env, address: Address, token: Address) -> bool {
            is_claimed(&env, &address, &token)
        }

        /// Returns the tier under which `address` claimed its `token` allocation, or `None`.
        pub fn get_claimed_tier(env: Env, address: Address, token: Address) -> Option<u32> {
            env.storage()
                .persistent()
                .get(&DataKey::ClaimedTier(address, token))
        }

        /// Returns the current merkle root, or `None` if not set.
        pub fn get_root(env: Env) -> Option<Bytes> {
            env.storage()
                .instance()
                .get(&DataKey::MerkleRoot(current_epoch(&env)))
        }

        /// Returns the vesting configuration, or `None` if claims are fully liquid.
        pub fn get_vesting_config(env: Env) -> Option<VestingConfig> {
            env.storage().instance().get(&DataKey::VestingConfig)
        }

        /// Returns the vesting schedule for `(recipient, token)`, if any.
        pub fn get_vesting(
            env: Env,
            recipient: Address,
            token: Address,
        ) -> Option<VestingSchedule> {
            env.storage()
                .persistent()
                .get(&DataKey::Vesting(recipient, token))
        }

        /// Returns the amount of `token` that `recipient` could `release` right now.
        pub fn releasable(env: Env, recipient: Address, token: Address) -> i128 {
            env.storage()
                .persistent()
                .get::<_, VestingSchedule>(&DataKey::Vesting(recipient, token))
                .and_then(|s| releasable_amount(&s, env.ledger().sequence()).ok())
                .unwrap_or(0)
        }

        /// Returns the total amount of `token` still locked in vesting schedules.
        pub fn total_locked(env: Env, token: Address) -> i128 {
            total_locked(&env, &token)
        }
    }
}

#[cfg(test)]
mod test;
