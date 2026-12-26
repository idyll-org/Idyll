#!/usr/bin/env bash
# Idyll's cross-language suite, on both of Idyll's runtimes: each program
# built ahead of time into a native executable, for Glade (its Cut built by
# `glade build --aot`) and for Silo (`idyllic -o`); wall clock of the whole
# process, start-up included; several runs. Reported: median and minimum,
# in milliseconds, and the build time of each executable.
#
#   ./run.sh [RUNS] [TASK...]
#
# Environment: IDYLLIC (a release idyllic; default: this repository's
# compiler/target/release/idyllic), GLADE (the glade to build with;
# default: on PATH). `WordFreq` reads work/corpus.txt, a 3MB text, and is
# skipped when there is none. Results go to work/, beside this script.
# docs/BENCHMARKS.md reports what it measured.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
cd "$HERE"
RUNS=${1:-7}; shift || true
TASKS=${*:-Fib BinaryTrees MatMul RbTree WordFreq Mandelbrot Pipeline Contention}
IDYLLIC=${IDYLLIC:-$HERE/../../compiler/target/release/idyllic}
GLADE=${GLADE:-glade}
W=$HERE/work
mkdir -p $W/idyll
OUT=$W/results.tsv
: >"$OUT"

now() { date +%s%N; }

build() { # task rt -> prints exe path; build ms to $W/idyll/$t-$rt/build_ms
  local t=$1 rt=$2 src=$HERE/idyll/$1.idl d s e
  [ -f "$src" ] || return 1
  d=$W/idyll/$t-$rt; rm -rf $d; mkdir -p $d
  if [ $rt = silo ]; then
    # idyllic -o: Idyll to Cut, which silo builds into an executable
    s=$(now); $IDYLLIC --cut -o $d/$t "$src" >$d/$t.cut 2>$d/build.log; e=$(now)
    echo $(( (e - s) / 1000000 )) >$d/build_ms
    echo $d/$t
  else
    # Glade ahead of time: the same Cut, `glade build --aot`, which puts the
    # executable under target/release/native/ beside the Cut
    s=$(now)
    $IDYLLIC --cut -o $d/unused-silo "$src" >$d/$t.cut 2>$d/build.log &&
      $GLADE build --aot $d/$t.cut >>$d/build.log 2>&1
    e=$(now); rm -f $d/unused-silo
    echo $(( (e - s) / 1000000 )) >$d/build_ms
    echo $d/target/release/native/$t
  fi
}

time_it() { # exe -> "answer median_ms min_ms"
  local exe=$1 times=() s e ans
  ans=$("$exe" 2>/dev/null | head -1)
  for _ in $(seq $RUNS); do
    s=$(now); "$exe" >/dev/null 2>&1; e=$(now)
    times+=($(( (e - s) / 1000000 )))
  done
  local sorted=($(printf '%s\n' "${times[@]}" | sort -n))
  echo "$ans|${sorted[$((RUNS / 2))]}|${sorted[0]}|${times[*]}"
}

echo "$(uname -srm), $(nproc) cores ($(grep -m1 'model name' /proc/cpuinfo | cut -d: -f2 | sed 's/^ //')), $($IDYLLIC --version), $($GLADE --version), median and min of $RUNS"
printf '%-15s %-6s %9s %9s %9s   %s\n' task rt median min build answer
for t in $TASKS; do
  if [ $t = WordFreq ] && [ ! -f $W/corpus.txt ]; then
    printf '%-15s %-6s %9s\n' $t - 'skipped: no work/corpus.txt'; continue
  fi
  for rt in glade silo; do
    exe=$(build $t $rt) || { printf '%-15s %-6s %9s\n' $t $rt 'no program'; continue; }
    bd=$W/idyll/$t-$rt
    [ -n "$exe" ] && [ -x "$exe" ] || { printf '%-15s %-6s %9s\n' $t $rt 'build failed'; continue; }
    IFS='|' read -r ans med mn all <<<"$(time_it $exe)"
    printf '%-15s %-6s %9s %9s %9s   %s\n' $t $rt $med $mn "$(cat $bd/build_ms)" "${ans:0:60}"
    printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\n' $t $rt $med $mn "$(cat $bd/build_ms)" "$ans" "$all" >>"$OUT"
  done
done
