"""Stream the (possibly truncated) Lichess eval DB .zst and print
'FEN\tcp_white\tbest_move' lines for `kestrel convert`.
Picks the deepest evaluation of each position; skips mate scores."""
import io, json, sys
import zstandard

def main(path, limit):
    out = io.TextIOWrapper(sys.stdout.buffer, encoding="ascii", newline="\n", write_through=False)
    d = zstandard.ZstdDecompressor()
    n = 0
    with open(path, "rb") as f:
        r = d.stream_reader(f, read_across_frames=True)
        t = io.TextIOWrapper(r, encoding="utf-8", errors="ignore")
        try:
            for line in t:
                try:
                    j = json.loads(line)
                except ValueError:
                    continue
                evals = j.get("evals")
                if not evals:
                    continue
                e = max(evals, key=lambda e: e.get("depth", 0))
                pv = e["pvs"][0]
                if "cp" not in pv or not pv.get("line"):
                    continue
                out.write(f'{j["fen"]}\t{pv["cp"]}\t{pv["line"].split(" ", 1)[0]}\n')
                n += 1
                if n >= limit:
                    break
        except (zstandard.ZstdError, EOFError, OSError) as ex:
            print(f"stream ended: {type(ex).__name__}", file=sys.stderr)
    out.flush()
    print(f"extracted {n}", file=sys.stderr)

if __name__ == "__main__":
    main(sys.argv[1], int(sys.argv[2]) if len(sys.argv) > 2 else 10**12)
