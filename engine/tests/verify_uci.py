"""Independent protocol/legality smoke tests. Requires python-chess for validation only."""
from pathlib import Path
import json
import queue
import subprocess
import threading
import time
import chess
from functools import lru_cache

ROOT = Path(__file__).resolve().parents[1]
EXE = ROOT / "target/release/kestrel.exe"


class UCI:
    def __init__(self):
        self.proc = subprocess.Popen([str(EXE)], stdin=subprocess.PIPE,
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, bufsize=1)
        self.lines = queue.Queue()
        self.log = []
        def reader():
            for line in self.proc.stdout:
                self.lines.put(line.strip())
        threading.Thread(target=reader, daemon=True).start()
        self.send("uci")
        self.until("uciok")
    def send(self, line):
        self.proc.stdin.write(line + "\n")
        self.proc.stdin.flush()
    def until(self, prefix, timeout=60):
        deadline = time.monotonic() + timeout
        seen = []
        while time.monotonic() < deadline:
            try:
                line = self.lines.get(timeout=max(0.001, deadline-time.monotonic()))
            except queue.Empty:
                raise AssertionError(f"timeout waiting for {prefix}: {seen[-5:]}")
            seen.append(line)
            self.log.append(line)
            if line.startswith(prefix):
                return line, seen
        raise AssertionError(prefix)
    def position(self, b):
        self.send("position fen " + b.fen())
    def search(self, b, go):
        self.position(b)
        start = time.monotonic()
        self.send(go)
        line, seen = self.until("bestmove", 120)
        move = chess.Move.from_uci(line.split()[1])
        assert move in b.legal_moves, (b.fen(), line)
        return time.monotonic()-start, seen
    def close(self):
        self.send("quit")
        self.proc.wait(timeout=10)
        assert self.proc.returncode == 0, self.proc.stderr.read()


def main():
    u = UCI()
    results = {}
    try:
        elapsed, lines = u.search(chess.Board(), "go depth 20")
        assert any(s.startswith("info depth 20 ") for s in lines)
        results["depth20"] = {"seconds": elapsed, "info": lines[-2]}
        u.send("ucinewgame")
        elapsed, lines = u.search(chess.Board(), "go wtime 10000 btime 10000 winc 100 binc 100")
        assert 0.02 < elapsed < 4.0, elapsed
        results["clock"] = {"seconds": elapsed, "info": lines[-2]}
        u.position(chess.Board())
        u.send("go infinite")
        time.sleep(0.08)
        start = time.monotonic()
        u.send("isready")
        u.until("readyok", 2)
        results["isready_seconds"] = time.monotonic()-start
        assert all(not s.startswith("bestmove") for s in list(u.lines.queue))
        start = time.monotonic()
        u.send("stop")
        u.until("bestmove", 2)
        results["stop_seconds"] = time.monotonic()-start
        u.position(chess.Board())
        u.send("go ponder wtime 10000 btime 10000 winc 100 binc 100")
        time.sleep(0.2)
        assert all(not s.startswith("bestmove") for s in list(u.lines.queue))
        start = time.monotonic()
        u.send("ponderhit")
        u.until("bestmove", 5)
        results["ponderhit_seconds"] = time.monotonic()-start
        u.send("setoption name Threads value 4")
        elapsed, lines = u.search(chess.Board(), "go movetime 300")
        results["threads4"] = {"seconds":elapsed, "info":lines[-2]}
        u.send("setoption name Threads value 1")
        u.position(chess.Board())
        u.send("go infinite")
        u.send("stop")
        line,_ = u.until("bestmove", 2)
        assert chess.Move.from_uci(line.split()[1]) in chess.Board().legal_moves
        results["instant_stop"] = line
        for fen, mate in [
            ("7k/8/5K2/8/8/8/4Q3/8 w - - 0 1",2),
            ("7k/8/Q3K3/8/8/8/8/8 w - - 0 1",3),
        ]:
            @lru_cache(None)
            def forced_mate(fen, plies):
                board=chess.Board(fen)
                if board.is_checkmate(): return board.turn==chess.BLACK
                if plies==0 or board.is_stalemate(): return False
                outcomes=[]
                for move in list(board.legal_moves):
                    board.push(move)
                    won=forced_mate(board.fen(),plies-1)
                    board.pop()
                    if board.turn==chess.WHITE and won: return True
                    if board.turn==chess.BLACK and not won: return False
                    outcomes.append(won)
                return bool(outcomes) and all(outcomes)
            assert forced_mate(fen,2*mate-1)
            assert not forced_mate(fen,2*mate-3)
            elapsed, lines = u.search(chess.Board(fen), "go depth 10")
            scores=[s for s in lines if " score mate " in s]
            assert scores and f"score mate {mate} " in scores[-1], (fen,lines[-3:])
            results[f"mate{mate}"]={"fen":fen,"seconds":elapsed,"info":scores[-1]}
            elapsed,lines=u.search(chess.Board(fen), f"go mate {mate}")
            assert f"score mate {mate} " in lines[-2],lines[-3:]
            results[f"go_mate{mate}"]={"seconds":elapsed,"info":lines[-2]}
    finally:
        u.close()
    path=ROOT/"tests/uci-results.json"
    path.write_text(json.dumps(results,indent=2)+"\n")
    print(json.dumps(results,indent=2))


if __name__ == "__main__":
    main()
