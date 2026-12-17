#![no_main]

use libfuzzer_sys::fuzz_target;
use soroban_sdk::{testutils::Address as _, Address, Env, Vec};

// Minimal oracle interface mirroring the contract's median logic.
// The fuzz target exercises the median computation with adversarial inputs.
use soroban_sdk::{contract, contractimpl, contracttype, Symbol};

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PriceReport {
    pub publisher: Address,
    pub price: i128,
    pub timestamp: u64,
}

#[contract]
pub struct OracleFuzzContract;

#[contractimpl]
impl OracleFuzzContract {
    pub fn initialize(env: Env, admin: Address) {
        env.storage().instance().set(&Symbol::new(&env, "admin"), &admin);
        let empty: Vec<PriceReport> = Vec::new(&env);
        env.storage().instance().set(&Symbol::new(&env, "reports"), &empty);
    }

    pub fn set_publishers(env: Env, publishers: Vec<Address>) {
        env.storage().instance().set(&Symbol::new(&env, "publishers"), &publishers);
    }

    pub fn submit_report(env: Env, publisher: Address, price: i128, timestamp: u64) {
        let mut reports: Vec<PriceReport> = env
            .storage()
            .instance()
            .get(&Symbol::new(&env, "reports"))
            .unwrap_or_else(|| Vec::new(&env));
        reports.push_back(PriceReport {
            publisher,
            price,
            timestamp,
        });
        env.storage().instance().set(&Symbol::new(&env, "reports"), &reports);
    }

    pub fn get_reports(env: Env) -> Vec<PriceReport> {
        env.storage()
            .instance()
            .get(&Symbol::new(&env, "reports"))
            .unwrap_or_else(|| Vec::new(&env))
    }

    /// Compute the median price from all submitted reports.
    /// Returns None if there are no reports.
    pub fn median_price(env: Env) -> Option<i128> {
        let reports: Vec<PriceReport> = env
            .storage()
            .instance()
            .get(&Symbol::new(&env, "reports"))
            .unwrap_or_else(|| Vec::new(&env));

        let len = reports.len();
        if len == 0 {
            return None;
        }

        // Collect prices into a Vec and sort ascending.
        let mut prices: Vec<i128> = Vec::new(&env);
        for i in 0..len {
            let r = reports.get(i).unwrap();
            prices.push_back(r.price);
        }

        // Simple insertion sort to avoid relying on external sort helpers.
        let n = prices.len();
        for i in 1..n {
            let key = prices.get(i).unwrap();
            let mut j = i;
            while j > 0 {
                let prev = prices.get(j - 1).unwrap();
                if prev > key {
                    prices.set(j, prev);
                    j -= 1;
                } else {
                    break;
                }
            }
            prices.set(j, key);
        }

        if n % 2 == 1 {
            Some(prices.get(n / 2).unwrap())
        } else {
            let a = prices.get(n / 2 - 1).unwrap();
            let b = prices.get(n / 2).unwrap();
            // Use saturating arithmetic to avoid overflow panics.
            Some(a.saturating_add(b) / 2)
        }
    }
}

fuzz_target!(|data: &[u8]| {
    // Decode fuzz input into:
    // - number of honest reports (1..=16)
    // - number of Byzantine reporters (0..=16)
    // - honest prices (bounded positive i128)
    // - outlier values drawn from {0, i128::MAX}
    if data.len() < 4 {
        return;
    }

    let honest_count = (data[0] as usize % 16) + 1;
    let byzantine_count = (data[1] as usize % 16);
    let outlier_selector = data[2];
    let seed = data[3];

    let env = Env::default();
    let contract_id = env.register_contract(None, OracleFuzzContract);
    let client = OracleFuzzContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    client.initialize(&admin);

    // Build publisher list.
    let mut publishers: Vec<Address> = Vec::new(&env);
    let mut honest_prices: Vec<i128> = Vec::new(&env);

    // Honest prices bounded to a positive range to represent realistic reports.
    // Range: [1, 1_000_000_000] to keep values well within i128 bounds.
    let mut cursor = 4usize;
    for i in 0..honest_count {
        let addr = Address::generate(&env);
        publishers.push_back(addr.clone());

        let price = if cursor < data.len() {
            let raw = data[cursor] as i128;
            cursor += 1;
            // Map byte into a bounded positive price.
            let base = (raw % 1_000_000_000) + 1;
            base
        } else {
            // Deterministic fallback based on index and seed.
            ((seed as i128 + i as i128) % 1_000_000_000) + 1
        };
        honest_prices.push_back(price);
    }

    // Byzantine publishers.
    let mut byzantine_publishers: Vec<Address> = Vec::new(&env);
    for _ in 0..byzantine_count {
        let addr = Address::generate(&env);
        byzantine_publishers.push_back(addr.clone());
        publishers.push_back(addr);
    }

    client.set_publishers(&publishers);

    // Submit honest reports.
    let timestamp: u64 = 1_000_000;
    for i in 0..honest_count {
        let publisher = publishers.get(i as u32).unwrap();
        let price = honest_prices.get(i as u32).unwrap();
        client.submit_report(&publisher, &price, &timestamp);
    }

    // Submit Byzantine outlier reports.
    // Outliers drawn from {0, i128::MAX} based on selector bits.
    for i in 0..byzantine_count {
        let publisher = byzantine_publishers.get(i as u32).unwrap();
        let bit = (outlier_selector >> (i % 8)) & 1;
        let outlier: i128 = if bit == 0 { 0 } else { i128::MAX };
        client.submit_report(&publisher, &outlier, &timestamp);
    }

    // Compute median - must never panic.
    let median = client.median_price();

    // Determine honest bounds.
    let mut min_honest = i128::MAX;
    let mut max_honest = i128::MIN;
    for i in 0..honest_count {
        let p = honest_prices.get(i as u32).unwrap();
        if p < min_honest {
            min_honest = p;
        }
        if p > max_honest {
            max_honest = p;
        }
    }

    // Byzantine fraction tolerance threshold: 1/3 (Byzantine fault tolerance).
    // If byzantine_count / total < 1/3, median must lie within honest bounds.
    let total = honest_count + byzantine_count;
    let byzantine_fraction_below_threshold = (byzantine_count * 3) < total;

    if let Some(med) = median {
        if byzantine_fraction_below_threshold {
            assert!(
                med >= min_honest && med <= max_honest,
                "Median {} outside honest bounds [{}, {}] with {} honest and {} byzantine reports",
                med,
                min_honest,
                max_honest,
                honest_count,
                byzantine_count
            );
        }
    }
});