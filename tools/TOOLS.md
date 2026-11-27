# Chess testing tools

## Paths

- fastchess: `tools/fastchess/fastchess.exe`
- EPD book: `tools/books/dl-uho/x/UHO_Lichess_4852_v1.epd`
- PGN book: `tools/books/dl-8m/x/8moves_v3.pgn`
- reference engines and ratings: `tools/engines/` and `tools/engines/REFERENCE.md`
- lichess-bot clone: `tools/lichess-bot/` (clone only; no account configuration)

Run commands from the repository root in PowerShell. Replace `<...>` placeholders with real paths. fastchess help confirms `-repeat` is equivalent to `-games 2`, time controls use `tc=minutes:seconds+increment`, engine options use `option.Name=value`, and SPRT uses `-sprt elo0=... elo1=... alpha=... beta=...`.

## Paired SPRT

```powershell
& .\tools\fastchess\fastchess.exe `
  -engine cmd="<engA.exe>" name=engA option.Threads=1 option.Hash=16 `
  -engine cmd="<engB.exe>" name=engB option.Threads=1 option.Hash=16 `
  -each tc=8+0.08 `
  -openings file="tools/books/dl-uho/x/UHO_Lichess_4852_v1.epd" format=epd order=random `
  -rounds 100000 -repeat -concurrency 10 -recover `
  -sprt elo0=0 elo1=5 alpha=0.05 beta=0.1
```

## One-engine gauntlet

In gauntlet mode the first engine is the seed; list the candidate first, then each reference. `-rounds N -repeat` schedules N paired opening rounds per opponent.

```powershell
& .\tools\fastchess\fastchess.exe `
  -tournament gauntlet -seeds 1 `
  -engine cmd="<candidate.exe>" name=candidate option.Threads=1 option.Hash=16 `
  -engine cmd="<ref1.exe>" name=ref1 option.Threads=1 option.Hash=16 `
  -engine cmd="<ref2.exe>" name=ref2 option.Threads=1 option.Hash=16 `
  -engine cmd="<ref3.exe>" name=ref3 option.Threads=1 option.Hash=16 `
  -each tc=8+0.08 `
  -openings file="tools/books/dl-uho/x/UHO_Lichess_4852_v1.epd" format=epd order=random `
  -rounds N -repeat -concurrency 10 -ratinginterval 1 -recover
```

Fastchess reports rating/Elo in its output. Use `-pgnout file=games.pgn` to save the games.

## Fixed game count

Set `-rounds` to the desired paired-round count. Each round with `-repeat` plays two games, one with each color.

```powershell
& .\tools\fastchess\fastchess.exe `
  -engine cmd="<engA.exe>" name=engA option.Threads=1 option.Hash=16 `
  -engine cmd="<engB.exe>" name=engB option.Threads=1 option.Hash=16 `
  -each tc=8+0.08 `
  -openings file="tools/books/dl-uho/x/UHO_Lichess_4852_v1.epd" format=epd order=random `
  -rounds N -repeat -concurrency 10 -ratinginterval 1 -recover `
  -pgnout file=match.pgn notation=san nps=true
```

For 1000 total games use `-rounds 500 -repeat`. Quote paths containing spaces. `-recover` enables crash recovery; rerun with the generated fastchess config using `-config file=<config.json>` when resuming.
