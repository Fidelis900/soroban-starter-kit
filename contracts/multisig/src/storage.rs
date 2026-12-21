// `#[contracttype]` generates undocumented public associated items.
#![allow(missing_docs)]

use soroban_sdk::{Address, Map, Symbol, Val, Vec, contracttype};

#[contracttype]
#[derive(Clone)]
pub enum DataKey {
    Signers,
    /// Per-signer vote weights. Key: signer address, value: weight (u32).
    /// When absent all signers have weight 1 (backward-compatible default).
    Weights,
    /// Accumulated weight threshold required to execute a proposal.
    /// For un-weighted wallets this equals the signer count threshold.
    Threshold,
    NextTransactionId,
    Transaction(u64),
    Paused,
    Version,
    /// Maximum number of ledgers a proposal remains valid after creation.
    MaxProposalValidityLedgers,
    /// Token spending limits map keyed by token address.
    SpendingLimits(Address),
    /// All configured token spending limits.
    SpendingLimitsList,
    /// A pending threshold-change proposal keyed by its id.
    ThresholdChangeProposal(u64),
    /// Next id to assign to a threshold-change proposal.
    NextThresholdChangeId,
    /// Monotonic nonce bumped whenever the signer configuration changes
    /// (e.g. via `replace_signer`). Used to invalidate stale signatures.
    ConfigNonce,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Transaction {
    pub id: u64,
    pub proposer: Address,
    pub target: Address,
    pub function: Symbol,
    pub args: Vec<Val>,
    /// Addresses that have signed this proposal.
    pub signatures: Vec<Address>,
    /// Accumulated weight of all signatures collected so far.
    pub accumulated_weight: u32,
    pub executed: bool,
    /// Ledger sequence after which this proposal is considered expired.
    pub expiry_ledger: u32,
    /// Ledger sequence when the proposal was created.
    pub created_ledger: u32,
    /// Nonce for off-chain signature domain separation.
    pub nonce: u64,
}

/// Per-signer weight entry stored in the `Weights` map.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SignerWeight {
    pub signer: Address,
    pub weight: u32,
}

/// Spending limit configuration for a specific token.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TokenSpendingLimit {
    pub token: Address,
    pub daily_limit: i128,
    pub spent_amount: i128,
    pub last_refill_ledger: u32,
}

/// A proposal to change the signer threshold.  It must collect approvals from
/// the current threshold signers before the new threshold is applied.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ThresholdChangeProposal {
    pub id: u64,
    pub proposer: Address,
    pub new_threshold: u32,
    /// Addresses that have approved this proposal.
    pub approvals: Vec<Address>,
    pub executed: bool,
    /// Ledger sequence when the proposal was created.
    pub created_ledger: u32,
}

/// Retrieve the weight assigned to `signer`.  Returns 1 if no weights map is
/// stored (i.e. the wallet was initialized without per-signer weights).
pub fn get_weight(weights: &Map<Address, u32>, signer: &Address) -> u32 {
    weights.get(signer.clone()).unwrap_or(1)
}

/// Compute the total voting weight of all `signers`, using the per-signer
/// weights map when present and defaulting to 1 for signers without an entry.
/// Saturates at `u32::MAX` so an oversized configuration can never wrap.
pub fn total_signer_weight(signers: &Vec<Address>, weights: &Map<Address, u32>) -> u32 {
    let mut total: u32 = 0;
    for signer in signers.iter() {
        total = total.saturating_add(get_weight(weights, &signer));
    }
    total
}

/// Returns `true` when `threshold` is a valid threshold for the given signer
/// configuration, i.e. it is at least 1 and does not exceed the total weight
/// of all signers.
pub fn is_valid_threshold(
    signers: &Vec<Address>,
    weights: &Map<Address, u32>,
    threshold: u32,
) -> bool {
    threshold > 0 && threshold <= total_signer_weight(signers, weights)
}
