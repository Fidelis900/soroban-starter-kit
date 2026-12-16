#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing
)]
//! Criterion benchmarks for TokenContract operations.
//!
//! Closes #224 – no benchmark / gas usage tests.

use criterion::{Criterion, black_box, criterion_group, criterion_main};
use soroban_sdk::{Address, Env, String, testutils::Address as _};

use soroban_token_template::{TokenContract, TokenContractClient};

/// Number of iterations used for the explicit CPU/memory budget measurements.
const BUDGET_ITERATIONS: u32 = 1_000;

/// Measure the Soroban host budget consumed (CPU instructions and memory bytes)
/// by running `f` for `BUDGET_ITERATIONS` iterations.
fn measure_budget<F: FnMut()>(mut f: F) -> (u64, u64) {
    let env = Env::default();
    env.mock_all_auths();
    let mut cpu = 0u64;
    let mut mem = 0u64;
    for _ in 0..BUDGET_ITERATIONS {
        let before = env.budget().clone();
        f();
        let after = env.budget().clone();
        cpu = cpu.saturating_add(after.cpu_instruction_cost().saturating_sub(before.cpu_instruction_cost()));
        mem = mem.saturating_add(after.memory_bytes_cost().saturating_sub(before.memory_bytes_cost()));
    }
    (cpu, mem)
}

fn deploy_token<'a>(env: &'a Env, admin: &Address) -> TokenContractClient<'a> {
    let addr = env.register_contract(None, TokenContract);
    let client = TokenContractClient::new(env, &addr);
    client.initialize(
        admin,
        &String::from_str(env, "Bench Token"),
        &String::from_str(env, "BT"),
        &18u32,
        &None,
    );
    client
}

fn bench_mint(c: &mut Criterion) {
    c.bench_function("token::mint", |b| {
        b.iter(|| {
            let env = Env::default();
            env.mock_all_auths();
            let admin = Address::generate(&env);
            let user = Address::generate(&env);
            let token = deploy_token(&env, &admin);
            token.mint(black_box(&user), black_box(&1_000i128));
        });
    });
}

fn bench_transfer(c: &mut Criterion) {
    let mut group = c.benchmark_group("token::transfer");
    group.sample_size(10);
    group.measurement_time(std::time::Duration::from_secs(10));
    group.bench_function("time", |b| {
        b.iter(|| {
            let env = Env::default();
            env.mock_all_auths();
            let admin = Address::generate(&env);
            let from = Address::generate(&env);
            let to = Address::generate(&env);
            let token = deploy_token(&env, &admin);
            token.mint(&from, &1_000i128);
            token.transfer(black_box(&from), black_box(&to), black_box(&500i128));
        });
    });
    group.finish();

    // CPU instruction and memory footprint across 1,000 iterations.
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let from = Address::generate(&env);
    let to = Address::generate(&env);
    let token = deploy_token(&env, &admin);
    token.mint(&from, &1_000i128);
    let (cpu, mem) = measure_budget(|| {
        token.transfer(&from, &to, &1i128);
    });
    println!("token::transfer budget over {BUDGET_ITERATIONS} iterations: cpu={cpu}, mem={mem}");
}

fn bench_approve(c: &mut Criterion) {
    let mut group = c.benchmark_group("token::approve");
    group.sample_size(10);
    group.measurement_time(std::time::Duration::from_secs(10));
    group.bench_function("time", |b| {
        b.iter(|| {
            let env = Env::default();
            env.mock_all_auths();
            let admin = Address::generate(&env);
            let owner = Address::generate(&env);
            let spender = Address::generate(&env);
            let expiration = env.ledger().sequence() + 100;
            let token = deploy_token(&env, &admin);
            token.approve(
                black_box(&owner),
                black_box(&spender),
                black_box(&500i128),
                black_box(&expiration),
            );
        });
    });
    group.finish();

    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let owner = Address::generate(&env);
    let spender = Address::generate(&env);
    let expiration = env.ledger().sequence() + 100;
    let token = deploy_token(&env, &admin);
    let (cpu, mem) = measure_budget(|| {
        token.approve(&owner, &spender, &500i128, &expiration);
    });
    println!("token::approve budget over {BUDGET_ITERATIONS} iterations: cpu={cpu}, mem={mem}");
}

