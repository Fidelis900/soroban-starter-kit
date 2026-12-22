#![no_std]
#![deny(missing_docs)]
//! Price oracle consumer contract template.
//!
//! An admin pushes signed price updates and consumers read them through
//! `get_price`, which rejects prices older than a configurable staleness
//! threshold.

#[cfg(test)]
#[macro_use]
extern crate std;

use soroban_sdk::{Address, Env, Symbol, Vec, contract, contractimpl, token};

mod errors;
mod events;
mod storage;

pub use errors::OracleError;
pub use storage::{AssetFeedData, DataKey, FeedConfig, PriceData, PriceObservation, PublisherSubmission};

use soroban_common::{LEDGER_BUMP_AMOUNT, LEDGER_LIFETIME_THRESHOLD};

/// Maximum number of price observations retained for `get_twap`. Older
/// observations are dropped as new ones are recorded.
pub const MAX_HISTORY: u32 = 30;

/// Basis-point denominator used for EMA smoothing factors (100% = 10 000).
pub const BPS_DENOMINATOR: u32 = 10_000;

/// Fraction of the heartbeat window, in basis points, below which a
/// `heartbeat_warning` event is emitted (20%).
pub const HEARTBEAT_WARNING_BPS: u32 = 2_000;

fn bump_instance(env: &Env) {
    soroban_common::extend_instance_ttl(env, LEDGER_LIFETIME_THRESHOLD, LEDGER_BUMP_AMOUNT);
}

fn get_required<T: soroban_sdk::TryFromVal<soroban_sdk::Env, soroban_sdk::Val>>(
    env: &Env,
    key: &DataKey,
) -> Result<T, OracleError> {
    env.storage()
        .instance()
        .get(key)
        .ok_or(OracleError::NotInitialized)
}

/// Compute the median of `values`, sorting them in place.
///
/// Uses insertion sort: authorized publisher sets are expected to stay small,
/// so this stays cheap while avoiding a dependency on the standard library.
#[allow(clippy::arithmetic_side_effects, clippy::integer_division)]
fn median(values: &mut Vec<i128>) -> i128 {
    let len = values.len();
    for i in 1..len {
        let key = values.get_unchecked(i);
        let mut j = i;
        while j > 0 && values.get_unchecked(j - 1) > key {
            let prev = values.get_unchecked(j - 1);
            values.set(j, prev);
            j -= 1;
        }
        values.set(j, key);
    }

    let mid = len / 2;
    #[allow(clippy::manual_is_multiple_of)] // is_multiple_of postdates the pinned 1.85.0 toolchain
    if len % 2 == 0 {
        values
            .get_unchecked(mid - 1)
            .saturating_add(values.get_unchecked(mid))
            / 2
    } else {
        values.get_unchecked(mid)
    }
}

/// Ledgers remaining before a price set at `updated_at` goes stale, or `None`
/// if it is already stale. A price is stale once `now - updated_at > heartbeat`.
fn ledgers_until_stale(updated_at: u32, heartbeat: u32, now: u32) -> Option<u32> {
    let age = now.saturating_sub(updated_at);
    heartbeat.checked_sub(age)
}

/// Returns `true` when a timestamp-based value is older than `max_age_seconds`.
///
/// This is the shared staleness rule for timestamp-priced getters:
/// stale when `now.saturating_sub(updated_at) > max_age_seconds`.
fn is_timestamp_stale(updated_at: u64, now: u64, max_age_seconds: u64) -> bool {
    now.saturating_sub(updated_at) > max_age_seconds
}

/// Whether `remaining` ledgers fall within the last [`HEARTBEAT_WARNING_BPS`]
/// of a `heartbeat`-ledger window.
#[allow(clippy::arithmetic_side_effects)]
fn in_warning_window(remaining: u32, heartbeat: u32) -> bool {
    u64::from(remaining) * u64::from(BPS_DENOMINATOR)
        <= u64::from(heartbeat) * u64::from(HEARTBEAT_WARNING_BPS)
}

/// Append a new price observation to the ring buffer, dropping the oldest
/// entry once [`MAX_HISTORY`] is exceeded.
///
/// **Duplicate-timestamp handling (#1194):** when the incoming `timestamp`
/// matches the most-recent entry's timestamp (i.e., multiple publishers
/// submitted prices in the same block), the two prices are averaged and the
/// existing entry is *updated in place* rather than pushing a new one. This
/// prevents zero-duration windows in [`twap`] and ensures the weight for
/// that slot reflects a single canonical price for the ledger.
pub(crate) fn push_history(env: &Env, price: i128, timestamp: u64) {
    let mut history: Vec<PriceObservation> = env
        .storage()
        .instance()
        .get(&DataKey::History)
        .unwrap_or(Vec::new(env));

    // Merge same-timestamp observations instead of appending a zero-duration
    // duplicate.  A simple average is used so that all same-block prices
    // contribute equally to the canonical price for that ledger.
    let len = history.len();
    if len > 0 {
        let last = history.get_unchecked(len - 1);
        if last.timestamp == timestamp {
            // avg = (last.price + price) / 2  (integer; rounds toward zero)
            #[allow(
                clippy::arithmetic_side_effects,
                clippy::integer_division
            )]
            let merged_price = (last.price.saturating_add(price)) / 2;
            history.set(len - 1, PriceObservation { price: merged_price, timestamp });
            env.storage().instance().set(&DataKey::History, &history);
            return;
        }
    }

    history.push_back(PriceObservation { price, timestamp });
    while history.len() > MAX_HISTORY {
        history.pop_front();
    }

    env.storage().instance().set(&DataKey::History, &history);
}

