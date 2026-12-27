//! Minimal acyclic word graph construction for sorted key-value pairs.
//!
//! Equivalent suffix states have identical terminal values and labeled outgoing
//! transitions. They can share the same double-array child base, including
//! the value leaf, while every incoming edge retains its own label.
//! This follows the Darts-clone DAWG compression design, using the existing
//! Yada Unit representation and offset allocator.
use super::{DoubleArrayBuilder, UnitID, BLOCK_SIZE, MAX_NUM_UNITS, NUM_TARGET_BLOCKS};
use crate::errors::{Result, YadaError};
use std::collections::{hash_map::Entry, HashMap};
use std::hash::{Hash, Hasher};

type StateId = u32;
const UNPLACED: u32 = u32::MAX;

#[derive(Debug, Default, PartialEq, Eq)]
struct State {
    terminal: Option<u32>,
    edges: Edges,
}

impl Hash for State {
    fn hash<H: Hasher>(&self, h: &mut H) {
        // One compact integer per edge; terminal values are at most 31 bits,
        // leaving u32::MAX available as a unique absent-value marker.
        h.write_u32(self.terminal.unwrap_or(u32::MAX));
        let edges = self.edges.as_slice();
        h.write_usize(edges.len());
        for &(label, child) in edges {
            h.write_u64(((child as u64) << 8) | label as u64);
        }
    }
}
#[derive(Debug, Default, PartialEq, Eq, Hash)]
enum Edges {
    #[default]
    Empty,
    One((u8, StateId)),
    Many(Vec<(u8, StateId)>),
}
impl Edges {
    fn push(&mut self, edge: (u8, StateId)) {
        match self {
            Self::Empty => *self = Self::One(edge),
            Self::One(first) => *self = Self::Many(vec![*first, edge]),
            Self::Many(edges) => edges.push(edge),
        }
    }
    fn as_slice(&self) -> &[(u8, StateId)] {
        match self {
            Self::Empty => &[],
            Self::One(edge) => std::slice::from_ref(edge),
            Self::Many(edges) => edges,
        }
    }
}

#[derive(Default)]
struct Frame {
    incoming: u8,
    state: State,
}

/// Intern closed states bottom-up. Sorted keys allow only the active prefix
/// path to remain mutable; no full unminimized trie is materialized.
fn intern(states: &mut HashMap<State, StateId>, state: State) -> Result<StateId> {
    let next = states.len();
    match states.entry(state) {
        Entry::Occupied(e) => Ok(*e.get()),
        Entry::Vacant(e) => {
            if next >= MAX_NUM_UNITS as usize {
                return Err(YadaError::TooManyUnits { max: MAX_NUM_UNITS });
            }
            Ok(*e.insert(next as StateId))
        }
    }
}

fn close_to(
    states: &mut HashMap<State, StateId>,
    stack: &mut Vec<Frame>,
    depth: usize,
) -> Result<()> {
    while stack.len() > depth + 1 {
        let frame = stack.pop().expect("active path contains child");
        let child = intern(states, frame.state)?;
        stack
            .last_mut()
            .expect("root remains")
            .state
            .edges
            .push((frame.incoming, child));
    }
    Ok(())
}

fn minimize<T: AsRef<[u8]>>(keys: &[(T, u32)]) -> Result<(Vec<State>, StateId)> {
    let mut states = HashMap::new();
    let mut stack = vec![Frame::default()];
    let mut previous: &[u8] = &[];
    for (key, value) in keys {
        let key = key.as_ref();
        let common = previous.iter().zip(key).take_while(|(a, b)| a == b).count();
        close_to(&mut states, &mut stack, common)?;
        for &label in &key[common..] {
            stack.push(Frame {
                incoming: label,
                state: State::default(),
            });
        }
        stack.last_mut().expect("root or terminal").state.terminal = Some(*value);
        previous = key;
    }
    close_to(&mut states, &mut stack, 0)?;
    let root = intern(&mut states, stack.pop().expect("root").state)?;

    // Move states out of the interning table without duplicating edge vectors.
    let mut graph = Vec::with_capacity(states.len());
    graph.resize_with(states.len(), State::default);
    for (state, id) in states {
        graph[id as usize] = state;
    }
    Ok((graph, root))
}

#[inline]
fn relative_offset_fits(base: u32, unit: UnitID) -> bool {
    let relative = base ^ unit as u32;
    relative < MAX_NUM_UNITS && (relative < (1 << 21) || relative & 0xff == 0)
}

