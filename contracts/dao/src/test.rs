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
    Address, Env, String, Vec,
    testutils::{Address as _, Ledger as _},
    token::StellarAssetClient,
    vec,
};
use soroban_token_template::{TokenContract, TokenContractClient};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Standard test setup: voting_period=100, quorum=500, no bond, adaptive quorum disabled.
/// Default setup: voting_period=100, quorum=500 (absolute), quorum_bps=0, execution_delay=0.
fn setup(env: &Env) -> (DaoContractClient, Address, Address, Address) {
    setup_with_params(env, 500, 0, 0)
}

/// Setup with explicit quorum (absolute), quorum_bps (percentage), and execution_delay.
///
/// The governance token is `soroban-token-template`, not a bare Stellar
/// Asset Contract: the quorum_bps check needs `total_supply`, which is not
/// part of the SEP-41 `TokenInterface` a SAC exposes.
fn setup_with_params(
    env: &Env,
    quorum: i128,
    quorum_bps: u32,
    execution_delay: u32,
) -> (DaoContractClient, Address, Address, Address) {
    let admin = Address::generate(env);
    let token_addr = env.register_contract(None, TokenContract);
    TokenContractClient::new(env, &token_addr).initialize(
        &admin,
        &String::from_str(env, "Governance Token"),
        &String::from_str(env, "GOV"),
        &7u32,
        &None,
    );

    let addr = env.register_contract(None, DaoContract);
    let client = DaoContractClient::new(env, &addr);
    // proposal_bond=0, min/max_quorum_bps=0 → adaptive quorum disabled
    client.initialize(&admin, &token, &100, &500, &0, &0, &0);

    (client, admin, token, addr)
}

/// Setup with a non-zero proposal bond.
fn setup_with_bond(env: &Env, bond: i128) -> (DaoContractClient, Address, Address, Address) {
    let admin = Address::generate(env);
    let sac = env.register_stellar_asset_contract_v2(admin.clone());
    let token = sac.address();

    let addr = env.register_contract(None, DaoContract);
    let client = DaoContractClient::new(env, &addr);
    client.initialize(&admin, &token, &100, &500, &bond, &0, &0);

    (client, admin, token, addr)
}

/// Setup with adaptive quorum enabled.
fn setup_adaptive(env: &Env, min_bps: u32, max_bps: u32) -> (DaoContractClient, Address, Address, Address) {
    let admin = Address::generate(env);
    let sac = env.register_stellar_asset_contract_v2(admin.clone());
    let token = sac.address();

    let addr = env.register_contract(None, DaoContract);
    let client = DaoContractClient::new(env, &addr);
    client.initialize(&admin, &token, &100, &500, &0, &min_bps, &max_bps);
    client.initialize(&admin, &token_addr, &100, &quorum, &quorum_bps, &execution_delay);

    (client, admin, token_addr, addr)
}

/// Backwards-compatible helper used by legacy tests that do not care about execution_delay.
fn setup_with_quorum_bps(
    env: &Env,
    quorum: i128,
    quorum_bps: u32,
) -> (DaoContractClient, Address, Address, Address) {
    setup_with_params(env, quorum, quorum_bps, 0)
}

fn mint_tokens(env: &Env, token: &Address, admin: &Address, to: &Address, amount: i128) {
    let _ = admin;
    TokenContractClient::new(env, token).mint(to, &amount);
}

/// Helper: create a plain proposal (no action payload).
fn create_plain_proposal(
    client: &DaoContractClient,
    env: &Env,
    proposer: &Address,
) -> u32 {
    client.create_proposal(
        proposer,
        &String::from_str(env, "P"),
        &String::from_str(env, "D"),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
    )
}

/// Helper: create a proposal with an explicit voting type and tier.
fn create_typed_proposal(
    client: &DaoContractClient,
    env: &Env,
    proposer: &Address,
    title: &str,
    voting_type: VotingType,
    tier: ProposalTier,
) -> u32 {
    client.create_proposal(
        proposer,
        &String::from_str(env, title),
        &String::from_str(env, "D"),
        &None,
        &None,
        &None,
        &Some(voting_type),
        &None,
        &Some(tier),
    )
}

/// Helper: create a multi-choice proposal.
fn create_multi_choice_proposal(
    client: &DaoContractClient,
    env: &Env,
    proposer: &Address,
    title: &str,
    choices: &Vec<Symbol>,
) -> u32 {
    client.create_proposal(
        proposer,
        &String::from_str(env, title),
        &String::from_str(env, "D"),
        &None,
        &None,
        &None,
        &None,
        &Some(choices.clone()),
        &None,
    )
}

/// Integer square root used to independently verify quadratic tallies.
fn isqrt(n: i128) -> i128 {
    if n <= 0 {
        return 0;
    }
    let mut x = n;
    let mut y = (x + 1) / 2;
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
}

// ---------------------------------------------------------------------------
// Core lifecycle tests
// Existing tests (updated for new initialize signature)
// ---------------------------------------------------------------------------

#[test]
fn test_initialize() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _, _, _) = setup(&env);
    assert_eq!(client.proposal_count(), 0);
}

#[test]
#[should_panic(expected = "Error(Contract, #2)")]
fn test_initialize_twice_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);
    client.initialize(&admin, &token, &100, &500, &0, &0, &0);
    client.initialize(&admin, &token, &100, &500, &0, &0);
}

#[test]
fn test_create_proposal() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);

    mint_tokens(&env, &token, &admin, &admin, 1_000);

    let id = client.create_proposal(
        &admin,
        &String::from_str(&env, "Upgrade Protocol"),
        &String::from_str(&env, "Upgrade to v2"),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
    );
    assert_eq!(id, 0);
    assert_eq!(client.proposal_count(), 1);

    let proposal = client.get_proposal(&0);
    assert_eq!(proposal.state, ProposalState::Active);
    assert_eq!(proposal.yes_votes, 0);
    assert_eq!(proposal.no_votes, 0);
    assert_eq!(proposal.bond_amount, 0);
    // #1102: total_supply_at_creation should now be the real supply, not i128::MAX.
    assert_eq!(proposal.total_supply_at_creation, 1_000);
}

#[test]
#[should_panic(expected = "Error(Contract, #10)")]
fn test_create_proposal_no_tokens_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _, _, _) = setup(&env);

    let proposer = Address::generate(&env);
    client.create_proposal(
        &proposer,
        &String::from_str(&env, "Bad Proposal"),
        &String::from_str(&env, "no tokens"),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
    );
}

#[test]
fn test_vote_yes() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = create_plain_proposal(&client, &env, &admin);

    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 600);
    client.vote(&voter, &id, &true);

    let proposal = client.get_proposal(&id);
    assert_eq!(proposal.yes_votes, 600);
    assert_eq!(proposal.no_votes, 0);
}

#[test]
fn test_vote_no() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = create_plain_proposal(&client, &env, &admin);

    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 300);
    client.vote(&voter, &id, &false);

    let proposal = client.get_proposal(&id);
    assert_eq!(proposal.yes_votes, 0);
    assert_eq!(proposal.no_votes, 300);
}

#[test]
#[should_panic(expected = "Error(Contract, #7)")]
fn test_vote_twice_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = create_plain_proposal(&client, &env, &admin);

    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 100);
    client.vote(&voter, &id, &true);
    client.vote(&voter, &id, &true);
}

/// Full happy-path with execution_delay=0: vote → queue → execute in sequence.
#[test]
fn test_execute_proposal_passes() {
    let env = Env::default();
    env.mock_all_auths();
    // execution_delay=0: execute immediately after deadline.
    let (client, admin, token, _) = setup_with_params(&env, 500, 0, 0);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = create_plain_proposal(&client, &env, &admin);

    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 600);
    client.vote(&voter, &id, &true);

    // Advance past voting deadline (voting_period = 100).
    let deadline = client.get_proposal(&id).deadline;
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);

    // With delay=0, queue sets execution_eta = deadline + 0 = deadline, which is ≤ current.
    client.queue_proposal(&id);
    assert_eq!(client.get_proposal(&id).state, ProposalState::Queued);

    client.execute_proposal(&id);
    assert_eq!(client.get_proposal(&id).state, ProposalState::Executed);
}