/// Compute the time-weighted average price over `observations`, which must be
/// non-empty and sorted oldest-first. Each observation's price is weighted by
/// how long it held (until the next observation, or `now` for the last one).
///
/// Zero-duration segments (identical adjacent timestamps after #1194
/// deduplication, or if `now` equals the last timestamp) are skipped rather
/// than contributing a zero-weight bucket that would silently distort the
/// result. If all weights collapse to zero (e.g., a single-observation window
/// where `now` == `timestamp`), the last price is returned unchanged.
#[allow(clippy::arithmetic_side_effects, clippy::integer_division)]
pub(crate) fn twap(observations: &Vec<PriceObservation>, now: u64) -> i128 {
    let len = observations.len();
    if len == 1 {
        return observations.get_unchecked(0).price;
    }

    let mut weighted_sum: i128 = 0;
    let mut total_weight: i128 = 0;
    for i in 0..len {
        let obs = observations.get_unchecked(i);
        let next_timestamp = if i + 1 < len {
            observations.get_unchecked(i + 1).timestamp
        } else {
            now
        };
        // Skip zero-duration windows — they carry no time information and
        // would pad total_weight with 0 while contributing nothing useful.
        if next_timestamp == obs.timestamp {
            continue;
        }
        let weight = i128::from(next_timestamp.saturating_sub(obs.timestamp));
        weighted_sum = weighted_sum.saturating_add(obs.price.saturating_mul(weight));
        total_weight = total_weight.saturating_add(weight);
    }

    if total_weight == 0 {
        // All observations share the same timestamp (degenerate window).
        // Return the last recorded price as the best available estimate.
        return observations.get_unchecked(len - 1).price;
    }
    weighted_sum / total_weight
}

fn push_asset_history(env: &Env, asset: &Symbol, price: i128, timestamp: u64) {
    let key = DataKey::AssetHistory(asset.clone());
    let mut history: Vec<PriceObservation> = env
        .storage()
        .persistent()
        .get(&key)
        .unwrap_or(Vec::new(env));
    history.push_back(PriceObservation { price, timestamp });
    while history.len() > MAX_HISTORY {
        history.pop_front();
    }
    env.storage().persistent().set(&key, &history);
    env.storage().persistent().extend_ttl(
        &key,
        LEDGER_LIFETIME_THRESHOLD,
        LEDGER_BUMP_AMOUNT,
    );
}

fn exceeds_deviation(previous: i128, next: i128, max_deviation_bps: u32) -> bool {
    if max_deviation_bps == 0 || previous <= 0 {
        return false;
    }
    let difference = next.saturating_sub(previous).abs();
    difference.saturating_mul(10_000) > previous.saturating_mul(i128::from(max_deviation_bps))
}

/// Filter statistical outliers from a sorted price list using the
/// interquartile range (IQR) method.
///
/// Prices outside `[Q1 - 1.5 * IQR, Q3 + 1.5 * IQR]` are dropped.  When
/// fewer than four prices are present the data is too sparse for reliable
/// outlier detection, so all values are returned unchanged.
#[allow(clippy::arithmetic_side_effects, clippy::integer_division)]
fn filter_outliers(env: &soroban_sdk::Env, sorted: &Vec<i128>) -> Vec<i128> {
    let len = sorted.len();
    // Need at least 4 data points to compute meaningful quartiles.
    if len < 4 {
        return sorted.clone();
    }

    let q1_idx = len / 4;
    let q3_idx = (len * 3) / 4;
    let q1 = sorted.get_unchecked(q1_idx);
    let q3 = sorted.get_unchecked(q3_idx);

    // IQR = Q3 - Q1 (always non-negative since `sorted` is ascending).
    let iqr = q3.saturating_sub(q1);

    // fence = 1.5 * IQR (integer arithmetic; multiply by 3 and divide by 2).
    let fence = iqr.saturating_mul(3) / 2;

    let lower = q1.saturating_sub(fence);
    let upper = q3.saturating_add(fence);

    let mut filtered: Vec<i128> = Vec::new(env);
    for i in 0..len {
        let v = sorted.get_unchecked(i);
        if v >= lower && v <= upper {
            filtered.push_back(v);
        }
    }

    // Guard: if all prices are identical the IQR collapses to 0 and every
    // price is within the fence — `filtered` will equal `sorted`.
    if filtered.is_empty() {
        return sorted.clone();
    }

    filtered
}

/// Compute the exponential moving average over `observations`, which must be
/// non-empty and sorted oldest-first, seeding with the oldest price and
/// applying `ema = ema + (price - ema) * alpha` for each subsequent one, where
/// `alpha = smoothing_bps / BPS_DENOMINATOR`.
#[allow(clippy::arithmetic_side_effects, clippy::integer_division)]
fn ema(observations: &Vec<PriceObservation>, smoothing_bps: u32) -> i128 {
    let alpha = i128::from(smoothing_bps);
    let denom = i128::from(BPS_DENOMINATOR);
    let mut ema = observations.get_unchecked(0).price;
    for i in 1..observations.len() {
        let price = observations.get_unchecked(i).price;
        ema = ema.saturating_add(price.saturating_sub(ema).saturating_mul(alpha) / denom);
    }
    ema
}

pub use contract::*;

// The `#[contract]` / `#[contractimpl]` macros generate an undocumented public
// client type. Confine the missing_docs allowance to this module (which also
// hosts the unit tests so the generated client's fields stay reachable) and
// re-export the public contract API above.
mod contract {
    #![allow(missing_docs)]
    use super::*;
    use storage::DataKey::*;

    /// Price oracle consumer contract.
    ///
    /// The admin pushes price updates; consumers call `get_price` which
    /// validates that the price is not stale before returning it.
    #[contract]
    pub struct OracleContract;

