use std::{fs, time::Instant};
use yada::{DoubleArray, native::NativeDoubleArray};

fn read_u32(data: &[u8], pos: &mut usize) -> u32 {
    let value = u32::from_le_bytes(data[*pos..*pos + 4].try_into().unwrap());
    *pos += 4;
    value
}

fn verify(keys: &[(&[u8], u32)], image: &[u8]) -> usize {
    let generic = DoubleArray::new(image).unwrap();
    let units: Vec<_> = image
        .chunks_exact(4)
        .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
        .collect();
    let native = NativeDoubleArray::new(&units);
    let mut ancestors: Vec<(&[u8], u32)> = Vec::new();
    let mut count = 0;
    for &(key, value) in keys {
        while ancestors
            .last()
            .is_some_and(|&(prefix, _)| !key.starts_with(prefix))
        {
            ancestors.pop();
        }
        ancestors.push((key, value));
        let expected = ancestors
            .iter()
            .map(|&(prefix, value)| (value, prefix.len()));
        assert!(generic.common_prefix_search(key).eq(expected));
        assert_eq!(generic.exact_match_search(key), Some(value));
        // Context boundary may lie inside a UTF-8 character: the trie is byte-based.
        let split = key.len() / 2;
        let (context, continuation) = key.split_at(split);
        assert_eq!(native.exact_match_after(context, continuation), Some(value));
        let mut expected = ancestors
            .iter()
            .filter(|&&(prefix, _)| prefix.len() > split)
            .map(|&(prefix, value)| (prefix.len() - split, value));
        let mut seen = 0;
        let result = native.visit_prefixes_after(context, continuation, usize::MAX, |len, val| {
            assert_eq!(expected.next(), Some((len, val)));
            seen += 1;
        });
        assert_eq!(result, Some(seen));
        assert_eq!(expected.next(), None);
        count += seen;
    }
    count
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let data = fs::read(&args[1]).unwrap();
    let mut pos = 0;
    let n = read_u32(&data, &mut pos) as usize;
    let mut keys = Vec::with_capacity(n);
    for _ in 0..n {
        let len = read_u32(&data, &mut pos) as usize;
        let value = read_u32(&data, &mut pos);
        keys.push((&data[pos..pos + len], value));
        pos += len;
    }
    assert_eq!(pos, data.len());
    assert!(keys.windows(2).all(|pair| pair[0].0 < pair[1].0));
    for name in &args[2..] {
        let image = fs::read(name).unwrap();
        let start = Instant::now();
        let prefixes = verify(&keys, &image);
        println!(
            "image={} keys={} prefixes={} verify_ms={:.1}",
            name,
            n,
            prefixes,
            start.elapsed().as_secs_f64() * 1000.
        );
    }
}
