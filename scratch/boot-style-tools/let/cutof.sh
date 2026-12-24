#!/bin/bash
# cutof.sh PKGDIR OUT [PROBE]: the Cut of every definition of the package and its deps
D=${3:-/home/user/w/idyll-probe/target/release/idyll}
cd "$1" && IDYLL_KEEP_ALL=1 IDYLL_GLADE=/home/user/w/Glade/target/release/glade timeout 900 $D --cut --no-color run > "$2.raw" 2>&1
python3 -I /home/user/tools/norm.py "$2.raw" > "$2"