#[test]
#[should_panic(expected = "Error(Contract, #6)")]
fn test_queue_before_deadline_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = create_plain_proposal(&client, &env, &admin);

    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 600);
    client.vote(&voter, &id, &true);
    client.execute_proposal(&id);
    // Do NOT advance past deadline — queue_proposal should return DeadlineNotReached (#6).
    client.queue_proposal(&id);
}

#[test]
#[should_panic(expected = "Error(Contract, #8)")]
fn test_queue_quorum_not_met_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = create_plain_proposal(&client, &env, &admin);

    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 100); // 100 < 500 quorum
    client.vote(&voter, &id, &true);

    let deadline = client.get_proposal(&id).deadline;
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);
    client.queue_proposal(&id);
}

#[test]
fn test_cancel_proposal() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = create_plain_proposal(&client, &env, &admin);

    client.cancel_proposal(&id);
    assert_eq!(client.get_proposal(&id).state, ProposalState::Cancelled);
}

#[test]
#[should_panic(expected = "Error(Contract, #5)")]
fn test_cancel_already_executed_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup_with_params(&env, 500, 0, 0);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = create_plain_proposal(&client, &env, &admin);

    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 600);
    client.vote(&voter, &id, &true);

    let deadline = client.get_proposal(&id).deadline;
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);
    client.execute_proposal(&id);

    client.cancel_proposal(&id);
}

// ---------------------------------------------------------------------------
// Issue #1106 — Proposal bond tests
// ---------------------------------------------------------------------------

#[test]
fn test_bond_escrowed_on_create() {
    let env = Env::default();
    env.mock_all_auths();
    let bond = 200_i128;
    let (client, admin, token, dao_addr) = setup_with_bond(&env, bond);

    mint_tokens(&env, &token, &admin, &admin, 1_000);

    let before_dao = soroban_sdk::token::Client::new(&env, &token).balance(&dao_addr);
    create_plain_proposal(&client, &env, &admin);
    let after_dao = soroban_sdk::token::Client::new(&env, &token).balance(&dao_addr);

    assert_eq!(after_dao - before_dao, bond, "bond should be held by DAO");
    let proposal = client.get_proposal(&0);
    assert_eq!(proposal.bond_amount, bond);
}

#[test]
fn test_bond_refunded_on_execution() {
    let env = Env::default();
    env.mock_all_auths();
    let bond = 200_i128;
    let (client, admin, token, _) = setup_with_bond(&env, bond);

    mint_tokens(&env, &token, &admin, &admin, 2_000);

    let id = create_plain_proposal(&client, &env, &admin);

    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 600);
    client.vote(&voter, &id, &true);

    let deadline = client.get_proposal(&id).deadline;
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);

    let before = soroban_sdk::token::Client::new(&env, &token).balance(&admin);
    client.execute_proposal(&id);
    let after = soroban_sdk::token::Client::new(&env, &token).balance(&admin);

    assert_eq!(after - before, bond, "bond should be refunded to proposer");
}

#[test]
fn test_bond_slashed_on_quorum_failure() {
    let env = Env::default();
    env.mock_all_auths();
    let bond = 200_i128;
    let (client, admin, token, _) = setup_with_bond(&env, bond);

    mint_tokens(&env, &token, &admin, &admin, 2_000);
    let id = create_plain_proposal(&client, &env, &admin);

    // Vote only 100 — below quorum of 500.
    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 100);
    client.vote(&voter, &id, &true);

    let deadline = client.get_proposal(&id).deadline;
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);

    let before_admin = soroban_sdk::token::Client::new(&env, &token).balance(&admin);
    // execute_proposal returns QuorumNotMet but still slashes the bond.
    let result = client.try_execute_proposal(&id);
    assert!(result.is_err(), "should fail with QuorumNotMet");

    let after_admin = soroban_sdk::token::Client::new(&env, &token).balance(&admin);
    assert_eq!(after_admin - before_admin, bond, "bond should be slashed to admin treasury");
}

#[test]
#[should_panic(expected = "Error(Contract, #11)")]
fn test_create_proposal_insufficient_bond_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let bond = 500_i128;
    let (client, admin, token, _) = setup_with_bond(&env, bond);

    // Mint only 100 — less than the 500-token bond requirement.
    mint_tokens(&env, &token, &admin, &admin, 100);
    create_plain_proposal(&client, &env, &admin);
}

// ---------------------------------------------------------------------------
// Issue #1108 — Executable action payload tests
// ---------------------------------------------------------------------------

#[test]
fn test_create_proposal_with_action_payload_stored() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);
    mint_tokens(&env, &token, &admin, &admin, 1_000);

    // Register a dummy target contract just to capture the address.
    let target = Address::generate(&env);
    let function = Symbol::new(&env, "transfer");
    let args: soroban_sdk::Vec<soroban_sdk::Val> = vec![&env];

    let id = client.create_proposal(
        &admin,
        &String::from_str(&env, "Fund transfer"),
        &String::from_str(&env, "Send tokens"),
        &Some(target.clone()),
        &Some(function.clone()),
        &Some(args.clone()),
        &None,
        &None,
        &None,
    );

    let proposal = client.get_proposal(&id);
    assert_eq!(proposal.action_target, Some(target));
    assert_eq!(proposal.action_function, Some(function));
    assert!(proposal.action_args.is_some());
}

// ---------------------------------------------------------------------------
// Issue #1107 — Adaptive quorum tests
// ---------------------------------------------------------------------------

#[test]
fn test_adaptive_quorum_updates_after_execution() {
    let env = Env::default();
    env.mock_all_auths();
    // Enable adaptive quorum: 1000–9000 bps (10%–90%)
    let (client, admin, token, _) = setup_adaptive(&env, 1_000, 9_000);

    mint_tokens(&env, &token, &admin, &admin, 2_000);

    let initial_ema = client.current_quorum_bps();

    let id = create_plain_proposal(&client, &env, &admin);
    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 600);
    client.vote(&voter, &id, &true);

    let deadline = client.get_proposal(&id).deadline;
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);
    client.queue_proposal(&id);
    client.execute_proposal(&id);

    let updated_ema = client.current_quorum_bps();
    // EMA must change and remain within bounds.
    assert!(updated_ema >= 1_000, "ema below min");
    assert!(updated_ema <= 9_000, "ema above max");
    // With quorum=500 and total_votes=600, participation BPS = 10_000; EMA
    // should have moved upward from the midpoint of 5000.
    assert_ne!(updated_ema, initial_ema, "EMA should have changed");
}

#[test]
fn test_adaptive_quorum_disabled_when_bounds_zero() {
    let env = Env::default();
    env.mock_all_auths();
    // Both bounds zero → adaptive quorum disabled
    let (client, admin, token, _) = setup(&env);
    mint_tokens(&env, &token, &admin, &admin, 2_000);

    let initial_ema = client.current_quorum_bps();
    assert_eq!(initial_ema, 0, "EMA should start at 0 when disabled");

    let id = create_plain_proposal(&client, &env, &admin);
    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 600);
    client.vote(&voter, &id, &true);

    let deadline = client.get_proposal(&id).deadline;
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);
    client.execute_proposal(&id);

    assert_eq!(
        client.current_quorum_bps(),
        0,
        "EMA should remain 0 when adaptive quorum is disabled"
    );
}

#[test]
fn test_adaptive_quorum_clamped_to_min() {
    let env = Env::default();
    env.mock_all_auths();
    // Narrow band: 4000–6000 bps
    let (client, admin, token, _) = setup_adaptive(&env, 4_000, 6_000);
    mint_tokens(&env, &token, &admin, &admin, 2_000);

    // Run several low-participation proposals to push EMA toward min.
    for _ in 0..5u32 {
        let id = create_plain_proposal(&client, &env, &admin);
        // Vote exactly at quorum (500) → 100% participation BPS = 10_000.
        // Actually use a voter with just above quorum to test clamping.
        // Use a tiny voter (participation BPS = 0) — quorum not met path.
        let deadline = client.get_proposal(&id).deadline;
        env.ledger().with_mut(|l| l.sequence_number = deadline + 1);
        // Don't vote — quorum will not be met, slash path, EMA gets 0.
        let _ = client.try_execute_proposal(&id);
    }

    let ema = client.current_quorum_bps();
    assert!(ema >= 4_000, "EMA must not go below min_quorum_bps");
    assert!(ema <= 6_000, "EMA must not exceed max_quorum_bps");
}

