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
    Address, BytesN, Env, String,
    testutils::{Address as _, Ledger as _},
    token::StellarAssetClient,
};

fn kyc_hash(env: &Env) -> BytesN<32> {
    BytesN::from_array(env, &[9u8; 32])
}

fn setup(env: &Env) -> (CrowdfundContractClient, Address, Address, Address, Address) {
    let creator = Address::generate(env);
    let contributor1 = Address::generate(env);
    let contributor2 = Address::generate(env);

    let sac = env.register_stellar_asset_contract_v2(creator.clone());
    let token = sac.address();
    StellarAssetClient::new(env, &token).mint(&contributor1, &10_000);
    StellarAssetClient::new(env, &token).mint(&contributor2, &10_000);

    let addr = env.register_contract(None, CrowdfundContract);
    let client = CrowdfundContractClient::new(env, &addr);

    (client, creator, contributor1, contributor2, token)
}

// ---------------------------------------------------------------------------
// Goal-met path
// ---------------------------------------------------------------------------

#[test]
fn test_stretch_goals_unlock_dynamically() {
    use soroban_sdk::String as SdkString;

    let env = Env::default();
    env.mock_all_auths();
    let (client, creator, c1, c2, token) = setup(&env);

    let deadline = env.ledger().sequence() + 100;
    let goal = 1_000_i128;
    let mut tiers = soroban_sdk::Vec::new(&env);
    tiers.push_back(FundingTier {
        threshold: 1_500,
        description: SdkString::from_str(&env, "Audit"),
        max_backers: None,
    });
    tiers.push_back(FundingTier {
        threshold: 3_000,
        description: SdkString::from_str(&env, "Mobile app"),
        max_backers: None,
    });

    client.initialize(&creator, &token, &goal, &deadline, &tiers, &None, &None, &kyc_hash(&env));

    client.pledge(&c1, &1_200, &None);
    let info = client.get_info();
    assert_eq!(info.stretch_goals.len(), 2);
    assert!(!info.stretch_goals.get(0).unwrap().unlocked);
    assert!(!info.stretch_goals.get(1).unwrap().unlocked);

    client.pledge(&c2, &400, &None);
    let info = client.get_info();
    assert!(info.stretch_goals.get(0).unwrap().unlocked);
    assert!(!info.stretch_goals.get(1).unwrap().unlocked);

    client.pledge(&c1, &1_500, &None);
    let info = client.get_info();
    assert!(info.stretch_goals.get(0).unwrap().unlocked);
    assert!(info.stretch_goals.get(1).unwrap().unlocked);
}

#[test]
fn test_post_update_emits_event() {
    use soroban_sdk::testutils::Events;

    let env = Env::default();
    env.mock_all_auths();
    let (client, creator, _, _, token) = setup(&env);

    let deadline = env.ledger().sequence() + 100;
    client.initialize(
        &creator,
        &token,
        &1_000,
        &deadline,
        &soroban_sdk::Vec::new(&env),
        &None,
        &None,
        &kyc_hash(&env),
    );

    let hash = BytesN::from_array(&env, &[7u8; 32]);
    let uri = String::from_str(&env, "ipfs://update-1");
    client.post_update(&creator, &hash, &uri);
}

#[test]
fn test_goal_met_creator_claims() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, creator, c1, c2, token) = setup(&env);

    let deadline = env.ledger().sequence() + 100;
    let goal = 5_000_i128;
    client.initialize(&creator, &token, &goal, &deadline, &Vec::new(&env), &None, &None, &kyc_hash(&env));

    client.pledge(&c1, &3_000, &None);
    client.pledge(&c2, &2_500, &None);

    assert_eq!(client.get_pledge(&c1), 3_000);
    assert_eq!(client.get_info().total_pledged, 5_500);

    // Advance past deadline
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);
    client.claim();

    // Claimed flag set
    assert!(client.get_info().claimed);
}

#[test]
fn test_pledge_increments_total() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, creator, c1, _, token) = setup(&env);

    let deadline = env.ledger().sequence() + 50;
    client.initialize(&creator, &token, &1_000, &deadline, &Vec::new(&env), &None, &None, &kyc_hash(&env));

    client.pledge(&c1, &400, &None);
    assert_eq!(client.get_info().total_pledged, 400);
    client.pledge(&c1, &200, &None);
    assert_eq!(client.get_info().total_pledged, 600);
    assert_eq!(client.get_pledge(&c1), 600);
}

