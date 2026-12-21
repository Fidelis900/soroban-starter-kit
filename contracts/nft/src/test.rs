#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing
)]
#![cfg(test)]

use super::*;
use soroban_sdk::{
    Address, Env, String,
    testutils::{Address as _, Events as _},
};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn setup(env: &Env) -> (NftContractClient, Address) {
    let admin = Address::generate(env);
    let addr = env.register_contract(None, NftContract);
    let client = NftContractClient::new(env, &addr);
    client.initialize(
        &admin,
        &String::from_str(env, "My Collection"),
        &String::from_str(env, "MYC"),
        &0,
        &None,
        &None,
    &false,
    );
    (client, admin)
}

fn setup_with_cap(env: &Env, max_supply: u32) -> (NftContractClient, Address) {
    let admin = Address::generate(env);
    let addr = env.register_contract(None, NftContract);
    let client = NftContractClient::new(env, &addr);
    client.initialize(
        &admin,
        &String::from_str(env, "Capped"),
        &String::from_str(env, "CAP"),
        &max_supply,
        &None,
        &None,
    &false,
    );
    (client, admin)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[test]
fn test_initialize() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);

    assert_eq!(client.name(), String::from_str(&env, "My Collection"));
    assert_eq!(client.symbol(), String::from_str(&env, "MYC"));
    assert_eq!(client.total_supply(), 0);
}

#[test]
#[should_panic(expected = "Error(Contract, #2)")]
fn test_initialize_twice_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let addr = env.register_contract(None, NftContract);
    let client = NftContractClient::new(&env, &addr);
    client.initialize(
        &admin,
        &String::from_str(&env, "A"),
        &String::from_str(&env, "A"),
        &0,
        &None,
        &None,
    &false,
    );
    client.initialize(
        &admin,
        &String::from_str(&env, "B"),
        &String::from_str(&env, "B"),
        &0,
        &None,
        &None,
    &false,
    );
}

#[test]
fn test_mint() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);

    let owner = Address::generate(&env);
    client.mint(
        &owner,
        &1,
        &String::from_str(&env, "ipfs://token/1"),
        &None,
        &None,
    );

    assert_eq!(client.owner_of(&1), owner);
    assert_eq!(client.total_supply(), 1);
    assert_eq!(
        client.token_uri(&1),
        String::from_str(&env, "ipfs://token/1")
    );
}

#[test]
#[should_panic(expected = "Error(Contract, #5)")]
fn test_mint_duplicate_token_id_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);

    let owner = Address::generate(&env);
    client.mint(
        &owner,
        &1,
        &String::from_str(&env, "ipfs://1"),
        &None,
        &None,
    );
    client.mint(
        &owner,
        &1,
        &String::from_str(&env, "ipfs://1b"),
        &None,
        &None,
    );
}

#[test]
fn test_transfer() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);

    let alice = Address::generate(&env);
    let bob = Address::generate(&env);
    client.mint(
        &alice,
        &1,
        &String::from_str(&env, "ipfs://1"),
        &None,
        &None,
    );
    client.transfer(&alice, &bob, &1);

    assert_eq!(client.owner_of(&1), bob);
}

#[test]
#[should_panic(expected = "Error(Contract, #6)")]
fn test_transfer_not_owner_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);

    let alice = Address::generate(&env);
    let bob = Address::generate(&env);
    let carol = Address::generate(&env);
    client.mint(
        &alice,
        &1,
        &String::from_str(&env, "ipfs://1"),
        &None,
        &None,
    );
    // bob tries to transfer alice's token
    client.transfer(&bob, &carol, &1);
}

#[test]
fn test_burn() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);

    let owner = Address::generate(&env);
    client.mint(
        &owner,
        &1,
        &String::from_str(&env, "ipfs://1"),
        &None,
        &None,
    );
    assert_eq!(client.total_supply(), 1);

    client.burn(&owner, &1);
    assert_eq!(client.total_supply(), 0);
}

#[test]
fn test_approve_and_transfer_from() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);

    let alice = Address::generate(&env);
    let bob = Address::generate(&env);
    let carol = Address::generate(&env);

    client.mint(
        &alice,
        &1,
        &String::from_str(&env, "ipfs://1"),
        &None,
        &None,
    );
    client.approve(&1, &bob);
    assert_eq!(client.get_approved(&1), Some(bob.clone()));

    client.transfer_from(&bob, &alice, &carol, &1);
    assert_eq!(client.owner_of(&1), carol);
    // Approval should be cleared after transfer.
    assert_eq!(client.get_approved(&1), None);
}

#[test]
#[should_panic(expected = "Error(Contract, #7)")]
fn test_transfer_from_without_approval_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);

    let alice = Address::generate(&env);
    let bob = Address::generate(&env);
    let carol = Address::generate(&env);
    client.mint(
        &alice,
        &1,
        &String::from_str(&env, "ipfs://1"),
        &None,
        &None,
    );
    // Bob was never approved.
    client.transfer_from(&bob, &alice, &carol, &1);
}