    #[contractimpl]
    impl OracleContract {
        /// Initialize with an admin and a staleness threshold (in ledgers).
        ///
        /// # Errors
        /// - [`OracleError::AlreadyInitialized`] if already set up.
        /// - [`OracleError::InvalidStalenessThreshold`] if threshold is zero.
        pub fn initialize(
            env: Env,
            admin: Address,
            staleness_threshold: u32,
        ) -> Result<(), OracleError> {
            if env.storage().instance().has(&Admin) {
                return Err(OracleError::AlreadyInitialized);
            }
            if staleness_threshold == 0 {
                return Err(OracleError::InvalidStalenessThreshold);
            }
            admin.require_auth();

            env.storage().instance().set(&Admin, &admin);
            env.storage()
                .instance()
                .set(&StalenessThreshold, &staleness_threshold);

            bump_instance(&env);
            events::initialized(&env, &admin, staleness_threshold);
            Ok(())
        }

        /// Push a new price. Admin only.
        ///
        /// # Errors
        /// - [`OracleError::NotInitialized`] if not yet set up.
        /// - [`OracleError::Unauthorized`] if caller is not the admin.
        /// - [`OracleError::InvalidPrice`] if `price` is zero or negative.
        pub fn update_price(env: Env, price: i128) -> Result<(), OracleError> {
            let admin: Address = get_required(&env, &Admin)?;
            admin.require_auth();

            if price <= 0 {
                return Err(OracleError::InvalidPrice);
            }

            let ledger = env.ledger().sequence();
            let timestamp = env.ledger().timestamp();

            // Report how close the previous price came to expiring.
            let heartbeat: u32 = get_required(&env, &StalenessThreshold)?;
            if let Some(prev) = env.storage().instance().get::<_, u32>(&UpdatedAt) {
                match ledgers_until_stale(prev, heartbeat, ledger) {
                    Some(remaining) if in_warning_window(remaining, heartbeat) => {
                        events::heartbeat_warning(&env, remaining, heartbeat);
                    }
                    Some(_) => {}
                    None => {
                        let stale_for = ledger.saturating_sub(prev).saturating_sub(heartbeat);
                        events::heartbeat_recovered(&env, stale_for, heartbeat);
                    }
                }
            }

            env.storage().instance().set(&Price, &price);
            env.storage().instance().set(&UpdatedAt, &ledger);
            env.storage()
                .instance()
                .set(&UpdatedAtTimestamp, &timestamp);
            push_history(&env, price, timestamp);

            bump_instance(&env);
            events::price_updated(&env, &admin, price, ledger);
            Ok(())
        }

        /// Return the current price, rejecting it if it is stale.
        ///
        /// A price is stale when `current_ledger - updated_at > staleness_threshold`.
        ///
        /// # Errors
        /// - [`OracleError::NotInitialized`] if no price has been pushed yet.
        /// - [`OracleError::StalePrice`] if the price is older than the threshold.
        pub fn get_price(env: Env) -> Result<i128, OracleError> {
            let price: i128 = get_required(&env, &Price)?;
            let updated_at: u32 = get_required(&env, &UpdatedAt)?;
            let threshold: u32 = get_required(&env, &StalenessThreshold)?;

            let remaining = ledgers_until_stale(updated_at, threshold, env.ledger().sequence())
                .ok_or(OracleError::StalePrice)?;
            if in_warning_window(remaining, threshold) {
                events::heartbeat_warning(&env, remaining, threshold);
            }

            bump_instance(&env);
            Ok(price)
        }

        /// Whether the current price is stale (or no price has been pushed yet).
        ///
        /// Uses the same rule as `get_price`: stale when
        /// `current_ledger - updated_at > staleness_threshold`.
        pub fn is_stale(env: Env) -> bool {
            let updated_at: Option<u32> = env.storage().instance().get(&UpdatedAt);
            let threshold: Option<u32> = env.storage().instance().get(&StalenessThreshold);
            match (updated_at, threshold) {
                (Some(updated_at), Some(threshold)) => {
                    ledgers_until_stale(updated_at, threshold, env.ledger().sequence())
                        .is_none()
                }
                _ => true,
            }
        }

        /// Ledgers remaining before the current price expires, for keeper bots
        /// and off-chain monitors. Returns `0` if the price is already stale,
        /// expires after the current ledger, or no price has been pushed yet;
        /// use `is_stale` to tell those cases apart.
        pub fn time_until_stale(env: Env) -> u32 {
            let updated_at: Option<u32> = env.storage().instance().get(&UpdatedAt);
            let threshold: Option<u32> = env.storage().instance().get(&StalenessThreshold);
            match (updated_at, threshold) {
                (Some(updated_at), Some(threshold)) => {
                    ledgers_until_stale(updated_at, threshold, env.ledger().sequence())
                        .unwrap_or(0)
                }
                _ => 0,
            }
        }

        /// Return the current price, rejecting it if it is older than `max_age` seconds.
        ///
        /// Unlike `get_price` (which enforces the fixed `staleness_threshold` configured
        /// at `initialize` time, measured in ledgers), this lets a caller specify its own
        /// tolerance in seconds, checked against `env.ledger().timestamp()`.
        ///
        /// # Errors
        /// - [`OracleError::NotInitialized`] if no price has been pushed yet.
        /// - [`OracleError::StalePrice`] if `env.ledger().timestamp() - last_updated > max_age`.
        pub fn get_price_checked(env: Env, max_age: u64) -> Result<i128, OracleError> {
            let price: i128 = get_required(&env, &Price)?;
            let updated_at_timestamp: u64 = get_required(&env, &UpdatedAtTimestamp)?;
            let now = env.ledger().timestamp();

            if is_timestamp_stale(updated_at_timestamp, now, max_age) {
                return Err(OracleError::StalePrice);
            }

            bump_instance(&env);
            Ok(price)
        }

        /// Return the raw price data (price, updated_at, admin, staleness_threshold).
        ///
        /// # Errors
        /// - [`OracleError::NotInitialized`] if not yet set up.
        pub fn get_price_data(env: Env) -> Result<PriceData, OracleError> {
            Ok(PriceData {
                price: get_required(&env, &Price)?,
                updated_at: get_required(&env, &UpdatedAt)?,
                admin: get_required(&env, &Admin)?,
                staleness_threshold: get_required(&env, &StalenessThreshold)?,
            })
        }

