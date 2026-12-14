# fz3.py SEED N [front]: random groups mixing functions, instances, record-makers, local recursions, things thrown away,
# and @terminating, each run here too, strictly, with a limit: what the checker takes to end must
import random,sys,os,re,threading
sys.setrecursionlimit(60000); threading.stack_size(200*1024*1024)
exec(open('p.py',encoding='utf8').read().split('if __name__')[0])
from collections import Counter
PRE='''data Nat = Z | S Nat
use Nat.*
data P a = P a
trait Mm (a : Type) where
  mm : Nat -> Nat
  lo : Nat
od : Nat -> Nat
od Z = Z
od (S Z) = S Z
od (S (S n)) = od n
db : Nat -> Nat
db Z = Z
db (S n) = S (S (db n))
it : (Nat -> Nat) -> Nat -> Nat
it h Z = Z
it h (S n) = h (it h n)
dr : (Nat -> Nat) -> Nat -> Nat
dr h Z = Z
dr h (S n) = let u = h n in dr h n
no : (Nat -> Nat) -> Nat -> Nat
no h n = n
ap : (Nat -> Nat) -> Nat -> Nat
ap h n = h n
ud : (d : [] Mm Int) -> Nat -> Nat
ud d n = mm {Int} @{d} n
ld : (d : [] Mm Int) -> Nat -> Nat
ld d n = lo {Int} @{d}
gi : {a : Type} -> (a -> Nat) -> List a -> Nat
gi h Nil = Z
gi h (x :: xs) = case h x of { Z -> gi h xs; S k -> S (gi h xs) }
co : (Nat -> Nat) -> (Nat -> Nat) -> Nat -> Nat
co f g = \\x -> f (g x)
tw : (Nat -> Nat) -> Nat -> Nat
tw f = \\x -> f (f x)
di : (Nat -> Nat) -> (Nat -> Nat) -> Nat -> Nat
di f g = \\x -> let u = f x in g x
wr : (Nat -> Nat) -> Nat -> Nat
wr g = \\x -> g x
data B = B (Nat -> Nat)
ru : B -> Nat -> Nat
ru (B.B f) x = f x
bi : B -> (Nat -> B) -> B
bi p k = B.B (\\x -> ru (k (ru p x)) x)
trait Dv (a : Type) where
  dv : Nat -> Nat -> Nat ! Div
wm : (h : [] Nat -> Nat) -> Mm Int
wm h = Mm { mm = \\n -> h n, lo = Z }
'''
class Out(Exception): pass
class Ev:
    def __init__(s,n): s.n=n
    def t(s):
        s.n-=1
        if s.n<0: raise Out()
