#!/usr/bin/env python3
"""Compare definitions that cutcmp.py reports as differing, after folding the
administrative binding `<x | μ̃ v: bool. prim if(v; ..)>` into `prim if(x; ..)`.
usage: cutcmp2.py BEFORE.raw AFTER.raw NAME..."""
import re, sys
def get(f, n):
    for x in open(f).read().split("def "):
        if x.startswith(n): return x
def canon(s):
    s = re.sub(r"\s+", "", s)
    s = re.sub(r"<(\w+)\|μ̃(\w+):bool\.primif\(\2;", r"primif(\1;", s)
    s = s.replace("<", "").replace(">", "")
    names = {}
    def ren(m):
        return names.setdefault(m.group(0), f"v{len(names)}")
    return re.sub(r"\b\w+_\d+\b", ren, s)
bad = 0
for n in sys.argv[3:]:
    same = canon(get(sys.argv[1], n)) == canon(get(sys.argv[2], n))
    print(("same-after-fold " if same else "STILL-DIFFERENT ") + n)
    bad += not same
sys.exit(bad)
