#![no_std]
#![deny(missing_docs)]
//! NFT/asset marketplace contract template.
//!
//! Sellers list assets at a fixed price; buyers purchase them, transferring
//! payment to the seller and the asset to the buyer in one transaction.
//! Sellers may also set an optional expiry on a listing, and buyers may
//! propose a lower price via an escrowed offer that the seller can accept.
//!
//! # Dutch auctions
//! `list_dutch` creates a descending-price listing whose price decays linearly
//! from `starting_price` to `reserve_price` over `duration` seconds of ledger
//! time, then stays at `reserve_price`. `buy` charges the current price.
//!
//! # 3-way sale split
//! Every sale (`buy` or `accept_offer`) is split atomically between the creator
//! royalty (NFT-level `royalty_info`, falling back to the marketplace default),
//! an optional platform fee configured via `set_platform_fee`, and the seller,
//! who receives the exact remainder so no funds are stranded by rounding.
//! Sellers list assets at a fixed price in a payment token of their choice;
//! buyers purchase them, transferring payment to the seller and the asset to
//! the buyer in one transaction. Sellers may also set an optional expiry on a
//! listing, and buyers may propose a lower price via an escrowed offer that the
//! seller can accept. Listing, buying and delisting can be batched, and escrowed
//! offers on closed listings can be refunded permissionlessly.
//! Buyers may also escrow a collection-wide floor offer that any holder of a
//! token from that collection can accept, and the admin may split the
//! marketplace royalty across multiple recipients.
//!
//! # Listing expiration (issue #1479)
//! A listing may carry a ledger-sequence expiry (`expires_at`, set with
//! `list_with_expiry`) and/or a timestamp expiry (`expiration`, set with
//! `list_with_expiration`). A purchase through `buy` / `buy_listing` /
//! `buy_batch` requires `env.ledger().timestamp() <= listing.expiration` and
//! otherwise fails with [`ContractError::ListingExpired`].
//!
//! # Bid cancellation refunds (issue #1477)
//! Cancelling an escrowed offer (bid) returns the full escrowed amount to the
//! bidder before the offer record is removed, and emits a `bid_cancelled`
//! event carrying a [`BidCancelled`] payload (bidder and refunded amount).

use soroban_sdk::{Address, Env, Vec, contract, contractclient, contractimpl, contracttype, token};

mod errors;
mod events;
mod storage;

pub use errors::MarketplaceError;
pub use storage::{DataKey, DutchAuction, Listing, ListingEntry, ListingPage, SaleSplit};
pub use errors::{ContractError, MarketplaceError};
pub use events::BidCancelled;
pub use events::OfferCancelled;
pub use storage::{
    BundleListing, CollectionOffer, DataKey, DutchConfig, Listing, ListingEntry, ListingPage,
    ListingParams, ListingType, Offer,
};

/// Maximum number of listings a single [`MarketplaceContract::get_active_listings`] call
/// may return, regardless of the requested `limit`.
pub const MAX_LISTINGS_PAGE_SIZE: u32 = 50;

/// Basis-point denominator (10 000 bps = 100 %).
const BPS_DENOMINATOR: i128 = 10_000;

/// `amount * bps / 10_000`, rounded down, with checked arithmetic.
fn bps_of(amount: i128, bps: u32) -> Result<i128, MarketplaceError> {
    amount
        .checked_mul(i128::from(bps))
        .and_then(|v| v.checked_div(BPS_DENOMINATOR))
        .ok_or(MarketplaceError::ArithmeticOverflow)
}

/// Current price of a Dutch auction at ledger timestamp `now`.
///
/// - At or before `start_time` the price is `starting_price`.
/// - Between `start_time` and `start_time + duration` it decays linearly
///   (rounded down towards `reserve_price`).
/// - Once `duration` has elapsed it is clamped to `reserve_price`.
///
/// # Errors
///
/// Returns [`MarketplaceError::ArithmeticOverflow`] if an intermediate value overflows.
pub fn dutch_auction_price(auction: &DutchAuction, now: u64) -> Result<i128, MarketplaceError> {
    let elapsed = now.saturating_sub(auction.start_time);
    if elapsed == 0 {
        return Ok(auction.starting_price);
    }
    if elapsed >= auction.duration {
        return Ok(auction.reserve_price);
    }
    let span = auction
        .starting_price
        .checked_sub(auction.reserve_price)
        .ok_or(MarketplaceError::ArithmeticOverflow)?;
    // duration > elapsed > 0 here, so the division is well defined.
    let decay = span
        .checked_mul(i128::from(elapsed))
        .and_then(|v| v.checked_div(i128::from(auction.duration)))
        .ok_or(MarketplaceError::ArithmeticOverflow)?;
    auction
        .starting_price
        .checked_sub(decay)
        .ok_or(MarketplaceError::ArithmeticOverflow)
}
/// Maximum number of items accepted by a single batch entry point
/// (`buy_batch`, `list_batch`, `cancel_batch`, `sweep_offers`).
pub const MAX_BATCH_SIZE: u32 = 20;
/// Maximum number of recipients in a marketplace royalty split, bounding the
/// number of token transfers a single sale performs.
pub const MAX_ROYALTY_RECIPIENTS: u32 = 10;

/// Minimum staked balance (in stroops) required for the first fee-discount tier.
pub const STAKING_TIER_1_THRESHOLD: i128 = 1_000_0000000;
/// Minimum staked balance (in stroops) required for the second fee-discount tier.
pub const STAKING_TIER_2_THRESHOLD: i128 = 10_000_0000000;
/// Minimum staked balance (in stroops) required for the top fee-discount tier.
pub const STAKING_TIER_3_THRESHOLD: i128 = 100_000_0000000;
/// Fee discount (in basis points) applied at tier 1 (20% off).
pub const STAKING_TIER_1_DISCOUNT_BPS: u32 = 2_000;
/// Fee discount (in basis points) applied at tier 2 (35% off).
pub const STAKING_TIER_2_DISCOUNT_BPS: u32 = 3_500;
/// Fee discount (in basis points) applied at tier 3 (50% off).
pub const STAKING_TIER_3_DISCOUNT_BPS: u32 = 5_000;

use soroban_common::{LEDGER_BUMP_AMOUNT, LEDGER_LIFETIME_THRESHOLD};

fn bump_instance(env: &Env) {
    soroban_common::extend_instance_ttl(env, LEDGER_LIFETIME_THRESHOLD, LEDGER_BUMP_AMOUNT);
}

fn bump_listing(env: &Env, id: u64) {
    env.storage().persistent().extend_ttl(
        &DataKey::Listing(id),
        LEDGER_LIFETIME_THRESHOLD,
        LEDGER_BUMP_AMOUNT,
    );
}

