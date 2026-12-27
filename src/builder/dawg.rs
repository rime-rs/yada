//! Minimal acyclic word graph construction for sorted key-value pairs.
//!
//! Equivalent suffix states have identical terminal values and labeled outgoing
//! transitions. They can share the same double-array child base, including
//! the value leaf, while every incoming edge retains its own label.
//! This follows the Darts-clone DAWG compression design, using the existing
//! Yada Unit representation and a compact bitmap offset allocator.
use super::{BLOCK_SIZE, DoubleArrayBuilder, MAX_NUM_UNITS, NUM_TARGET_BLOCKS, UnitID};
use crate::errors::{Result, YadaError};
use crate::unit::Unit;
use foldhash::fast::RandomState;
use hashbrown::{HashTable, hash_table::Entry};
use std::collections::HashMap;
use std::hash::{BuildHasher, Hasher};

type StateId = u32;
const UNPLACED: u32 = u32::MAX;

const NO_VALUE: u32 = u32::MAX;

#[derive(Clone, Copy)]
struct State {
    start: u32,
    terminal: u32,
    len: u16,
}

#[derive(Default)]
struct Graph {
    states: Vec<State>,
    edges: Vec<u64>,
}
impl Graph {
    fn edges(&self, state: State) -> &[u64] {
        let start = state.start as usize;
        &self.edges[start..start + state.len as usize]
    }
}

#[inline]
fn encode_edge(label: u8, child: StateId) -> u64 {
    ((child as u64) << 8) | label as u64
}

#[inline]
fn decode_edge(edge: u64) -> (u8, StateId) {
    (edge as u8, (edge >> 8) as StateId)
}

/// Separate the canonical graph from its temporary interning table. Each
/// distinct transition sequence is stored once. SwissTable filters probes
/// by compact fingerprint before fetching an ID and comparing its hash.
/// Hash matches are never trusted alone: equality compares the complete
/// terminal value and outgoing edges.
/// Hash seeds and hashes are temporary and are not part of the index format.
struct Registry {
    graph: Graph,
    slots: HashTable<StateId>,
    hashes: Vec<u64>,
    hash: RandomState,
}

impl Registry {
    fn new() -> Self {
        Self {
            graph: Graph::default(),
            slots: HashTable::with_capacity(192),
            hashes: Vec::new(),
            hash: RandomState::default(),
        }
    }

    /// Estimate a useful capacity only after observing substantial input.
    /// Small, highly shared graphs never pay for a large reservation.
    fn reserve_estimate(&mut self, processed: usize, total: usize) {
        let current = self.graph.states.len();
        if current < 4096 || processed >= total {
            return;
        }
        let estimate = ((current as u64).saturating_mul(total as u64) / processed as u64)
            .min(1 << 20) as usize;
        self.slots.reserve(estimate.saturating_sub(current), |&id| {
            self.hashes[id as usize]
        });
        self.graph.states.reserve(estimate.saturating_sub(current));
        self.hashes.reserve(estimate.saturating_sub(current));
        let edges = self.graph.edges.len();
        let edge_estimate =
            ((edges as u64).saturating_mul(total as u64) / processed as u64).min(1 << 20) as usize;
        self.graph
            .edges
            .reserve(edge_estimate.saturating_sub(edges));
    }

    fn intern(&mut self, terminal: u32, edges: &[u64]) -> Result<StateId> {
        // Most states are either terminal-only or one nonterminal edge.
        // Encode those keys in a single hash word, with distinct domains.
        let hash = match edges {
            [] => self.hash.hash_one(terminal as u64),
            [edge] if terminal == NO_VALUE => self.hash.hash_one(edge | (1u64 << 63)),
            _ => {
                let mut h = self.hash.build_hasher();
                h.write_u32(terminal);
                for &edge in edges {
                    h.write_u64(edge);
                }
                h.finish()
            }
        };
        self.intern_hashed(terminal, edges, hash)
    }

