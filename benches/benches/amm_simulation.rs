//! Criterion benchmarks for AMM swap simulation and fee calculation.
//!
//! Measures throughput of swap price computation and fee deduction logic to
//! support DEX aggregator routing performance requirements.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion};
use soroban_sdk::{
    testutils::{Address as _, Ledger as _},
    token, Address, Env,
};

use soroban_swap_template::{calculate_and_validate_fee, SwapContract, SwapContractClient};

/// Deploy token contract and mint initial supply.
fn deploy_token(env: &Env, admin: &Address) -> Address {
    let token_id = env.register_stellar_asset_contract_v2(admin.clone());
    token_id.address()
}

/// Mint tokens to an address.
fn mint(env: &Env, token: &Address, to: &Address, amount: i128) {
    let admin_client = token::StellarAssetClient::new(env, token);
    admin_client.mint(to, &amount);
}

/// Setup AMM pool with liquidity.
fn setup_amm_pool(
    env: &Env,
    reserve_0: i128,
    reserve_1: i128,
) -> (SwapContractClient<'_>, Address, Address, Address) {
    let contract_id = env.register_contract(None, SwapContract);
    let client = SwapContractClient::new(env, &contract_id);

    let admin = Address::generate(env);
    let treasury = Address::generate(env);
    let token_0 = deploy_token(env, &admin);
    let token_1 = deploy_token(env, &admin);

    client.initialize(&admin, &treasury, &50); // 0.5% fee

    let provider = Address::generate(env);
    mint(env, &token_0, &provider, reserve_0 * 2);
    mint(env, &token_1, &provider, reserve_1 * 2);

    client.provide_liquidity(&provider, &token_0, &token_1, &reserve_0, &reserve_1);

    (client, token_0, token_1, provider)
}

/// Calculate output amount for constant product AMM (x * y = k).
fn calculate_amount_out(
    amount_in: i128,
    reserve_in: i128,
    reserve_out: i128,
    fee_bps: u32,
) -> i128 {
    let amount_in_with_fee = amount_in * (10_000 - fee_bps as i128) / 10_000;
    let numerator = amount_in_with_fee * reserve_out;
    let denominator = reserve_in + amount_in_with_fee;
    numerator / denominator
}

/// Benchmark swap price computation throughput.
fn bench_swap_price_computation(c: &mut Criterion) {
    let mut group = c.benchmark_group("amm_swap_price");

    // Test various pool sizes and swap amounts
    let scenarios = [
        ("small_pool", 100_000i128, 100_000i128, 1_000i128),
        ("medium_pool", 1_000_000i128, 1_000_000i128, 10_000i128),
        ("large_pool", 10_000_000i128, 10_000_000i128, 100_000i128),
        ("xlarge_pool", 100_000_000i128, 100_000_000i128, 1_000_000i128),
    ];

    for (scenario_name, reserve_0, reserve_1, swap_amount) in scenarios.iter() {
        group.bench_with_input(
            BenchmarkId::new("price_computation", scenario_name),
            &(reserve_0, reserve_1, swap_amount),
            |b, &(reserve_0, reserve_1, swap_amount)| {
                b.iter(|| {
                    let env = Env::default();
                    env.mock_all_auths();
                    
                    env.budget().reset_unlimited();

                    let (client, token_0, token_1, provider) =
                        setup_amm_pool(&env, *reserve_0, *reserve_1);

                    // Mint swap amount to swapper
                    let swapper = Address::generate(&env);
                    mint(&env, &token_0, &swapper, *swap_amount);

                    // Propose swap (triggers price calculation)
                    let expires_at = env.ledger().sequence() + 100;
                    let _swap_id = client.propose_swap(
                        &swapper,
                        &token_0,
                        swap_amount,
                        &token_1,
                        &calculate_amount_out(*swap_amount, *reserve_0, *reserve_1, 50),
                        &expires_at,
                        &None,
                        &None,
                    );

                    env.budget().cpu_instruction_cost()
                });
            },
        );
    }

    group.finish();
}

