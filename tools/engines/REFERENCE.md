# Reference engines

CCRL source: Blitz 2'+1" 1 CPU list, observed 2026-11-27 (list dated 2026-11-21). Rating +/- errors were copied where available. List source: https://computerchess.org.uk/404/rating_list_all.html. Ratings below refer to exact CCRL listed versions.

| Engine | Version | CCRL Blitz | Executable | Extra files / notes | Depth-13 NPS |
|---|---:|---:|---|---|---:|
| Altair | 5.0.0 | 3173 +/-14 | `altair-5.0.0/Altair-windows-x86-64-v3.exe` | AVX2-class x86-64-v3 build | 1,213,621 |
| Berserk | 3.2.0 | 2910 +/-17 | `berserk-3.2.0/berserk-3.2.0-x64-popcnt.exe` | POPCNT build; last info line omitted nps, calculated from nodes/time | ~1,107,595 |
| Halogen | 11 | 3454 +/-9 | `halogen-11/Halogen11-windows-pext-avx2.exe` | AVX2/PEXT | 2,793,000 |
| Koivisto | 4.0 | 3129 +/-15 | `koivisto-4.0/Koivisto_4.0-x64-windows-popcnt-avx.exe` | POPCNT/AVX | 2,125,090 |
| Stash | 21.0 | 2713 +/-14 | `stash-21.0/stash-21.0-windows-x86_64-bmi2.exe` | BMI2; smoke test produced no UCI output | Not captured |
| Weiss | 0.8 | 2608 +/-17 | `weiss-0.8/weiss-pext.exe` | PEXT build | 2,656,000 |
| Weiss | 1.1 | 2986 +/-18 | `weiss-1.1/weiss-pext.exe` | PEXT build | 2,897,662 |
| Weiss | 2.0 | 3318 +/-7 | `weiss-2.0/weiss-pext.exe` | PEXT build | 1,595,780 |

Ratings are exact version matches from the CCRL Blitz 2'+1" single-CPU list dated 2026-11-21. Depth-13 tests used the listed executables on the start position; NPS reflects the final depth-13 info line. Berserk does not report NPS, so its value is calculated from 379,908 nodes / 343 ms. Stash produced no UCI output during the smoke test, so no NPS was captured. No separate network files were identified in the executable directories.


## Stronger references (added 2026-11-27, CCRL Blitz 2'+1" 1CPU, list dated 2026-11-21)
| Engine | Version | CCRL Blitz | Executable |
|---|---:|---:|---|
| Stormphrax | 3.0.0 | 3485 | `stormphrax-3.0.0/stormphrax-3.0.0-avx2-bmi2.exe` |
| Clover | 4.1 | 3585 | `clover-4.1/Clover.4.1-avx2.exe` |
| Stormphrax | 5.0.0 | 3616 | `stormphrax-5.0.0/stormphrax-5.0.0-avx2-bmi2.exe` |
| Koivisto | 9.0 | 3631 | `koivisto-9.0/Koivisto_9.0-windows-avx2-pgo.exe` |
| Seer | 2.8.0 | 3639 | `seer-2.8.0/seer_v2.8_x64_avx2_popcnt.exe` |
| Viridithas | 14.0.1 | 3653 | `viridithas-14.0.1/viridithas-14.0.1-win-x86-64-v3.exe` |
All smoke-tested (uci/go depth 12 -> bestmove). Note: Koivisto 4.0 lost 8 games on time in our setup; exclude it.
