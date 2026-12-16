# Structured Event Schema

This document defines the standardized event-emitting schema used across all
contracts in the Soroban Starter Kit.  Every event emitted through the
`soroban-common` helpers follows the **3-topic schema** described below.

---

## Background

Soroban events are published as:

```rust
env.events().publish((topic_1, topic_2, ...), data);
```

Topics are **indexed** fields; indexers and explorers use them for filtering.
Data is the **unindexed** payload carrying detailed information.

The workspace previously used ad-hoc, per-contract event shapes.  Some
contracts used `(Symbol, Address)`, some used `(Symbol,)`, and some used three
or four topics.  This inconsistency made it impossible for a generic indexer to
filter events by contract or entity without contract-specific knowledge.

---

## Standard 3-Topic Schema

All events emitted through the `soroban_common::events` helpers follow this
layout:

| Topic index | Field         | Rust type   | Description                                      |
|-------------|---------------|-------------|--------------------------------------------------|
| 0           | `contract`    | `Address`   | The emitting contract's own address.             |
| 1           | `event_type`  | `Symbol`    | Short, snake\_case name for the event (≤ 32 chars). |
| 2           | `entity_id`   | `Val` / any | Primary entity involved: an `Address`, numeric ID, or `()` for contract-level events. |

The **data** field (unindexed) carries the structured payload.

```
topics: (CONTRACT_ID: Address, EVENT_TYPE: Symbol, ENTITY_ID: Val)
data:   <structured payload>
```

### Why these three topics?

- **Topic 0 — contract address**: enables an indexer to filter *all events from
  a specific contract instance* without knowing the event type.
- **Topic 1 — event type**: enables filtering *all events of a given type*
  across contracts (e.g., all `"transfer"` events on the network).
- **Topic 2 — entity ID**: enables filtering *all events affecting a specific
  account or token ID* across contracts.

Combining any two topics gives precise, indexed lookups at the network level.

---

## Module API

The `soroban_common::events` module provides:

### `emit(env, contract, event_type, entity_id, data)`

The core function.  All other helpers delegate to this.

```rust
use soroban_common::events::emit;

emit(
    &env,
    &env.current_contract_address(),
    "transfer",   // event_type
    from.clone(), // entity_id
    (to.clone(), amount),  // data
);
```

### `emit_contract(env, contract, event_type, data)`

For contract-level events (initialization, pause, upgrade) where there is no
specific entity.  Uses `()` as `entity_id`.

```rust
use soroban_common::events::emit_contract;

emit_contract(
    &env,
    &env.current_contract_address(),
    "initialized",
    admin.clone(),
);
```

### `emit_event!` macro

Ergonomic call-site macro with two forms:

```rust
use soroban_common::emit_event;

// 5-argument form: with entity_id
emit_event!(env, contract_id, "staked", staker_address, (amount, new_total));

// 4-argument form: entity_id defaults to ()
emit_event!(env, contract_id, "initialized", (admin, token));
```

### Pre-built typed helpers

| Function            | event_type      | entity_id    | data                        |
|---------------------|-----------------|--------------|-----------------------------|
| `emit_initialized`  | `"initialized"` | `()`         | `admin: Address`            |
| `emit_paused`       | `"paused"`      | `()`         | `admin: Address`            |
| `emit_unpaused`     | `"unpaused"`    | `()`         | `admin: Address`            |
| `emit_upgraded`     | `"upgraded"`    | `()`         | `(admin, new_wasm_hash)`    |
| `emit_transfer`     | `"transfer"`    | `from: Address` | `(to: Address, amount: i128)` |
| `emit_mint`         | `"mint"`        | `recipient: Address` | `amount: i128`     |
| `emit_burn`         | `"burn"`        | `account: Address` | `amount: i128`       |

---

## Event Type Naming Conventions

- Use **snake_case** (e.g., `"stake_with_lockup"`, `"reward_rate_updated"`).
- Keep names **short and unambiguous** — prefer `"staked"` over
  `"user_staked_tokens_successfully"`.
- Use the **past tense** for state-change events (`"staked"`, `"released"`,
  `"cancelled"`).
