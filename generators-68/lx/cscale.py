# copies: n constructors, m local functions in a catch-all
import h,time,sys,os
os.makedirs("sc",exist_ok=True)
def prog(n,m,w):
    s="data K = "+" | ".join(f"K{i}" for i in range(n))+"\nuse K.*\nnum : K -> Int\n"+"\n".join(f"num K{i} = {i}" for i in range(n))+"\nf : K -> Int -> Int\nf K0 x = 0\nf k x =\n  "
    if w=="sep": s+="let "+"\n      ".join(f"g{j} : Int -> Int\n      g{j} i = if i <= 0 then num k + {j} else g{j} (i - 1)" for j in range(m))+"\n  in "+" + ".join(f"g{j} x" for j in range(m))
    if w=="chain": s+="let "+"\n      ".join(f"g{j} : Int -> Int\n      g{j} i = if i <= 0 then num k + {j} else {f'g{j-1} i + ' if j else ''}g{j} (i - 1)" for j in range(m))+f"\n  in g{m-1} x"
    if w=="mutual": s+="let "+"\n      ".join(f"g{j} : Int -> Int\n      g{j} i = if i <= 0 then num k + {j} else g{(j+1)%m} (i - 1)" for j in range(m))+f"\n  in g{m-1} x"
    return s+"\nf K1 2 + f K2 1\n"
only=sys.argv[1:]
for w,cs in (("sep",((10,10),(20,10),(40,10),(20,20),(20,40))),("chain",((10,10),(20,10),(20,20))),("mutual",((10,6),(30,6),(30,12)))):
    if only and w not in only: continue
    for n,m in cs:
        p=f"sc/c{w}{n}_{m}.idl"; open(p,"w",newline="\n").write(prog(n,m,w)); o=[]
        for nm,x,a in (("new",h.R+"/tnew/release/idyllic",["--ascii","--cut",p]),("mas",h.R+"/tmas/release/idyllic",["--ascii","--cut",p]),("fnew",h.FRONT,["cut","--prelude",h.PRE,p])):
            best=1e9
            for _ in range(2):
                t=time.time(); r=h.run([x]+a,100,dict(h.env,IDYLL_MEADOW="none")); best=min(best,time.time()-t)
                if best>20: break
            s=r[1]+r[2]
            o.append(f"{nm} {best:.1f}s {'TIMEOUT' if r[0]==-999 else 'cut' if 'def ' in r[1] else 'ERR '+s[:150].replace(chr(10),' ')}")
        print(w,n,m," | ".join(o),flush=True)
