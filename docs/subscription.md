# Subscription Guide

How `contracts/subscription` bills subscribers, migrates them between plans, and
pays the provider. Intervals are measured in ledgers (about 5 seconds each).

## Billing cycle

1. The provider calls `register_plan` with a base `amount` and `interval_ledgers`.
2. The subscriber approves a token allowance for the contract, then calls
   `subscribe`. The plan's price and interval are copied into the subscription.
3. The provider calls `charge` or `charge_batch`, or a registered keeper calls
   `charge_subscriber`, once the charge is due.

| State | Charge is due at |
|---|---|
| In trial | `last_charged_ledger + trial_ledgers` |
| Paid billing | `last_charged_ledger + interval_ledgers` |

- The first charge after a trial collects nothing. It returns `TrialCompleted`
  and starts the first paid interval.
- Without a trial, the first payment is due one full interval after `subscribe`.
- Each successful charge collects **one** interval and restarts the interval at
  the current ledger. Late charges move later due dates; missed intervals are not
  back-billed.
- Charging early returns `IntervalNotElapsed`.
- With `max_billing_cycles` set, the first charge attempt after the limit is
  reached marks the subscription `Expired` and collects nothing.

### Pausing

`pause_subscription` stops billing and access. `resume_subscription` moves the due
date forward by the paused duration, so paid time is not lost.

### Vouchers

`apply_voucher` stores a discount in basis points for the subscriber's next
successful charge, on whichever plan is charged first. It is used once. A failed
charge does not consume it.

> **Warning:** `apply_voucher` needs only the subscriber's authorization, and the
> subscriber supplies the discount (up to 100%). Add provider approval before using
> vouchers in production.

### Usage and prepayment

`report_usage` accumulates `usage_units`, and `subscribe` can escrow prepaid
intervals at the plan's `prepay_discount_bps`. `cancel` refunds the prepaid balance.

> **Current limitation:** `charge` collects only the base amount (less any voucher).
> It does not bill or reset `usage_units`, and it does not draw down prepaid
> intervals. `can_charge` does include both in its estimate, so it can differ from
> what `charge` collects.

### Price changes

`update_plan_amount` behaves differently by direction:

- **Increase:** takes effect after `PRICE_NOTICE_LEDGERS` (518,400 ledgers, about 30
  days). Each subscriber moves to the new price at their first charge on or after
  that ledger, or earlier by calling `approve_price_increase`.
- **Decrease:** updates the plan immediately for new subscriptions and clears any
  pending increase. Existing subscriptions keep their current price.

## Plan changes

The subscriber calls `change_plan(subscriber, old_plan_id, new_plan_id)`. Unused
paid time becomes a credit:

```text
remaining = last_charged_ledger + old_interval - current_ledger
credit    = old_amount * remaining / old_interval
```

| Case | Charged now | Next charge due |
|---|---|---|
| Upgrade (`credit < new_amount`) | `new_amount - credit` | One new interval from now |
| Downgrade (`credit >= new_amount`) | Nothing | `credit * new_interval / new_amount` ledgers from now |
| Still in trial | Nothing | When the original trial ends |

Division rounds down. The case depends on the credit, not on the plan prices: moving
to a cheaper plan late in an interval can still require a payment.

**Example.** With 50 of 100 ledgers left on a 100-token plan, the credit is 50.
Moving to a 200-token plan charges 150 now. Moving to a 25-token plan with a
100-ledger interval charges nothing, and the next charge is due in 200 ledgers.

Rules:

- The new plan must exist and be active, and the subscriber must not already have an
  active subscription to it.
- A due or delinquent subscription returns `PaymentOverdue`; charge it first.
- Upgrade payments need enough allowance and go **directly to the provider**, not
  into accumulated revenue.
- Billing-cycle counts, cycle limits, and prepaid balances carry over. Unbilled
  usage is reset to zero.
- Deactivating a plan blocks new subscriptions only; existing ones keep billing.

## Grace periods

A failed payment does not revert. It returns `PaymentFailed`, marks the subscription
delinquent, and opens a grace period. The default is 51,840 ledgers (about 3 days);
the provider changes it with `set_grace_period`.

| State | `has_access` | Charge can be attempted |
|---|---|---|
| Active, or within grace | Yes | Yes, when due |
| Grace lapsed, not yet suspended | No | Yes |
| Paused, suspended, cancelled, or expired | No | No |

- The grace period runs from the **first** failed attempt; retries do not extend it.
- A successful retry clears the delinquency and restores access.
- A failed attempt at or after the end of the grace period suspends the subscription.
  The subscriber must then `subscribe` again.
- A grace period of `0` suspends on the first failure.

## Provider withdrawal

Successful charges accumulate in the contract instead of being paid out each time.

1. Set a positive minimum with `set_min_payout_threshold`. This is required:
   withdrawing without one returns `PayoutThresholdNotSet`.
2. Check the balance with `get_provider_revenue`.
3. Call `withdraw_provider_revenue` to transfer the **entire** balance. Below the
   threshold it returns `BelowPayoutThreshold`.

If `set_keeper_bounty` is configured, the keeper's share is deducted from provider
revenue on each successful `charge_subscriber` call.