#[test]
fn test_transfer_clears_approval() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);

    let alice = Address::generate(&env);
    let bob = Address::generate(&env);
    let carol = Address::generate(&env);

    client.mint(
        &alice,
        &1,
        &String::from_str(&env, "ipfs://1"),
        &None,
        &None,
    );
    client.approve(&1, &bob);

    // Direct transfer should clear the approval.
    client.transfer(&alice, &carol, &1);
    assert_eq!(client.get_approved(&1), None);
}

#[test]
fn test_supply_cap_enforced() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup_with_cap(&env, 2);

    let owner = Address::generate(&env);
    client.mint(
        &owner,
        &1,
        &String::from_str(&env, "ipfs://1"),
        &None,
        &None,
    );
    client.mint(
        &owner,
        &2,
        &String::from_str(&env, "ipfs://2"),
        &None,
        &None,
    );
    assert_eq!(client.total_supply(), 2);
}

#[test]
#[should_panic(expected = "Error(Contract, #8)")]
fn test_supply_cap_exceeded_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup_with_cap(&env, 1);

    let owner = Address::generate(&env);
    client.mint(
        &owner,
        &1,
        &String::from_str(&env, "ipfs://1"),
        &None,
        &None,
    );
    client.mint(
        &owner,
        &2,
        &String::from_str(&env, "ipfs://2"),
        &None,
        &None,
    );
}

#[test]
fn test_metadata() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);

    let meta = client.metadata();
    assert_eq!(meta.name, String::from_str(&env, "My Collection"));
    assert_eq!(meta.symbol, String::from_str(&env, "MYC"));
}

// ---------------------------------------------------------------------------
// Royalty tests (#831)
// ---------------------------------------------------------------------------

/// No royalty configured → royalty_info returns None.
#[test]
fn test_royalty_info_none_when_not_configured() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);

    let owner = Address::generate(&env);
    client.mint(
        &owner,
        &1,
        &String::from_str(&env, "ipfs://1"),
        &None,
        &None,
    );

    let info = client.royalty_info(&1, &10_000i128);
    assert!(info.is_none());
}

/// Collection-level royalty is returned when no per-token override exists.
#[test]
fn test_royalty_info_collection_level() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let royalty_recipient = Address::generate(&env);
    let addr = env.register_contract(None, NftContract);
    let client = NftContractClient::new(&env, &addr);

    // 5 % collection royalty
    client.initialize(
        &admin,
        &String::from_str(&env, "Royal"),
        &String::from_str(&env, "ROY"),
        &0,
        &Some(500u32),
        &Some(royalty_recipient.clone()),
    &false,
    );

    let owner = Address::generate(&env);
    client.mint(
        &owner,
        &1,
        &String::from_str(&env, "ipfs://1"),
        &None,
        &None,
    );

    let info = client.royalty_info(&1, &10_000i128).unwrap();
    assert_eq!(info.recipient, royalty_recipient);
    assert_eq!(info.amount, 500i128); // 5 % of 10 000
}

/// Per-token royalty overrides the collection-level default.
#[test]
fn test_royalty_info_per_token_override() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let collection_recipient = Address::generate(&env);
    let token_recipient = Address::generate(&env);
    let addr = env.register_contract(None, NftContract);
    let client = NftContractClient::new(&env, &addr);

    // 10 % collection royalty
    client.initialize(
        &admin,
        &String::from_str(&env, "Override"),
        &String::from_str(&env, "OVR"),
        &0,
        &Some(1_000u32),
        &Some(collection_recipient.clone()),
    &false,
    );

    let owner = Address::generate(&env);
    // Mint token 1 with a 2.5 % per-token override
    client.mint(
        &owner,
        &1,
        &String::from_str(&env, "ipfs://1"),
        &Some(250u32),
        &Some(token_recipient.clone()),
    );
    // Mint token 2 with no per-token override → falls back to collection
    client.mint(
        &owner,
        &2,
        &String::from_str(&env, "ipfs://2"),
        &None,
        &None,
    );

    // Token 1: per-token recipient at 2.5 %
    let info1 = client.royalty_info(&1, &10_000i128).unwrap();
    assert_eq!(info1.recipient, token_recipient);
    assert_eq!(info1.amount, 250i128);

    // Token 2: collection recipient at 10 %
    let info2 = client.royalty_info(&2, &10_000i128).unwrap();
    assert_eq!(info2.recipient, collection_recipient);
    assert_eq!(info2.amount, 1_000i128);
}

/// royalty_info returns None for a token with an explicit 0 bps per-token royalty
/// even when collection royalty is set.
#[test]
fn test_royalty_info_per_token_zero_bps_returns_none() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let collection_recipient = Address::generate(&env);
    let addr = env.register_contract(None, NftContract);
    let client = NftContractClient::new(&env, &addr);

    client.initialize(
        &admin,
        &String::from_str(&env, "Z"),
        &String::from_str(&env, "Z"),
        &0,
        &Some(500u32),
        &Some(collection_recipient.clone()),
    &false,
    );

    let owner = Address::generate(&env);
    // Mint with an explicit 0-bps per-token override (royalty-free token)
    client.mint(
        &owner,
        &1,
        &String::from_str(&env, "ipfs://1"),
        &Some(0u32),
        &None,
    );

    let info = client.royalty_info(&1, &10_000i128);
    assert!(info.is_none());
}

