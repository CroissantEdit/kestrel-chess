"""Decompress a (possibly truncated) Lichess eval-DB .zst and feed it straight into
`kestrel convertjson OUT` through a native pipe. Usage: lichess_convert.py IN.zst OUT.kbin KESTREL_EXE [max_bytes]"""
import subprocess, sys, zstandard
src, out, exe = sys.argv[1:4]
limit = int(sys.argv[4]) if len(sys.argv) > 4 else 1 << 62
p = subprocess.Popen([exe, "convertjson", out], stdin=subprocess.PIPE, bufsize=1 << 22)
total = 0
with open(src, "rb") as f:
    head = f.read(1 << 24)
    magic = bytes.fromhex("28b52ffd")
    # Mid-file segments: start decoding at the first zstd frame header.
    skip = bytes.fromhex("2a4d18")
    start = 0 if head[:4] == magic or head[1:4] == skip else head.find(magic)
    if start < 0:
        sys.exit("no zstd frame found")
    f.seek(start)
    r = zstandard.ZstdDecompressor().stream_reader(f, read_across_frames=True)
    try:
        while total < limit:
            chunk = r.read(1 << 22)
            if not chunk:
                break
            p.stdin.write(chunk)
            total += len(chunk)
    except zstandard.ZstdError as ex:
        print(f"stream ended: {ex}", file=sys.stderr)
p.stdin.close()
p.wait()
print(f"decompressed {total/1e9:.2f} GB", file=sys.stderr)
