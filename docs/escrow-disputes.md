# Escrow Dispute Resolution Runbook

This runbook explains how disputes are raised, resolved, timed out, and cancelled in the escrow contract. It is intended for arbiters, integrators, and operators who need to understand the dispute lifecycle and the exact rules enforced on-chain.

> **Note:** All durations below are expressed in ledger sequence numbers (or the contract's configured time unit). Replace placeholders such as `DISPUTE_TIMEOUT` with the values configured for your deployment.

---

## 1. Overview

An escrow moves through the following high-level states:

```
Created ──► Funded ──► Active ──► Completed
   │           │          │
   │           │          ├──► Disputed ──► Resolved (Released / Refunded)
   │           │          │        │
   │           │          │        └──► Timed Out ──► Timeout Claim
   │           │          │
   │           │          └──► Cancelled (mutual cancel)
   │           │
   │           └──► Cancelled (pre-fund cancel)
   │
   └──► Cancelled (pre-fund cancel)
```

A dispute can only be raised while the escrow is **Active** (i.e. funded and not yet completed or cancelled).

---

## 2. Raising a Dispute

Either party to the escrow (buyer or seller) may raise a dispute.

### Preconditions

- The escrow must be in the **Active** state.
- The escrow must not already be in a **Disputed** state.
- The caller must be a party to the escrow (buyer or seller).
- The dispute must be raised before the escrow's completion deadline, if one is configured.

### Procedure

1. Call `raise_dispute(escrow_id, reason)` from the buyer or seller account.
2. The contract records:
   - `disputed_at`: the ledger sequence at which the dispute was raised.
   - `dispute_reason`: the reason supplied by the caller.
   - `dispute_state`: set to `Open`.
3. The escrow transitions to **Disputed** and normal completion/refund paths are frozen until the dispute is resolved or times out.

### Timeline

| Event | Description |
|-------|-------------|
| `T0` | Dispute raised. `disputed_at = T0`. |
| `T0 + DISPUTE_TIMEOUT` | Dispute deadline. If unresolved by this point, the dispute is considered **Timed Out**. |

---

## 3. Arbiter Resolution

Disputes are resolved by the configured arbiter set. The contract supports both **single-arbiter** and **multi-arbiter (M-of-N)** configurations.

### 3.1 Single-Arbiter Resolution

When the escrow is configured with a single arbiter:

1. The arbiter calls `resolve_dispute(escrow_id, outcome)` where `outcome` is one of:
   - `Release` — release the escrowed funds to the seller.
   - `Refund` — refund the escrowed funds to the buyer.
2. The contract verifies the caller is the configured arbiter.
3. The dispute is marked `Resolved`, and the escrow transitions to **Completed** (release) or **Cancelled** (refund).

### 3.2 Multi-Arbiter (M-of-N) Resolution

When the escrow is configured with `N` arbiters and a threshold `M` (where `1 ≤ M ≤ N`):

1. Each arbiter independently calls `vote_dispute(escrow_id, outcome)`.
2. The contract records the vote for the calling arbiter. Each arbiter may vote at most once per dispute.
3. Once the number of votes for a given `outcome` reaches `M`, the dispute is automatically resolved with that outcome.
4. If votes are split such that no outcome reaches `M` before the dispute deadline, the dispute **times out** (see Section 4).

**Rules:**

- Votes are final; an arbiter cannot change their vote once cast.
- Votes for different outcomes are counted separately.
- The threshold `M` is fixed at escrow creation and cannot be changed during a dispute.
- Only addresses in the configured arbiter set may vote.

### 3.3 Resolution Outcomes

| Outcome | Effect |
|---------|--------|
| `Release` | Escrowed funds are transferred to the seller. Escrow → **Completed**. |
| `Refund` | Escrowed funds are returned to the buyer. Escrow → **Cancelled**. |

---

## 4. Dispute Timeout Behavior

If a dispute is not resolved before `disputed_at + DISPUTE_TIMEOUT`, the dispute enters the **Timed Out** state.

### What happens on timeout

- The dispute is no longer eligible for normal arbiter resolution.
- The escrow remains in the **Disputed** state until a timeout claim is executed.
- No automatic fund movement occurs on timeout; a party must explicitly claim.

### Timeout Claims

Either party (buyer or seller) may submit a timeout claim once the dispute deadline has passed.

1. Call `claim_timeout(escrow_id)`.
2. The contract verifies:
   - The escrow is in the **Disputed** state.
   - The current ledger sequence is `≥ disputed_at + DISPUTE_TIMEOUT`.
   - The caller is a party to the escrow.
3. The contract applies the **default timeout outcome** configured for the escrow:
   - If the escrow was configured with `timeout_outcome = Refund`, funds are returned to the buyer.
   - If the escrow was configured with `timeout_outcome = Release`, funds are released to the seller.
4. The dispute is marked `TimedOut`, and the escrow transitions to **Completed** or **Cancelled** accordingly.

**Notes:**

- A timeout claim can only be executed once per dispute.
- If an arbiter resolution completes before the timeout claim is executed, the resolution takes precedence and the timeout claim will fail.
- Timeout claims are permissionless among the two escrow parties; either may trigger them.

---

## 5. Cancellation Rules

Cancellation is distinct from dispute resolution. Two cancellation paths exist.

### 5.1 Pre-Fund Cancel

Before the escrow is funded, the creator (buyer) may cancel the escrow unilaterally.

- **Preconditions:** Escrow is in the **Created** state (not yet funded).
- **Procedure:** Call `cancel_escrow(escrow_id)` from the creator account.
- **Effect:** Escrow transitions to **Cancelled**. No funds move because none were escrowed.

### 5.2 Mutual Cancel

After funding, cancellation requires agreement from both parties.

- **Preconditions:** Escrow is in the **Active** state (funded, not disputed, not completed).
- **Procedure:**
  1. One party calls `propose_cancel(escrow_id)`.
  2. The other party calls `accept_cancel(escrow_id)`.
- **Effect:** Once both parties have agreed, the escrow transitions to **Cancelled** and the escrowed funds are refunded to the buyer.
- **Expiry:** A pending cancel proposal expires after `CANCEL_PROPOSAL_TIMEOUT`. After expiry, the proposal must be re-submitted.

**Rules:**

- Mutual cancel is **not** available while a dispute is open. The dispute must be resolved or timed out first.
- A party cannot accept their own cancel proposal.
- Only the counterparty to the proposer may accept.

---

## 6. Quick Reference

| Action | Caller | Precondition | Effect |
|--------|--------|--------------|--------|
| Raise dispute | Buyer or Seller | Escrow Active | Escrow → Disputed |
| Resolve (single arbiter) | Arbiter | Escrow Disputed | Escrow → Completed / Cancelled |
| Vote (multi-arbiter) | Any arbiter | Escrow Disputed, not yet voted | Vote recorded; resolves at M votes |
| Claim timeout | Buyer or Seller | Disputed and past deadline | Applies default timeout outcome |
| Pre-fund cancel | Creator | Escrow Created | Escrow → Cancelled |
| Propose mutual cancel | Buyer or Seller | Escrow Active, no open dispute | Proposal recorded |
| Accept mutual cancel | Counterparty | Open proposal, not expired | Escrow → Cancelled, refund buyer |

---

## 7. Integration Checklist

- [ ] Confirm the escrow's arbiter configuration (`N`, `M`, or single arbiter) before raising a dispute.
- [ ] Confirm `DISPUTE_TIMEOUT` and `timeout_outcome` for the escrow.
- [ ] Monitor `disputed_at` to know when a timeout claim becomes available.
- [ ] For multi-arbiter escrows, coordinate votes to reach `M` before the deadline.
- [ ] Do not attempt mutual cancel while a dispute is open.
- [ ] Handle `CANCEL_PROPOSAL_TIMEOUT` expiry in client retry logic.