def gen(r):
    cnt=[0]
    def new(p): cnt[0]+=1; return p+str(cnt[0])
    comb=r.random()<.5; dvs=r.random()<.25; S={}; focus=r.random()<.65   # runtime state: E, globals
    tick=lambda: S['E'].t()
    nf=r.choice([1,2,2,3]); ni=r.choice([0,1,1,2]); nk=r.choice([0,1,1,2]); np_=r.choice([0,0,1])
    fs=['f%d'%i for i in range(nf)]; tiny=focus and r.random()<.7
    if tiny: nf,nk,np_=1,r.choice([1,1,2]),0; ni=r.choice([0,0,1])
    gs=['g0'] if r.random()<.4 and not tiny else []; insts=['i%d'%i for i in range(ni)]; mks=['k%d'%i for i in range(nk)]; ps=['p%d'%i for i in range(np_)]
    def par(t): return t if re.fullmatch(r'[\w#]+',t) or t[0]=='(' else '('+t+')'
    def nat(env,d):
        vs=[v for v,k,s in env if k=='n']; sm=[v for v,k,s in env if k=='n' and s]; c=r.random()
        if focus and d>0 and r.random()<.45:
            # what is given a maker, called in it; a maker's method; something named and thrown away
            w=r.random(); hs=[v for v,k,s in env if k=='f']; b=nat(env,0)
            if hs and w<.5: v=r.choice(hs); return ('(%s %s)'%(v,b[0]),lambda e:e[v](b[1](e)))
            if (mks or insts) and w<.8:
                a=dic(env,d)
                def ev(e): dd=a[1](e); return dd['mm'](b[1](e))
                return ('(mm {Int} @{%s} %s)'%(a[0],b[0]),ev)
            u=new('u'); a=fun(env,0); bb=nat(env,d-1)
            return ('(let %s = %s in %s)'%(u,a[0],bb[0]),lambda e:(a[1](e),bb[1](e))[1])
        if d<=0 or c<.22:
            if sm and r.random()<.7: v=r.choice(sm)
            elif vs and r.random()<.85: v=r.choice(vs)
            else: return ('Z',lambda e:0)
            return (v,lambda e:e[v])
        if dvs and r.random()<.15:
            a=nat(env,0); b=nat(env,d-1); u=new('u')
            def ev(e): S['G']['j0'](a[1](e)); return b[1](e)
            return ('(let %s = dv {Int} @{j0} %s in %s)'%(u,a[0],b[0]),ev)
        if c<.26: a=nat(env,d-1); return ('(S %s)'%a[0],lambda e:a[1](e)+1)
        if c<.40:
            a=nat(env,0); k=new('q'); x=nat(env,d-1); y=nat(env+[(k,'n',True)],d-1)
            def ev(e):
                v=a[1](e)
                return x[1](e) if v==0 else y[1]({**e,k:v-1})
            return ('(case %s of { Z -> %s; S %s -> %s })'%(a[0],x[0],k,y[0]),ev)
        if c<.50:
            u=new('u'); a=nat(env,d-1); b=nat(env+[(u,'n',False)],d-1)
            return ('(let %s = %s in %s)'%(u,a[0],b[0]),lambda e:b[1]({**e,u:a[1](e)}))
        if c<.55:
            u=new('w'); a=fun(env,d-1); b=nat(env+[(u,'f',False)],d-1)
            return ('(let %s = %s in %s)'%(u,a[0],b[0]),lambda e:b[1]({**e,u:a[1](e)}))
        if c<.60 and (insts or mks or any(k=='d' for _,k,_ in env)):
            u=new('v'); a=dic(env,d-1); b=nat(env+[(u,'d',False)],d-1)
            return ('(let %s = %s in %s)'%(u,a[0],b[0]),lambda e:b[1]({**e,u:a[1](e)}))
        if c<.66:
            g=new('go'); j=new('j'); k=new('q'); en=env+[(g,'f',False)]
            x=nat(en,d-1); y=nat(en+[(k,'n',True)],d-1); b=nat(en,d-1)
            def ev(e):
                e2=dict(e)
                def go(n):
                    tick()
                    return x[1]({**e2,j:n}) if n==0 else y[1]({**e2,j:n,k:n-1})
                e2[g]=go; return b[1](e2)
            return ('(let %s : Nat -> Nat = \\%s -> case %s of { Z -> %s; S %s -> %s } in %s)'%(g,j,j,x[0],k,y[0],b[0]),ev)
        if c<.76:
            h=r.choice(['it','dr','no','ap','gi']); a=fun(env,d-1); b=nat(env,0 if r.random()<.7 else d-1)
            if h=='gi':
                b2=nat(env,0)
                def ev(e):
                    k=a[1](e); xs=[b[1](e),b2[1](e)]; t=0
                    for x in xs: t+=1 if k(x) else 0
                    return t
                return ('(gi %s (%s :: %s :: Nil))'%(par(a[0]),b[0],b2[0]),ev)
            def ev(e):
                k=a[1](e); n=b[1](e); tick()
                if h=='no': return n
                if h=='ap': return k(n)
                if h=='it':
                    v=0
                    for _ in range(n): tick(); v=k(v)
                    return v
                for i in range(n-1,-1,-1): tick(); k(i)
                return 0
            return ('(%s %s %s)'%(h,par(a[0]),b[0]),ev)
        if c<.90 and (insts or mks):
            a=dic(env,d-1); b=nat(env,0 if r.random()<.75 else d-1); w=r.random()
            if w<.62:
                def ev(e): dd=a[1](e); return dd['mm'](b[1](e))
                return ('(mm {Int} @{%s} %s)'%(a[0],b[0]),ev)
            if w<.75:
                return ('(lo {Int} @{%s})'%a[0],lambda e:a[1](e)['lo'])
            if w<.9 or not ps:
                h=r.choice(['ud','ld'])
                def ev(e):
                    dd=a[1](e); n=b[1](e); return dd['mm'](n) if h=='ud' else dd['lo']
                return ('(%s %s %s)'%(h,par(a[0]),b[0]),ev)
        if c<.90 and ps:
            a=dic(env,d-1); b=nat(env,0); p=r.choice(ps)
            def ev(e): dd=S['G'][p](a[1](e)); return dd['mm'](b[1](e))
            return ('(mm {P Int} @{%s @{%s}} %s)'%(p,a[0],b[0]),ev)
        a=fun(env,d-1); b=nat(env,0 if r.random()<.75 else d-1)
        def ev(e): k=a[1](e); return k(b[1](e))
        return ('(%s %s)'%(par(a[0]),b[0]),ev)
    def fun(env,d):
        vs=[v for v,k,s in env if k=='f']; c=r.random()
        if vs and c<.3: v=r.choice(vs); return (v,lambda e:e[v])
        if c<.55 or d<=0:
            if gs and r.random()<.3:
                a=nat(env,max(d-1,0))
                def ev(e): v=a[1](e); return lambda n:S['G']['g0'](v,n)
                return ('(g0 %s)'%a[0],ev)
            q=r.choice(fs); return (q,lambda e:S['G'][q])
        if comb and d>0 and r.random()<.55:
            w=r.random(); n=r.choice([1,1,2,2,3,4,6,8]) if d>1 else 1
            if w<.2:
                f=fun(env,d-1); t=f
                for _ in range(min(n,5)):
                    t=('(wr %s)'%par(t[0]),(lambda t:lambda e:(lambda k:lambda x:(tick(),k(x))[1])(t[1](e)))(t))
                return t
            if w<.35:
                f=fun(env,d-1)
                def ev(e):
                    k=f[1](e); return lambda x:(tick(),k(k(x)))[1]
                return ('(tw %s)'%par(f[0]),ev)
            if w<.75:
                op=r.choice(['co','di']); fs_=[fun(env,d-1 if i==0 else 0) for i in range(n+1)]; t=fs_[-1]
                for f in reversed(fs_[:-1]):
                    def mk(f,t,op):
                        def ev(e):
                            a=f[1](e); b=t[1](e)
                            if op=='co': return lambda x:(tick(),a(b(x)))[1]
                            return lambda x:(tick(),a(x),b(x))[2]
                        return ev
                    t=('(%s %s %s)'%(op,par(f[0]),par(t[0])),mk(f,t,op))
                return t
            # binds, each in the next
            def chain(env,k):
                if k==0:
                    f=fun(env,d-1); return ('(B.B %s)'%par(f[0]),f[1])
                p=fun(env,0); v=new('r'); rest=chain(env+[(v,'n',False)],k-1)
                def ev(e):
                    a=p[1](e)
                    def go(x):
                        tick(); y=a(x); return rest[1]({**e,v:y})(x)
                    return go
                return ('(bi (B.B %s) (\\(%s : Nat) -> %s))'%(par(p[0]),v,rest[0]),ev)
            c_=chain(env,n); return ('(ru %s)'%c_[0],c_[1])
        if c<.68 and (insts or mks):
            a=dic(env,d-1); return ('(mm {Int} @{%s})'%a[0],lambda e:a[1](e)['mm'])
        x=new('x'); b=nat(env+[(x,'n',False)],d-1)
        return ('(\\(%s : Nat) -> %s)'%(x,b[0]),lambda e:(lambda n:b[1]({**e,x:n})))
    def dic(env,d):
        vs=[v for v,k,s in env if k=='d']; c=r.random()
        if vs and c<.35: v=r.choice(vs); return (v,lambda e:e[v])
        if insts and (c<.55 or d<=0): i=r.choice(insts); return (i,lambda e:S['G'][i]())
        if mks and d>0:
            m=r.choice(mks); a=fun(env,d-1); b=dic(env,d-1)
            def ev(e): k=a[1](e); dd=b[1](e); return S['G'][m](k,dd)
            return ('(%s %s %s)'%(m,par(a[0]),par(b[0])),ev)
        a=fun(env,d-1) if d>0 else (fs[0],lambda e:S['G'][fs[0]])
        return ('(wm %s)'%par(a[0]),lambda e:{'mm':a[1](e),'lo':0})
    D=r.choice([1,2,2]) if tiny else r.choice([2,3,3,4]); items=[]; defs={}
    def eqs(name,env,indent,first=''):
        a=nat(env,D-1); b=nat(env+[('a','n',True)],D)
        return '%s%s%s Z = %s\n%s%s%s (S a) = %s\n'%(indent,name,first,a[0],indent,name,first,b[0]),(lambda e,n:(tick(),a[1](e) if n==0 else b[1]({**e,'a':n-1}))[1])
    def small(env): return nat(env,1) if r.random()<.35 else ('Z',lambda e:0)
    mm_=r.random()<.2
    if mm_: fs[:]=['f0','f1']; insts[:]=[]; mks[:]=[]; ps[:]=[]; gs[:]=[]; D=3
    if dvs:
        b_=nat([('p','n',False)],2)
        items.append(('j0','instance j0 : Dv Int where\n  dv p = let u = %s in \\y -> y\n'%b_[0])); defs['j0']=(lambda b_:lambda p:(tick(),b_[1]({'p':p}))[1])(b_)
    lg_=None if mm_ or r.random()>.35 else r.choice(fs)
    for f in fs:
        if f==lg_:
            # a local recursion with a function that is around it, or that it is given
            F0=fun([('n','n',False)],r.choice([0,1,2])); given=r.random()<.5
            en=[('n','n',False),('w','f',False)]+([] if given else [('go','f',False)])
            X=nat(en,r.choice([1,2])); Y=nat(en+[('k','n',True)],r.choice([1,2]))
            if given:
                items.append((f,'%s : Nat -> Nat\n%s n = go %s n\n  where\n    go : (w : [] Nat -> Nat) -> Nat -> Nat\n    go w Z = %s\n    go w (S k) = (let z = %s in go w k)\n'%(f,f,par(F0[0]),X[0],Y[0])))
            else:
                items.append((f,'%s : Nat -> Nat\n%s n =\n  let w = %s\n      go : Nat -> Nat\n      go Z = %s\n      go (S k) = %s\n   in go n\n'%(f,f,F0[0] if F0[0][0]=='(' or True else '',X[0],Y[0])))
            def fl(n,F0=F0,X=X,Y=Y,given=given):
                tick(); e={'n':n}; w=F0[1](e); e['w']=w
                def go(j):
                    tick()
                    if j==0: return X[1](e)
                    y=Y[1]({**e,'k':j-1}); return go(j-1) if given else y
                e['go']=go; return go(n)
            defs[f]=fl; continue
        if mm_ and f=='f0':
            items.append((f,'f0 : Nat -> Nat\nf0 n = case od (db n) of { Z -> n; S q -> f1 n }\n')); defs[f]=lambda n:n; continue
        if mm_:
            en=[('n','n',False),('go','f',False)]; X=nat(en,2); Y=nat(en+[('k','n',True)],2)
            items.append((f,'f1 : Nat -> Nat\nf1 n = go n\n  where\n    go : Nat -> Nat\n    go Z = %s\n    go (S k) = %s\n'%(X[0],Y[0])))
            def f1(n,X=X,Y=Y):
                tick(); e={'n':n}
                def go(j): tick(); return X[1](e) if j==0 else Y[1]({**e,'k':j-1})
                e['go']=go; return go(n)
            defs[f]=f1; continue
        t,ev=eqs(f,[],''); items.append((f,'%s : Nat -> Nat\n%s'%(f,t))); defs[f]=(lambda ev:lambda n:ev({},n))(ev)
    for g in gs:
        t,ev=eqs(g,[('p','n',False)],'',' p'); items.append((g,'%s : Nat -> Nat -> Nat\n%s'%(g,t))); defs[g]=(lambda ev:lambda p,n:ev({'p':p},n))(ev)
    for i in insts:
        t,ev=eqs('mm',[],'  '); l=small([]); memo=new('memo')
        items.append((i,'instance %s : Mm Int where\n%s  lo = %s\n'%(i,t,l[0])))
        def mk(ev,l,memo):
            def go():
                m=S['M']
                if memo not in m: m[memo]='busy'; m[memo]={'lo':l[1]({}),'mm':lambda n:ev({},n)}
                if m[memo]=='busy': raise Out()
                return m[memo]
            return go
        defs[i]=mk(ev,l,memo)
    for m in mks:
        env=[('h','f',False),('d','d',False)]; n=new('n'); a=nat(env+[(n,'n',False)],D); l=small(env)
        items.append((m,'%s : (h : [] Nat -> Nat) -> (d : [] Mm Int) -> Mm Int\n%s h d = Mm { mm = \\%s -> %s, lo = %s }\n'%(m,m,n,a[0],l[0])))
        def mk(a,l,n):
            def go(h,d):
                tick(); e={'h':h,'d':d}; return {'lo':l[1](e),'mm':lambda v:(tick(),a[1]({**e,n:v}))[1]}
            return go
        defs[m]=mk(a,l,n)
    for p in ps:
        env=[]; t,ev=eqs('mm',[],'  '); 
        # its own dictionary, by the search
        body=nat([('a','n',True)],1); t='  mm Z = %s\n  mm (S a) = (mm {b} %s)\n'%(nat([],1)[0] if False else 'Z',body[0])
        items.append((p,'instance %s : Mm b => Mm (P b) where\n%s  lo = Z\n'%(p,t)))
        defs[p]=(lambda body:lambda d:{'lo':0,'mm':lambda v:(tick(),0 if v==0 else d['mm'](body[1]({'a':v-1})))[1]})(body)
    marked=set()
    if r.random()<.35: marked=set(x for x,_ in items if r.random()<.34)
    if mm_: marked={'f0'}
    src=PRE+''.join(('@terminating\n' if x in marked else '')+t for x,t in items)+'1\n'
    S['G']=defs
    def ends(x):
        S['E']=Ev(25000); S['M']={}
        idf=lambda n:n; idd={'mm':idf,'lo':0}
        try:
            if x in fs:
                for n in range(4): defs[x](n)
            elif x in gs:
                for p in range(3):
                    for n in range(4): defs[x](p,n)
            elif x in insts:
                for n in range(4): defs[x]()['mm'](n)
            elif x=='j0':
                for n in range(4): defs[x](n)
            elif x in mks:
                for n in range(4): defs[x](idf,idd)['mm'](n)
            else:
                for n in range(4): defs[x](idd)['mm'](n)
        except (Out,RecursionError): return False
        return True
    def sound():
        if not all(ends(x) for x in marked): return None   # (what was vouched for is not so)
        return all(ends(x) for x,_ in items if x not in marked)
    return src,sound
