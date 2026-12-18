#!/usr/bin/env bash
# FNV-1a over a million bytes, fifty times: the same loop as C extracted
# from Std.Low (`low.idl`, called once from Idyll through its binding), in
# ordinary Idyll over an array, in Meadow, and in C written by hand. Each
# built, checked to print the same answer, and timed: the best and the
# median of RUNS runs, wall clock, in milliseconds, start-up included.
#
#   bench/bytes/run.sh [RUNS]
set -u
cd "$(dirname "$0")"
RUNS=${1:-5}
IDYLLIC=${IDYLLIC:-../../target/release/idyllic}
B=build
rm -rf $B; mkdir -p $B
have() { command -v "$1" >/dev/null 2>&1; }

# the extracted C, its library and binding, and the program calling it
"$IDYLLIC" --extract $B/low low.idl >$B/extract.log 2>&1 || { cat $B/extract.log; exit 1; }
mkdir -p $B/host/src
cp $B/low/LowC.idl $B/host/src/LowC.idl
sed "s|LIBRARY|$PWD/$B/low/liblow.so|" host.idl >$B/host/src/Main.idl
"$IDYLLIC" $B/host -o $B/extracted.exe 2>$B/host.log
"$IDYLLIC" idyll.idl -o $B/idyll.exe 2>$B/idyll.log
have cc && cc -O2 c.c -o $B/c.exe
if have meadow; then
  mkdir -p $B/meadow/src
  printf '[package]\nname = "Bench"\nversion = "0.1.0"\n' >$B/meadow/Meadow.toml
  cp meadow.mw $B/meadow/src/Main.mw
  meadow build --release --emit exe --runtime silo $B/meadow >$B/meadow.log 2>&1 \
    && cp $B/meadow/target/release/native/silo/Bench* $B/meadow.exe
fi

time_ms() {
  local times=() start end
  for _ in $(seq "$RUNS"); do
    start=$(date +%s%N); "$@" >/dev/null 2>&1; end=$(date +%s%N)
    times+=($(( (end - start) / 1000000 )))
  done
  local sorted=($(printf '%s\n' "${times[@]}" | sort -n))
  echo "${sorted[0]} ${sorted[$((RUNS / 2))]}"
}

printf '%-10s %10s %10s   %s\n' program best_ms median_ms answer
for p in extracted idyll meadow c; do
  [ -x $B/$p.exe ] || { echo "$p: not built (see $B/$p.log)"; continue; }
  answer=$($B/$p.exe 2>&1 | tail -1)
  read -r best median <<<"$(time_ms $B/$p.exe)"
  printf '%-10s %10s %10s   %s\n' $p $best $median "$answer"
done
