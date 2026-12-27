# Yada Evo: Yet Another Double-Array

[![crate-name at crates.io](https://img.shields.io/crates/v/yada-evo.svg)](https://crates.io/crates/yada-evo)
[![crate-name at docs.rs](https://docs.rs/yada-evo/badge.svg)](https://docs.rs/yada-evo)

Yada Evo is an independently maintained fork of [Yada](https://github.com/takuyaa/yada),
a compact double-array trie library. It extends the original implementation
with context-aware native lookup for input method language models and an optional
DAWG suffix-sharing builder.

The context/continuation traversal, single-pass node access, and lazy bounds
checking optimizations are adapted from
[amzxyz/librime-evo-octagram](https://github.com/amzxyz/librime-evo-octagram).
Credit goes to the original Yada authors and the EVO Octagram contributors.

The crate is maintained independently by rime-rs and is not affiliated with
the upstream Yada or official Rime projects.

## Features

- Build static double-array tries
  - Yada adopts the compact binary representation of double-array nodes like
    [Darts-clone](https://github.com/s-yata/darts-clone).
  - Optional DAWG compression shares equivalent suffix states with identical
    terminal values and outgoing transitions, without changing the index format.
- Common prefix search
  - The method returns an `Iterator` that is an effective way to find multiple
    values without heap allocation.
- Exact match search
  - The method finds a value associated with an exact match key as an `Option`.
- Context-aware lookup on borrowed native-endian Darts-compatible units
  - `NativeDoubleArray` visits matching continuations after a context without
    concatenating keys or visiting context terminal values.
  - Check only accessed nodes instead of scanning the entire mapped model.
  - Exact continuation lookup shares the same zero-copy view.

## Requirements

- Rust version >= 1.85.0

## Usage

The package is published as `yada-evo`. The library crate name remains `yada`
so existing Rust imports need not change. Use the following dependency alias:

```toml
[dependencies]
yada = { package = "yada-evo", version = "0.8.0" }
```

See also [example code](examples/build_and_search.rs) for more details.

### Build a double-array trie

```rust
use yada::builder::DoubleArrayBuilder;

// make a keyset which have key-value pairs
let keyset = &[
    ("a".as_bytes(), 0),
    ("ab".as_bytes(), 1),
    ("abc".as_bytes(), 2),
    ("b".as_bytes(), 3),
    ("bc".as_bytes(), 4),
    ("c".as_bytes(), 5),
];

// build a double-array trie binary
let da_bytes = DoubleArrayBuilder::build(keyset)?;
```

For suffix-sharing compression, use the optional DAWG builder instead:

```rust
let da_bytes = DoubleArrayBuilder::build_dawg(keyset)?;
```

Both builders accept the same sorted key-value pairs and produce the same
Darts-compatible binary format. The DAWG builder merges only suffix states
with equivalent terminal values and labeled transitions; it is most effective
when widely repeated suffixes have matching weights. Existing readers do not
need any changes. The original builder remains available.

### Search entries by keys

```rust
use yada::DoubleArray;

// create a double-array trie instance
let da = DoubleArray::new(da_bytes)?;

// exact match search
for (key, value) in keyset {
    assert_eq!(da.exact_match_search(key), Some(*value as u32));
}
assert_eq!(da.exact_match_search("abc".as_bytes()), Some(2));
assert_eq!(da.exact_match_search("abcd".as_bytes()), None);

// common prefix search
assert_eq!(
    da.common_prefix_search("abcd".as_bytes())
        .collect::<Vec<_>>(),
    vec![(0, 1), (1, 2), (2, 3)] // match "a", "ab", "abc", value and key length
);
assert_eq!(
    da.common_prefix_search("d".as_bytes()).collect::<Vec<_>>(),
    vec![] // don't match
);
```

### Native context-aware lookup

Use `yada::native::NativeDoubleArray` when a native-endian, aligned
`&[u32]` view of a Darts-compatible index already exists. For example,
application code can borrow the array portion of an appropriately mapped model
file. The view does not copy or pre-scan the index.

```rust
use yada::native::NativeDoubleArray;

fn lookup(units: &[u32]) {
    let trie = NativeDoubleArray::new(units);
    let _ = trie.visit_prefixes_after(b"a", b"bc", 8, |len, value| {
        // len is relative to the continuation, not the context.
        println!("{len}: {value}");
    });
    let _ = trie.exact_match_after(b"a", b"bc");
}
```

The native lookup API checks accessed node bounds and leaf types. It does not
implement the EVO Octagram model container, section selection or scoring policy.
The optional DAWG construction path follows the suffix-sharing design of
Darts-clone. EVO-specific model serialization and scoring remain outside Yada.

## Limitations

- The value must be represented as a 31 bit unsigned integer, typed `u32`.
  - Yada uses the most significant bit (MSB) as a flag to distinguish between a value node and others.
- Keys must not contain `NULL` (`0x00`) bytes.
  - Yada treats `NULL` as a terminator while building the double-array trie.
- The offset of an double-array node is 29 bits wide, so it can represent up to
  ~536M nodes.
  - It means this limitation results in the size upper bound ~2GB of double-arrays.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

## Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall be
dual licensed as above, without any additional terms or conditions.

## References

- [Aoe, J. An Efficient Digital Search Algorithm by Using a Double-Array Structure.
  IEEE Transactions on Software Engineering. Vol. 15, 9 (Sep 1989). pp. 1066-1077.](https://ieeexplore.ieee.org/document/31365)
- [Darts: Double ARray Trie System](http://chasen.org/~taku/software/darts/)
- [Darts-clone: A clone of Darts (Double-ARray Trie System)](https://github.com/s-yata/darts-clone)
