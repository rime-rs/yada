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

## Matched-layout exact-query comparison

The previous Rust fixture allocated every key separately, whereas the C++
fixture used std::string (which can store short strings inline). To isolate
lookup cost, both implementations now read the identical binary fixture into
one contiguous byte buffer and use length-bearing borrowed key records. Use
the same Darts-built index in both programs. The additional C++ reference
checks root/child/leaf bounds, labels, NUL bytes and terminal types; the Rust
native reader retains all those checks. Nine alternating query passes per
process; five randomized, interleaved processes per case.

```sh
cargo build --release -p yada-bench --example packed_query
clang++ -std=c++17 -O3 -I path/to/darts/include bench/tools/packed_query.cc -o target/dawg-bench/packed_query_cpp
target/release/examples/packed_query target/dawg-bench/wanxiang-weighted.bin darts.da
target/dawg-bench/packed_query_cpp target/dawg-bench/wanxiang-weighted.bin darts.da
```

| Dataset | Native Rust (ns) | C++ checked (ns) | Darts-clone unchecked (ns) |
|---|---:|---:|---:|
| Synthetic constant | 197.664 | 202.833 | 192.511 |
| Synthetic weighted | 290.594 | 280.746 | 272.023 |
| Wanxiang constant | 70.266 | 70.723 | 62.921 |
| Wanxiang weighted | 76.779 | 76.817 | 65.560 |

The original native Rust traversal matches equivalently checked C++ on the
two real datasets. C++ unchecked still has a measurable advantage. This
comparison controls key layout, but instruction scheduling, compiler codegen,
and the precise check implementation still vary; it does not isolate the
cost of each individual check. Hoisting the NUL scan outside the native loop
did not improve both real datasets, so that change was discarded.

The generic byte-slice reader now uses the standard library's fixed-width
chunk iterator for checked access, eliminating explicitly repeated integer
overflow/range arithmetic without introducing unchecked loads. In three
additional interleaved runs, its medians were 213.7, 296.6, 81.4 and 86.8 ns,
versus 222.9, 305.3, 79.9 and 90.4 ns before the change. The small difference
on the constant Wanxiang set is within observed run-to-run variation; the
native lookup code was not changed.

## Direct suffix finalization

With sorted keys, the current/next key common-prefix calculation also verifies
ordering; only shared prefixes remain on the active stack. Terminal and
non-branching suffix states are closed bottom-up directly rather than pushed
and immediately popped. The existing per-entry validation remains in place.
Five more interleaved construction runs (same environment and key fixtures):

| Dataset | Previous optimized build (ms) | Direct suffix build (ms) | Darts-clone build (ms) |
|---|---:|---:|---:|
| Synthetic constant | 14.136 | 11.277 | 21.191 |
| Synthetic weighted | 95.508 | 93.690 | 107.160 |
| Wanxiang constant | 45.272 | 43.382 | 43.327 |
| Wanxiang weighted | 64.374 | 63.575 | 58.605 |

Outputs are byte-identical to the previous builder on all four workloads
and on the 1.2 million key stress fixture. Both readers verify all keys in
both directions. Weighted Wanxiang construction remains about 8.5% slower
than Darts-clone in this run; constant Wanxiang has reached parity.

## Weighted construction hotspot

The previous C++ builder used small-string optimization while Rust allocated
individual key vectors. The new packed-build harness uses a contiguous
NUL-terminated key buffer in both programs, constructed outside the timed
region. Darts-clone still receives its native pointer, length, and value
arrays; Yada receives borrowed slice/value pairs. Every build is verified
against all input keys. Commands:

```sh
cargo build --release -p yada-bench --example packed_build
clang++ -std=c++17 -O3 -I path/to/darts/include bench/tools/packed_build.cc -o target/dawg-bench/packed_build_cpp
target/release/examples/packed_build target/dawg-bench/wanxiang-weighted.bin 5
target/dawg-bench/packed_build_cpp target/dawg-bench/wanxiang-weighted.bin 5
```

Stage instrumentation on temporary copies of the builders identified
state interning as the primary remaining optimization opportunity. On weighted
Wanxiang (323,421 canonical states), changing intermediate reservation and
hash-table probes reduced observed minimization times from roughly 35--45 ms
in the prior/adaptive implementations to about 24 ms. Packing remained around
22--24 ms and serialization below 1 ms. Some profiled runs had substantial
scheduling noise; the uninstrumented randomized comparison below is the
authoritative end-to-end measurement.

