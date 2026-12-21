# Marketplace Guide

This guide covers the marketplace features supported by the contracts: listing types, offer flows, platform fees, and creator royalty distribution.

## Listing Types

The marketplace supports four listing types. Each listing is created by a seller and can be purchased by any buyer while active.

### Fixed-Price Listings

A fixed-price listing sells a single token (or a bundle, see below) at a constant price.

- **Price**: set at listing creation and does not change.
- **Purchase**: a buyer pays the full price in one transaction.
- **Cancellation**: the seller may cancel the listing at any time before it is sold.
- **Expiry**: listings may optionally carry an expiry timestamp; expired listings can no longer be purchased.

### Dutch Auctions

A Dutch auction is a fixed-price listing whose price decreases over time until it reaches a floor.

- **Start price**: the price at the moment the listing is created.
- **End price**: the minimum price the listing will reach (the floor).
- **Duration**: the time window over which the price decays from start to end.
- **Price decay**: the price decreases linearly from `startPrice` to `endPrice` over `duration`. At any time `t` after listing creation, the current price is:

  ```
  price(t) = startPrice - (startPrice - endPrice) * min(t, duration) / duration
  ```

- **Purchase**: a buyer pays the current price at the time of purchase. Once `duration` has elapsed, the price remains at `endPrice` until the listing is sold or cancelled.
- **Cancellation**: the seller may cancel a Dutch auction at any time before it is sold.

### Bundles

A bundle listing sells multiple tokens together as a single unit.

- **Contents**: a bundle references a list of token IDs owned by the seller.
- **Price**: a single price (fixed or Dutch) applies to the whole bundle.
- **Atomicity**: a bundle purchase transfers all tokens in the bundle in one transaction. If any token cannot be transferred, the entire purchase fails.
- **Ownership**: the seller must own every token in the bundle at listing creation and at purchase time. If the seller transfers a token out of the bundle before it is sold, the bundle can no longer be purchased and should be cancelled.

### Collections

A collection listing sells multiple tokens from the same collection, either individually or as a group.

- **Collection**: identified by the collection's contract address.
- **Scope**: a collection listing may target specific token IDs or the seller's entire balance within the collection.
- **Price**: pricing follows the same fixed-price or Dutch auction rules described above.
- **Purchase**: buyers purchase the listed tokens according to the listing's scope. As with bundles, transfers are atomic.

## Offer Flows

In addition to direct purchases, buyers can make offers on listings and on collections.

### Item Offers

An item offer is a buyer's proposal to purchase a specific listing (or token) at a price of the buyer's choosing.

1. **Create**: the buyer submits an offer with a price and an optional expiry. The offer amount is escrowed by the marketplace for the duration of the offer.
2. **Accept**: the seller accepts the offer. The escrowed funds are transferred to the seller (minus fees and royalties), and the token is transferred to the buyer.
3. **Cancel**: the buyer may cancel an open offer at any time before it is accepted, reclaiming the escrowed funds.
4. **Expiry**: an expired offer can no longer be accepted and its funds can be reclaimed by the buyer.
5. **Counter**: sellers may respond to an offer by creating a counter-offer, which follows the same flow from the seller's side.

Only one offer per buyer per listing is active at a time; creating a new offer replaces the previous one.

### Collection Offers

A collection offer is a buyer's proposal to purchase any token from a collection at a specified price.

1. **Create**: the buyer submits an offer targeting a collection address, with a price and optional expiry. The offer amount is escrowed.
2. **Accept**: any holder of a token in the collection may accept the offer. The accepting holder transfers the token to the buyer and receives the escrowed funds (minus fees and royalties).
3. **Cancel**: the buyer may cancel an open collection offer at any time before it is accepted.
4. **Expiry**: expired collection offers can no longer be accepted and their funds can be reclaimed.

Collection offers apply to any token in the collection that the accepting holder owns, unless the offer specifies a restricted set of token IDs.

## Platform Fees

The marketplace charges a platform fee on every completed sale, whether the sale is a direct purchase, an accepted item offer, or an accepted collection offer.

- **Fee rate**: the platform fee is a percentage of the sale price, configured by the marketplace administrator.
- **Deduction**: the fee is deducted from the sale proceeds before royalties are paid.
- **Recipient**: fees are sent to the marketplace fee recipient address.
- **Updates**: the fee rate may be updated by the administrator; changes apply only to sales completed after the update.

## Creator Royalties

Creators may configure royalty splits on their collections. Royalties are paid on every completed sale.

- **Configuration**: royalties are defined per collection as a list of recipients and basis-point shares. The total royalty percentage is capped by the marketplace.
- **Distribution**: on each sale, the royalty amount is calculated from the sale price and distributed to the configured recipients according to their shares.
- **Order of payment**: sale proceeds are split in the following order:
  1. Platform fee
  2. Creator royalties
  3. Seller proceeds (the remainder)
- **Rounding**: any rounding dust from royalty splits is retained by the seller.
- **No royalties configured**: if a collection has no royalty configuration, no royalty is deducted and the seller receives the full remainder after the platform fee.

## Summary of Sale Proceeds

For a sale at price `P`:

```
platformFee   = P * platformFeeBps / 10_000
royaltyTotal  = P * royaltyBps / 10_000
sellerProceeds = P - platformFee - royaltyTotal
```

Each royalty recipient receives `royaltyTotal * recipientShareBps / 10_000`.