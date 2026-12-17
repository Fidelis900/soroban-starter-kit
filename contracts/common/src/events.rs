// `#[contracttype]` and `#[contracterror]` generate undocumented items.
#![allow(missing_docs)]
//! Structured event-emitting helpers for Soroban contracts.
//!
//! # Schema
//!
//! Every event emitted through this module follows the **3-topic schema**:
//!
//! ```text
//! topics: (CONTRACT_ID: Address, EVENT_TYPE: Symbol, ENTITY_ID: Val)
//! data:   <structured payload — any Val-compatible type>
//! ```
//!
//! | Topic position | Type      | Description                                     |
//! |----------------|-----------|-------------------------------------------------|
//! | 0 (`contract`) | `Address` | The emitting contract's own address             |
//! | 1 (`event_type`) | `Symbol` | A short, snake_case name for the event (e.g. `"transfer"`) |
//! | 2 (`entity_id`) | `Val`    | Primary entity involved (address, ID, or unit)  |
//!
//! This layout enables indexers to filter by contract, event type, or entity
//! without decoding the payload.
//!
//! # Usage
//!
//! ## Using `emit_event!` macro
//!
//! ```ignore
//! use soroban_common::emit_event;
//! use soroban_sdk::{Env, Address, Symbol};
//!
//! let env: Env = /* ... */;
//! let contract_id = env.current_contract_address();
//! let recipient: Address = /* ... */;
//! let amount: i128 = 1_000;
//!
//! emit_event!(env, contract_id, "transfer", recipient, amount);
//! ```
//!
//! ## Using the helper functions directly
//!
//! ```ignore
//! use soroban_common::events::emit;
//! use soroban_sdk::{Env, IntoVal};
//!
//! emit(
//!     &env,
//!     &env.current_contract_address(),
//!     "transfer",
//!     recipient.into_val(&env),
//!     amount,
//! );
//! ```
//!
//! See [`docs/events.md`](../../docs/events.md) for the full schema
//! documentation and worked examples.

use soroban_sdk::{Address, Env, IntoVal, Symbol, Val};

// ─── Core emit function ───────────────────────────────────────────────────────

/// Emit a structured event following the standard 3-topic schema.
///
/// # Parameters
///
/// - `env` — the contract [`Env`].
/// - `contract` — the emitting contract's address (use
///   `env.current_contract_address()`).
/// - `event_type` — a short, snake_case string naming the event (max 32 chars,
///   Soroban `Symbol` constraint).
/// - `entity_id` — the primary entity involved: an `Address`, numeric ID, or
///   `()` for contract-level events that do not concern a specific entity.
/// - `data` — the structured payload.  Any type that implements
///   `IntoVal<Env, Val>`.
///
/// # Examples
///
/// ```ignore
/// use soroban_common::events::emit;
/// use soroban_sdk::{Address, Env};
///
/// pub fn emit_transfer(env: &Env, from: &Address, to: &Address, amount: i128) {
///     emit(
///         env,
///         &env.current_contract_address(),
///         "transfer",
///         from.clone(),
///         (to.clone(), amount),
///     );
/// }
/// ```
pub fn emit<E, D>(env: &Env, contract: &Address, event_type: &str, entity_id: E, data: D)
where
    E: IntoVal<Env, Val>,
    D: IntoVal<Env, Val>,
{
    let sym = Symbol::new(env, event_type);
    env.events().publish(
        (contract.clone(), sym, entity_id),
        data,
    );
}

/// Emit a structured event where the entity is `()` (no specific entity).
///
/// Convenience wrapper around [`emit`] for contract-level events such as
/// initialization, pause, or upgrade.
///
/// # Examples
///
/// ```ignore
/// use soroban_common::events::emit_contract;
///
/// emit_contract(&env, &env.current_contract_address(), "initialized", admin_address);
/// ```
pub fn emit_contract<D>(env: &Env, contract: &Address, event_type: &str, data: D)
where
    D: IntoVal<Env, Val>,
{
    emit(env, contract, event_type, (), data);
}

// ─── emit_event! macro ────────────────────────────────────────────────────────

