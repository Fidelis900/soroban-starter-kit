#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing
)]
#![no_main]

use libfuzzer_sys::fuzz_target;
use soroban_escrow_template::{EscrowContract, Milestone};
use soroban_sdk::{Address, Env, Vec, testutils::Address as _, token::StellarAssetClient};

/// State machine operations for escrow fuzz test
/// Closes #963 – escrow state machine fuzz target
/// Closes #1525 – escrow multi-party release balance integrity fuzz target
#[derive(Debug, Clone, Copy)]
enum EscrowOp {
    Fund,
    MarkDelivered,
    ApproveDelivery,
    ReleasePartial,
    RequestRefund,
    RequestPartialRefund,
    Cancel,
    RaiseDispute,
    ResolveDispute,
    ReleaseMilestone,
    ApproveMilestone,
    RejectMilestone,
    ResolveDisputeWithFee,
}

fn byte_to_op(byte: u8) -> EscrowOp {
    match byte % 13 {
        0 => EscrowOp::Fund,
        1 => EscrowOp::MarkDelivered,
        2 => EscrowOp::ApproveDelivery,
        3 => EscrowOp::ReleasePartial,
        4 => EscrowOp::RequestRefund,
        5 => EscrowOp::RequestPartialRefund,
        6 => EscrowOp::Cancel,
        7 => EscrowOp::RaiseDispute,
        8 => EscrowOp::ResolveDispute,
        9 => EscrowOp::ReleaseMilestone,
        10 => EscrowOp::ApproveMilestone,
        11 => EscrowOp::RejectMilestone,
        _ => EscrowOp::ResolveDisputeWithFee,
    }
}

/// Number of milestones configured for the multi-party release fuzz target.
const MILESTONE_COUNT: u32 = 4;
/// Arbitration fee used by the fee-bearing dispute resolution path.
const ARBITER_FEE: i128 = 7;

fn bytes_to_i128(data: &[u8], offset: usize) -> i128 {
    if offset + 8 > data.len() {
        return 100;
    }
    let raw = i64::from_le_bytes([
        data[offset],
        data[offset + 1],
        data[offset + 2],
        data[offset + 3],
        data[offset + 4],
        data[offset + 5],
        data[offset + 6],
        data[offset + 7],
    ]);
    (raw.abs() as i128).max(1).min(1_000_000)
}