    #[inline]
    fn intern_hashed(&mut self, terminal: u32, edges: &[u64], hash: u64) -> Result<StateId> {
        let graph = &self.graph;
        let hashes = &self.hashes;
        match self.slots.entry(
            hash,
            |&id| {
                let id = id as usize;
                if hashes[id] != hash {
                    return false;
                }
                let state = graph.states[id];
                state.terminal == terminal && graph.edges(state) == edges
            },
            |&id| hashes[id as usize],
        ) {
            Entry::Occupied(e) => Ok(*e.get()),
            Entry::Vacant(e) => {
                let id = self.graph.states.len();
                let start = self.graph.edges.len();
                if id >= MAX_NUM_UNITS as usize || start + edges.len() > MAX_NUM_UNITS as usize {
                    return Err(YadaError::TooManyUnits { max: MAX_NUM_UNITS });
                }
                self.hashes.push(hash);
                self.graph.states.push(State {
                    start: start as u32,
                    terminal,
                    len: edges.len() as u16,
                });
                self.graph.edges.extend_from_slice(edges);
                e.insert(id as StateId);
                Ok(id as StateId)
            }
        }
    }
}

struct Frame {
    incoming: u8,
    terminal: u32,
    start: usize,
}

/// Sorted input permits one active edge stack: close a frame, intern its
/// transitions, truncate them, then append the resulting edge to its parent.
fn close_to(
    registry: &mut Registry,
    stack: &mut Vec<Frame>,
    active_edges: &mut Vec<u64>,
    depth: usize,
) -> Result<()> {
    while stack.len() > depth + 1 {
        let frame = stack.pop().expect("active path contains child");
        let child = registry.intern(frame.terminal, &active_edges[frame.start..])?;
        active_edges.truncate(frame.start);
        active_edges.push(encode_edge(frame.incoming, child));
    }
    Ok(())
}

fn minimize<T: AsRef<[u8]>>(keys: &[(T, u32)]) -> Result<(Graph, StateId)> {
    let mut registry = Registry::new();
    let mut stack = vec![Frame {
        incoming: 0,
        terminal: NO_VALUE,
        start: 0,
    }];
    let mut active_edges = Vec::new();
    for (i, (key, value)) in keys.iter().enumerate() {
        let key = key.as_ref();
        let next_common = if let Some((next, _)) = keys.get(i + 1) {
            let next = next.as_ref();
            let common = key.iter().zip(next).take_while(|(a, b)| a == b).count();
            if common == next.len() {
                return Err(if common == key.len() {
                    YadaError::DuplicateKey
                } else {
                    YadaError::UnsortedKeyset
                });
            }
            if common < key.len() && key[common] > next[common] {
                return Err(YadaError::UnsortedKeyset);
            }
            common
        } else {
            0
        };
        // Keep only prefixes which are shared with the previous or next key
        // on the active stack. Finalize a non-branching suffix directly,
        // working backwards, instead of pushing then popping each byte.
        let open = stack.len() - 1;
        let split = open.max(next_common);
        for &label in &key[open..split] {
            stack.push(Frame {
                incoming: label,
                terminal: NO_VALUE,
                start: active_edges.len(),
            });
        }
        if split == key.len() {
            stack.last_mut().expect("root or terminal").terminal = *value;
        } else {
            let mut child = registry.intern(*value, &[])?;
            for &label in key[split + 1..].iter().rev() {
                child = registry.intern(NO_VALUE, &[encode_edge(label, child)])?;
            }
            active_edges.push(encode_edge(key[split], child));
        }
        close_to(&mut registry, &mut stack, &mut active_edges, next_common)?;
        if i == 4095 {
            registry.reserve_estimate(i + 1, keys.len());
        }
    }
    let root = registry.intern(NO_VALUE, &active_edges)?;
    Ok((registry.graph, root))
}

#[inline]
fn relative_offset_fits(base: u32, unit: UnitID) -> bool {
    let relative = base ^ unit as u32;
    relative < MAX_NUM_UNITS && (relative < (1 << 21) || relative & 0xff == 0)
}

/// Compact block metadata, separate from the output units. In particular
/// a terminal-only state can find a free base with four bitmap operations.
struct BlockMask {
    free: [u64; 4],
    used: [u64; 4],
    count: u16,
}

impl Default for BlockMask {
    fn default() -> Self {
        Self {
            free: [u64::MAX; 4],
            used: [0; 4],
            count: 256,
        }
    }
}