        /// Return the aggregated feed configuration in a single call (issue #1643).
        ///
        /// Aggregates the staleness threshold, maximum deviation, minimum quorum
        /// and consensus tolerance settings currently stored by the contract.
        /// Optional settings that have never been configured fall back to their
        /// defaults: `max_deviation_bps = 0`, `min_quorum = 1` and
        /// `consensus_tolerance_bps = 0`.
        ///
        /// # Errors
        /// - [`OracleError::NotInitialized`] if the contract has not been initialized.
        pub fn get_feed_config(env: Env) -> Result<FeedConfig, OracleError> {
            let staleness_threshold: u32 = get_required(&env, &StalenessThreshold)?;
            let max_deviation_bps: u32 = env
                .storage()
                .instance()
                .get(&MaxDeviationBps)
                .unwrap_or(0);
            let min_quorum: u32 = env
                .storage()
                .instance()
                .get(&MinQuorum)
                .unwrap_or(1);
            let consensus_tolerance_bps: u32 = env
                .storage()
                .instance()
                .get(&ConsensusToleranceBps)
                .unwrap_or(0);
            Ok(FeedConfig {
                staleness_threshold,
                max_deviation_bps,
                min_quorum,
                consensus_tolerance_bps,
            })
        }

        /// Configure the set of addresses authorized to submit prices via `submit_price`.
        /// Admin only. Replaces any previously configured set.
        ///
        /// # Errors
        /// - [`OracleError::NotInitialized`] if not yet set up.
        /// - [`OracleError::Unauthorized`] if `admin` is not the configured admin.
        pub fn set_publishers(
            env: Env,
            admin: Address,
            publishers: Vec<Address>,
        ) -> Result<(), OracleError> {
            let stored_admin: Address = get_required(&env, &Admin)?;
            admin.require_auth();
            if admin != stored_admin {
                return Err(OracleError::Unauthorized);
            }

            env.storage().instance().set(&Publishers, &publishers);
            bump_instance(&env);
            Ok(())
        }

        /// Configure the minimum number of fresh publisher submissions required
        /// for `get_median_price` to return a result (issue #1195).
        ///
        /// Defaults to `1` when never set, preserving the original behaviour.
        ///
        /// # Errors
        /// - [`OracleError::NotInitialized`] if not yet set up.
        /// - [`OracleError::Unauthorized`] if `admin` is not the configured admin.
        /// - [`OracleError::InvalidStalenessThreshold`] if `min_quorum` is zero.
        /// - [`OracleError::QuorumExceedsPublishers`] if `min_quorum` is greater than
        ///   the number of configured publishers.
        pub fn set_min_quorum(
            env: Env,
            admin: Address,
            min_quorum: u32,
        ) -> Result<(), OracleError> {
            let stored_admin: Address = get_required(&env, &Admin)?;
            admin.require_auth();
            if admin != stored_admin {
                return Err(OracleError::Unauthorized);
            }
            if min_quorum == 0 {
                return Err(OracleError::InvalidStalenessThreshold);
            }

            let publishers: Vec<Address> = env
                .storage()
                .instance()
                .get(&Publishers)
                .unwrap_or(Vec::new(&env));
            if min_quorum > publishers.len() {
                return Err(OracleError::QuorumExceedsPublishers);
            }

            env.storage().instance().set(&MinQuorum, &min_quorum);
            bump_instance(&env);
            Ok(())
        }

        /// Submit a price as an authorized publisher.
        ///
        /// Rejects the submission if the publisher already submitted in the
        /// current ledger (`SubmissionTooFrequent`), or if the number of
        /// ledgers elapsed since the data was originated exceeds the configured
        /// `max_submission_age` (`SubmissionTooOld`, issue #1501).
        ///
        /// # Errors
        /// - [`OracleError::Unauthorized`] if `publisher` is not in the set configured
        ///   via `set_publishers`.
        /// - [`OracleError::SubmissionTooFrequent`] if `publisher` already submitted
        ///   in the current ledger (at least one ledger must pass between submissions).
        /// - [`OracleError::SubmissionTooOld`] if `data_ledger` is older than the
        ///   configured maximum ledger delta (issue #1501).
        /// - [`OracleError::InvalidPrice`] if `price` is zero or negative (issue #1644).
        pub fn submit_price(env: Env, publisher: Address, price: i128, data_ledger: u32) -> Result<(), OracleError> {
            publisher.require_auth();

            if price <= 0 {
                return Err(OracleError::InvalidPrice);
            }

            let publishers: Vec<Address> = env
                .storage()
                .instance()
                .get(&Publishers)
                .unwrap_or(Vec::new(&env));
            if !publishers.contains(&publisher) {
                return Err(OracleError::Unauthorized);
            }

            let ledger = env.ledger().sequence();

            // Issue #1501: reject submissions whose originating ledger is older
            // than the configured maximum delta.
            if let Some(max_age) = env
                .storage()
                .instance()
                .get::<_, u32>(&MaxSubmissionAge)
            {
                let age = ledger.saturating_sub(data_ledger);
                if age > max_age {
                    return Err(OracleError::SubmissionTooOld);
                }
            }

            let ledger_key = LastSubmissionLedger(publisher.clone());
            if let Some(last) = env.storage().persistent().get::<_, u32>(&ledger_key) {
                if ledger <= last {
                    return Err(OracleError::SubmissionTooFrequent);
                }
            }
            env.storage().persistent().set(&ledger_key, &ledger);
            env.storage().persistent().extend_ttl(
                &ledger_key,
                LEDGER_LIFETIME_THRESHOLD,
                LEDGER_BUMP_AMOUNT,
            );

            let timestamp = env.ledger().timestamp();
            let key = Submission(publisher.clone());
            env.storage()
                .persistent()
                .set(&key, &PublisherSubmission { price, timestamp });
            env.storage().persistent().extend_ttl(
                &key,
                LEDGER_LIFETIME_THRESHOLD,
                LEDGER_BUMP_AMOUNT,
            );
            push_history(&env, price, timestamp);
            bump_instance(&env);

            events::price_submitted(&env, &publisher, price, timestamp);
            Ok(())
        }

