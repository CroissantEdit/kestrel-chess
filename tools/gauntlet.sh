#!/bin/bash
# usage: gauntlet.sh <engine.exe> <name> <rounds> <tc> <concurrency> <outdir>
C=/c/Users/David1/Desktop/Chess; E=$C/tools/engines
mkdir -p "$6"
$C/tools/fastchess/fastchess.exe -tournament gauntlet -seeds 1 \
  -engine cmd="$1" name="$2" option.Threads=1 option.Hash=32 \
  -engine cmd="$E/berserk-3.2.0/berserk-3.2.0-x64-popcnt.exe" name=Berserk3.2_2910 option.Threads=1 option.Hash=32 \
  -engine cmd="$E/weiss-1.1/weiss-pext.exe" name=Weiss1.1_2986 option.Threads=1 option.Hash=32 \
  -engine cmd="$E/koivisto-4.0/Koivisto_4.0-x64-windows-popcnt-avx.exe" name=Koivisto4.0_3129 option.Threads=1 option.Hash=32 \
  -engine cmd="$E/altair-5.0.0/Altair-windows-x86-64-v3.exe" name=Altair5.0_3173 option.Threads=1 option.Hash=32 \
  -engine cmd="$E/weiss-2.0/weiss-pext.exe" name=Weiss2.0_3318 option.Threads=1 option.Hash=32 \
  -each tc=$4 \
  -openings file="$C/tools/books/dl-8m/x/8moves_v3.pgn" format=pgn order=random \
  -rounds $3 -repeat -concurrency $5 -recover -ratinginterval 50 \
  -pgnout file="$6/games.pgn" > "$6/fastchess.log" 2>&1