/// DAWG packing searches the original Yada block/free-list representation.
/// A dense bitmap replaces a hash lookup per candidate base and the free-list
/// traversal avoids repeated block scans.
#[derive(Default)]
struct UsedBases(Vec<u64>);
impl UsedBases {
    #[inline]
    fn has(&self, base: u32) -> bool {
        let i = base as usize;
        self.0
            .get(i / 64)
            .map_or(false, |w| w & (1u64 << (i % 64)) != 0)
    }
    fn insert(&mut self, base: u32) {
        let i = base as usize;
        if self.0.len() <= i / 64 {
            self.0.resize(i / 64 + 1, 0);
        }
        self.0[i / 64] |= 1u64 << (i % 64);
    }
}
fn find_dawg_offset(
    builder: &DoubleArrayBuilder,
    used: &UsedBases,
    unit_id: UnitID,
    labels: &[u8],
) -> Option<u32> {
    let (&first, rest) = labels.split_first()?;
    let start = builder
        .blocks
        .len()
        .saturating_sub(NUM_TARGET_BLOCKS as usize);
    for block in &builder.blocks[start..] {
        let mut free = block.head_unused;
        if block.is_used[free as usize] {
            continue;
        }
        loop {
            let offset = free ^ first;
            let base = ((block.id as u32) << 8) | offset as u32;
            if relative_offset_fits(base, unit_id)
                && !used.has(base)
                && rest.iter().all(|&l| !block.is_used[(offset ^ l) as usize])
            {
                return Some(base);
            }
            let next = block.next_unused[free as usize];
            if next == 0 {
                break;
            }
            free = next;
        }
    }
    None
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
        Self::validate_keyset(keyset)?;
        let (graph, root) = minimize(keyset)?;
        let mut builder = Self::new();
        builder.reserve(0);

        // One common placement per canonical state. Large relative offsets
        // must have zero low 8 bits, so only create extra physical placements
        // when the normal shared base cannot be encoded by an incoming unit.
        let mut primary = vec![UNPLACED; graph.len()];
        let mut alternatives: HashMap<(StateId, u8), u32> = HashMap::new();
        let mut pending = vec![(root, 0)];
        let mut labels = Vec::with_capacity(BLOCK_SIZE);
        let mut used = UsedBases::default();
        while let Some((state_id, unit_id)) = pending.pop() {
            let state = &graph[state_id as usize];
            let slot = (state_id, unit_id as u8);
            let base = primary[state_id as usize];
            let reusable = if base != UNPLACED && relative_offset_fits(base, unit_id) {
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
                if state.terminal.is_some() {
                    labels.push(0);
                }
                labels.extend(state.edges.as_slice().iter().map(|&(label, _)| label));
                let base = loop {
                    if let Some(base) = find_dawg_offset(&builder, &used, unit_id, &labels) {
                        break base;
                    }
                    if builder.num_units() >= MAX_NUM_UNITS {
                        return Err(YadaError::TooManyUnits { max: MAX_NUM_UNITS });
                    }
                    builder.extend_block();
                };
                used.insert(base);
                if primary[state_id as usize] == UNPLACED {
                    primary[state_id as usize] = base;
                } else {
                    alternatives.insert(slot, base);
                }
                if let Some(value) = state.terminal {
                    let leaf = base as UnitID;
                    builder.reserve(leaf);
                    builder.get_unit_mut(leaf).set_value(value);
                }
                // Reserve all child slots before laying out descendants.
                for &(label, _) in state.edges.as_slice() {
                    let child = (base ^ label as u32) as UnitID;
                    builder.reserve(child);
                    builder.get_unit_mut(child).set_label(label);
                }
                for &(label, id) in state.edges.as_slice().iter().rev() {
                    pending.push((id, (base ^ label as u32) as UnitID));
                }
                base
            };
            let parent = builder.get_unit_mut(unit_id);
            parent.set_offset(base ^ unit_id as u32);
            parent.set_has_leaf(state.terminal.is_some());
        }
        let mut bytes = Vec::with_capacity(builder.blocks.len() * BLOCK_SIZE * 4);
        for block in &builder.blocks {
            for node in &block.units {
                bytes.extend_from_slice(&node.as_u32().to_le_bytes());
            }
        }
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{native::NativeDoubleArray, DoubleArray};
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
