"""Convert FEN | white_cp | result(0/1/2) lines to packed 32-byte records."""
import argparse
import struct
from common import parse_fen

if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("input")
    p.add_argument("output")
    args = p.parse_args()
    count = 0
    with open(args.input, encoding="utf-8") as source, open(args.output, "wb") as output:
        for line_number, line in enumerate(source, 1):
            if not line.strip() or line.lstrip().startswith("#"):
                continue
            try:
                fen, score, result = [field.strip() for field in line.split("|")]
                _, packed = parse_fen(fen)
                raw = bytearray(packed)
                score, result = int(score), int(result)
                if not -32768 <= score <= 32767 or result not in (0, 1, 2):
                    raise ValueError("score must fit i16 and result must be 0, 1 or 2")
                struct.pack_into("<h", raw, 24, score)
                raw[26] = result
                output.write(raw)
                count += 1
            except (ValueError, struct.error) as e:
                raise ValueError(f"line {line_number}: {e}") from e
    print(f"Wrote {count:,} records ({count * 32:,} bytes)")