/// Emit a structured event following the standard 3-topic schema.
///
/// # Syntax
///
/// ```ignore
/// // With entity_id:
/// emit_event!(env, contract_id, "event_type", entity_id, payload);
///
/// // Without entity_id (uses `()` — suitable for contract-level events):
/// emit_event!(env, contract_id, "event_type", payload);
/// ```
///
/// # Examples
///
/// ```ignore
/// use soroban_common::emit_event;
/// use soroban_sdk::{Address, Env};
///
/// let env = Env::default();
/// let contract = env.current_contract_address();
/// let user: Address = Address::generate(&env);
///
/// // With entity:
/// emit_event!(env, contract, "staked", user, (1000i128, 5000i128));
///
/// // Without entity (contract-level event):
/// emit_event!(env, contract, "initialized", (admin, token));
/// ```
#[macro_export]
macro_rules! emit_event {
    // 5-argument form: env, contract, event_type, entity_id, data
    ($env:expr, $contract:expr, $event_type:expr, $entity_id:expr, $data:expr) => {
        $crate::events::emit(&$env, &$contract, $event_type, $entity_id, $data)
    };
    // 4-argument form: env, contract, event_type, data (entity = ())
    ($env:expr, $contract:expr, $event_type:expr, $data:expr) => {
        $crate::events::emit_contract(&$env, &$contract, $event_type, $data)
    };
}

// ─── Typed event helpers ──────────────────────────────────────────────────────

/// Emit a `"initialized"` event (contract-level, no specific entity).
///
/// Payload: the admin `Address` that initialized the contract.
pub fn emit_initialized(env: &Env, admin: &Address) {
    let contract = env.current_contract_address();
    emit_contract(env, &contract, "initialized", admin.clone());
}

/// Emit a `"paused"` event.
///
/// Payload: the admin `Address` that triggered the pause.
pub fn emit_paused(env: &Env, admin: &Address) {
    let contract = env.current_contract_address();
    emit_contract(env, &contract, "paused", admin.clone());
}

/// Emit an `"unpaused"` event.
///
/// Payload: the admin `Address` that triggered the unpause.
pub fn emit_unpaused(env: &Env, admin: &Address) {
    let contract = env.current_contract_address();
    emit_contract(env, &contract, "unpaused", admin.clone());
}

/// Emit an `"upgraded"` event.
///
/// Payload: `(admin, new_wasm_hash)`.
pub fn emit_upgraded(env: &Env, admin: &Address, new_wasm_hash: &soroban_sdk::BytesN<32>) {
    let contract = env.current_contract_address();
    emit_contract(env, &contract, "upgraded", (admin.clone(), new_wasm_hash.clone()));
}

/// Emit a `"transfer"` event.
///
/// Entity: `from` address.
/// Payload: `(to, amount)`.
pub fn emit_transfer(env: &Env, from: &Address, to: &Address, amount: i128) {
    let contract = env.current_contract_address();
    emit(env, &contract, "transfer", from.clone(), (to.clone(), amount));
}

/// Emit a `"mint"` event.
///
/// Entity: `recipient` address.
/// Payload: `amount`.
pub fn emit_mint(env: &Env, recipient: &Address, amount: i128) {
    let contract = env.current_contract_address();
    emit(env, &contract, "mint", recipient.clone(), amount);
}

/// Emit a `"burn"` event.
///
/// Entity: `account` address.
/// Payload: `amount`.
pub fn emit_burn(env: &Env, account: &Address, amount: i128) {
    let contract = env.current_contract_address();
    emit(env, &contract, "burn", account.clone(), amount);
}

// ─── Event schema validation helpers ─────────────────────────────────────────

/// Validates that an emitted event (from test helpers) follows the 3-topic
/// schema: `(Address, Symbol, Val)`.
///
/// Returns `true` if the topic vector has exactly 3 elements and the first two
/// elements are of the expected types.  Intended for use in test assertions.
///
/// # Panics
///
/// Does not panic; always returns a `bool`.
#[cfg(test)]
#[must_use]
pub fn validate_event_schema(
    env: &Env,
    topics: &soroban_sdk::Vec<Val>,
) -> bool {
    use soroban_sdk::{Address, Symbol, TryFromVal};
    if topics.len() != 3 {
        return false;
    }
    let t0 = topics.get(0).map(|v| Address::try_from_val(env, &v).is_ok()).unwrap_or(false);
    let t1 = topics.get(1).map(|v| Symbol::try_from_val(env, &v).is_ok()).unwrap_or(false);
    t0 && t1
}

