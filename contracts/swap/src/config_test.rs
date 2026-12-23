//! Tests for the fee bound and the `get_contract_info` view (issues #1661, #1662).
#![allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]

use super::*;
use soroban_sdk::testutils::Address as _;

fn setup(env: &Env, fee_bps: u32) -> (SwapContractClient<'_>, Address, Address) {
    env.mock_all_auths();
    let client = SwapContractClient::new(env, &env.register(SwapContract, ()));
    let admin = Address::generate(env);
    let treasury = Address::generate(env);
    client.initialize(&admin, &treasury, &fee_bps);
    (client, admin, treasury)
}

#[test]
fn set_fee_bps_rejects_values_above_max_and_keeps_old_fee() {
    let env = Env::default();
    let (client, _, _) = setup(&env, 50);
    for fee in [MAX_FEE_BPS + 1, u32::MAX] {
        assert_eq!(client.try_set_fee_bps(&fee), Err(Ok(SwapError::InvalidFee)));
        assert_eq!(client.get_fee_bps(), 50);
    }
}

#[test]
fn set_fee_bps_stores_valid_values() {
    let env = Env::default();
    let (client, _, _) = setup(&env, 50);
    for fee in [0, 100, MAX_FEE_BPS] {
        client.set_fee_bps(&fee);
        assert_eq!(client.get_fee_bps(), fee);
    }
}

#[test]
fn contract_info_reflects_setter_updates() {
    let env = Env::default();
    let (client, admin, treasury) = setup(&env, 50);
    assert_eq!(client.get_contract_info(), (admin, treasury, 50));

    let new_admin = Address::generate(&env);
    let new_treasury = Address::generate(&env);
    client.set_treasury(&new_treasury);
    client.set_fee_bps(&125);
    client.set_admin(&new_admin);
    assert_eq!(client.get_contract_info(), (new_admin, new_treasury, 125));
}

#[test]
fn contract_info_requires_initialization() {
    let env = Env::default();
    let client = SwapContractClient::new(&env, &env.register(SwapContract, ()));
    assert_eq!(
        client.try_get_contract_info(),
        Err(Ok(SwapError::NotInitialized))
    );
}
