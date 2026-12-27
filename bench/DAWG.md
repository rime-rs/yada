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
