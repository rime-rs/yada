use std::io;
use std::io::{BufRead, Error};

/// Output a TSV which contains byte-sorted keys and serial numbered values.
/// The keys are the first column in the given input CSV. The values will be generated.
///
/// # Usage
///
/// ```bash
/// $ cat input.csv | cargo run --bin convert > output.tsv
/// ```
///
/// or
///
/// ```bash
/// $ cargo build --release
/// $ cat input.csv | ../target/release/convert > output.tsv
/// ```
fn main() -> Result<(), Error> {
    let mut lexicon = vec![];

    for line in io::stdin().lock().lines() {
        let line = line?;
        lexicon.push(line.split(',').next().unwrap().to_string());
    }

    // Sort by byte order and deduplicate in place.
    lexicon.sort_unstable();
    lexicon.dedup();

    // Number word IDs and output TSV.
    for (i, key) in lexicon.iter().enumerate() {
        println!("{}\t{}", key, i + 1);
    }

    Ok(())
}
