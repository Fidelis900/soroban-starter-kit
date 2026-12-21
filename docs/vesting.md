# Vesting Schedules

The admin funds a schedule for a beneficiary. The schedule determines when the beneficiary can claim tokens. See [the vesting contract](../contracts/vesting/src/lib.rs). All times below are Stellar ledger sequence numbers, not seconds. One basis point (bps) is 0.01%.

## Schedule Types

`create_schedule` makes a linear schedule from `start_ledger` to `end_ledger`. Before `cliff_ledger`, nothing is vested. At the cliff, vesting catches up from the start. For example, take 1,000 units starting at ledger 100, with a cliff at 120 and an end at 200. At 119 nothing has vested. At 120, 200 units vest. At 130, 300 have vested. If the beneficiary already claimed 200, they can now claim 100.

`create_tranche_schedule` takes `(ledger, bps)` pairs. Ledgers must be strictly increasing and in the future. Percentages must be positive and total at most 10,000 bps. Each tranche's share is rounded down.

`create_milestone_schedule` needs distinct IDs with positive weights that sum to exactly 10,000 bps. The verifier calls `approve_milestone`. Approved weights are combined before rounding, so the result is one scaled amount.

## Claims

The beneficiary authorizes `claim` for vested tokens minus what was already claimed. The minimum claim amount is waived when the claim completes a fully vested schedule.

## Revocation

The admin can revoke only revocable schedules. `revoke_grant` is immediate. The separate `revoke` function settles immediately if the delay is zero. With a delay, the request becomes pending, and anyone may call `finalize_revocation` after the delay. For time schedules, vesting stops at the request ledger plus the delay. Unpaid vested tokens go to the beneficiary; the unvested remainder returns to the admin.

## Beneficiary Rotation

The admin or the current beneficiary calls `propose_beneficiary_rotation`. Only an admin proposal blocks claims. After the delay, the new address must authorize `accept_beneficiary_rotation(current)`. It must have no schedule, and it inherits the claimed history. The admin may cancel either proposal. The current beneficiary may cancel their own with `cancel_beneficiary_rotation`.