// ─── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use soroban_sdk::testutils::{Address as _, Events};
    use soroban_sdk::{Address, Env, IntoVal, Symbol, TryFromVal, Val};

    /// A minimal contract host needed to register a current contract address.
    #[soroban_sdk::contract]
    struct EventHost;

    // ── emit() produces the correct 3-topic structure ─────────────────────

    #[test]
    fn emit_produces_three_topics() {
        let env = Env::default();
        let id = env.register(EventHost, ());
        env.as_contract(&id, || {
            let contract = env.current_contract_address();
            let user = Address::generate(&env);
            emit(&env, &contract, "transfer", user.clone(), 42i128);

            let events = env.events().all();
            assert_eq!(events.len(), 1, "expected exactly one event");

            let (_, topics, _) = events.get(0).unwrap();
            assert_eq!(topics.len(), 3, "expected 3 topics");
        });
    }

    #[test]
    fn emit_topic_0_is_contract_address() {
        let env = Env::default();
        let id = env.register(EventHost, ());
        env.as_contract(&id, || {
            let contract = env.current_contract_address();
            let user = Address::generate(&env);
            emit(&env, &contract, "transfer", user.clone(), 100i128);

            let events = env.events().all();
            let (_, topics, _) = events.get(0).unwrap();
            let emitted_contract = Address::try_from_val(&env, &topics.get(0).unwrap()).unwrap();
            assert_eq!(emitted_contract, contract);
        });
    }

    #[test]
    fn emit_topic_1_is_event_type_symbol() {
        let env = Env::default();
        let id = env.register(EventHost, ());
        env.as_contract(&id, || {
            let contract = env.current_contract_address();
            emit(&env, &contract, "staked", (), 999i128);

            let events = env.events().all();
            let (_, topics, _) = events.get(0).unwrap();
            let sym = Symbol::try_from_val(&env, &topics.get(1).unwrap()).unwrap();
            assert_eq!(sym, Symbol::new(&env, "staked"));
        });
    }

    #[test]
    fn emit_topic_2_is_entity_id() {
        let env = Env::default();
        let id = env.register(EventHost, ());
        env.as_contract(&id, || {
            let contract = env.current_contract_address();
            let user = Address::generate(&env);
            emit(&env, &contract, "transfer", user.clone(), 0i128);

            let events = env.events().all();
            let (_, topics, _) = events.get(0).unwrap();
            let entity = Address::try_from_val(&env, &topics.get(2).unwrap()).unwrap();
            assert_eq!(entity, user);
        });
    }

    #[test]
    fn emit_data_carries_payload() {
        let env = Env::default();
        let id = env.register(EventHost, ());
        env.as_contract(&id, || {
            let contract = env.current_contract_address();
            let user = Address::generate(&env);
            let amount: i128 = 12_345;
            emit(&env, &contract, "mint", user.clone(), amount);

            let events = env.events().all();
            let (_, _, data) = events.get(0).unwrap();
            let emitted_amount: i128 = i128::try_from_val(&env, &data).unwrap();
            assert_eq!(emitted_amount, amount);
        });
    }

    // ── emit_contract() uses () as entity_id ─────────────────────────────

    #[test]
    fn emit_contract_uses_unit_entity() {
        let env = Env::default();
        let id = env.register(EventHost, ());
        env.as_contract(&id, || {
            let contract = env.current_contract_address();
            let admin = Address::generate(&env);
            emit_contract(&env, &contract, "initialized", admin.clone());

            let events = env.events().all();
            assert_eq!(events.len(), 1);
            let (_, topics, _) = events.get(0).unwrap();
            assert_eq!(topics.len(), 3);

            // Topic[2] should be the unit value.
            let entity_val: Val = topics.get(2).unwrap();
            let as_unit = <()>::try_from_val(&env, &entity_val);
            assert!(as_unit.is_ok(), "entity_id should be unit () for contract events");
        });
    }

    // ── emit_event! macro ─────────────────────────────────────────────────

    #[test]
    fn emit_event_macro_five_args() {
        let env = Env::default();
        let id = env.register(EventHost, ());
        env.as_contract(&id, || {
            let contract = env.current_contract_address();
            let user = Address::generate(&env);
            emit_event!(env, contract, "unstaked", user.clone(), 500i128);

            let events = env.events().all();
            assert_eq!(events.len(), 1);
            let (_, topics, data) = events.get(0).unwrap();
            let sym = Symbol::try_from_val(&env, &topics.get(1).unwrap()).unwrap();
            assert_eq!(sym, Symbol::new(&env, "unstaked"));
            let amount: i128 = i128::try_from_val(&env, &data).unwrap();
            assert_eq!(amount, 500);
        });
    }

    #[test]
    fn emit_event_macro_four_args() {
        let env = Env::default();
        let id = env.register(EventHost, ());
        env.as_contract(&id, || {
            let contract = env.current_contract_address();
            let admin = Address::generate(&env);
            emit_event!(env, contract, "paused", admin.clone());

            let events = env.events().all();
            assert_eq!(events.len(), 1);
            let (_, topics, _) = events.get(0).unwrap();
            let sym = Symbol::try_from_val(&env, &topics.get(1).unwrap()).unwrap();
            assert_eq!(sym, Symbol::new(&env, "paused"));
        });
    }

    // ── Typed helpers ─────────────────────────────────────────────────────

    #[test]
    fn emit_initialized_produces_correct_event() {
        let env = Env::default();
        let id = env.register(EventHost, ());
        env.as_contract(&id, || {
            let admin = Address::generate(&env);
            emit_initialized(&env, &admin);

            let events = env.events().all();
            assert_eq!(events.len(), 1);
            let (_, topics, data) = events.get(0).unwrap();
            let sym = Symbol::try_from_val(&env, &topics.get(1).unwrap()).unwrap();
            assert_eq!(sym, Symbol::new(&env, "initialized"));
            let emitted_admin = Address::try_from_val(&env, &data).unwrap();
            assert_eq!(emitted_admin, admin);
        });
    }

    #[test]
    fn emit_transfer_has_correct_entity_and_payload() {
        let env = Env::default();
        let id = env.register(EventHost, ());
        env.as_contract(&id, || {
            let from = Address::generate(&env);
            let to = Address::generate(&env);
            emit_transfer(&env, &from, &to, 777);

            let events = env.events().all();
            assert_eq!(events.len(), 1);
            let (_, topics, _) = events.get(0).unwrap();
            // Topic[2] is the `from` address.
            let entity = Address::try_from_val(&env, &topics.get(2).unwrap()).unwrap();
            assert_eq!(entity, from);
        });
    }

    #[test]
    fn emit_mint_entity_is_recipient() {
        let env = Env::default();
        let id = env.register(EventHost, ());
        env.as_contract(&id, || {
            let recipient = Address::generate(&env);
            emit_mint(&env, &recipient, 100);

            let events = env.events().all();
            let (_, topics, data) = events.get(0).unwrap();
            let sym = Symbol::try_from_val(&env, &topics.get(1).unwrap()).unwrap();
            assert_eq!(sym, Symbol::new(&env, "mint"));
            let entity = Address::try_from_val(&env, &topics.get(2).unwrap()).unwrap();
            assert_eq!(entity, recipient);
            let amount: i128 = i128::try_from_val(&env, &data).unwrap();
            assert_eq!(amount, 100);
        });
    }

    // ── validate_event_schema ─────────────────────────────────────────────

    #[test]
    fn validate_event_schema_accepts_valid_3_topic_event() {
        let env = Env::default();
        let id = env.register(EventHost, ());
        env.as_contract(&id, || {
            let contract = env.current_contract_address();
            let user = Address::generate(&env);
            emit(&env, &contract, "transfer", user.clone(), 0i128);

            let events = env.events().all();
            let (_, topics, _) = events.get(0).unwrap();
            assert!(
                validate_event_schema(&env, &topics),
                "valid 3-topic event should pass schema validation"
            );
        });
    }

    #[test]
    fn validate_event_schema_rejects_wrong_topic_count() {
        let env = Env::default();
        // Build a fake 2-topic vector.
        let sym = Symbol::new(&env, "test");
        let mut topics = soroban_sdk::Vec::new(&env);
        topics.push_back(sym.into_val(&env));
        topics.push_back(sym.into_val(&env));
        assert!(
            !validate_event_schema(&env, &topics),
            "2-topic event should fail schema validation"
        );
    }

    // ── Multiple events are all correctly structured ───────────────────────

    #[test]
    fn multiple_emits_all_have_three_topics() {
        let env = Env::default();
        let id = env.register(EventHost, ());
        env.as_contract(&id, || {
            let contract = env.current_contract_address();
            let user1 = Address::generate(&env);
            let user2 = Address::generate(&env);
            emit(&env, &contract, "transfer", user1.clone(), 1i128);
            emit(&env, &contract, "transfer", user2.clone(), 2i128);
            emit_contract(&env, &contract, "paused", user1.clone());

            let events = env.events().all();
            assert_eq!(events.len(), 3);
            for i in 0..3 {
                let (_, topics, _) = events.get(i).unwrap();
                assert_eq!(topics.len(), 3, "event {i} should have 3 topics");
            }
        });
    }
}