fn bench_increase_decrease_allowance(c: &mut Criterion) {
    let mut group = c.benchmark_group("token::allowance_adjust");
    group.sample_size(10);
    group.measurement_time(std::time::Duration::from_secs(10));
    group.bench_function("increase_allowance", |b| {
        b.iter(|| {
            let env = Env::default();
            env.mock_all_auths();
            let admin = Address::generate(&env);
            let owner = Address::generate(&env);
            let spender = Address::generate(&env);
            let expiration = env.ledger().sequence() + 100;
            let token = deploy_token(&env, &admin);
            token.increase_allowance(
                black_box(&owner),
                black_box(&spender),
                black_box(&100i128),
                black_box(&expiration),
            );
        });
    });
    group.bench_function("decrease_allowance", |b| {
        b.iter(|| {
            let env = Env::default();
            env.mock_all_auths();
            let admin = Address::generate(&env);
            let owner = Address::generate(&env);
            let spender = Address::generate(&env);
            let expiration = env.ledger().sequence() + 100;
            let token = deploy_token(&env, &admin);
            token.approve(&owner, &spender, &500i128, &expiration);
            token.decrease_allowance(
                black_box(&owner),
                black_box(&spender),
                black_box(&100i128),
                black_box(&expiration),
            );
        });
    });
    group.finish();

    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let owner = Address::generate(&env);
    let spender = Address::generate(&env);
    let expiration = env.ledger().sequence() + 100;
    let token = deploy_token(&env, &admin);
    let (cpu, mem) = measure_budget(|| {
        token.increase_allowance(&owner, &spender, &100i128, &expiration);
    });
    println!("token::increase_allowance budget over {BUDGET_ITERATIONS} iterations: cpu={cpu}, mem={mem}");
    let (cpu, mem) = measure_budget(|| {
        token.decrease_allowance(&owner, &spender, &100i128, &expiration);
    });
    println!("token::decrease_allowance budget over {BUDGET_ITERATIONS} iterations: cpu={cpu}, mem={mem}");
}

fn bench_transfer_from(c: &mut Criterion) {
    let mut group = c.benchmark_group("token::transfer_from");
    group.sample_size(10);
    group.measurement_time(std::time::Duration::from_secs(10));
    group.bench_function("time", |b| {
        b.iter(|| {
            let env = Env::default();
            env.mock_all_auths();
            let admin = Address::generate(&env);
            let owner = Address::generate(&env);
            let spender = Address::generate(&env);
            let recipient = Address::generate(&env);
            let expiration = env.ledger().sequence() + 100;
            let token = deploy_token(&env, &admin);
            token.mint(&owner, &1_000i128);
            token.approve(&owner, &spender, &500i128, &expiration);
            token.transfer_from(
                black_box(&spender),
                black_box(&owner),
                black_box(&recipient),
                black_box(&200i128),
            );
        });
    });
    group.finish();

    // Allowance verification path measured over 1,000 iterations.
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let owner = Address::generate(&env);
    let spender = Address::generate(&env);
    let recipient = Address::generate(&env);
    let expiration = env.ledger().sequence() + 100;
    let token = deploy_token(&env, &admin);
    token.mint(&owner, &1_000_000i128);
    token.approve(&owner, &spender, &1_000_000i128, &expiration);
    let (cpu, mem) = measure_budget(|| {
        token.transfer_from(&spender, &owner, &recipient, &1i128);
    });
    println!("token::transfer_from budget over {BUDGET_ITERATIONS} iterations: cpu={cpu}, mem={mem}");
}

fn bench_approve_and_transfer_from(c: &mut Criterion) {
    c.bench_function("token::approve_and_transfer_from", |b| {
        b.iter(|| {
            let env = Env::default();
            env.mock_all_auths();
            let admin = Address::generate(&env);
            let owner = Address::generate(&env);
            let spender = Address::generate(&env);
            let recipient = Address::generate(&env);
            let expiration = env.ledger().sequence() + 100;
            let token = deploy_token(&env, &admin);
            token.mint(&owner, &1_000i128);
            token.approve(
                black_box(&owner),
                black_box(&spender),
                black_box(&500i128),
                black_box(&expiration),
            );
            token.transfer_from(
                black_box(&spender),
                black_box(&owner),
                black_box(&recipient),
                black_box(&200i128),
            );
        });
    });
}

fn bench_burn(c: &mut Criterion) {
    c.bench_function("token::burn", |b| {
        b.iter(|| {
            let env = Env::default();
            env.mock_all_auths();
            let admin = Address::generate(&env);
            let user = Address::generate(&env);
            let token = deploy_token(&env, &admin);
            token.mint(&user, &1_000i128);
            token.burn(black_box(&user), black_box(&300i128));
        });
    });
}

criterion_group!(
    benches,
    bench_mint,
    bench_transfer,
    bench_approve,
    bench_increase_decrease_allowance,
    bench_transfer_from,
    bench_approve_and_transfer_from,
    bench_burn
);
criterion_main!(benches);
