"""Convert repository dictionary TSV files to the packed benchmark input."""
import argparse
from pathlib import Path
import struct

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("out", type=Path)
parser.add_argument("tsv", nargs="+", type=Path)
args = parser.parse_args()
args.out.mkdir(parents=True, exist_ok=True)
for path in args.tsv:
    pairs = []
    with path.open("rb") as source:
        for row in source:
            key, text = row.rstrip(b"\r\n").split(b"\t", 1)
            value = int(text.split(b"\t", 1)[0])
            if not key or b"\0" in key or not 0 <= value < 2**31:
                raise ValueError(f"invalid key or value in {path}")
            pairs.append((key, value))
    pairs.sort()
    if any(a[0] == b[0] for a, b in zip(pairs, pairs[1:])):
        raise ValueError(f"duplicate key in {path}")
    dest = args.out / f"full-{path.stem}.bin"
    with dest.open("wb") as output:
        output.write(struct.pack("<I", len(pairs)))
        for key, value in pairs:
            output.write(struct.pack("<II", len(key), value) + key)
    print(dest.name, len(pairs), dest.stat().st_size)
