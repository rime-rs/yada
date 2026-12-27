//! Compare plain and minimized Yada builders on an identical binary keyset.
use std::{
    env, fs,
    io::{self, Read, Write},
    time::Instant,
};
use yada::{builder::DoubleArrayBuilder, DoubleArray};
fn u32read(r: &mut impl Read) -> io::Result<u32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}
fn read_keys(path: &str) -> io::Result<Vec<(Vec<u8>, u32)>> {
    let mut f = io::BufReader::new(fs::File::open(path)?);
    let n = u32read(&mut f)? as usize;
    let mut keys = Vec::with_capacity(n);
    for _ in 0..n {
        let len = u32read(&mut f)? as usize;
        let v = u32read(&mut f)?;
        let mut key = vec![0u8; len];
        f.read_exact(&mut key)?;
        keys.push((key, v));
    }
    Ok(keys)
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<_> = env::args().collect();
    if a.len() < 4 {
        return Err("usage: dawg_compare plain|dawg|read keys.bin index.da".into());
    }
    let keys = read_keys(&a[2])?;
    let start = Instant::now();
    let bytes = match a[1].as_str() {
        "plain" => DoubleArrayBuilder::build(&keys)?,
        "dawg" => DoubleArrayBuilder::build_dawg(&keys)?,
        "read" => fs::read(&a[3])?,
        _ => return Err("unknown mode".into()),
    };
    let build = start.elapsed().as_secs_f64() * 1000.;
    if a[1] != "read" {
        fs::File::create(&a[3])?.write_all(&bytes)?;
    }
    let da = DoubleArray::new(bytes.as_slice())?;
    // Verify the entire input keyset before timing.
    for (k, v) in &keys {
        assert_eq!(da.exact_match_search(k), Some(*v));
    }
    // Deterministic shuffled query order limits sequential-index effects.
    let n = keys.len();
    let mut order: Vec<usize> = (0..n).collect();
    let mut seed = 0x123456789abcdefu64;
    for i in (1..n).rev() {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        order.swap(i, (seed as usize) % (i + 1));
    }
    let mut ns = Vec::new();
    let mut check = 0u64;
    for _ in 0..7 {
        let t = Instant::now();
        for &i in &order {
            check = check.wrapping_add(da.exact_match_search(&keys[i].0).unwrap() as u64);
        }
        ns.push(t.elapsed().as_secs_f64() * 1e9 / n as f64);
    }
    ns.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!(
        "mode={} keys={} bytes={} build_ms={:.3} query_ns={:.3} checksum={}",
        a[1],
        n,
        bytes.len(),
        build,
        ns[3],
        check
    );
    let units = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .copied()
        .map(u32::from_le_bytes)
        .collect::<Vec<_>>();
    let native = yada::native::NativeDoubleArray::new(&units);
    let mut native_ns = Vec::new();
    let mut native_check = 0u64;
    for (k, v) in &keys {
        assert_eq!(native.exact_match_after(b"", k), Some(*v));
    }
    for _ in 0..7 {
        let t = Instant::now();
        for &i in &order {
            native_check = native_check
                .wrapping_add(native.exact_match_after(b"", &keys[i].0).unwrap() as u64);
        }
        native_ns.push(t.elapsed().as_secs_f64() * 1e9 / n as f64);
    }
    native_ns.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert_eq!(check, native_check);
    println!("native_query_ns={:.3}", native_ns[3]);
    Ok(())
}