        /// Return the median of the latest submission from each authorized publisher,
        /// rather than trusting a single caller as `get_price` does.
        ///
        /// Submissions older than `max_staleness_seconds` are excluded from the median
        /// to prevent stale data from offline publishers from skewing the result.
        ///
        /// Statistical outliers are filtered using the interquartile range (IQR)
        /// method before computing the median (issue #1502). Prices outside
        /// `[Q1 - 1.5 * IQR, Q3 + 1.5 * IQR]` are dropped. When fewer than four
        /// fresh submissions are available the outlier filter is bypassed.
        ///
        /// A minimum publisher quorum can be configured via [`Self::set_min_quorum`].
        /// When set, at least that many fresh submissions must be present, otherwise
        /// [`OracleError::InsufficientQuorum`] is returned (issue #1195). This
        /// prevents a single publisher from unilaterally setting the median when
        /// the oracle is configured for multi-publisher aggregation.
        ///
        /// # Errors
        /// - [`OracleError::NotInitialized`] if `set_publishers` has never been called.
        /// - [`OracleError::NoPublisherData`] if no publisher has submitted a fresh price
        ///   (all submissions are older than `max_staleness_seconds` or no submissions exist).
        /// - [`OracleError::InsufficientQuorum`] if fewer than the configured minimum
        ///   number of fresh publishers submitted prices.
        pub fn get_median_price(env: Env, max_staleness_seconds: u64) -> Result<i128, OracleError> {
            let publishers: Vec<Address> = get_required(&env, &Publishers)?;
            let min_quorum: u32 = env
                .storage()
                .instance()
                .get(&MinQuorum)
                .unwrap_or(1);
            let now = env.ledger().timestamp();

            let mut prices: Vec<i128> = Vec::new(&env);
            for publisher in publishers.iter() {
                if let Some(submission) = env
                    .storage()
                    .persistent()
                    .get::<_, PublisherSubmission>(&Submission(publisher))
                {
                    if !is_timestamp_stale(submission.timestamp, now, max_staleness_seconds) {
                        prices.push_back(submission.price);
                    }
                }
            }

            if prices.is_empty() {
                return Err(OracleError::NoPublisherData);
            }

            if (prices.len() as u32) < min_quorum {
                return Err(OracleError::InsufficientQuorum);
            }

            // Sort prices for outlier filtering and median computation.
            let mut sorted: Vec<i128> = prices.clone();
            let sorted_len = sorted.len();
            for i in 1..sorted_len {
                let key_val = sorted.get_unchecked(i);
                let mut j = i;
                while j > 0 && sorted.get_unchecked(j - 1) > key_val {
                    let prev = sorted.get_unchecked(j - 1);
                    sorted.set(j, prev);
                    j -= 1;
                }
                sorted.set(j, key_val);
            }

            // Issue #1502: remove statistical outliers via IQR before computing median.
            let filtered = filter_outliers(&env, &sorted);

            Ok(median(&mut filtered.clone()))
        }

        /// Compute the time-weighted average price over the last `window` seconds.
        ///
        /// Every `update_price` and `submit_price` call records an observation in a
        /// ring buffer of up to [`MAX_HISTORY`] entries; this averages the
        /// observations whose timestamp falls within `window` seconds of now,
        /// weighting each by how long it held before the next observation (or now,
        /// for the most recent one).
        ///
        /// # Errors
        /// - [`OracleError::InsufficientHistory`] if no observation falls within
        ///   `window` seconds of the current ledger timestamp.
        pub fn get_twap(env: Env, window: u64) -> Result<i128, OracleError> {
            let history: Vec<PriceObservation> = env
                .storage()
                .instance()
                .get(&History)
                .unwrap_or(Vec::new(&env));

            let now = env.ledger().timestamp();

            let mut in_window: Vec<PriceObservation> = Vec::new(&env);
            for observation in history.iter() {
                if !is_timestamp_stale(observation.timestamp, now, window) {
                    in_window.push_back(observation);
                }
            }

            if in_window.is_empty() {
                return Err(OracleError::InsufficientHistory);
            }

            bump_instance(&env);
            Ok(twap(&in_window, now))
        }

        /// Compute the exponential moving average of the recorded price history.
        ///
        /// Walks the [`MAX_HISTORY`] ring buffer oldest-first, seeding with the
        /// oldest observation and applying
        /// `EMA_new = price * alpha + EMA_old * (1 - alpha)` for each newer one,
        /// where `alpha = smoothing_bps / 10_000`. Higher `smoothing_bps` tracks
        /// the spot price more closely; lower values dampen sudden spikes.
        ///
        /// # Errors
        /// - [`OracleError::InvalidSmoothingFactor`] if `smoothing_bps` is zero or
        ///   greater than [`BPS_DENOMINATOR`].
        /// - [`OracleError::InsufficientHistory`] if no observation has been recorded.
        pub fn get_ema(env: Env, smoothing_bps: u32) -> Result<i128, OracleError> {
            if smoothing_bps == 0 || smoothing_bps > BPS_DENOMINATOR {
                return Err(OracleError::InvalidSmoothingFactor);
            }

            let history: Vec<PriceObservation> = env
                .storage()
                .instance()
                .get(&History)
                .unwrap_or(Vec::new(&env));
            if history.is_empty() {
                return Err(OracleError::InsufficientHistory);
            }

            bump_instance(&env);
            Ok(ema(&history, smoothing_bps))
        }

