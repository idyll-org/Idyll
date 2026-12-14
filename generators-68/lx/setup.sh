#!/bin/bash
# on a fresh Linux machine: both trees at ~/a/new and ~/a/mas, everything built
set -e
export R=${R:-$HOME/a}; J=${J:-$(nproc)}; mkdir -p $R
command -v cargo >/dev/null || { curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal; . $HOME/.cargo/env; }
command -v meadow >/dev/null || { echo "meadow is not installed"; exit 2; }
[ -d $R/new ] || git clone -q https://github.com/meadow-lang/idyll.git $R/new
git -C $R/new checkout -q e20cdf56
[ -d $R/mas ] || git -C $R/new worktree add --detach $R/mas c0bd44e0
H=$(cd $(dirname $0) && pwd)
cp $H/refr.rs $R/new/idyll-eval/examples/refr.rs; cp $H/refr-master.rs $R/mas/idyll-eval/examples/refr.rs
for t in new mas; do
  export CARGO_TARGET_DIR=$R/t$t
  (cd $R/$t/compiler && cargo build --release -j $J -p idyllic --bins; cd ../idyll-eval && cargo build --release -j $J --example refr; cd ../idyll-driver && cargo build --release -j $J)
  (cd $R/$t/front && meadow build --release)
done
echo built
