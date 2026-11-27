"""Decompress a (possibly truncated) .zst stream to stdout."""
import sys, zstandard
d = zstandard.ZstdDecompressor()
out = sys.stdout.buffer
with open(sys.argv[1], "rb") as f:
    r = d.stream_reader(f, read_across_frames=True)
    try:
        while True:
            chunk = r.read(1 << 22)
            if not chunk:
                break
            out.write(chunk)
    except Exception as ex:
        print(f"stream ended: {type(ex).__name__}", file=sys.stderr)
out.flush()