#[test]
fn test_total_votes_invariant() {
    // yes_votes + no_votes == total_votes always holds.
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = create_plain_proposal(&client, &env, &admin);

    let v1 = Address::generate(&env);
    let v2 = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &v1, 300);
    mint_tokens(&env, &token, &admin, &v2, 400);

    client.vote(&v1, &id, &true);
    client.vote(&v2, &id, &false);

    let p = client.get_proposal(&id);
    assert_eq!(p.yes_votes + p.no_votes, 700);
    // cancel_proposal only works on Active proposals.
    client.cancel_proposal(&id);
}

// ---------------------------------------------------------------------------
// #830 — Proposer self-cancellation
// ---------------------------------------------------------------------------

/// Proposer can cancel their own proposal before any votes are cast.
#[test]
fn test_proposer_cancel_pre_vote_succeeds() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = client.create_proposal(
        &admin,
        &String::from_str(&env, "Mistake"),
        &String::from_str(&env, "Oops"),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
    );

    // No votes cast yet — proposer self-cancel should succeed.
    client.proposer_cancel_proposal(&admin, &id);
    assert_eq!(client.get_proposal(&id).state, ProposalState::Cancelled);
}

/// Proposer self-cancel is rejected once any vote has been cast.
#[test]
#[should_panic(expected = "Error(Contract, #11)")]
fn test_proposer_cancel_after_vote_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = client.create_proposal(
        &admin,
        &String::from_str(&env, "P"),
        &String::from_str(&env, "D"),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
    );

    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 600);
    client.vote(&voter, &id, &true);

    // At least one vote cast — proposer self-cancel must be rejected.
    client.proposer_cancel_proposal(&admin, &id);
}

/// A non-proposer cannot use `proposer_cancel_proposal`.
#[test]
#[should_panic(expected = "Error(Contract, #1)")]
fn test_proposer_cancel_wrong_caller_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = client.create_proposal(
        &admin,
        &String::from_str(&env, "P"),
        &String::from_str(&env, "D"),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
    );

    let impostor = Address::generate(&env);
    // impostor is not the original proposer
    client.proposer_cancel_proposal(&impostor, &id);
}

/// Proposer self-cancel fails on an already-cancelled proposal.
#[test]
#[should_panic(expected = "Error(Contract, #5)")]
fn test_proposer_cancel_already_cancelled_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = client.create_proposal(
        &admin,
        &String::from_str(&env, "P"),
        &String::from_str(&env, "D"),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
    );

    client.proposer_cancel_proposal(&admin, &id);
    // Second call on an already-cancelled proposal must fail.
    client.proposer_cancel_proposal(&admin, &id);
}

// ---------------------------------------------------------------------------
// #1321 — Proposal cancellation by proposer before voting opens
// ---------------------------------------------------------------------------

/// Proposer can cancel their own proposal before voting starts, and the bond
/// is refunded.
#[test]
fn test_cancel_proposal_by_proposer_pre_vote_refunds_bond() {
    let env = Env::default();
    env.mock_all_auths();
    let bond = 200_i128;
    let (client, admin, token, _) = setup_with_bond(&env, bond);

    mint_tokens(&env, &token, &admin, &admin, 2_000);

    // Open a review window before voting starts (#1441).
    client.set_voting_delay(&admin, &10);

    let before = soroban_sdk::token::Client::new(&env, &token).balance(&admin);
    let id = create_plain_proposal(&client, &env, &admin);
    let after_create = soroban_sdk::token::Client::new(&env, &token).balance(&admin);
    assert_eq!(before - after_create, bond, "bond should be escrowed");

    // Voting has not started yet — proposer cancels.
    client.cancel_proposal(&admin, &id);

    assert_eq!(client.get_proposal(&id).state, ProposalState::Cancelled);
    let after_cancel = soroban_sdk::token::Client::new(&env, &token).balance(&admin);
    assert_eq!(after_cancel, before, "bond should be refunded on cancel");
}

/// cancel_proposal is rejected once voting has started.
#[test]
#[should_panic(expected = "Error(Contract, #21)")]
fn test_cancel_proposal_after_voting_started_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);

    client.set_voting_delay(&admin, &10);
    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = create_plain_proposal(&client, &env, &admin);

    // Advance to the voting start ledger.
    let voting_start = client.get_proposal(&id).voting_start;
    env.ledger().with_mut(|l| l.sequence_number = voting_start);

    client.cancel_proposal(&admin, &id);
}

/// A non-proposer cannot cancel a proposal via cancel_proposal.
#[test]
#[should_panic(expected = "Error(Contract, #20)")]
fn test_cancel_proposal_wrong_caller_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);

    client.set_voting_delay(&admin, &10);
    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = create_plain_proposal(&client, &env, &admin);

    let impostor = Address::generate(&env);
    client.cancel_proposal(&impostor, &id);
}

// ---------------------------------------------------------------------------
// #1320 — Emergency security council fast-track
// ---------------------------------------------------------------------------

/// The configured security council can fast-track a proposal, bypassing the
/// standard voting duration and timelock.
#[test]
fn test_emergency_execute_proposal_by_council_succeeds() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup_with_params(&env, 500, 0, 50);

    let council = Address::generate(&env);
    client.set_security_council(&admin, &Some(council.clone()));

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = create_plain_proposal(&client, &env, &admin);

    // No votes, no waiting — council executes immediately.
    client.emergency_execute_proposal(&council, &id);

    assert_eq!(client.get_proposal(&id).state, ProposalState::Executed);
}

/// A caller that is not the configured security council cannot fast-track.
#[test]
#[should_panic(expected = "Error(Contract, #1)")]
fn test_emergency_execute_proposal_wrong_caller_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup_with_params(&env, 500, 0, 50);

    let council = Address::generate(&env);
    client.set_security_council(&admin, &Some(council.clone()));

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = create_plain_proposal(&client, &env, &admin);

    let impostor = Address::generate(&env);
    client.emergency_execute_proposal(&impostor, &id);
}

/// emergency_execute_proposal fails when no security council is configured.
#[test]
#[should_panic(expected = "Error(Contract, #1)")]
fn test_emergency_execute_proposal_no_council_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup_with_params(&env, 500, 0, 50);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = create_plain_proposal(&client, &env, &admin);

    let caller = Address::generate(&env);
    client.emergency_execute_proposal(&caller, &id);
}

// ---------------------------------------------------------------------------
// #829 — quorum_bps (percentage-based quorum)
// ---------------------------------------------------------------------------

/// Proposal passes when participation meets both absolute quorum and quorum_bps.
///
/// Setup: total supply = 1_000, quorum_bps = 5_000 (50%).
/// Voter holds 600 tokens (60% > 50%) and votes yes → should queue and execute.
#[test]
fn test_execute_meets_quorum_bps() {
    let env = Env::default();
    env.mock_all_auths();
    // quorum=0 (disabled), quorum_bps=5_000 (50% of supply required).
    let (client, admin, token, _) = setup_with_quorum_bps(&env, 0, 5_000);

    // `create_proposal` requires the proposer to hold a nonzero balance, so
    // admin needs *some* tokens to propose — but those must not count toward
    // total supply when quorum_bps is checked at execution time, so admin
    // burns them again immediately after creating the proposal. Final total
    // supply = 600 (all held by `voter`).
    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = client.create_proposal(
        &admin,
        &String::from_str(&env, "P"),
        &String::from_str(&env, "D"),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
    );
    soroban_sdk::token::Client::new(&env, &token).burn(&admin, &1_000);

    let voter = Address::generate(&env);
    // Voter gets all 600 tokens of the remaining total supply: 600/600 = 100% ≥ 50%.
    mint_tokens(&env, &token, &admin, &voter, 600);
    client.vote(&voter, &id, &true);

    let deadline = client.get_proposal(&id).deadline;
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);

    // 600 / 600 = 100% ≥ 50% → quorum_bps met, should queue then execute.
    client.queue_proposal(&id);
    client.execute_proposal(&id);
    assert_eq!(client.get_proposal(&id).state, ProposalState::Executed);
}