The optimized registry uses the safe HashTable API from hashbrown 0.17.2
(SwissTable control-byte filtering), compact state IDs, separately stored
full hashes, and exact state comparison. Terminal-only and nonterminal
unary keys have single-word hash encodings. After observing 4,096 keys,
the actual state/edge growth rate informs a bounded capacity estimate
(capped at 1,048,576 entries); small graphs below the threshold do not
pay for speculative allocation. Hash seeds do not affect index contents.

Five randomized interleaved processes per case/implementation, each containing
five independently verified builds. Median-of-medians in milliseconds:

| Dataset | Prior Yada (50df084) | Optimized Yada | Darts-clone | Optimized bytes |
|---|---:|---:|---:|---:|
| Synthetic constant | 9.957 | 10.876 | 18.948 | 1024 |
| Synthetic weighted | 90.651 | 82.231 | 103.248 | 2237440 |
| Wanxiang constant | 42.368 | 39.938 | 42.235 | 1047552 |
| Wanxiang weighted | 61.202 | 49.668 | 58.239 | 1693696 |

The optimized weighted Wanxiang builder is 18.8% faster than the previous
Yada baseline and 14.7% faster than Darts-clone. All four workloads are
faster than Darts-clone; the pathological constant synthetic case becomes
0.9 ms slower than the previous Yada implementation. A special tiny-table
fast path and output-buffer reservation were tested but not retained because
they did not consistently improve the realistic workloads. All four images
and the 1.2-million-key stress image are byte-identical to the prior builder;
full cross-reader verification passed.

## 0.8.0 release acceptance

Clean stable debug/release and Rust 1.85 test runs (27 tests each), Clippy
for all targets, rustfmt, rustdoc and Cargo package verification passed.
All 39 Criterion benchmark entries in the original suite completed their
test-mode run. For the release gate, the three complete repository
dictionaries were added to the synthetic, Wanxiang, and stress datasets:

```sh
python bench/tools/release_fixtures.py target/dawg-bench bench/data/ipadic-2.7.0.tsv bench/data/unidic-2.1.2.tsv bench/data/kodic-2.1.1.tsv
cargo build --release -p yada-bench --examples
# Generate both indices with dawg_compare and darts_compare, then:
target/release/examples/release_verify target/dawg-bench/full-ipadic-2.7.0.bin yada.da darts.da
```

Each of the 3,594,888 keys was verified against both indices, including exact
lookup, all expected common prefixes and a nonempty context where possible.
All eight outputs have the same size as their Darts-clone counterparts.
The five prior fixture images (four original workloads plus the large
stress case) are byte-identical to earlier Yada outputs. Same pinned logical
CPU, packed input layout, identical index for queries, randomized interleaved
three process rounds; each process measures three builds and nine alternating
query passes. Median-of-medians:

| Dataset | Keys | Index bytes | Yada build (ms) | Darts build (ms) | Native Rust (ns) | C++ checked (ns) | Darts unchecked (ns) |
|---|---:|---:|---:|---:|---:|---:|---:|
| Synthetic constant | 262144 | 1024 | 10.872 | 18.842 | 206.132 | 200.802 | 188.283 |
| Synthetic weighted | 262144 | 2237440 | 82.195 | 102.431 | 285.942 | 287.366 | 275.206 |
| Wanxiang constant | 100000 | 1047552 | 39.920 | 42.291 | 70.399 | 70.513 | 61.899 |
| Wanxiang weighted | 100000 | 1693696 | 49.761 | 57.620 | 78.692 | 79.631 | 70.159 |
| IPADIC full | 325871 | 5425152 | 152.520 | 210.508 | 289.849 | 321.899 | 302.577 |
| UniDic full | 570145 | 8425472 | 216.101 | 350.152 | 403.516 | 425.330 | 395.134 |
| KoDic full | 774584 | 14389248 | 461.370 | 710.447 | 434.719 | 458.951 | 425.599 |
| Large weighted stress | 1200000 | 10240000 | 912.870 | 1077.720 | 464.813 | 466.031 | 455.726 |

The release builder outperformed Darts-clone on every tested input, with
13.6% lower construction time on weighted Wanxiang and 27.5--38.3% lower
construction time on the three complete repository dictionaries. Native
checked lookup is comparable to checked C++ on the smaller cases and
stress set, and faster on all three complete dictionaries. These are
single-machine microbenchmarks, not a universal or end-to-end guarantee.
