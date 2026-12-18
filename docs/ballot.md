# Ballot Contract

The ballot contract (`contracts/ballot`) is a multi-choice on-chain ballot.
It supports several voting modes on the same deployed contract: plain
single-choice voting, eligibility-whitelisted voting, quadratic-weighted
voting, secret commit–reveal voting (including an anonymous blinded variant),
and ranked-choice ballots. This page describes each mode, how the ballot
moves between phases, and how votes are tallied.

## Lifecycle overview

```text
initialize ──► register voters ──► voting window ──► tally / close
                    │                    │
                    └─ optionally: whitelisting, commit phase, reveal phase
```

1. **Initialize.** The admin calls `initialize(admin, voting_start,
   voting_end, choices, quorum)` once. `choices` is the ordered list of
   option labels (e.g. `["no", "yes"]`); a vote's `choice` argument is a
   0-based index into that list. The window must be planned in the future:
   `voting_start` must be at least `MIN_DEADLINE_BUFFER` (10) ledgers ahead
   of the current ledger and `voting_end` at least `MIN_VOTING_DURATION`
   (10) ledgers after `voting_start`, otherwise initialization fails with
   `InvalidWindow`. `quorum` is the minimum turnout (see [Tally rules](#tally-rules)).
2. **Register voters.** The admin calls `register_voter(voter)` for each
   eligible address. `deregister_voter(voter)` undoes a registration, but
   only before any vote has been cast (`VotingAlreadyStarted` afterwards).
3. **Vote.** Registered voters vote during the voting window (inclusive
   `voting_start`/`voting_end` ledger range, and only while voting is
   active) using one of the modes below. A voter may vote once per mode
   family: plain, whitelisted, and quadratic voting all share the single
   `HasVoted` flag, ranked ballots have their own per-voter record, and
   commit–reveal voters commit once and reveal once.
4. **Tally and close.** `get_tally()` reads current counts at any time
   without closing the ballot. `tally_all()` (or the two-choice `tally()`)
   certifies the result and closes voting; once `voting_end` has passed
   anyone may call it, and before that only the admin may.

### Whitelist gating (all modes)

The admin maintains a compact eligibility BitSet with `whitelist_voter`
and `unwhitelist_voter`; `is_whitelisted(voter)` reads a voter's bit.
Every voter-authenticated voting entry point (`vote`, `vote_whitelisted`,
`vote_quadratic`, `vote_ranked`, `commit_vote`, `reveal_vote`, and
`commit_vote_blinded`) passes through one shared internal whitelist gate:

- Once any voter has been whitelisted, the whitelist is **enabled** and a
  registered voter who is not on it is rejected (`NotWhitelisted`) on all
  of those paths.
- Until then — no voter has ever been whitelisted — the gate is a no-op
  and behaviour is exactly as it was before whitelisting existed.
- `vote_whitelisted` is the exception in one respect: because its name
  promises whitelisted voting, it always requires eligibility, even if no
  other voter has been whitelisted yet.

Unwhitelisting a voter does not deregister them, but while the whitelist
is enabled it blocks their votes on every gated path. The blinded reveal
(`reveal_vote_blinded`) is the one entry point the gate cannot be applied
to directly — a relayer submits it and no voter identity is carried — so
eligibility is enforced at `commit_vote_blinded` time instead.

## Voting modes

### Plain single-choice voting — `vote(voter, choice)`

The base mode. The voter must be registered, voting must be active and
inside the window, and the voter must not have voted already. `choice`
must be a valid index into the configured choices. A successful vote adds
1 to that choice's count. For two-choice ballots the conventional mapping
is `0 = no`, `1 = yes`, which also drives the backward-compatible
`get_no_votes()` / `get_yes_votes()` counters.

### Whitelisted voting — `vote_whitelisted(voter, choice)`

Identical to plain voting, except the voter must additionally be on the
eligibility whitelist (`NotWhitelisted` otherwise). Use this entry point
when eligibility is simply "registered **and** whitelisted", even if the
admin has not whitelisted anyone on the other paths.

### Quadratic voting — `vote_quadratic(voter, choice, tokens)`

The voter's weight is `floor(sqrt(tokens))` instead of 1: 100 tokens cast
weight 10, 400 tokens weight 20, so large holders gain influence only at a
square-root rate. `tokens = 0` is rejected with `ZeroTokenBalance`.
`quadratic_weight(tokens)` exposes the same weight calculation for
clients that want to preview it. All other rules (window, registration,
whitelist gate, single vote, valid choice) match plain voting, and the
weight — not 1 — is added to the choice tally and to total turnout.

### Secret commit–reveal voting

Commit–reveal hides choices until everyone has committed, preventing the
bandwagon effect. It runs on admin-controlled phase flags rather than the
voting-window dates:

| Transition | Entry point | Effect |
| --- | --- | --- |
| Open commit phase | `start_commit_phase()` (admin) | `CommitPhase = true`, `RevealPhase = false`, voting marked active |
| Commit | `commit_vote(voter, commitment)` | Stores `commitment = sha256(voter_bytes ++ choice_be32 ++ salt)`; no choice is recorded |
| Open reveal phase | `start_reveal_phase()` (admin) | `CommitPhase = false`, `RevealPhase = true` |
| Reveal | `reveal_vote(voter, choice, salt)` | Recomputes the hash from the preimage; on a match the commitment is consumed, the voter is marked revealed, and the choice is tallied (+1) |

Rules:

- Only registered voters may commit or reveal, each at most once: a second
  commit by the same voter panics, as does a reveal with no prior
  commitment or a preimage that does not match.
- Commits are only accepted while the commit phase is active and reveals
  only while the reveal phase is active; the phase checks panic otherwise.
- During the commit phase commitments add no choice counts at all —
  a choice is only tallied when its reveal lands.
- A mismatched (choice, salt) reveal panics and does **not** consume the
  commitment, so the voter can retry with the correct preimage.

#### Anonymous blinded variant

`commit_vote_blinded(voter, commitment)` and
`reveal_vote_blinded(commitment, secret, choice, proof)` are the same
two-phase scheme with the voter binding removed from the commitment:
`commitment = sha256(secret ++ choice_be32 ++ proof)`.

- Committing still requires a registered, authenticated voter (and passes
  the whitelist gate), so eligibility is decided up front. Each commitment
  hash may be registered only once.
- Revealing is permissionless: **any relayer** may submit a valid
  preimage, and the contract never learns which voter it belonged to. The
  emitted event contains only the commitment hash and the choice.
- Replays are rejected (a revealed commitment cannot be revealed again),
  as are unknown commitments, reveals outside the reveal phase, and
  preimages that do not hash to the commitment.

### Ranked-choice voting — `vote_ranked(voter, preferences)`

The voter submits an ordered `preferences` list of choice indices, most
preferred first. The list must be non-empty, every index must be in range,
and no index may repeat; violations panic. Voting must be active and the
voter must be registered (and pass the whitelist gate), and each voter may
submit one ranked ballot.

The ballot is stored per voter and increments the ranked-ballot and total
vote counters by 1; the event emitted names the voter and their first
preference. Note the current tally behaviour described under
[Tally rules](#tally-rules): ranked preferences are recorded for
off-chain counting, and `tally_ranked()` presently returns an empty round
list rather than computing instant-runoff rounds on-chain.

## Tally rules

- **Per-choice counts.** `get_tally()` returns the count for every choice
  in declaration order, at any time, with no authentication and without
  closing the ballot. Plain, whitelisted, commit–reveal, and blinded
  reveals add 1 to a choice; quadratic votes add `floor(sqrt(tokens))`.
  Counters for choices 0 and 1 are mirrored into the legacy no/yes
  counters (`get_no_votes()` / `get_yes_votes()`; weighted the same way
  for quadratic votes).
- **Ranked ballots.** Ranked preferences are stored per voter but are not
  added to the per-choice counts, and `tally_ranked()` returns an empty
  result set (ballots are not enumerable on-chain, so no instant-runoff
  rounds can be computed without an explicit ballot feed). Ranked ballots
  do count +1 toward total turnout.
- **Turnout and quorum.** `total_votes()` is the weighted sum of accepted
  votes (quadratic weights included, ranked ballots counting 1 each).
  `tally_all()` certifies only if turnout is at least the `quorum` set at
  initialization; below quorum it returns `BallotResult::QuorumNotMet`
  instead of the counts. At or above quorum it returns
  `BallotResult::Certified(counts)`.
- **Closing.** `tally_all()` and the two-choice `tally()` (which returns
  `(yes_votes, no_votes)`) deactivate voting. Before `voting_end`, only
  the admin may call them; after `voting_end`, anyone may — closing a
  ballot is permissionless once its window has ended.
- **Double voting.** Plain, whitelisted, and quadratic votes share one
  per-voter flag, so mixing those modes still yields one counted vote per
  voter. Ranked ballots and commit–reveal commitments are tracked
  separately per voter.

## Errors at a glance

| Error | Meaning |
| --- | --- |
| `NotInitialized` | Contract not initialized yet |
| `AlreadyInitialized` | `initialize` called twice |
| `NoChoices` / `InvalidChoice` | Empty choice list, or choice index out of range |
| `InvalidWindow` | Voting window starts too soon or is too short |
| `VotingNotStarted` / `VotingClosed` | Vote outside the window, or after the ballot was tallied closed |
| `NotRegistered` / `NotWhitelisted` | Voter not registered, or not on the (enabled) whitelist |
| `AlreadyVoted` / `VotingAlreadyStarted` | Voter already voted; deregistration attempted after voting began |
| `ZeroTokenBalance` | Quadratic vote with `tokens = 0` |

Commit–reveal and ranked entry points use the same eligibility rules but
signal phase, registration, and ballot-shape failures by panicking (for
example "commit phase is not active" or "ranked ballot contains duplicate
choice index") rather than returning a typed error.
