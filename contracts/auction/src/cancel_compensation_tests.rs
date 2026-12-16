//! Tests for seller cancellation with a grace period and top-bidder
//! compensation (issue #1072) and automatic instance TTL bumps on
//! state-mutating entry points (issue #1506).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing
)]
#![cfg(test)]

use soroban_common::{LEDGER_BUMP_AMOUNT, LEDGER_LIFETIME_THRESHOLD};
use soroban_sdk::{
    Address, Env, Symbol, TryFromVal, Val,
    testutils::{Address as _, Events as _, Ledger as _, storage::Instance as _},
    token::{Client as TokenClient, StellarAssetClient},
    xdr,
};

use crate::{
    AuctionCancelledWithCompensation, AuctionContract, AuctionContractClient, AuctionError,
    CancellationPolicy,
};

const FUNDS: i128 = 100_000;
const START: u32 = 1_000;
const GRACE: u32 = 50;
const FEE: i128 = 200;

struct Setup<'a> {
    env: Env,
    client: AuctionContractClient<'a>,
    seller: Address,
    b1: Address,
    b2: Address,
    token: TokenClient<'a>,
}

fn setup<'a>() -> Setup<'a> {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().with_mut(|l| l.sequence_number = START);

    let seller = Address::generate(&env);
    let b1 = Address::generate(&env);
    let b2 = Address::generate(&env);

    let sac = env.register_stellar_asset_contract_v2(Address::generate(&env));
    let admin = StellarAssetClient::new(&env, &sac.address());
    admin.mint(&b1, &FUNDS);
    admin.mint(&b2, &FUNDS);
    admin.mint(&seller, &FEE);
    let token = TokenClient::new(&env, &sac.address());

    let client = AuctionContractClient::new(&env, &env.register(AuctionContract, ()));
    Setup {
        env,
        client,
        seller,
        b1,
        b2,
        token,
    }
}

/// Start an English auction (start 1_000, increment 100, deadline +100) with
/// the given cancellation policy.
fn start(s: &Setup, grace: u32, fee: i128) {
    let deadline = s.env.ledger().sequence() + 100;
    s.client.start(
        &s.seller,
        &s.token.address,
        &1_000,
        &100,
        &deadline,
        &None,
        &0,
        &u32::MAX,
        &grace,
        &fee,
        &None,
        &None,
        &None,
    );
}

/// The most recent event named `name` emitted by `contract`, as
/// `(topics, data)`.
fn last_event(env: &Env, contract: &Address, name: &str) -> Option<(std::vec::Vec<Val>, Val)> {
    let want = Symbol::new(env, name);
    let events = env.events().all().filter_by_contract(contract);
    events.events().iter().rev().find_map(|e| {
        let xdr::ContractEventBody::V0(body) = &e.body;
        let topics: std::vec::Vec<Val> = body
            .topics
            .iter()
            .map(|t| Val::try_from_val(env, t).unwrap())
            .collect();
        let first = Symbol::try_from_val(env, topics.first()?).ok()?;
        (first == want).then(|| (topics, Val::try_from_val(env, &body.data).unwrap()))
    })
}

// ---------------------------------------------------------------------------
// Issue #1072: grace-window cancellation with compensation
// ---------------------------------------------------------------------------

#[test]
fn grace_cancel_refunds_top_bidder_plus_compensation() {
    let s = setup();
    start(&s, GRACE, FEE);
    s.client.bid(&s.b1, &1_000);

    s.env.ledger().with_mut(|l| l.sequence_number = START + GRACE);
    s.client.cancel(&s.seller);

    // Seller funded the fee; the contract now owes bid + fee to b1.
    assert!(s.client.is_cancelled());
    assert_eq!(s.client.get_info().highest_bidder, None);
    assert_eq!(s.client.get_pending(&s.b1), 1_000 + FEE);
    assert_eq!(s.token.balance(&s.seller), 0);
    assert_eq!(s.token.balance(&s.client.address), 1_000 + FEE);

    // The top bidder withdraws the full refund plus compensation.
    s.client.withdraw(&s.b1);
    assert_eq!(s.token.balance(&s.b1), FUNDS + FEE);
    assert_eq!(s.client.get_pending(&s.b1), 0);
    assert_eq!(s.token.balance(&s.client.address), 0);
}

#[test]
fn grace_cancel_emits_auction_cancelled_with_compensation() {
    let s = setup();
    start(&s, GRACE, FEE);
    s.client.bid(&s.b1, &1_000);
    s.client.cancel(&s.seller);

    let (topics, data) = last_event(&s.env, &s.client.address, "cancelled_with_compensation")
        .expect("AuctionCancelledWithCompensation not emitted");
    assert_eq!(Address::try_from_val(&s.env, &topics[1]).unwrap(), s.seller);
    let payload = AuctionCancelledWithCompensation::try_from_val(&s.env, &data).unwrap();
    assert_eq!(
        payload,
        AuctionCancelledWithCompensation {
            auction_id: s.client.address.clone(),
            seller: s.seller.clone(),
            top_bidder: s.b1.clone(),
            refund_amount: 1_000,
            compensation_amount: FEE,
            total_payout: 1_000 + FEE,
        }
    );
    assert!(last_event(&s.env, &s.client.address, "cancelled").is_some());
}

