# Lottery

The lottery is a commit-reveal raffle. Players buy tickets during a round, the operator commits to a secret before the round closes, and the secret is revealed after the deadline to deterministically pick the winning ticket. This document explains the full flow, how the winner is selected, and what trust assumptions the scheme relies on.

## Overview

A round moves through four phases:

1. **Ticket sales** — players buy tickets until the round is full or the sales window closes.
2. **Commit** — the operator publishes `hash(secret ++ salt)` before the draw.
3. **Reveal / draw** — after the reveal deadline the operator publishes `secret` and `salt`, and the winner is derived from them.
4. **Rollover** — if the round did not reach `min_participants`, the pot is carried into the next round.

## 1. Ticket purchase

Tickets are bought with the contract's ticket functions:

- `buy_ticket` — buys a single ticket.
- `buy_tickets_batch` — buys several tickets in one call.

Both entry points enforce the round's caps:

- **Per-caller cap** — a single account cannot buy more than the configured maximum number of tickets per round.
- **Round cap** — the total number of tickets sold in a round cannot exceed the round's maximum. Once the cap is reached, further purchases are rejected until the next round starts.

Each purchase records the buyer against the ticket indices it occupies, so the mapping from ticket index to owner is fixed at purchase time and cannot be changed later.

A round also has a `min_participants` threshold. If fewer than `min_participants` tickets are sold by the time sales close, the round is not drawn and is rolled over instead (see [Rollover](#5-rollover)).

## 2. Commit phase

Before the draw can happen, the operator must commit to the randomness it will use:

```
commitment = SHA-256(secret ++ salt)
```

- `secret` is a random value chosen by the operator and kept private until the reveal.
- `salt` is an additional random value mixed in so the commitment cannot be brute-forced from a low-entropy secret.
- The commitment is stored on-chain via the commit call and is bound to the current round.

Once the commitment is recorded, the operator is locked in: the contract will only accept a reveal whose `secret` and `salt` hash to exactly the stored commitment. The operator cannot swap in a different secret after seeing the ticket sales.

The commit must be made before the round's sales window closes. A reveal deadline is set when the round is committed; the secret must be revealed before that deadline for the draw to succeed.

## 3. Draw / reveal

After sales close and before the reveal deadline, the operator calls the reveal function with the original `secret` and `salt`.

The contract:

1. Recomputes `SHA-256(secret ++ salt)` and checks it equals the stored commitment. A mismatch reverts.
2. Checks the reveal is happening before the reveal deadline.
3. Uses the revealed values together with the ledger sequence to select the winning ticket (see below).
4. Pays out the prize according to `prize_splits` and the revenue split.
5. Emits the draw event and advances the round.

Because the commitment was fixed before sales closed, the reveal cannot be tailored to the final ticket list.

## 4. Winner selection

The winning ticket index is derived deterministically from public inputs:

```
digest = SHA-256(secret ++ salt ++ ledger_sequence)
winner_index = digest mod total_tickets
```

- `secret` and `salt` are the revealed values, verified against the commitment.
- `ledger_sequence` is the ledger sequence at the time of the draw, which is not known when the commitment is made.
- The digest is reduced modulo the number of tickets sold in the round to produce a ticket index in `[0, total_tickets)`.

The owner of that ticket index is the winner. Anyone can recompute this from the on-chain commitment, the revealed `secret` and `salt`, the recorded ledger sequence, and the ticket ownership records — no trust in the operator's off-chain computation is required.

### Prize splits and revenue split

The pot is distributed according to the round's `prize_splits`, which assigns shares to one or more winning positions (for example, first, second, and third place). The winner selection above determines the first-place ticket; additional places are derived from the same digest stream so the ordering is reproducible.

Ticket revenue is split **85 / 10 / 5**:

- **85%** goes to the prize pot paid out to winners.
- **10%** goes to the protocol treasury.
- **5%** goes to the round operator / referrer as configured.

The split is applied when tickets are purchased, so the pot size is known before the draw.

## 5. Rollover

If a round closes with fewer than `min_participants` tickets sold, it is not drawn. Instead:

- The collected pot is recorded as a `RolloverBalance`.
- That balance is carried into the next round and added to its prize pot.
- A `jackpot_rollover` event is emitted with the rolled-over amount and the round it moves into.

Rollover is **permissionless**: once the reveal deadline (or the round's close condition) has passed without a successful draw, anyone can call the rollover function to move the balance forward. The operator cannot stall the lottery by refusing to act.

## Trust assumptions

The scheme is designed so that the operator cannot influence the outcome after tickets are sold, and so that anyone can verify the result:

- **The admin cannot change the committed hash.** The commitment is stored on-chain at commit time and is checked on reveal. There is no admin path to overwrite it for the current round.
- **Anyone can verify the reveal.** The winner is a pure function of the commitment, the revealed `secret` and `salt`, the ledger sequence, and the ticket records — all of which are public. A verifier recomputes `SHA-256(secret ++ salt)` against the commitment and `SHA-256(secret ++ salt ++ ledger_sequence) mod total_tickets` to confirm the winner.
- **The operator cannot withhold the secret indefinitely.** If the reveal deadline passes without a valid reveal, the round can be rolled over permissionlessly, so funds are not locked.
- **The operator can still choose the secret before committing.** The scheme prevents post-hoc manipulation, not pre-commitment grinding. The `salt` and the inclusion of `ledger_sequence` (unknown at commit time) are what make the committed value unpredictable and un-grindable against the final ticket set.

## Summary of the flow

| Step | Actor | Action | Key check |
| --- | --- | --- | --- |
| 1 | Players | `buy_ticket` / `buy_tickets_batch` | per-caller cap, round cap |
| 2 | Operator | commit `SHA-256(secret ++ salt)` | before sales close |
| 3 | Operator | reveal `secret`, `salt` | hash matches commitment, before reveal deadline |
| 4 | Contract | select winner, pay `prize_splits` | `SHA-256(secret ++ salt ++ ledger_sequence) mod total_tickets` |
| 5 | Anyone | rollover if `min_participants` not met | after deadline, permissionless |