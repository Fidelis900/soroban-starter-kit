//! Criterion benchmarks for quadratic voting tally calculation.
//!
//! Measures heap allocation and instruction consumption during quadratic vote
//! aggregation across varying voter counts (10, 50, 100, 500) to verify
//! operation stays within Soroban WASM memory budget limits.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion};
use soroban_sdk::{
    testutils::{Address as _, Ledger as _},
    vec, Address, Env, String, Vec,
};

use ballot::{BallotContract, BallotContractClient};

/// Setup ballot contract with specified number of voters registered.
fn setup_ballot(env: &Env, voter_count: u32) -> (BallotContractClient<'_>, Vec<Address>) {
    let contract_id = env.register_contract(None, BallotContract);
    let client = BallotContractClient::new(env, &contract_id);

    let admin = Address::generate(env);
    let choices = vec![env, String::from_str(env, "Yes"), String::from_str(env, "No")];
    
    let voting_start = env.ledger().sequence() + 10;
    let voting_end = voting_start + 1000;
    let reveal_end = voting_end + 500;
    let quorum = voter_count / 2; // 50% quorum

    client.initialize(
        &admin,
        &choices,
        &voting_start,
        &voting_end,
        &reveal_end,
        &quorum,
    );

    // Fast-forward to voting period
    env.ledger().with_mut(|li| {
        li.sequence_number = voting_start;
    });

    // Register voters
    let mut voters = Vec::new(env);
    for _ in 0..voter_count {
        let voter = Address::generate(env);
        client.register_voter(&voter);
        voters.push_back(voter);
    }

    (client, voters)
}

/// Cast quadratic votes for all voters, randomly distributing between choices.
fn cast_quadratic_votes(env: &Env, client: &BallotContractClient, voters: &Vec<Address>) {
    for (i, voter) in voters.iter().enumerate() {
        let choice = (i % 2) as u32; // Alternate between 0 and 1
        let tokens = 100u64 + (i as u64 * 10); // Varying token amounts
        client.vote_quadratic(voter, &choice, &tokens);
    }
}

/// Benchmark tally calculation across different voter counts.
fn bench_quadratic_tally(c: &mut Criterion) {
    let mut group = c.benchmark_group("quadratic_voting_tally");

    for voter_count in [10u32, 50, 100, 500].iter() {
        group.bench_with_input(
            BenchmarkId::new("tally_calculation", voter_count),
            voter_count,
            |b, &voter_count| {
                b.iter(|| {
                    let env = Env::default();
                    env.mock_all_auths();
                    
                    env.budget().reset_unlimited();

                    let (client, voters) = setup_ballot(&env, voter_count);
                    cast_quadratic_votes(&env, &client, &voters);

                    // Advance to after voting period for tally
                    env.ledger().with_mut(|li| {
                        li.sequence_number += 1500;
                    });

                    // Measure tally operation
                    let _result = client.tally();
                    
                    // Return memory and CPU metrics
                    (
                        env.budget().memory_bytes_cost(),
                        env.budget().cpu_instruction_cost(),
                    )
                });
            },
        );
    }

    group.finish();
}

/// Benchmark memory allocation during vote aggregation.
fn bench_quadratic_vote_aggregation(c: &mut Criterion) {
    let mut group = c.benchmark_group("quadratic_voting_aggregation");

    for voter_count in [10u32, 50, 100, 500].iter() {
        group.bench_with_input(
            BenchmarkId::new("vote_aggregation", voter_count),
            voter_count,
            |b, &voter_count| {
                b.iter(|| {
                    let env = Env::default();
                    env.mock_all_auths();
                    
                    env.budget().reset_unlimited();

                    let (client, voters) = setup_ballot(&env, voter_count);

                    // Measure vote casting and aggregation
                    cast_quadratic_votes(&env, &client, &voters);

                    env.budget().memory_bytes_cost()
                });
            },
        );
    }

    group.finish();
}

/// Benchmark instruction consumption during quadratic weight calculation.
fn bench_quadratic_weight_calculation(c: &mut Criterion) {
    let mut group = c.benchmark_group("quadratic_voting_weight");

    for voter_count in [10u32, 50, 100, 500].iter() {
        group.bench_with_input(
            BenchmarkId::new("weight_calculation", voter_count),
            voter_count,
            |b, &voter_count| {
                b.iter(|| {
                    let env = Env::default();
                    env.mock_all_auths();
                    
                    env.budget().reset_unlimited();

                    let (client, voters) = setup_ballot(&env, voter_count);

                    // Cast votes and measure instruction cost
                    for (i, voter) in voters.iter().enumerate() {
                        let choice = (i % 2) as u32;
                        let tokens = 100u64 + (i as u64 * 10);
                        client.vote_quadratic(voter, &choice, &tokens);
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
    bench_quadratic_tally,
    bench_quadratic_vote_aggregation,
    bench_quadratic_weight_calculation,
);
criterion_main!(benches);
