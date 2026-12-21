// `#[contracttype]` generates undocumented public associated items.
#![allow(missing_docs)]

use soroban_sdk::{Address, BytesN, contracttype};

#[contracttype]
#[derive(Clone)]
pub enum DataKey {
    Admin,
    Token,
    TicketPrice,
    /// Legacy key — no longer written; kept so existing deployed state can be
    /// read during any future migration if needed.
    Participants,
    State,
    Commit,
    Winner,
    Winners,
    RevealDeadline,
    WinnerCount,
    PrizeSplits,
    MaxTicketsPerAddress,
    /// Per-address ticket counter (persistent storage).
    TicketCount(Address),
    /// Fee in basis points (0–9999) deducted from the prize pool before winner payouts.
    FeeBps,
    /// Recipient address for the fee amount.
    FeeRecipient,
    /// Total number of tickets sold across all buys (instance storage).
    TotalTickets,
    /// Participant address stored at ticket index `n` (persistent storage).
    Participant(u32),
    /// Minimum number of distinct participant addresses required before draw.
    MinParticipants,
    /// Community treasury address that receives 10% of each prize pool.
    TreasuryAddress,
    /// Carried-over prize pool balance from a no-winner rollover (instance storage, i128).
    RolloverBalance,
}

#[contracttype]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LotteryState {
    Open = 0,
    Committed = 1,
    Drawn = 2,
}

#[contracttype]
#[derive(Clone, Debug)]
pub struct LotteryInfo {
    pub admin: Address,
    pub token: Address,
    pub ticket_price: i128,
    pub state: LotteryState,
    /// Total number of tickets sold.
    pub total_tickets: u32,
}

/// Commit stored on-chain: hash(secret || salt) where both are 32-byte values.
#[contracttype]
#[derive(Clone)]
pub struct Commit {
    pub hash: BytesN<32>,
}

/// Core lottery configuration returned by `get_config`.
#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LotteryConfig {
    /// Price of a single ticket, in the lottery token's smallest unit.
    pub ticket_price: i128,
    /// Fee in basis points (0–9999) deducted from the prize pool before payouts.
    pub fee_bps: u32,
    /// Number of ledgers between the reveal deadline and the draw.
    pub draw_delay: u32,
}
