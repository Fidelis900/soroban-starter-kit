//! Criterion benchmarks for staking reward accumulation across elapsed ledgers.
//!
//! Measures reward calculation performance when claiming rewards after long
//! inactivity intervals (100, 500, 1,000 ledgers) to verify O(1) time
//! complexity and document gas consumption vs elapsed time.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion};
use soroban_sdk::{
    testutils::{Address as _, Ledger as _},
    token, Address, Env,
};

use staking_contract::{StakingContract, StakingContractClient};

/// Deploy token contract.
fn deploy_token(env: &Env, admin: &Address) -> Address {
    let token_id = env.register_stellar_asset_contract_v2(admin.clone());
    token_id.address()
}

/// Mint tokens to an address.
fn mint(env: &Env, token: &Address, to: &Address, amount: i128) {
    let admin_client = token::StellarAssetClient::new(env, token);
    admin_client.mint(to, &amount);
}

/// Setup staking contract with initial stake and rewards.
fn setup_staking(
    env: &Env,
) -> (StakingContractClient<'_>, Address, Address, Address, Address) {
    let contract_id = env.register_contract(None, StakingContract);
    let client = StakingContractClient::new(env, &contract_id);

    let admin = Address::generate(env);
    let reward_token = deploy_token(env, &admin);
    let staking_token = deploy_token(env, &admin);

    client.initialize(&admin, &staking_token, &reward_token);

    let staker = Address::generate(env);
    mint(env, &staking_token, &staker, 10_000_000);
    mint(env, &reward_token, &admin, 10_000_000);

    (client, admin, staker, staking_token, reward_token)
}

/// Benchmark reward claim after different elapsed ledger counts.
fn bench_reward_claim_after_elapsed_ledgers(c: &mut Criterion) {
    let mut group = c.benchmark_group("staking_reward_elapsed_ledgers");

    let elapsed_ledgers = [100u32, 500, 1_000, 5_000];

    for ledgers in elapsed_ledgers.iter() {
        group.bench_with_input(
            BenchmarkId::new("claim_after_ledgers", ledgers),
            ledgers,
            |b, &ledgers| {
                b.iter(|| {
                    let env = Env::default();
                    env.mock_all_auths();
                    
                    env.budget().reset_unlimited();

                    let (client, admin, staker, _staking_token, _reward_token) = setup_staking(&env);

                    // Stake tokens
                    client.stake(&staker, &1_000_000);

                    // Add rewards
                    client.add_rewards(&admin, &500_000);

                    // Advance ledger by specified amount
                    env.ledger().with_mut(|li| {
                        li.sequence_number += ledgers;
                        li.timestamp += ledgers as u64;
                    });

                    // Measure claim operation
                    client.claim_rewards(&staker);

                    env.budget().cpu_instruction_cost()
                });
            },
        );
    }

    group.finish();
}

/// Benchmark memory consumption during reward calculation.
fn bench_reward_calculation_memory(c: &mut Criterion) {
    let mut group = c.benchmark_group("staking_reward_memory");

    let elapsed_ledgers = [100u32, 500, 1_000, 5_000];

    for ledgers in elapsed_ledgers.iter() {
        group.bench_with_input(
            BenchmarkId::new("memory_usage", ledgers),
            ledgers,
            |b, &ledgers| {
                b.iter(|| {
                    let env = Env::default();
                    env.mock_all_auths();
                    
                    env.budget().reset_unlimited();

                    let (client, admin, staker, _staking_token, _reward_token) = setup_staking(&env);

                    client.stake(&staker, &1_000_000);
                    client.add_rewards(&admin, &500_000);

                    env.ledger().with_mut(|li| {
                        li.sequence_number += ledgers;
                        li.timestamp += ledgers as u64;
                    });

                    client.claim_rewards(&staker);

                    env.budget().memory_bytes_cost()
                });
            },
        );
    }

    group.finish();
}

