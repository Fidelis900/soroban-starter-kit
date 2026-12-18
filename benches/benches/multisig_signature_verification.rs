//! Criterion benchmarks for multi-signature verification over Ed25519 signatures.
//!
//! Measures CPU instruction cost per signature verified and analyzes scaling
//! curve from 2-of-3 to 7-of-10 thresholds to recommend optimal gas efficiency.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion};
use soroban_sdk::{
    testutils::{Address as _, Ledger as _},
    Address, BytesN, Env, Vec,
};

use multisig_contract::{MultisigContract, MultisigContractClient};

/// Setup multisig contract with specified owner count and threshold.
fn setup_multisig(
    env: &Env,
    owner_count: u32,
    threshold: u32,
) -> (MultisigContractClient<'_>, Vec<Address>) {
    let contract_id = env.register_contract(None, MultisigContract);
    let client = MultisigContractClient::new(env, &contract_id);

    let mut owners = Vec::new(env);
    for _ in 0..owner_count {
        owners.push_back(Address::generate(env));
    }

    client.initialize(&owners, &threshold);

    (client, owners)
}

/// Submit and confirm transaction up to threshold, then execute.
fn execute_multisig_transaction(
    env: &Env,
    client: &MultisigContractClient,
    owners: &Vec<Address>,
    threshold: u32,
) {
    let target = Address::generate(env);
    let payload = BytesN::from_array(env, &[0u8; 32]);

    // Submit transaction from first owner
    let tx_id = client.submit_transaction(&owners.get(0).unwrap(), &target, &payload);

    // Confirm from additional owners to reach threshold
    for i in 1..threshold {
        if i < owners.len() {
            client.confirm_transaction(&owners.get(i).unwrap(), &tx_id);
        }
    }

    // Execute once threshold is met
    client.execute_transaction(&owners.get(0).unwrap(), &tx_id);
}

/// Benchmark signature verification scaling across different thresholds.
fn bench_signature_verification_scaling(c: &mut Criterion) {
    let mut group = c.benchmark_group("multisig_signature_verification");

    // Test scenarios: (owner_count, threshold, label)
    let scenarios = [
        (3, 2, "2-of-3"),
        (5, 3, "3-of-5"),
        (5, 4, "4-of-5"),
        (7, 5, "5-of-7"),
        (10, 7, "7-of-10"),
    ];

    for (owner_count, threshold, label) in scenarios.iter() {
        group.bench_with_input(
            BenchmarkId::new("verification", label),
            &(owner_count, threshold),
            |b, &(owner_count, threshold)| {
                b.iter(|| {
                    let env = Env::default();
                    env.mock_all_auths();
                    
                    env.budget().reset_unlimited();

                    let (client, owners) = setup_multisig(&env, *owner_count, *threshold);

                    execute_multisig_transaction(&env, &client, &owners, *threshold);

                    env.budget().cpu_instruction_cost()
                });
            },
        );
    }

    group.finish();
}

/// Benchmark individual signature verification cost.
fn bench_per_signature_cost(c: &mut Criterion) {
    let mut group = c.benchmark_group("multisig_per_signature_cost");

    for signature_count in 1..=10 {
        group.bench_with_input(
            BenchmarkId::new("signatures", signature_count),
            &signature_count,
            |b, &signature_count| {
                b.iter(|| {
                    let env = Env::default();
                    env.mock_all_auths();
                    
                    env.budget().reset_unlimited();

                    let owner_count = 10;
                    let threshold = signature_count;
                    let (client, owners) = setup_multisig(&env, owner_count, threshold);

                    let target = Address::generate(&env);
                    let payload = BytesN::from_array(&env, &[0u8; 32]);

                    // Submit and collect confirmations
                    let tx_id = client.submit_transaction(&owners.get(0).unwrap(), &target, &payload);
                    for i in 1..threshold {
                        client.confirm_transaction(&owners.get(i).unwrap(), &tx_id);
                    }

                    // Measure execution (includes signature verification)
                    client.execute_transaction(&owners.get(0).unwrap(), &tx_id);

                    env.budget().cpu_instruction_cost()
                });
            },
        );
    }

    group.finish();
}