/// Proposal is rejected when participation is below quorum_bps.
///
/// Setup: total supply = 2_000, quorum_bps = 5_000 (50%).
/// Voter holds 500 tokens (25% < 50%) → QuorumNotMet.
#[test]
#[should_panic(expected = "Error(Contract, #8)")]
fn test_execute_below_quorum_bps_fails() {
    let env = Env::default();
    env.mock_all_auths();
    // quorum=0, quorum_bps=5_000 (50%).
    let (client, admin, token, _) = setup_with_quorum_bps(&env, 0, 5_000);

    // Mint 2_000 total: 1_500 to admin (won't vote), 500 to voter.
    mint_tokens(&env, &token, &admin, &admin, 1_500);
    let id = client.create_proposal(
        &admin,
        &String::from_str(&env, "P"),
        &String::from_str(&env, "D"),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
    );

    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 500); // total supply = 2_000
    client.vote(&voter, &id, &true); // 500/2_000 = 25% < 50%

    let deadline = client.get_proposal(&id).deadline;
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);
    client.queue_proposal(&id); // must panic with QuorumNotMet (#8)
}

/// Both absolute quorum and quorum_bps are enforced simultaneously.
#[test]
fn test_execute_both_quorums_met() {
    let env = Env::default();
    env.mock_all_auths();
    // quorum=300 (absolute), quorum_bps=2_500 (25%).
    let (client, admin, token, _) = setup_with_quorum_bps(&env, 300, 2_500);

    // Total supply = 1_000: voter gets 400 (40% ≥ 25%, and 400 ≥ 300).
    mint_tokens(&env, &token, &admin, &admin, 600);
    let id = client.create_proposal(
        &admin,
        &String::from_str(&env, "P"),
        &String::from_str(&env, "D"),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
    );

    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 400);
    client.vote(&voter, &id, &true);

    let deadline = client.get_proposal(&id).deadline;
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);

    client.queue_proposal(&id);
    client.execute_proposal(&id);
    assert_eq!(client.get_proposal(&id).state, ProposalState::Executed);
}

/// `initialize` rejects quorum_bps > 10_000.
#[test]
#[should_panic(expected = "Error(Contract, #12)")]
fn test_initialize_invalid_quorum_bps_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let sac = env.register_stellar_asset_contract_v2(admin.clone());
    let token = sac.address();
    let addr = env.register_contract(None, DaoContract);
    let client = DaoContractClient::new(&env, &addr);
    // quorum_bps = 10_001 is out of range
    client.initialize(&admin, &token, &100, &500, &10_001, &0);
}

// ---------------------------------------------------------------------------
// #941 — VotingClosed error for post-deadline voting
// ---------------------------------------------------------------------------

/// vote() returns VotingClosed (not DeadlineNotReached) when deadline has passed.
#[test]
#[should_panic(expected = "Error(Contract, #13)")]
fn test_vote_after_deadline_returns_voting_closed() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = client.create_proposal(
        &admin,
        &String::from_str(&env, "P"),
        &String::from_str(&env, "D"),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
    );

    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 600);

    // Advance past voting deadline (voting_period = 100)
    let deadline = client.get_proposal(&id).deadline;
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);

    // vote() after deadline should return VotingClosed (error code #13)
    client.vote(&voter, &id, &true);
}

// ---------------------------------------------------------------------------
// #942 — Snapshot voting power to prevent flash-loan attacks
// ---------------------------------------------------------------------------

/// Voting weight is capped by the total supply at proposal creation time,
/// preventing flash-loan style vote manipulation.
#[test]
fn test_flash_loan_voting_weight_capped() {
    let env = Env::default();
    env.mock_all_auths();
    // quorum=100 (low to ensure pass), quorum_bps=0 (disabled).
    let (client, admin, token, _) = setup_with_quorum_bps(&env, 100, 0);

    // Initial total supply = 1_000 (mint to admin only)
    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = client.create_proposal(
        &admin,
        &String::from_str(&env, "P"),
        &String::from_str(&env, "D"),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
    );

    // Verify proposal captured total_supply_at_creation = 1_000
    let proposal = client.get_proposal(&id);
    assert_eq!(proposal.total_supply_at_creation, 1_000);

    let voter = Address::generate(&env);
    // Mint a huge amount to simulate a flash loan (total supply becomes 10_000)
    mint_tokens(&env, &token, &admin, &voter, 9_000); // voter now has 9_000, total supply = 10_000

    // Vote with the inflated balance — weight should be capped at snapshot supply (1_000).
    client.vote(&voter, &id, &true);

    // Voting weight should be capped at total_supply_at_creation (1_000), not the actual balance (9_000)
    let proposal_after = client.get_proposal(&id);
    assert_eq!(proposal_after.yes_votes, 1_000); // capped, not 9_000
    assert_eq!(proposal_after.no_votes, 0);
}

/// Voting weight respects the snapshot even when checking execution quorum.
#[test]
fn test_quorum_bps_uses_snapshot() {
    let env = Env::default();
    env.mock_all_auths();
    // quorum=0 (disabled), quorum_bps=5_000 (50% of supply at proposal time).
    let (client, admin, token, _) = setup_with_quorum_bps(&env, 0, 5_000);

    // Initial supply = 1_000
    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = client.create_proposal(
        &admin,
        &String::from_str(&env, "P"),
        &String::from_str(&env, "D"),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
    );

    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 600);
    client.vote(&voter, &id, &true);

    // At vote time: 600/1_600 = 37.5% < 50% (would fail if using live supply)
    // But with snapshot: 600/1_000 = 60% ≥ 50% (should pass)

    let deadline = client.get_proposal(&id).deadline;
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);

    // Should queue and execute successfully using the snapshot (600/1_000 = 60% ≥ 50%)
    client.queue_proposal(&id);
    client.execute_proposal(&id);
    assert_eq!(client.get_proposal(&id).state, ProposalState::Executed);
}

// ---------------------------------------------------------------------------
// #1102 — Fix percentage quorum calculation and total_supply_at_creation
// ---------------------------------------------------------------------------

/// create_proposal stores the real total supply, not i128::MAX.
#[test]
fn test_create_proposal_captures_real_total_supply() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);

    mint_tokens(&env, &token, &admin, &admin, 5_000);
    let id = client.create_proposal(
        &admin,
        &String::from_str(&env, "Supply Check"),
        &String::from_str(&env, "Verifies snapshot"),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
    );

    let proposal = client.get_proposal(&id);
    // Must be the real supply (5_000), not i128::MAX.
    assert_eq!(proposal.total_supply_at_creation, 5_000);
    assert_ne!(proposal.total_supply_at_creation, i128::MAX);
}

/// quorum_bps calculation correctly uses the snapshot supply, not live supply.
/// Minting tokens after proposal creation must not affect the quorum check.
#[test]
fn test_quorum_bps_uses_creation_snapshot_not_live_supply() {
    let env = Env::default();
    env.mock_all_auths();
    // quorum=0, quorum_bps=5_000 (50%).
    let (client, admin, token, _) = setup_with_quorum_bps(&env, 0, 5_000);

    // At proposal creation: total supply = 1_000.
    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = client.create_proposal(
        &admin,
        &String::from_str(&env, "P"),
        &String::from_str(&env, "D"),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
    );
    assert_eq!(client.get_proposal(&id).total_supply_at_creation, 1_000);

    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 600);
    client.vote(&voter, &id, &true);

    // After voting, inflate total supply massively — must not affect quorum check.
    let whale = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &whale, 100_000);

    let deadline = client.get_proposal(&id).deadline;
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);

    // Quorum check: 600 * 10_000 >= 5_000 * 1_000 → 6_000_000 >= 5_000_000 → pass.
    client.queue_proposal(&id);
    client.execute_proposal(&id);
    assert_eq!(client.get_proposal(&id).state, ProposalState::Executed);
}

// ---------------------------------------------------------------------------
// #1103 — Token locking prevents flash-loan vote manipulation
// ---------------------------------------------------------------------------

