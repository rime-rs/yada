use std::fs;
use std::time::Instant;
use yada::native::NativeDoubleArray;

fn read_u32(data: &[u8], pos: &mut usize) -> u32 {
    let value = u32::from_le_bytes(data[*pos..*pos + 4].try_into().unwrap());
    *pos += 4;
    value
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let data = fs::read(&args[1]).unwrap();
    let image = fs::read(&args[2]).unwrap();
    let mut pos = 0;
    let n = read_u32(&data, &mut pos) as usize;
    let units: Vec<_> = image
        .chunks_exact(4)
        .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
        .collect();
    // Borrow every key from the exact same contiguous fixture used by C++.
    let mut keys = Vec::with_capacity(n);
    for _ in 0..n {
        let len = read_u32(&data, &mut pos) as usize;
        let value = read_u32(&data, &mut pos);
        keys.push((&data[pos..pos + len], value));
        pos += len;
    }
    let native = NativeDoubleArray::new(&units);
    let generic = yada::DoubleArray::new(image.as_slice()).unwrap();
    for &(key, value) in &keys {
        assert_eq!(native.exact_match_after(b"", key), Some(value));
        assert_eq!(generic.exact_match_search(key), Some(value));
    }
    let mut order: Vec<_> = (0..n).collect();
    let mut seed = 0x123456789abcdefu64;
    for i in (1..n).rev() {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        order.swap(i, seed as usize % (i + 1));
    }
    let mut native_times = Vec::new();
    let mut generic_times = Vec::new();
    for r in 0..9 {
        for mode in [r % 2, 1 - r % 2] {
            let start = Instant::now();
            let mut check = 0u64;
            if mode == 0 {
                for &i in &order {
                    check += native.exact_match_after(b"", keys[i].0).unwrap() as u64;
                }
                native_times.push(start.elapsed().as_secs_f64() * 1e9 / n as f64);
            } else {
                for &i in &order {
                    check += generic.exact_match_search(keys[i].0).unwrap() as u64;
                }
                generic_times.push(start.elapsed().as_secs_f64() * 1e9 / n as f64);
            }
            std::hint::black_box(check);
        }
    }
    native_times.sort_by(f64::total_cmp);
    generic_times.sort_by(f64::total_cmp);
    println!(
        "native_ns={:.3} generic_ns={:.3}",
        native_times[4], generic_times[4]
    );
}
