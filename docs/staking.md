# Staking Contract

The staking contract (`contracts/staking`) lets users stake a Soroban token to earn rewards over time. It supports continuous linear emission, optional lockup boosts, delayed unbonding, admin-authorized slashing, and an emergency exit path while paused.

## Core flow

### Initialize

`initialize(admin, stake_token, reward_token, unbonding_period, slash_destination)` configures the contract once. It stores token addresses, the unbonding period (in ledgers), the slash destination, and resets accounting state (totals, accumulators, reward rate, pause/emergency settings).

### Stake

- `stake(staker, amount)` stakes tokens with no lockup.
- `stake_with_lockup(staker, amount, lockup_ledgers)` stakes tokens and applies a boost tier when `lockup_ledgers` meets a configured tier.
- `stake_with_permit(staker, amount, deadline)` stakes without a prior approve transaction; the staker's Soroban authorization for the invocation acts as the permit. The call fails with `PermitExpired` when the ledger sequence is past `deadline`.

All stake entry points reject non-positive amounts. Deposits transfer `amount` of `stake_token` into the contract and update the staker's raw stake and boosted weight.

### Lockup boosts

Boosted weight is used for reward share accounting (`stake * boost / 10_000`), while `total_staked` tracks raw staked tokens.

Configured tiers (`LOCKUP_TIERS`):

| Minimum lockup (ledgers) | Boost |
| --- | ---: |
| 1,555,200 (~90 days @ 5s/ledger) | 1.5x (15,000 bps) |
| 6,307,200 (~365 days @ 5s/ledger) | 2.0x (20,000 bps) |

When staking into an existing locked position, the lock end is extended (never shortened) and the highest active boost is kept. Early unstake/unbond requests are rejected with `StillLocked` while the lock is active.

## Reward accrual

Rewards use a global reward-per-token accumulator (`REWARD_SCALE = 1e12` fixed-point scaling).

- `set_reward_rate(reward_rate, period_end)` (admin) sets linear emission as `reward_rate` tokens per ledger until `period_end`. It validates the rate is within bounds and checks reward-token reserves cover already-unclaimed emissions plus future emission for the configured period. If stake and reward tokens are the same, staked principal is excluded from the reserve check.
- `set_reward_params(base_rate, saturation_threshold, decay_factor_bps)` (admin) configures dynamic APY decay. When `saturation_threshold > 0`, the effective rate decays with total staked weight: `rate = base_rate * threshold / (threshold + total_staked)`, blended by `decay_factor_bps` (`0..=10_000`). `saturation_threshold == 0` disables dynamic decay and the fixed `reward_rate` path applies.
- `pending_rewards(staker)` is a read-only projection of accrued rewards at the current ledger; it does not mutate storage.
- `claim_rewards(staker)` settles accrual, stores the checkpoint, transfers claimable reward tokens to the staker, and clears pending rewards.
- `compound(staker)` settles accrual using the same checkpoint path as claim, then restakes the reward amount into the staker's active position (no token transfer out of the contract).

State-changing staking/reward paths accrue before updating balances so checkpoints remain consistent.

## Unbonding lifecycle

Unbonding is controlled by `UnbondingPeriod` (ledgers).

1. **Request unbond / unstake**
   - `unstake(staker, amount)` removes `amount` from active stake.
   - If `UnbondingPeriod == 0`, tokens are transferred back immediately.
   - If `UnbondingPeriod > 0`, `unstake` delegates to `request_unbond`.
   - `request_unbond(staker, amount)` moves `amount` out of active stake and creates/updates an `UnbondRequest { amount, available_at }` where `available_at = current_ledger + UnbondingPeriod`. The request amount is accumulated; the availability timestamp is set to the new request's maturity.

2. **Cancel unbonding**
   - `cancel_unbonding(staker)` restores the full pending unbond amount to active stake immediately (no delay), removes the unbond request, and lets rewards accrue on the restored stake going forward.

3. **Withdraw**
   - `withdraw(staker)` / `claim_unbonded(staker)` transfers the unbonded tokens to the staker after `available_at`.
   - Before maturity the call fails with `UnbondingNotComplete`. Missing requests fail with `NoUnbondRequest`.

Unbonding requests are blocked while a lockup is active (`StillLocked`).

## Slashing

`slash(staker, percentage)` is an admin-authorized administrative action for penalizing a staker.

- `percentage` is in basis points and must be in `0..=10_000` (`BPS_DENOMINATOR`).
- The slash amount is computed from total principal (`active stake + pending unbond amount`).
- Active stake is slashed first; any remainder is deducted from the pending unbond request.
- Slashed tokens are added to the insurance pool accounting value and transferred to the configured `SlashDestination`.
- `set_slasher(slasher, authorized)` (admin) manages the slasher registry.
- `insurance_pool()` returns the accumulated slashed amount tracked by the contract.

## Emergency exit

Emergency exit is intended for paused operation:

- `pause()` / `unpause()` (admin) toggle the paused flag.
- `set_emergency_penalty(penalty_bps)` (admin) sets the emergency unstake penalty (`0..=10_000` bps).
- `emergency_unstake(staker)` is available only while paused.
  - It requires an active stake.
  - It forfeits pending rewards.
  - It applies `penalty_bps` to the staker's stake, transfers the remaining amount back to the staker, and leaves the penalty in the contract.
  - It clears the staker's stake/weight and reduces total staked/weight.

## Relevant errors

- `InvalidAmount` - non-positive stake/unstake amount or invalid slash percentage.
- `InvalidLockup` - lockup duration does not meet a boost tier.
- `StillLocked` - unstake/unbond attempted before lock expiry.
- `NoUnbondRequest` / `UnbondingNotComplete` - withdraw/cancel called with no request or before maturity.
- `InvalidRewardRate` / `InvalidPeriodEnd` / `InsufficientRewardReserves` - invalid or underfunded reward configuration.
- `InvalidPenalty` - emergency penalty outside `0..=10_000` bps.
- `ContractNotPaused` / `InsufficientStake` - emergency unstake preconditions not met.
