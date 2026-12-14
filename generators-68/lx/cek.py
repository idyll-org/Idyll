import h,glob,re,sys
fs=[f for g in sys.argv[1:] for f in sorted(glob.glob(g)) if not f.endswith(".o.idl") and (h.rd(f[:-4]+".want") or "").startswith("OK ")]
n=b=0
for i in range(0,len(fs),8):
    c=fs[i:i+8]
    r=h.run([h.FRONT,"run","--prelude",h.PRE,"--std",h.R+"/new/lib/Std/src"]+c,240)
    p=re.split(r"^== (.*)$",r[1],flags=re.M); out={p[j].strip():p[j+1].strip() for j in range(1,len(p),2)}
    for f in c:
        w=h.rd(f[:-4]+".want")[3:].strip(); g=out.get(f,"MISSING "+(r[1]+r[2])[-200:]); n+=1
        g=re.sub(r"\nsteps: \d+$","",g).replace("answer: ","")
        if g.strip()!=w and g.replace("\n","")!=w.replace("\n",""): b+=1; print(f,"\n  WANT",w[:300],"\n  CEK ",g[:300])
print("cek",n,"differ",b)