fn bump_dutch(env: &Env, id: u64) {
    env.storage().persistent().extend_ttl(
        &DataKey::DutchAuction(id),
fn bump_collection_offer(env: &Env, id: u64) {
    env.storage().persistent().extend_ttl(
        &DataKey::CollectionOffer(id),
        LEDGER_LIFETIME_THRESHOLD,
        LEDGER_BUMP_AMOUNT,
    );
}

fn bump_offer(env: &Env, id: u64, buyer: &Address) {
    env.storage().persistent().extend_ttl(
        &DataKey::Offer(id, buyer.clone()),
        LEDGER_LIFETIME_THRESHOLD,
        LEDGER_BUMP_AMOUNT,
    );
}

fn bump_bundle(env: &Env, id: u64) {
    env.storage().persistent().extend_ttl(
        &DataKey::Bundle(id),
        LEDGER_LIFETIME_THRESHOLD,
        LEDGER_BUMP_AMOUNT,
    );
}

pub use contract::*;

// The `#[contract]` / `#[contractimpl]` / `#[contractclient]` macros generate
// undocumented public client items. Confine the missing_docs allowance to this
// module and re-export the public contract API above.
mod contract {
    #![allow(missing_docs)]
    use super::*;

    /// Mirrors the `RoyaltyInfo` type returned by `contracts/nft`'s
    /// `royalty_info` (EIP-2981-style). Kept as a local, field-compatible type
    /// rather than a crate dependency so the marketplace stays loosely coupled
    /// to whichever NFT contract it is pointed at.
    #[contracttype]
    #[derive(Clone, Debug, PartialEq)]
    pub struct RoyaltyInfo {
        /// Recipient of the royalty payment.
        pub recipient: Address,
        /// Royalty amount for the given sale price (already computed).
        pub amount: i128,
    }

    /// Minimal interface we need from the NFT contract: transfer_from, owner_of
    /// (to detect ghost listings whose seller no longer holds the NFT), and
    /// royalty_info so per-token/per-collection royalties (set on the NFT
    /// contract itself) are honored on sale instead of always falling back to
    /// the marketplace's own `RoyaltyBps`/`RoyaltyRecipient` configuration.
    #[contractclient(name = "NftClient")]
    pub trait NftInterface {
        fn transfer_from(env: Env, spender: Address, from: Address, to: Address, token_id: u32);
        fn owner_of(env: Env, token_id: u32) -> Address;
        fn royalty_info(env: Env, token_id: u32, sale_price: i128) -> Option<RoyaltyInfo>;
    }

    /// Minimal interface we need from an optional staking contract to compute
    /// fee-discount tiers for stakers.
    #[contractclient(name = "StakingClient")]
    pub trait StakingInterface {
        fn staked_balance(env: Env, user: Address) -> i128;
    }

    /// NFT marketplace contract.
    ///
    /// Lifecycle:
    /// 1. Admin calls `initialize` to set the default payment token, royalty BPS (0–10 000), and
    ///    royalty recipient. The admin may additionally maintain a payment-token whitelist
    ///    (`set_payment_token_allowed`, `set_whitelist_enabled`).
    /// 2. Seller calls `list(nft_contract, token_id, price, payment_token)` — the seller must first
    ///    `approve` this marketplace contract as a spender on the NFT. `list_with_expiry`
    ///    additionally sets an expiry ledger sequence after which the listing can no longer be
    ///    bought. `list_batch` creates several listings at once.
    /// 3. Buyer calls `buy(listing_id)` (or `buy_batch`) — pays the seller and the royalty recipient
    ///    in the listing's payment token, then the NFT is transferred to the buyer. Alternatively, a
    ///    buyer may `make_offer` below the list price for the seller to `accept_offer` later.
    /// 4. Seller may call `cancel(listing_id)` (or `cancel_batch`) to delist before a sale, or
    ///    `sweep_expired(listing_id)` to reclaim a listing whose expiry has passed. Anyone may call
    ///    `invalidate_listing` on a listing whose seller no longer owns the NFT, and
    ///    `sweep_offers` to refund escrowed offers on any closed listing.
    ///
    /// `buy` / `buy_listing` take a `max_price` and reject the purchase if the listing price
    /// exceeds it. Buyers may also `make_collection_offer` on a whole collection for any
    /// holder to `accept_collection_offer`.
    #[contract]
    pub struct MarketplaceContract;

    #[contractimpl]
    impl MarketplaceContract {
        /// Initialize the marketplace.
        ///
        /// `payment_token` is the marketplace's default payment token and is automatically
        /// added to the payment-token whitelist. `royalty_bps` is in basis points
        /// (0 = no royalty, 10 000 = 100 %).
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::AlreadyInitialized`] if already initialized.
        /// Returns [`MarketplaceError::InvalidRoyalty`] if `royalty_bps > 10_000`.
        pub fn initialize(
            env: Env,
            admin: Address,
            payment_token: Address,
            royalty_bps: u32,
            royalty_recipient: Address,
        ) -> Result<(), MarketplaceError> {
            if env.storage().instance().has(&DataKey::Admin) {
                return Err(MarketplaceError::AlreadyInitialized);
            }
            if royalty_bps > 10_000 {
                return Err(MarketplaceError::InvalidRoyalty);
            }

            admin.require_auth();

            // Sanity-check the token address implements the token interface.
            token::Client::new(&env, &payment_token).decimals();

            env.storage().instance().set(&DataKey::Admin, &admin);
            env.storage()
                .instance()
                .set(&DataKey::PaymentToken, &payment_token);
            env.storage()
                .instance()
                .set(&DataKey::RoyaltyBps, &royalty_bps);
            env.storage()
                .instance()
                .set(&DataKey::RoyaltyRecipient, &royalty_recipient);
            env.storage().instance().set(&DataKey::NextListingId, &0u64);
            env.storage()
                .instance()
                .set(&DataKey::ListingCount, &0u64);
            env.storage()
                .instance()
                .set(&DataKey::WhitelistEnabled, &false);
            Self::write_token_allowed(&env, &payment_token, true);
            bump_instance(&env);
            Ok(())
        }

        // -----------------------------------------------------------------
        // Payment-token whitelist (admin)
        // -----------------------------------------------------------------

        /// Add (`allowed = true`) or remove (`allowed = false`) a payment token from the
        /// whitelist. Only the admin may call this. Adding a token sanity-checks that it
        /// implements the token interface.
        ///
        /// Removing a token only affects new listings; existing listings in that token
        /// remain purchasable.
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::NotInitialized`] if not initialized.
        pub fn set_payment_token_allowed(
            env: Env,
            token: Address,
            allowed: bool,
        ) -> Result<(), MarketplaceError> {
            let admin = Self::admin(&env)?;
            admin.require_auth();

            if allowed {
                token::Client::new(&env, &token).decimals();
            }
            Self::write_token_allowed(&env, &token, allowed);
            bump_instance(&env);

            events::payment_token_allowed(&env, &token, allowed);
            Ok(())
        }

        /// Enable or disable enforcement of the payment-token whitelist on new listings.
        /// While disabled (the default), sellers may list in any token. Only the admin
        /// may call this.
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::NotInitialized`] if not initialized.
        pub fn set_whitelist_enabled(env: Env, enabled: bool) -> Result<(), MarketplaceError> {
            let admin = Self::admin(&env)?;
            admin.require_auth();

            env.storage()
                .instance()
                .set(&DataKey::WhitelistEnabled, &enabled);
            bump_instance(&env);

            events::whitelist_enabled(&env, enabled);
            Ok(())
        }

        /// Configure (or clear, with `None`) the optional staking contract used to
        /// compute fee-discount tiers for stakers. Only the admin may call this.
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::NotInitialized`] if not initialized.
        /// Returns [`MarketplaceError::NotAuthorized`] if `admin` is not the marketplace admin.
        pub fn set_staking_contract(
            env: Env,
            admin: Address,
            staking_contract: Option<Address>,
        ) -> Result<(), MarketplaceError> {
            let stored_admin: Address = env
                .storage()
                .instance()
                .get(&DataKey::Admin)
                .ok_or(MarketplaceError::NotInitialized)?;
            if admin != stored_admin {
                return Err(MarketplaceError::NotAuthorized);
            }

            admin.require_auth();

            match staking_contract {
                Some(addr) => env
                    .storage()
                    .instance()
                    .set(&DataKey::StakingContract, &addr),
                None => env.storage().instance().remove(&DataKey::StakingContract),
            }
            bump_instance(&env);
            Ok(())
        }

        /// Return the configured staking contract, or `None` if not set.
        pub fn get_staking_contract(env: Env) -> Option<Address> {
            env.storage().instance().get(&DataKey::StakingContract)
        }

        /// Set the minimum percentage increment (in basis points) that a new offer
        /// must exceed the current highest offer on a listing by. Only the admin may
        /// call this. A value of `0` disables the requirement.
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::NotInitialized`] if not initialized.
        /// Returns [`MarketplaceError::NotAuthorized`] if `admin` is not the marketplace admin.
        /// Returns [`MarketplaceError::InvalidRoyalty`] if `bps > 10_000`.
        pub fn set_min_counter_offer_bps(
            env: Env,
            admin: Address,
            bps: u32,
        ) -> Result<(), MarketplaceError> {
            let stored_admin: Address = env
                .storage()
                .instance()
                .get(&DataKey::Admin)
                .ok_or(MarketplaceError::NotInitialized)?;
            if admin != stored_admin {
                return Err(MarketplaceError::NotAuthorized);
            }
            if bps > 10_000 {
                return Err(MarketplaceError::InvalidRoyalty);
            }

            admin.require_auth();

            env.storage()
                .instance()
                .set(&DataKey::MinCounterOfferBps, &bps);
            bump_instance(&env);
            Ok(())
        }

        /// Return the configured minimum counter-offer increment in basis points.
        pub fn get_min_counter_offer_bps(env: Env) -> u32 {
            env.storage()
                .instance()
                .get(&DataKey::MinCounterOfferBps)
                .unwrap_or(0)
        }

        /// Return whether the payment-token whitelist is enforced on new listings.
        pub fn is_whitelist_enabled(env: Env) -> bool {
            env.storage()
                .instance()
                .get(&DataKey::WhitelistEnabled)
                .unwrap_or(false)
        }

        /// Return whether `token` is on the payment-token whitelist.
        pub fn is_payment_token_allowed(env: Env, token: Address) -> bool {
            env.storage()
                .persistent()
                .get(&DataKey::AllowedToken(token))
                .unwrap_or(false)
        }

        /// Return the default payment token configured at initialization.
        pub fn get_default_payment_token(env: Env) -> Option<Address> {
            env.storage().instance().get(&DataKey::PaymentToken)
        }

        // -----------------------------------------------------------------
        // Listing
        // -----------------------------------------------------------------

        /// List an NFT for sale, priced in `payment_token`.
        ///
        /// The seller must have called `nft_contract.approve(seller, marketplace, token_id, expiry)`
        /// before listing so the marketplace can transfer the NFT on sale.
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::NotInitialized`] if not yet initialized.
        /// Returns [`MarketplaceError::InvalidPrice`] if `price <= 0`.
        /// Returns [`MarketplaceError::PaymentTokenNotAllowed`] if the whitelist is enabled and
        /// `payment_token` is not on it.
        pub fn list(
            env: Env,
            seller: Address,
            nft_contract: Address,
            token_id: u32,
            price: i128,
            payment_token: Address,
        ) -> Result<u64, MarketplaceError> {
            if price <= 0 {
                return Err(MarketplaceError::InvalidPrice);
            }
            seller.require_auth();
            Self::list_impl(
                &env,
                &seller,
                ListingParams {
                    nft_contract,
                    token_id,
                    price,
                    payment_token,
                    expires_at: None,
                },
                None,
            )
        }

        /// List an NFT as a Dutch auction: the asking price decays linearly from
        /// `start_price` at `start_ledger` down to `end_price` at `end_ledger`.
        ///
        /// The seller must have approved this marketplace as a spender on the NFT.
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::NotInitialized`] if not yet initialized.
        /// Returns [`MarketplaceError::InvalidPrice`] if `start_price < end_price` or
        /// `end_price <= 0`.
        /// Returns [`MarketplaceError::InvalidExpiry`] if `end_ledger <= start_ledger` or
        /// `start_ledger` is in the past.
        /// Returns [`MarketplaceError::PaymentTokenNotAllowed`] if the whitelist is enabled and
        /// `payment_token` is not on it.
        #[allow(clippy::too_many_arguments)]
        pub fn list_dutch(
            env: Env,
            seller: Address,
            nft_contract: Address,
            token_id: u32,
            start_price: i128,
            end_price: i128,
            start_ledger: u32,
            end_ledger: u32,
            payment_token: Address,
        ) -> Result<u64, MarketplaceError> {
            if start_price <= 0 || end_price <= 0 {
                return Err(MarketplaceError::InvalidPrice);
            }
            seller.require_auth();
            Self::list_dutch_impl(
                &env,
                &seller,
                nft_contract,
                token_id,
                start_price,
                end_price,
                start_ledger,
                end_ledger,
                payment_token,
            )
        }

        #[allow(clippy::too_many_arguments)]
        fn list_dutch_impl(
            env: &Env,
            seller: &Address,
            nft_contract: Address,
            token_id: u32,
            start_price: i128,
            end_price: i128,
            start_ledger: u32,
            end_ledger: u32,
            payment_token: Address,
        ) -> Result<u64, MarketplaceError> {
            if !env.storage().instance().has(&DataKey::Admin) {
                return Err(MarketplaceError::NotInitialized);
            }
            if end_price <= 0 || start_price < end_price {
                return Err(MarketplaceError::InvalidPrice);
            }
            if end_ledger <= start_ledger || start_ledger < env.ledger().sequence() {
                return Err(MarketplaceError::InvalidExpiry);
            }
            if Self::is_whitelist_enabled(env.clone())
                && !Self::is_payment_token_allowed(env.clone(), payment_token.clone())
            {
                return Err(MarketplaceError::PaymentTokenNotAllowed);
            }

            let id: u64 = env
                .storage()
                .instance()
                .get(&DataKey::NextListingId)
                .unwrap_or(0);

            let listing = Listing {
                nft_contract,
                token_id,
                seller: seller.clone(),
                price: start_price,
                payment_token,
                active: true,
                expires_at: None,
                expiration: None,
                listing_type: ListingType::Dutch(DutchConfig {
                    start_price,
                    end_price,
                    start_ledger,
                    end_ledger,
                }),
            };

            env.storage()
                .persistent()
                .set(&DataKey::Listing(id), &listing);
            env.storage()
                .instance()
                .set(&DataKey::NextListingId, &(id + 1));
            Self::increment_listing_count(env);
            bump_listing(env, id);
            bump_instance(env);

            events::dutch_listed(env, id, seller, start_price, end_price, start_ledger, end_ledger);
            Ok(id)
        }

        /// Set the platform fee taken on every sale. Admin only.
        ///
        /// `fee_bps` is in basis points (0 disables the fee, 10 000 = 100 %). Values
        /// above 10 000 are rejected so the fee can never exceed the sale price
        /// (issue #1626). Existing listings are unaffected: the fee is applied only
        /// when a sale is settled.
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::NotInitialized`] if not initialized.
        /// Returns [`MarketplaceError::NotAuthorized`] if `admin` is not the marketplace admin.
        /// Returns [`MarketplaceError::InvalidPlatformFee`] if `fee_bps > 10_000`.
        pub fn set_platform_fee(
            env: Env,
            admin: Address,
            fee_bps: u32,
            recipient: Address,
        ) -> Result<(), MarketplaceError> {
            let stored_admin: Address = env
                .storage()
                .instance()
                .get(&DataKey::Admin)
                .ok_or(MarketplaceError::NotInitialized)?;
            if admin != stored_admin {
                return Err(MarketplaceError::NotAuthorized);
            }
            if fee_bps > u32::try_from(BPS_DENOMINATOR).unwrap_or(u32::MAX) {
                return Err(MarketplaceError::InvalidPlatformFee);
            }

            admin.require_auth();

            env.storage()
                .instance()
                .set(&DataKey::PlatformFeeBps, &fee_bps);
            env.storage()
                .instance()
                .set(&DataKey::PlatformFeeRecipient, &recipient);
            bump_instance(&env);

            events::platform_fee_set(&env, fee_bps, &recipient);
            Ok(())
        }

        /// Return the platform fee in basis points and its recipient, if configured.
        pub fn get_platform_fee(env: Env) -> (u32, Option<Address>) {
            (
                env.storage()
                    .instance()
                    .get(&DataKey::PlatformFeeBps)
                    .unwrap_or(0),
                env.storage().instance().get(&DataKey::PlatformFeeRecipient),
            )
        }

        /// List an NFT as a Dutch (descending-price) auction.
        ///
        /// The price starts at `starting_price` at the current ledger timestamp and decays
        /// linearly to `reserve_price` over `duration` seconds, after which it stays at
        /// `reserve_price` until bought or cancelled. The stored listing's `price` is
        /// `starting_price`; use `get_current_price` for the live price.
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::NotInitialized`] if not yet initialized.
        /// Returns [`MarketplaceError::InvalidDutchAuction`] if `reserve_price <= 0`,
        /// `starting_price <= reserve_price`, or `duration == 0`.
        pub fn list_dutch(
            env: Env,
            seller: Address,
            nft_contract: Address,
            token_id: u32,
            starting_price: i128,
            reserve_price: i128,
            duration: u64,
        ) -> Result<u64, MarketplaceError> {
            if reserve_price <= 0 || starting_price <= reserve_price || duration == 0 {
                return Err(MarketplaceError::InvalidDutchAuction);
            }

            let id = Self::list_impl(
                env.clone(),
                seller.clone(),
                nft_contract,
                token_id,
                starting_price,
                None,
            )?;

            let auction = DutchAuction {
                starting_price,
                reserve_price,
                start_time: env.ledger().timestamp(),
                duration,
            };
            env.storage()
                .persistent()
                .set(&DataKey::DutchAuction(id), &auction);
            bump_dutch(&env, id);

            events::dutch_listed(&env, id, &seller, starting_price, reserve_price, duration);
            Ok(id)
        }

        /// Return the Dutch auction parameters of `listing_id`, or `None` if it is a
        /// fixed-price listing (or does not exist).
        pub fn get_dutch_auction(env: Env, listing_id: u64) -> Option<DutchAuction> {
            env.storage()
                .persistent()
                .get(&DataKey::DutchAuction(listing_id))
        }

        /// Return the price `buy` would charge for `listing_id` right now: the decayed
        /// price for a Dutch auction, otherwise the fixed listing price.
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::ListingNotFound`] if the listing does not exist.
        pub fn get_current_price(env: Env, listing_id: u64) -> Result<i128, MarketplaceError> {
            let listing: Listing = env
                .storage()
                .persistent()
                .get(&DataKey::Listing(listing_id))
                .ok_or(MarketplaceError::ListingNotFound)?;
            Self::current_price(&env, listing_id, &listing)
        }

        /// Preview how a sale of `listing_id` at its current price would be split
        /// between creator, platform, and seller.
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::ListingNotFound`] if the listing does not exist, and
        /// any error [`MarketplaceContract::buy`] would return while computing the split.
        pub fn get_sale_split(env: Env, listing_id: u64) -> Result<SaleSplit, MarketplaceError> {
            let listing: Listing = env
                .storage()
                .persistent()
                .get(&DataKey::Listing(listing_id))
                .ok_or(MarketplaceError::ListingNotFound)?;
            let price = Self::current_price(&env, listing_id, &listing)?;
            Self::compute_sale_split(&env, &listing, price)
        }

        /// Buy the NFT in listing `listing_id`.
        ///
        /// Charges the current price (the decayed price for a Dutch auction) and splits it
        /// atomically: creator royalty to the royalty recipient, platform fee to the platform,
        /// and the exact remainder to the seller. Then transfers the NFT to the buyer.
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::NotInitialized`] if not initialized.
        /// Returns [`MarketplaceError::ListingNotFound`] if `listing_id` does not exist.
        /// Returns [`MarketplaceError::ListingInactive`] if the listing was cancelled or already sold.
        /// Returns [`MarketplaceError::ListingExpired`] if the listing's expiry has passed.
        /// Returns [`MarketplaceError::InvalidRoyalty`] if the NFT reports a negative royalty.
        /// Returns [`MarketplaceError::PayoutExceedsPrice`] if royalty plus fee exceed the price.
        pub fn buy(env: Env, buyer: Address, listing_id: u64) -> Result<(), MarketplaceError> {
            let payment_token: Address = env
                .storage()
                .instance()
                .get(&DataKey::PaymentToken)
                .ok_or(MarketplaceError::NotInitialized)?;
        /// Create a bundle listing: sell several NFTs of `nft_contract` together for
        /// `total_price` in `payment_token`. All NFTs must be owned by `seller` and the
        /// marketplace must be approved as a spender on each of them.
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::NotInitialized`] if not yet initialized.
        /// Returns [`MarketplaceError::EmptyBatch`] if `token_ids` is empty.
        /// Returns [`MarketplaceError::InvalidPrice`] if `total_price <= 0`.
        /// Returns [`MarketplaceError::DuplicateTokenId`] if `token_ids` contains duplicates.
        /// Returns [`MarketplaceError::SellerNotOwner`] if the seller does not own every token.
        /// Returns [`MarketplaceError::PaymentTokenNotAllowed`] if the whitelist is enabled and
        /// `payment_token` is not on it.
        pub fn create_bundle_listing(
            env: Env,
            seller: Address,
            nft_contract: Address,
            token_ids: Vec<u32>,
            total_price: i128,
            payment_token: Address,
        ) -> Result<u64, MarketplaceError> {
            seller.require_auth();

            if !env.storage().instance().has(&DataKey::Admin) {
                return Err(MarketplaceError::NotInitialized);
            }
            if token_ids.is_empty() {
                return Err(MarketplaceError::EmptyBatch);
            }
            if total_price <= 0 {
                return Err(MarketplaceError::InvalidPrice);
            }
            if Self::is_whitelist_enabled(env.clone())
                && !Self::is_payment_token_allowed(env.clone(), payment_token.clone())
            {
                return Err(MarketplaceError::PaymentTokenNotAllowed);
            }

            // Reject duplicates: a bundle must not list the same token twice.
            let mut seen: Vec<u32> = Vec::new(&env);
            for token_id in token_ids.iter() {
                if seen.contains(token_id) {
                    return Err(MarketplaceError::DuplicateTokenId);
                }
                seen.push_back(token_id);
            }

            // Verify the seller owns every token in the bundle.
            let nft = NftClient::new(&env, &nft_contract);
            for token_id in token_ids.iter() {
                match nft.try_owner_of(&token_id) {
                    Ok(Ok(owner)) if owner == seller => {}
                    _ => return Err(MarketplaceError::SellerNotOwner),
                }
            }

            let id: u64 = env
                .storage()
                .instance()
                .get(&DataKey::NextBundleId)
                .unwrap_or(0);

            let bundle = BundleListing {
                nft_contract,
                token_ids: token_ids.clone(),
                seller: seller.clone(),
                total_price,
                payment_token,
                active: true,
            };
            env.storage()
                .persistent()
                .set(&DataKey::Bundle(id), &bundle);
            env.storage()
                .instance()
                .set(&DataKey::NextBundleId, &(id + 1));
            bump_bundle(&env, id);
            bump_instance(&env);

            events::bundle_listed(&env, id, &seller, total_price, token_ids.len());
            Ok(id)
        }

        /// Buy a bundle listing: pays `total_price` (minus royalty) to the seller and
        /// transfers every NFT in the bundle to the buyer atomically. If any transfer
        /// fails the whole call reverts.
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::NotInitialized`] if not initialized.
        /// Returns [`MarketplaceError::BundleNotFound`] if `bundle_id` does not exist.
        /// Returns [`MarketplaceError::ListingInactive`] if the bundle was cancelled or sold.
        /// Returns [`MarketplaceError::SellerNotOwner`] if the seller no longer owns every token.
        pub fn buy_bundle(
            env: Env,
            buyer: Address,
            bundle_id: u64,
        ) -> Result<(), MarketplaceError> {
            if !env.storage().instance().has(&DataKey::Admin) {
                return Err(MarketplaceError::NotInitialized);
            }

            buyer.require_auth();

            let mut bundle: BundleListing = env
                .storage()
                .persistent()
                .get(&DataKey::Bundle(bundle_id))
                .ok_or(MarketplaceError::BundleNotFound)?;
            if !bundle.active {
                return Err(MarketplaceError::ListingInactive);
            }

            // Ghost-listing check: seller must still own every token.
            let nft = NftClient::new(&env, &bundle.nft_contract);
            for token_id in bundle.token_ids.iter() {
                match nft.try_owner_of(&token_id) {
                    Ok(Ok(owner)) if owner == bundle.seller => {}
                    _ => return Err(MarketplaceError::SellerNotOwner),
                }
            }

            let price = Self::current_price(&env, listing_id, &listing)?;
            Self::acquire_lock(&env)?;

            // Checks-effects-interactions: mark inactive before external calls.
            bundle.active = false;
            env.storage()
                .persistent()
                .set(&DataKey::Bundle(bundle_id), &bundle);
            bump_bundle(&env, bundle_id);
            bump_instance(&env);

            // Shared settlement: creator royalty, platform fee, and seller remainder.
            let split = Self::compute_sale_split_for(
                &env,
                &bundle.nft_contract,
                bundle.token_ids.get(0).unwrap_or(0),
                bundle.total_price,
            )?;
            Self::disburse(&env, &bundle.payment_token, &buyer, &bundle.seller, &split);
            events::sale_split(&env, bundle_id, &split);

            // Transfer every NFT to the buyer. Any failure reverts the whole call.
            for token_id in bundle.token_ids.iter() {
                nft.transfer_from(
                    &env.current_contract_address(),
                    &bundle.seller,
                    &buyer,
                    &token_id,
                );
            }

            Self::release_lock(&env);
            events::bundle_sold(&env, bundle_id, &buyer, bundle.total_price);
            Ok(())
        }

        /// Cancel a bundle listing. Only the original seller may cancel.
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::NotInitialized`] if not initialized.
        /// Returns [`MarketplaceError::BundleNotFound`] if the bundle does not exist.
        /// Returns [`MarketplaceError::ListingInactive`] if already sold or cancelled.
        /// Returns [`MarketplaceError::NotAuthorized`] if caller is not the seller.
        pub fn delist_bundle(
            env: Env,
            seller: Address,
            bundle_id: u64,
        ) -> Result<(), MarketplaceError> {
            if !env.storage().instance().has(&DataKey::Admin) {
                return Err(MarketplaceError::NotInitialized);
            }

            seller.require_auth();

            let mut bundle: BundleListing = env
                .storage()
                .persistent()
                .get(&DataKey::Bundle(bundle_id))
                .ok_or(MarketplaceError::BundleNotFound)?;
            if !bundle.active {
                return Err(MarketplaceError::ListingInactive);
            }
            if bundle.seller != seller {
                return Err(MarketplaceError::NotAuthorized);
            }

            bundle.active = false;
            env.storage()
                .persistent()
                .set(&DataKey::Bundle(bundle_id), &bundle);
            bump_bundle(&env, bundle_id);
            bump_instance(&env);

            events::bundle_cancelled(&env, bundle_id, &seller);
            Ok(())
        }

        /// Return a bundle listing, or `None` if not found.
        pub fn get_bundle(env: Env, bundle_id: u64) -> Option<BundleListing> {
            env.storage().persistent().get(&DataKey::Bundle(bundle_id))
        }

        /// List an NFT for sale, priced in `payment_token`, with an expiry ledger sequence.
        /// Once `env.ledger().sequence()` passes `expires_at`, `buy` will reject purchase
        /// attempts and the seller may call `sweep_expired` to reclaim the listing.
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::NotInitialized`] if not yet initialized.
        /// Returns [`MarketplaceError::InvalidPrice`] if `price <= 0`.
        /// Returns [`MarketplaceError::InvalidExpiry`] if `expires_at` is not in the future.
        /// Returns [`MarketplaceError::PaymentTokenNotAllowed`] if the whitelist is enabled and
        /// `payment_token` is not on it.
        pub fn list_with_expiry(
            env: Env,
            seller: Address,
            nft_contract: Address,
            token_id: u32,
            price: i128,
            payment_token: Address,
            expires_at: u32,
        ) -> Result<u64, MarketplaceError> {
            seller.require_auth();
            Self::list_impl(
                &env,
                &seller,
                ListingParams {
                    nft_contract,
                    token_id,
                    price,
                    payment_token,
                    expires_at: Some(expires_at),
                },
                None,
            )
        }

        /// List an NFT for sale, priced in `payment_token`, that expires at the ledger
        /// timestamp `expiration` (Unix seconds) (issue #1479).
        ///
        /// The listing can be bought while `env.ledger().timestamp() <= expiration`; after
        /// that, purchases fail with [`MarketplaceError::ListingExpired`] and the seller may
        /// call `sweep_expired` to reclaim the listing.
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::NotInitialized`] if not yet initialized.
        /// Returns [`MarketplaceError::InvalidPrice`] if `price <= 0`.
        /// Returns [`MarketplaceError::InvalidExpiry`] if `expiration` is not in the future.
        /// Returns [`MarketplaceError::PaymentTokenNotAllowed`] if the whitelist is enabled and
        /// `payment_token` is not on it.
        pub fn list_with_expiration(
            env: Env,
            seller: Address,
            nft_contract: Address,
            token_id: u32,
            price: i128,
            payment_token: Address,
            expiration: u64,
        ) -> Result<u64, MarketplaceError> {
            seller.require_auth();
            Self::list_impl(
                &env,
                &seller,
                ListingParams {
                    nft_contract,
                    token_id,
                    price,
                    payment_token,
                    expires_at: None,
                },
                Some(expiration),
            )
        }

        /// Create several listings for `seller` in one transaction. All-or-nothing: if any
        /// item is invalid, no listing is created. Returns the new listing IDs in input order.
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::EmptyBatch`] if `items` is empty.
        /// Returns [`MarketplaceError::BatchTooLarge`] if `items` exceeds [`MAX_BATCH_SIZE`].
        /// Otherwise the same errors as [`Self::list_with_expiry`] for the first failing item.
        pub fn list_batch(
            env: Env,
            seller: Address,
            items: Vec<ListingParams>,
        ) -> Result<Vec<u64>, MarketplaceError> {
            Self::check_batch_len(items.len())?;
            for params in items.iter() {
                if params.price <= 0 {
                    return Err(MarketplaceError::InvalidPrice);
                }
            }
            seller.require_auth();

            let mut ids = Vec::new(&env);
            for params in items.iter() {
                ids.push_back(Self::list_impl(&env, &seller, params, None)?);
            }
            Ok(ids)
        }

        fn list_impl(
            env: &Env,
            seller: &Address,
            params: ListingParams,
            expiration: Option<u64>,
        ) -> Result<u64, MarketplaceError> {
            if !env.storage().instance().has(&DataKey::Admin) {
                return Err(MarketplaceError::NotInitialized);
            }
            if params.price <= 0 {
                return Err(MarketplaceError::InvalidPrice);
            }
            if let Some(expires_at) = params.expires_at
                && expires_at <= env.ledger().sequence()
            {
                return Err(MarketplaceError::InvalidExpiry);
            }
            if let Some(expiration) = expiration
                && expiration <= env.ledger().timestamp()
            {
                return Err(MarketplaceError::InvalidExpiry);
            }
            if Self::is_whitelist_enabled(env.clone())
                && !Self::is_payment_token_allowed(env.clone(), params.payment_token.clone())
            {
                return Err(MarketplaceError::PaymentTokenNotAllowed);
            }

            let id: u64 = env
                .storage()
                .instance()
                .get(&DataKey::NextListingId)
                .unwrap_or(0);
            let next_id = id.checked_add(1).ok_or(MarketplaceError::InvalidPrice)?;

            let price = params.price;
            let listing = Listing {
                nft_contract: params.nft_contract,
                token_id: params.token_id,
                seller: seller.clone(),
                price,
                payment_token: params.payment_token,
                active: true,
                expires_at: params.expires_at,
                expiration,
                listing_type: ListingType::Fixed,
            };

            env.storage()
                .persistent()
                .set(&DataKey::Listing(id), &listing);
            env.storage()
                .instance()
                .set(&DataKey::NextListingId, &next_id);
            Self::increment_listing_count(env);
            bump_listing(env, id);
            bump_instance(env);

            events::listed(env, id, seller, price);
            Ok(id)
        }

        // -----------------------------------------------------------------
        // Buying
        // -----------------------------------------------------------------

        /// Buy the NFT in listing `listing_id`, paying at most `max_price`.
        ///
        /// `max_price` protects the buyer against the listing price changing between the time
        /// they sign and the time the transaction executes (e.g. a seller cancelling and
        /// re-listing higher, or a front-run price update). Pass the price you saw.
        ///
        /// Before any payment is taken, verifies that the seller still owns the NFT.
        /// Transfers payment (minus royalties) to the seller and the royalty portion to the
        /// royalty recipient(s), all in the listing's payment token, then transfers the NFT to
        /// the buyer.
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::NotInitialized`] if not initialized.
        /// Returns [`MarketplaceError::ListingNotFound`] if `listing_id` does not exist.
        /// Returns [`MarketplaceError::ListingInactive`] if the listing was cancelled or already sold.
        /// Returns [`MarketplaceError::ListingExpired`] if the listing's ledger-sequence expiry
        /// has passed or `env.ledger().timestamp() > listing.expiration`.
        /// Returns [`MarketplaceError::SellerNotOwner`] if the seller no longer owns the NFT
        /// (a ghost listing); no payment is transferred. Anyone may then call
        /// [`Self::invalidate_listing`] to close it.
        /// Returns [`MarketplaceError::PriceExceedsMax`] if the listing price exceeds `max_price`.
        pub fn buy(
            env: Env,
            buyer: Address,
            listing_id: u64,
            max_price: i128,
        ) -> Result<(), MarketplaceError> {
            Self::admin(&env)?;

            buyer.require_auth();

            Self::acquire_lock(&env)?;
            Self::buy_impl(&env, &buyer, listing_id, Some(max_price))?;
            Self::release_lock(&env);
            Ok(())
        }

        /// Buy the NFT in listing `listing_id`, paying at most `max_price` (issue #1479).
        ///
        /// Identical to [`Self::buy`]. Rejects the purchase with
        /// [`ContractError::ListingExpired`] unless
        /// `env.ledger().timestamp() <= listing.expiration`.
        ///
        /// # Errors
        ///
        /// Same as [`Self::buy`].
        pub fn buy_listing(
            env: Env,
            buyer: Address,
            listing_id: u64,
            max_price: i128,
        ) -> Result<(), MarketplaceError> {
            Self::buy(env, buyer, listing_id, max_price)
        }

        /// Buy several listings in one transaction (e.g. sweeping a collection floor).
        ///
        /// All-or-nothing: every listing is validated and settled with the same checks as
        /// [`Self::buy`], and if any purchase fails the entire batch reverts, so the buyer is
        /// never left with a partial sweep. Listings may be priced in different payment tokens.
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::EmptyBatch`] if `listing_ids` is empty.
        /// Returns [`MarketplaceError::BatchTooLarge`] if `listing_ids` exceeds [`MAX_BATCH_SIZE`].
        /// Otherwise the same errors as [`Self::buy`] for the first failing listing (including
        /// [`MarketplaceError::ListingInactive`] if the same ID appears twice).
        pub fn buy_batch(
            env: Env,
            buyer: Address,
            listing_ids: Vec<u64>,
        ) -> Result<(), MarketplaceError> {
            Self::check_batch_len(listing_ids.len())?;
            Self::admin(&env)?;

            buyer.require_auth();

            Self::acquire_lock(&env)?;
            for listing_id in listing_ids.iter() {
                Self::buy_impl(&env, &buyer, listing_id, None)?;
            }
            Self::release_lock(&env);
            Ok(())
        }

        /// Shared purchase path. `max_price` is `None` for `buy_batch`, which has no
        /// per-listing price cap.
        fn buy_impl(
            env: &Env,
            buyer: &Address,
            listing_id: u64,
            max_price: Option<i128>,
        ) -> Result<(), MarketplaceError> {
            let mut listing: Listing = env
                .storage()
                .persistent()
                .get(&DataKey::Listing(listing_id))
                .ok_or(MarketplaceError::ListingNotFound)?;

            if !listing.active {
                return Err(MarketplaceError::ListingInactive);
            }
            // Issue #1479: a purchase requires `timestamp <= expiration` (and, for
            // ledger-sequence expiries, `sequence <= expires_at`).
            if Self::listing_expired(env, &listing) {
                return Err(MarketplaceError::ListingExpired);
            }
            // Ghost-listing check: must happen before any payment is moved.
            if !Self::seller_owns(env, &listing) {
                return Err(MarketplaceError::SellerNotOwner);
            }
            // Resolve the current asking price. Dutch listings decay linearly over time.
            let price = match &listing.listing_type {
                ListingType::Fixed => listing.price,
                ListingType::Dutch(cfg) => {
                    let current_ledger = env.ledger().sequence();
                    if current_ledger < cfg.start_ledger {
                        return Err(MarketplaceError::DutchNotStarted);
                    }
                    Self::dutch_price(
                        cfg.start_price,
                        cfg.end_price,
                        cfg.start_ledger,
                        cfg.end_ledger,
                        current_ledger,
                    )
                }
            };

            if max_price.is_some_and(|max| price > max) {
                return Err(MarketplaceError::PriceExceedsMax);
            }

            // Checks-effects-interactions: mark inactive before external calls.
            listing.active = false;
            env.storage()
                .persistent()
                .set(&DataKey::Listing(listing_id), &listing);
            Self::decrement_listing_count(env);
            bump_listing(env, listing_id);
            bump_instance(env);

            let is_dutch = matches!(listing.listing_type, ListingType::Dutch(_));
            Self::settle_sale(
                env,
                &listing.payment_token,
                buyer,
                &listing.seller,
                buyer,
                &listing.nft_contract,
                listing.token_id,
                price,
            );

            if is_dutch {
                events::dutch_sold(env, listing_id, buyer, price);
            } else {
                events::sold(env, listing_id, buyer, price);
            }
            Ok(())
        }

        /// Compute the current Dutch-auction price for `current_ledger`.
        ///
        /// Linearly interpolates from `start_price` at `start_ledger` to `end_price` at
        /// `end_ledger`, clamped at `end_price` once `end_ledger` has passed.
        fn dutch_price(
            start_price: i128,
            end_price: i128,
            start_ledger: u32,
            end_ledger: u32,
            current_ledger: u32,
        ) -> i128 {
            let effective = if current_ledger > end_ledger {
                end_ledger
            } else {
                current_ledger
            };
            let elapsed = effective.saturating_sub(start_ledger);
            let duration = end_ledger.saturating_sub(start_ledger);
            if duration == 0 {
                return end_price;
            }
            let decay = start_price.saturating_sub(end_price);
            let reduction = soroban_common::math::mul_div(
                decay,
                i128::from(elapsed),
                i128::from(duration),
            )
            .unwrap_or(decay);
            let price = start_price.saturating_sub(reduction);
            if price < end_price { end_price } else { price }
        }

        // -----------------------------------------------------------------
        // Delisting
        // -----------------------------------------------------------------

        /// Cancel a listing. Only the original seller may cancel.
        ///
        /// Escrowed offers on the listing are not refunded automatically; anyone may return
        /// them to their buyers with [`Self::sweep_offers`].
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::NotInitialized`] if not initialized.
        /// Returns [`MarketplaceError::ListingNotFound`] if the listing does not exist.
        /// Returns [`MarketplaceError::ListingInactive`] if already sold or cancelled.
        /// Returns [`MarketplaceError::NotAuthorized`] if caller is not the seller.
        pub fn cancel(env: Env, seller: Address, listing_id: u64) -> Result<(), MarketplaceError> {
            if !env.storage().instance().has(&DataKey::Admin) {
                return Err(MarketplaceError::NotInitialized);
            }

            seller.require_auth();

            Self::cancel_impl(&env, &seller, listing_id)
        }

        /// Cancel several listings in one transaction. All-or-nothing: if any listing cannot
        /// be cancelled by `seller`, none are.
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::EmptyBatch`] if `listing_ids` is empty.
        /// Returns [`MarketplaceError::BatchTooLarge`] if `listing_ids` exceeds [`MAX_BATCH_SIZE`].
        /// Otherwise the same errors as [`Self::cancel`] for the first failing listing.
        pub fn cancel_batch(
            env: Env,
            seller: Address,
            listing_ids: Vec<u64>,
        ) -> Result<(), MarketplaceError> {
            Self::check_batch_len(listing_ids.len())?;
            if !env.storage().instance().has(&DataKey::Admin) {
                return Err(MarketplaceError::NotInitialized);
            }

            seller.require_auth();

            for listing_id in listing_ids.iter() {
                Self::cancel_impl(&env, &seller, listing_id)?;
            }
            Ok(())
        }

        fn cancel_impl(env: &Env, seller: &Address, listing_id: u64) -> Result<(), MarketplaceError> {
            let mut listing: Listing = env
                .storage()
                .persistent()
                .get(&DataKey::Listing(listing_id))
                .ok_or(MarketplaceError::ListingNotFound)?;

            if !listing.active {
                return Err(MarketplaceError::ListingInactive);
            }
            if listing.seller != *seller {
                return Err(MarketplaceError::NotAuthorized);
            }

            listing.active = false;
            env.storage()
                .persistent()
                .set(&DataKey::Listing(listing_id), &listing);
            Self::decrement_listing_count(env);
            bump_listing(env, listing_id);
            bump_instance(env);

            events::cancelled(env, listing_id, seller);
            Ok(())
        }

        /// Reclaim a listing whose expiry has passed, marking it inactive so the seller may
        /// re-list. Only the original seller may sweep.
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::NotInitialized`] if not initialized.
        /// Returns [`MarketplaceError::ListingNotFound`] if the listing does not exist.
        /// Returns [`MarketplaceError::ListingInactive`] if already sold or cancelled.
        /// Returns [`MarketplaceError::NotAuthorized`] if caller is not the seller.
        /// Returns [`MarketplaceError::ListingNotExpired`] if the listing has no expiry, or the
        /// expiry hasn't passed yet.
        pub fn sweep_expired(
            env: Env,
            seller: Address,
            listing_id: u64,
        ) -> Result<(), MarketplaceError> {
            if !env.storage().instance().has(&DataKey::Admin) {
                return Err(MarketplaceError::NotInitialized);
            }

            seller.require_auth();

            let mut listing: Listing = env
                .storage()
                .persistent()
                .get(&DataKey::Listing(listing_id))
                .ok_or(MarketplaceError::ListingNotFound)?;

            if !listing.active {
                return Err(MarketplaceError::ListingInactive);
            }
            if listing.seller != seller {
                return Err(MarketplaceError::NotAuthorized);
            }
            if !Self::listing_expired(&env, &listing) {
                return Err(MarketplaceError::ListingNotExpired);
            }

            listing.active = false;
            env.storage()
                .persistent()
                .set(&DataKey::Listing(listing_id), &listing);
            Self::decrement_listing_count(&env);
            bump_instance(&env);

            events::swept(&env, listing_id, &seller);
            Ok(())
        }

        /// Close a ghost listing: one whose seller no longer owns the NFT (it was transferred
        /// away or burned). Permissionless, so buyers, indexers or keepers can clean up stale
        /// listings. Returns `true` if the listing was invalidated, `false` if the seller still
        /// owns the NFT (the listing is left untouched).
        ///
        /// A failing `buy` cannot persist this itself because a contract error reverts all of
        /// the call's state changes, so it is exposed as its own entry point.
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::NotInitialized`] if not initialized.
        /// Returns [`MarketplaceError::ListingNotFound`] if the listing does not exist.
        /// Returns [`MarketplaceError::ListingInactive`] if already sold or cancelled.
        pub fn invalidate_listing(env: Env, listing_id: u64) -> Result<bool, MarketplaceError> {
            if !env.storage().instance().has(&DataKey::Admin) {
                return Err(MarketplaceError::NotInitialized);
            }

            let mut listing: Listing = env
                .storage()
                .persistent()
                .get(&DataKey::Listing(listing_id))
                .ok_or(MarketplaceError::ListingNotFound)?;
            if !listing.active {
                return Err(MarketplaceError::ListingInactive);
            }
            if Self::seller_owns(&env, &listing) {
                return Ok(false);
            }

            listing.active = false;
            env.storage()
                .persistent()
                .set(&DataKey::Listing(listing_id), &listing);
            Self::decrement_listing_count(&env);
            bump_listing(&env, listing_id);
            bump_instance(&env);

            events::listing_invalidated(&env, listing_id, &listing.seller);
            Ok(true)
        }

        // -----------------------------------------------------------------
        // Offers
        // -----------------------------------------------------------------

        /// Propose an escrowed offer below the listing's asking price, in the listing's payment
        /// token. Transfers `amount` from `buyer` into the marketplace contract until the seller
        /// accepts or the buyer cancels.
        ///
        /// If the buyer already has an outstanding offer on this listing, the contract
        /// computes the **net delta** between the new and prior amounts and executes a
        /// **single transfer** in the appropriate direction:
        ///
        /// - Increasing offer (`amount > prior`): pulls only the difference from the buyer.
        /// - Decreasing offer (`amount < prior`): refunds only the difference to the buyer.
        /// - Identical offer (`amount == prior`): no transfer at all.
        ///
        /// This eliminates the previous double-transfer pattern (full refund then full pull)
        /// that could transiently require the buyer to hold the full new amount in their
        /// wallet even when they were merely adjusting an existing position.
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::NotInitialized`] if not initialized.
        /// Returns [`MarketplaceError::ListingNotFound`] if the listing does not exist.
        /// Returns [`MarketplaceError::ListingInactive`] if already sold or cancelled.
        /// Returns [`MarketplaceError::InvalidOfferAmount`] if `amount <= 0` or `amount >= price`.
        /// Returns [`MarketplaceError::InvalidExpiry`] if `expiration_ledger` is not in the future.
        /// Returns [`MarketplaceError::CounterOfferTooLow`] if a higher offer already exists on
        /// the listing and `amount` does not exceed it by the configured minimum increment.
        pub fn make_offer(
            env: Env,
            buyer: Address,
            listing_id: u64,
            amount: i128,
            expiration_ledger: u32,
        ) -> Result<(), MarketplaceError> {
            if !env.storage().instance().has(&DataKey::Admin) {
                return Err(MarketplaceError::NotInitialized);
            }

            buyer.require_auth();

            let listing: Listing = env
                .storage()
                .persistent()
                .get(&DataKey::Listing(listing_id))
                .ok_or(MarketplaceError::ListingNotFound)?;
            if !listing.active {
                return Err(MarketplaceError::ListingInactive);
            }
            if amount <= 0 || amount >= listing.price {
                return Err(MarketplaceError::InvalidOfferAmount);
            }
            if expiration_ledger <= env.ledger().sequence() {
                return Err(MarketplaceError::InvalidExpiry);
            }

            // Enforce the minimum counter-offer increment over the current highest offer
            // on this listing, if one exists and the requirement is enabled.
            let min_bps = Self::get_min_counter_offer_bps(env.clone());
            if min_bps > 0
                && let Some(highest) = Self::highest_offer(&env, listing_id)
            {
                let min_required = Self::min_counter_offer_amount(highest, min_bps)?;
                if amount < min_required {
                    return Err(MarketplaceError::CounterOfferTooLow);
                }
            }

            let tok = token::Client::new(&env, &listing.payment_token);
            let offer_key = DataKey::Offer(listing_id, buyer.clone());

            // Compute the net delta and perform at most one transfer (#1093).
            // Prior == 0 when no offer exists, so the delta is simply `amount`.
            let prior: i128 = env
                .storage()
                .persistent()
                .get(&offer_key)
                .map(|o: Offer| o.amount)
                .unwrap_or(0i128);

            #[allow(clippy::arithmetic_side_effects)]
            match amount.cmp(&prior) {
                core::cmp::Ordering::Greater => {
                    // Buyer owes the difference.
                    let delta = amount - prior;
                    tok.transfer(&buyer, &env.current_contract_address(), &delta);
                }
                core::cmp::Ordering::Less => {
                    // Buyer is owed a partial refund.
                    let delta = prior - amount;
                    tok.transfer(&env.current_contract_address(), &buyer, &delta);
                }
                core::cmp::Ordering::Equal => {
                    // No net movement — nothing to transfer.
                }
            }

            let offer = Offer {
                buyer: buyer.clone(),
                amount,
                expiration_ledger,
            };
            env.storage().persistent().set(&offer_key, &offer);
            bump_offer(&env, listing_id, &buyer);

            // Track the highest offer on this listing for the counter-offer increment check.
            let current_highest = Self::highest_offer(&env, listing_id).unwrap_or(0);
            if amount > current_highest {
                env.storage()
                    .persistent()
                    .set(&DataKey::HighestOffer(listing_id), &amount);
            }

            bump_instance(&env);

            events::offer_made(&env, listing_id, &buyer, amount);
            Ok(())
        }

        /// Create escrowed offers on several listings in one transaction, transferring the
        /// total escrow in a single token transfer per payment token.
        ///
        /// `token_ids` and `prices` must have the same length; each pair creates (or updates)
        /// an offer on the listing for that token, all sharing `expiration_ledger`. All-or-nothing:
        /// if any item is invalid, no offer is created.
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::EmptyBatch`] if `token_ids` is empty.
        /// Returns [`MarketplaceError::BatchTooLarge`] if `token_ids` exceeds [`MAX_BATCH_SIZE`].
        /// Returns [`MarketplaceError::InvalidOfferAmount`] if the lengths differ.
        /// Otherwise the same errors as [`Self::make_offer`] for the first failing item.
        pub fn make_offers_batch(
            env: Env,
            buyer: Address,
            token_ids: Vec<u32>,
            prices: Vec<i128>,
            expiration: u32,
        ) -> Result<(), MarketplaceError> {
            if !env.storage().instance().has(&DataKey::Admin) {
                return Err(MarketplaceError::NotInitialized);
            }
            Self::check_batch_len(token_ids.len())?;
            if token_ids.len() != prices.len() {
                return Err(MarketplaceError::InvalidOfferAmount);
            }
            if expiration <= env.ledger().sequence() {
                return Err(MarketplaceError::InvalidExpiry);
            }

            buyer.require_auth();

            // Validate every item and aggregate the total escrow required, per payment token.
            // We assume a single payment token for the batch (the default token) to allow a
            // single transfer; listings priced in other tokens are rejected.
            let default_token: Address = env
                .storage()
                .instance()
                .get(&DataKey::PaymentToken)
                .ok_or(MarketplaceError::NotInitialized)?;

            let mut total: i128 = 0;
            for i in 0..token_ids.len() {
                let token_id = token_ids.get(i).ok_or(MarketplaceError::InvalidOfferAmount)?;
                let amount = prices.get(i).ok_or(MarketplaceError::InvalidOfferAmount)?;
                let (_, listing) = Self::find_listing_by_token(&env, token_id)?;
                if !listing.active {
                    return Err(MarketplaceError::ListingInactive);
                }
                if amount <= 0 || amount >= listing.price {
                    return Err(MarketplaceError::InvalidOfferAmount);
                }
                if listing.payment_token != default_token {
                    return Err(MarketplaceError::PaymentTokenNotAllowed);
                }
                total = total
                    .checked_add(amount)
                    .ok_or(MarketplaceError::InvalidOfferAmount)?;
            }

            // Single escrow transfer for the whole batch.
            token::Client::new(&env, &default_token).transfer(
                &buyer,
                &env.current_contract_address(),
                &total,
            );

            // Store each offer.
            for i in 0..token_ids.len() {
                let token_id = token_ids.get(i).ok_or(MarketplaceError::InvalidOfferAmount)?;
                let amount = prices.get(i).ok_or(MarketplaceError::InvalidOfferAmount)?;
                let (listing_id, _) = Self::find_listing_by_token(&env, token_id)?;
                let offer_key = DataKey::Offer(listing_id, buyer.clone());
                let offer = Offer {
                    buyer: buyer.clone(),
                    amount,
                    expiration_ledger: expiration,
                };
                env.storage().persistent().set(&offer_key, &offer);
                bump_offer(&env, listing_id, &buyer);
                events::offer_made(&env, listing_id, &buyer, amount);
            }

            bump_instance(&env);
            Ok(())
        }

        /// Accept a buyer's escrowed offer, re-checking it at accept time. Transfers the escrowed
        /// amount (minus royalty) to the seller and the royalty portion to the royalty recipient,
        /// in the listing's payment token, then transfers the NFT to the buyer. Only the original
        /// seller may accept.
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::NotInitialized`] if not initialized.
        /// Returns [`MarketplaceError::ListingNotFound`] if the listing does not exist.
        /// Returns [`MarketplaceError::ListingInactive`] if already sold or cancelled.
        /// Returns [`MarketplaceError::NotAuthorized`] if caller is not the seller.
        /// Returns [`MarketplaceError::OfferNotFound`] if `buyer` has no active offer on this listing.
        /// Returns [`MarketplaceError::SellerNotOwner`] if the seller no longer owns the NFT.
        pub fn accept_offer(
            env: Env,
            seller: Address,
            listing_id: u64,
            buyer: Address,
        ) -> Result<(), MarketplaceError> {
            Self::admin(&env)?;

            seller.require_auth();

            let mut listing: Listing = env
                .storage()
                .persistent()
                .get(&DataKey::Listing(listing_id))
                .ok_or(MarketplaceError::ListingNotFound)?;
            if !listing.active {
                return Err(MarketplaceError::ListingInactive);
            }
            if listing.seller != seller {
                return Err(MarketplaceError::NotAuthorized);
            }

            // Re-check the escrowed offer at accept time.
            let offer_key = DataKey::Offer(listing_id, buyer.clone());
            let offer: Offer = env
                .storage()
                .persistent()
                .get(&offer_key)
                .ok_or(MarketplaceError::OfferNotFound)?;
            if env.ledger().sequence() > offer.expiration_ledger {
                return Err(MarketplaceError::OfferExpired);
            }
            let amount = offer.amount;

            if !Self::seller_owns(&env, &listing) {
                return Err(MarketplaceError::SellerNotOwner);
            }

            Self::acquire_lock(&env)?;

            // Checks-effects-interactions: mark inactive and clear the offer before external calls.
            listing.active = false;
            env.storage()
                .persistent()
                .set(&DataKey::Listing(listing_id), &listing);
            env.storage().persistent().remove(&offer_key);
            Self::decrement_listing_count(&env);
            bump_instance(&env);

            // The escrowed funds are paid out by the marketplace itself.
            Self::settle_sale(
                &env,
                &listing.payment_token,
                &env.current_contract_address(),
                &listing.seller,
                &buyer,
                &listing.nft_contract,
                listing.token_id,
                amount,
            );

            Self::release_lock(&env);
            events::offer_accepted(&env, listing_id, &buyer, amount);
            Ok(())
        }

        /// Cancel an unaccepted offer (bid), refunding the full escrowed amount to the bidder
        /// in the listing's payment token (issue #1477).
        ///
        /// The refund transfer happens before the offer record is deleted, so the escrow
        /// entry only disappears once the tokens are back with the bidder; if the transfer
        /// fails the whole call reverts and the offer stays intact. Emits `bid_cancelled`
        /// with a [`BidCancelled`] payload (bidder and refunded amount) as well as the
        /// existing `offer_cancelled` event.
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::NotInitialized`] if not initialized.
        /// Returns [`MarketplaceError::ListingNotFound`] if the listing does not exist.
        /// Returns [`MarketplaceError::OfferNotFound`] if `buyer` has no active offer on this listing.
        pub fn cancel_offer(
            env: Env,
            buyer: Address,
            listing_id: u64,
        ) -> Result<(), MarketplaceError> {
            if !env.storage().instance().has(&DataKey::Admin) {
                return Err(MarketplaceError::NotInitialized);
            }

            buyer.require_auth();

            let listing: Listing = env
                .storage()
                .persistent()
                .get(&DataKey::Listing(listing_id))
                .ok_or(MarketplaceError::ListingNotFound)?;

            let offer_key = DataKey::Offer(listing_id, buyer.clone());
            let offer: Offer = env
                .storage()
                .persistent()
                .get(&offer_key)
                .ok_or(MarketplaceError::OfferNotFound)?;

            // Return the escrowed tokens first, then clear the offer record.
            token::Client::new(&env, &listing.payment_token).transfer(
                &env.current_contract_address(),
                &buyer,
                &offer.amount,
            );
            env.storage().persistent().remove(&offer_key);
            bump_instance(&env);

            events::offer_cancelled(&env, listing_id, &buyer);
            events::bid_cancelled(&env, listing_id, &buyer, offer.amount);
            events::offer_cancelled_audit(
                &env,
                listing_id,
                &buyer,
                &listing.nft_contract,
            );
            Ok(())
        }

        /// Permissionlessly expire an offer whose `expiration_ledger` has passed, refunding
        /// the escrowed amount to the buyer in the listing's payment token. Anyone may call
        /// this once the offer has expired.
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::NotInitialized`] if not initialized.
        /// Returns [`MarketplaceError::ListingNotFound`] if the listing does not exist.
        /// Returns [`MarketplaceError::OfferNotFound`] if `buyer` has no active offer on this listing.
        /// Returns [`MarketplaceError::OfferNotExpired`] if the offer has not yet expired.
        pub fn expire_offer(
            env: Env,
            listing_id: u64,
            buyer: Address,
        ) -> Result<(), MarketplaceError> {
            if !env.storage().instance().has(&DataKey::Admin) {
                return Err(MarketplaceError::NotInitialized);
            }

            let listing: Listing = env
                .storage()
                .persistent()
                .get(&DataKey::Listing(listing_id))
                .ok_or(MarketplaceError::ListingNotFound)?;

            let offer_key = DataKey::Offer(listing_id, buyer.clone());
            let offer: Offer = env
                .storage()
                .persistent()
                .get(&offer_key)
                .ok_or(MarketplaceError::OfferNotFound)?;
            if env.ledger().sequence() <= offer.expiration_ledger {
                return Err(MarketplaceError::OfferNotExpired);
            }

            // Clear the offer before transferring.
            env.storage().persistent().remove(&offer_key);
            bump_instance(&env);

            token::Client::new(&env, &listing.payment_token).transfer(
                &env.current_contract_address(),
                &buyer,
                &offer.amount,
            );

            events::offer_expired(&env, listing_id, &buyer, offer.amount);
            Ok(())
        }

        /// Refund escrowed offers from `buyers` on a listing that is no longer active
        /// (cancelled, swept, invalidated or sold). Permissionless: anyone may trigger the
        /// refund, and funds always go back to the buyer who made the offer, so buyers do not
        /// need to notice the listing closed and call `cancel_offer` themselves.
        ///
        /// Buyers without an offer on the listing are skipped. Emits `offer_refunded` for each
        /// refunded offer and returns the number of offers refunded.
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::NotInitialized`] if not initialized.
        /// Returns [`MarketplaceError::EmptyBatch`] if `buyers` is empty.
        /// Returns [`MarketplaceError::BatchTooLarge`] if `buyers` exceeds [`MAX_BATCH_SIZE`].
        /// Returns [`MarketplaceError::ListingNotFound`] if the listing does not exist.
        /// Returns [`MarketplaceError::ListingStillActive`] if the listing is still open.
        pub fn sweep_offers(
            env: Env,
            listing_id: u64,
            buyers: Vec<Address>,
        ) -> Result<u32, MarketplaceError> {
            if !env.storage().instance().has(&DataKey::Admin) {
                return Err(MarketplaceError::NotInitialized);
            }
            Self::check_batch_len(buyers.len())?;

            let listing: Listing = env
                .storage()
                .persistent()
                .get(&DataKey::Listing(listing_id))
                .ok_or(MarketplaceError::ListingNotFound)?;
            if listing.active {
                return Err(MarketplaceError::ListingStillActive);
            }

            Self::acquire_lock(&env)?;

            let tok = token::Client::new(&env, &listing.payment_token);
            let mut refunded: u32 = 0;
            for buyer in buyers.iter() {
                let offer_key = DataKey::Offer(listing_id, buyer.clone());
                let Some(offer) = env.storage().persistent().get::<_, Offer>(&offer_key) else {
                    continue;
                };

                // Clear the offer before transferring so a duplicate buyer in `buyers`
                // cannot be refunded twice.
                env.storage().persistent().remove(&offer_key);
                tok.transfer(&env.current_contract_address(), &buyer, &offer.amount);

                events::offer_refunded(&env, listing_id, &buyer, offer.amount);
                refunded = refunded.saturating_add(1);
            }

            Self::release_lock(&env);
            bump_instance(&env);
            Ok(refunded)
        }

        // -----------------------------------------------------------------
        // Collection offers
        // -----------------------------------------------------------------

        /// Escrow a collection-wide floor offer: `buyer` commits to pay `amount` for ANY token of
        /// `nft_contract`. Any holder of such a token may accept it via `accept_collection_offer`
        /// until `expires_at` (a ledger sequence). The buyer may cancel at any time — including
        /// after expiry — to recover the escrowed funds.
        ///
        /// Returns the new collection offer ID.
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::NotInitialized`] if not initialized.
        /// Returns [`MarketplaceError::InvalidOfferAmount`] if `amount <= 0`.
        /// Returns [`MarketplaceError::InvalidExpiry`] if `expires_at` is not in the future.
        pub fn make_collection_offer(
            env: Env,
            buyer: Address,
            nft_contract: Address,
            amount: i128,
            expires_at: u32,
        ) -> Result<u64, MarketplaceError> {
            let payment_token: Address = env
                .storage()
                .instance()
                .get(&DataKey::PaymentToken)
                .ok_or(MarketplaceError::NotInitialized)?;

            buyer.require_auth();

            let listing: Listing = env
                .storage()
                .persistent()
                .get(&DataKey::Listing(listing_id))
                .ok_or(MarketplaceError::ListingNotFound)?;
            if !listing.active {
                return Err(MarketplaceError::ListingInactive);
            }
            let current_price = Self::current_price(&env, listing_id, &listing)?;
            if amount <= 0 || amount >= current_price {
            if amount <= 0 {
                return Err(MarketplaceError::InvalidOfferAmount);
            }
            if expires_at <= env.ledger().sequence() {
                return Err(MarketplaceError::InvalidExpiry);
            }

            buyer.require_auth();

            let id: u64 = env
                .storage()
                .instance()
                .get(&DataKey::NextCollectionOfferId)
                .unwrap_or(0);

            token::Client::new(&env, &payment_token).transfer(
                &buyer,
                &env.current_contract_address(),
                &amount,
            );

            let offer = CollectionOffer {
                buyer: buyer.clone(),
                nft_contract: nft_contract.clone(),
                amount,
                expires_at,
            };
            env.storage()
                .persistent()
                .set(&DataKey::CollectionOffer(id), &offer);
            env.storage()
                .instance()
                .set(&DataKey::NextCollectionOfferId, &id.saturating_add(1));
            bump_collection_offer(&env, id);
            bump_instance(&env);

            events::collection_offer_made(&env, id, &buyer, &nft_contract, amount);
            Ok(id)
        }

        /// Accept a buyer's escrowed offer, re-checking it at accept time. Splits the escrowed
        /// amount between creator royalty, platform fee, and seller (exact remainder), then
        /// transfers the NFT to the buyer. Only the original seller may accept.
        /// Accept a collection floor offer by selling `token_id` of the offer's collection.
        ///
        /// `seller` must own `token_id` and must have approved this marketplace as a spender on
        /// the NFT contract. The escrowed amount (minus royalty) goes to the seller, the royalty
        /// portion to the royalty recipient(s), and the NFT is transferred to the offer's buyer.
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::NotInitialized`] if not initialized.
        /// Returns [`MarketplaceError::CollectionOfferNotFound`] if the offer does not exist
        /// (never made, already accepted, or cancelled).
        /// Returns [`MarketplaceError::CollectionOfferExpired`] if the offer's expiry has passed.
        /// Returns [`MarketplaceError::NotAuthorized`] if `seller` is the offer's buyer.
        pub fn accept_collection_offer(
            env: Env,
            seller: Address,
            offer_id: u64,
            token_id: u32,
        ) -> Result<(), MarketplaceError> {
            let payment_token: Address = env
                .storage()
                .instance()
                .get(&DataKey::PaymentToken)
                .ok_or(MarketplaceError::NotInitialized)?;

            seller.require_auth();

            let key = DataKey::CollectionOffer(offer_id);
            let offer: CollectionOffer = env
                .storage()
                .persistent()
                .get(&key)
                .ok_or(MarketplaceError::CollectionOfferNotFound)?;
            if env.ledger().sequence() > offer.expires_at {
                return Err(MarketplaceError::CollectionOfferExpired);
            }
            if offer.buyer == seller {
                return Err(MarketplaceError::NotAuthorized);
            }

            // Checks-effects-interactions: clear the offer before external calls.
            env.storage().persistent().remove(&key);
            bump_instance(&env);

            let split = Self::compute_sale_split(&env, &listing, amount)?;
            Self::disburse(
                &env,
                &payment_token,
                &env.current_contract_address(),
                &listing.seller,
                &split,
            );
            events::sale_split(&env, listing_id, &split);

            // Transfer the NFT from seller to buyer.
            NftClient::new(&env, &listing.nft_contract).transfer_from(
                &env.current_contract_address(),
                &listing.seller,
                &buyer,
                &listing.token_id,
            Self::settle_sale(
                &env,
                &payment_token,
                &env.current_contract_address(),
                &seller,
                &offer.buyer,
                &offer.nft_contract,
                token_id,
                offer.amount,
            );

            events::collection_offer_accepted(&env, offer_id, &seller, token_id, offer.amount);
            Ok(())
        }

        /// Cancel a collection floor offer, refunding the escrowed amount to the buyer. Allowed
        /// at any time, including after expiry, so escrowed funds can never be trapped.
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::NotInitialized`] if not initialized.
        /// Returns [`MarketplaceError::CollectionOfferNotFound`] if the offer does not exist.
        /// Returns [`MarketplaceError::NotAuthorized`] if `buyer` did not make the offer.
        pub fn cancel_collection_offer(
            env: Env,
            buyer: Address,
            offer_id: u64,
        ) -> Result<(), MarketplaceError> {
            let payment_token: Address = env
                .storage()
                .instance()
                .get(&DataKey::PaymentToken)
                .ok_or(MarketplaceError::NotInitialized)?;

            buyer.require_auth();

            let key = DataKey::CollectionOffer(offer_id);
            let offer: CollectionOffer = env
                .storage()
                .persistent()
                .get(&key)
                .ok_or(MarketplaceError::CollectionOfferNotFound)?;
            if offer.buyer != buyer {
                return Err(MarketplaceError::NotAuthorized);
            }

            env.storage().persistent().remove(&key);
            bump_instance(&env);

            token::Client::new(&env, &payment_token).transfer(
                &env.current_contract_address(),
                &buyer,
                &offer.amount,
            );

            events::collection_offer_cancelled(&env, offer_id, &buyer);
            events::offer_cancelled_audit(&env, offer_id, &buyer, &offer.nft_contract);
            Ok(())
        }

        /// Return a collection floor offer, or `None` if it does not exist.
        pub fn get_collection_offer(env: Env, offer_id: u64) -> Option<CollectionOffer> {
            env.storage()
                .persistent()
                .get(&DataKey::CollectionOffer(offer_id))
        }

        /// Set (or clear, with an empty `splits`) the marketplace-wide multi-recipient royalty
        /// split. Each entry is `(recipient, bps)`; the entries' basis points sum to the total
        /// marketplace royalty. When set, it supersedes the single `royalty_bps`/
        /// `royalty_recipient` configured at `initialize`. A royalty reported by the NFT
        /// contract's `royalty_info` still takes priority over both.
        ///
        /// # Errors
        ///
        /// Returns [`MarketplaceError::NotInitialized`] if not initialized.
        /// Returns [`MarketplaceError::NotAuthorized`] if `admin` is not the marketplace admin.
        /// Returns [`MarketplaceError::InvalidRoyalty`] if there are more than
        /// [`MAX_ROYALTY_RECIPIENTS`] entries, any entry has `0` bps, or the total exceeds 10 000.
        pub fn set_royalty_splits(
            env: Env,
            admin: Address,
            splits: Vec<(Address, u32)>,
        ) -> Result<(), MarketplaceError> {
            let stored_admin: Address = env
                .storage()
                .instance()
                .get(&DataKey::Admin)
                .ok_or(MarketplaceError::NotInitialized)?;
            if admin != stored_admin {
                return Err(MarketplaceError::NotAuthorized);
            }

            admin.require_auth();

            if splits.len() > MAX_ROYALTY_RECIPIENTS {
                return Err(MarketplaceError::InvalidRoyalty);
            }
            let mut total_bps: u32 = 0;
            for (_, bps) in splits.iter() {
                if bps == 0 {
                    return Err(MarketplaceError::InvalidRoyalty);
                }
                total_bps = total_bps
                    .checked_add(bps)
                    .ok_or(MarketplaceError::InvalidRoyalty)?;
            }
            if total_bps > 10_000 {
                return Err(MarketplaceError::InvalidRoyalty);
            }

            if splits.is_empty() {
                env.storage().instance().remove(&DataKey::RoyaltySplits);
            } else {
                env.storage()
                    .instance()
                    .set(&DataKey::RoyaltySplits, &splits);
            }
            bump_instance(&env);

            events::royalty_splits_set(&env, &admin, total_bps);
            Ok(())
        }

        /// Return the marketplace-wide royalty split, or an empty vector if none is set.
        pub fn get_royalty_splits(env: Env) -> Vec<(Address, u32)> {
            env.storage()
                .instance()
                .get(&DataKey::RoyaltySplits)
                .unwrap_or_else(|| Vec::new(&env))
        }

        /// Return listing details, or `None` if not found.
        pub fn get_listing(env: Env, listing_id: u64) -> Option<Listing> {
            env.storage()
                .persistent()
                .get(&DataKey::Listing(listing_id))
        }

        /// Return the number of currently active listings (issue #1625).
        ///
        /// The count is maintained incrementally: it increases whenever a listing is
        /// created (`list`, `list_with_expiry`, `list_with_expiration`, `list_dutch`,
        /// `list_batch`) and decreases whenever an active listing is closed by a sale
        /// (`buy`, `buy_listing`, `buy_batch`, `accept_offer`), a cancellation
        /// (`cancel`, `cancel_batch`), an expiry sweep (`sweep_expired`), or
        /// invalidation (`invalidate_listing`). It lets UIs show a pagination total
        /// without loading every listing.
        pub fn get_listing_count(env: Env) -> u64 {
            env.storage()
                .instance()
                .get(&DataKey::ListingCount)
                .unwrap_or(0)
        }

        /// Return the escrowed offer from `buyer` on `listing_id`, or `None` if none exists.
        pub fn get_offer(env: Env, listing_id: u64, buyer: Address) -> Option<Offer> {
            env.storage()
                .persistent()
                .get(&DataKey::Offer(listing_id, buyer))
        }

        /// Enumerate active listings, paginated by listing ID.
        ///
        /// `cursor` is the listing ID to resume scanning from (pass `0` to start from the
        /// beginning). `limit` is the maximum number of active listings to return and is
        /// capped at [`MAX_LISTINGS_PAGE_SIZE`] (a `limit` of `0` is treated as `1`).
        ///
        /// Ghost listings — active listings whose seller no longer owns the NFT — are
        /// filtered out.
        ///
        /// Returns a page of matching listings together with a `next_cursor` to pass to
        /// the following call, or `next_cursor: None` once the end of the listing range
        /// has been reached.
        pub fn get_active_listings(env: Env, cursor: u64, limit: u32) -> ListingPage {
            let capped_limit = limit.clamp(1, MAX_LISTINGS_PAGE_SIZE);
            let next_id: u64 = env
                .storage()
                .instance()
                .get(&DataKey::NextListingId)
                .unwrap_or(0);

            let mut listings = Vec::new(&env);
            let mut id = cursor;
            let mut next_cursor = None;

            while id < next_id {
                if listings.len() >= capped_limit {
                    next_cursor = Some(id);
                    break;
                }

                if let Some(listing) = env
                    .storage()
                    .persistent()
                    .get::<_, Listing>(&DataKey::Listing(id))
                    && listing.active
                    && Self::seller_owns(&env, &listing)
                {
                    listings.push_back(ListingEntry { id, listing });
                }

                id = id.saturating_add(1);
            }

            ListingPage {
                listings,
                next_cursor,
            }
        }

        /// Price `buy` charges right now: the decayed Dutch auction price if the listing
        /// is one, otherwise the fixed listing price.
        fn current_price(
            env: &Env,
            listing_id: u64,
            listing: &Listing,
        ) -> Result<i128, MarketplaceError> {
            match env
                .storage()
                .persistent()
                .get::<_, DutchAuction>(&DataKey::DutchAuction(listing_id))
            {
                Some(auction) => dutch_auction_price(&auction, env.ledger().timestamp()),
                None => Ok(listing.price),
            }
        }

        /// Resolve the royalty amount and recipient for a token sale.
        ///
        /// Priority order:
        /// 1. Per-token/collection royalty from the NFT contract (`royalty_info`), if set.
        /// 2. Marketplace-wide royalty (from initialize).
        ///
        /// A zero royalty from either source is valid and results in no creator payout.
        // -----------------------------------------------------------------
        // Internal helpers
        // -----------------------------------------------------------------

        fn admin(env: &Env) -> Result<Address, MarketplaceError> {
            env.storage()
                .instance()
                .get(&DataKey::Admin)
                .ok_or(MarketplaceError::NotInitialized)
        }

        /// Increment the active-listing counter, saturating at `u64::MAX`.
        fn increment_listing_count(env: &Env) {
            let count: u64 = env
                .storage()
                .instance()
                .get(&DataKey::ListingCount)
                .unwrap_or(0);
            env.storage()
                .instance()
                .set(&DataKey::ListingCount, &count.saturating_add(1));
        }

        /// Decrement the active-listing counter, guarding against underflow.
        fn decrement_listing_count(env: &Env) {
            let count: u64 = env
                .storage()
                .instance()
                .get(&DataKey::ListingCount)
                .unwrap_or(0);
            env.storage()
                .instance()
                .set(&DataKey::ListingCount, &count.saturating_sub(1));
        }

        fn royalty_config(env: &Env) -> Result<(u32, Address), MarketplaceError> {
            let royalty_recipient: Address = env
                .storage()
                .instance()
                .get(&DataKey::RoyaltyRecipient)
                .ok_or(MarketplaceError::NotInitialized)?;
            let royalty_bps: u32 = env
                .storage()
                .instance()
                .get(&DataKey::RoyaltyBps)
                .unwrap_or(0);
            Ok((royalty_bps, royalty_recipient))
        }

        /// Compute the fee-discount basis points for `user` based on their staked balance
        /// in the configured staking contract. Returns `0` if no staking contract is set or
        /// the user's balance is below the first tier.
        fn fee_discount_bps(env: &Env, user: &Address) -> u32 {
            let Some(staking) = env
                .storage()
                .instance()
                .get::<_, Address>(&DataKey::StakingContract)
            else {
                return 0;
            };

            let balance = match StakingClient::new(env, &staking).try_staked_balance(user) {
                Ok(Ok(b)) => b,
                _ => return 0,
            };

            if balance >= STAKING_TIER_3_THRESHOLD {
                STAKING_TIER_3_DISCOUNT_BPS
            } else if balance >= STAKING_TIER_2_THRESHOLD {
                STAKING_TIER_2_DISCOUNT_BPS
            } else if balance >= STAKING_TIER_1_THRESHOLD {
                STAKING_TIER_1_DISCOUNT_BPS
            } else {
                0
            }
        }

        /// Return the highest current offer amount on `listing_id`, scanning the known
        /// offer keys. Returns `None` if no offers exist.
        fn highest_offer(env: &Env, listing_id: u64) -> Option<i128> {
            // The contract does not maintain a per-listing offer index, so the highest
            // offer is tracked via the `HighestOffer` key updated on each `make_offer`.
            env.storage()
                .persistent()
                .get(&DataKey::HighestOffer(listing_id))
        }

        /// Compute the minimum acceptable counter-offer amount given the current highest
        /// offer and the required increment in basis points.
        fn min_counter_offer_amount(
            highest: i128,
            min_bps: u32,
        ) -> Result<i128, MarketplaceError> {
            let numerator = highest
                .checked_mul(i128::from(10_000u32) + i128::from(min_bps))
                .ok_or(MarketplaceError::InvalidOfferAmount)?;
            let min_required = numerator
                .checked_div(10_000)
                .ok_or(MarketplaceError::InvalidOfferAmount)?;
            Ok(min_required)
        }

        /// Whether `listing` can no longer be bought: its ledger-sequence expiry has passed,
        /// or `env.ledger().timestamp() > listing.expiration` (issue #1479).
        fn listing_expired(env: &Env, listing: &Listing) -> bool {
            let by_sequence = listing
                .expires_at
                .is_some_and(|expires_at| env.ledger().sequence() > expires_at);
            let by_timestamp = listing
                .expiration
                .is_some_and(|expiration| env.ledger().timestamp() > expiration);
            by_sequence || by_timestamp
        }

        /// Find the active listing for `token_id` (the most recent one) together with its ID.
        /// Used by batch offer creation where callers reference tokens rather than listing IDs.
        fn find_listing_by_token(
            env: &Env,
            token_id: u32,
        ) -> Result<(u64, Listing), MarketplaceError> {
            let next_id: u64 = env
                .storage()
                .instance()
                .get(&DataKey::NextListingId)
                .unwrap_or(0);
            let mut found: Option<(u64, Listing)> = None;
            let mut id = 0u64;
            while id < next_id {
                if let Some(listing) = env
                    .storage()
                    .persistent()
                    .get::<_, Listing>(&DataKey::Listing(id))
                    && listing.token_id == token_id
                    && listing.active
                {
                    found = Some((id, listing));
                }
                id = id.saturating_add(1);
            }
            found.ok_or(MarketplaceError::ListingNotFound)
        }

        fn write_token_allowed(env: &Env, token: &Address, allowed: bool) {
            let key = DataKey::AllowedToken(token.clone());
            if allowed {
                env.storage().persistent().set(&key, &true);
                env.storage().persistent().extend_ttl(
                    &key,
                    LEDGER_LIFETIME_THRESHOLD,
                    LEDGER_BUMP_AMOUNT,
                );
            } else {
                env.storage().persistent().remove(&key);
            }
        }

        fn check_batch_len(len: u32) -> Result<(), MarketplaceError> {
            if len == 0 {
                return Err(MarketplaceError::EmptyBatch);
            }
            if len > MAX_BATCH_SIZE {
                return Err(MarketplaceError::BatchTooLarge);
            }
            Ok(())
        }

        /// Take the reentrancy guard. Soroban's host already rejects re-entry into the
        /// same contract; this is defence in depth for flows that move tokens and NFTs
        /// through external contracts. If the call later fails, the host reverts the
        /// storage write, so the guard can never stay stuck.
        fn acquire_lock(env: &Env) -> Result<(), MarketplaceError> {
            if env.storage().instance().has(&DataKey::Locked) {
                return Err(MarketplaceError::Reentrant);
            }
            env.storage().instance().set(&DataKey::Locked, &true);
            Ok(())
        }

        fn release_lock(env: &Env) {
            env.storage().instance().remove(&DataKey::Locked);
        }

        /// Whether the listing's seller still owns the listed NFT. A failing or
        /// panicking `owner_of` (e.g. the token was burned) counts as "not owned".
        fn seller_owns(env: &Env, listing: &Listing) -> bool {
            matches!(
                NftClient::new(env, &listing.nft_contract).try_owner_of(&listing.token_id),
                Ok(Ok(owner)) if owner == listing.seller
            )
        }

        /// Resolve the royalty payments for a token sale as `(recipient, amount)` pairs.
        ///
        /// Priority order:
        /// 1. Per-token/collection royalty from the NFT contract (`royalty_info`), if set.
        /// 2. Marketplace-wide multi-recipient split (`set_royalty_splits`), if set.
        /// 3. Marketplace-wide single royalty (from initialize).
        ///
        /// Each split share is floored independently; rounding dust stays with the seller.
        fn resolve_royalty(
            env: &Env,
            nft_contract: &Address,
            token_id: u32,
            sale_price: i128,
        ) -> Result<(i128, Address), MarketplaceError> {
            if let Some(nft_royalty) =
                NftClient::new(env, nft_contract).royalty_info(&token_id, &sale_price)
            {
                if nft_royalty.amount < 0 {
                    return Err(MarketplaceError::InvalidRoyalty);
                }
                return Ok((nft_royalty.amount, nft_royalty.recipient));
            }
            let royalty_bps: u32 = env
                .storage()
                .instance()
                .get(&DataKey::RoyaltyBps)
                .unwrap_or(0);
            let royalty_recipient: Address = env
                .storage()
                .instance()
                .get(&DataKey::RoyaltyRecipient)
                .ok_or(MarketplaceError::NotInitialized)?;
            Ok((bps_of(sale_price, royalty_bps)?, royalty_recipient))
        }

        /// Split `sale_price` into creator royalty, platform fee, and seller remainder.
        ///
        /// Royalty and fee are rounded down; the seller receives exactly
        /// `sale_price - creator_royalty - platform_fee`, so the three parts always sum
        /// to `sale_price`.
        fn compute_sale_split(
            env: &Env,
            listing: &Listing,
            sale_price: i128,
        ) -> Result<SaleSplit, MarketplaceError> {
            Self::compute_sale_split_for(
                env,
                &listing.nft_contract,
                listing.token_id,
                sale_price,
            )
        }

        /// Shared settlement calculation used by every purchase path (`buy`,
        /// `buy_bundle`, `accept_offer`, `accept_collection_offer`): creator
        /// royalty, platform fee, and the seller remainder.
        fn compute_sale_split_for(
            env: &Env,
            nft_contract: &Address,
            token_id: u32,
            sale_price: i128,
        ) -> Result<SaleSplit, MarketplaceError> {
            let (creator_royalty, creator) =
                Self::resolve_royalty(env, nft_contract, token_id, sale_price)?;

            let platform: Option<Address> =
                env.storage().instance().get(&DataKey::PlatformFeeRecipient);
            let platform_fee = match platform {
                Some(_) => {
                    let fee_bps: u32 = env
                        .storage()
                        .instance()
                        .get(&DataKey::PlatformFeeBps)
                        .unwrap_or(0);
                    bps_of(sale_price, fee_bps)?
                }
                None => 0,
            };

            let seller_amount = sale_price
                .checked_sub(creator_royalty)
                .and_then(|v| v.checked_sub(platform_fee))
                .ok_or(MarketplaceError::ArithmeticOverflow)?;
            if seller_amount < 0 {
                return Err(MarketplaceError::PayoutExceedsPrice);
            }

            Ok(SaleSplit {
                sale_price,
                creator_royalty,
                creator,
                platform_fee,
                platform,
                seller_amount,
            })
        }

        /// Pay out a computed split from `payer`. Runs inside the calling transaction, so
        /// any failed transfer reverts the whole sale.
        fn disburse(
            env: &Env,
            payment_token: &Address,
            payer: &Address,
            seller: &Address,
            split: &SaleSplit,
        ) {
            let tok = token::Client::new(env, payment_token);
            if split.seller_amount > 0 {
                tok.transfer(payer, seller, &split.seller_amount);
            }
            if split.creator_royalty > 0 {
                tok.transfer(payer, &split.creator, &split.creator_royalty);
            }
            if let Some(platform) = &split.platform
                && split.platform_fee > 0
            {
                tok.transfer(payer, platform, &split.platform_fee);
            }
            discount_bps: u32,
        ) -> Vec<(Address, i128)> {
            let mut payments = Vec::new(env);
            if let Some(nft_royalty) = NftClient::new(env, nft_contract)
                .royalty_info(&token_id, &sale_price)
            {
                payments.push_back((nft_royalty.recipient, nft_royalty.amount));
                return payments;
            }

            let splits: Vec<(Address, u32)> = match env
                .storage()
                .instance()
                .get::<_, Vec<(Address, u32)>>(&DataKey::RoyaltySplits)
            {
                Some(splits) if !splits.is_empty() => splits,
                _ => {
                    let bps: u32 = env
                        .storage()
                        .instance()
                        .get(&DataKey::RoyaltyBps)
                        .unwrap_or(0);
                    let mut single = Vec::new(env);
                    if let Some(recipient) = env
                        .storage()
                        .instance()
                        .get::<_, Address>(&DataKey::RoyaltyRecipient)
                    {
                        single.push_back((recipient, bps));
                    }
                    single
                }
            };

            for (recipient, bps) in splits.iter() {
                // Apply the staker fee discount to the marketplace royalty share.
                let effective_bps = if discount_bps > 0 {
                    #[allow(clippy::arithmetic_side_effects)]
                    let reduced = bps.saturating_sub(bps.saturating_mul(discount_bps) / 10_000);
                    reduced
                } else {
                    bps
                };
                // Floor-rounded via the audited fixed-point primitive; rounding dust
                // stays with the seller.
                let amount =
                    soroban_common::math::mul_div(sale_price, i128::from(effective_bps), 10_000)
                        .unwrap_or(0);
                payments.push_back((recipient, amount));
            }
            payments
        }

        /// Pay `price` from `payer` — the seller's share to `seller` and royalties to their
        /// recipients — then transfer `token_id` of `nft_contract` from `seller` to `nft_recipient`.
        ///
        /// Delegates the fee/royalty math to [`Self::compute_sale_split_for`] so every
        /// purchase path shares one settlement calculation.
        #[allow(clippy::too_many_arguments)]
        fn settle_sale(
            env: &Env,
            payment_token: &Address,
            payer: &Address,
            seller: &Address,
            nft_recipient: &Address,
            nft_contract: &Address,
            token_id: u32,
            price: i128,
        ) {
            let split = Self::compute_sale_split_for(env, nft_contract, token_id, price)
                .unwrap_or_else(|_| SaleSplit {
                    sale_price: price,
                    creator_royalty: 0,
                    creator: seller.clone(),
                    platform_fee: 0,
                    platform: None,
                    seller_amount: price,
                });
            Self::disburse(env, payment_token, payer, seller, &split);

            // Transfer the NFT from seller to the buyer.
            NftClient::new(env, nft_contract).transfer_from(
                &env.current_contract_address(),
                seller,
                nft_recipient,
                &token_id,
            );
        }
    }
}

#[cfg(test)]
mod test;

#[cfg(test)]
mod prop_test;

#[cfg(test)]
mod expiry_bid_refund_test;
