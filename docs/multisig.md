# Multisig

This document describes the multisig module: how signers are managed, how thresholds are validated, how per-token spending limits work, how proposal validity windows and cleanup behave, and how bulk execution reports per-proposal results.

## Overview

The multisig contract holds a set of **signers**, each with a **weight**, and a **threshold**. A proposal is approved once the total weight of the signers who have approved it reaches the threshold. Proposals can optionally be constrained by:

- a **per-token spending limit** (how much of a given token a single proposal may spend), and
- a **validity window** (a deadline after which the proposal can no longer be executed).

Multiple proposals can be executed in a single transaction via bulk execution.

## Signer management

Signers are identified by address and each carries a positive integer weight. The contract supports adding, removing, and replacing signers.

### Adding a signer

- The address must not already be a signer.
- The weight must be greater than zero.
- After the change, the total signer weight must still be at least the threshold (see [Threshold semantics](#threshold-semantics)).

### Removing a signer

- The address must currently be a signer.
- After removal, the total signer weight must still be at least the threshold. Removing a signer that would drop total weight below the threshold is rejected.
- Removing a signer does not retroactively invalidate proposals they already approved; approvals are recorded as weight contributed at approval time. However, any proposal that has not yet reached the threshold will be evaluated against the remaining signers' weights.

### Replacing a signer

Replacing a signer atomically removes one signer and adds another in a single operation. This is useful for key rotation:

- The outgoing signer must exist and the incoming signer must not already be a signer.
- The incoming signer's weight is specified explicitly and may differ from the outgoing signer's weight.
- The same post-change invariant applies: total weight must remain at least the threshold.

### Weights

Weights are arbitrary positive integers. They allow weighted voting (for example, one signer with weight 2 and two signers with weight 1 each). The total weight is the sum of all current signers' weights.

## Threshold semantics

The threshold is the minimum total approval weight required for a proposal to be executable.

- A proposal is approved when the sum of weights of signers who have approved it is **greater than or equal to** the threshold.
- Each signer may approve a proposal at most once; duplicate approvals do not add weight.
- Only current signers may approve proposals. Approvals from addresses that are not signers are rejected.
- The threshold must be greater than zero and must never exceed the total signer weight. Any signer-management operation that would leave the threshold above the total weight is rejected, so the contract can never enter a state where no proposal could ever be approved.

### Validation against total weight

Threshold changes and signer changes are validated together against the resulting total weight:

| Operation | Validation |
| --- | --- |
| Set threshold | `0 < threshold <= total_weight` |
| Add signer | `total_weight + weight >= threshold` |
| Remove signer | `total_weight - weight >= threshold` |
| Replace signer | `total_weight - old_weight + new_weight >= threshold` |

If a change would violate the invariant, the entire operation fails and no state is modified.

## Per-token spending limits

Spending limits constrain how much of a specific token a single proposal may transfer.

- Limits are configured **per token** (identified by the token's contract address). A token with no configured limit is treated as unlimited, unless the module is configured to deny unlisted tokens.
- A limit applies to the **amount spent by one proposal**, not to a cumulative total across proposals. Each proposal is checked independently against the limit at execution time.
- If a proposal would transfer more than the configured limit for that token, execution of that proposal fails. The failure is isolated to that proposal (see [Bulk execution](#bulk-execution)).
- Limits can be updated by the multisig itself (subject to the normal threshold). Updating a limit does not affect proposals that have already executed; it affects proposals executed afterward.
- A limit of zero means the token cannot be spent by any proposal.

> **Note:** Limits are enforced at execution time, not at proposal creation time. A proposal created while a limit was higher may fail to execute if the limit was lowered in the meantime.

## Proposal validity windows and cleanup

Each proposal may carry a validity window that bounds when it can be executed.

### Validity

- A proposal is valid from the moment it is created until its **expiry** (deadline). The expiry is expressed as a ledger timestamp/sequence consistent with the contract's time source.
- Execution of a proposal whose expiry has passed is rejected. Approval after expiry is also rejected.
- A proposal with no expiry (or an expiry of zero, if the module treats zero as "no expiry") remains valid until executed or explicitly cancelled.
- Expiry is checked at execution time; a proposal that reached the threshold before expiry but is executed after expiry is still rejected.

### Cleanup and expiry behavior

- Expired proposals are not automatically deleted. They remain in storage until cleaned up, but they can no longer be approved or executed.
- Cleanup removes expired proposals from storage so that storage does not grow without bound. Cleanup can be invoked permissionlessly: anyone may trigger removal of proposals whose expiry has passed, because removal has no effect on valid proposals.
- Cleanup is idempotent: attempting to clean up an already-removed proposal is a no-op (or reports it as already cleaned, depending on the bulk result format).
- Cancelling a proposal is distinct from expiry: a cancelled proposal is invalid immediately regardless of its expiry, and cancellation is subject to the normal authorization rules.

## Bulk execution

Bulk execution allows multiple proposals to be executed in a single transaction.

- The caller supplies a list of proposal IDs.
- Each proposal is processed independently: approval/threshold checks, expiry checks, and spending-limit checks are applied per proposal.
- The operation returns a **per-ID result**, so the caller can tell which proposals succeeded and which failed, and why. A failure for one proposal does not prevent the others from being processed.
- A proposal that fails validation (not approved, expired, over limit, already executed, or unknown) is reported as failed in its result entry and leaves no state change for that proposal.
- Successful proposals are marked executed and their effects applied. Re-executing an already-executed proposal in the same or a later call is reported as a failure for that ID.
- Because results are per-ID, callers should inspect every entry rather than assuming the whole batch succeeded.

### Result format

Each entry in the returned list corresponds positionally to the input ID and indicates success or a failure reason (for example: not found, not approved, expired, limit exceeded, already executed). The exact error codes are defined by the contract's error enum.

## Summary of rules

1. Signer weights are positive; total weight must always be at least the threshold.
2. A proposal executes when approval weight `>= threshold`.
3. Spending limits are per token, per proposal, and enforced at execution time.
4. Proposals cannot be approved or executed after their expiry.
5. Expired proposals can be cleaned up by anyone; cleanup is idempotent.
6. Bulk execution processes each proposal independently and returns a result per ID.