/// Tokens are physically transferred into the DAO contract on vote(),
/// proving the anti-flash-loan lock is in effect.
#[test]
fn test_tokens_locked_in_dao_on_vote() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, dao_addr) = setup_with_quorum_bps(&env, 100, 0);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = client.create_proposal(
        &admin,
        &String::from_str(&env, "P"),
        &String::from_str(&env, "D"),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
    );

    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 600);

    let token_client = soroban_sdk::token::Client::new(&env, &token);

    // Before vote: voter holds 600, DAO holds 0.
    assert_eq!(token_client.balance(&voter), 600);
    assert_eq!(token_client.balance(&dao_addr), 0);

    client.vote(&voter, &id, &true);

    // After vote: voter holds 0, DAO holds 600.
    assert_eq!(token_client.balance(&voter), 0);
    assert_eq!(token_client.balance(&dao_addr), 600);
}

/// After the voting deadline, voter can reclaim their locked tokens via unlock_tokens().
#[test]
fn test_unlock_tokens_after_deadline() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, dao_addr) = setup_with_params(&env, 100, 0, 0);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = client.create_proposal(
        &admin,
        &String::from_str(&env, "P"),
        &String::from_str(&env, "D"),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
    );

    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 600);
    client.vote(&voter, &id, &true);

    let deadline = client.get_proposal(&id).deadline;
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);

    let token_client = soroban_sdk::token::Client::new(&env, &token);

    // Before unlock: voter has 0, DAO has 600.
    assert_eq!(token_client.balance(&voter), 0);
    assert_eq!(token_client.balance(&dao_addr), 600);

    client.unlock_tokens(&voter, &id);

    // After unlock: voter has 600 back, DAO has 0.
    assert_eq!(token_client.balance(&voter), 600);
    assert_eq!(token_client.balance(&dao_addr), 0);
}

/// unlock_tokens is rejected while the voting window is still open.
#[test]
#[should_panic(expected = "Error(Contract, #17)")]
fn test_unlock_tokens_during_voting_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = client.create_proposal(
        &admin,
        &String::from_str(&env, "P"),
        &String::from_str(&env, "D"),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
    );

    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 600);
    client.vote(&voter, &id, &true);

    // Voting still open — unlock must fail with VotingStillOpen (#17).
    client.unlock_tokens(&voter, &id);
}

// ---------------------------------------------------------------------------
// #1104 — Execution timelock
// ---------------------------------------------------------------------------

/// execute_proposal is rejected before the execution timelock expires.
#[test]
#[should_panic(expected = "Error(Contract, #14)")]
fn test_execute_before_timelock_expiry_fails() {
    let env = Env::default();
    env.mock_all_auths();
    // execution_delay = 50 ledgers.
    let (client, admin, token, _) = setup_with_params(&env, 100, 0, 50);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = client.create_proposal(
        &admin,
        &String::from_str(&env, "P"),
        &String::from_str(&env, "D"),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
    );

    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 600);
    client.vote(&voter, &id, &true);

    let deadline = client.get_proposal(&id).deadline;
    // Advance past voting deadline but NOT past execution_eta (deadline + 50).
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);

    client.queue_proposal(&id);

    // execution_eta = deadline + 50; current = deadline + 1 → too early.
    client.execute_proposal(&id); // must panic with TimelockNotExpired (#14)
}

/// execute_proposal succeeds once the execution timelock has fully elapsed.
#[test]
fn test_execute_after_timelock_succeeds() {
    let env = Env::default();
    env.mock_all_auths();
    // execution_delay = 50 ledgers.
    let (client, admin, token, _) = setup_with_params(&env, 100, 0, 50);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = client.create_proposal(
        &admin,
        &String::from_str(&env, "P"),
        &String::from_str(&env, "D"),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
    );

    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 600);
    client.vote(&voter, &id, &true);

    let deadline = client.get_proposal(&id).deadline;

    // Queue: advance just past voting deadline.
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);
    client.queue_proposal(&id);

    let execution_eta = client.get_proposal(&id).execution_eta;
    assert_eq!(execution_eta, deadline + 50);

    // Execute: advance to execution_eta.
    env.ledger().with_mut(|l| l.sequence_number = execution_eta);
    client.execute_proposal(&id);
    assert_eq!(client.get_proposal(&id).state, ProposalState::Executed);
}

/// Admin can veto a queued proposal before its execution_eta.
#[test]
fn test_admin_veto_queued_proposal() {
    let env = Env::default();
    env.mock_all_auths();
    // execution_delay = 50 ledgers.
    let (client, admin, token, _) = setup_with_params(&env, 100, 0, 50);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = client.create_proposal(
        &admin,
        &String::from_str(&env, "Malicious"),
        &String::from_str(&env, "Bad"),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
    );

    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 600);
    client.vote(&voter, &id, &true);

    let deadline = client.get_proposal(&id).deadline;
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);
    client.queue_proposal(&id);

    // Admin vetoes while timelock is still ticking.
    client.veto_proposal(&id);
    assert_eq!(client.get_proposal(&id).state, ProposalState::Cancelled);
}

/// execute_proposal is rejected on an Active (not-yet-queued) proposal.
#[test]
#[should_panic(expected = "Error(Contract, #5)")]
fn test_execute_active_proposal_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = client.create_proposal(
        &admin,
        &String::from_str(&env, "P"),
        &String::from_str(&env, "D"),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
    );

    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 600);
    client.vote(&voter, &id, &true);

    let deadline = client.get_proposal(&id).deadline;
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);

    // Skip queue_proposal — execute directly on Active proposal: must fail (#5).
    client.execute_proposal(&id);
}

/// veto_proposal is rejected on a non-Queued (Active) proposal.
#[test]
#[should_panic(expected = "Error(Contract, #5)")]
fn test_veto_active_proposal_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = client.create_proposal(
        &admin,
        &String::from_str(&env, "P"),
        &String::from_str(&env, "D"),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
    );

    // Proposal is still Active — veto must fail with InvalidState (#5).
    client.veto_proposal(&id);
}

// ---------------------------------------------------------------------------
// #1105 — Vote delegation
// ---------------------------------------------------------------------------

/// A delegator can assign their vote weight to a delegatee.
#[test]
fn test_delegate_and_get_delegate() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _, _, _) = setup(&env);

    let delegator = Address::generate(&env);
    let delegatee = Address::generate(&env);

    client.delegate(&delegator, &delegatee);
    assert_eq!(client.get_delegate(&delegator), Some(delegatee));
}

/// Delegator can undelegate, removing the mapping.
#[test]
fn test_undelegate_removes_mapping() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _, _, _) = setup(&env);

    let delegator = Address::generate(&env);
    let delegatee = Address::generate(&env);

    client.delegate(&delegator, &delegatee);
    client.undelegate(&delegator);
    assert_eq!(client.get_delegate(&delegator), None);
}

/// Circular delegation (A→B, B→A) is rejected at delegate() time.
#[test]
#[should_panic(expected = "Error(Contract, #15)")]
fn test_circular_delegation_rejected() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _, _, _) = setup(&env);

    let alice = Address::generate(&env);
    let bob = Address::generate(&env);

    // A→B is fine.
    client.delegate(&alice, &bob);
    // B→A would create a cycle — must fail with CircularDelegation (#15).
    client.delegate(&bob, &alice);
}

/// vote_with_delegators aggregates the delegator's locked weight.
#[test]
fn test_vote_with_delegators_aggregates_weight() {
    let env = Env::default();
    env.mock_all_auths();
    // quorum=100, quorum_bps=0.
    let (client, admin, token, _) = setup_with_quorum_bps(&env, 100, 0);

    // Total supply = 1_000 (admin holds it all for proposal creation snapshot).
    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = client.create_proposal(
        &admin,
        &String::from_str(&env, "Delegated Vote"),
        &String::from_str(&env, "D"),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
    );

    // Delegator holds 200 tokens and delegates to voter.
    let delegator = Address::generate(&env);
    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &delegator, 200);
    mint_tokens(&env, &token, &admin, &voter, 300);
    client.delegate(&delegator, &voter);

    // Delegator locks tokens first.
    client.lock_for_vote(&delegator, &id);

    // Voter casts vote with delegated weight included.
    let mut delegators = Vec::new(&env);
    delegators.push_back(delegator.clone());
    client.vote_with_delegators(&voter, &id, &true, &delegators);

    let proposal = client.get_proposal(&id);
    // Expected weight = min(300 + 200, 1_000) = 500.
    assert_eq!(proposal.yes_votes, 500);
}

