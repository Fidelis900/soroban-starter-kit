// `#[contracttype]` generates undocumented public associated items.
#![allow(missing_docs)]

use soroban_sdk::{Address, Env, Symbol, contracttype};

/// Payload of the `bid_cancelled` event (issue #1477), emitted when a bidder
/// cancels an escrowed offer and the escrow is refunded.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BidCancelled {
    /// The listing the bid was made on.
    pub listing_id: u64,
    /// The bidder whose escrow was refunded.
    pub bidder: Address,
    /// The escrowed amount returned to the bidder.
    pub refunded_amount: i128,
}

/// Emitted when an escrowed bid is cancelled and refunded in full.
/// Topics: (Symbol, Address) — `bid_cancelled`, bidder
/// Data: [`BidCancelled`]
pub fn bid_cancelled(env: &Env, listing_id: u64, bidder: &Address, refunded_amount: i128) {
    env.events().publish(
        (Symbol::new(env, "bid_cancelled"), bidder.clone()),
        BidCancelled {
            listing_id,
            bidder: bidder.clone(),
            refunded_amount,
        },
    );
}

/// Payload of the `OfferCancelled` event (issue #1627), emitted when an offer
/// or collection offer is cancelled by its maker.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OfferCancelled {
    /// The cancelled offer's id.
    pub offer_id: u64,
    /// The maker who cancelled the offer.
    pub maker: Address,
    /// The collection (NFT contract) the offer targeted.
    pub collection: Address,
}

/// Emitted when an offer or collection offer is cancelled.
/// Topics: (Symbol, Address) — `OfferCancelled`, maker
/// Data: [`OfferCancelled`]
pub fn offer_cancelled(env: &Env, offer_id: u64, maker: &Address, collection: &Address) {
    env.events().publish(
        (Symbol::new(env, "OfferCancelled"), maker.clone()),
        OfferCancelled {
            offer_id,
            maker: maker.clone(),
            collection: collection.clone(),
        },
    );
}

use crate::storage::SaleSplit;

pub fn listed(env: &Env, listing_id: u64, seller: &Address, price: i128) {
    env.events().publish(
        (Symbol::new(env, "listed"), listing_id),
        (seller.clone(), price),
    );
}

pub fn sold(env: &Env, listing_id: u64, buyer: &Address, price: i128) {
    env.events()
        .publish((Symbol::new(env, "sold"), listing_id), (buyer.clone(), price));
}

pub fn cancelled(env: &Env, listing_id: u64, seller: &Address) {
    env.events()
        .publish((Symbol::new(env, "cancelled"), listing_id), seller.clone());
}

pub fn swept(env: &Env, listing_id: u64, seller: &Address) {
    env.events()
        .publish((Symbol::new(env, "swept"), listing_id), seller.clone());
}

pub fn offer_made(env: &Env, listing_id: u64, buyer: &Address, amount: i128) {
    env.events().publish(
        (Symbol::new(env, "offered"), listing_id),
        (buyer.clone(), amount),
    );
}

pub fn offer_accepted(env: &Env, listing_id: u64, buyer: &Address, amount: i128) {
    env.events().publish(
        (Symbol::new(env, "offer_accepted"), listing_id),
        (buyer.clone(), amount),
    );
}

pub fn platform_fee_set(env: &Env, fee_bps: u32, recipient: &Address) {
    env.events().publish(
        (Symbol::new(env, "platform_fee_set"),),
        (fee_bps, recipient.clone()),
    );
}

pub fn sale_split(env: &Env, listing_id: u64, split: &SaleSplit) {
    env.events().publish(
        (Symbol::new(env, "sale_split"), listing_id),
        (split.seller_amount, split.creator_royalty, split.platform_fee),
    );
}

pub fn offer_refunded(env: &Env, listing_id: u64, buyer: &Address, amount: i128) {
    env.events().publish(
        (Symbol::new(env, "offer_refunded"), listing_id),
        (buyer.clone(), amount),
    );
}

pub fn offer_expired(env: &Env, listing_id: u64, buyer: &Address, amount: i128) {
    env.events().publish(
        (Symbol::new(env, "offer_expired"), listing_id),
        (buyer.clone(), amount),
    );
}

