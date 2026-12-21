// `#[contracttype]` generates undocumented public associated items; allow
// missing_docs for this module. The types and fields are still documented.
#![allow(missing_docs)]

use soroban_sdk::{Address, Symbol, contracttype};

/// Instance-storage keys for the oracle contract.
#[contracttype]
#[derive(Clone)]
pub enum DataKey {
    /// The admin address authorized to push price updates.
    Admin,
    /// The most recently published price (single-asset legacy feed).
    Price,
    /// The ledger sequence at which the price was last updated.
    UpdatedAt,
    /// The maximum age, in ledgers, before a price is considered stale.
    StalenessThreshold,
    /// The unix timestamp at which the price was last updated.
    UpdatedAtTimestamp,
    /// The admin-configured set of authorized publishers (persistent).
    Publishers,
    /// The latest submission from a given publisher (persistent).
    Submission(Address),
    /// Ring buffer of the last `N` price observations, oldest first (instance).
    History,
    /// The ledger sequence of a publisher's last `submit_price` call (persistent).
    LastSubmissionLedger(Address),
    /// Per-asset price stored in persistent storage, keyed by asset symbol.
    AssetPrice(Symbol),
    /// Per-asset decimal precision stored in persistent storage, keyed by asset symbol.
    AssetDecimals(Symbol),
    /// Human-readable description for an asset feed.
    AssetDescription(Symbol),
    /// Per-asset TWAP observation history.
    AssetHistory(Symbol),
    /// Maximum accepted single-update deviation in basis points.
    MaxDeviationBps,
    /// Whether a feed is paused pending administrator verification.
    FeedPaused(Symbol),
    /// Token used for publisher bonds.
    BondToken,
    /// Destination for slashed publisher bonds.
    InsuranceFund,
    /// Bond balance held for a publisher.
    PublisherBond(Address),
    /// Minimum number of fresh publisher submissions required for
    /// `get_median_price` to return a result (issue #1195).
    MinQuorum,
    /// Maximum number of ledgers between the current ledger and the ledger at
    /// which a publisher's price data was originated; submissions older than
    /// this delta are rejected (issue #1501).
    MaxSubmissionAge,
    /// Tolerance in basis points around the consensus median within which a
    /// publisher's submission must fall to avoid slashing (issue #1503).
    ConsensusToleranceBps,
}

/// Snapshot of the oracle state returned by read entry points.
#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PriceData {
    /// The published price.
    pub price: i128,
    /// The ledger sequence at which `price` was set.
    pub updated_at: u32,
    /// The admin address that published the price.
    pub admin: Address,
    /// The configured staleness threshold, in ledgers.
    pub staleness_threshold: u32,
}

/// A single publisher's latest price submission.
#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublisherSubmission {
    /// The submitted price.
    pub price: i128,
    /// The unix timestamp at which the price was submitted.
    pub timestamp: u64,
}

/// A single historical price observation, used to compute a TWAP.
#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PriceObservation {
    /// The recorded price.
    pub price: i128,
    /// The unix timestamp at which the price was recorded.
    pub timestamp: u64,
}

/// Per-asset price feed data returned by `get_asset_feed`.
#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetFeedData {
    /// The asset symbol (e.g. `XLM`, `BTC`).
    pub asset: Symbol,
    /// The latest price for this asset.
    pub price: i128,
    /// Decimal precision of the price (e.g. 7 for XLM/USD at 7 decimals).
    pub decimals: u32,
    /// Human-readable description of the feed.
    pub description: soroban_sdk::String,
    /// Ledger sequence at which this price was recorded.
    pub updated_at: u32,
}

/// Aggregated feed configuration returned by `get_feed_config`.
///
/// Bundles the staleness, deviation, quorum, and consensus-tolerance settings
/// so consumers can read them in a single call.
#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeedConfig {
    /// The maximum age, in ledgers, before a price is considered stale.
    pub staleness_threshold: u32,
    /// Maximum accepted single-update deviation in basis points.
    pub max_deviation_bps: u32,
    /// Minimum number of fresh publisher submissions required for
    /// `get_median_price` to return a result.
    pub min_quorum: u32,
    /// Tolerance in basis points around the consensus median within which a
    /// publisher's submission must fall to avoid slashing.
    pub consensus_tolerance_bps: u32,
}
