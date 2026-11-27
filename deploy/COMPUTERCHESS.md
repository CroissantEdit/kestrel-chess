# Preparing Kestrel for computer chess rating lists

Rating lists such as [CCRL](https://computerchess.org.uk/) run engine-vs-engine games and publish results. CCRL describes testing conditions and points prospective testers toward its community forum; it does not promise entry on request. Its current testing pages specify UCI-compatible tournament interfaces, ponder off, consistent hash settings, and disabled engine-owned books where relevant. See the [CCRL site](https://computerchess.org.uk/) for its testing conditions and forum.

## How Kestrel gets onto CCRL (researched 2026-11-27)

* There is **no submission form**. CCRL volunteers pick what they test ("Our members are free to choose any engines
  they like to test" - CCRL Blitz about page). The usual route: publish a release with a download link and announce it
  on the **TalkChess forum** (talkchess.com), in the current year's engine-releases thread of the General forum.
* CCRL tests with **ponder off** and **their own generic opening books** (max 12 moves). Engines that cannot disable an
  own book cannot participate; Kestrel has no internal book, so this is fine.
* **Originality / training data:** CCRL's site says it does not judge engine originality. There is no written rule about
  networks trained on other engines' evaluations. Forum posters (2022) claimed testers sometimes skip engines whose nets
  were not trained on their own games, but that was never confirmed by CCRL. Say openly in the announcement that the net
  was trained on the CC0 Lichess evaluation database (Stockfish evaluations) plus Kestrel self-play; a later
  self-play-only net removes the question entirely.
* Expected placement: CCRL Blitz (Nov 21 2026, best versions only, 3,071 programs) has ~92 engines above 3550 and
  ~115 at 3500+; #1 is Stockfish 19 (8 CPU) at 3804. Our ~3550 estimate would land around rank 90-115.

Other lists and testers may have their own intake process. Be ready to provide:

- Windows and Linux executables, with clearly stated CPU requirements and portable fallbacks where possible.
- A standards-compliant UCI engine that correctly handles `uci`, `isready`, `ucinewgame`, `position`, `go`, `stop`, and `setoption`.
- A reproducible `bench` command and expected node count for the submitted build.
- Source code or a binary, depending on the list's policy; include the source revision and build instructions when sharing source.
- A self-contained executable. Kestrel embeds `nets\default.knn` (the n3 release net) at build time, so `deploy\bin\*.exe` need no extra files. Bench signature of the release: `274639` nodes.
- Version name/string, release date, author/team name, and a working contact address.
- Engine options/defaults, recommended hash/thread settings, and confirmation that pondering and any private book can be disabled.

## Portable x86-64 builds

Run these commands in PowerShell from the repository root. They set explicit CPU baselines instead of compiling only for the build machine. `RUSTFLAGS` overrides the engine's `.cargo/config.toml` native target-cpu rustflags.

```powershell
cd engine

# x86-64-v3 (includes AVX2)
$env:RUSTFLAGS = '-C target-cpu=x86-64-v3'
cargo build --release --target-dir target\release-v3
Copy-Item target\release-v3\release\kestrel.exe ..\deploy\bin\kestrel-x86-64-v3.exe

# x86-64-v4 (includes AVX-512)
$env:RUSTFLAGS = '-C target-cpu=x86-64-v4'
cargo build --release --target-dir target\release-v4
Copy-Item target\release-v4\release\kestrel.exe ..\deploy\bin\kestrel-x86-64-v4.exe
Remove-Item Env:RUSTFLAGS
```

For an additional machine-specific build, use `-C target-cpu=native` and label it as requiring that CPU; do not distribute it as a portable executable. Validate the exact CPU feature requirements on the machines that will run each binary.

## Pre-submission checklist

- [ ] Set a fixed, user-visible version string and document the source revision/build variant.
- [ ] Confirm the intended trained network is embedded, or include the required network file and loading instructions.
- [ ] Run `kestrel.exe bench` and record the node count; repeat on every build variant.
- [ ] Check stdout/stderr for debug or diagnostic output that could break UCI. Diagnostics should use UCI `info string` or be disabled in release builds.
- [ ] Set pondering off by default for rating-list testing; CCRL test conditions specify pondering off.
- [ ] Verify `uci`, `isready` during search, `ucinewgame`, `stop`, and option changes such as Hash and Threads.
- [ ] Run 1,000 or more fast-time-control games with Fastchess (or the tester's harness); investigate all crashes, illegal moves, hangs, and time losses.
- [ ] Provide the Windows/Linux binaries, source or binary policy details, version, author/contact, build instructions, options, and benchmark result.
- [ ] Follow the selected rating list's current submission and testing instructions; CCRL's public site says joining testers sign up on its forum and contact a member.