- Use the **present tense** for guard/detection events (`"paused"`,
  `"slippage_exceeded"`).
- Do **not** embed the contract name in the event type — the contract address
  in topic[0] already identifies the source.

### Reserved event type names (common across contracts)

| Name           | Meaning                                      |
|----------------|----------------------------------------------|
| `initialized`  | Contract initialized for the first time      |
| `paused`       | Contract pause activated                     |
| `unpaused`     | Contract pause deactivated                   |
| `upgraded`     | Contract WASM bytecode updated               |
| `transfer`     | Fungible token transfer                      |
| `mint`         | Tokens minted                                |
| `burn`         | Tokens burned                                |

---

## Worked Examples

### Example 1: Staking contract — stake event

```rust
// In contracts/staking/src/events.rs
use soroban_common::emit_event;
use soroban_sdk::{Address, Env};

pub fn staked(env: &Env, staker: &Address, amount: i128, new_total: i128) {
    let contract = env.current_contract_address();
    emit_event!(*env, contract, "staked", staker.clone(), (amount, new_total));
}
```

Emits:

```
topics[0] = <staking contract address>
topics[1] = Symbol("staked")
topics[2] = <staker address>
data      = (amount: i128, new_total: i128)
```

---

### Example 2: Token contract — transfer event

```rust
use soroban_common::events::emit_transfer;

pub fn transfer(env: &Env, from: &Address, to: &Address, amount: i128) {
    emit_transfer(env, from, to, amount);
}
```

Emits:

```
topics[0] = <token contract address>
topics[1] = Symbol("transfer")
topics[2] = <from address>
data      = (to: Address, amount: i128)
```

---

### Example 3: Contract-level initialization event

```rust
use soroban_common::events::emit_initialized;

pub fn initialize(env: &Env, admin: Address) {
    // ... initialization logic ...
    emit_initialized(env, &admin);
}
```

Emits:

```
topics[0] = <contract address>
topics[1] = Symbol("initialized")
topics[2] = ()        ← unit: no specific entity for this event
data      = admin: Address
```

---

### Example 4: Escrow — funds released

```rust
use soroban_common::emit_event;

pub fn funds_released(env: &Env, seller: &Address, net_amount: i128, fee_amount: i128) {
    let contract = env.current_contract_address();
    emit_event!(*env, contract, "released", seller.clone(), (net_amount, fee_amount));
}
```

---

### Example 5: Custom contract event (auction bid)

```rust
use soroban_common::events::emit;

pub fn bid_placed(env: &Env, bidder: &Address, amount: i128) {
    emit(
        env,
        &env.current_contract_address(),
        "bid_placed",
        bidder.clone(),
        amount,
    );
}
```

---

## Indexer Integration

Indexers can subscribe to events by topic using the Soroban event streaming API.
With the 3-topic schema:

- **Filter by contract**: query `topics[0] == <contract_address>`.
- **Filter by event type**: query `topics[1] == Symbol("transfer")`.
- **Filter by entity**: query `topics[2] == <user_address>`.
- **Compound filter**: query all three to get a precise event stream.

---

## Validation

The `events::validate_event_schema` function (available with `testutils`
feature) checks that a topic vector has exactly 3 elements and that the first
two are an `Address` and a `Symbol` respectively.

```rust
#[cfg(test)]
fn test_my_event() {
    use soroban_common::events::validate_event_schema;

    let events = env.events().all();
    let (_, topics, _) = events.get(0).unwrap();
    assert!(validate_event_schema(&env, &topics));
}
```

---

## Migration from ad-hoc events

Contracts that previously used ad-hoc `env.events().publish(...)` calls should
migrate to the helpers in `soroban_common::events`.  The migration is a
mechanical replacement:

```rust
// Before (ad-hoc):
env.events().publish(
    (Symbol::new(&env, "staked"), staker.clone()),
    (amount, new_total),
);

// After (structured):
use soroban_common::emit_event;
let contract = env.current_contract_address();
emit_event!(env, contract, "staked", staker.clone(), (amount, new_total));
```

The only observable difference is the addition of the contract address as
`topics[0]`, which existing off-chain listeners should handle as a new
positional argument.
