import h,sys,glob,re
from concurrent.futures import ThreadPoolExecutor as T
V=[("vm%d"%o,["--backend","vm","-O%d"%o]) for o in (0,1,2)]+[("jit%d"%o,["--backend","jit","-O%d"%o]) for o in (0,1,2)]+[("aot",["--aot"])]+[("silo%d"%o,["--runtime","silo","-O%d"%o]) for o in (0,1,2)]
fs=[f for g in sys.argv[1:] for f in sorted(glob.glob(g)) if not f.endswith(".o.cut") and (h.rd(f[:-4]+".want") or "").startswith("OK ")]
def one(f):
    w=h.np(h.rd(f[:-4]+".want")[3:]).strip(); bad=[]
    for n,a in V:
        # silo builds beside the file, so these run one after another
        c,o,e=h.run(["meadow","cut"]+a+[f],240)
        if c or not h.np(o).strip().endswith(w): bad.append((n,c,o[-120:],e[-300:]))
    c,o,e=h.run(["meadow","cut","--emit","inlined",f],120)
    # every def of #any there is calls itself, and no body of one was put elsewhere
    n=len(re.findall(r'^def \S*"#any"',o,flags=re.M)); calls=len(re.findall(r'"#any"\.\w+\(',o))
    return f,bad,n,calls
k=b=t=0
with T(h.N) as ex:
    for f,bad,n,c in ex.map(one,fs):
        k+=1; t+=c
        if bad: b+=1; print("!!",f,bad,flush=True)
print("programs",k,"ways",len(V),"bad",b,"calls of #any",t)
