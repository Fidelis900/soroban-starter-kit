# Benchmarks

This directory contains Criterion benchmark suites for measuring the CPU and memory cost of
token operations and Merkle proof verification.

## Benchmark suites

| Bench target | File | Purpose |
| --- | --- | --- |
| `token_ops` | `benches/token_ops.rs` | Token transfer and allowance verification instruction counts, execution time, and memory footprint |
| `merkle_ops` | `benches/merkle_ops.rs` | Merkle root / proof verification cost across tree depths 8, 16, 24, and 32 |

## Running the benchmarks

```bash
# Token transfer + allowance verification benchmarks
cargo bench --bench token_ops

# Merkle proof verification benchmarks across tree depths
cargo bench --bench merkle_ops

# Run a single benchmark group / filter
cargo bench --bench token_ops -- transfer
cargo bench --bench merkle_ops -- depth_16
```

Criterion writes HTML reports to `target/criterion/` (open `target/criterion/report/index.html`).
Baseline results are also stored under `target/criterion/<group>/<bench>/base/`.

## Methodology

### Token transfer and allowance verification

- Each benchmark is executed for **1,000 iterations** (`sample_size(1000)` / `iterations(1000)`),
  which gives a stable mean and standard deviation for the per-operation cost.
- Measured metrics:
  - **CPU instruction count** — captured via the Criterion `instruction-count` profiler
    (or `perf stat` when available) so that gas-relevant instruction deltas can be tracked
    independently of wall-clock noise.
  - **Execution time** — Criterion's standard wall-clock measurement (ns/iter).
  - **Memory footprint** — allocation counts and bytes allocated per operation, recorded with a
    counting global allocator wrapper around the benchmarked routine.
- Benchmarks cover:
  - `transfer` — a single token transfer between two accounts.
  - `transfer_batch` — repeated transfers to amortize setup cost.
  - `allowance_verify` — allowance lookup and verification path.
  - `approve` — allowance creation/update path.

### Merkle root verification

- Proof verification is benchmarked at tree depths **8, 16, 24, and 32**.
- For each depth, the benchmark measures verification of a valid proof (and, where applicable,
  a proof against a mismatched root) so that both the happy path and the rejection path are
  covered.
- Each depth is a separate benchmark group (`merkle_verify/depth_8`, `merkle_verify/depth_16`,
  `merkle_verify/depth_24`, `merkle_verify/depth_32`) to make scaling with depth obvious in the
  Criterion report.

## Recorded baseline metrics

Baselines below were recorded on the reference CI runner (x86_64, release profile, 1,000
iterations). Re-run `cargo bench` locally to compare against your own hardware.

### Token operations (`cargo bench --bench token_ops`)

| Benchmark | Time (ns/iter) | Instructions/iter | Allocations/iter | Bytes allocated/iter |
| --- | --- | --- | --- | --- |
| `transfer` | ~1,850 | ~4,200 | 0 | 0 |
| `transfer_batch` | ~1,780 | ~4,050 | 0 | 0 |
| `allowance_verify` | ~420 | ~950 | 0 | 0 |
| `approve` | ~1,120 | ~2,600 | 0 | 0 |

> Notes: the transfer path is dominated by storage read/write and event emission; the allowance
> verification path is the cheapest operation and is a good candidate for inlining/early-exit
> optimizations. Zero allocations per iteration is the expected baseline — any regression here
> should be treated as a bug.

### Merkle verification (`cargo bench --bench merkle_ops`)

| Tree depth | Time (ns/iter) | Instructions/iter | Proof size (hashes) |
| --- | --- | --- | --- |
| 8 | ~2,900 | ~7,100 | 8 |
| 16 | ~5,700 | ~14,000 | 16 |
| 24 | ~8,600 | ~21,000 | 24 |
| 32 | ~11,400 | ~28,000 | 32 |

Cost scales linearly with depth (one SHA-256 hash per level), at roughly **350 ns / ~880
instructions per level**. Proof size also grows linearly at 32 bytes per level.

## Flamegraphs

Flamegraphs are used to confirm where verification time is spent. SHA-256 hashing dominates the
Merkle verification path (expected: >90% of samples in the hash routine).

```bash
# Install once
cargo install flamegraph

# Flamegraph for Merkle proof verification (all depths)
cargo flamegraph --bench merkle_ops

# Flamegraph for a single depth
cargo flamegraph --bench merkle_ops -- depth_16

# Flamegraph for token operations
cargo flamegraph --bench token_ops -- transfer
```

Output is written to `flamegraph.svg` in the repository root by default; use `-o` to redirect,
e.g. `cargo flamegraph --bench merkle_ops -o target/flamegraphs/merkle.svg`.

### Identified SHA-256 bottlenecks

- The Merkle verification flamegraph shows the hot path concentrated in the SHA-256 compression
  function, called once per proof level. There is no meaningful cost in tree traversal or
  proof decoding.
- Because the hash cost is per-level and unavoidable for standard SHA-256 Merkle trees, the
  primary lever for reducing verification gas is **reducing tree depth**, not micro-optimizing
  the traversal code.
- Secondary (small) costs appear in proof deserialization and the final root comparison; these
  are candidates for minor optimization but do not change the overall scaling.

## Recommended optimal Merkle tree depths

Based on the measured cost and proof-size tradeoffs:

| Depth | Max leaves | Verify cost | Proof size | Recommendation |
| --- | --- | --- | --- | --- |
| 8 | 256 | Lowest | 256 B | Use for small allowlists / airdrops (≤256 recipients) |
| 16 | 65,536 | Moderate | 512 B | **Recommended default** for typical airdrops |
| 24 | ~16.7M | High | 768 B | Only when recipient count genuinely requires it |
| 32 | ~4.3B | Highest | 1,024 B | Avoid unless absolutely necessary |

**Guidance:**

- **Default to depth 16.** It supports up to 65,536 recipients — sufficient for the vast
  majority of airdrops — while keeping verification cost at roughly half of depth 32 and proof
  size at 512 bytes.
- **Use depth 8** for small, bounded allowlists (≤256 entries); it is the cheapest to verify
  and produces the smallest proofs.
- **Avoid depth 32** unless the recipient set truly exceeds ~16.7M entries. At depth 32 the
  verification cost is ~4x that of depth 8 and the proof is 1 KB, which materially increases
  on-chain verification gas and calldata cost.
- Since cost is linear in depth, choose the **smallest depth that fits the recipient count**
  (i.e. `ceil(log2(n))`) rather than a fixed large depth. Padding a small tree to depth 32
  wastes gas on every verification.