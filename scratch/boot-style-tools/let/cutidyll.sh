#!/bin/bash
# cutidyll.sh ROOT IDYLL IDYLLIC OUTDIR: Cut of every changed non-Std package/file of the Idyll repo
ROOT=$1; I=$2; IC=$3; O=$4; mkdir -p $O
export IDYLL_KEEP_ALL=1 IDYLL_GLADE=/home/user/w/Glade/target/release/glade
for p in examples/buffers examples/effects examples/interpreter examples/miniml examples/rps examples/threads examples/tour examples/vectors; do
  n=$(echo $p | tr / _)
  (cd $ROOT/$p && rm -rf target && timeout 120 $I --no-color run < /dev/null > $O/$n.log 2>&1; cat target/debug/cut/*.cut > $O/$n.cut 2>/dev/null)
done
for f in bench/bytes/low.idl bench/suite/idyll/binarytrees.idl bench/suite/idyll/contention.idl bench/suite/idyll/matmul.idl bench/suite/idyll/pipeline.idl bench/triples/idyll.idl; do
  n=$(echo $f | tr / _)
  (cd $ROOT && timeout 60 $IC --no-color --cut $f < /dev/null > $O/$n.cut 2>&1)
done
# mira: a library of exports, with STEP filled in as its README says
rm -rf /tmp/mira.$$; cp -r $ROOT/bindings/mira /tmp/mira.$$; rm -rf /tmp/mira.$$/target; sed -i 's/\bSTEP\b/1.0/' /tmp/mira.$$/src/Main.idl
timeout 120 $IC --no-color --cut /tmp/mira.$$ < /dev/null > $O/bindings_mira.cut 2>&1
