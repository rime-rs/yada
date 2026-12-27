//! Native aligned Darts format view, optimized for context + continuation lookup.
//!
//! This extends Yada's Unit representation; no duplicate node layout and no
//! memory allocation or unsafe access. The mmap owner supplies a borrowed slice.
use crate::unit::Unit;

/// A read-only native-endian array of Darts/Yada units.
#[derive(Clone, Copy, Debug)]
pub struct NativeDoubleArray<'a> {
    units: &'a [u32],
}

impl<'a> NativeDoubleArray<'a> {
    pub const fn new(units: &'a [u32]) -> Self {
        Self { units }
    }

    /// Traverse a byte without fetching the same unit on the next step.
    #[inline(always)]
    fn step(&self, base: &mut usize, byte: u8) -> Option<Unit> {
        let index = *base ^ byte as usize;
        let unit = Unit::from_u32(*self.units.get(index)?);
        if unit.label() != byte as u32 || byte == 0 {
            return None;
        }
        *base = index ^ unit.offset() as usize;
        Some(unit)
    }

    /// Resolve a starting context without inspecting its terminal leaves.
    #[inline(always)]
    fn seek(&self, context: &[u8]) -> Option<usize> {
        let root = Unit::from_u32(*self.units.first()?);
        if root.is_leaf() {
            return None;
        }
        let mut base = root.offset() as usize;
        for &byte in context {
            self.step(&mut base, byte)?;
        }
        Some(base)
    }

    /// Visit only terminals inside the continuation. Length is relative to
    /// continuation, not to context. A corrupt terminal invalidates the result.
    #[inline(always)]
    pub fn visit_prefixes_after(
        &self,
        context: &[u8],
        continuation: &[u8],
        limit: usize,
        mut visit: impl FnMut(usize, u32),
    ) -> Option<usize> {
        let Some(mut base) = self.seek(context) else {
            return Some(0);
        };
        let mut count = 0;
        for (i, &byte) in continuation.iter().enumerate() {
            if count == limit {
                break;
            }
            let Some(unit) = self.step(&mut base, byte) else {
                break;
            };
            if unit.has_leaf() {
                let leaf = Unit::from_u32(*self.units.get(base)?);
                if !leaf.is_leaf() {
                    return None;
                }
                visit(i + 1, leaf.value());
                count += 1;
            }
        }
        Some(count)
    }

    /// Exact context+continuation lookup without assembling a combined key,
    /// or following terminal pointers until the last matching byte.
    #[inline(always)]
    pub fn exact_match_after(&self, context: &[u8], continuation: &[u8]) -> Option<u32> {
        if continuation.is_empty() {
            return None;
        }
        let mut base = self.seek(context)?;
        let (last, prefix) = continuation.split_last()?;
        for &byte in prefix {
            self.step(&mut base, byte)?;
        }
        let unit = self.step(&mut base, *last)?;
        if !unit.has_leaf() {
            return None;
        }
        let leaf = Unit::from_u32(*self.units.get(base)?);
        leaf.is_leaf().then(|| leaf.value())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DoubleArray;
    use crate::builder::DoubleArrayBuilder;

    #[test]
    fn context_is_not_a_result() {
        let keys = [
            (b"a".as_slice(), 1),
            (b"ab".as_slice(), 2),
            (b"abc".as_slice(), 3),
            (b"abd".as_slice(), 4),
            (b"b".as_slice(), 5),
        ];
        let bytes = DoubleArrayBuilder::build(&keys).unwrap();
        let units = bytes
            .chunks_exact(4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect::<Vec<_>>();
        let native = NativeDoubleArray::new(&units);
        let generic = DoubleArray::new(bytes.as_slice()).unwrap();
        for (context, word) in [
            (b"a".as_slice(), b"bcd".as_slice()),
            (b"ab".as_slice(), b"c".as_slice()),
            (b"z".as_slice(), b"bc".as_slice()),
            (b"".as_slice(), b"abc".as_slice()),
        ] {
            let mut got = Vec::new();
            native
                .visit_prefixes_after(context, word, 8, |len, value| got.push((value, len)))
                .unwrap();
            let key = [context, word].concat();
            let expected = generic
                .common_prefix_search(&key)
                .filter(|&(_, len)| len > context.len())
                .map(|(v, len)| (v, len - context.len()))
                .collect::<Vec<_>>();
            assert_eq!(got, expected);
            assert_eq!(
                native.exact_match_after(context, word),
                generic.exact_match_search(&key)
            );
        }
    }
    #[test]
    fn nul_rejection_preserves_prefixes() {
        let keys = [(b"a".as_slice(), 1), (b"ab".as_slice(), 2)];
        let bytes = DoubleArrayBuilder::build(&keys).unwrap();
        let units = bytes
            .chunks_exact(4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect::<Vec<_>>();
        let native = NativeDoubleArray::new(&units);
        let generic = DoubleArray::new(bytes.as_slice()).unwrap();
        for key in [b"a\0b".as_slice(), b"\0a", b"ab\0", b""] {
            assert_eq!(native.exact_match_after(b"", key), None);
            assert_eq!(generic.exact_match_search(key), None);
        }
        assert_eq!(native.exact_match_after(b"a\0", b"b"), None);
        let mut result = Vec::new();
        assert_eq!(
            native.visit_prefixes_after(b"", b"ab\0", 10, |len, value| result.push((len, value))),
            Some(2)
        );
        assert_eq!(result, vec![(1, 1), (2, 2)]);
    }

    #[test]
    fn invalid_nodes_do_not_escape_view() {
        let mut units = [0u32; 256];
        units[0] = 512u32 << 10;
        let view = NativeDoubleArray::new(&units);
        assert_eq!(view.exact_match_after(b"a", b"b"), None);
        assert_eq!(
            view.visit_prefixes_after(b"", b"a", 8, |_, _| panic!()),
            Some(0)
        );
        units[0] = 0;
        units[97] = 97 | 1 << 8;
        let view = NativeDoubleArray::new(&units);
        assert_eq!(view.exact_match_after(b"", b"a"), None);
        assert_eq!(
            view.visit_prefixes_after(b"", b"a", 8, |_, _| panic!()),
            None
        );
    }
}
