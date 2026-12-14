import h,time,os
B=h.R+"/new/bench"; os.makedirs("bx",exist_ok=True)
X=(("new",h.R+"/tnew/release/idyllic","home"),("mas",h.R+"/tmas/release/idyllic","homem"))
for b in "fib list map ask state triples mixed".split():
    o=[]; cuts=[]
    for n,x,hm in X:
        e=dict(h.env,IDYLL_HOME=h.W+"/"+hm); r=h.run([x,f"{B}/{b}/idyll.idl","-o",f"./bx/{b}-{n}.exe"],170,e)
        ts=[]; a=""
        for _ in range(7):
            t=time.time(); q=h.run([f"./bx/{b}-{n}.exe"],60,e); ts.append(time.time()-t); a=q[1].strip()
        o.append(f"{n} {a[:30]} best {min(ts)*1000:.0f} med {sorted(ts)[3]*1000:.0f}ms")
    print(b," | ".join(o),flush=True)
