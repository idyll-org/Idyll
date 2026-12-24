#!/usr/bin/env bash
# Std's balanced map (idyll.idl) beside the unbalanced tree it replaced
# (unbalanced.idl), each built with `idyllic -o` and run RUNS times: the
# best and the median wall clock, in milliseconds, start-up included.
#
#   bench/ordmap/run.sh [RUNS]
set -u
cd "$(dirname "$0")"
RUNS=${1:-7}
IDYLLIC=${IDYLLIC:-../../target/release/idyllic}
mkdir -p build
printf '%-11s %10s %10s   %s\n' tree best_ms median_ms answer
for p in idyll unbalanced; do
  "$IDYLLIC" $p.idl -o build/$p >build/$p.log 2>&1 || { echo "$p did not build: build/$p.log"; continue; }
  answer=$(build/$p 2>&1 | tr -d '\r' | tail -1)
  times=()
  for _ in $(seq "$RUNS"); do
    start=$(date +%s%N); build/$p >/dev/null 2>&1; end=$(date +%s%N)
    times+=($(( (end - start) / 1000000 )))
  done
  sorted=($(printf '%s\n' "${times[@]}" | sort -n))
  printf '%-11s %10s %10s   %s\n' $p "${sorted[0]}" "${sorted[$((RUNS / 2))]}" "$answer"
done
