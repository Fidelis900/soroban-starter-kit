// `#[contracttype]` generates undocumented public associated items.
#![allow(missing_docs)]

use soroban_sdk::{Address, Env, Symbol, Vec, contracttype};

/// Payload of the `AuctionCancelledWithCompensation` event (topic symbol
/// `cancelled_with_compensation`), emitted when the seller cancels inside the
/// grace window after at least one bid has been placed (issue #1072).
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AuctionCancelledWithCompensation {
    /// The cancelled auction. Each auction is its own contract instance, so
    /// the contract address is the auction id.
    pub auction_id: Address,
    /// The seller who cancelled the auction.
    pub seller: Address,
    /// The highest bidder at the time of cancellation.
    pub top_bidder: Address,
    /// The top bidder's escrowed bid, returned in full.
    pub refund_amount: i128,
    /// Compensation fee credited to `top_bidder` on top of their bid refund.
    pub compensation_amount: i128,
    /// `refund_amount + compensation_amount`, credited to the top bidder's
    /// pending balance and claimable via `withdraw`.
    pub total_payout: i128,
}

pub fn started(env: &Env, seller: &Address, start_price: i128, deadline: u32) {
    env.events().publish(
        (Symbol::new(env, "started"), seller.clone()),
        (start_price, deadline),
    );
}

pub fn bid_placed(env: &Env, bidder: &Address, amount: i128) {
    env.events()
        .publish((Symbol::new(env, "bid_placed"), bidder.clone()), amount);
}

pub fn outbid(
    env: &Env,
    outbid_bidder: &Address,
    outbid_amount: i128,
    new_highest_bid: i128,
) {
    env.events().publish(
        (Symbol::new(env, "outbid"), outbid_bidder.clone()),
        (outbid_amount, new_highest_bid),
    );
}

pub fn refund_queued(env: &Env, bidder: &Address, amount: i128) {
    env.events()
        .publish((Symbol::new(env, "refund_queued"), bidder.clone()), amount);
}

/// Emitted when an outbid (or below-reserve) bidder is refunded immediately.
pub fn refund_sent(env: &Env, bidder: &Address, amount: i128) {
    env.events()
        .publish((Symbol::new(env, "refund_sent"), bidder.clone()), amount);
}

/// Emitted when an immediate refund transfer fails and the amount is credited
/// to the bidder's pending balance instead.
pub fn refund_failed(env: &Env, bidder: &Address, amount: i128) {
    env.events()
        .publish((Symbol::new(env, "refund_failed"), bidder.clone()), amount);
}

pub fn ended(env: &Env, winner: &Address, amount: i128) {
    env.events()
        .publish((Symbol::new(env, "ended"), winner.clone()), amount);
}

pub fn ended_no_bids(env: &Env) {
    env.events()
        .publish((Symbol::new(env, "ended_no_bids"),), ());
}

pub fn ended_reserve_not_met(
    env: &Env,
    highest_bidder: &Address,
    highest_bid: i128,
    reserve_price: i128,
) {
    env.events().publish(
        (
            Symbol::new(env, "ended_reserve_not_met"),
            highest_bidder.clone(),
        ),
        (highest_bid, reserve_price),
    );
}

pub fn withdrawn(env: &Env, bidder: &Address, amount: i128) {
    env.events()
        .publish((Symbol::new(env, "withdrawn"), bidder.clone()), amount);
}

/// Emitted when a late bid pushes the deadline back (anti-sniping). Each
/// auction is its own contract instance, so the contract address is the
/// auction ID.
pub fn auction_extended(env: &Env, auction_id: &Address, new_deadline: u32) {
    env.events().publish(
        (Symbol::new(env, "AuctionExtended"), auction_id.clone()),
        new_deadline,
    );
}

pub fn max_deadline_reached(env: &Env, max_deadline: u32) {
    env.events()
        .publish((Symbol::new(env, "max_deadline_reached"),), max_deadline);
}

pub fn cancelled(env: &Env, seller: &Address) {
    env.events()
        .publish((Symbol::new(env, "cancelled"), seller.clone()), ());
}

/// Emitted when a seller cancels several unbid auctions in a single call.
pub fn cancelled_batch(env: &Env, seller: &Address, auction_ids: &Vec<u32>) {
    env.events().publish(
        (Symbol::new(env, "cancelled_batch"), seller.clone()),
        auction_ids.clone(),
    );
}

/// Emits [`AuctionCancelledWithCompensation`] under the topics
/// `("cancelled_with_compensation", seller)`.
///
/// `refund_amount + compensation_amount` is computed with checked arithmetic
/// by the caller before any state changes, so the saturating add here can
/// never actually saturate.
pub fn cancelled_with_compensation(
    env: &Env,
    auction_id: &Address,
    seller: &Address,
    top_bidder: &Address,
    refund_amount: i128,
    compensation_amount: i128,
) {
    env.events().publish(
        (
            Symbol::new(env, "cancelled_with_compensation"),
            seller.clone(),
        ),
        AuctionCancelledWithCompensation {
            auction_id: auction_id.clone(),
            seller: seller.clone(),
            top_bidder: top_bidder.clone(),
            refund_amount,
            compensation_amount,
            total_payout: refund_amount.saturating_add(compensation_amount),
        },
    );
}
pub fn credit_applied(env: &Env, bidder: &Address, credit_used: i128, transferred: i128) {
    env.events().publish(
        (Symbol::new(env, "credit_applied"), bidder.clone()),
        (credit_used, transferred),
    );
}

pub fn dutch_started(
    env: &Env,
    seller: &Address,
    start_price: i128,
    floor_price: i128,
    start_ledger: u32,
    duration_ledgers: u32,
) {
    env.events().publish(
        (Symbol::new(env, "dutch_started"), seller.clone()),
        (start_price, floor_price, start_ledger, duration_ledgers),
    );
}

pub fn dutch_bought(env: &Env, buyer: &Address, price: i128) {
    env.events()
        .publish((Symbol::new(env, "dutch_bought"), buyer.clone()), price);
}

pub fn nft_escrowed(env: &Env, nft_contract: &Address, token_id: u32) {
    env.events().publish(
        (Symbol::new(env, "nft_escrowed"), nft_contract.clone()),
        token_id,
    );
}

pub fn nft_released(env: &Env, to: &Address, token_id: u32) {
    env.events()
        .publish((Symbol::new(env, "nft_released"), to.clone()), token_id);
}

pub fn seller_proceeds_queued(env: &Env, seller: &Address, amount: i128) {
    env.events().publish(
        (Symbol::new(env, "seller_proceeds_queued"), seller.clone()),
        amount,
    );
}

pub fn seller_proceeds_withdrawn(env: &Env, seller: &Address, amount: i128) {
    env.events().publish(
        (Symbol::new(env, "seller_proceeds_withdrawn"), seller.clone()),
        amount,
    );
}

pub fn royalty_paid(env: &Env, recipient: &Address, token_id: u32, amount: i128) {
    env.events().publish(
        (Symbol::new(env, "royalty_paid"), recipient.clone(), token_id),
        amount,
    );
}

/// Emitted when a bidder successfully withdraws their pending refund.
pub fn bid_withdrawn(env: &Env, bidder: &Address, amount: i128) {
    env.events()
        .publish((Symbol::new(env, "bid_withdrawn"), bidder.clone()), amount);
}