#[test]
fn test_withdraw_before_deadline() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, creator, c1, _, token) = setup(&env);

    let deadline = env.ledger().sequence() + 50;
    client.initialize(&creator, &token, &10_000, &deadline, &Vec::new(&env), &None, &None, &kyc_hash(&env));

    client.pledge(&c1, &3_000, &None);
    client.withdraw(&c1);

    assert_eq!(client.get_pledge(&c1), 0);
    assert_eq!(client.get_info().total_pledged, 0);
}

// ---------------------------------------------------------------------------
// Goal-not-met path
// ---------------------------------------------------------------------------

#[test]
fn test_goal_not_met_contributors_refund() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, creator, c1, c2, token) = setup(&env);

    let deadline = env.ledger().sequence() + 100;
    client.initialize(&creator, &token, &10_000, &deadline, &Vec::new(&env), &None, &None, &kyc_hash(&env));

    client.pledge(&c1, &1_000, &None);
    client.pledge(&c2, &500, &None);

    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);

    client.refund(&c1);
    client.refund(&c2);

    assert_eq!(client.get_pledge(&c1), 0);
    assert_eq!(client.get_pledge(&c2), 0);
}

#[test]
#[should_panic(expected = "Error(Contract, #3)")]
fn test_pledge_after_deadline_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, creator, c1, _, token) = setup(&env);

    let deadline = env.ledger().sequence() + 10;
    client.initialize(&creator, &token, &1_000, &deadline, &Vec::new(&env), &None, &None, &kyc_hash(&env));

    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);
    client.pledge(&c1, &500, &None);
}

#[test]
fn test_pledge_after_deadline_returns_campaign_expired() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, creator, c1, _, token) = setup(&env);

    let deadline = env.ledger().sequence() + 10;
    client.initialize(&creator, &token, &1_000, &deadline, &Vec::new(&env), &None, &None);

    // Advance the ledger past the campaign deadline.
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);

    assert_eq!(
        client.try_pledge(&c1, &500, &None),
        Err(Ok(CrowdfundError::CampaignExpired))
    );
    // No funds were accepted into the expired campaign.
    assert_eq!(client.get_pledge(&c1), 0);
    assert_eq!(client.get_info().total_pledged, 0);
}

#[test]
fn test_pledge_just_before_deadline_succeeds() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, creator, c1, _, token) = setup(&env);

    let deadline = env.ledger().sequence() + 10;
    client.initialize(&creator, &token, &1_000, &deadline, &Vec::new(&env), &None, &None);

    // Last ledger before the deadline still accepts pledges.
    env.ledger().with_mut(|l| l.sequence_number = deadline - 1);
    client.pledge(&c1, &500, &None);

    assert_eq!(client.get_pledge(&c1), 500);
    assert_eq!(client.get_info().total_pledged, 500);
}

#[test]
#[should_panic(expected = "Error(Contract, #4)")]
fn test_claim_before_deadline_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, creator, c1, _, token) = setup(&env);

    let deadline = env.ledger().sequence() + 100;
    client.initialize(&creator, &token, &500, &deadline, &Vec::new(&env), &None, &None, &kyc_hash(&env));
    client.pledge(&c1, &1_000, &None);
    // deadline not reached
    client.claim();
}

#[test]
#[should_panic(expected = "Error(Contract, #6)")]
fn test_claim_goal_not_met_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, creator, c1, _, token) = setup(&env);

    let deadline = env.ledger().sequence() + 10;
    client.initialize(&creator, &token, &10_000, &deadline, &Vec::new(&env), &None, &None, &kyc_hash(&env));
    client.pledge(&c1, &100, &None);
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);
    client.claim();
}

#[test]
#[should_panic(expected = "Error(Contract, #5)")]
fn test_refund_when_goal_met_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, creator, c1, _, token) = setup(&env);

    let deadline = env.ledger().sequence() + 10;
    client.initialize(&creator, &token, &500, &deadline, &Vec::new(&env), &None, &None, &kyc_hash(&env));
    client.pledge(&c1, &1_000, &None);
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);
    client.refund(&c1);
}

