# nested lambdas, cases, handlers, lets: what `answered` and `is_any` ask of each
import h,time,sys,os
os.makedirs("sc",exist_ok=True)
MF=h.MFRONT
def lam(k): # curried closures in closures
    return "ap : {a b : Type} -> (a -> b) -> a -> b\nap f x = f x\nf : Int -> Int\nf x = "+"ap (\\(y : Int) -> "*k+"x"+") 1"*k+"\nf 1\n"
def lam2(k): return "f : Int -> Int\nf x = "+"("*k+"\\(a : Int) -> "+"\\(b : Int) -> ".join([""]*k)+"a"+")"*k+" 1"*k+"\nf 1\n"
def cas(k): # case in an argument of a case
    s="x"
    for i in range(k): s=f"(1 + (case {s} of {{ 0 -> {i}; n -> n + 1 }}))"
    return "f : (x : [] Int) -> Int\nf x = "+s+"\nf 1\n"
def casr(k): # nested to the right
    s="x"
    for i in range(k): s=f"(case x + {i} of {{ 0 -> {i}; n -> 1 + {s} }})"
    return "f : (x : [] Int) -> Int\nf x = "+s+"\nf 1\n"
def casp(k): # each alternative a pair of a case
    s="(x, 1)"
    for i in range(k): s=f"(case {s} of (a{i}, b{i}) -> (b{i}, a{i}))"
    return "f : (x : [] Int) -> (Int, Int)\nf x = "+s+"\nf 1\n"
def han(k):
    s="x"
    for i in range(k): s=f"(handle {s} + e{i} () with {{ return r -> r; e{i} u k -> k {i} }})"
    return "".join(f"effect E{i} where\n  e{i} : () -> Int\n" for i in range(k))+"f : (x : [] Int) -> Int\nf x = "+s+"\nf 1\n"
def gen(k): # generic function, closures of a variable
    return "ap : {a b : Type} -> (a -> b) -> a -> b\nap f x = f x\nf : {a : Type} -> (x : [] a) -> a\nf x = "+"ap (\\(y : [] a) -> ".replace("[] a","[] a")*k+"y"+") x"*k+"\n(f 1, f \"a\")\n"
def anyc(k): # closures of a type that is either, inside each other
    return "Hp : Bool -> Type\nHp True = String\nHp False = List Int\nap : {a b : Type} -> (a -> b) -> a -> b\nap f x = f x\nf : (b : [] Bool) -> (x : [] Hp b) -> Hp b\nf b x = "+"ap (\\(y : [] Hp b) -> "*k+"y"+") x"*k+"\n(f True \"a\", f False Nil)\n"
def thr(k): # k strings thrown in a row of alternatives
    return "data Rep : Type -> Type 1 where\n  RI : Rep Int\n  RS : Rep String\nuse Rep.*\neffect Y where\n  y : {a : Type} -> a -> ()\neffect Z (t : Type) where\n  z : t -> ()\nrn : (() -> () ! Z String) -> Int\nrn f = handle (let u = f () in 0) with\n  return x -> x\n  z s k -> stringByteLength s + k ()\nf : {a : Type} -> (r : [] Rep a) -> (x : [] a) -> () -> () ! Z String\nf RS x u =\n  "+"\n  ".join("let _ = z x in" for _ in range(k))+"\n  ()\nf RI x u = ()\n(rn (f RS \"ab\"), rn (f RI 1))\n"
W=[(lam,(20,60,120)),(cas,(20,80,200)),(casr,(20,60,120)),(casp,(20,80,160)),(han,(5,15,30)),(gen,(5,15,40)),(anyc,(5,15,40)),(thr,(50,400,1500))]
only=sys.argv[1:]
for fn,ks in W:
    if only and fn.__name__ not in only: continue
    for k in ks:
        p=f"sc/n{fn.__name__}{k}.idl"; open(p,"w",newline="\n").write(fn(k)); o=[]
        for nm,x,a in (("new",h.R+"/tnew/release/idyllic",["--ascii","--cut",p]),("prev",h.R+"/tnew/release/idyllic",["--ascii","--cut",p]),("mas",h.R+"/tmas/release/idyllic",["--ascii","--cut",p]),("fnew",h.FRONT,["cut","--prelude",h.PRE,p]),("fmas",MF,["cut","--prelude",h.PRE.replace("/new/","/mas/"),p])):
            t=time.time(); r=h.run([x]+a,120,dict(h.env,IDYLL_MEADOW="none")); s=r[1]+r[2]
            o.append(f"{nm} {time.time()-t:.1f}s {len(s)//1000}K {'TIMEOUT' if r[0]==-999 else 'cut' if 'def ' in r[1] else 'ERR '+s[:150].replace(chr(10),' ')}")
        print(fn.__name__,k," | ".join(o),flush=True)