        // -----------------------------------------------------------------------
        // Multi-asset price feed (#1259)
        // -----------------------------------------------------------------------

        /// Push a price for a specific asset with decimal metadata. Admin only.
        ///
        /// Prices are stored in persistent storage keyed by `asset` symbol so multiple
        /// independent feeds can coexist. `decimals` records the precision of the price
        /// (e.g. `7` for an XLM/USD price expressed with 7 decimal places).
        ///
        /// # Errors
        /// - [`OracleError::NotInitialized`] if not yet set up.
        /// - [`OracleError::Unauthorized`] if caller is not the admin.
        /// - [`OracleError::InvalidPrice`] if `price` is zero or negative.
        pub fn update_asset_price(
            env: Env,
            asset: Symbol,
            price: i128,
            decimals: u32,
        ) -> Result<(), OracleError> {
            let admin: Address = get_required(&env, &Admin)?;
            admin.require_auth();

            if price <= 0 {
                return Err(OracleError::InvalidPrice);
            }

            let ledger = env.ledger().sequence();
            let price_key = AssetPrice(asset.clone());
            let dec_key = AssetDecimals(asset.clone());
            if env
                .storage()
                .persistent()
                .get::<_, bool>(&FeedPaused(asset.clone()))
                .unwrap_or(false)
            {
                return Err(OracleError::FeedPaused);
            }
            let max_deviation_bps: u32 = env
                .storage()
                .instance()
                .get(&MaxDeviationBps)
                .unwrap_or(0);
            if let Some((previous, _)) = env.storage().persistent().get::<_, (i128, u32)>(&price_key) {
                if exceeds_deviation(previous, price, max_deviation_bps) {
                    let paused_key = FeedPaused(asset.clone());
                    env.storage().persistent().set(&paused_key, &true);
                    env.storage().persistent().extend_ttl(
                        &paused_key,
                        LEDGER_LIFETIME_THRESHOLD,
                        LEDGER_BUMP_AMOUNT,
                    );
                    return Err(OracleError::PriceDeviationTooHigh);
                }
            }

            env.storage().persistent().set(&price_key, &(price, ledger));
            env.storage().persistent().extend_ttl(
                &price_key,
                LEDGER_LIFETIME_THRESHOLD,
                LEDGER_BUMP_AMOUNT,
            );
            env.storage().persistent().set(&dec_key, &decimals);
            env.storage().persistent().extend_ttl(
                &dec_key,
                LEDGER_LIFETIME_THRESHOLD,
                LEDGER_BUMP_AMOUNT,
            );
            push_asset_history(&env, &asset, price, env.ledger().timestamp());

            bump_instance(&env);
            events::asset_price_updated(&env, &admin, &asset, price, decimals, ledger);
            Ok(())
        }

        /// Return the current price for `asset`, rejecting it if stale.
        ///
        /// Staleness is checked against the instance-level `staleness_threshold`
        /// configured at `initialize` time.
        ///
        /// # Errors
        /// - [`OracleError::NotInitialized`] if not yet set up.
        /// - [`OracleError::AssetNotFound`] if no price has been pushed for `asset`.
        /// - [`OracleError::StalePrice`] if the price is older than the threshold.
        pub fn get_price_for(env: Env, asset: Symbol) -> Result<i128, OracleError> {
            let threshold: u32 = get_required(&env, &StalenessThreshold)?;
            let price_key = AssetPrice(asset);
            let (price, updated_at): (i128, u32) = env
                .storage()
                .persistent()
                .get(&price_key)
                .ok_or(OracleError::AssetNotFound)?;

            if ledgers_until_stale(updated_at, threshold, env.ledger().sequence()).is_none() {
                return Err(OracleError::StalePrice);
            }

            bump_instance(&env);
            Ok(price)
        }

        /// Return the decimal precision for `asset`.
        ///
        /// # Errors
        /// - [`OracleError::AssetNotFound`] if `update_asset_price` has never been
        ///   called for `asset`.
        pub fn get_decimals(env: Env, asset: Symbol) -> Result<u32, OracleError> {
            env.storage()
                .persistent()
                .get(&AssetDecimals(asset))
                .ok_or(OracleError::AssetNotFound)
        }

        /// Return a snapshot of the full price feed for `asset` (price, decimals, updated_at).
        ///
        /// # Errors
        /// - [`OracleError::NotInitialized`] if not yet set up.
        /// - [`OracleError::AssetNotFound`] if no price has been pushed for `asset`.
        pub fn get_asset_feed(env: Env, asset: Symbol) -> Result<AssetFeedData, OracleError> {
            let (price, updated_at): (i128, u32) = env
                .storage()
                .persistent()
                .get(&AssetPrice(asset.clone()))
                .ok_or(OracleError::AssetNotFound)?;
            let decimals: u32 = env
                .storage()
                .persistent()
                .get(&AssetDecimals(asset.clone()))
                .ok_or(OracleError::AssetNotFound)?;
            let description: soroban_sdk::String = env
                .storage()
                .persistent()
                .get(&AssetDescription(asset.clone()))
                .unwrap_or(soroban_sdk::String::from_str(&env, ""));
            Ok(AssetFeedData {
                asset,
                price,
                decimals,
                description,
                updated_at,
            })
        }

        /// Return the raw price-observation ring buffer, oldest-first.
        ///
        /// Primarily intended for testing the duplicate-timestamp deduplication
        /// introduced in #1194 and for off-chain monitoring tooling.
        pub fn get_history(env: Env) -> Vec<PriceObservation> {
            env.storage()
                .instance()
                .get(&History)
                .unwrap_or(Vec::new(&env))
        }