impl BlockMask {
    #[inline]
    fn free(&self, index: usize) -> bool {
        self.free[index >> 6] & (1 << (index & 63)) != 0
    }

    #[inline]
    fn used(&self, index: usize) -> bool {
        self.used[index >> 6] & (1 << (index & 63)) != 0
    }

    #[inline]
    fn reserve(&mut self, index: usize) {
        debug_assert!(self.free(index));
        self.free[index >> 6] &= !(1 << (index & 63));
        self.count -= 1;
    }

    #[inline]
    fn mark(&mut self, index: usize) {
        debug_assert!(!self.used(index));
        self.used[index >> 6] |= 1 << (index & 63);
    }
}

struct Packer {
    units: Vec<Unit>,
    blocks: Vec<BlockMask>,
}

impl Packer {
    fn new() -> Self {
        let mut this = Self {
            units: vec![Unit::new(); BLOCK_SIZE],
            blocks: vec![BlockMask::default()],
        };
        this.reserve(0);
        this
    }

    #[inline]
    fn reserve(&mut self, index: usize) {
        self.blocks[index >> 8].reserve(index & 255);
    }

    fn allocate(&mut self, unit: UnitID, labels: &[u8]) -> Result<u32> {
        let first = labels[0] as usize;
        let rest = &labels[1..];
        let start = self.blocks.len().saturating_sub(NUM_TARGET_BLOCKS as usize);
        for id in start..self.blocks.len() {
            let block = &mut self.blocks[id];
            if (block.count as usize) < labels.len() {
                continue;
            }
            let high = (id as u32) << 8;
            if (high ^ (unit as u32 & !255)) >= 1 << 21 {
                let offset = unit & 255;
                if !block.used(offset)
                    && labels
                        .iter()
                        .all(|&label| block.free(offset ^ label as usize))
                {
                    block.mark(offset);
                    return Ok(high | offset as u32);
                }
                continue;
            }
            if first == 0 && rest.is_empty() {
                for chunk in 0..4 {
                    let candidates = block.free[chunk] & !block.used[chunk];
                    if candidates != 0 {
                        let offset = chunk * 64 + candidates.trailing_zeros() as usize;
                        block.mark(offset);
                        return Ok(high | offset as u32);
                    }
                }
                continue;
            }
            for chunk in 0..4 {
                let mut candidates = block.free[chunk];
                while candidates != 0 {
                    let offset = (chunk * 64 + candidates.trailing_zeros() as usize) ^ first;
                    candidates &= candidates - 1;
                    if !block.used(offset)
                        && rest
                            .iter()
                            .all(|&label| block.free(offset ^ label as usize))
                    {
                        block.mark(offset);
                        return Ok(high | offset as u32);
                    }
                }
            }
        }
        if self.units.len() >= MAX_NUM_UNITS as usize {
            return Err(YadaError::TooManyUnits { max: MAX_NUM_UNITS });
        }
        let high = self.units.len() as u32;
        // In a new block all positions are free; match the lowest free slot
        // unless the relative offset requires the parent's low byte.
        let offset = if (high ^ (unit as u32 & !255)) >= 1 << 21 {
            unit & 255
        } else {
            first
        };
        let mut block = BlockMask::default();
        block.mark(offset);
        self.blocks.push(block);
        self.units
            .resize(self.units.len() + BLOCK_SIZE, Unit::new());
        Ok(high | offset as u32)
    }
}