/// Benchmark O(1) time complexity verification.
fn bench_accumulator_constant_time(c: &mut Criterion) {
    let mut group = c.benchmark_group("staking_accumulator_o1_verification");

    // Test that computation time doesn't scale linearly with elapsed ledgers
    let scenarios = [
        ("baseline_10", 10u32),
        ("10x_100", 100u32),
        ("100x_1000", 1_000u32),
        ("1000x_10000", 10_000u32),
    ];

    for (label, ledgers) in scenarios.iter() {
        group.bench_with_input(
            BenchmarkId::new("constant_time", label),
            ledgers,
            |b, &ledgers| {
                b.iter(|| {
                    let env = Env::default();
                    env.mock_all_auths();
                    
                    env.budget().reset_unlimited();

                    let (client, admin, staker, _staking_token, _reward_token) = setup_staking(&env);

                    client.stake(&staker, &1_000_000);
                    client.add_rewards(&admin, &500_000);

                    env.ledger().with_mut(|li| {
                        li.sequence_number += ledgers;
                        li.timestamp += ledgers as u64;
                    });

                    client.claim_rewards(&staker);

                    env.budget().cpu_instruction_cost()
                });
            },
        );
    }

    group.finish();
}

/// Benchmark multiple reward additions over time.
fn bench_multiple_reward_additions(c: &mut Criterion) {
    let mut group = c.benchmark_group("staking_multiple_rewards");

    let reward_addition_counts = [1, 5, 10, 20];

    for count in reward_addition_counts.iter() {
        group.bench_with_input(
            BenchmarkId::new("reward_additions", count),
            count,
            |b, &count| {
                b.iter(|| {
                    let env = Env::default();
                    env.mock_all_auths();
                    
                    env.budget().reset_unlimited();

                    let (client, admin, staker, _staking_token, _reward_token) = setup_staking(&env);

                    client.stake(&staker, &1_000_000);

                    // Add rewards multiple times over elapsed ledgers
                    for i in 0..count {
                        client.add_rewards(&admin, &100_000);
                        env.ledger().with_mut(|li| {
                            li.sequence_number += 100;
                            li.timestamp += 100;
                        });
                    }

                    // Final claim after all rewards
                    client.claim_rewards(&staker);

                    env.budget().cpu_instruction_cost()
                });
            },
        );
    }

    group.finish();
}

/// Benchmark compound operation performance over time.
fn bench_compound_over_time(c: &mut Criterion) {
    let mut group = c.benchmark_group("staking_compound_elapsed");

    let elapsed_ledgers = [100u32, 500, 1_000, 5_000];

    for ledgers in elapsed_ledgers.iter() {
        group.bench_with_input(
            BenchmarkId::new("compound_after_ledgers", ledgers),
            ledgers,
            |b, &ledgers| {
                b.iter(|| {
                    let env = Env::default();
                    env.mock_all_auths();
                    
                    env.budget().reset_unlimited();

                    let (client, admin, staker, _staking_token, _reward_token) = setup_staking(&env);

                    client.stake(&staker, &1_000_000);
                    client.add_rewards(&admin, &500_000);

                    env.ledger().with_mut(|li| {
                        li.sequence_number += ledgers;
                        li.timestamp += ledgers as u64;
                    });

                    // Measure compound operation
                    client.compound(&staker);

                    env.budget().cpu_instruction_cost()
                });
            },
        );
    }

    group.finish();
}

/// Benchmark staking operations with multiple stakers.
fn bench_multiple_stakers_reward_distribution(c: &mut Criterion) {
    let mut group = c.benchmark_group("staking_multiple_stakers");

    let staker_counts = [1, 5, 10, 50];

    for count in staker_counts.iter() {
        group.bench_with_input(
            BenchmarkId::new("stakers_claim", count),
            count,
            |b, &count| {
                b.iter(|| {
                    let env = Env::default();
                    env.mock_all_auths();
                    
                    env.budget().reset_unlimited();

                    let (client, admin, _, _staking_token, _reward_token) = setup_staking(&env);

                    // Create and stake for multiple stakers
                    let mut stakers = vec![];
                    for _ in 0..count {
                        let staker = Address::generate(&env);
                        stakers.push(staker.clone());
                        client.stake(&staker, &100_000);
                    }

                    client.add_rewards(&admin, &500_000);

                    // Advance time
                    env.ledger().with_mut(|li| {
                        li.sequence_number += 1_000;
                        li.timestamp += 1_000;
                    });

                    // Measure all stakers claiming
                    for staker in stakers.iter() {
                        client.claim_rewards(staker);
                    }

                    env.budget().cpu_instruction_cost()
                });
            },
        );
    }

    group.finish();
}

criterion_group!(
    benches,
    bench_reward_claim_after_elapsed_ledgers,
    bench_reward_calculation_memory,
    bench_accumulator_constant_time,
    bench_multiple_reward_additions,
    bench_compound_over_time,
    bench_multiple_stakers_reward_distribution,
);
criterion_main!(benches);