def main():
    seed,n=int(sys.argv[1]),int(sys.argv[2]); r=random.Random(seed); os.makedirs('fzd5',exist_ok=True); L=[]
    for i in range(n):
        src,sound=gen(r); fn=os.path.abspath('fzd5/s%d_%d.idl'%(seed,i)); open(fn,'w',newline='\n').write(src); L.append((fn,sound))
    with T(2) as ex: R=list(ex.map(lambda x:run([N,'--ascii',x[0]],40),L))
    c=Counter(); res={}
    for (fn,sound),o in zip(L,R):
        es=errs(o); v='TIMEOUT' if o=='TIMEOUT' else 'CRASH' if 'overflowed' in o or 'panicked' in o else 'ok' if not rej(es) else 'REJ' if all('may not terminate' in x or 'Warning' in x for x in es) else 'ILL'
        s=sound(); c[(v,{True:'ends',False:'loops',None:'marked wrong'}[s])]+=1; res[fn]=v
        if v=='ok' and s is False: print('UNSOUND',fn)
        if v in('TIMEOUT','CRASH'): print(v,fn)
        if v=='ILL' and c['shown']<3: c['shown']+=1; print('ILL',fn,[x for x in es if 'may not' not in x][:2])
    print(seed,dict(c))
    if len(sys.argv)>3:
        m=front('messages',[f for f,_ in L],NF); d=0
        for f,_ in L:
            fm=[l for l in m[os.path.basename(f)].split('\n') if 'may not terminate' in l]; other='CRASH' in m[os.path.basename(f)]
            a=sorted(x.split(': ',1)[1] for x in errs(open(f+'.o').read()) ) if False else None
            fv='CRASH' if other else 'REJ' if fm else 'ok'
            if fv!=res[f] and res[f]!='ILL': d+=1; print('DIFFER',f,res[f],fv,fm[:2])
        print('front differs on',d)
t=threading.Thread(target=main); t.start(); t.join()