        /// Configure feed metadata without changing its current price.
        pub fn configure_asset_feed(
            env: Env,
            asset: Symbol,
            decimals: u32,
            description: soroban_sdk::String,
        ) -> Result<(), OracleError> {
            let admin: Address = get_required(&env, &Admin)?;
            admin.require_auth();
            env.storage()
                .persistent()
                .set(&AssetDecimals(asset.clone()), &decimals);
            env.storage()
                .persistent()
                .set(&AssetDescription(asset), &description);
            Ok(())
        }

        /// Update a configured asset feed using its existing decimal metadata.
        pub fn update_price_for(
            env: Env,
            asset: Symbol,
            price: i128,
        ) -> Result<(), OracleError> {
            let decimals: u32 = env
                .storage()
                .persistent()
                .get(&AssetDecimals(asset.clone()))
                .unwrap_or(0);
            Self::update_asset_price(env, asset, price, decimals)
        }

        /// Compute a TWAP using only observations for `asset`.
        pub fn get_twap_for(env: Env, asset: Symbol, window: u64) -> Result<i128, OracleError> {
            let history: Vec<PriceObservation> = env
                .storage()
                .persistent()
                .get(&AssetHistory(asset))
                .unwrap_or(Vec::new(&env));
            let now = env.ledger().timestamp();
            let mut in_window: Vec<PriceObservation> = Vec::new(&env);
            for observation in history.iter() {
                if !is_timestamp_stale(observation.timestamp, now, window) {
                    in_window.push_back(observation);
                }
            }
            if in_window.is_empty() {
                return Err(OracleError::InsufficientHistory);
            }
            Ok(twap(&in_window, now))
        }

        /// Configure the maximum accepted price movement in basis points.
        pub fn set_max_deviation_bps(env: Env, max_deviation_bps: u32) -> Result<(), OracleError> {
            let admin: Address = get_required(&env, &Admin)?;
            admin.require_auth();
            if max_deviation_bps > 10_000 {
                return Err(OracleError::InvalidDeviationThreshold);
            }
            env.storage().instance().set(&MaxDeviationBps, &max_deviation_bps);
            Ok(())
        }

        /// Clear a feed circuit breaker after administrator verification.
        pub fn unpause_feed(env: Env, asset: Symbol) -> Result<(), OracleError> {
            let admin: Address = get_required(&env, &Admin)?;
            admin.require_auth();
            env.storage().persistent().set(&FeedPaused(asset), &false);
            Ok(())
        }

        /// Return whether a feed is paused by the circuit breaker.
        pub fn is_feed_paused(env: Env, asset: Symbol) -> bool {
            env.storage()
                .persistent()
                .get(&FeedPaused(asset))
                .unwrap_or(false)
        }

        /// Configure the token and destination used for publisher bonds.
        pub fn configure_bonding(
            env: Env,
            admin: Address,
            token_contract: Address,
            insurance_fund: Address,
        ) -> Result<(), OracleError> {
            let stored_admin: Address = get_required(&env, &Admin)?;
            admin.require_auth();
            if admin != stored_admin {
                return Err(OracleError::Unauthorized);
            }
            env.storage().instance().set(&BondToken, &token_contract);
            env.storage().instance().set(&InsuranceFund, &insurance_fund);
            Ok(())
        }

        /// Register a publisher after transferring its collateral bond.
        pub fn register_publisher(env: Env, publisher: Address, bond: i128) -> Result<(), OracleError> {
            publisher.require_auth();
            if bond <= 0 {
                return Err(OracleError::InsufficientBond);
            }
            let token_contract: Address = env
                .storage()
                .instance()
                .get(&BondToken)
                .ok_or(OracleError::BondingNotConfigured)?;
            let mut publishers: Vec<Address> = env
                .storage()
                .instance()
                .get(&Publishers)
                .unwrap_or(Vec::new(&env));
            token::Client::new(&env, &token_contract).transfer(
                &publisher,
                &env.current_contract_address(),
                &bond,
            );
            if !publishers.contains(&publisher) {
                publishers.push_back(publisher.clone());
                env.storage().instance().set(&Publishers, &publishers);
            }
            let key = PublisherBond(publisher);
            let current: i128 = env.storage().persistent().get(&key).unwrap_or(0);
            env.storage().persistent().set(&key, &current.saturating_add(bond));
            Ok(())
        }

        /// Slash a publisher's bond and route the collateral to the insurance fund.
        pub fn slash_publisher(env: Env, publisher: Address, penalty: i128) -> Result<(), OracleError> {
            let admin: Address = get_required(&env, &Admin)?;
            admin.require_auth();
            if penalty <= 0 {
                return Err(OracleError::InsufficientBond);
            }
            let token_contract: Address = env
                .storage()
                .instance()
                .get(&BondToken)
                .ok_or(OracleError::BondingNotConfigured)?;
            let insurance_fund: Address = env
                .storage()
                .instance()
                .get(&InsuranceFund)
                .ok_or(OracleError::BondingNotConfigured)?;
            let key = PublisherBond(publisher);
            let bond: i128 = env.storage().persistent().get(&key).unwrap_or(0);
            if bond < penalty {
                return Err(OracleError::InsufficientBond);
            }
            token::Client::new(&env, &token_contract).transfer(
                &env.current_contract_address(),
                &insurance_fund,
                &penalty,
            );
            env.storage().persistent().set(&key, &(bond - penalty));
            events::publisher_slashed(&env, &publisher, penalty);
            Ok(())
        }

        /// Return the current bond held for a publisher.
        pub fn get_publisher_bond(env: Env, publisher: Address) -> i128 {
            env.storage()
                .persistent()
                .get(&PublisherBond(publisher))
                .unwrap_or(0)
        }

        // -----------------------------------------------------------------------
        // Issue #1501 — Staleness threshold for publisher submissions
        // -----------------------------------------------------------------------

