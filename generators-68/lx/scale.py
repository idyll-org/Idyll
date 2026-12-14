import h,time,sys,os
PRE='''
Of : Bool -> Type
Of True = Int
Of False = String
pick : (b : Bool) -> Of b
pick True = 3
pick False = "no"
get : (b : Bool) -> Of b -> Int
get True n = n + 1
get False s = 7
len : {a : Type} -> List a -> Int
len Nil = 0
len (x :: xs) = 1 + len xs
two : {a : Type} -> Int -> a -> Int
two n x = n
add3 : {a b c : Type} -> a -> b -> c -> Int -> Int
add3 x y z n = n
t : (n : [] Int) -> Int ! Console
t n = let u = putStr "." in n
tp : (b : Bool) -> (n : [] Int) -> Of b ! Console
tp True n = t n
tp False n = let u = t n in "s"
idf : {a : Type} -> a -> a
idf x = x
'''
H="f : (b : [] Bool) -> (n : [] Int) -> (x : [] Of b) -> Int ! Console\nf b n x = "
def nest(k): # nested to the right: each after an effect
    s="t 1"
    for i in range(k): s=f"two (t {i}) (idf (tp (10 / n == {i%7}) ({s})))"
    return H+s
def nestl(k):
    s="t 1"
    for i in range(k): s=f"add3 (t {i}) (tp (10 / n == {i%7}) 1) (tp b 2) ({s})"
    return H+s
def lets(k): return H+"\n  "+"\n  ".join(f"let y{i} = idf (tp (n == {i}) {i}) in" for i in range(k))+"\n  get b x"
def locs(k): # local recursive functions inside arguments
    s="0"
    for i in range(k): s=f"two (t 1) (let {{ g{i} : Int -> Of (n == {i}); g{i} w = if w <= 0 then pick (n == {i}) else g{i} (w - 1) }} in idf (g{i} ({s})))"
    return H+s
def locs2(k): # siblings that use each other
    return H+"\n  let "+"\n      ".join(f"g{i} : Int -> Int\n      g{i} w = if w <= 0 then get b x else {'g%d (w - 1)'%(i-1) if i else '1'}" for i in range(k))+f"\n  in two (t 1) (tp (n == 2) (g{k-1} 3)) + g{k-1} 4"
def cases(k): # alternatives
    return "data K = "+" | ".join(f"K{i}" for i in range(k))+" | L Int\nuse K.*\nV : K -> Type\n"+"\n".join(f"V K{i} = {'Int' if i%2 else 'String'}" for i in range(k))+"\nV (L n) = Of (n == 1)\nq : (k : [] K) -> (x : [] V k) -> Int\nq K0 x = 1\nq k x = go 3\n  where go : Int -> Int\n        go i = if i <= 0 then len (x :: Nil) else go (i - 1)\n"+H+"q K1 3 + q (L 1) 4"
def clauses(k):
    return "effect Q where\n"+"\n".join(f"  o{i} : {{a : Type}} -> a -> a" for i in range(k))+"\n"+H+"handle "+" + ".join(f"len (o{i} x :: Nil)" for i in range(k))+" with\n  return r -> r\n"+"\n".join(f"  o{i} y k -> let z = idf y in k (idf z)" for i in range(k))
def pairs(k): # let-bound functions, each giving the one before
    return H+"\n  let h0 = \\(y : [] Of b) -> get b y in\n  "+"\n  ".join(f"let h{i} = \\(y : [] Of b) -> h{i-1} y + 1 in" for i in range(1,k))+f"\n  h{k-1} x"
def plain(k): return H+"\n  "+"\n  ".join(f"let y{i} = idf (two (t {i}) ({i} :: Nil)) in" for i in range(k))+"\n  get b x"
def samety(k): return H+"\n  "+"\n  ".join(f"let y{i} = idf (tp (n == 2) {i}) in" for i in range(k))+"\n  get b x"
def ofb(k): return H+"\n  "+"\n  ".join(f"let y{i} = idf x in" for i in range(k))+"\n  get b x"
W=[(plain,(50,300)),(samety,(50,300)),(ofb,(50,300)),(nest,(30,40,80,100)),(nestl,(5,20,60)),(lets,(20,100,300)),(locs,(3,8,16)),(locs2,(5,20,60)),(cases,(5,20,60)),(clauses,(5,20)),(pairs,(6,20))]
os.makedirs("sc",exist_ok=True)
only=sys.argv[1:] 
for fn,ks in W:
    if only and fn.__name__ not in only: continue
    for k in ks:
        p=f"sc/{fn.__name__}{k}.idl"; open(p,"w",newline="\n").write(PRE+fn(k)+"\n\nf True 2 3 + f False 5 \"no\"\n"); o=[]
        for nm,x,a in (("new",h.R+"/tnew/release/idyllic",["--ascii","--cut",p]),("mas",h.R+"/tmas/release/idyllic",["--ascii","--cut",p]),("fnew",h.FRONT,["cut","--prelude",h.PRE,p])):
            t=time.time(); r=h.run([x]+a,100,dict(h.env,IDYLL_MEADOW="none")); s=r[1]+r[2]
            o.append(f"{nm} {time.time()-t:.1f}s {s.count(chr(10))//100/10}k {'TIMEOUT' if r[0]==-999 else 'cut' if 'def ' in r[1] else 'ERR '+s[:150].replace(chr(10),' ')}")
        print(fn.__name__,k," | ".join(o),flush=True)
