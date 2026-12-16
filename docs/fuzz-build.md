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

## Running the fuzz targets

Both targets below are libFuzzer targets and require a nightly toolchain plus `cargo-fuzz`:

```sh
cargo install cargo-fuzz
```

### `airdrop_merkle_proof` (issue [#1520](https://github.com/Fidelis900/soroban-starter-kit/issues/1520))

```sh
cargo +nightly fuzz run airdrop_merkle_proof
```

The harness builds a random Merkle tree over a random set of claimant allocations, then:

- asserts that every **valid** proof generated from the tree is accepted (no false rejections);
- injects bit-flips into the proof (leaf, sibling hashes, and branch indices) and asserts that
  **100%** of the tampered proofs are rejected;
- mutates the claimant allocation value while keeping the proof intact and asserts rejection, so a
  forged allocation can never be proven.

Any accepted forged proof, or any rejected valid proof, aborts the run and is reported as a crash.

### `ballot_isqrt_precision` (issue [#1521](https://github.com/Fidelis900/soroban-starter-kit/issues/1521))

```sh
cargo +nightly fuzz run ballot_isqrt_precision
```

The harness feeds arbitrary `u128` values (including `u128::MAX`) into the contract's integer square
root used by quadratic voting, and compares the result against a high-precision floating-point
baseline. It asserts that the absolute error is **strictly less than 1 integer unit** for every
input, i.e. the contract result is either `floor(sqrt(x))` or `floor(sqrt(x)) + 1`. Truncation
errors larger than one unit, or overflow/panic on `u128::MAX`, fail the run.

### Corpus and seeding notes

- Seed corpora live in `fuzz/corpus/<target>/`. Add hand-written seeds there (e.g. a known-good
  proof and its bit-flipped variants for `airdrop_merkle_proof`; `0`, `1`, perfect squares, and
  `u128::MAX` for `ballot_isqrt_precision`) to speed up coverage.
- `airdrop_merkle_proof` derives its tree from the fuzz input, so it needs no external fixtures; the
  corpus only steers the tree shape and proof mutations.
- `ballot_isqrt_precision` is cheap per iteration; run it with `-max_total_time=60` for a quick
  smoke check, or let it run longer to sweep the `u128` range.
- Crashes are written to `fuzz/artifacts/<target>/`; reproduce with
  `cargo +nightly fuzz run <target> fuzz/artifacts/<target>/<crash-file>`.
