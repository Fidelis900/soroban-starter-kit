//! Tests for the shared subscription status evaluator (issue #1660).
#![allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]

use soroban_sdk::{
    Address, Env, Symbol,
    testutils::{Address as _, Ledger as _},
    token,
};

use crate::{SubscriptionContract, SubscriptionContractClient, SubscriptionError};

const INTERVAL: u32 = 100;
const GRACE: u32 = 50;

/// Contract with one funded subscriber whose first charge is due now.
fn setup(env: &Env) -> (SubscriptionContractClient<'_>, Address, Symbol, Address) {
    env.mock_all_auths();
    let id = env.register(SubscriptionContract, ());
    let client = SubscriptionContractClient::new(env, &id);
    let token = env
        .register_stellar_asset_contract_v2(Address::generate(env))
        .address();
    client.initialize(&Address::generate(env), &token);
    client.set_grace_period(&GRACE);
    let plan = Symbol::new(env, "basic");
    client.register_plan(&plan, &100, &INTERVAL, &0, &0);
    let user = Address::generate(env);
    token::StellarAssetClient::new(env, &token).mint(&user, &1_000);
    token::Client::new(env, &token).approve(&user, &id, &1_000, &10_000);
    client.subscribe(&user, &plan, &None, &None, &None);
    advance(env, INTERVAL);
    (client, user, plan, token)
}

fn advance(env: &Env, ledgers: u32) {
    env.ledger().with_mut(|l| l.sequence_number += ledgers);
}

#[test]
fn active_subscription_is_accessible_and_chargeable() {
    let env = Env::default();
    let (client, user, plan, _) = setup(&env);
    assert!(client.has_access(&user, &plan));
    assert!(client.can_charge(&user, &plan));
    client.charge(&user, &plan);
}

#[test]
fn paused_and_cancelled_are_rejected_by_every_path() {
    let env = Env::default();
    let (client, user, plan, _) = setup(&env);

    client.pause_subscription(&user, &plan);
    assert!(!client.has_access(&user, &plan));
    assert!(!client.can_charge(&user, &plan));
    assert_eq!(
        client.try_charge(&user, &plan),
        Err(Ok(SubscriptionError::SubscriptionPaused))
    );

    client.resume_subscription(&user, &plan);
    client.cancel(&user, &plan);
    assert!(!client.has_access(&user, &plan));
    assert!(!client.can_charge(&user, &plan));
    assert_eq!(
        client.try_charge(&user, &plan),
        Err(Ok(SubscriptionError::SubscriptionInactive))
    );
}

#[test]
fn lapsed_grace_withdraws_access_but_stays_chargeable() {
    let env = Env::default();
    let (client, user, plan, token) = setup(&env);
    let token = token::Client::new(&env, &token);
    let other = Address::generate(&env);

    token.transfer(&user, &other, &1_000);
    client.charge(&user, &plan); // fails and opens the grace period

    advance(&env, GRACE - 1);
    assert!(client.has_access(&user, &plan));
    advance(&env, 1);
    assert!(!client.has_access(&user, &plan));

    token.transfer(&other, &user, &1_000);
    assert!(client.can_charge(&user, &plan));
    client.charge(&user, &plan);
    assert!(client.has_access(&user, &plan));
}
