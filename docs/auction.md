# Auction Contract Lifecycle

This document describes the lifecycle, settlement rules, and failure modes for both English and Dutch auctions in the Soroban auction contract.

## Table of Contents

- [English Auction](#english-auction)
  - [Initialization](#english-initialization)
  - [Bidding Phase](#bidding-phase)
  - [Settlement](#english-settlement)
  - [Withdrawals](#withdrawals)
  - [Cancellation](#cancellation)
- [Dutch Auction](#dutch-auction)
  - [Initialization](#dutch-initialization)
  - [Buying Phase](#buying-phase)
  - [Settlement](#dutch-settlement)
- [Failure Cases](#failure-cases)

---

## English Auction

An English auction is a traditional ascending-price auction where bidders compete by placing increasingly higher bids until a deadline, after which the highest bidder wins.

### English Initialization

The seller calls `start()` with the following parameters:

- `seller`: The address selling the item
- `token`: The token contract address used for payments
- `start_price`: Minimum opening bid amount
- `min_increment`: Absolute minimum increase between bids
- `deadline`: Ledger sequence when bidding ends
- `reserve_price` (optional): Minimum acceptable winning bid
- `extension_window`: Anti-sniping configuration (0 = default)
- `max_deadline`: Maximum ledger the deadline can be extended to
- `cancellation_grace_ledgers`: Window allowing cancellation after bids
- `cancellation_fee`: Compensation paid to top bidder on cancellation
- `buy_it_now_price` (optional): Price for instant settlement
- `nft_contract` / `token_id` (optional): NFT to escrow

**State after initialization:**
- Auction is `Active` with no bids
- If NFT parameters provided, NFT is transferred into contract custody
- `started` event emitted

### Bidding Phase

Bidders call `bid(bidder, amount)` or `bid_with_credit(bidder, total_bid)` to place bids.

**Bid validation rules:**

1. **First bid**: Must be `>= start_price`
2. **Subsequent bids**: Must exceed current highest bid by both:
   - Absolute minimum: `highest_bid + min_increment`
   - Percentage minimum: `highest_bid * 1.05` (5% increment)

**Immediate refund mechanism:**

When a new bid is accepted, the previous highest bidder is refunded immediately in the same transaction:
- If the transfer succeeds: `refund_sent` event emitted
- If the transfer fails (frozen account, etc.): Amount credited to pending balance, `refund_failed` event emitted

**Anti-sniping:**

A bid placed within 10 ledgers (default) of the deadline extends the deadline by 20 ledgers, capped at `max_deadline`. Custom windows can be configured via `extension_window`.

**Buy-it-now:**

If `buy_it_now_price` is set and a bid equals or exceeds it, the auction settles immediately:
- Bidder receives the NFT (if any)
- Seller receives the payment
- Auction marked as `Settled`
- Both `bid_placed` and `ended` events emitted

**Events during bidding:**
- `bid_placed(bidder, amount)`
- `outbid(previous_bidder, old_amount, new_amount)`
- `refund_sent(previous_bidder, amount)` or `refund_failed(previous_bidder, amount)`
- `AuctionExtended(auction_id, new_deadline)` (if anti-sniping triggered)
- `credit_applied(bidder, credit_used, transferred)` (for `bid_with_credit`)

### English Settlement

After the deadline passes, anyone calls `end()` to settle the auction.

**Settlement outcomes:**

#### 1. No bids placed
- NFT (if any) returned to seller
- `ended_no_bids()` event emitted
- Auction marked as `Settled`

#### 2. Reserve price not met
If `reserve_price` is set and `highest_bid < reserve_price`:
- Highest bidder refunded (or pending balance credited on failure)
- NFT (if any) returned to seller
- Item remains unsold
- `ended_reserve_not_met(bidder, bid, reserve)` event emitted
- Auction marked as `Settled`

#### 3. Successful sale
- Seller receives the winning bid amount
- Winner receives the NFT (if any)
- If NFT supports royalties and `royalty_info()` returns a valid royalty:
  - Royalty paid to creator
  - Seller receives `highest_bid - royalty_amount`
  - `royalty_paid(recipient, token_id, amount)` event emitted
- If seller payment fails: Amount credited to `SellerPending` storage, `seller_proceeds_queued` event emitted
- `ended(winner, amount)` event emitted
- Auction marked as `Settled`

**Settlement timing:**
- Must be called after `deadline` ledger
- Can be called by anyone (not restricted to seller or bidders)
- Settlement is atomic: either all transfers succeed or the auction remains unsettled

### Withdrawals

Outbid bidders and compensated bidders (from cancellations) can withdraw their pending refunds at any time.

**Withdrawal process:**

Call `withdraw(bidder)`:
1. Requires bidder's authorization
2. Transfers pending balance from contract to bidder
3. Removes pending balance entry
4. Emits `withdrawn(bidder, amount)` event
5. Emits `bid_withdrawn(bidder, amount)` event (issue #1579)

**Withdrawal errors:**
- `NothingToWithdraw` if pending balance is zero or doesn't exist

**Reusing credit:**

Instead of withdrawing, bidders can call `bid_with_credit(bidder, total_bid)` to apply their pending balance toward a new bid, reducing the required transfer amount.

### Cancellation

The seller can cancel the auction under specific conditions.

#### Cancellation State Machine

**Before any bids:**
- Seller calls `cancel(seller)` at any time
- NFT (if any) returned to seller
- No transfers required
- `cancelled(seller)` event emitted

**After bids, within grace window:**
- Grace window: `current_ledger <= start_ledger + cancellation_grace_ledgers`
- Seller must pay `cancellation_fee` to contract
- Top bidder credited: `highest_bid + cancellation_fee` to pending balance
- NFT (if any) returned to seller
- `cancelled_with_compensation` event emitted with full details
- `cancelled(seller)` event emitted

**After bids, outside grace window:**
- Returns `BidAlreadyPlaced` error
- Cancellation not allowed

**After settlement:**
- Returns `AlreadyEnded` error
- Terminal state, no cancellation possible

**Cancellation safety:**

If the seller cannot fund the `cancellation_fee`, the entire cancellation reverts. The top bidder is never credited unbacked funds.

---

## Dutch Auction

A Dutch auction is a descending-price auction where the price drops over time until a buyer accepts the current price.

### Dutch Initialization

The seller calls `start_dutch()` with:

- `seller`: The address selling the item
- `token`: The token contract address used for payments
- `start_price`: Initial high price
- `floor_price`: Minimum price (never goes below this)
- `start_ledger`: Ledger when price descent begins
- `duration_ledgers`: Time window for price descent
- `nft_contract` / `token_id` (optional): NFT to escrow

**Price formula:**

```
current_price = start_price - (start_price - floor_price) * (now - start_ledger) / duration_ledgers
```

Clamped to `floor_price` after `start_ledger + duration_ledgers`.

**State after initialization:**
- Dutch auction mode active
- NFT (if any) transferred into contract custody
- `dutch_started` event emitted

### Buying Phase

Buyers query `get_current_price()` to check the current price, then call `buy(buyer, max_price)`.

**Buy validation:**

1. Auction must not be sold or cancelled
2. Current ledger must be `>= start_ledger`
3. `max_price >= get_current_price()` (prevents overpaying due to price changes)

**Buy process:**

1. Auction immediately marked as `Settled` (atomic settlement)
2. Buyer pays `current_price` directly to seller
3. Buyer receives NFT (if any)
4. `dutch_bought(buyer, price)` event emitted

### Dutch Settlement

Dutch auctions settle instantly on the first successful `buy()` call. No separate settlement step is required.

**Settlement timing:**
- Occurs atomically within `buy()` transaction
- Payment and NFT transfer happen in same invocation

**Cancellation:**

Seller can call `cancel(seller)` before any buyer calls `buy()`:
- NFT (if any) returned to seller
- `cancelled(seller)` event emitted

After a successful buy, cancellation is not possible (auction is `Settled`).

---

## Failure Cases

### Payment Transfer Failures

**Outbid refund failure:**
- Immediate refund attempted when outbid
- If transfer fails (frozen account, deauthorized, etc.): Amount credited to pending balance
- Bidder can withdraw later via `withdraw()`
- New bid still accepted, auction progresses

**Reserve-not-met refund failure:**
- If reserve price not met, highest bidder refund attempted
- If transfer fails: Amount credited to pending balance
- Settlement completes, auction marked `Settled`

**Seller payment failure:**
- If seller cannot receive payment on settlement: Amount credited to `SellerPending` storage
- Seller can withdraw later via `withdraw_seller_proceeds()`
- Winner still receives NFT, settlement completes

### NFT Transfer Failures

If NFT transfer fails during settlement or cancellation, the transaction reverts entirely. Settlement or cancellation cannot complete until the NFT transfer succeeds.

### Arithmetic Overflow

All bid amounts, refunds, and price calculations use checked arithmetic. If any operation would overflow `i128`, the transaction returns `AuctionError::Overflow`.

### Deadline and Timing Issues

**Bidding after deadline:**
- Returns `AuctionEnded` error
- No state changes

**Ending before deadline:**
- Returns `AuctionNotEnded` error
- Auction remains active

**Dutch buy before start:**
- Returns `AuctionNotStarted` error
- Price descent hasn't begun yet

### Authorization Failures

**Unauthorized cancellation:**
- Returns `NotAuthorized` error
- Only seller can cancel

**Unauthorized withdrawal:**
- Requires bidder's signature
- Contract enforces `bidder.require_auth()`

### Zero or Negative Amounts

**Invalid bid amounts:**
- `amount <= 0` returns `InvalidAmount`
- Protects against zero-value or negative bids

**Zero pending balance:**
- `withdraw()` returns `NothingToWithdraw`
- Prevents unnecessary transactions

---

## Events Reference

### English Auction Events
- `started(seller, start_price, deadline)`
- `bid_placed(bidder, amount)`
- `outbid(previous_bidder, old_amount, new_amount)`
- `refund_sent(bidder, amount)`
- `refund_failed(bidder, amount)`
- `refund_queued(bidder, amount)`
- `AuctionExtended(auction_id, new_deadline)`
- `credit_applied(bidder, credit_used, transferred)`
- `ended(winner, amount)`
- `ended_no_bids()`
- `ended_reserve_not_met(bidder, bid, reserve)`
- `withdrawn(bidder, amount)`
- `bid_withdrawn(bidder, amount)` _(issue #1579)_
- `cancelled(seller)`
- `cancelled_with_compensation(...)`
- `nft_escrowed(nft_contract, token_id)`
- `nft_released(to, token_id)`
- `royalty_paid(recipient, token_id, amount)`
- `seller_proceeds_queued(seller, amount)`
- `seller_proceeds_withdrawn(seller, amount)`

### Dutch Auction Events
- `dutch_started(seller, start_price, floor_price, start_ledger, duration)`
- `dutch_bought(buyer, price)`
- `nft_escrowed(nft_contract, token_id)`
- `nft_released(to, token_id)`
- `cancelled(seller)`

---

## Related Documentation

- [Contract API Reference](contract-api.md)
- [Event Catalogue](event-catalogue.md)
- [Error Reference](error-reference.md)
- [Integration Guide](integration-guide.md)