/// vote_with_delegators rejects a delegator that did not actually delegate to voter.
#[test]
#[should_panic(expected = "Error(Contract, #1)")]
fn test_vote_with_delegators_wrong_delegatee_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup_with_quorum_bps(&env, 100, 0);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = client.create_proposal(
        &admin,
        &String::from_str(&env, "P"),
        &String::from_str(&env, "D"),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
    );

    let delegator = Address::generate(&env);
    let voter = Address::generate(&env);
    let third_party = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &delegator, 200);
    mint_tokens(&env, &token, &admin, &voter, 300);

    // Delegator delegates to third_party, NOT to voter.
    client.delegate(&delegator, &third_party);
    client.lock_for_vote(&delegator, &id);

    let mut delegators = Vec::new(&env);
    delegators.push_back(delegator.clone());
    // voter tries to claim delegated weight they don't own — must fail (#1).
    client.vote_with_delegators(&voter, &id, &true, &delegators);
}

/// vote_with_delegators rejects a delegator who has not pre-locked tokens.
#[test]
#[should_panic(expected = "Error(Contract, #16)")]
fn test_vote_with_delegators_no_locked_tokens_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup_with_quorum_bps(&env, 100, 0);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = client.create_proposal(
        &admin,
        &String::from_str(&env, "P"),
        &String::from_str(&env, "D"),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
    );

    let delegator = Address::generate(&env);
    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &delegator, 200);
    mint_tokens(&env, &token, &admin, &voter, 300);
    client.delegate(&delegator, &voter);

    // Delegator did NOT call lock_for_vote — must fail with NoLockedTokens (#16).
    let mut delegators = Vec::new(&env);
    delegators.push_back(delegator.clone());
    client.vote_with_delegators(&voter, &id, &true, &delegators);
}

// ---------------------------------------------------------------------------
// #1441 — Author cancellation before voting starts
// ---------------------------------------------------------------------------

/// The voting delay pushes `voting_start` into the future and shifts the
/// deadline accordingly.
#[test]
fn test_voting_delay_sets_future_voting_start() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);

    client.set_voting_delay(&admin, &25);
    assert_eq!(client.voting_delay(), 25);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let now = env.ledger().sequence();
    let id = create_plain_proposal(&client, &env, &admin);
    let p = client.get_proposal(&id);
    assert_eq!(p.voting_start, now + 25);
    assert_eq!(p.deadline, now + 25 + 100);
}

/// The author can cancel during the review window, and the freed payload hash
/// lets them resubmit the corrected proposal.
#[test]
fn test_author_cancel_before_voting_frees_payload_hash() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);

    client.set_voting_delay(&admin, &10);
    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = create_plain_proposal(&client, &env, &admin);

    env.ledger().with_mut(|l| l.sequence_number += 9);
    client.cancel_proposal(&admin, &id);
    assert_eq!(client.get_proposal(&id).state, ProposalState::Cancelled);

    // Same payload can be submitted again after cancellation.
    let id2 = create_plain_proposal(&client, &env, &admin);
    assert_ne!(id, id2);
    assert_eq!(client.get_proposal(&id2).state, ProposalState::Active);
}

/// Votes are rejected while the review window is still open.
#[test]
#[should_panic(expected = "Error(Contract, #22)")]
fn test_vote_before_voting_start_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);

    client.set_voting_delay(&admin, &10);
    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 1_000);
    let id = create_plain_proposal(&client, &env, &admin);

    client.vote(&voter, &id, &true);
}

/// Once voting has opened, votes succeed and the author can no longer cancel.
#[test]
#[should_panic(expected = "Error(Contract, #21)")]
fn test_cancel_rejected_after_vote_opens() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);

    client.set_voting_delay(&admin, &10);
    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 1_000);
    let id = create_plain_proposal(&client, &env, &admin);

    env.ledger().with_mut(|l| l.sequence_number += 10);
    client.vote(&voter, &id, &true);
    client.cancel_proposal(&admin, &id);
}

/// Only the admin may configure the voting delay.
#[test]
#[should_panic(expected = "Error(Contract, #1)")]
fn test_set_voting_delay_non_admin_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _admin, _token, _) = setup(&env);

    let stranger = Address::generate(&env);
    client.set_voting_delay(&stranger, &10);
}

// ---------------------------------------------------------------------------
// #1440 — Dynamic quorum based on active circulating supply
// ---------------------------------------------------------------------------

/// The snapshotted quorum scales with circulating supply and ignores balances
/// held by configured non-circulating holders.
#[test]
fn test_dynamic_quorum_scales_with_circulating_supply() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup_with_params(&env, 1, 0, 0);

    let staking_pool = Address::generate(&env);
    client.set_dynamic_quorum(&admin, &2_000, &vec![&env, staking_pool.clone()]);
    assert_eq!(client.dynamic_quorum_config().0, 2_000);

    // total = 2_000, locked in staking = 1_000 → circulating = 1_000 → 20 % = 200.
    mint_tokens(&env, &token, &admin, &admin, 1_000);
    mint_tokens(&env, &token, &admin, &staking_pool, 1_000);
    let id1 = create_plain_proposal(&client, &env, &admin);
    assert_eq!(client.proposal_dynamic_quorum(&id1), Some(200));

    // Supply expands: +4_000 circulating → circulating = 5_000 → 20 % = 1_000.
    let holder = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &holder, 4_000);
    let id2 = client.create_proposal(
        &admin,
        &String::from_str(&env, "P2"),
        &String::from_str(&env, "D2"),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
    );
    assert_eq!(client.proposal_dynamic_quorum(&id2), Some(1_000));

    // Earlier snapshot is unaffected by later supply changes.
    assert_eq!(client.proposal_dynamic_quorum(&id1), Some(200));

    // Holder stakes 3_000: circulating shrinks to 2_000 → 20 % = 400.
    soroban_sdk::token::Client::new(&env, &token).transfer(&holder, &staking_pool, &3_000);
    let id3 = client.create_proposal(
        &admin,
        &String::from_str(&env, "P3"),
        &String::from_str(&env, "D3"),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
    );
    assert_eq!(client.proposal_dynamic_quorum(&id3), Some(400));
}

/// The threshold rounds up so fractional quorums are never under-counted.
#[test]
fn test_dynamic_quorum_rounds_up() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup_with_params(&env, 1, 0, 0);

    client.set_dynamic_quorum(&admin, &3_333, &Vec::new(&env));
    // 1_001 * 3_333 / 10_000 = 333.6333… → 334.
    mint_tokens(&env, &token, &admin, &admin, 1_001);
    let id = create_plain_proposal(&client, &env, &admin);
    assert_eq!(client.proposal_dynamic_quorum(&id), Some(334));
}

/// No snapshot is stored when dynamic quorum is disabled.
#[test]
fn test_dynamic_quorum_disabled_by_default() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup_with_params(&env, 1, 0, 0);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = create_plain_proposal(&client, &env, &admin);
    assert_eq!(client.proposal_dynamic_quorum(&id), None);
}

/// A proposal whose participation reaches the dynamic quorum can be queued.
#[test]
fn test_dynamic_quorum_met_allows_queue() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup_with_params(&env, 1, 0, 0);

    let staking_pool = Address::generate(&env);
    client.set_dynamic_quorum(&admin, &2_000, &vec![&env, staking_pool.clone()]);

    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &admin, 100);
    mint_tokens(&env, &token, &admin, &voter, 300);
    mint_tokens(&env, &token, &admin, &staking_pool, 600);
    // circulating = 400 → required = 80.
    let id = create_plain_proposal(&client, &env, &admin);
    assert_eq!(client.proposal_dynamic_quorum(&id), Some(80));

    client.vote(&voter, &id, &true);
    let deadline = client.get_proposal(&id).deadline;
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);
    client.queue_proposal(&id);
    assert_eq!(client.get_proposal(&id).state, ProposalState::Queued);
}

/// A proposal that falls short of the dynamic quorum cannot be queued.
#[test]
#[should_panic(expected = "Error(Contract, #8)")]
fn test_dynamic_quorum_not_met_rejects_queue() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup_with_params(&env, 1, 0, 0);

    client.set_dynamic_quorum(&admin, &2_000, &Vec::new(&env));

    let voter = Address::generate(&env);
    let other = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &admin, 100);
    mint_tokens(&env, &token, &admin, &voter, 50);
    mint_tokens(&env, &token, &admin, &other, 850);
    // circulating = 1_000 → required = 200; only 50 votes cast.
    let id = create_plain_proposal(&client, &env, &admin);

    client.vote(&voter, &id, &true);
    let deadline = client.get_proposal(&id).deadline;
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);
    client.queue_proposal(&id);
}

