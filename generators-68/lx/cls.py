# cls.py OUT : what h.py flagged, without the two kinds already known (the tests' flow alarm; F1)
import sys,re
t=open(sys.argv[1],encoding="utf8",errors="replace").read()
bl=re.split(r"^(?=!! |programs )",t,flags=re.M); n={}
for b in bl:
    if not b.startswith("!! "):
        if b.startswith("programs"): print(b.strip()[:300])
        continue
    tags=b.split(" ")[1].split(",")
    f1=("is `any`, and is given" in b) and "a value of `any` is boxed" in b
    k=[x for x in tags if x not in("chk","newrefusal")]
    if f1: k=[x for x in k if x not in("glade","silo","RUNTIME-ONLY")]; n["F1"]=n.get("F1",0)+1
    if "chk" in tags and not re.search(r"CHK CHECK (in \S+( \S+)?: (a function|what|`|a closure|one).*?)+",b): k.append("chk?")
    if "chk" in tags:
        c=re.search(r"CHK (.*)",b).group(1)
        for m in c.split("; "):
            m=re.sub(r"`[^`]*`","`_`",re.sub(r"in \S+:","",m))[:70]; n[m]=n.get(m,0)+1
    if k: print(",".join(k),b[:int(sys.argv[2]) if len(sys.argv)>2 else 900]); print("-----")
for k,v in sorted(n.items(),key=lambda x:-x[1]): print(v,k)
