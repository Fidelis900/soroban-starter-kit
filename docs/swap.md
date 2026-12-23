# Swap Guide

The swap contract (`contracts/swap`) settles token exchanges between two
parties in a single transaction. Deadlines are ledger sequence numbers.

| Type | Create | Settle | Escrow |
| --- | --- | --- | --- |
| Atomic | `propose_swap` | `accept_swap` | No, uses an allowance |
| Partial-fill | `propose_swap_with_options` | `accept_swap` | Optional |
| Hashlocked | `propose_swap_with_options` | `execute_swap` | Optional |
| Basket | `propose_basket_swap` | `accept_basket_swap` | No, uses allowances |
| Flash | None | `flash_swap` | Uses the contract's balance |

## Setup

`initialize(admin, treasury, fee_bps)` can run once. It takes no token
addresses: tokens are chosen per swap, so the distinct-token check runs when a
swap is proposed. If `token_a == token_b`, the proposal fails with
`IdenticalTokens` before anything is stored or transferred. Swaps already in
storage are unaffected.

## Atomic swaps

1. Party A calls `propose_swap`, then approves the swap contract to spend
   `amount_a` of `token_a`. The allowance must last until settlement.
2. The taker calls `accept_swap(taker, swap_id, fill_amount_a)` with the full
   `amount_a`.
3. The taker's `token_b`, less the fee, goes to Party A, and `token_a` goes to
   the taker. If either transfer fails, the whole call reverts.

With `escrowed = true` in `propose_swap_with_options`, `token_a` is transferred
to the contract at proposal time and no allowance is needed.

`allowed_counterparty` restricts who may take the swap. `max_execution_delay`
limits how many ledgers after creation it may be executed.

## Partial-fill swaps

Set `allow_partial_fills = true`. Each `accept_swap` call can take any amount up
to `remaining_amount`. The `token_b` due is
`fill_amount_a * amount_b / amount_a`, and a fill that rounds to zero is
rejected. The swap stays `Pending` until nothing remains, then becomes
`Executed`. Without the flag, a fill must cover the full remaining amount.

`fill_swap_partial` requires Party A's authorization and treats Party A as the
taker. Other takers should use `accept_swap`.

## Hashlocked swaps

1. Party A picks a random 32-byte secret and passes its SHA-256 digest as
   `hash_lock`.
2. The taker calls `execute_swap` with `secret_preimage` set to the secret.
   A missing or wrong preimage fails with `HashLockMismatch`. `accept_swap`
   never supplies a preimage, so it cannot settle these swaps.
3. If the deadline passes first, Party A can call `refund_hashlocked_swap`.

The secret is public once it appears in a transaction. For cross-chain use,
give the leg that is claimed second a later deadline.

## Basket swaps

`propose_basket_swap` takes a list of offered legs and a list of demanded legs.
Party A must approve the contract for every offered leg. `accept_basket_swap`
moves all legs in one transaction, so either all of them settle or none do.
Baskets charge no fee and have no partial fills, hash lock, or cancel function.
Party A can withdraw an offer by revoking the allowances.

## Flash swaps

`flash_swap` sends `amount_out` of `token_out` to the calling contract, then
invokes its `flash_swap_callback`. Before the callback returns, the contract's
`token_in` balance must have grown by `amount_in` plus the fee. Otherwise the
call fails with `FlashRepaymentNotMet` and reverts. No swap record is stored,
so deadlines and refunds do not apply.

## Expiry and refunds

A swap can be executed up to and including ledger `expires_at`. After that,
settlement fails with `DeadlineExpired`. Expiry is not automatic: the swap stays
`Pending` in storage until one of these calls closes it.

| Function | When | Who | Final state | Event |
| --- | --- | --- | --- | --- |
| `cancel_swap` | Up to `expires_at` | Party A | `Cancelled` | Cancellation |
| `cancel_swap` | After `expires_at` | Anyone | `Cancelled` | Cancellation |
| `cancel_swaps_batch` | Any time | Party A | `Cancelled` | Cancellation, per swap |
| `refund_hashlocked_swap` | After `expires_at` | Party A | `Cancelled` | Cancellation |
| `expire_swap` | After `expires_at` | Anyone | `Expired` | `swap_expired` |

Each call returns any unfilled escrow to Party A. Without escrow there is
nothing to return. Expired basket swaps cannot be accepted and hold no funds.

`swap_expired` has topics `("swap_expired", party_a)` and data
`(swap_id, allowed_counterparty)`. The counterparty is `None` for open swaps.
Calling `expire_swap` early fails with `DeadlineExpired` and emits nothing.

## Fees

- `fee_bps` is in basis points, at most 10,000, and the admin can change it with
  `set_fee_bps`. The rate at settlement applies, not the rate at proposal.
- On atomic, partial-fill, and hashlocked swaps, the fee is deducted from the
  `token_b` Party A receives and sent to the treasury. A nonzero rate charges at
  least one unit.
- If `execute_swap` is given a `referrer`, half the fee (rounded down) goes to
  the referrer and the rest to the treasury.
- Flash swap fees are added to the repayment and stay in the contract.
- Basket swaps, `fill_swap_partial`, cancellations, and expiries charge no fee.
