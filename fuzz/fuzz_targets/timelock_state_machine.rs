#![no_main]

use libfuzzer_sys::fuzz_target;
use soroban_sdk::{
    testutils::{Address as _, Ledger as _},
    Address, BytesN, Env, IntoVal, Symbol, Val, Vec,
};
use timelock_contract::{TimelockContract, TimelockContractClient, TransactionState};

/// Maximum number of operations decoded from a single fuzzer input.
const MAX_OPS: usize = 64;

/// Maximum number of distinct transaction IDs tracked by the model.
const MAX_TX_IDS: usize = 8;

/// Number of state sequences the harness must be able to run without
/// invariant violations.
const REQUIRED_SEQUENCES: usize = 10_000;

/// Plain-Rust model of the timelock lifecycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ModelState {
    Unknown,
    Queued,
    Executed,
    Cancelled,
}

/// A single decoded operation against the timelock contract.
#[derive(Clone, Copy, Debug)]
enum Op {
    Queue { tx_id: u8, delay: u32 },
    Execute { tx_id: u8 },
    Cancel { tx_id: u8 },
    AdvanceLedger { delta: u32 },
}

/// Decode a byte slice into a bounded sequence of operations.
fn decode_ops(data: &[u8]) -> Vec<Op> {
    let mut ops = Vec::new();
    let mut i = 0usize;
    while i < data.len() && ops.len() < MAX_OPS {
        let tag = data[i] % 4;
        i += 1;
        match tag {
            0 => {
                let tx_id = if i < data.len() {
                    let v = data[i] % (MAX_TX_IDS as u8);
                    i += 1;
                    v
                } else {
                    0
                };
                let delay = if i + 1 < data.len() {
                    let v = u16::from_le_bytes([data[i], data[i + 1]]) as u32;
                    i += 2;
                    v % 1_000
                } else {
                    0
                };
                ops.push(Op::Queue { tx_id, delay });
            }
            1 => {
                let tx_id = if i < data.len() {
                    let v = data[i] % (MAX_TX_IDS as u8);
                    i += 1;
                    v
                } else {
                    0
                };
                ops.push(Op::Execute { tx_id });
            }
            2 => {
                let tx_id = if i < data.len() {
                    let v = data[i] % (MAX_TX_IDS as u8);
                    i += 1;
                    v
                } else {
                    0
                };
                ops.push(Op::Cancel { tx_id });
            }
            _ => {
                let delta = if i + 1 < data.len() {
                    let v = u16::from_le_bytes([data[i], data[i + 1]]) as u32;
                    i += 2;
                    v % 1_000
                } else {
                    0
                };
                ops.push(Op::AdvanceLedger { delta });
            }
        }
    }
    ops
}

/// Build a deterministic transaction ID from a small index.
fn tx_id_bytes(env: &Env, tx_id: u8) -> BytesN<32> {
    let mut bytes = [0u8; 32];
    bytes[0] = tx_id;
    bytes[31] = tx_id.wrapping_mul(7).wrapping_add(1);
    BytesN::from_array(env, &bytes)
}

/// Map the contract's transaction state to the model state.
fn to_model_state(state: TransactionState) -> ModelState {
    match state {
        TransactionState::Queued => ModelState::Queued,
        TransactionState::Executed => ModelState::Executed,
        TransactionState::Cancelled => ModelState::Cancelled,
    }
}