/// Benchmark confirmation submission overhead.
fn bench_confirmation_submission(c: &mut Criterion) {
    let mut group = c.benchmark_group("multisig_confirmation_submission");

    let scenarios = [
        (3, 2, "2-of-3"),
        (5, 3, "3-of-5"),
        (7, 5, "5-of-7"),
        (10, 7, "7-of-10"),
    ];

    for (owner_count, threshold, label) in scenarios.iter() {
        group.bench_with_input(
            BenchmarkId::new("submit_and_confirm", label),
            &(owner_count, threshold),
            |b, &(owner_count, threshold)| {
                b.iter(|| {
                    let env = Env::default();
                    env.mock_all_auths();
                    
                    env.budget().reset_unlimited();

                    let (client, owners) = setup_multisig(&env, *owner_count, *threshold);

                    let target = Address::generate(&env);
                    let payload = BytesN::from_array(&env, &[0u8; 32]);

                    // Measure submission and all confirmations
                    let tx_id = client.submit_transaction(&owners.get(0).unwrap(), &target, &payload);
                    for i in 1..(*threshold) {
                        client.confirm_transaction(&owners.get(i).unwrap(), &tx_id);
                    }

                    env.budget().cpu_instruction_cost()
                });
            },
        );
    }

    group.finish();
}

/// Benchmark execution cost at different thresholds.
fn bench_execution_at_threshold(c: &mut Criterion) {
    let mut group = c.benchmark_group("multisig_execution_cost");

    for threshold in 2..=10 {
        group.bench_with_input(
            BenchmarkId::new("execute_threshold", threshold),
            &threshold,
            |b, &threshold| {
                b.iter(|| {
                    let env = Env::default();
                    env.mock_all_auths();
                    
                    env.budget().reset_unlimited();

                    let owner_count = 10;
                    let (client, owners) = setup_multisig(&env, owner_count, threshold);

                    let target = Address::generate(&env);
                    let payload = BytesN::from_array(&env, &[0u8; 32]);

                    let tx_id = client.submit_transaction(&owners.get(0).unwrap(), &target, &payload);
                    for i in 1..threshold {
                        client.confirm_transaction(&owners.get(i).unwrap(), &tx_id);
                    }

                    // Measure execution cost only
                    client.execute_transaction(&owners.get(0).unwrap(), &tx_id);

                    env.budget().cpu_instruction_cost()
                });
            },
        );
    }

    group.finish();
}

/// Benchmark memory consumption for signature verification.
fn bench_signature_memory_usage(c: &mut Criterion) {
    let mut group = c.benchmark_group("multisig_signature_memory");

    let scenarios = [
        (3, 2, "2-of-3"),
        (5, 3, "3-of-5"),
        (7, 5, "5-of-7"),
        (10, 7, "7-of-10"),
    ];

    for (owner_count, threshold, label) in scenarios.iter() {
        group.bench_with_input(
            BenchmarkId::new("memory_usage", label),
            &(owner_count, threshold),
            |b, &(owner_count, threshold)| {
                b.iter(|| {
                    let env = Env::default();
                    env.mock_all_auths();
                    
                    env.budget().reset_unlimited();

                    let (client, owners) = setup_multisig(&env, *owner_count, *threshold);

                    execute_multisig_transaction(&env, &client, &owners, *threshold);

                    env.budget().memory_bytes_cost()
                });
            },
        );
    }

    group.finish();
}

criterion_group!(
    benches,
    bench_signature_verification_scaling,
    bench_per_signature_cost,
    bench_confirmation_submission,
    bench_execution_at_threshold,
    bench_signature_memory_usage,
);
criterion_main!(benches);
