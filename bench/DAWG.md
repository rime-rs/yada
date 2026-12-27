# DAWG construction benchmark

The optional builder implements bottom-up suffix-state minimization for sorted
byte keys and 31-bit terminal values. It retains the Darts-clone unit encoding.
The existing builder and all lookup APIs remain available.

## Method

Windows x64, Intel Core Ultra 5 125H, Rust 1.100.1 release profile and
Clang 23.1.7 (`-O3`). Benchmark processes pinned to logical CPU 4.
Five interleaved runs in deterministic randomized order; table entries are
medians of construction time and, within each process, seven shuffled full
exact-match query passes. Construction excludes file reading/writing. Native
Yada query times exclude conversion to aligned 32-bit units. Original
Darts-clone exact lookup is unchecked; this is not an end-to-end EVO score
benchmark.

The data generator samples actual encoded keys and weights from the public
Wanxiang model (SHA-256
`e9ddd501b7d536bc5ea1346f8f900ae49a719a05be349e0a17cb27e717143ca5`),
with a constant-value variant and a synthetic repeated-suffix workload.

```sh
python bench/tools/dawg_keys.py target/dawg-bench path/to/wanxiang-lts-zh-hans.gram
cargo build --release -p yada-bench --example dawg_compare
clang++ -std=c++17 -O3 -I path/to/darts/include bench/tools/darts_compare.cc -o target/dawg-bench/darts_compare
# Repeat for each .bin fixture, alternate order:
target/release/examples/dawg_compare plain target/dawg-bench/wanxiang-weighted.bin plain.da
target/release/examples/dawg_compare dawg target/dawg-bench/wanxiang-weighted.bin dawg.da
target/dawg-bench/darts_compare build target/dawg-bench/wanxiang-weighted.bin darts.da
target/dawg-bench/darts_compare read target/dawg-bench/wanxiang-weighted.bin dawg.da
target/release/examples/dawg_compare read target/dawg-bench/wanxiang-weighted.bin darts.da
```

On Windows use the executable's .exe suffix.

## Results

| Dataset | Keys | Plain Yada bytes | DAWG Yada bytes | Darts-clone bytes |
|---|---:|---:|---:|---:|
| Synthetic constant | 262144 | 2237440 | 1024 | 1024 |
| Synthetic weighted | 262144 | 2237440 | 2237440 | 2237440 |
| Wanxiang constant | 100000 | 2451456 | 1047552 | 1047552 |
| Wanxiang weighted | 100000 | 2451456 | 1693696 | 1693696 |

| Dataset | Plain Yada build (ms) | DAWG Yada build (ms) | Darts-clone build (ms) | DAWG Yada native query (ns) | Darts-clone query (ns) |
|---|---:|---:|---:|---:|---:|
| Synthetic constant | 226.79 | 27.69 | 22.16 | 168.59 | 233.83 |
| Synthetic weighted | 226.64 | 168.69 | 108.89 | 238.07 | 295.45 |
| Wanxiang constant | 249.71 | 89.91 | 43.30 | 64.35 | 45.12 |
| Wanxiang weighted | 251.57 | 137.38 | 60.47 | 69.76 | 55.65 |

All input keys matched their expected values in both native readers and both
cross-reader directions. Index sizes matched in all four datasets; index bytes
are not required to match. A separate synthetic stress case of 1,200,000 keys
(unique weights except one constant-weight entry per 53 keys) also produced
10,240,000 bytes in both implementations, exceeding the 21-bit short-offset
boundary. Every key matched in both cross-reader directions. Single-run build
times were 1483 ms (Yada) and 1068 ms (Darts-clone).

DAWG construction improves the original Yada builder on all four workloads
but does not yet match Darts-clone construction speed. Compression depends on
equivalent terminal values and transitions, not suffix text alone.
The native lookup results depend on key distribution and should not be taken
as evidence of an end-to-end speedup for all Octagram workloads.

## Optimized implementation

Follow-up work replaced per-state allocations with contiguous state and edge
arenas, indexed the interning table by IDs with 32-bit fingerprints (complete
state comparison still resolves collisions), and separated output units from
compact block-allocation masks. The builder uses seeded foldhash 0.2 for
temporary, non-cryptographic state fingerprints. The hash is never serialized.
The public API, reader implementation, validation, and binary format are
unchanged.

Five additional randomized interleaved runs on the same laptop, same logical
CPU and inputs, comparing the earlier DAWG builder (commit `3ab344f`), this
version, and Darts-clone:

| Dataset | Previous DAWG build (ms) | Optimized DAWG build (ms) | Darts-clone build (ms) | New vs previous |
|---|---:|---:|---:|---:|
| Synthetic constant | 26.509 | 14.234 | 21.275 | -46.3% |
| Synthetic weighted | 163.205 | 95.505 | 105.907 | -41.5% |
| Wanxiang constant | 86.757 | 44.824 | 43.268 | -48.3% |
| Wanxiang weighted | 131.171 | 62.464 | 58.524 | -52.4% |

All four index images are byte-identical to the previous DAWG builder, and
cross-reading with Darts-clone still verifies all keys. The 1.2 million key
stress case also remains 10,240,000 bytes and verifies in both directions.
Query code is unchanged (the earlier checked-vs-unchecked comparison remains
relevant); native medians in these runs were 204.1, 271.1, 65.7 and 73.6 ns
respectively (previous builder: 197.1, 267.2, 66.5 and 71.2 ns).
Darts-clone unchecked lookup measured 257.6, 304.9, 45.2 and 48.7 ns. Query
timing varies with system load; no universal query-speed parity is claimed.
The construction gap on the two Wanxiang samples fell to approximately 4%
and 7%; synthetic construction was faster than Darts-clone.