impl DoubleArrayBuilder {
    /// Build a compact double-array trie by merging equivalent suffix states.
    ///
    /// Keys must satisfy the same constraints as [Self::build]. Equal terminal
    /// values improve sharing, especially dictionaries with constant weights.
    /// The output is the same Darts-compatible format; it need not be byte-for-byte
    /// identical to the uncompressed builder or Darts-clone.
    ///
    /// # Errors
    ///
    /// Returns the same key validation and index capacity errors as [Self::build].
    pub fn build_dawg<T: AsRef<[u8]>>(keyset: &[(T, u32)]) -> Result<Vec<u8>> {
        Self::validate_entries(keyset)?;
        let (graph, root) = minimize(keyset)?;
        let mut builder = Packer::new();

        // One common placement per canonical state. Large relative offsets
        // must have zero low 8 bits, so only create extra physical placements
        // when the normal shared base cannot be encoded by an incoming unit.
        let mut primary = vec![UNPLACED; graph.states.len()];
        let mut alternatives: HashMap<(StateId, u8), u32> = HashMap::new();
        let mut pending = vec![(root, 0)];
        let mut labels = Vec::with_capacity(BLOCK_SIZE);
        while let Some((state_id, unit_id)) = pending.pop() {
            let state = graph.states[state_id as usize];
            let edges = graph.edges(state);
            let slot = (state_id, unit_id as u8);
            let base = primary[state_id as usize];
            let reusable = if base == UNPLACED {
                None
            } else if relative_offset_fits(base, unit_id) {
                Some(base)
            } else {
                alternatives
                    .get(&slot)
                    .copied()
                    .filter(|&base| relative_offset_fits(base, unit_id))
            };
            let base = if let Some(base) = reusable {
                base
            } else {
                labels.clear();
                if state.terminal != NO_VALUE {
                    labels.push(0);
                }
                labels.extend(edges.iter().map(|&edge| edge as u8));
                let base = builder.allocate(unit_id, &labels)?;
                if primary[state_id as usize] == UNPLACED {
                    primary[state_id as usize] = base;
                } else {
                    alternatives.insert(slot, base);
                }
                if state.terminal != NO_VALUE {
                    let leaf = base as UnitID;
                    builder.reserve(leaf);
                    builder.units[leaf].set_value(state.terminal);
                }
                // Reserve all child slots before laying out descendants.
                for &edge in edges {
                    let label = edge as u8;
                    let child = (base ^ label as u32) as UnitID;
                    builder.reserve(child);
                    builder.units[child].set_label(label);
                }
                for &edge in edges.iter().rev() {
                    let (label, id) = decode_edge(edge);
                    pending.push((id, (base ^ label as u32) as UnitID));
                }
                base
            };
            let parent = &mut builder.units[unit_id];
            parent.set_offset(base ^ unit_id as u32);
            parent.set_has_leaf(state.terminal != NO_VALUE);
        }
        let mut bytes = Vec::with_capacity(builder.units.len() * 4);
        for node in builder.units {
            bytes.extend_from_slice(&node.as_u32().to_le_bytes());
        }
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DoubleArray, native::NativeDoubleArray};
    #[test]
    fn hash_collision_does_not_merge_distinct_states() {
        let mut registry = Registry::new();
        let first = registry.intern_hashed(1, &[encode_edge(1, 0)], 42).unwrap();
        let same = registry.intern_hashed(1, &[encode_edge(1, 0)], 42).unwrap();
        let value = registry.intern_hashed(2, &[encode_edge(1, 0)], 42).unwrap();
        let edge = registry.intern_hashed(1, &[encode_edge(2, 0)], 42).unwrap();
        assert_eq!(first, same);
        assert_ne!(first, value);
        assert_ne!(first, edge);
        assert_ne!(value, edge);
    }

    #[test]
    fn binary_keys_and_prefixes_match_plain_builder() {
        let mut keys = Vec::new();
        for a in 1..=255u8 {
            keys.push((vec![a], a as u32));
            for b in [1, 2, 127, 128, 255] {
                keys.push((vec![a, b], b as u32));
                keys.push((vec![a, b, 255], 42));
            }
        }
        keys.sort_unstable();
        let plain = DoubleArray::new(DoubleArrayBuilder::build(&keys).unwrap()).unwrap();
        let dag = DoubleArray::new(DoubleArrayBuilder::build_dawg(&keys).unwrap()).unwrap();
        for a in 1..=255u8 {
            for b in 1..=255u8 {
                let probe = [a, b, 255, 3];
                for len in 1..=probe.len() {
                    let key = &probe[..len];
                    assert_eq!(dag.exact_match_search(key), plain.exact_match_search(key));
                    assert_eq!(
                        dag.common_prefix_search(key).collect::<Vec<_>>(),
                        plain.common_prefix_search(key).collect::<Vec<_>>(),
                    );
                }
            }
        }
    }

