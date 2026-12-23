//! Expiry event, distinct-token validation and admin/treasury accessors.
#![allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]

use soroban_sdk::{
    Address, Env, IntoVal, Symbol, Val, Vec,
    testutils::{Address as _, Events as _, Ledger as _},
    token::{Client as TokenClient, StellarAssetClient},
};
use soroban_swap_template::{SwapContract, SwapContractClient, SwapError, SwapState};

struct Ctx<'a> {
    env: Env,
    client: SwapContractClient<'a>,
    admin: Address,
    treasury: Address,
    party_a: Address,
    party_b: Address,
    token_a: Address,
    token_b: Address,
}

fn setup<'a>() -> Ctx<'a> {
    let env = Env::default();
    env.mock_all_auths();
    let token = || {
        env.register_stellar_asset_contract_v2(Address::generate(&env))
            .address()
    };
    let (token_a, token_b) = (token(), token());
    let (admin, treasury) = (Address::generate(&env), Address::generate(&env));
    let (party_a, party_b) = (Address::generate(&env), Address::generate(&env));
    StellarAssetClient::new(&env, &token_a).mint(&party_a, &10_000);
    StellarAssetClient::new(&env, &token_b).mint(&party_b, &10_000);
    let client = SwapContractClient::new(&env, &env.register(SwapContract, ()));
    client.initialize(&admin, &treasury, &100);
    Ctx { env, client, admin, treasury, party_a, party_b, token_a, token_b }
}

impl Ctx<'_> {
    fn propose_escrowed(&self, counterparty: &Option<Address>) -> u32 {
        self.client.propose_swap_with_options(
            &self.party_a,
            &self.token_a,
            &1_000,
            &self.token_b,
            &500,
            &(self.env.ledger().sequence() + 10),
            counterparty,
            &None,
            &false,
            &true,
            &None,
        )
    }

    fn pass_deadline(&self) {
        self.env.ledger().with_mut(|l| l.sequence_number += 11);
    }
}

/// Assert the last invocation published exactly this `swap_expired` event.
fn assert_expired_event(ctx: &Ctx, id: u32, counterparty: Option<Address>) {
    let events = ctx.env.events().all().filter_by_contract(&ctx.client.address);
    let topics: Vec<Val> = (
        Symbol::new(&ctx.env, "swap_expired"),
        ctx.party_a.clone(),
    )
        .into_val(&ctx.env);
    let expected: Vec<(Address, Vec<Val>, Val)> = Vec::from_array(
        &ctx.env,
        [(
            ctx.client.address.clone(),
            topics,
            (id, counterparty).into_val(&ctx.env),
        )],
    );
    assert_eq!(events, expected);
}

#[test]
fn expire_emits_event_with_id_and_counterparty_and_refunds() {
    let ctx = setup();
    ctx.propose_escrowed(&None);
    let id = ctx.propose_escrowed(&Some(ctx.party_b.clone()));
    ctx.pass_deadline();

    ctx.client.expire_swap(&id);
    assert_expired_event(&ctx, id, Some(ctx.party_b.clone()));

    assert_eq!(ctx.client.get_swap(&id).state, SwapState::Expired);
    assert_eq!(TokenClient::new(&ctx.env, &ctx.token_a).balance(&ctx.party_a), 9_000);
}

#[test]
fn expire_open_swap_reports_no_counterparty() {
    let ctx = setup();
    let id = ctx.propose_escrowed(&None);
    ctx.pass_deadline();
    ctx.client.expire_swap(&id);
    assert_expired_event(&ctx, id, None);
}

#[test]
fn no_event_when_swap_is_not_expired() {
    let ctx = setup();
    let id = ctx.propose_escrowed(&None);
    assert_eq!(ctx.client.try_expire_swap(&id), Err(Ok(SwapError::DeadlineExpired)));
    assert!(ctx.env.events().all().events().is_empty());
    assert_eq!(ctx.client.get_swap(&id).state, SwapState::Pending);
}

#[test]
fn batch_cancel_does_not_emit_expired() {
    let ctx = setup();
    let id = ctx.propose_escrowed(&None);
    ctx.client
        .cancel_swaps_batch(&ctx.party_a, &Vec::from_array(&ctx.env, [id]));
    let events = ctx.env.events().all().filter_by_contract(&ctx.client.address);
    assert_eq!(events.events().len(), 1);
    assert_eq!(ctx.client.get_swap(&id).state, SwapState::Cancelled);
}

#[test]
fn identical_tokens_are_rejected() {
    let ctx = setup();
    let result = ctx.client.try_propose_swap(
        &ctx.party_a, &ctx.token_a, &1_000, &ctx.token_a, &500, &100, &None, &None,
    );
    assert_eq!(result, Err(Ok(SwapError::IdenticalTokens)));
    assert_eq!(ctx.client.swap_count(), 0);
}

#[test]
fn distinct_tokens_are_accepted_and_settle() {
    let ctx = setup();
    let id = ctx.propose_escrowed(&None);
    ctx.client.accept_swap(&ctx.party_b, &id, &1_000);
    assert_eq!(ctx.client.get_swap(&id).state, SwapState::Executed);
    let token_b = TokenClient::new(&ctx.env, &ctx.token_b);
    assert_eq!(token_b.balance(&ctx.party_a), 495);
    assert_eq!(token_b.balance(&ctx.treasury), 5);
    assert_eq!(TokenClient::new(&ctx.env, &ctx.token_a).balance(&ctx.party_b), 1_000);
}

#[test]
fn admin_and_treasury_accessors_round_trip() {
    let ctx = setup();
    assert_eq!(ctx.client.get_admin(), ctx.admin);
    assert_eq!(ctx.client.get_treasury(), ctx.treasury);
    ctx.client.set_treasury(&ctx.party_b);
    ctx.client.set_admin(&ctx.party_a);
    assert_eq!(ctx.client.get_treasury(), ctx.party_b);
    assert_eq!(ctx.client.get_admin(), ctx.party_a);
}
