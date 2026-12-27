use std::{fs, time::Instant};
use yada::{DoubleArray, builder::DoubleArrayBuilder};

fn read_u32(data: &[u8], pos: &mut usize) -> u32 {
    let value = u32::from_le_bytes(data[*pos..*pos + 4].try_into().unwrap());
    *pos += 4;
    value
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let input = fs::read(&args[1]).unwrap();
    let rounds: usize = args.get(2).map(|x| x.parse().unwrap()).unwrap_or(7);
    let mut pos = 0;
    let n = read_u32(&input, &mut pos) as usize;
    let mut data = Vec::with_capacity(input.len());
    let mut records = Vec::with_capacity(n);
    for _ in 0..n {
        let len = read_u32(&input, &mut pos) as usize;
        let value = read_u32(&input, &mut pos);
        let start = data.len();
        data.extend_from_slice(&input[pos..pos + len]);
        data.push(0);
        records.push((start, len, value));
        pos += len;
    }
    let keys: Vec<_> = records
        .iter()
        .map(|&(start, len, value)| (&data[start..start + len], value))
        .collect();
    let mut times = Vec::new();
    let mut size = 0;
    for _ in 0..rounds {
        let start = Instant::now();
        let bytes = DoubleArrayBuilder::build_dawg(&keys).unwrap();
        times.push(start.elapsed().as_secs_f64() * 1000.);
        size = bytes.len();
        let trie = DoubleArray::new(bytes).unwrap();
        for &(key, value) in &keys {
            assert_eq!(trie.exact_match_search(key), Some(value));
        }
    }
    times.sort_by(f64::total_cmp);
    println!("bytes={} build_ms={:.3}", size, times[rounds / 2]);
}