/// royalty_info on a non-existent token returns TokenNotFound.
#[test]
#[should_panic(expected = "Error(Contract, #4)")]
fn test_royalty_info_token_not_found() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);

    // Token 99 was never minted.
    client.royalty_info(&99, &1_000i128);
}

/// initialize rejects royalty_bps > 10 000.
#[test]
#[should_panic(expected = "Error(Contract, #10)")]
fn test_initialize_invalid_royalty_bps_fails() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let recipient = Address::generate(&env);
    let addr = env.register_contract(None, NftContract);
    let client = NftContractClient::new(&env, &addr);

    client.initialize(
        &admin,
        &String::from_str(&env, "Bad"),
        &String::from_str(&env, "BAD"),
        &0,
        &Some(10_001u32),
        &Some(recipient),
    &false,
    );
}

/// initialize rejects royalty_bps > 0 without a recipient.
#[test]
#[should_panic(expected = "Error(Contract, #11)")]
fn test_initialize_royalty_missing_recipient_fails() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let addr = env.register_contract(None, NftContract);
    let client = NftContractClient::new(&env, &addr);

    client.initialize(
        &admin,
        &String::from_str(&env, "Bad"),
        &String::from_str(&env, "BAD"),
        &0,
        &Some(500u32),
        &None, // missing recipient,
    &false,
    );
}

/// mint rejects token_royalty_bps > 10 000.
#[test]
#[should_panic(expected = "Error(Contract, #10)")]
fn test_mint_invalid_token_royalty_bps_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);

    let owner = Address::generate(&env);
    let recipient = Address::generate(&env);
    client.mint(
        &owner,
        &1,
        &String::from_str(&env, "ipfs://1"),
        &Some(20_000u32),
        &Some(recipient),
    );
}

/// Royalty calculation is correct across varying sale prices (zero, typical, large).
#[test]
fn test_royalty_info_across_sale_prices() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let recipient = Address::generate(&env);
    let addr = env.register_contract(None, NftContract);
    let client = NftContractClient::new(&env, &addr);

    // 5 % collection royalty
    client.initialize(
        &admin,
        &String::from_str(&env, "Prices"),
        &String::from_str(&env, "PRC"),
        &0,
        &Some(500u32),
        &Some(recipient.clone()),
        &false,
    );

    let owner = Address::generate(&env);
    client.mint(
        &owner,
        &1,
        &String::from_str(&env, "ipfs://1"),
        &None,
        &None,
    );

    // Zero sale price → zero royalty.
    let zero = client.royalty_info(&1, &0i128).unwrap();
    assert_eq!(zero.recipient, recipient);
    assert_eq!(zero.amount, 0i128);

    // Typical sale price.
    let typical = client.royalty_info(&1, &1_000i128).unwrap();
    assert_eq!(typical.amount, 50i128); // 5 % of 1 000

    // Large sale price.
    let large = client.royalty_info(&1, &1_000_000_000i128).unwrap();
    assert_eq!(large.amount, 50_000_000i128); // 5 % of 1e9
}

/// initialize rejects royalty_bps above the 15 % (1 500 bps) cap.
#[test]
#[should_panic(expected = "Error(Contract, #10)")]
fn test_initialize_royalty_bps_above_cap_fails() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let recipient = Address::generate(&env);
    let addr = env.register_contract(None, NftContract);
    let client = NftContractClient::new(&env, &addr);

    client.initialize(
        &admin,
        &String::from_str(&env, "Cap"),
        &String::from_str(&env, "CAP"),
        &0,
        &Some(1_501u32), // above 15 % cap
        &Some(recipient),
        &false,
    );
}

/// mint rejects token_royalty_bps above the 15 % (1 500 bps) cap.
#[test]
#[should_panic(expected = "Error(Contract, #10)")]
fn test_mint_token_royalty_bps_above_cap_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);

    let owner = Address::generate(&env);
    let recipient = Address::generate(&env);
    client.mint(
        &owner,
        &1,
        &String::from_str(&env, "ipfs://1"),
        &Some(1_501u32), // above 15 % cap
        &Some(recipient),
    );
}


// ---------------------------------------------------------------------------
// Persistent storage (#1185)
// ---------------------------------------------------------------------------

#[test]
fn test_per_token_data_uses_persistent_storage() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);
    let owner = Address::generate(&env);
    let contract_id = client.address.clone();

    for id in 1u32..=20 {
        client.mint(
            &owner,
            &id,
            &String::from_str(&env, "ipfs://QmVeryLongHashThatWouldBloatInstanceStorageIfStoredThere"),
            &None,
            &None,
        );
    }

    env.as_contract(&contract_id, || {
        for id in 1u32..=20 {
            assert!(env.storage().persistent().has(&TokenKey::Owner(id)));
            assert!(env.storage().persistent().has(&TokenKey::Uri(id)));
            assert!(!env.storage().instance().has(&TokenKey::Owner(id)));
            assert!(!env.storage().instance().has(&TokenKey::Uri(id)));
        }
        assert!(env.storage().instance().has(&DataKey::TotalSupply));
        assert!(env.storage().instance().has(&DataKey::Name));
    });
    assert_eq!(client.total_supply(), 20);
}