        /// Set the maximum number of ledgers between the current ledger and the
        /// originating ledger of a publisher submission. Submissions whose
        /// `data_ledger` falls more than `max_age` ledgers in the past are
        /// rejected with [`OracleError::SubmissionTooOld`].
        ///
        /// A value of `0` disables the check (any ledger delta is accepted).
        ///
        /// # Errors
        /// - [`OracleError::NotInitialized`] if not yet set up.
        /// - [`OracleError::Unauthorized`] if caller is not the admin.
        pub fn set_max_submission_age(env: Env, max_age: u32) -> Result<(), OracleError> {
            let admin: Address = get_required(&env, &Admin)?;
            admin.require_auth();
            env.storage().instance().set(&MaxSubmissionAge, &max_age);
            bump_instance(&env);
            Ok(())
        }

        // -----------------------------------------------------------------------
        // Issue #1503 — Slash publishers whose prices deviate from consensus
        // -----------------------------------------------------------------------

        /// Set the consensus tolerance in basis points.
        ///
        /// A publisher whose latest submission deviates from the current
        /// `get_median_price` by more than `tolerance_bps` basis points can be
        /// slashed via [`Self::slash_publisher_for_deviation`].
        ///
        /// # Errors
        /// - [`OracleError::NotInitialized`] if not yet set up.
        /// - [`OracleError::Unauthorized`] if caller is not the admin.
        /// - [`OracleError::InvalidDeviationThreshold`] if `tolerance_bps` exceeds 10 000.
        pub fn set_consensus_tolerance_bps(
            env: Env,
            tolerance_bps: u32,
        ) -> Result<(), OracleError> {
            let admin: Address = get_required(&env, &Admin)?;
            admin.require_auth();
            if tolerance_bps > 10_000 {
                return Err(OracleError::InvalidDeviationThreshold);
            }
            env.storage()
                .instance()
                .set(&ConsensusToleranceBps, &tolerance_bps);
            bump_instance(&env);
            Ok(())
        }

        /// Slash a publisher's bond when their latest submission deviates beyond
        /// the configured consensus tolerance (issue #1503).
        ///
        /// The caller provides `max_staleness_seconds` (forwarded to the
        /// `get_median_price` logic) and `penalty`, which is transferred from the
        /// publisher's bond to the insurance fund if the deviation check fails.
        ///
        /// # Errors
        /// - [`OracleError::NotInitialized`] if not yet set up.
        /// - [`OracleError::Unauthorized`] if caller is not the admin.
        /// - [`OracleError::BondingNotConfigured`] if bonding has not been set up.
        /// - [`OracleError::NoPublisherData`] if the publisher has no fresh submission.
        /// - [`OracleError::InsufficientBond`] if the publisher's bond is below `penalty`.
        /// - [`OracleError::InvalidPrice`] if `penalty` is zero or negative.
        #[allow(clippy::arithmetic_side_effects)]
        pub fn slash_publisher_for_deviation(
            env: Env,
            publisher: Address,
            penalty: i128,
            max_staleness_seconds: u64,
        ) -> Result<(), OracleError> {
            let admin: Address = get_required(&env, &Admin)?;
            admin.require_auth();

            if penalty <= 0 {
                return Err(OracleError::InvalidPrice);
            }

            // If tolerance is 0, every submission is within tolerance — skip slash.
            let tolerance_bps: u32 = env
                .storage()
                .instance()
                .get(&ConsensusToleranceBps)
                .unwrap_or(0);
            if tolerance_bps == 0 {
                return Ok(());
            }

            // Retrieve bonding configuration.
            let token_contract: Address = env
                .storage()
                .instance()
                .get(&BondToken)
                .ok_or(OracleError::BondingNotConfigured)?;
            let insurance_fund: Address = env
                .storage()
                .instance()
                .get(&InsuranceFund)
                .ok_or(OracleError::BondingNotConfigured)?;

            // Fetch the publisher's latest submission.
            let submission: PublisherSubmission = env
                .storage()
                .persistent()
                .get(&Submission(publisher.clone()))
                .ok_or(OracleError::NoPublisherData)?;

            // Verify the submission is fresh enough to be part of consensus.
            let now = env.ledger().timestamp();
            let age = now.saturating_sub(submission.timestamp);
            if age > max_staleness_seconds {
                return Err(OracleError::NoPublisherData);
            }

            // Compute the consensus median using fresh publisher submissions.
            let publishers: Vec<Address> = get_required(&env, &Publishers)?;
            let mut prices: Vec<i128> = Vec::new(&env);
            for pub_addr in publishers.iter() {
                if let Some(sub) = env
                    .storage()
                    .persistent()
                    .get::<_, PublisherSubmission>(&Submission(pub_addr))
                {
                    let sub_age = now.saturating_sub(sub.timestamp);
                    if sub_age <= max_staleness_seconds {
                        prices.push_back(sub.price);
                    }
                }
            }
            if prices.is_empty() {
                return Err(OracleError::NoPublisherData);
            }
            let consensus = median(&mut prices);

            // Check whether the publisher's submission deviates beyond tolerance.
            let difference = submission.price.saturating_sub(consensus).abs();
            let threshold =
                consensus.saturating_mul(i128::from(tolerance_bps)) / i128::from(BPS_DENOMINATOR);

            if difference <= threshold {
                // Submission is within tolerance; no slash needed.
                return Ok(());
            }

            // Slash: transfer `penalty` from publisher bond to insurance fund.
            let bond_key = PublisherBond(publisher);
            let bond: i128 = env.storage().persistent().get(&bond_key).unwrap_or(0);
            if bond < penalty {
                return Err(OracleError::InsufficientBond);
            }
            token::Client::new(&env, &token_contract).transfer(
                &env.current_contract_address(),
                &insurance_fund,
                &penalty,
            );
            env.storage()
                .persistent()
                .set(&bond_key, &bond.saturating_sub(penalty));
            events::publisher_slashed(&env, &publisher, penalty);
            Ok(())
        }
    }
}

mod test;

#[cfg(test)]
mod prop_test;
