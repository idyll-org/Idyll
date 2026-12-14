# compile time where matches tell types
import h,time,sys,os
os.makedirs("sc",exist_ok=True)
MF=h.MFRONT
P="data Rep : Type -> Type 1 where\n  RI : Rep Int\n  RS : Rep String\n  RF : Rep Float\nuse Rep.*\nidf : {a : Type} -> a -> a\nidf x = x\n"
def nested(k): # k type variables, each matched on inside the last
    vs=[f"a{i}" for i in range(k)]
    s="f : {"+" ".join(vs)+" : Type} -> "+"".join(f"(r{i} : [] Rep a{i}) -> " for i in range(k))+"".join(f"(x{i} : [] a{i}) -> " for i in range(k))+"Int\nf "+" ".join(f"r{i}" for i in range(k))+" "+" ".join(f"x{i}" for i in range(k))+" = "
    body=" + ".join(f"x{i}" for i in range(k))
    for i in reversed(range(k)): body=f"(case r{i} of {{ RI -> {body}; o -> {i} }})"
    return P+s+body+"\nf "+"RI "*k+"1 "*k
def body(k): # one match, k lets of the known value
    return P+"f : {a : Type} -> (r : [] Rep a) -> (x : [] a) -> a\nf RI x =\n  "+"\n  ".join(f"let y{i} = idf (x + {i}) in" for i in range(k))+"\n  x\nf r x = x\nf RI 3\n"
def clos(k): # closures in closures
    b="x"
    for i in range(k): b=f"(idf (\\(z : [] a) -> {b})) x"
    return P+f"f : {{a : Type}} -> (r : [] Rep a) -> (x : [] a) -> a\nf {{a}} RI x = {b}\nf r x = x\nf RI 3\n"
def alts(k): # a GADT of k constructors and an evaluator with k equations
    s="data T : Type -> Type 1 where\n"+"".join(f"  K{i} : T {['Int','String','Float'][i%3]}\n" for i in range(k))+"use T.*\n"+"g : {a : Type} -> T a -> (x : [] a) -> a\n"
    for i in range(k): s+=f"g K{i} x = {['x + %d'%i,'x ++ x','x + x'][i%3]}\n"
    s+="h : {a b : Type} -> (s : [] T a) -> (t : [] T b) -> (x : [] a) -> (y : [] b) -> Int\nh K0 K0 x y = x + y\nh K3 t x y = x\nh s K3 x y = y\nh s t x y = 0\n"
    return P+s+"(g K0 1, g K1 \"a\", h K0 K3 1 2)\n"
def vars2(k): # many variables of the type, all captured
    return P+"f : {a : Type} -> (r : [] Rep a) -> "+"".join(f"(x{i} : [] a) -> " for i in range(k))+"Int\nf r "+" ".join(f"x{i}" for i in range(k))+" = case r of { RI -> (let g : Int -> Int\n                 g n = if n <= 0 then "+" + ".join(f"x{i}" for i in range(k))+" else g (n - 1)\n             in g 2); o -> 0 }\nf RI "+"1 "*k
for fn,ks in ((nested,(4,8,14)),(body,(50,200,400)),(clos,(10,20,40)),(alts,(10,30,60)),(vars2,(10,40,100))):
    if sys.argv[1:] and fn.__name__ not in sys.argv[1:]: continue
    for k in ks:
        p=f"sc/r{fn.__name__}{k}.idl"; open(p,"w",newline="\n").write(fn(k)); o=[]
        for nm,x,a in (("new",h.R+"/tnew/release/idyllic",["--ascii","--cut",p]),("mas",h.R+"/tmas/release/idyllic",["--ascii","--cut",p]),("fnew",h.FRONT,["cut","--prelude",h.PRE,p]),("fmas",MF,["cut","--prelude",h.PRE.replace("/new/","/mas/"),p])):
            t=time.time(); r=h.run([x]+a,120,dict(h.env,IDYLL_MEADOW="none")); s=r[1]+r[2]
            o.append(f"{nm} {time.time()-t:.1f}s {s.count(chr(10))//100/10}k {'TIMEOUT' if r[0]==-999 else 'cut' if 'def ' in r[1] else 'ERR '+s[:200].replace(chr(10),' ')}")
        print(fn.__name__,k," | ".join(o),flush=True)
