"""cutcmp.py BEFORE.raw AFTER.raw: compare two Cut dumps def by def, with
local names renumbered within each def (and binder names dropped)."""
import re, sys, collections
def defs(path):
    s = open(path, encoding="utf-8", errors="replace").read()
    blocks = re.split(r"\n(?=def )", s)
    out = collections.defaultdict(list)
    for b in blocks:
        if not b.startswith("def "):
            continue
        head = re.split(r"[ (<]", b[4:], maxsplit=1)[0]
        m = {}
        def sub(mo):
            k = mo.group(0)
            if k not in m:
                m[k] = "x%d" % len(m)
            return m[k]
        body = re.sub(r"\b[A-Za-z_][A-Za-z0-9_']*?_\d+\b", sub, b)
        # generated names (#generic4, #lambda12) by their shape alone
        body = re.sub(r'"#(\w+?)\d+"', r'"#\1N"', body)
        body = re.sub(r'#instance@\d+', '#instance@N', body)
        body = re.sub(r'#(generic|lambda|closure|lifted)\d+', r'#\1N', body)
        key = re.sub(r'"#(\w+?)\d+"', r'"#\1N"', head)
        key = re.sub(r'#instance@\d+', '#instance@N', key)
        out[key].append(body.strip())
    return out
a, b = defs(sys.argv[1]), defs(sys.argv[2])
bad = 0
for k in sorted(set(a) | set(b)):
    x, y = sorted(a.get(k, [])), sorted(b.get(k, []))
    if x != y:
        bad += 1
        if "-v" in sys.argv:
            print("DIFF", k)
        else:
            print("DIFF", k)
print("defs", len(a), len(b), "differing", bad)
