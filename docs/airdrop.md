# Airdrop Contract Guide

This document describes the configuration, claim lifecycle, allocation tiers, time-decaying claim windows, vesting & whale-threshold routing, rate limiting, KYC attestation gating, and governance root updates for the Soroban `AirdropContract` (`contracts/airdrop/src/lib.rs`).

## Table of Contents

- [Overview & Leaf Format](#overview--leaf-format)
- [Configuration & Admin Controls](#configuration--admin-controls)
- [Claim Lifecycle](#claim-lifecycle)
- [Allocation Tiers](#allocation-tiers)
- [Time-Decaying Claim Windows](#time-decaying-claim-windows)
- [Vesting & Whale Threshold Routing](#vesting--whale-threshold-routing)
- [Rate Limiting](#rate-limiting)
- [KYC Attestation Gating](#kyc-attestation-gating)
- [Governance Root Updates (Epochs)](#governance-root-updates-epochs)
- [Public Entry Points Reference](#public-entry-points-reference)
- [Worked Configuration Example](#worked-configuration-example)
- [Events & Error Codes](#events--error-codes)

---

## Overview & Leaf Format

The `AirdropContract` is a Merkle-proof token distribution contract. An admin installs a 32-byte Merkle root describing eligible `(recipient, token, amount, tier)` allocations and funds the contract with the distributed tokens. A single Merkle tree can distribute multiple tokens and multiple allocation tiers.

Every leaf is domain-separated and bound to the network, the contract instance, the token, and the allocation tier to prevent cross-network, cross-contract, cross-token, or cross-tier replay:

```text
leaf = sha256(
    "SOROBAN_AIRDROP_LEAF_V2"      // 23-byte ASCII domain separator (LEAF_DOMAIN)
 || network_id                     // 32 bytes (sha256 of network passphrase)
 || xdr(ScVal::Address(contract))  // this airdrop contract address
 || xdr(ScVal::Address(recipient))
 || xdr(ScVal::Address(token))
 || amount                         // i128, 16-byte big-endian
 || tier                           // u32, 4-byte big-endian tier identifier
)
```

---

## Configuration & Admin Controls

1. **`initialize(admin, claim_deadline, vesting)`**: Sets the `admin` (requires `admin.require_auth()`), the `claim_deadline` ledger sequence, and an optional `VestingConfig { initial_unlock_bps, vesting_duration_ledgers }`.
   - Fails with `AlreadyInitialized` if already initialized.
   - Fails with `InvalidVestingConfig` if `initial_unlock_bps > 10_000` or if `initial_unlock_bps < 10_000` while `vesting_duration_ledgers == 0`.
2. **`set_root(root)`**: Admin sets or replaces the 32-byte Merkle root for the current epoch. Emits `root_set`.
3. **`set_paused(paused)` / `is_paused()`**: Emergency brake. When `paused == true`, `claim` and `claim_batch` fail with `Paused`. Emits `paused`.
4. **`set_decay_config(treasury, config)` / `get_decay_config()`**: Configures the `Treasury` address and `DecayConfig` time-decay schedule. Emits `decay_cfg_set`.
5. **`set_claim_threshold(threshold)` / `get_claim_threshold()`**: Configures the per-claim amount threshold (`ClaimThreshold`) at or above which claims are routed into an internal 6-month linear vesting schedule.
6. **`set_rate_limit(window_ledgers, max_claims)` / `get_rate_limit()`**: Configures per-address sliding-window rate limiting. Passing `window_ledgers = 0` removes the rate limit. Emits `rate_limit_set`.
7. **`set_kyc_required(required)` / `is_kyc_required()`**: Enables or disables mandatory on-chain KYC attestation for all claims.
8. **`set_kyc_attestation(address, verified)` / `is_kyc_verified(address)`**: Grants (`true`) or revokes (`false`) KYC attestation for `address`. Emits `kyc_attestation_set`.
9. **`set_governance(governance)` / `get_governance()`**: Authorizes a governance DAO address to call `update_root_by_governance`.

---

## Claim Lifecycle

1. **Setup**: Admin calls `initialize`, `set_root`, and any optional feature setters (`set_decay_config`, `set_claim_threshold`, `set_rate_limit`, `set_kyc_required`, `set_kyc_attestation`, `set_governance`), then transfers sufficient tokens into the contract.
2. **Single Claim (`claim`)**:
   - `recipient.require_auth()` is enforced so a copied proof cannot be front-run.
   - Checks that the contract is initialized, not paused, `MerkleRoot` is set for the current epoch, and `env.ledger().sequence() <= claim_deadline`.
   - Validates `amount > 0`, per-address rate limit (`check_rate_limit`), KYC attestation (`check_kyc`), and `!is_claimed(recipient, token)`.
   - Computes the V2 leaf and verifies the Merkle proof against the active root.
   - Verifies `available_balance = contract_balance - total_locked >= amount`.
   - Marks `(recipient, token)` as claimed, records `ClaimedTier`, applies decay, routes liquid vs. locked vesting amounts, transfers `liquid` to `recipient` and `remainder` to `treasury`, and emits `claimed`.
3. **Batch Claim (`claim_batch`)**:
   - Accepts `entries: Vec<(Address, Address, i128, u32)>`, `proof`, and `proof_flags`.
   - Rejects empty batches (`EmptyBatch`). Every recipient in `entries` must authorize (`require_auth`), and the Merkle multi-proof is verified over **all** leaves before any state change.
   - **Best-effort settlement**: Entries with `amount <= 0`, duplicate `(recipient, token)` pairs in the same batch, or already-claimed `(recipient, token)` pairs are skipped rather than reverting the whole batch. Rate-limit and KYC checks still apply per valid recipient and will revert the batch if violated.
4. **Vesting Release (`release`)**:
   - Recipients with a `VestingSchedule` call `release(recipient, token)` (requires `recipient.require_auth()`) to withdraw linearly vested tokens. Updates `schedule.released` and decrements `TotalLocked`, emitting `released`.
5. **Post-Deadline Reclamation (`reclaim_unclaimed`)**:
   - Once `env.ledger().sequence() > claim_deadline`, anyone may permissionlessly call `reclaim_unclaimed(token)` to transfer `contract_balance - total_locked(token)` to the configured `Treasury`. Emits `reclaimed`.

---

## Allocation Tiers

Each Merkle leaf includes a `tier: u32` identifier (e.g., `0` = Community, `1` = Early Adopter, `2` = Core Contributor).

- The tier is bound into the leaf hash (`compute_leaf`), preventing a claimant from claiming under a different tier than the one committed in the Merkle tree.
- On settlement, the contract persists `DataKey::ClaimedTier(recipient, token)` (readable via `get_claimed_tier(address, token)`).
- The `claimed` event publishes `(symbol_short!("claimed"), tier)` as topics and `(recipient, token, amount, tier)` as data, allowing off-chain indexers to filter claims by tier.

---

## Time-Decaying Claim Windows

When `DecayConfig` is set via `set_decay_config(treasury, config)`, late claims receive a reduced percentage of their leaf allocation, with the unclaimed remainder forwarded to `treasury`:

```rust
pub struct DecayConfig {
    pub start_ledger: u32,
    pub full_window_ledgers: u32,
    pub decay_step_ledgers: u32,
    pub decay_bps_per_step: u32,
    pub floor_bps: u32,
}
```

- **Full reward window**: For `now <= start_ledger + full_window_ledgers`, the claimant receives `10_000` bps (100%).
- **Stepwise decay**: After the full window, `steps = (now - start_ledger - full_window_ledgers) / decay_step_ledgers`. Each step reduces the claimable share by `decay_bps_per_step` basis points.
- **Floor**: The share never drops below `floor_bps`.
- **Remainder routing**: `claimable = amount * bps / 10_000` and `remainder = amount - claimable`. If `remainder > 0`, it is transferred to `treasury` and emits `decay_rem`.

Validation rejects `decay_step_ledgers == 0`, `floor_bps > 10_000`, or `decay_bps_per_step > 10_000` with `InvalidDecayConfig`.

---

## Vesting & Whale Threshold Routing

Claims can be split into an immediate liquid payout and a linear `VestingSchedule` (`total`, `released`, `start_ledger`, `duration_ledgers`):

- **Standard `VestingConfig`**: When configured at `initialize`, `liquid = claimable * initial_unlock_bps / 10_000` is transferred immediately and `locked = claimable - liquid` vests linearly over `vesting_duration_ledgers`.
- **Whale `ClaimThreshold`**: When `set_claim_threshold(threshold)` is set and `claimable >= threshold`:
  - If `VestingConfig` is **not** set, `100%` of `claimable` is locked (`liquid = 0`) over `SIX_MONTHS_IN_LEDGERS` (`3_110_400` ledgers, ~180 days at 5s/ledger).
  - If `VestingConfig` **is** set, its `initial_unlock_bps` and `vesting_duration_ledgers` are used for the locked schedule.
- **Below threshold / no threshold**: If `VestingConfig` is absent, `100%` of `claimable` is transferred immediately.

Vested tokens unlock linearly: `vested = total * elapsed / duration_ledgers` (clamped to `total` once `elapsed >= duration_ledgers`). Locked balances are tracked per token in `TotalLocked(token)` so `reclaim_unclaimed` and `ensure_available` never touch funds committed to active vesting schedules.

---

## Rate Limiting

The admin can enforce a per-address sliding-window rate limit via `set_rate_limit(window_ledgers, max_claims)`:

- Uses `soroban_common::check_and_record` under `RATE_LIMIT_NAMESPACE = 1`.
- An address is allowed at most `max_claims` successful checks within any `window_ledgers`-wide sliding window across `claim` and `claim_batch`.
- Exceeding the limit returns `AirdropError::RateLimitExceeded`.
- Setting `window_ledgers = 0` removes the rate limit configuration.

---

## KYC Attestation Gating

When compliance gating is enabled via `set_kyc_required(true)`:

- `claim` and `claim_batch` check `DataKey::KycAttestation(recipient)` in persistent storage.
- Any recipient without `true` fails with `AirdropError::KycNotVerified`.
- The admin grants or revokes attestations individually with `set_kyc_attestation(address, verified)`.
- Off-chain callers can query status with `is_kyc_verified(address)` and `is_kyc_required()`.

---

## Governance Root Updates (Epochs)

To support multi-phase campaigns without redeploying the contract:

1. Admin calls `set_governance(dao_address)` to register the authorized governance contract.
2. The governance contract calls `update_root_by_governance(new_root, new_deadline)` (requires `governance.require_auth()`).
3. The contract increments `Epoch` (starting from `0` before the first governance update), stores `new_root` under `MerkleRoot(epoch)` and `MerkleRootEpoch(epoch)`, and updates `ClaimDeadline` to `new_deadline`.
4. Emits `epoch_root_upd(epoch)` with `(root, new_deadline)`.
5. **Shared claimed bitmap**: `Claimed(recipient, token)` persists across epochs, preventing an address from claiming the same token twice across epoch transitions.

---

## Public Entry Points Reference

### Admin & Governance Configuration
| Entry Point | Auth | Description |
|---|---|---|
| `initialize(admin, claim_deadline, vesting)` | `admin` | Initializes admin, claim deadline, and optional `VestingConfig`. |
| `set_root(root)` | `admin` | Sets the 32-byte Merkle root for the current epoch. |
| `set_paused(paused)` | `admin` | Pauses or resumes `claim` and `claim_batch`. |
| `set_decay_config(treasury, config)` | `admin` | Configures `DecayConfig` and `Treasury` for decay remainders and reclamation. |
| `set_claim_threshold(threshold)` | `admin` | Sets the whale threshold above which claims route into vesting. |
| `set_governance(governance)` | `admin` | Sets the governance DAO address authorized to advance epochs. |
| `update_root_by_governance(new_root, new_deadline)` | `governance` | Advances `Epoch`, installs `new_root`, and updates `ClaimDeadline`. |
| `set_rate_limit(window_ledgers, max_claims)` | `admin` | Sets or clears (`window_ledgers = 0`) per-address rate limiting. |
| `set_kyc_required(required)` | `admin` | Enables or disables mandatory KYC attestation for claims. |
| `set_kyc_attestation(address, verified)` | `admin` | Grants or revokes KYC attestation for `address`. |

### Claiming, Vesting & Reclamation
| Entry Point | Auth | Description |
|---|---|---|
| `claim(recipient, token, amount, tier, proof)` | `recipient` | Claims a single allocation using a Merkle proof. |
| `claim_batch(entries, proof, proof_flags)` | All `recipient`s | Best-effort batch claim using a Merkle multi-proof. |
| `release(recipient, token)` | `recipient` | Withdraws currently vested tokens from a `VestingSchedule`. |
| `reclaim_unclaimed(token)` | Permissionless | Transfers `balance - total_locked` to `Treasury` after `claim_deadline`. |

### Read-Only Queries
| Entry Point | Returns | Description |
|---|---|---|
| `is_paused()` | `bool` | Returns `true` if claims are paused. |
| `get_decay_config()` | `Option<DecayConfig>` | Returns the active decay configuration, if any. |
| `get_claim_threshold()` | `Option<i128>` | Returns the whale vesting threshold, if any. |
| `get_epoch()` | `u32` | Returns the current campaign epoch (`0` initially). |
| `get_governance()` | `Option<Address>` | Returns the configured governance address, if any. |
| `get_rate_limit()` | `Option<RateLimitConfig>` | Returns the active rate-limit configuration, if any. |
| `is_kyc_required()` | `bool` | Returns `true` if KYC attestation is enforced. |
| `is_kyc_verified(address)` | `bool` | Returns `true` if `address` has a valid KYC attestation. |
| `is_claimed(address, token)` | `bool` | Returns `true` if `(address, token)` has been claimed. |
| `get_claimed_tier(address, token)` | `Option<u32>` | Returns the tier under which `(address, token)` was claimed. |
| `get_root()` | `Option<Bytes>` | Returns the active Merkle root for the current epoch. |
| `get_vesting_config()` | `Option<VestingConfig>` | Returns the configured `VestingConfig`, if any. |
| `get_vesting(recipient, token)` | `Option<VestingSchedule>` | Returns the vesting schedule for `(recipient, token)`. |
| `releasable(recipient, token)` | `i128` | Returns the amount currently releasable via `release`. |
| `total_locked(token)` | `i128` | Returns total `token` locked across all active vesting schedules. |

---

## Worked Configuration Example

Below is a complete Soroban Rust test/setup snippet configuring an airdrop with:
- 25% immediate unlock + 100-ledger linear vesting (`VestingConfig`),
- 100-ledger full-reward window decaying by 1,000 bps (10%) every 50 ledgers down to a 2,000 bps (20%) floor (`DecayConfig`),
- Whale vesting threshold of `50_000` tokens (`set_claim_threshold`),
- Rate limit of 2 claims per 100 ledgers (`set_rate_limit`),
- Mandatory KYC attestation (`set_kyc_required(true)`), and
- Governance DAO root rotation (`set_governance` / `update_root_by_governance`).

```rust
use soroban_airdrop::{
    AirdropContract, AirdropContractClient, DecayConfig, VestingConfig, compute_leaf,
};

// 1. Initialize with 25% immediate unlock and 100-ledger linear vesting
let vesting = Some(VestingConfig {
    initial_unlock_bps: 2_500,        // 25% liquid at claim time
    vesting_duration_ledgers: 100,    // 75% vests linearly over 100 ledgers
});
let claim_deadline = 1_000;
client.initialize(&admin, &claim_deadline, &vesting);

// 2. Configure time-decaying claim window & treasury
client.set_decay_config(
    &treasury,
    &DecayConfig {
        start_ledger: 100,
        full_window_ledgers: 100,     // 100% until ledger 200
        decay_step_ledgers: 50,       // -10% every 50 ledgers after ledger 200
        decay_bps_per_step: 1_000,
        floor_bps: 2_000,             // minimum 20% claimable
    },
);

// 3. Configure whale threshold, rate limiting, KYC gate, and governance DAO
client.set_claim_threshold(&50_000);
client.set_rate_limit(&100, &2);      // max 2 claims per 100 ledgers per address
client.set_kyc_required(&true);
client.set_kyc_attestation(&recipient, &true);
client.set_governance(&dao_address);

// 4. Install initial Merkle root (Epoch 0) and fund contract
client.set_root(&merkle_root_epoch_0);

// 5. Claim under tier 1 (e.g., Early Adopter)
client.claim(&recipient, &token_addr, &10_000, &1, &merkle_proof);

// 6. Later, governance advances to Epoch 1 with a new root and extended deadline
client.update_root_by_governance(&merkle_root_epoch_1, &2_000);
```

---

## Events & Error Codes

### Emitted Events
- `("root_set",)` → `root: Bytes`
- `("paused",)` → `paused: bool`
- `("decay_cfg_set",)` → `(treasury: Address, config: DecayConfig)`
- `("epoch_root_upd", epoch: u32)` → `(root: Bytes, deadline: u32)`
- `("decay_rem",)` → `(treasury: Address, token: Address, amount: i128)`
- `("claimed", tier: u32)` → `(recipient: Address, token: Address, amount: i128, tier: u32)`
- `("locked",)` → `(recipient: Address, token: Address, amount: i128)`
- `("released",)` → `(recipient: Address, token: Address, amount: i128)`
- `("rate_limit_set",)` → `(window_ledgers: u32, max_claims: u32)`
- `("kyc_attestation_set", address: Address)` → `verified: bool`
- `("reclaimed",)` → `(treasury: Address, token: Address, amount: i128)`

### Error Codes (`AirdropError`)
`AlreadyInitialized` (1), `NotInitialized` (2), `Unauthorized` (3), `RootNotSet` (4), `InvalidProof` (5), `AlreadyClaimed` (6), `InvalidAmount` (7), `ClaimWindowClosed` (8), `InsufficientBalance` (9), `InvalidVestingConfig` (10), `NoVestingSchedule` (11), `NothingToRelease` (12), `DuplicateEntry` (13), `ArithmeticOverflow` (14), `EmptyBatch` (15), `Paused` (16), `InvalidDecayConfig` (17), `RateLimitExceeded` (18), `KycNotVerified` (19), `ClaimNotExpired` (18).