// ---------------------------------------------------------------------------
// Batch mint / transfer (#1186)
// ---------------------------------------------------------------------------

#[test]
fn test_mint_batch_sequential_ids() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);
    let owner = Address::generate(&env);

    let mut uris = soroban_sdk::Vec::new(&env);
    uris.push_back(String::from_str(&env, "ipfs://a"));
    uris.push_back(String::from_str(&env, "ipfs://b"));
    uris.push_back(String::from_str(&env, "ipfs://c"));

    let ids = client.mint_batch(&owner, &uris);
    assert_eq!(ids.len(), 3);
    assert_eq!(ids.get(0).unwrap(), 1);
    assert_eq!(ids.get(1).unwrap(), 2);
    assert_eq!(ids.get(2).unwrap(), 3);
    assert_eq!(client.total_supply(), 3);
    assert_eq!(client.owner_of(&2), owner);
    assert_eq!(client.token_uri(&3), String::from_str(&env, "ipfs://c"));
}

/// Batch mint assigns contiguous token IDs and correct ownership for every token.
#[test]
fn test_mint_batch_contiguous_ids_and_ownership() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);
    let owner = Address::generate(&env);

    // Pre-existing token so the batch does not start at 1.
    client.mint(&owner, &1, &String::from_str(&env, "ipfs://pre"), &None, &None);

    let mut uris = soroban_sdk::Vec::new(&env);
    for i in 0..5u32 {
        uris.push_back(String::from_str(&env, "ipfs://batch"));
        let _ = i;
    }

    let ids = client.mint_batch(&owner, &uris);
    assert_eq!(ids.len(), 5);
    for i in 0..5u32 {
        let id = ids.get(i).unwrap();
        assert_eq!(id, 2 + i); // contiguous, starting after existing supply
        assert_eq!(client.owner_of(&id), owner);
        assert_eq!(client.token_uri(&id), String::from_str(&env, "ipfs://batch"));
    }
    assert_eq!(client.total_supply(), 6);
}

/// Batch mint emits a single batch event rather than one event per token.
#[test]
fn test_mint_batch_emits_single_event() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);
    let owner = Address::generate(&env);

    let mut uris = soroban_sdk::Vec::new(&env);
    uris.push_back(String::from_str(&env, "ipfs://a"));
    uris.push_back(String::from_str(&env, "ipfs://b"));
    uris.push_back(String::from_str(&env, "ipfs://c"));

    client.mint_batch(&owner, &uris);

    let events = env.events().all();
    // Exactly one event emitted by the batch mint.
    assert_eq!(events.len(), 1);
}

#[test]
#[should_panic(expected = "Error(Contract, #8)")]
fn test_mint_batch_respects_supply_cap() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup_with_cap(&env, 2);
    let owner = Address::generate(&env);

    let mut uris = soroban_sdk::Vec::new(&env);
    uris.push_back(String::from_str(&env, "ipfs://a"));
    uris.push_back(String::from_str(&env, "ipfs://b"));
    uris.push_back(String::from_str(&env, "ipfs://c"));
    client.mint_batch(&owner, &uris);
}

#[test]
fn test_transfer_batch() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);
    let alice = Address::generate(&env);
    let bob = Address::generate(&env);

    let mut uris = soroban_sdk::Vec::new(&env);
    uris.push_back(String::from_str(&env, "ipfs://a"));
    uris.push_back(String::from_str(&env, "ipfs://b"));
    let ids = client.mint_batch(&alice, &uris);

    let mut token_ids = soroban_sdk::Vec::new(&env);
    token_ids.push_back(ids.get(0).unwrap());
    token_ids.push_back(ids.get(1).unwrap());
    client.transfer_batch(&alice, &bob, &token_ids);

    assert_eq!(client.owner_of(&1), bob);
    assert_eq!(client.owner_of(&2), bob);
}

#[test]
#[should_panic(expected = "Error(Contract, #6)")]
fn test_transfer_batch_not_owner_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);
    let alice = Address::generate(&env);
    let bob = Address::generate(&env);
    let carol = Address::generate(&env);

    client.mint(&alice, &1, &String::from_str(&env, "ipfs://1"), &None, &None);
    client.mint(&bob, &2, &String::from_str(&env, "ipfs://2"), &None, &None);

    let mut token_ids = soroban_sdk::Vec::new(&env);
    token_ids.push_back(1u32);
    token_ids.push_back(2u32);
    // alice does not own token 2
    client.transfer_batch(&alice, &carol, &token_ids);
}


// ---------------------------------------------------------------------------
// Unified approval checks (#1642)
// ---------------------------------------------------------------------------

#[test]
fn test_transfer_accepts_owner() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);
    let alice = Address::generate(&env);
    let bob = Address::generate(&env);

    client.mint(&alice, &1, &String::from_str(&env, "ipfs://1"), &None, &None);
    client.transfer(&alice, &bob, &1);
    assert_eq!(client.owner_of(&1), bob);
}

