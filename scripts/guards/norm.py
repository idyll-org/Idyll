import re, sys
s = open(sys.argv[1], encoding="utf-8", errors="replace").read()
m = {}
def sub(mo):
    k = mo.group(2)
    if k not in m:
        m[k] = str(len(m))
    return mo.group(1) + "_" + m[k]
s = re.sub(r"(\w)_(\d+)\b", sub, s)
sys.stdout.write(s)
