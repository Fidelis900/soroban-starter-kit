# DAO Template

The DAO template provides on-chain governance for a project: token holders create proposals, vote with delegated voting power, and approved proposals are queued behind a timelock before execution. A guardian can veto proposals during the delay window.

This document covers:

- [Proposal lifecycle](#proposal-lifecycle)
- [Voting power and delegation](#voting-power-and-delegation)
- [Guardian veto](#guardian-veto)
- [Dynamic quorum](#dynamic-quorum)
- [Timelock and execution delay](#timelock-and-execution-delay)

## Proposal lifecycle

A proposal moves through the following states:

```
create ──▶ vote ──▶ queue ──▶ execute
   │         │        │
   └─────────┴────────┴──▶ cancel
```

### 1. Create

Any account with enough voting power to meet the proposal threshold can create a proposal. A proposal specifies:

- The target contract(s) and calldata to execute.
- A description (title and body, typically stored off-chain or in an event).
- The voting start and end times, or a voting delay/period derived from governance parameters.

Creating a proposal does not lock the proposer's tokens; voting power is snapshotted at vote time (see below).

### 2. Vote

Once the voting delay has elapsed, token holders (or their delegates) can vote **for**, **against**, or **abstain**. Voting remains open until the voting period ends. Each voter's weight is fixed at the moment they cast their vote and cannot be changed afterwards.

### 3. Queue

If the proposal succeeds (see [Dynamic quorum](#dynamic-quorum)), it must be queued in the timelock before it can be executed. Queuing records the proposal's earliest execution time: `queuedAt + executionDelay`.

### 4. Execute

After the timelock delay has elapsed, anyone may execute a queued proposal. Execution performs the proposal's target calls in order. If any call reverts, the whole execution reverts.

### 5. Cancel

A proposal can be cancelled:

- By the proposer, before voting ends (if the governance parameters allow it).
- By the guardian, at any time before execution (see [Guardian veto](#guardian-veto)).
- Automatically if it fails to reach quorum or is defeated.

Cancelled proposals can never be queued or executed.

## Voting power and delegation

Voting power is derived from the governance token balance. Token holders may delegate their voting power to another address:

- **Self-delegation**: an account must delegate to itself (or receive a delegation) before its balance counts as voting power.
- **Delegation**: an account can delegate to any address, including another holder. Delegation transfers the *entire* voting power of the delegator to the delegatee; it is not split.
- **Re-delegation**: delegating again replaces the previous delegate. Delegating to the zero address (or to oneself) removes the delegation.
- **Transfers**: transferring tokens moves voting power with the balance. If the sender and receiver have different delegates, the delegates' voting power is updated accordingly.

### Weight snapshots at vote time

Voting power is **not** read live when a proposal is tallied. Instead, each vote records the voter's weight at the moment the vote is cast:

1. When a voter calls `vote`, the contract reads the voter's current voting power (their own balance plus all delegations to them).
2. That weight is stored on the vote and used for the final tally.
3. Later transfers or delegation changes do not alter votes already cast.

This prevents vote-buying and double-voting via token movement during the voting period: tokens moved after a vote do not add weight to that vote, and tokens moved before a vote count only for the delegate holding them at vote time.

> **Note:** Because weight is snapshotted at vote time rather than at proposal creation, a holder who acquires tokens during the voting period can still vote with the new balance, provided they have not already voted on that proposal. Each address may vote only once per proposal.

## Guardian veto

The guardian is a privileged address (or multisig) configured at deployment. Its powers are limited to **vetoing** proposals:

- The guardian may veto a proposal **after it has been queued and before it is executed**, i.e. during the timelock delay window.
- A veto cancels the proposal permanently. It cannot be re-queued or executed.
- The guardian **cannot** create proposals on behalf of others, change voting outcomes, alter quorum, or execute proposals early.
- The guardian role can be transferred or renounced by the current guardian, subject to the governance parameters.

Only the address holding the guardian role may exercise the veto. If the guardian is a multisig or governance contract, the veto requires whatever approvals that contract enforces.

The veto exists to give a last line of defence against malicious or buggy proposals that passed a vote — for example, a proposal exploiting a bug in a target contract — without giving the guardian ongoing control over governance.

## Dynamic quorum

Quorum is the minimum amount of voting power that must participate (vote for, against, or abstain) for a proposal to be valid. The DAO template uses a **dynamic quorum**:

- Quorum is calculated as a percentage of the **total voting power at the time the proposal is tallied**, not a fixed absolute number.
- Because total voting power changes as tokens are delegated and transferred, the quorum threshold for a proposal is derived from the live total supply/voting power when the proposal's outcome is evaluated.
- A proposal that receives more *for* votes than *against* votes but fails to reach quorum is **defeated**, not passed, and cannot be queued.

Dynamic quorum keeps the threshold meaningful as the token supply grows or shrinks, and prevents a small, inactive set of holders from passing proposals when most voting power is abstaining.

## Timelock and execution delay

Every successful proposal must pass through the timelock before execution:

1. **Queue**: after the vote succeeds, the proposal is queued. Queuing records `eta = block.timestamp + executionDelay`.
2. **Delay**: during `[queuedAt, eta)`, the proposal is pending. It cannot be executed yet, but the guardian may veto it.
3. **Execute**: at or after `eta`, anyone may execute the proposal. There is no upper bound on when it can be executed, but it must be executed before any expiry configured by governance parameters.

### Interaction with queuing

- A proposal **cannot be executed without being queued first**, even if the vote passed.
- Queuing is idempotent per proposal: a proposal can only be queued once.
- The execution delay is a governance parameter set at deployment (or updatable through governance itself). Changing the delay does not retroactively change the `eta` of already-queued proposals.
- If a proposal is vetoed or cancelled while queued, its timelock entry is removed and it can never be executed.
- The delay gives token holders and the guardian time to review a passed proposal before it takes effect, and gives anyone time to exit positions or raise objections.

## Summary of roles and powers

| Role | Can create | Can vote | Can queue | Can execute | Can veto |
| --- | --- | --- | --- | --- | --- |
| Token holder / delegate | If above threshold | Yes (with weight) | No | Yes (after delay) | No |
| Proposer | Yes | Yes | No | Yes (after delay) | No |
| Guardian | No (unless also a holder) | No (unless also a holder) | No | No | Yes (while queued) |
| Anyone | No | No | No | Yes (after delay) | No |