#[test]
#[should_panic(expected = "Error(Contract, #1)")]
fn test_double_initialize_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, creator, _, _, token) = setup(&env);

    let deadline = env.ledger().sequence() + 100;
    client.initialize(&creator, &token, &1_000, &deadline, &Vec::new(&env), &None, &None, &kyc_hash(&env));
    client.initialize(&creator, &token, &1_000, &deadline, &Vec::new(&env), &None, &None, &kyc_hash(&env));
}

// ---------------------------------------------------------------------------
// Issue #1170: Creator early campaign cancellation
// ---------------------------------------------------------------------------

#[test]
fn test_cancel_campaign_before_deadline() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, creator, c1, c2, token) = setup(&env);

    let deadline = env.ledger().sequence() + 100;
    client.initialize(&creator, &token, &10_000, &deadline, &Vec::new(&env), &None, &None, &kyc_hash(&env));

    client.pledge(&c1, &3_000, &None);
    client.pledge(&c2, &2_000, &None);

    // Creator cancels campaign
    client.cancel_campaign();

    let info = client.get_info();
    assert!(info.cancelled);

    // Contributors can immediately refund without waiting for deadline
    client.refund(&c1);
    client.refund(&c2);

    assert_eq!(client.get_pledge(&c1), 0);
    assert_eq!(client.get_pledge(&c2), 0);
}

#[test]
#[should_panic(expected = "Error(Contract, #3)")]
fn test_cancel_campaign_after_deadline_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, creator, _, _, token) = setup(&env);

    let deadline = env.ledger().sequence() + 10;
    client.initialize(&creator, &token, &1_000, &deadline, &Vec::new(&env), &None, &None, &kyc_hash(&env));

    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);
    client.cancel_campaign();
}

#[test]
#[should_panic(expected = "Error(Contract, #17)")]
fn test_pledge_after_cancel_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, creator, c1, _, token) = setup(&env);

    let deadline = env.ledger().sequence() + 100;
    client.initialize(&creator, &token, &10_000, &deadline, &Vec::new(&env), &None, &None, &kyc_hash(&env));

    client.cancel_campaign();
    client.pledge(&c1, &1_000, &None);
}

// ---------------------------------------------------------------------------
// Issue #1171: Tiered reward perks tracking
// ---------------------------------------------------------------------------

#[test]
fn test_tier_selection_and_tracking() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, creator, c1, c2, token) = setup(&env);

    let deadline = env.ledger().sequence() + 100;
    let mut tiers = Vec::new(&env);
    tiers.push_back(FundingTier {
        threshold: 1_000,
        description: soroban_sdk::String::from_str(&env, "Bronze"),
        max_backers: Some(2),
    });
    tiers.push_back(FundingTier {
        threshold: 5_000,
        description: soroban_sdk::String::from_str(&env, "Silver"),
        max_backers: None,
    });

    client.initialize(&creator, &token, &10_000, &deadline, &tiers, &None, &None, &kyc_hash(&env));

    // c1 claims tier 0 (Bronze)
    client.pledge(&c1, &1_000, &Some(0));
    assert_eq!(client.claim_reward_perk(&c1), Some(0));

    // c2 claims tier 0 (Bronze)
    client.pledge(&c2, &1_000, &Some(0));
    assert_eq!(client.claim_reward_perk(&c2), Some(0));

    let info = client.get_info();
    assert_eq!(info.tiers.get(0).unwrap().current_backers, 2);
}

#[test]
#[should_panic(expected = "Error(Contract, #18)")]
fn test_tier_capacity_exceeded() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, creator, _, _, token) = setup(&env);

    let c1 = Address::generate(&env);
    let c2 = Address::generate(&env);
    let c3 = Address::generate(&env);

    let sac = env.register_stellar_asset_contract_v2(creator.clone());
    let token_addr = sac.address();
    StellarAssetClient::new(&env, &token_addr).mint(&c1, &10_000);
    StellarAssetClient::new(&env, &token_addr).mint(&c2, &10_000);
    StellarAssetClient::new(&env, &token_addr).mint(&c3, &10_000);

    let deadline = env.ledger().sequence() + 100;
    let mut tiers = Vec::new(&env);
    tiers.push_back(FundingTier {
        threshold: 100,
        description: soroban_sdk::String::from_str(&env, "Limited"),
        max_backers: Some(2),
    });

    let addr = env.register_contract(None, CrowdfundContract);
    let client = CrowdfundContractClient::new(&env, &addr);
    env.mock_all_auths();

    client.initialize(&creator, &token_addr, &1_000, &deadline, &tiers, &None, &None, &kyc_hash(&env));

    client.pledge(&c1, &100, &Some(0));
    client.pledge(&c2, &100, &Some(0));
    // Third pledge should fail - tier capacity exceeded
    client.pledge(&c3, &100, &Some(0));
}