#[test]
#[should_panic(expected = "Error(Contract, #6)")]
fn test_transfer_rejects_unauthorized_caller() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);
    let alice = Address::generate(&env);
    let bob = Address::generate(&env);
    let carol = Address::generate(&env);

    client.mint(&alice, &1, &String::from_str(&env, "ipfs://1"), &None, &None);
    // carol is neither owner nor operator
    client.transfer(&carol, &bob, &1);
}

#[test]
fn test_transfer_from_accepts_owner() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);
    let alice = Address::generate(&env);
    let bob = Address::generate(&env);

    client.mint(&alice, &1, &String::from_str(&env, "ipfs://1"), &None, &None);
    // Owner can call transfer_from without any approval.
    client.transfer_from(&alice, &alice, &bob, &1);
    assert_eq!(client.owner_of(&1), bob);
}

#[test]
fn test_transfer_from_accepts_approved_spender() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);
    let alice = Address::generate(&env);
    let bob = Address::generate(&env);
    let carol = Address::generate(&env);

    client.mint(&alice, &1, &String::from_str(&env, "ipfs://1"), &None, &None);
    client.approve(&1, &bob);
    client.transfer_from(&bob, &alice, &carol, &1);
    assert_eq!(client.owner_of(&1), carol);
    assert_eq!(client.get_approved(&1), None);
}

#[test]
#[should_panic(expected = "Error(Contract, #7)")]
fn test_transfer_from_rejects_unauthorized_caller() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);
    let alice = Address::generate(&env);
    let bob = Address::generate(&env);
    let carol = Address::generate(&env);

    client.mint(&alice, &1, &String::from_str(&env, "ipfs://1"), &None, &None);
    // carol is neither owner, approved spender, nor operator
    client.transfer_from(&carol, &alice, &bob, &1);
}

#[test]
fn test_transfer_batch_accepts_owner() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);
    let alice = Address::generate(&env);
    let bob = Address::generate(&env);

    client.mint(&alice, &1, &String::from_str(&env, "ipfs://1"), &None, &None);
    client.mint(&alice, &2, &String::from_str(&env, "ipfs://2"), &None, &None);

    let mut token_ids = soroban_sdk::Vec::new(&env);
    token_ids.push_back(1u32);
    token_ids.push_back(2u32);
    client.transfer_batch(&alice, &bob, &token_ids);

    assert_eq!(client.owner_of(&1), bob);
    assert_eq!(client.owner_of(&2), bob);
}

#[test]
#[should_panic(expected = "Error(Contract, #6)")]
fn test_transfer_batch_rejects_unauthorized_caller() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);
    let alice = Address::generate(&env);
    let bob = Address::generate(&env);
    let carol = Address::generate(&env);

    client.mint(&alice, &1, &String::from_str(&env, "ipfs://1"), &None, &None);
    client.mint(&alice, &2, &String::from_str(&env, "ipfs://2"), &None, &None);

    let mut token_ids = soroban_sdk::Vec::new(&env);
    token_ids.push_back(1u32);
    token_ids.push_back(2u32);
    // carol is neither owner nor operator
    client.transfer_batch(&carol, &bob, &token_ids);
}

#[test]
fn test_transfer_accepts_operator() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);
    let alice = Address::generate(&env);
    let bob = Address::generate(&env);
    let operator = Address::generate(&env);

    client.mint(&alice, &1, &String::from_str(&env, "ipfs://1"), &None, &None);
    client.set_approval_for_all(&alice, &operator, &true);
    assert!(client.is_approved_for_all(&alice, &operator));

    client.transfer(&operator, &bob, &1);
    assert_eq!(client.owner_of(&1), bob);
}

#[test]
fn test_transfer_from_accepts_operator() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);
    let alice = Address::generate(&env);
    let bob = Address::generate(&env);
    let operator = Address::generate(&env);

    client.mint(&alice, &1, &String::from_str(&env, "ipfs://1"), &None, &None);
    client.set_approval_for_all(&alice, &operator, &true);

    // Operator can move the token without a per-token approval.
    client.transfer_from(&operator, &alice, &bob, &1);
    assert_eq!(client.owner_of(&1), bob);
}

#[test]
fn test_transfer_batch_accepts_operator() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);
    let alice = Address::generate(&env);
    let bob = Address::generate(&env);
    let operator = Address::generate(&env);

    client.mint(&alice, &1, &String::from_str(&env, "ipfs://1"), &None, &None);
    client.mint(&alice, &2, &String::from_str(&env, "ipfs://2"), &None, &None);
    client.set_approval_for_all(&alice, &operator, &true);

    let mut token_ids = soroban_sdk::Vec::new(&env);
    token_ids.push_back(1u32);
    token_ids.push_back(2u32);
    client.transfer_batch(&operator, &bob, &token_ids);

    assert_eq!(client.owner_of(&1), bob);
    assert_eq!(client.owner_of(&2), bob);
}

#[test]
#[should_panic(expected = "Error(Contract, #6)")]
fn test_transfer_rejects_revoked_operator() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);
    let alice = Address::generate(&env);
    let bob = Address::generate(&env);
    let operator = Address::generate(&env);

    client.mint(&alice, &1, &String::from_str(&env, "ipfs://1"), &None, &None);
    client.set_approval_for_all(&alice, &operator, &true);
    client.set_approval_for_all(&alice, &operator, &false);
    assert!(!client.is_approved_for_all(&alice, &operator));

    client.transfer(&operator, &bob, &1);
}

