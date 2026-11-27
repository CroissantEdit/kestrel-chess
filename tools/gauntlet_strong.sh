#!/bin/bash
# usage: gauntlet_strong.sh <engine.exe> <name> <rounds> <tc> <concurrency> <outdir>
C=/c/Users/David1/Desktop/Chess; E=$C/tools/engines
mkdir -p "$6"
$C/tools/fastchess/fastchess.exe -tournament gauntlet -seeds 1 \
  -engine cmd="$1" name="$2" option.Threads=1 option.Hash=32 \
  -engine cmd="$E/stormphrax-3.0.0/stormphrax-3.0.0-avx2-bmi2.exe" name=Stormphrax3_3485 option.Threads=1 option.Hash=32 \
  -engine cmd="$E/clover-4.1/Clover.4.1-avx2.exe" name=Clover4.1_3585 option.Threads=1 option.Hash=32 \
  -engine cmd="$E/stormphrax-5.0.0/stormphrax-5.0.0-avx2-bmi2.exe" name=Stormphrax5_3616 option.Threads=1 option.Hash=32 \
  -engine cmd="$E/koivisto-9.0/Koivisto_9.0-windows-avx2-pgo.exe" name=Koivisto9_3631 option.Threads=1 option.Hash=32 \
  -engine cmd="$E/seer-2.8.0/seer_v2.8_x64_avx2_popcnt.exe" name=Seer2.8_3639 option.Threads=1 option.Hash=32 \
  -engine cmd="$E/viridithas-14.0.1/viridithas-14.0.1-win-x86-64-v3.exe" name=Viridithas14_3653 option.Threads=1 option.Hash=32 \
  -each tc=$4 \
  -openings file="$C/tools/books/dl-8m/x/8moves_v3.pgn" format=pgn order=random \
  -rounds $3 -repeat -concurrency $5 -recover -ratinginterval 50 \
  -pgnout file="$6/games.pgn" > "$6/fastchess.log" 2>&1