    #[test]
    fn equivalent_states_share_bases_but_different_values_do_not() {
        let keys = [
            ("ab", 1),
            ("abc", 2),
            ("abd", 3),
            ("xb", 1),
            ("xbc", 2),
            ("xbd", 4),
            ("yb", 1),
            ("ybc", 2),
            ("ybd", 3),
        ];
        let data = DoubleArrayBuilder::build_dawg(&keys).unwrap();
        let trie = DoubleArray::new(data.as_slice()).unwrap();
        for (key, value) in keys {
            assert_eq!(trie.exact_match_search(key), Some(value));
        }
        for miss in ["a", "x", "yc", "abb", "abcx", "ybda", "zbd"] {
            assert_eq!(trie.exact_match_search(miss), None);
        }
        assert_eq!(
            trie.common_prefix_search("ybcx").collect::<Vec<_>>(),
            vec![(1, 2), (2, 3)]
        );
        let units = data
            .chunks_exact(4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect::<Vec<_>>();
        let native = NativeDoubleArray::new(&units);
        assert_eq!(native.exact_match_after(b"yb", b"d"), Some(3));
        assert_eq!(native.exact_match_after(b"xb", b"d"), Some(4));
        // Identical outgoing labels and values actually share the same child base.
        use crate::unit::Unit;
        let root = Unit::from_u32(units[0]).offset() as usize;
        let a = root ^ b'a' as usize;
        let y = root ^ b'y' as usize;
        let x = root ^ b'x' as usize;
        let base = |i: usize| i ^ Unit::from_u32(units[i]).offset() as usize;
        assert_eq!(base(a), base(y));
        assert_ne!(base(a), base(x));
    }
    #[test]
    fn meaningful_suffix_compression_and_determinism() {
        let mut keys = Vec::new();
        for p in 0..128 {
            for s in 0..64 {
                keys.push((format!("{p:03x}/term/{s:03x}"), 0));
            }
        }
        keys.sort_unstable();
        let plain = DoubleArrayBuilder::build(&keys).unwrap();
        let dag = DoubleArrayBuilder::build_dawg(&keys).unwrap();
        assert!(
            dag.len() * 3 < plain.len(),
            "{} vs {}",
            dag.len(),
            plain.len()
        );
        assert_eq!(dag, DoubleArrayBuilder::build_dawg(&keys).unwrap());
        let da = DoubleArray::new(dag).unwrap();
        for (k, v) in &keys {
            assert_eq!(da.exact_match_search(k), Some(*v));
        }
    }
    #[test]
    fn adaptive_reservation_preserves_weighted_states_and_determinism() {
        let keys: Vec<_> = (0..8192u32)
            .map(|i| (format!("{:04x}/suffix/{:03x}", i / 32, i % 32), i))
            .collect();
        let data = DoubleArrayBuilder::build_dawg(&keys).unwrap();
        assert_eq!(data, DoubleArrayBuilder::build_dawg(&keys).unwrap());
        let trie = DoubleArray::new(data).unwrap();
        for (key, value) in &keys {
            assert_eq!(trie.exact_match_search(key), Some(*value));
        }
    }

    #[test]
    fn offset_constraints_and_long_key() {
        assert!(relative_offset_fits(0x2_00_00, 0x123));
        assert!(relative_offset_fits(1 << 22, 0));
        assert!(!relative_offset_fits(1 << 22, 1));
        let key = "x".repeat(10000);
        let keys = [(key.as_bytes(), 42)];
        let data = DoubleArrayBuilder::build_dawg(&keys).unwrap();
        assert_eq!(
            DoubleArray::new(data).unwrap().exact_match_search(key),
            Some(42)
        );
    }
    #[test]
    fn same_validation_as_plain_builder() {
        for keys in [
            vec![("a", 1), ("a", 2)],
            vec![("b", 1), ("a", 2)],
            vec![("", 1)],
            vec![("a\0b", 1)],
            vec![("a", u32::MAX)],
        ] {
            assert_eq!(
                DoubleArrayBuilder::build_dawg(&keys).unwrap_err(),
                DoubleArrayBuilder::build(&keys).unwrap_err()
            );
        }
    }
}