#[test]
#[should_panic(expected = "Error(Contract, #7)")]
fn test_transfer_from_rejects_revoked_operator() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);
    let alice = Address::generate(&env);
    let bob = Address::generate(&env);
    let operator = Address::generate(&env);

    client.mint(&alice, &1, &String::from_str(&env, "ipfs://1"), &None, &None);
    client.set_approval_for_all(&alice, &operator, &true);
    client.set_approval_for_all(&alice, &operator, &false);

    client.transfer_from(&operator, &alice, &bob, &1);
}

#[test]
#[should_panic(expected = "Error(Contract, #6)")]
fn test_transfer_batch_rejects_revoked_operator() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);
    let alice = Address::generate(&env);
    let bob = Address::generate(&env);
    let operator = Address::generate(&env);

    client.mint(&alice, &1, &String::from_str(&env, "ipfs://1"), &None, &None);
    client.set_approval_for_all(&alice, &operator, &true);
    client.set_approval_for_all(&alice, &operator, &false);

    let mut token_ids = soroban_sdk::Vec::new(&env);
    token_ids.push_back(1u32);
    client.transfer_batch(&operator, &bob, &token_ids);
}

#[test]
fn test_operator_approval_is_scoped_to_owner() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);
    let alice = Address::generate(&env);
    let bob = Address::generate(&env);
    let operator = Address::generate(&env);

    client.mint(&alice, &1, &String::from_str(&env, "ipfs://1"), &None, &None);
    client.mint(&bob, &2, &String::from_str(&env, "ipfs://2"), &None, &None);
    // Operator is approved only for alice's tokens.
    client.set_approval_for_all(&alice, &operator, &true);

    client.transfer(&operator, &bob, &1);
    assert_eq!(client.owner_of(&1), bob);

    // Operator must not be able to move bob's token.
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        client.transfer(&operator, &alice, &2);
    }));
    assert!(result.is_err());
    assert_eq!(client.owner_of(&2), bob);
}


// ---------------------------------------------------------------------------
// Soulbound (#1188)
// ---------------------------------------------------------------------------

fn setup_soulbound(env: &Env) -> (NftContractClient<'_>, Address) {
    let admin = Address::generate(env);
    let addr = env.register_contract(None, NftContract);
    let client = NftContractClient::new(env, &addr);
    client.initialize(
        &admin,
        &String::from_str(env, "Soul"),
        &String::from_str(env, "SBT"),
        &0,
        &None,
        &None,
        &true,
    );
    (client, admin)
}

#[test]
fn test_soulbound_mint_and_burn_ok() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup_soulbound(&env);
    let owner = Address::generate(&env);

    assert!(client.is_soulbound());
    client.mint(&owner, &1, &String::from_str(&env, "ipfs://badge"), &None, &None);
    assert_eq!(client.owner_of(&1), owner);
    client.burn(&owner, &1);
    assert_eq!(client.total_supply(), 0);
}

#[test]
#[should_panic(expected = "Error(Contract, #12)")]
fn test_soulbound_transfer_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup_soulbound(&env);
    let alice = Address::generate(&env);
    let bob = Address::generate(&env);
    client.mint(&alice, &1, &String::from_str(&env, "ipfs://1"), &None, &None);
    client.transfer(&alice, &bob, &1);
}

#[test]
#[should_panic(expected = "Error(Contract, #12)")]
fn test_soulbound_transfer_from_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup_soulbound(&env);
    let alice = Address::generate(&env);
    let bob = Address::generate(&env);
    let carol = Address::generate(&env);
    client.mint(&alice, &1, &String::from_str(&env, "ipfs://1"), &None, &None);
    client.approve(&1, &bob);
    client.transfer_from(&bob, &alice, &carol, &1);
}

/// #1638: soulbound batch transfer is rejected with NonTransferable.
#[test]
#[should_panic(expected = "Error(Contract, #12)")]
fn test_soulbound_transfer_batch_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup_soulbound(&env);
    let alice = Address::generate(&env);
    let bob = Address::generate(&env);

    client.mint(&alice, &1, &String::from_str(&env, "ipfs://1"), &None, &None);
    client.mint(&alice, &2, &String::from_str(&env, "ipfs://2"), &None, &None);

    let mut token_ids = soroban_sdk::Vec::new(&env);
    token_ids.push_back(1u32);
    token_ids.push_back(2u32);
    client.transfer_batch(&alice, &bob, &token_ids);
}