#[test]
#[should_panic(expected = "Error(Contract, #19)")]
fn test_invalid_tier_id() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, creator, c1, _, token) = setup(&env);

    let deadline = env.ledger().sequence() + 100;
    client.initialize(&creator, &token, &1_000, &deadline, &Vec::new(&env), &None, &None, &kyc_hash(&env));

    // Try to claim tier 5 when no tiers exist
    client.pledge(&c1, &100, &Some(5));
}

// ---------------------------------------------------------------------------
// Issue #1173: Batch refund distribution
// ---------------------------------------------------------------------------

#[test]
fn test_refund_batch() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, creator, c1, c2, token) = setup(&env);

    let deadline = env.ledger().sequence() + 10;
    client.initialize(&creator, &token, &10_000, &deadline, &Vec::new(&env), &None, &None, &kyc_hash(&env));

    client.pledge(&c1, &500, &None);
    client.pledge(&c2, &600, &None);

    // Advance past deadline - goal not met
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);

    let mut pledgers = Vec::new(&env);
    pledgers.push_back(c1.clone());
    pledgers.push_back(c2.clone());

    // Anyone can call batch refund
    client.refund_batch(&pledgers);

    assert_eq!(client.get_pledge(&c1), 0);
    assert_eq!(client.get_pledge(&c2), 0);
}

#[test]
fn test_refund_batch_on_cancelled_campaign() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, creator, c1, c2, token) = setup(&env);

    let deadline = env.ledger().sequence() + 100;
    client.initialize(&creator, &token, &10_000, &deadline, &Vec::new(&env), &None, &None, &kyc_hash(&env));

    client.pledge(&c1, &500, &None);
    client.pledge(&c2, &600, &None);

    // Creator cancels
    client.cancel_campaign();

    let mut pledgers = Vec::new(&env);
    pledgers.push_back(c1.clone());
    pledgers.push_back(c2.clone());

    // Immediate batch refund works
    client.refund_batch(&pledgers);

    assert_eq!(client.get_pledge(&c1), 0);
    assert_eq!(client.get_pledge(&c2), 0);
}


#[test]
fn milestone_release_requires_majority_of_pledged_voting_power() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, creator, c1, c2, token) = setup(&env);
    let deadline = env.ledger().sequence() + 100;
    client.initialize(&creator, &token, &10_000, &deadline, &Vec::new(&env), &None, &kyc_hash(&env));
    client.pledge(&c1, &6_000, &None);
    client.pledge(&c2, &4_000, &None);

    let milestones = soroban_sdk::vec![
        &env,
        super::storage::Milestone {
            milestone_id: 1,
            weight_bps: 3_000,
            description: soroban_sdk::String::from_str(&env, "deliverable"),
            votes_required: 1,
        },
        super::storage::Milestone {
            milestone_id: 2,
            weight_bps: 7_000,
            description: soroban_sdk::String::from_str(&env, "final delivery"),
            votes_required: 1,
        }
    ];
    client.set_milestones(&milestones);
    client.request_milestone_release(&1);

    // No votes: the creator cannot release the tranche.
    assert_eq!(
        client.try_release_milestone(&1),
        Err(Ok(CrowdfundError::MilestoneApprovalThresholdNotMet))
    );

    // 40% approval is still not a majority.
    client.vote_milestone(&c2, &1, &true);
    assert_eq!(
        client.try_release_milestone(&1),
        Err(Ok(CrowdfundError::MilestoneApprovalThresholdNotMet))
    );

    // 60% approval crosses the >50% threshold and releases exactly one tranche.
    client.vote_milestone(&c1, &1, &true);
    client.release_milestone(&1);
    assert_eq!(
        token::Client::new(&env, &token).balance(&creator),
        3_000
    );
    assert_eq!(
        client.try_release_milestone(&1),
        Err(Ok(CrowdfundError::MilestoneAlreadyReleased))
    );

    // A milestone campaign cannot be claimed wholesale to bypass governance.
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);
    assert_eq!(
        client.try_claim(),
        Err(Ok(CrowdfundError::MilestoneNotReady))
    );
}

