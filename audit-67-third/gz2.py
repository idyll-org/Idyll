# gz2.py SEED N : loops on Ints, judged exactly in a 6-bit word, against the checkers
import random,sys,os,re,itertools
sys.path.insert(0,'/home/audit67c'); import h
from concurrent.futures import ThreadPoolExecutor as T
MX,MN=31,-32
def wr(x): return (x+32)%64-32
PRE='''below : Int -> Int -> Bool
below a b = a < b
nt : Bool -> Bool
nt b = if b then False else True
ap : (Int -> Int) -> Int -> Int
ap k i = k i
chk : Int -> Int -> (Int -> Int) -> Int
chk i n k = if i < n then k i else 0
chj : Int -> Int -> (Int -> Int) -> Int
chj i n k = if i < n then 0 else k i
iter : Nat2 -> (Int -> Int) -> Int -> Int
iter Nat2.Z k i = i
iter (Nat2.S m) k i = let u = k i in iter m k i
data Nat2 = Z | S Nat2
'''
def gen(r):
    nf=r.choice([1,1,2]); ars=[r.choice([1,2,2,3]) for _ in range(nf)]; cnt=[0]
    def new(p): cnt[0]+=1; return p+str(cnt[0])
    def const():
        w=r.random()
        if w<.6: k=r.randrange(0,5); return (str(k),k)
        if w<.85: k=r.randrange(0,3); return (str(9223372036854775807-k),MX-k)
        k=r.randrange(0,3); return ('(0 - %d)'%(9223372036854775807-k),MN+1+k)
    def atom(env):
        if r.random()<.72: v=r.choice(env); return (v,lambda e,v=v:e[v])
        t,k=const(); return (t,lambda e,k=k:k)
    def step(env):
        w=r.random(); a=r.choice(env)
        if w<.3: return (a,lambda e,a=a:e[a])
        if w<.36: t,k=const(); return (t,lambda e,k=k:k)
        k=r.choice([1,1,1,1,1,2,2,3]); t=str(k)
        if w<.40: t,k=const()
        if r.random()<.5: return ('(%s + %s)'%(a,t) if r.random()<.85 else '(%s + %s)'%(t,a),lambda e,a=a,k=k:wr(e[a]+k))
        return ('(%s - %s)'%(a,t),lambda e,a=a,k=k:wr(e[a]-k))
    def test(env,d):
        w=r.random()
        if d>0 and w<.12: a=test(env,d-1); b=test(env,d-1); return ('(%s and %s)'%(a[0],b[0]),lambda e:a[1](e) and b[1](e))
        if d>0 and w<.22: a=test(env,d-1); b=test(env,d-1); return ('(%s or %s)'%(a[0],b[0]),lambda e:a[1](e) or b[1](e))
        if d>0 and w<.30: a=test(env,d-1); return ('(nt %s)'%a[0],lambda e:not a[1](e))
        if d>0 and w<.36: a=test(env,d-1); b=test(env,d-1); c=test(env,d-1); return ('(if %s then %s else %s)'%(a[0],b[0],c[0]),lambda e:b[1](e) if a[1](e) else c[1](e))
        a=atom(env); b=atom(env)
        if r.random()<.08: b=step(env)
        o=r.choice(['<','<','<','<=','>','>','>=','==','!=','B'])
        f={'<':lambda x,y:x<y,'<=':lambda x,y:x<=y,'>':lambda x,y:x>y,'>=':lambda x,y:x>=y,'==':lambda x,y:x==y,'!=':lambda x,y:x!=y,'B':lambda x,y:x<y}[o]
        s='(below %s %s)'%(a[0],b[0]) if o=='B' else '(%s %s %s)'%(a[0],o,b[0])
        return (s,lambda e:f(a[1](e),b[1](e)))
    # an expression: (text, ev(env dict, locals, out) -> value), out collects calls
    def call(env):
        i=r.randrange(nf); a=[step(env) for _ in range(ars[i])]
        if r.random()<.5:
            vs=env; a=[ (step(env) if r.random()<.5 else (vs[j%len(vs)],lambda e,v=vs[j%len(vs)]:e[v])) for j in range(ars[i])]
        def ev(e,o): o.append((i,tuple(x[1](e) for x in a))); return 0
        return ('(f%d %s)'%(i,' '.join(x[0] for x in a)),ev)
    def ex(env,d):
        w=r.random()
        if d<=0 or w<.1: return ('0',lambda e,o:0) if r.random()<.35 else call(env)
        if w<.55:
            t=test(env,2 if r.random()<.4 else 0); a=ex(env,d-1); b=ex(env,d-1)
            if r.random()<.15:
                v=new('b'); return ('(let %s = %s in if %s then %s else %s)'%(v,t[0],v,a[0],b[0]),lambda e,o:a[1](e,o) if t[1](e) else b[1](e,o))
            return ('(if %s then %s else %s)'%(t[0],a[0],b[0]),lambda e,o:a[1](e,o) if t[1](e) else b[1](e,o))
        if w<.65:
            v=new('v'); a=step(env); b=ex(env+[v],d-1); return ('(let %s = %s in %s)'%(v,a[0],b[0]),lambda e,o:b[1]({**e,v:a[1](e)},o))
        if w<.72:
            v=new('u'); a=call(env); b=ex(env,d-1); return ('(let %s = %s in %s)'%(v,a[0],b[0]),lambda e,o:(a[1](e,o),b[1](e,o))[1])
        v=new('j'); b=ex(env+[v],d-1); a=step(env)
        if w<.79: return ('(ap (\\%s -> %s) %s)'%(v,b[0],a[0]),lambda e,o:b[1]({**e,v:a[1](e)},o))
        if w<.90:
            n=atom(env); s=r.random()<.6
            def ev(e,o):
                i=a[1](e); t=i<n[1](e)
                if t==s: return b[1]({**e,v:i},o)
                return 0
            return ('(%s %s %s (\\%s -> %s))'%('chk' if s else 'chj',a[0],n[0],v,b[0]),ev)
        if w<.95:
            k=r.randrange(0,3); kt='Nat2.Z'
            for _ in range(k): kt='(Nat2.S %s)'%kt
            def ev(e,o):
                i=a[1](e)
                for _ in range(k): b[1]({**e,v:i},o)
                return i
            return ('(iter %s (\\%s -> %s) %s)'%(kt,v,b[0],a[0]),ev)
        g=new('g'); return ('(let %s : Int -> Int = \\%s -> %s in %s %s)'%(g,v,b[0],g,a[0]),lambda e,o:b[1]({**e,v:a[1](e)},o))
    fs=[]; s=PRE
    for i in range(nf):
        ps=['i%d'%j for j in range(ars[i])]; b=ex(ps,r.choice([2,3,3,4])); fs.append((ps,b))
        s+='f%d : %sInt\nf%d %s = %s\n'%(i,'Int -> '*ars[i],i,' '.join(ps),b[0])
    def loops():
        # any cycle in the graph of states
        small=lambda n: range(MN,MX+1) if n<3 else [MN,MN+1,MN+2,MN+3,-9,-4,-2,-1,0,1,2,3,4,5,6,9,14,MX-3,MX-2,MX-1,MX]
        col={}
        def succ(st):
            o=[]; i,a=st; ps,b=fs[i]; b[1](dict(zip(ps,a)),o); return o
        for i in range(nf):
            for a in itertools.product(small(ars[i]),repeat=ars[i]):
                st=(i,a)
                if st in col: continue
                stack=[(st,iter(succ(st)))]; col[st]=1
                while stack:
                    s0,it=stack[-1]
                    for t in it:
                        c=col.get(t)
                        if c==1: return t
                        if c is None:
                            col[t]=1; stack.append((t,iter(succ(t)))); break
                    else: col[s0]=2; stack.pop()
                if len(col)>400000: return None
        return None
    return s,loops
def main():
    seed,n=int(sys.argv[1]),int(sys.argv[2]); r=random.Random(seed); d='/home/audit67c/gz2/s%d'%seed; os.makedirs(d,exist_ok=True); P=[]
    for k in range(n):
        s,l=gen(random.Random(seed*100003+k)); f='%s/p%d.idl'%(d,k); open(f,'w').write(s); P.append((f,l))
    with T(10) as ex: rn=list(ex.map(lambda p:h.rust('n',p[0]),P)); fn=list(ex.map(lambda p:h.front('n',p[0]),P)) if len(sys.argv)>3 else None
    from collections import Counter; C=Counter()
    for k,((f,l),(st,e,o)) in enumerate(zip(P,rn)):
        other=[x for x in e if 'terminate' not in x and not x.startswith('Warning')]
        if other or st not in('ok','REJ'): C['odd']+=1; print('ODD',f,st,(other or [o[-200:]])[:2]); continue
        if fn and fn[k][0]!=st: print('DIFFER',f,st,fn[k][0],fn[k][1][:2]); C['differ']+=1
        x=l()
        C[(st,'loops' if x else 'ends')]+=1
        if st=='ok' and x: print('UNSOUND',f,x)
    print(seed,dict(C))
main()