/// #1638: a rejected soulbound transfer leaves owner and approvals untouched.
#[test]
fn test_soulbound_transfer_rejection_preserves_state() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup_soulbound(&env);
    let alice = Address::generate(&env);
    let bob = Address::generate(&env);
    let carol = Address::generate(&env);

    client.mint(&alice, &1, &String::from_str(&env, "ipfs://1"), &None, &None);
    client.approve(&1, &bob);

    // Direct transfer is rejected.
    let direct = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        client.transfer(&alice, &carol, &1);
    }));
    assert!(direct.is_err());
    assert_eq!(client.owner_of(&1), alice);
    assert_eq!(client.get_approved(&1), Some(bob.clone()));

    // Approved transfer_from is rejected.
    let approved = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        client.transfer_from(&bob, &alice, &carol, &1);
    }));
    assert!(approved.is_err());
    assert_eq!(client.owner_of(&1), alice);
    assert_eq!(client.get_approved(&1), Some(bob.clone()));

    // Batch transfer is rejected.
    let mut token_ids = soroban_sdk::Vec::new(&env);
    token_ids.push_back(1u32);
    let batch = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        client.transfer_batch(&alice, &carol, &token_ids);
    }));
    assert!(batch.is_err());
    assert_eq!(client.owner_of(&1), alice);
    assert_eq!(client.get_approved(&1), Some(bob));
}

/// #1638: normal (non-soulbound) transfers still succeed.
#[test]
fn test_non_soulbound_transfers_still_succeed() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);
    let alice = Address::generate(&env);
    let bob = Address::generate(&env);
    let carol = Address::generate(&env);

    assert!(!client.is_soulbound());
    client.mint(&alice, &1, &String::from_str(&env, "ipfs://1"), &None, &None);
    client.mint(&alice, &2, &String::from_str(&env, "ipfs://2"), &None, &None);

    client.transfer(&alice, &bob, &1);
    assert_eq!(client.owner_of(&1), bob);

    client.approve(&2, &bob);
    client.transfer_from(&bob, &alice, &carol, &2);
    assert_eq!(client.owner_of(&2), carol);

    let mut token_ids = soroban_sdk::Vec::new(&env);
    token_ids.push_back(1u32);
    token_ids.push_back(2u32);
    client.transfer_batch(&bob, &carol, &token_ids);
    assert_eq!(client.owner_of(&1), carol);
    assert_eq!(client.owner_of(&2), carol);
}


// ---------------------------------------------------------------------------
// Burn event (#1639)
// ---------------------------------------------------------------------------

/// #1639: burn emits a Burn event carrying the token id, previous owner and caller.
#[test]
fn test_burn_emits_event() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);
    let owner = Address::generate(&env);

    client.mint(&owner, &1, &String::from_str(&env, "ipfs://1"), &None, &None);
    client.burn(&owner, &1);

    let events = env.events().all();
    let burn_event = events
        .iter()
        .find(|(_, topics, _)| {
            topics
                .get(0)
                .map(|t| t == soroban_sdk::Symbol::new(&env, "Burn").into_val(&env))
                .unwrap_or(false)
        })
        .expect("Burn event should be emitted");

    let (_, _, data) = burn_event;
    let (token_id, previous_owner, caller): (u32, Address, Address) =
        soroban_sdk::FromVal::from_val(&env, &data);
    assert_eq!(token_id, 1);
    assert_eq!(previous_owner, owner);
    assert_eq!(caller, owner);
}

/// #1639: no Burn event is emitted when burn authorization fails.
#[test]
fn test_burn_unauthorized_emits_no_event() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);
    let owner = Address::generate(&env);
    let attacker = Address::generate(&env);

    client.mint(&owner, &1, &String::from_str(&env, "ipfs://1"), &None, &None);
    let events_before = env.events().all().len();

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        client.burn(&attacker, &1);
    }));
    assert!(result.is_err());
    assert_eq!(env.events().all().len(), events_before);
    assert_eq!(client.owner_of(&1), owner);
}


// ---------------------------------------------------------------------------
// Token URI validation (#1640)
// ---------------------------------------------------------------------------

/// #1640: mint rejects an empty URI.
#[test]
#[should_panic(expected = "Error(Contract, #3)")]
fn test_mint_empty_uri_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);
    let owner = Address::generate(&env);

    client.mint(&owner, &1, &String::from_str(&env, ""), &None, &None);
}

/// #1640: mint_with_soulbound rejects an empty URI.
#[test]
#[should_panic(expected = "Error(Contract, #3)")]
fn test_mint_with_soulbound_empty_uri_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);
    let owner = Address::generate(&env);

    client.mint_with_soulbound(&owner, &1, &String::from_str(&env, ""), &None, &None);
}

/// #1640: mint_batch rejects a batch containing an empty URI.
#[test]
#[should_panic(expected = "Error(Contract, #3)")]
fn test_mint_batch_empty_uri_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);
    let owner = Address::generate(&env);

    let mut uris = soroban_sdk::Vec::new(&env);
    uris.push_back(String::from_str(&env, "ipfs://a"));
    uris.push_back(String::from_str(&env, ""));
    client.mint_batch(&owner, &uris);
}

/// #1640: a failed batch mint leaves no partial state behind.
#[test]
fn test_mint_batch_empty_uri_is_atomic() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);
    let owner = Address::generate(&env);

    let mut uris = soroban_sdk::Vec::new(&env);
    uris.push_back(String::from_str(&env, "ipfs://a"));
    uris.push_back(String::from_str(&env, ""));
    uris.push_back(String::from_str(&env, "ipfs://c"));

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        client.mint_batch(&owner, &uris);
    }));
    assert!(result.is_err());
    assert_eq!(client.total_supply(), 0);
    assert_eq!(client.balance_of(&owner), 0);
}