#[test]
fn grace_cancel_with_zero_fee_refunds_bid_only() {
    let s = setup();
    start(&s, GRACE, 0);
    s.client.bid(&s.b1, &1_000);
    s.client.cancel(&s.seller);

    assert_eq!(s.client.get_pending(&s.b1), 1_000);
    assert_eq!(s.token.balance(&s.seller), FEE); // untouched
    s.client.withdraw(&s.b1);
    assert_eq!(s.token.balance(&s.b1), FUNDS);
    assert_eq!(s.token.balance(&s.client.address), 0);
}

#[test]
fn grace_cancel_after_outbid_compensates_only_current_top_bidder() {
    let s = setup();
    start(&s, GRACE, FEE);
    s.client.bid(&s.b1, &1_000);
    s.client.bid(&s.b2, &1_100); // b1 is refunded immediately (issue #1483)
    assert_eq!(s.token.balance(&s.b1), FUNDS);

    s.client.cancel(&s.seller);
    assert_eq!(s.client.get_pending(&s.b1), 0);
    assert_eq!(s.client.get_pending(&s.b2), 1_100 + FEE);

    s.client.withdraw(&s.b2);
    assert_eq!(s.token.balance(&s.b2), FUNDS + FEE);
    assert_eq!(s.token.balance(&s.client.address), 0);
}

#[test]
fn cancel_after_grace_window_is_rejected() {
    let s = setup();
    start(&s, GRACE, FEE);
    s.client.bid(&s.b1, &1_000);

    s.env.ledger().with_mut(|l| l.sequence_number = START + GRACE + 1);
    assert_eq!(
        s.client.try_cancel(&s.seller),
        Err(Ok(AuctionError::BidAlreadyPlaced))
    );

    // Nothing moved: the auction is still live and settles normally.
    assert!(!s.client.is_cancelled());
    assert_eq!(s.client.get_pending(&s.b1), 0);
    assert_eq!(s.token.balance(&s.seller), FEE);
    s.env.ledger().with_mut(|l| l.sequence_number = START + 101);
    s.client.end();
    assert_eq!(s.token.balance(&s.seller), FEE + 1_000);
}

#[test]
fn cancel_with_bid_and_grace_disabled_is_rejected() {
    let s = setup();
    start(&s, 0, FEE);
    s.client.bid(&s.b1, &1_000);
    assert_eq!(
        s.client.try_cancel(&s.seller),
        Err(Ok(AuctionError::BidAlreadyPlaced))
    );
}

#[test]
fn cancel_without_bids_needs_no_grace_and_no_fee() {
    let s = setup();
    start(&s, 0, FEE);
    s.env.ledger().with_mut(|l| l.sequence_number = START + 90);
    s.client.cancel(&s.seller);

    assert!(s.client.is_cancelled());
    assert_eq!(s.token.balance(&s.seller), FEE);
    assert!(last_event(&s.env, &s.client.address, "cancelled_with_compensation").is_none());
}

#[test]
fn cancelled_is_terminal() {
    let s = setup();
    start(&s, GRACE, FEE);
    s.client.bid(&s.b1, &1_000);
    s.client.cancel(&s.seller);

    assert_eq!(
        s.client.try_bid(&s.b2, &5_000),
        Err(Ok(AuctionError::AuctionEnded))
    );
    assert_eq!(
        s.client.try_cancel(&s.seller),
        Err(Ok(AuctionError::AlreadyEnded))
    );
    s.env.ledger().with_mut(|l| l.sequence_number = START + 101);
    assert_eq!(s.client.try_end(), Err(Ok(AuctionError::AlreadyEnded)));
}

#[test]
fn settled_is_terminal_for_cancel() {
    let s = setup();
    start(&s, 500, FEE);
    s.client.bid(&s.b1, &1_000);
    s.env.ledger().with_mut(|l| l.sequence_number = START + 101);
    s.client.end();
    // Still inside the (long) grace window, but settlement is final.
    assert_eq!(
        s.client.try_cancel(&s.seller),
        Err(Ok(AuctionError::AlreadyEnded))
    );
}

#[test]
fn non_seller_cannot_cancel() {
    let s = setup();
    start(&s, GRACE, FEE);
    assert_eq!(
        s.client.try_cancel(&s.b1),
        Err(Ok(AuctionError::NotAuthorized))
    );
}

