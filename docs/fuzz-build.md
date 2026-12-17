# Building the Fuzz Crate

Issue: [#1363](https://github.com/Fidelis900/soroban-starter-kit/issues/1363)

## Status

**The path in the issue is fixed.** In `fuzz/Cargo.toml`, the `multisig` dependency used to point at
`path = ".."`, the workspace root. That directory holds a virtual manifest, so Cargo failed with:

```
error: failed to get `multisig` as a dependency ... found a virtual manifest instead of a package manifest
```

Commit `9acb5bd3` changed it to:

```toml
[dependencies.soroban-multisig-template]
path = "../contracts/multisig"
```

All contract dependencies of `fuzz` now point at `../contracts/<name>`.

## Still open: workspace membership

`fuzz` is not in the root `Cargo.toml` `workspace.members`, and it isn't excluded either. Running
Cargo inside `fuzz/` still fails:

```
$ cd fuzz && cargo metadata --no-deps
error: current package believes it's in a workspace when it's not
...
this may be fixable by adding `fuzz` to the `workspace.members` array ...
```

`fuzz` uses `soroban-sdk = { workspace = true }`, so it must join the workspace. Giving it its own
empty `[workspace]` table would not work. The fix:

```toml
# Cargo.toml (root)
[workspace]
members = [
  # ...
  "fuzz",
]
```

`cargo-fuzz` builds with nightly and sanitizer flags. Joining the workspace doesn't change that,
because `cargo fuzz run <target>` still drives the build.

## Acceptance check

```sh
cargo check --package fuzz          # resolves dependencies and type-checks
cargo +nightly fuzz build           # optional, requires cargo-fuzz
```

> Note: `fuzz` also depends on `crowdfund`, which doesn't compile on `main` right now (see the
> "Known gaps" section of [ADR 0014](adr/0014-crowdfund-soft-hard-caps.md)). `cargo check --package fuzz`
> fails on that until the crowdfund crate is fixed, even with the manifest correct.

## Invariant fuzz targets

The following libFuzzer targets live in `fuzz/fuzz_targets/`. Each one drives a contract's pure
math or state logic with arbitrary inputs and asserts an invariant on every iteration.

| Target | Source | Invariant asserted | Required iterations |
| --- | --- | --- | --- |
| `swap_invariant` | `fuzz/fuzz_targets/swap_invariant.rs` | AMM constant-product `k` is non-decreasing across arbitrary sequences of buy and sell orders with random reserves and fees | 100,000 |
| `dutch_price_decay` | `fuzz/fuzz_targets/dutch_price_decay.rs` | Dutch auction price decays monotonically: `price(t2) <= price(t1)` for all `t2 >= t1` | 50,000 |
| `oracle_outlier_robustness` | `fuzz/fuzz_targets/oracle_outlier_robustness.rs` | The oracle median stays within honest bounds when adversarial reporters submit extreme values (`0`, `u64::MAX`), even with a Byzantine reporter fraction | — |
| `timelock_state_machine` | `fuzz/fuzz_targets/timelock_state_machine.rs` | No timelocked transaction can be executed more than once across random queue/cancel/execute sequences | 10,000 |

### Running the targets

```sh
# AMM swap invariant (100,000 cycles)
cargo +nightly fuzz run swap_invariant -- -runs=100000

# Dutch auction price decay (50,000 iterations)
cargo +nightly fuzz run dutch_price_decay -- -runs=50000

# Oracle median outlier rejection
cargo +nightly fuzz run oracle_outlier_robustness

# Timelock lifecycle state machine (10,000 state sequences)
cargo +nightly fuzz run timelock_state_machine -- -runs=10000
```

A run is considered passing when it completes the required iteration count with zero assertion
failures and no panics.