/// Dynamic quorum bps above 10_000 are rejected.
#[test]
#[should_panic(expected = "Error(Contract, #12)")]
fn test_set_dynamic_quorum_invalid_bps_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, _token, _) = setup(&env);

    client.set_dynamic_quorum(&admin, &10_001, &Vec::new(&env));
}

/// #1610: set_dynamic_quorum accepts the boundary values 0 and 10_000 and
/// stores them, with current_quorum_bps reflecting the update.
#[test]
fn test_set_dynamic_quorum_accepts_boundary_values() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, _token, _) = setup(&env);

    client.set_dynamic_quorum(&admin, &0, &Vec::new(&env));
    assert_eq!(client.dynamic_quorum_config().0, 0);
    assert_eq!(client.current_quorum_bps(), 0);

    client.set_dynamic_quorum(&admin, &10_000, &Vec::new(&env));
    assert_eq!(client.dynamic_quorum_config().0, 10_000);
    assert_eq!(client.current_quorum_bps(), 10_000);
}

/// #1610: a rejected update must not overwrite the previously stored config.
#[test]
fn test_set_dynamic_quorum_invalid_bps_preserves_previous_config() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, _token, _) = setup(&env);

    client.set_dynamic_quorum(&admin, &2_500, &Vec::new(&env));
    assert_eq!(client.current_quorum_bps(), 2_500);

    let result = client.try_set_dynamic_quorum(&admin, &10_001, &Vec::new(&env));
    assert!(result.is_err(), "bps above 10_000 must be rejected");
    assert_eq!(client.dynamic_quorum_config().0, 2_500);
    assert_eq!(client.current_quorum_bps(), 2_500);
}

/// #1612: vote on an unknown proposal id returns ProposalNotFound (#4).
#[test]
#[should_panic(expected = "Error(Contract, #4)")]
fn test_vote_unknown_proposal_returns_not_found() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 600);
    client.vote(&voter, &999, &true);
}

/// #1612: queue on an unknown proposal id returns ProposalNotFound (#4).
#[test]
#[should_panic(expected = "Error(Contract, #4)")]
fn test_queue_unknown_proposal_returns_not_found() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _admin, _token, _) = setup(&env);

    client.queue_proposal(&999);
}

/// #1612: execute on an unknown proposal id returns ProposalNotFound (#4).
#[test]
#[should_panic(expected = "Error(Contract, #4)")]
fn test_execute_unknown_proposal_returns_not_found() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _admin, _token, _) = setup(&env);

    client.execute_proposal(&999);
}

/// #1612: veto on an unknown proposal id returns ProposalNotFound (#4).
#[test]
#[should_panic(expected = "Error(Contract, #4)")]
fn test_veto_unknown_proposal_returns_not_found() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _admin, _token, _) = setup(&env);

    client.veto_proposal(&999);
}

/// Only the admin may configure the dynamic quorum.
#[test]
#[should_panic(expected = "Error(Contract, #1)")]
fn test_set_dynamic_quorum_non_admin_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _admin, _token, _) = setup(&env);

    let stranger = Address::generate(&env);
    client.set_dynamic_quorum(&stranger, &2_000, &Vec::new(&env));
}

// ---------------------------------------------------------------------------
// #1442 — Snapshot voter balances at proposal creation
// ---------------------------------------------------------------------------

/// A voter's weight is fixed at the balance they held when the proposal was
/// created. Transferring tokens afterwards cannot let the recipient cast a
/// second vote with the same economic stake.
#[test]
fn test_snapshot_prevents_token_recycling_duplicate_vote() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup_with_params(&env, 100, 0, 0);

    // Snapshot supply = 1_000, all held by voter_a at creation time.
    let voter_a = Address::generate(&env);
    let voter_b = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter_a, 1_000);
    let id = create_plain_proposal(&client, &env, &voter_a);

    // voter_a votes with the full snapshotted balance.
    client.vote(&voter_a, &id, &true);
    assert_eq!(client.get_proposal(&id).yes_votes, 1_000);

    // voter_a recycles the same tokens to voter_b after voting.
    soroban_sdk::token::Client::new(&env, &token).transfer(&voter_a, &voter_b, &1_000);
    assert_eq!(
        soroban_sdk::token::Client::new(&env, &token).balance(&voter_b),
        1_000
    );

    // voter_b held nothing at the snapshot ledger, so their weight is zero and
    // the duplicate vote is rejected.
    let result = client.try_vote(&voter_b, &id, &true);
    assert!(result.is_err(), "recycled tokens must not grant a second vote");

    // The tally is unchanged: the stake counted exactly once.
    let proposal = client.get_proposal(&id);
    assert_eq!(proposal.yes_votes, 1_000);
    assert_eq!(proposal.no_votes, 0);
}

/// Vote weight equals the snapshotted balance even if the voter's live
/// balance changes (in either direction) before they cast their vote.
#[test]
fn test_vote_weight_uses_snapshot_balance_not_live_balance() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup_with_params(&env, 100, 0, 0);

    let voter = Address::generate(&env);
    let other = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 400);
    mint_tokens(&env, &token, &admin, &other, 600);
    // Snapshot: voter = 400.
    let id = create_plain_proposal(&client, &env, &voter);

    // Live balance shrinks to 100 before voting — weight must stay 400.
    soroban_sdk::token::Client::new(&env, &token).transfer(&voter, &other, &300);
    client.vote(&voter, &id, &true);
    assert_eq!(client.get_proposal(&id).yes_votes, 400);

    // A second proposal snapshots the reduced balance (100).
    let id2 = client.create_proposal(
        &voter,
        &String::from_str(&env, "P2"),
        &String::from_str(&env, "D2"),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
    );
    // Live balance grows again before voting — weight must stay 100.
    mint_tokens(&env, &token, &admin, &voter, 900);
    client.vote(&voter, &id2, &true);
    assert_eq!(client.get_proposal(&id2).yes_votes, 100);
}

// ---------------------------------------------------------------------------
// #1443 — 48h timelock between passage and execution
// ---------------------------------------------------------------------------

/// With a 48h (17_280 ledger) timelock, execution is rejected before
/// `executable_at` and succeeds once it has elapsed.
#[test]
fn test_48h_timelock_blocks_early_execution_and_allows_after() {
    let env = Env::default();
    env.mock_all_auths();
    let timelock: u32 = 17_280; // 48 hours at 5s ledgers.
    let (client, admin, token, _) = setup_with_params(&env, 100, 0, timelock);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = create_plain_proposal(&client, &env, &admin);

    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 600);
    client.vote(&voter, &id, &true);

    let deadline = client.get_proposal(&id).deadline;
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);
    client.queue_proposal(&id);

    let executable_at = client.get_proposal(&id).execution_eta;
    assert_eq!(executable_at, deadline + timelock);

    // One ledger before expiry: rejected with TimelockNotExpired (#14).
    env.ledger().with_mut(|l| l.sequence_number = executable_at - 1);
    let early = client.try_execute_proposal(&id);
    assert!(early.is_err(), "execution must be rejected during timelock");
    assert_eq!(client.get_proposal(&id).state, ProposalState::Queued);

    // At expiry: execution succeeds.
    env.ledger().with_mut(|l| l.sequence_number = executable_at);
    client.execute_proposal(&id);
    assert_eq!(client.get_proposal(&id).state, ProposalState::Executed);
}

// ---------------------------------------------------------------------------
// #1444 — Emergency guardian veto
// ---------------------------------------------------------------------------

/// Only the configured guardian may veto a pending proposal.
#[test]
#[should_panic(expected = "Error(Contract, #1)")]
fn test_guardian_veto_non_guardian_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup_with_params(&env, 100, 0, 50);

    let guardian = Address::generate(&env);
    client.set_guardian(&admin, &Some(guardian.clone()));

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = create_plain_proposal(&client, &env, &admin);

    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 600);
    client.vote(&voter, &id, &true);
    let deadline = client.get_proposal(&id).deadline;
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);
    client.queue_proposal(&id);

    let impostor = Address::generate(&env);
    client.guardian_veto(&impostor, &id);
}