/// #1640: non-empty URIs are stored and readable via token_uri.
#[test]
fn test_mint_stores_non_empty_uri() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);
    let owner = Address::generate(&env);

    client.mint(
        &owner,
        &1,
        &String::from_str(&env, "ipfs://token/1"),
        &None,
        &None,
    );
    assert_eq!(
        client.token_uri(&1),
        String::from_str(&env, "ipfs://token/1")
    );

    client.mint_with_soulbound(
        &owner,
        &2,
        &String::from_str(&env, "ipfs://token/2"),
        &None,
        &None,
    );
    assert_eq!(
        client.token_uri(&2),
        String::from_str(&env, "ipfs://token/2")
    );

    let mut uris = soroban_sdk::Vec::new(&env);
    uris.push_back(String::from_str(&env, "ipfs://batch/1"));
    uris.push_back(String::from_str(&env, "ipfs://batch/2"));
    let ids = client.mint_batch(&owner, &uris);
    assert_eq!(
        client.token_uri(&ids.get(0).unwrap()),
        String::from_str(&env, "ipfs://batch/1")
    );
    assert_eq!(
        client.token_uri(&ids.get(1).unwrap()),
        String::from_str(&env, "ipfs://batch/2")
    );
}


// ---------------------------------------------------------------------------
// Enumerable (#1187)
// ---------------------------------------------------------------------------

#[test]
fn test_enumerable_index_integrity() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);
    let alice = Address::generate(&env);
    let bob = Address::generate(&env);

    client.mint(&alice, &10, &String::from_str(&env, "ipfs://10"), &None, &None);
    client.mint(&alice, &20, &String::from_str(&env, "ipfs://20"), &None, &None);
    client.mint(&alice, &30, &String::from_str(&env, "ipfs://30"), &None, &None);

    assert_eq!(client.balance_of(&alice), 3);
    assert_eq!(client.token_of_owner_by_index(&alice, &0), 10);
    assert_eq!(client.token_of_owner_by_index(&alice, &1), 20);
    assert_eq!(client.token_of_owner_by_index(&alice, &2), 30);

    // Transfer middle token → swap-and-pop keeps index integrity.
    client.transfer(&alice, &bob, &20);
    assert_eq!(client.balance_of(&alice), 2);
    assert_eq!(client.balance_of(&bob), 1);
    assert_eq!(client.token_of_owner_by_index(&bob, &0), 20);

    let alice0 = client.token_of_owner_by_index(&alice, &0);
    let alice1 = client.token_of_owner_by_index(&alice, &1);
    let mut alice_ids = [alice0, alice1];
    alice_ids.sort();
    assert_eq!(alice_ids, [10, 30]);

    // Transfer remaining to bob
    client.transfer(&alice, &bob, &10);
    client.transfer(&alice, &bob, &30);
    assert_eq!(client.balance_of(&alice), 0);
    assert_eq!(client.balance_of(&bob), 3);
}


// ---------------------------------------------------------------------------
// Total burned counter (#1637)
// ---------------------------------------------------------------------------

/// total_burned() returns zero on a freshly initialized contract.
#[test]
fn test_total_burned_initially_zero() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);

    assert_eq!(client.total_burned(), 0);
}

/// total_burned() increments by one for each burn.
#[test]
fn test_total_burned_increments_per_burn() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);
    let owner = Address::generate(&env);

    client.mint(&owner, &1, &String::from_str(&env, "ipfs://1"), &None, &None);
    assert_eq!(client.total_burned(), 0);

    client.burn(&owner, &1);
    assert_eq!(client.total_burned(), 1);
    assert_eq!(client.total_supply(), 0);
}

/// total_burned() accumulates across multiple mints and burns.
#[test]
fn test_total_burned_accumulates_across_multiple_burns() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);
    let owner = Address::generate(&env);

    for id in 1u32..=3 {
        client.mint(
            &owner,
            &id,
            &String::from_str(&env, "ipfs://token"),
            &None,
            &None,
        );
    }
    assert_eq!(client.total_supply(), 3);
    assert_eq!(client.total_burned(), 0);

    client.burn(&owner, &1);
    assert_eq!(client.total_burned(), 1);
    assert_eq!(client.total_supply(), 2);

    client.burn(&owner, &2);
    assert_eq!(client.total_burned(), 2);
    assert_eq!(client.total_supply(), 1);

    client.burn(&owner, &3);
    assert_eq!(client.total_burned(), 3);
    assert_eq!(client.total_supply(), 0);
}

/// total_burned() is unaffected by mints and transfers, only burns.
#[test]
fn test_total_burned_unaffected_by_mint_and_transfer() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _) = setup(&env);
    let alice = Address::generate(&env);
    let bob = Address::generate(&env);

    client.mint(&alice, &1, &String::from_str(&env, "ipfs://1"), &None, &None);
    client.mint(&alice, &2, &String::from_str(&env, "ipfs://2"), &None, &None);
    client.transfer(&alice, &bob, &1);

    assert_eq!(client.total_burned(), 0);

    client.burn(&bob, &1);
    assert_eq!(client.total_burned(), 1);
    assert_eq!(client.total_supply(), 1);
}