/// Benchmark fee deduction arithmetic.
fn bench_fee_calculation(c: &mut Criterion) {
    let mut group = c.benchmark_group("amm_fee_calculation");

    let fee_tiers = [
        ("0.05%", 5u32),    // 5 bps
        ("0.3%", 30u32),    // 30 bps
        ("0.5%", 50u32),    // 50 bps
        ("1.0%", 100u32),   // 100 bps
    ];

    let amounts = [
        ("small", 1_000i128),
        ("medium", 100_000i128),
        ("large", 10_000_000i128),
        ("xlarge", 1_000_000_000i128),
    ];

    for (fee_name, fee_bps) in fee_tiers.iter() {
        for (amount_name, amount) in amounts.iter() {
            group.bench_with_input(
                BenchmarkId::new(format!("{}_fee", fee_name), amount_name),
                &(amount, fee_bps),
                |b, &(amount, fee_bps)| {
                    b.iter(|| {
                        let env = Env::default();
                        env.budget().reset_unlimited();

                        let _fee = calculate_and_validate_fee(*amount, *fee_bps).unwrap();

                        env.budget().cpu_instruction_cost()
                    });
                },
            );
        }
    }

    group.finish();
}

/// Benchmark multiple sequential swaps to simulate routing.
fn bench_swap_routing_simulation(c: &mut Criterion) {
    let mut group = c.benchmark_group("amm_swap_routing");

    let hop_counts = [1, 2, 3, 5];

    for hop_count in hop_counts.iter() {
        group.bench_with_input(
            BenchmarkId::new("routing_hops", hop_count),
            hop_count,
            |b, &hop_count| {
                b.iter(|| {
                    let env = Env::default();
                    env.mock_all_auths();
                    
                    env.budget().reset_unlimited();

                    let reserve = 1_000_000i128;
                    let swap_amount = 10_000i128;

                    // Simulate multiple hops through different pools
                    let mut current_amount = swap_amount;
                    for _ in 0..hop_count {
                        let (client, token_0, token_1, _) = setup_amm_pool(&env, reserve, reserve);

                        let swapper = Address::generate(&env);
                        mint(&env, &token_0, &swapper, current_amount);

                        let amount_out = calculate_amount_out(current_amount, reserve, reserve, 50);
                        
                        let expires_at = env.ledger().sequence() + 100;
                        let swap_id = client.propose_swap(
                            &swapper,
                            &token_0,
                            &current_amount,
                            &token_1,
                            &amount_out,
                            &expires_at,
                            &None,
                            &None,
                        );

                        let acceptor = Address::generate(&env);
                        mint(&env, &token_1, &acceptor, amount_out);
                        client.accept_swap(&swap_id, &acceptor);

                        current_amount = amount_out;
                    }

                    env.budget().cpu_instruction_cost()
                });
            },
        );
    }

    group.finish();
}

/// Benchmark get_amount_out calculation at scale.
fn bench_amount_out_throughput(c: &mut Criterion) {
    let mut group = c.benchmark_group("amm_amount_out_throughput");

    group.bench_function("calculate_1000_quotes", |b| {
        b.iter(|| {
            let env = Env::default();
            env.budget().reset_unlimited();

            let reserve_in = 1_000_000i128;
            let reserve_out = 1_000_000i128;
            let fee_bps = 50u32;

            // Simulate 1000 price quote calculations
            for i in 1..=1000 {
                let amount_in = i * 100;
                let _amount_out = calculate_amount_out(amount_in, reserve_in, reserve_out, fee_bps);
            }

            env.budget().cpu_instruction_cost()
        });
    });

    group.finish();
}

criterion_group!(
    benches,
    bench_swap_price_computation,
    bench_fee_calculation,
    bench_swap_routing_simulation,
    bench_amount_out_throughput,
);
criterion_main!(benches);
