# Crowdfund Template

The crowdfund template collects token pledges toward a goal before a deadline. If the goal is met the creator collects the funds, optionally in tranches approved by contributors. Otherwise contributors take their pledges back.

- [Pledges](#pledges)
- [Refunds](#refunds)
- [Milestones](#milestones)
- [Release quorum](#release-quorum)
- [Events](#events)
- [Limitations](#limitations)

## Pledges

- `pledge(pledger, amount, tier_id)` transfers the campaign token into the contract. It is accepted up to and including the deadline ledger, unless the campaign is cancelled.
- Repeat pledges accumulate. `max_pledge_per_address`, if set, caps the cumulative total.
- `withdraw(pledger)` returns the full pledge up to and including the deadline ledger, but only while the total is below the goal. Once the goal is reached, pledges are locked.
- The creator may call `extend_deadline` once, before the deadline passes.
- `cancel_campaign` lets the creator cancel up to and including the deadline ledger.

## Refunds

`refund` and `refund_batch` share one internal check, `refund_eligibility`:

| Campaign state | `refund` | `refund_batch` |
|----------------|----------|----------------|
| Cancelled | Allowed immediately | Allowed immediately |
| Active, deadline not passed | `DeadlineNotReached` | `DeadlineNotReached` |
| Deadline passed, goal not met | Allowed | Allowed |
| Goal met, claim window open | `GoalAlreadyMet` | `GoalAlreadyMet` |
| Goal met, already claimed | `GoalAlreadyMet` | `GoalAlreadyMet` |
| Goal met, claim window expired unclaimed | Allowed | `GoalAlreadyMet` |

The claim window is `claim_window` ledgers after the deadline and defaults to about 90 days.

`refund` needs the pledger's authorization and returns `NothingToWithdraw` if there is no pledge. `refund_batch` can be called by anyone, always pays each pledger directly, and skips addresses with no pledge.

## Milestones

```
set_milestones ──▶ request_milestone_release ──▶ vote_milestone ──▶ release_milestone ──▶ claim
   (creator)              (creator)               (contributors)        (creator)       (creator)
```

1. **Define.** The creator calls `set_milestones`. Each `Milestone` has a `milestone_id`, a `weight_bps`, a `description`, and `votes_required`. Weights must sum to exactly 10 000 basis points, otherwise the call returns `InvalidMilestoneWeights` and nothing is stored. An empty list is rejected too. Use a unique `milestone_id` for each entry.
2. **Request.** The creator calls `request_milestone_release(milestone_id)` to propose a release.
3. **Vote.** Contributors with an active pledge call `vote_milestone(voter, milestone_id, approve)`. Voting again replaces the earlier vote.
4. **Release.** Once the quorum is reached, the creator calls `release_milestone(milestone_id)`. It pays `total_pledged * weight_bps / 10_000`, rounded down, using the pledged total at that moment. Each milestone can be released once.
5. **Claim.** `claim` returns `MilestoneNotReady` until every milestone is released. After the deadline, with the goal met, it pays whatever has not yet been released, such as rounding dust or pledges that arrived after an earlier release.

Campaigns without milestones skip steps 1–4, and `claim` pays the full total.

## Release quorum

A contributor's voting power is their pledge. A release needs approving power **strictly greater than 50%** of `total_pledged`:

```
approval_power > total_pledged / 2
```

Below that, `release_milestone` returns `MilestoneApprovalThresholdNotMet`. If the release was never requested, it returns `MilestoneNotRequested`.

## Events

| Event | Data |
|-------|------|
| `campaign_cancelled` | Final pledged total |
| `milestone_voted` | Whether the voter approved |
| `milestone_released` | Amount paid |
| `refunded` | Amount refunded |

See the [event catalogue](event-catalogue.md#crowdfund-contract) for topics.

## Limitations

- `votes_required` is stored but not enforced. Only the pledge-weighted quorum gates a release.
- Voting does not require a prior release request; only the release itself does.
- `release_milestone` does not check the deadline, the goal, or cancellation. If a milestone is released and the campaign then becomes refundable, the contract may not hold enough to refund everyone.
- `set_milestones` can be called again after a release. Replacing the set does not reset or account for tranches already paid.
- Voting power is recorded when the vote is cast. Later pledges count only after voting again, and because a re-vote subtracts the current pledge, changing a pledge between votes skews the tally.
- Pledges made through `pledge_with_token` count toward `total_pledged`, but releases, claims, and refunds pay only in the campaign token.
