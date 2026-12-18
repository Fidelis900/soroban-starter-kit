# Common Helpers (`soroban-common`)

Reference for the TTL, guard, and pagination helpers shared by every contract.

## TTL bumping

Soroban entries expire when their TTL (in ledgers) reaches zero. Extend them on
every state-changing call.

| Constant | Value | Meaning |
|---|---|---|
| `LEDGER_LIFETIME_THRESHOLD` / `INSTANCE_TTL_THRESHOLD` | `120_960` (~7 days) | Extend only when remaining TTL drops below this |
| `LEDGER_BUMP_AMOUNT` / `INSTANCE_TTL_EXTEND_TO` | `518_400` (~30 days) | TTL after extension |

### Instance storage

Instance storage (admin, config, flags) shares one TTL for the whole contract.

```rust
use soroban_common::{bump_instance_default, extend_ttl_instance};

bump_instance_default(&env);                    // default thresholds
extend_ttl_instance(&env, 120_960, 518_400);    // custom thresholds
```

### Persistent storage

Each persistent key has its own TTL and must be bumped individually:

```rust
use soroban_common::{extend_ttl_persistent, LEDGER_LIFETIME_THRESHOLD, LEDGER_BUMP_AMOUNT};

extend_ttl_persistent(&env, &DataKey::Balance(addr), LEDGER_LIFETIME_THRESHOLD, LEDGER_BUMP_AMOUNT);
```

Extension is a no-op while TTL is above the threshold, so calling it on every
write is cheap. See [storage-ttl-runbook.md](storage-ttl-runbook.md) for rent
costs and archive restoration.

## Reentrancy guard (enter/exit)

`NonReentrantLock` sets a lock flag on *enter* (`acquire`) and clears it on
*exit* (`release` or drop). A nested call while the lock is held returns
`ReentrancyError::Reentrant`. The lock is released on success, error, and panic
paths; it is stored in temporary storage with `LOCK_TTL_LEDGERS` (100) so a
stuck lock self-expires.

```rust
use soroban_common::{non_reentrant, NonReentrantLock};

pub fn withdraw(env: Env, to: Address) -> Result<(), MyError> {
    let _guard = NonReentrantLock::acquire(&env).map_err(|_| MyError::Reentrant)?;
    // ... external calls / transfers ...
    Ok(())
} // guard dropped → lock released
```

Use `acquire_scoped(&env, scope)` for independent locks per function group, and
the `non_reentrant!` macro or `non_reentrant(env, f)` function for closure style.

## Pagination

`paginate(env, cursor, limit, max_page_size, advance, fetch)` walks a cursor,
collecting up to `limit` (clamped to `[1, max_page_size]`) items into a
`Page { items, next_cursor }`. Pass `next_cursor` back to continue; `None`
means the range is exhausted. `fetch` returning `None` skips that slot.

```rust
let page: Page<u64, u64> = paginate(
    &env, 0u64, 10, 50,
    |c| if c + 1 < next_id { Some(c + 1) } else { None },
    |c| load_active(&env, c),
);
```

## Admin and fee helpers

- `require_admin(env, caller, err)` — returns `err` unless `caller` is the stored admin, then calls `require_auth`.
- `apply_bps_fee(amount, bps)` — `None` on overflow or `bps > 10_000`.
- `bps_mul_div(amount, bps, denominator)` — saturating, truncating basis-point math.
