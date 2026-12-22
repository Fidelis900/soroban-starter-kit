# Oracle Contract

The `oracle` contract stores price updates pushed by an admin or authorized
publishers and exposes read accessors with explicit freshness and aggregation
rules. Consumers should pick the accessor that matches their trust and latency
requirements.

## Price Accessors

| Accessor | Input freshness rule | Source | Fails when |
| --- | --- | --- | --- |
| `get_price()` | Ledger age must be `<= staleness_threshold` | Latest admin `update_price` value | Not initialized, or stale |
| `get_price_checked(max_age)` | Timestamp age must be `<= max_age` seconds | Latest admin `update_price` value | Not initialized, or stale |
| `get_price_data()` | No freshness check | Latest admin `update_price` value + metadata | Not initialized |
| `get_median_price(max_staleness_seconds)` | Each publisher submission must have timestamp age `<= max_staleness_seconds` | Fresh submissions from configured publishers | No publishers configured, no fresh data, or quorum not met |
| `get_twap(window)` | Observation timestamp must be within `window` seconds of `now` | Instance history ring buffer | No observation in window |
| `get_ema(smoothing_bps)` | Uses the full stored history (no time window) | Instance history ring buffer | Invalid smoothing factor, or no history |
| `get_price_for(asset)` | Ledger age must be `<= staleness_threshold` | Per-asset persistent feed | Not initialized, asset missing, or stale |
| `get_twap_for(asset, window)` | Observation timestamp must be within `window` seconds of `now` | Per-asset history ring buffer | No observation in window |
| `get_asset_feed(asset)` | No freshness check | Per-asset persistent feed + metadata | Asset missing |

## Staleness Rules

The oracle uses two staleness models depending on the accessor:

### Ledger-based staleness (configured threshold)

`staleness_threshold` is set during `initialize` and is measured in ledgers.

- A price is **fresh** when `current_ledger - updated_at <= staleness_threshold`.
- A price is **stale** when `current_ledger - updated_at > staleness_threshold`.
- `get_price()` and `get_price_for(asset)` enforce this rule and return
  `OracleError::StalePrice` when stale.
- `is_stale()` reports the same condition (`true` when stale or missing).
- `time_until_stale()` returns the remaining ledgers before expiry, or `0` when
  stale/missing.

`get_price()` also emits `heartbeat_warning` when a fresh price is inside the
last 20% of its heartbeat window, and `update_price()` emits
`heartbeat_recovered` when a new update arrives after the previous value had
already expired.

### Timestamp-based staleness (caller-supplied)

Timestamp-based accessors compare `ledger.timestamp()` (Unix seconds) against a
stored/submitted timestamp:

- A value is **fresh** when `now - updated_at_timestamp <= max_age`.
- A value is **stale** when `now - updated_at_timestamp > max_age`.

Where this applies:

- `get_price_checked(max_age)`: rejects the admin price with
  `OracleError::StalePrice` when stale.
- `get_median_price(max_staleness_seconds)`: ignores stale publisher submissions
  and only aggregates fresh ones. If no fresh submissions remain, it returns
  `OracleError::NoPublisherData`. If fresh submissions are fewer than
  `min_quorum` (default `1`, configurable via `set_min_quorum`), it returns
  `OracleError::InsufficientQuorum`.
- `get_twap(window)` / `get_twap_for(asset, window)`: include only observations
  whose timestamps fall within the last `window` seconds.

## TWAP Windows

`get_twap(window)` and `get_twap_for(asset, window)` compute a time-weighted
average price over observations inside the requested `window` (seconds).

- Observation source: a ring buffer capped at `MAX_HISTORY = 30` entries.
  New observations are appended by `update_price`, `submit_price`, and per-asset
  updates; when full, the oldest entry is dropped.
- Same-timestamp updates are merged in place (prices are averaged) to avoid
  zero-duration segments that would distort weighting.
- Each observation is weighted by how long it was active:
  `weight = next_timestamp - observation_timestamp` (or `now - timestamp` for
  the latest observation in the window).
- Zero-duration segments are skipped.
- If all weights collapse to zero (for example, a degenerate same-timestamp
  window), the latest in-window price is returned.
- If no observation falls inside the window, the call returns
  `OracleError::InsufficientHistory`.

Safety assumptions:

- TWAP smooths short-lived spikes but is only as good as the available history.
  A short window or sparse updates can make TWAP track spot closely.
- Consumers should choose a window that is large relative to expected update
  cadence and should handle `InsufficientHistory`.

## EMA

`get_ema(smoothing_bps)` computes an exponential moving average over the stored
history ring buffer (oldest to newest).

- `smoothing_bps` is the alpha factor in basis points and must be in
  `1..=10_000` (`BPS_DENOMINATOR = 10_000`).
- `alpha = smoothing_bps / 10_000`.
- The EMA is seeded with the oldest observation, then updated as:
  `ema = ema + (price - ema) * alpha`.
- Higher `smoothing_bps` reacts faster (tracks spot more closely). Lower values
  smooth noise more aggressively.
- There is no timestamp window parameter; EMA uses the available history buffer
  (up to 30 observations).

Safety assumptions:

- EMA is sensitive to the order and cadence of stored observations, not elapsed
  wall-clock time between them.
- With few observations, EMA can be dominated by recent pushes. Callers should
  ensure the feed has enough update history for their risk model.

## Other Safety Checks

- `update_price` / `update_asset_price` reject non-positive prices.
- `submit_price` rejects non-positive prices, unauthorized publishers, same-ledger
  resubmissions, and submissions older than `max_submission_age` when configured.
- `get_median_price` applies an IQR outlier filter before taking the median when
  at least 4 fresh submissions are present.
- Per-asset feeds can be paused by the deviation circuit breaker; paused feeds
  reject updates until `unpause_feed`.