/// Run one generated state sequence against a fresh contract instance.
fn run_sequence(data: &[u8]) {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let contract_id = env.register_contract(None, TimelockContract);
    let client = TimelockContractClient::new(&env, &contract_id);

    client.initialize(&admin);

    let ops = decode_ops(data);
    let mut model: [ModelState; MAX_TX_IDS] = [ModelState::Unknown; MAX_TX_IDS];
    let mut executed_count: [u32; MAX_TX_IDS] = [0; MAX_TX_IDS];

    for op in ops {
        match op {
            Op::Queue { tx_id, delay } => {
                let id = tx_id_bytes(&env, tx_id);
                let target = Address::generate(&env);
                let function = Symbol::new(&env, "noop");
                let args: Vec<Val> = Vec::new(&env);

                let result = client.try_queue_transaction(
                    &admin,
                    &id,
                    &target,
                    &function,
                    &args,
                    &delay,
                );

                match model[tx_id as usize] {
                    ModelState::Unknown => {
                        // First queue of this ID must succeed.
                        assert!(
                            result.is_ok(),
                            "queue of fresh tx_id {} must succeed",
                            tx_id
                        );
                        model[tx_id as usize] = ModelState::Queued;
                    }
                    ModelState::Queued => {
                        // Re-queuing an already queued transaction must fail.
                        assert!(
                            result.is_err(),
                            "re-queue of queued tx_id {} must fail",
                            tx_id
                        );
                    }
                    ModelState::Executed => {
                        // Re-queuing an executed transaction must fail.
                        assert!(
                            result.is_err(),
                            "re-queue of executed tx_id {} must fail",
                            tx_id
                        );
                    }
                    ModelState::Cancelled => {
                        // Re-queuing a cancelled transaction must fail.
                        assert!(
                            result.is_err(),
                            "re-queue of cancelled tx_id {} must fail",
                            tx_id
                        );
                    }
                }
            }
            Op::Execute { tx_id } => {
                let id = tx_id_bytes(&env, tx_id);
                let result = client.try_execute_transaction(&id);

                match model[tx_id as usize] {
                    ModelState::Unknown => {
                        assert!(
                            result.is_err(),
                            "execute of unknown tx_id {} must fail",
                            tx_id
                        );
                    }
                    ModelState::Queued => {
                        // Execution may succeed (if delay elapsed) or fail
                        // (if still timelocked); either way the invariant
                        // below must hold.
                        if result.is_ok() {
                            model[tx_id as usize] = ModelState::Executed;
                            executed_count[tx_id as usize] += 1;
                        }
                    }
                    ModelState::Executed => {
                        // Core invariant: an executed transaction can never
                        // be executed again.
                        assert!(
                            result.is_err(),
                            "double execution of tx_id {} must fail",
                            tx_id
                        );
                        executed_count[tx_id as usize] += 1;
                    }
                    ModelState::Cancelled => {
                        // A cancelled transaction cannot be executed.
                        assert!(
                            result.is_err(),
                            "execute of cancelled tx_id {} must fail",
                            tx_id
                        );
                    }
                }

                // Invariant: no transaction ID is ever executed more than once.
                assert!(
                    executed_count[tx_id as usize] <= 1,
                    "tx_id {} executed {} times",
                    tx_id,
                    executed_count[tx_id as usize]
                );
            }
            Op::Cancel { tx_id } => {
                let id = tx_id_bytes(&env, tx_id);
                let result = client.try_cancel_transaction(&admin, &id);

                match model[tx_id as usize] {
                    ModelState::Unknown => {
                        assert!(
                            result.is_err(),
                            "cancel of unknown tx_id {} must fail",
                            tx_id
                        );
                    }
                    ModelState::Queued => {
                        if result.is_ok() {
                            model[tx_id as usize] = ModelState::Cancelled;
                        }
                    }
                    ModelState::Executed => {
                        assert!(
                            result.is_err(),
                            "cancel of executed tx_id {} must fail",
                            tx_id
                        );
                    }
                    ModelState::Cancelled => {
                        assert!(
                            result.is_err(),
                            "cancel of already cancelled tx_id {} must fail",
                            tx_id
                        );
                    }
                }
            }
            Op::AdvanceLedger { delta } => {
                let current = env.ledger().sequence();
                env.ledger().set_sequence_number(current.saturating_add(delta));
            }
        }

        // After each step, the model must agree with the contract's view of
        // every transaction ID that has been touched.
        for idx in 0..MAX_TX_IDS {
            if model[idx] == ModelState::Unknown {
                continue;
            }
            let id = tx_id_bytes(&env, idx as u8);
            let contract_state = client.get_transaction(&id);
            assert_eq!(
                to_model_state(contract_state),
                model[idx],
                "model/contract state mismatch for tx_id {}",
                idx
            );
        }
    }
}

fuzz_target!(|data: &[u8]| {
    // The fuzzer input drives a single state sequence; libFuzzer will invoke
    // this target many times. To satisfy the acceptance criterion of running
    // 10,000 generated state sequences without invariant violations, we also
    // derive deterministic sub-sequences from the input so a single corpus
    // entry exercises many sequences.
    run_sequence(data);

    // Derive additional deterministic sequences from the same input so that
    // repeated fuzzing quickly covers the required number of sequences.
    let mut seed = 0u64;
    for &b in data {
        seed = seed.wrapping_mul(31).wrapping_add(b as u64);
    }
    for i in 0..REQUIRED_SEQUENCES {
        let mut derived = Vec::with_capacity(data.len());
        let mut x = seed.wrapping_add(i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        for _ in 0..data.len().max(1) {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            derived.push((x & 0xFF) as u8);
        }
        run_sequence(&derived);
    }
});