/// The guardian cancels a queued malicious proposal during the timelock, and
/// it can no longer be executed.
#[test]
fn test_guardian_veto_cancels_malicious_proposal() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup_with_params(&env, 100, 0, 50);

    let guardian = Address::generate(&env);
    client.set_guardian(&admin, &Some(guardian.clone()));

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = create_plain_proposal(&client, &env, &admin);

    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 600);
    client.vote(&voter, &id, &true);
    let deadline = client.get_proposal(&id).deadline;
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);
    client.queue_proposal(&id);

    // Guardian vetoes while the timelock is still ticking.
    client.guardian_veto(&guardian, &id);
    assert_eq!(client.get_proposal(&id).state, ProposalState::Cancelled);

    // Execution after the timelock would have expired still fails.
    let executable_at = deadline + 50;
    env.ledger().with_mut(|l| l.sequence_number = executable_at);
    let result = client.try_execute_proposal(&id);
    assert!(result.is_err(), "vetoed proposal must not execute");
    assert_eq!(client.get_proposal(&id).state, ProposalState::Cancelled);
}

/// The guardian cannot veto once the timelock has expired.
#[test]
#[should_panic(expected = "Error(Contract, #14)")]
fn test_guardian_veto_after_timelock_expiry_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup_with_params(&env, 100, 0, 50);

    let guardian = Address::generate(&env);
    client.set_guardian(&admin, &Some(guardian.clone()));

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = create_plain_proposal(&client, &env, &admin);

    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 600);
    client.vote(&voter, &id, &true);
    let deadline = client.get_proposal(&id).deadline;
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);
    client.queue_proposal(&id);

    let executable_at = client.get_proposal(&id).execution_eta;
    env.ledger().with_mut(|l| l.sequence_number = executable_at);
    client.guardian_veto(&guardian, &id);
}

// ---------------------------------------------------------------------------
// #1607 — get_vote_receipt view
// ---------------------------------------------------------------------------

/// get_vote_receipt returns None before the voter has voted.
#[test]
fn test_get_vote_receipt_none_before_voting() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = create_plain_proposal(&client, &env, &admin);

    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 600);

    assert_eq!(client.get_vote_receipt(&id, &voter), None);
}

/// get_vote_receipt returns the recorded choice and weight after a direct vote.
#[test]
fn test_get_vote_receipt_records_choice_and_weight() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = create_plain_proposal(&client, &env, &admin);

    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 600);
    client.vote(&voter, &id, &false);

    let receipt = client.get_vote_receipt(&id, &voter);
    assert_eq!(receipt, Some((false, 600)));
}

/// get_vote_receipt reflects delegated weight at vote time and is unaffected
/// by later delegation changes.
#[test]
fn test_get_vote_receipt_reflects_delegated_weight_at_vote_time() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup_with_quorum_bps(&env, 100, 0);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = create_plain_proposal(&client, &env, &admin);

    let delegator = Address::generate(&env);
    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &delegator, 200);
    mint_tokens(&env, &token, &admin, &voter, 300);
    client.delegate(&delegator, &voter);
    client.lock_for_vote(&delegator, &id);

    let mut delegators = Vec::new(&env);
    delegators.push_back(delegator.clone());
    client.vote_with_delegators(&voter, &id, &true, &delegators);

    // Weight at vote time = 300 + 200 = 500.
    assert_eq!(client.get_vote_receipt(&id, &voter), Some((true, 500)));

    // Later delegation changes must not alter the recorded receipt.
    client.undelegate(&delegator);
    assert_eq!(client.get_vote_receipt(&id, &voter), Some((true, 500)));
}

// ---------------------------------------------------------------------------
// #1608 — Reject votes after the voting period ends
// ---------------------------------------------------------------------------

/// vote_choice after the deadline fails with VotingClosed (#13).
#[test]
#[should_panic(expected = "Error(Contract, #13)")]
fn test_vote_choice_after_deadline_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = create_plain_proposal(&client, &env, &admin);

    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 600);

    let deadline = client.get_proposal(&id).deadline;
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);

    client.vote_choice(&voter, &id, &0);
}

/// vote_with_delegators after the deadline fails with VotingClosed (#13).
#[test]
#[should_panic(expected = "Error(Contract, #13)")]
fn test_vote_with_delegators_after_deadline_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup_with_quorum_bps(&env, 100, 0);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = create_plain_proposal(&client, &env, &admin);

    let delegator = Address::generate(&env);
    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &delegator, 200);
    mint_tokens(&env, &token, &admin, &voter, 300);
    client.delegate(&delegator, &voter);
    client.lock_for_vote(&delegator, &id);

    let deadline = client.get_proposal(&id).deadline;
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);

    let mut delegators = Vec::new(&env);
    delegators.push_back(delegator.clone());
    client.vote_with_delegators(&voter, &id, &true, &delegators);
}

/// A vote cast before the deadline succeeds, and queuing still requires the
/// deadline to have passed.
#[test]
fn test_vote_before_deadline_succeeds_and_queue_requires_deadline() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = create_plain_proposal(&client, &env, &admin);

    let voter = Address::generate(&env);
    mint_tokens(&env, &token, &admin, &voter, 600);

    let deadline = client.get_proposal(&id).deadline;
    env.ledger().with_mut(|l| l.sequence_number = deadline - 1);
    client.vote(&voter, &id, &true);
    assert_eq!(client.get_proposal(&id).yes_votes, 600);

    // Queuing before the deadline must still fail with DeadlineNotReached (#6).
    let early = client.try_queue_proposal(&id);
    assert!(early.is_err(), "queue must require the deadline to pass");

    // After the deadline, queuing succeeds.
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);
    client.queue_proposal(&id);
    assert_eq!(client.get_proposal(&id).state, ProposalState::Queued);
}

// ---------------------------------------------------------------------------
// #1609 — ProposalCancelled event
// ---------------------------------------------------------------------------

/// cancel_proposal emits ProposalCancelled with the proposal id and caller.
#[test]
fn test_cancel_proposal_emits_event() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);

    client.set_voting_delay(&admin, &10);
    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = create_plain_proposal(&client, &env, &admin);

    client.cancel_proposal(&admin, &id);

    let events = env.events().all();
    let expected = (Symbol::new(&env, "ProposalCancelled"), id, admin.clone());
    assert!(
        events.iter().any(|e| e.1 == expected),
        "ProposalCancelled event with proposal id and caller must be emitted"
    );
}

/// proposer_cancel_proposal emits ProposalCancelled with the proposal id and caller.
#[test]
fn test_proposer_cancel_proposal_emits_event() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = create_plain_proposal(&client, &env, &admin);

    client.proposer_cancel_proposal(&admin, &id);

    let events = env.events().all();
    let expected = (Symbol::new(&env, "ProposalCancelled"), id, admin.clone());
    assert!(
        events.iter().any(|e| e.1 == expected),
        "ProposalCancelled event with proposal id and caller must be emitted"
    );
}

/// admin_cancel_proposal emits ProposalCancelled with the proposal id and caller.
#[test]
fn test_admin_cancel_proposal_emits_event() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = create_plain_proposal(&client, &env, &admin);

    client.admin_cancel_proposal(&admin, &id);

    let events = env.events().all();
    let expected = (Symbol::new(&env, "ProposalCancelled"), id, admin.clone());
    assert!(
        events.iter().any(|e| e.1 == expected),
        "ProposalCancelled event with proposal id and caller must be emitted"
    );
}

/// No ProposalCancelled event is emitted when cancellation authorization fails.
#[test]
fn test_failed_cancel_emits_no_event() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, token, _) = setup(&env);

    mint_tokens(&env, &token, &admin, &admin, 1_000);
    let id = create_plain_proposal(&client, &env, &admin);

    let impostor = Address::generate(&env);
    let result = client.try_proposer_cancel_proposal(&impostor, &id);
    assert!(result.is_err(), "unauthorized cancel must fail");

    let events = env.events().all();
    let cancelled = Symbol::new(&env, "ProposalCancelled");
    assert!(
        !events.iter().any(|e| e.1.0 == cancelled),
        "no ProposalCancelled event should be emitted on failed authorization"
    );
}