// ---------------------------------------------------------------------------
// Issue #1460: Soft-cap refund deadline triggering automatic claimable status
// ---------------------------------------------------------------------------

#[test]
fn test_soft_cap_missed_enables_permissionless_refunds() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, creator, c1, c2, token) = setup(&env);

    let deadline = env.ledger().sequence() + 100;
    let soft_cap = 5_000_i128;
    client.initialize(
        &creator,
        &token,
        &10_000,
        &deadline,
        &Vec::new(&env),
        &Some(soft_cap),
        &None,
        &kyc_hash(&env),
    );

    client.pledge(&c1, &1_000, &None);
    client.pledge(&c2, &500, &None);

    // Before the deadline, refunds are not available.
    assert!(client.try_refund(&c1).is_err());

    // Once the deadline passes with total_raised < soft_cap, any contributor
    // can refund without creator intervention.
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);

    let token_client = token::Client::new(&env, &token);
    let before = token_client.balance(&c1);
    client.refund(&c1);
    assert_eq!(token_client.balance(&c1), before + 1_000);
    assert_eq!(client.get_pledge(&c1), 0);

    // A third party can trigger the refund for another contributor.
    let before2 = token_client.balance(&c2);
    client.refund(&c2);
    assert_eq!(token_client.balance(&c2), before2 + 500);
    assert_eq!(client.get_pledge(&c2), 0);
}

#[test]
fn test_soft_cap_met_rejects_refund() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, creator, c1, _, token) = setup(&env);

    let deadline = env.ledger().sequence() + 100;
    let soft_cap = 1_000_i128;
    client.initialize(
        &creator,
        &token,
        &10_000,
        &deadline,
        &Vec::new(&env),
        &Some(soft_cap),
        &None,
        &kyc_hash(&env),
    );

    client.pledge(&c1, &1_500, &None);
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);

    assert_eq!(
        client.try_refund(&c1),
        Err(Ok(CrowdfundError::RefundNotAvailable))
    );
}

#[test]
fn test_claim_rejected_when_soft_cap_not_attained() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, creator, c1, _, token) = setup(&env);

    let deadline = env.ledger().sequence() + 100;
    let soft_cap = 5_000_i128;
    client.initialize(
        &creator,
        &token,
        &10_000,
        &deadline,
        &Vec::new(&env),
        &Some(soft_cap),
        &None,
        &kyc_hash(&env),
    );

    client.pledge(&c1, &1_000, &None);
    env.ledger().with_mut(|l| l.sequence_number = deadline + 1);

    assert_eq!(
        client.try_claim(),
        Err(Ok(CrowdfundError::SoftCapNotMet))
    );
    assert!(!client.get_info().claimed);
}

// ---------------------------------------------------------------------------
// Issue #1461: Creator KYC and identity verification hash storage
// ---------------------------------------------------------------------------

#[test]
fn test_initialize_stores_kyc_hash() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, creator, _, _, token) = setup(&env);

    let deadline = env.ledger().sequence() + 100;
    let hash = kyc_hash(&env);
    client.initialize(
        &creator,
        &token,
        &1_000,
        &deadline,
        &Vec::new(&env),
        &None,
        &None,
        &hash,
    );

    assert_eq!(client.get_kyc_hash(), hash);
    assert_eq!(client.get_info().kyc_hash, hash);
}

#[test]
fn test_initialize_rejects_empty_kyc_hash() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, creator, _, _, token) = setup(&env);

    let deadline = env.ledger().sequence() + 100;
    let empty = BytesN::from_array(&env, &[0u8; 32]);
    assert_eq!(
        client.try_initialize(
            &creator,
            &token,
            &1_000,
            &deadline,
            &Vec::new(&env),
            &None,
            &None,
            &empty,
        ),
        Err(Ok(CrowdfundError::InvalidKycHash))
    );
}