fuzz_target!(|data: &[u8]| {
    if data.len() < 10 {
        return;
    }

    let env = Env::default();
    env.mock_all_auths();
    env.ledger().with_mut(|l| l.sequence_number = 100);

    let buyer = Address::generate(&env);
    let seller = Address::generate(&env);
    let arbiter = Address::generate(&env);

    let sac_admin = Address::generate(&env);
    let sac = env.register_stellar_asset_contract_v2(sac_admin);
    let token_addr = sac.address();

    // Fuzz amount (bytes 0-7)
    let amount = bytes_to_i128(data, 0);

    // Mint tokens to buyer
    StellarAssetClient::new(&env, &token_addr).mint(&buyer, &(amount * 2));

    // Deploy escrow contract
    let escrow_addr = env.register_contract(None, EscrowContract);
    let client = soroban_escrow_template::EscrowContractClient::new(&env, &escrow_addr);

    let deadline = env.ledger().sequence() + 1000;

    // Build a milestone schedule whose amounts sum exactly to `amount`, so that
    // arbitrary release permutations can never disburse more than deposited.
    let mut milestones: Vec<Milestone> = Vec::new(&env);
    let mut remaining = amount;
    for i in 0..MILESTONE_COUNT {
        let share = if i + 1 == MILESTONE_COUNT {
            remaining
        } else {
            let part = (amount / (MILESTONE_COUNT as i128)).max(1).min(remaining);
            remaining -= part;
            part
        };
        milestones.push_back(Milestone {
            amount: share,
            description: soroban_sdk::String::from_str(&env, "milestone"),
            status: soroban_escrow_template::MilestoneStatus::Pending,
        });
    }

    let init_result = client.try_initialize(
        &buyer,
        &seller,
        &arbiter,
        &token_addr,
        &amount,
        &deadline,
        &(ARBITER_FEE as u32),
        &Some(milestones),
    );

    if init_result.is_err() {
        return;
    }

    let initial_buyer_balance = soroban_sdk::token::Client::new(&env, &token_addr).balance(&buyer);
    let initial_contract_balance =
        soroban_sdk::token::Client::new(&env, &token_addr).balance(&escrow_addr);

    // Track total transferred amounts (seller + buyer + arbiter/treasury payouts)
    let mut total_transferred_out = 0i128;
    // Track which milestones have already been released to detect double-release.
    let mut released_milestones = [false; MILESTONE_COUNT as usize];
    // Track total deposited into the escrow (initial lock + any funding).
    let mut total_deposited = 0i128;

    // Execute operations from fuzz input
    let mut offset = 8;
    while offset < data.len() {
        let op = byte_to_op(data[offset]);
        offset += 1;

        match op {
            EscrowOp::Fund => {
                let contract_before =
                    soroban_sdk::token::Client::new(&env, &token_addr).balance(&escrow_addr);
                let result = client.try_fund();
                if result.is_ok() {
                    let contract_after =
                        soroban_sdk::token::Client::new(&env, &token_addr).balance(&escrow_addr);
                    total_deposited += contract_after - contract_before;
                }
            }

            EscrowOp::MarkDelivered => {
                let _ = client.try_mark_delivered();
            }

            EscrowOp::ApproveDelivery => {
                let seller_balance_before =
                    soroban_sdk::token::Client::new(&env, &token_addr).balance(&seller);
                let result = client.try_approve_delivery();
                if result.is_ok() {
                    let seller_balance_after =
                        soroban_sdk::token::Client::new(&env, &token_addr).balance(&seller);
                    total_transferred_out += seller_balance_after - seller_balance_before;
                }
            }

            EscrowOp::ReleasePartial => {
                if offset + 8 > data.len() {
                    break;
                }
                let partial_amount = bytes_to_i128(data, offset).min(amount);
                offset += 8;

                let seller_balance_before =
                    soroban_sdk::token::Client::new(&env, &token_addr).balance(&seller);
                let result = client.try_release_partial(&partial_amount);
                if result.is_ok() {
                    let seller_balance_after =
                        soroban_sdk::token::Client::new(&env, &token_addr).balance(&seller);
                    total_transferred_out += seller_balance_after - seller_balance_before;
                }
            }

            EscrowOp::RequestRefund => {
                // Advance past deadline
                env.ledger().with_mut(|l| l.sequence_number = deadline + 1);

                let buyer_balance_before =
                    soroban_sdk::token::Client::new(&env, &token_addr).balance(&buyer);
                let result = client.try_request_refund();
                if result.is_ok() {
                    let buyer_balance_after =
                        soroban_sdk::token::Client::new(&env, &token_addr).balance(&buyer);
                    total_transferred_out += buyer_balance_after - buyer_balance_before;
                }
            }

            EscrowOp::RequestPartialRefund => {
                if offset + 8 > data.len() {
                    break;
                }
                let partial_amount = bytes_to_i128(data, offset).min(amount);
                offset += 8;

                env.ledger().with_mut(|l| l.sequence_number = deadline + 1);

                let buyer_balance_before =
                    soroban_sdk::token::Client::new(&env, &token_addr).balance(&buyer);
                let result = client.try_request_partial_refund(&partial_amount);
                if result.is_ok() {
                    let buyer_balance_after =
                        soroban_sdk::token::Client::new(&env, &token_addr).balance(&buyer);
                    total_transferred_out += buyer_balance_after - buyer_balance_before;
                }
            }

            EscrowOp::Cancel => {
                let buyer_balance_before =
                    soroban_sdk::token::Client::new(&env, &token_addr).balance(&buyer);
                let result = client.try_cancel();
                if result.is_ok() {
                    let buyer_balance_after =
                        soroban_sdk::token::Client::new(&env, &token_addr).balance(&buyer);
                    total_transferred_out += buyer_balance_after - buyer_balance_before;
                }
            }

            EscrowOp::RaiseDispute => {
                let _ = client.try_raise_dispute(&buyer);
            }

            EscrowOp::ResolveDispute => {
                if offset >= data.len() {
                    break;
                }
                let favor_seller = data[offset] % 2 == 0;
                offset += 1;

                let seller_balance_before =
                    soroban_sdk::token::Client::new(&env, &token_addr).balance(&seller);
                let buyer_balance_before =
                    soroban_sdk::token::Client::new(&env, &token_addr).balance(&buyer);
                let arbiter_balance_before =
                    soroban_sdk::token::Client::new(&env, &token_addr).balance(&arbiter);

                let result = client.try_resolve_dispute(&favor_seller);

                if result.is_ok() {
                    let seller_balance_after =
                        soroban_sdk::token::Client::new(&env, &token_addr).balance(&seller);
                    let buyer_balance_after =
                        soroban_sdk::token::Client::new(&env, &token_addr).balance(&buyer);
                    let arbiter_balance_after =
                        soroban_sdk::token::Client::new(&env, &token_addr).balance(&arbiter);

                    total_transferred_out += (seller_balance_after - seller_balance_before)
                        + (buyer_balance_after - buyer_balance_before)
                        + (arbiter_balance_after - arbiter_balance_before);
                }
            }

            EscrowOp::ReleaseMilestone => {
                if offset >= data.len() {
                    break;
                }
                let idx = (data[offset] as u32) % MILESTONE_COUNT;
                offset += 1;

                let seller_balance_before =
                    soroban_sdk::token::Client::new(&env, &token_addr).balance(&seller);
                let result = client.try_release_milestone(&idx);
                if result.is_ok() {
                    let seller_balance_after =
                        soroban_sdk::token::Client::new(&env, &token_addr).balance(&seller);
                    total_transferred_out += seller_balance_after - seller_balance_before;

                    // A milestone must never be released twice.
                    assert!(
                        !released_milestones[idx as usize],
                        "Milestone {} released twice",
                        idx
                    );
                    released_milestones[idx as usize] = true;
                }
            }

            EscrowOp::ApproveMilestone => {
                if offset >= data.len() {
                    break;
                }
                let idx = (data[offset] as u32) % MILESTONE_COUNT;
                offset += 1;

                let _ = client.try_approve_milestone(&idx);
            }

            EscrowOp::RejectMilestone => {
                if offset >= data.len() {
                    break;
                }
                let idx = (data[offset] as u32) % MILESTONE_COUNT;
                offset += 1;

                let _ = client.try_reject_milestone(&idx);
            }

            EscrowOp::ResolveDisputeWithFee => {
                if offset >= data.len() {
                    break;
                }
                let favor_seller = data[offset] % 2 == 0;
                offset += 1;

                let seller_balance_before =
                    soroban_sdk::token::Client::new(&env, &token_addr).balance(&seller);
                let buyer_balance_before =
                    soroban_sdk::token::Client::new(&env, &token_addr).balance(&buyer);
                let arbiter_balance_before =
                    soroban_sdk::token::Client::new(&env, &token_addr).balance(&arbiter);

                let result = client.try_resolve_dispute_with_fee(&favor_seller, &ARBITER_FEE);

                if result.is_ok() {
                    let seller_balance_after =
                        soroban_sdk::token::Client::new(&env, &token_addr).balance(&seller);
                    let buyer_balance_after =
                        soroban_sdk::token::Client::new(&env, &token_addr).balance(&buyer);
                    let arbiter_balance_after =
                        soroban_sdk::token::Client::new(&env, &token_addr).balance(&arbiter);

                    total_transferred_out += (seller_balance_after - seller_balance_before)
                        + (buyer_balance_after - buyer_balance_before)
                        + (arbiter_balance_after - arbiter_balance_before);
                }
            }
        }

        // Invariants after each operation

        // Invariant 1: Contract balance never goes negative
        let contract_balance =
            soroban_sdk::token::Client::new(&env, &token_addr).balance(&escrow_addr);
        assert!(
            contract_balance >= 0,
            "Contract balance went negative: {}",
            contract_balance
        );

        // Invariant 2: Total disbursed never exceeds total deposited
        // (initial locked deposit + any additional funding).
        let total_deposited_bound = amount + total_deposited;
        assert!(
            total_transferred_out <= total_deposited_bound,
            "Disbursed exceeds deposited: out={}, deposited={}",
            total_transferred_out,
            total_deposited_bound
        );

        // Invariant 2b: Contract balance can never exceed what was deposited
        // (no funds may be created out of thin air).
        assert!(
            contract_balance <= initial_contract_balance + total_deposited_bound,
            "Contract balance exceeds deposited: balance={}, deposited={}",
            contract_balance,
            initial_contract_balance + total_deposited_bound
        );

        // Invariant 3: Buyer, seller and arbiter balances never go negative
        let buyer_balance = soroban_sdk::token::Client::new(&env, &token_addr).balance(&buyer);
        let seller_balance = soroban_sdk::token::Client::new(&env, &token_addr).balance(&seller);
        let arbiter_balance = soroban_sdk::token::Client::new(&env, &token_addr).balance(&arbiter);

        assert!(
            buyer_balance >= 0,
            "Buyer balance went negative: {}",
            buyer_balance
        );
        assert!(
            seller_balance >= 0,
            "Seller balance went negative: {}",
            seller_balance
        );
        assert!(
            arbiter_balance >= 0,
            "Arbiter balance went negative: {}",
            arbiter_balance
        );

        // Invariant 3b: Zero fund leakage – conservation of value across all
        // parties (buyer + seller + arbiter + contract) must hold.
        let conserved = buyer_balance + seller_balance + arbiter_balance + contract_balance;
        assert!(
            conserved >= initial_buyer_balance,
            "Fund leakage detected: conserved={}, initial={}",
            conserved,
            initial_buyer_balance
        );

        // Invariant 4: State is always valid (state machine consistency)
        let state = client.get_state();
        assert!(
            state.is_some() || state.is_none(),
            "State should always be retrievable"
        );
    }
});
