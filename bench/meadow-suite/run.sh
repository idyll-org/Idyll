#!/usr/bin/env bash
# Idyll against Meadow on Meadow's benchmark suite (meadow benchmarks/, on
# master), as its README times it: each program built ahead of time into a
# native executable, for Glade (`meadow build --release`) and for Silo
# (`--runtime silo`); wall clock of the whole process, start-up included;
# several runs. Reported: median and minimum (Meadow's README reports the
# minimum), in milliseconds, and the build time of each executable.
#
#   ./run.sh [RUNS] [TASK...]
#
# Environment: MEADOW_WT (a checkout of Meadow's master: its benchmarks/
# are the Meadow programs; required), IDYLLIC (a release idyllic; default:
# this repository's compiler/target/release/idyllic), MEADOW (the meadow to
# build with; default: on PATH). Results go to work/, beside this script.
# docs/BENCHMARKS.md reports what it measured.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
cd "$HERE"
export PATH=$HOME/.meadow/bin:$PATH
RUNS=${1:-7}; shift || true
TASKS=${*:-fib binarytrees matmul rbtree wordfreq mandelbrot mandelbrot_seq pipeline contention}
IDYLLIC=${IDYLLIC:-$HERE/../../compiler/target/release/idyllic}
MEADOW_WT=${MEADOW_WT:?set MEADOW_WT to a checkout of Meadow}
MEADOW=${MEADOW:-meadow}
W=$HERE/work
mkdir -p $W/meadow $W/idyll
OUT=$W/results.tsv
: >"$OUT"

# Meadow's corpus for wordfreq, read from work/corpus.txt relative to the
# working directory (this one), as the Meadow harness does.
[ -f $W/corpus.txt ] || python3 $MEADOW_WT/benchmarks/tasks/wordfreq/corpus.py $W/corpus.txt

camel() { python3 -c "import sys;print(''.join(p.capitalize() for p in sys.argv[1].split('_')))" "$1"; }
now() { date +%s%N; }

meadow_src() { # task -> Meadow source
  if [ -f $HERE/meadow-extra/$1.mw ]; then echo $HERE/meadow-extra/$1.mw
  else echo $MEADOW_WT/benchmarks/tasks/$1/$1.mw; fi
}
idyll_src() { # task -> Idyll source (mandelbrot is one-threaded in Idyll)
  case $1 in mandelbrot_seq) echo $HERE/idyll/mandelbrot.idl ;; mandelbrot) echo none ;; *) echo $HERE/idyll/$1.idl ;; esac
}

build_meadow() { # task rt -> prints exe path; build ms to $W/meadow/$t-$rt/build_ms
  local t=$1 rt=$2 d=$W/meadow/$1-$2 N extra="" s e
  N=$(camel $t); mkdir -p $d/src
  printf '[package]\nname = "%s"\nversion = "0.1.0"\n' $N >$d/Meadow.toml
  cp "$(meadow_src $t)" $d/src/Main.mw
  rm -rf $d/target
  [ $rt = silo ] && extra="--runtime silo"
  s=$(now); $MEADOW build --release --emit exe $extra $d >$d/build.log 2>&1; e=$(now)
  echo $(( (e - s) / 1000000 )) >$d/build_ms
  if [ $rt = silo ]; then echo $d/target/release/native/silo/$N; else echo $d/target/release/native/$N; fi
}

build_idyll() { # task rt -> prints exe path
  local t=$1 rt=$2 src d N s e
  src=$(idyll_src $t); [ -f "$src" ] || return 1
  d=$W/idyll/$t-$rt; N=$(camel $t); rm -rf $d; mkdir -p $d
  if [ $rt = silo ]; then
    # idyllic -o: Idyll to Cut, and `meadow cut --runtime silo --no-run`
    s=$(now); $IDYLLIC --cut -o $d/$N "$src" >$d/$N.cut 2>$d/build.log; e=$(now)
    echo $(( (e - s) / 1000000 )) >$d/build_ms
    echo $d/$N
  else
    # Glade ahead of time, as `meadow build --release` builds Meadow's:
    # the same Cut, `meadow cut --aot --no-run` into a package directory
    s=$(now)
    $IDYLLIC --cut -o $d/unused-silo "$src" >$d/$N.cut 2>$d/build.log &&
      (cd $d && $MEADOW cut $N.cut --aot --no-run --package . --name $N >>build.log 2>&1)
    e=$(now); rm -f $d/unused-silo
    echo $(( (e - s) / 1000000 )) >$d/build_ms
    echo $d/target/release/native/$N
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

echo "$(uname -srm), $(nproc) cores ($(grep -m1 'model name' /proc/cpuinfo | cut -d: -f2 | sed 's/^ //')), $($MEADOW --version), median and min of $RUNS"
printf '%-15s %-6s %-7s %9s %9s %9s   %s\n' task rt lang median min build answer
for t in $TASKS; do
  for rt in glade silo; do
    for lang in meadow idyll; do
      if [ $lang = meadow ]; then exe=$(build_meadow $t $rt); bd=$W/meadow/$t-$rt
      else exe=$(build_idyll $t $rt) || continue; bd=$W/idyll/$t-$rt; fi
      [ -n "$exe" ] && [ -x "$exe" ] || { printf '%-15s %-6s %-7s %9s\n' $t $rt $lang 'build failed'; continue; }
      IFS='|' read -r ans med mn all <<<"$(time_it $exe)"
      printf '%-15s %-6s %-7s %9s %9s %9s   %s\n' $t $rt $lang $med $mn "$(cat $bd/build_ms)" "${ans:0:60}"
      printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' $t $rt $lang $med $mn "$(cat $bd/build_ms)" "$ans" "$all" >>"$OUT"
    done
  done
done