pub fn offers_batch_made(env: &Env, buyer: &Address, count: u32, total: i128) {
    env.events().publish(
        (Symbol::new(env, "offers_batch"),),
        (buyer.clone(), count, total),
    );
}

pub fn staking_contract_set(env: &Env, staking_contract: &Address) {
    env.events().publish(
        (Symbol::new(env, "staking_set"),),
        staking_contract.clone(),
    );
}

pub fn min_counter_offer_bps_set(env: &Env, bps: u32) {
    env.events()
        .publish((Symbol::new(env, "min_counter_bps"),), bps);
}

pub fn fee_discount_applied(env: &Env, account: &Address, discount_bps: u32, fee: i128) {
    env.events().publish(
        (Symbol::new(env, "fee_discount"),),
        (account.clone(), discount_bps, fee),
    );
}

pub fn listing_invalidated(env: &Env, listing_id: u64, seller: &Address) {
    env.events().publish(
        (Symbol::new(env, "listing_invalidated"), listing_id),
        seller.clone(),
    );
}

pub fn payment_token_allowed(env: &Env, token: &Address, allowed: bool) {
    env.events()
        .publish((Symbol::new(env, "payment_token_allowed"), token.clone()), allowed);
}

pub fn whitelist_enabled(env: &Env, enabled: bool) {
    env.events()
        .publish((Symbol::new(env, "whitelist_enabled"),), enabled);
}

pub fn collection_offer_made(
    env: &Env,
    offer_id: u64,
    buyer: &Address,
    nft_contract: &Address,
    amount: i128,
) {
    env.events().publish(
        (Symbol::new(env, "coll_offered"), offer_id),
        (buyer.clone(), nft_contract.clone(), amount),
    );
}

pub fn collection_offer_accepted(
    env: &Env,
    offer_id: u64,
    seller: &Address,
    token_id: u32,
    amount: i128,
) {
    env.events().publish(
        (Symbol::new(env, "coll_offer_accepted"), offer_id),
        (seller.clone(), token_id, amount),
    );
}

pub fn collection_offer_cancelled(env: &Env, offer_id: u64, buyer: &Address, collection: &Address) {
    env.events()
        .publish((Symbol::new(env, "coll_offer_cancelled"), offer_id), buyer.clone());
    offer_cancelled(env, offer_id, buyer, collection);
}

pub fn royalty_splits_set(env: &Env, admin: &Address, total_bps: u32) {
    env.events()
        .publish((Symbol::new(env, "royalty_splits"),), (admin.clone(), total_bps));
}

pub fn dutch_listed(
    env: &Env,
    listing_id: u64,
    seller: &Address,
    start_price: i128,
    end_price: i128,
    start_ledger: u32,
    end_ledger: u32,
) {
    env.events().publish(
        (Symbol::new(env, "dutch_listed"), listing_id),
        (
            seller.clone(),
            start_price,
            end_price,
            start_ledger,
            end_ledger,
        ),
    );
}

pub fn dutch_sold(env: &Env, listing_id: u64, buyer: &Address, price_paid: i128) {
    env.events().publish(
        (Symbol::new(env, "dutch_sold"), listing_id),
        (buyer.clone(), price_paid),
    );
}

pub fn bundle_listed(
    env: &Env,
    bundle_id: u64,
    seller: &Address,
    total_price: i128,
    count: u32,
) {
    env.events().publish(
        (Symbol::new(env, "bundle_listed"), bundle_id),
        (seller.clone(), total_price, count),
    );
}

pub fn bundle_sold(env: &Env, bundle_id: u64, buyer: &Address, total_price: i128) {
    env.events().publish(
        (Symbol::new(env, "bundle_sold"), bundle_id),
        (buyer.clone(), total_price),
    );
}

pub fn bundle_cancelled(env: &Env, bundle_id: u64, seller: &Address) {
    env.events().publish(
        (Symbol::new(env, "bundle_cancelled"), bundle_id),
        seller.clone(),
    );
}