#[test]
fn unfunded_compensation_reverts_cancel() {
    let s = setup();
    start(&s, GRACE, FEE);
    s.client.bid(&s.b1, &1_000);
    // The seller spends the fee elsewhere and can no longer fund it.
    s.token.transfer(&s.seller, &s.b2, &FEE);

    assert!(s.client.try_cancel(&s.seller).is_err());
    assert!(!s.client.is_cancelled());
    assert_eq!(s.client.get_pending(&s.b1), 0);
    assert_eq!(s.client.get_info().highest_bidder, Some(s.b1.clone()));
}

#[test]
fn negative_fee_is_rejected_at_start() {
    let s = setup();
    let deadline = START + 100;
    assert_eq!(
        s.client.try_start(
            &s.seller,
            &s.token.address,
            &1_000,
            &100,
            &deadline,
            &None,
            &0,
            &u32::MAX,
            &GRACE,
            &-1,
            &None,
            &None,
            &None,
        ),
        Err(Ok(AuctionError::InvalidAmount))
    );
}

#[test]
fn cancellation_policy_reports_window() {
    let s = setup();
    start(&s, GRACE, FEE);
    let open = s.client.get_cancellation_policy();
    assert_eq!(
        open,
        CancellationPolicy {
            grace_ledgers: GRACE,
            compensation_fee: FEE,
            grace_end_ledger: START + GRACE,
            grace_window_open: true,
        }
    );

    s.env.ledger().with_mut(|l| l.sequence_number = START + GRACE + 1);
    assert!(!s.client.get_cancellation_policy().grace_window_open);
}

#[test]
fn cancellation_policy_disabled_when_grace_zero() {
    let s = setup();
    start(&s, 0, 0);
    assert!(!s.client.get_cancellation_policy().grace_window_open);
}

// ---------------------------------------------------------------------------
// Issue #1506: state-mutating entry points bump instance TTL
// ---------------------------------------------------------------------------

/// Long-lived persistent entries so that the ledger can be advanced far
/// enough for the instance TTL to fall under the bump threshold without the
/// token balances being archived.
fn setup_long_lived<'a>() -> Setup<'a> {
    let s = setup();
    s.env.ledger().with_mut(|l| {
        l.min_persistent_entry_ttl = 500_000;
        l.max_entry_ttl = 6_312_000;
    });
    // Re-mint under the new settings so balances carry the long TTL.
    let s = {
        let env = s.env.clone();
        let sac = env.register_stellar_asset_contract_v2(Address::generate(&env));
        let admin = StellarAssetClient::new(&env, &sac.address());
        admin.mint(&s.b1, &FUNDS);
        admin.mint(&s.b2, &FUNDS);
        admin.mint(&s.seller, &FEE);
        Setup {
            token: TokenClient::new(&env, &sac.address()),
            client: AuctionContractClient::new(&env, &env.register(AuctionContract, ())),
            env,
            seller: s.seller,
            b1: s.b1,
            b2: s.b2,
        }
    };
    let deadline = START + 600_000;
    s.client.start(
        &s.seller,
        &s.token.address,
        &1_000,
        &100,
        &deadline,
        &None,
        &1,
        &u32::MAX,
        &u32::MAX,
        &FEE,
        &None,
        &None,
        &None,
    );
    s
}

fn instance_ttl(s: &Setup) -> u32 {
    s.env
        .as_contract(&s.client.address, || s.env.storage().instance().get_ttl())
}

/// Advance the ledger until the instance TTL is below the bump threshold.
fn decay_instance_ttl(s: &Setup) {
    let ttl = instance_ttl(s);
    let advance = ttl - LEDGER_LIFETIME_THRESHOLD + 1;
    s.env.ledger().with_mut(|l| l.sequence_number += advance);
    assert!(instance_ttl(s) < LEDGER_LIFETIME_THRESHOLD);
}

#[test]
fn bid_bumps_instance_ttl() {
    let s = setup_long_lived();
    decay_instance_ttl(&s);
    s.client.bid(&s.b1, &1_000);
    assert_eq!(instance_ttl(&s), LEDGER_BUMP_AMOUNT);
}

#[test]
fn cancel_bumps_instance_ttl() {
    let s = setup_long_lived();
    s.client.bid(&s.b1, &1_000);
    decay_instance_ttl(&s);
    s.client.cancel(&s.seller);
    assert_eq!(instance_ttl(&s), LEDGER_BUMP_AMOUNT);
}

#[test]
fn withdraw_bumps_instance_ttl() {
    let s = setup_long_lived();
    s.client.bid(&s.b1, &1_000);
    s.client.cancel(&s.seller);
    decay_instance_ttl(&s);
    s.client.withdraw(&s.b1);
    assert_eq!(instance_ttl(&s), LEDGER_BUMP_AMOUNT);
}
