# ptf.py SEED N [front]: types with plain lets, recursions and functions of types in them, the type being declared hidden
# in those: one that has it to the left of an arrow, however it is got to, must be refused
import random,sys,os,re
exec(open('p.py',encoding='utf8').read().split('if __name__')[0])
from collections import Counter
def gen(r):
    cnt=[0]
    def new(p): cnt[0]+=1; return p+str(cnt[0])
    # a type: (text, neg, pos): whether Bad is in it to the left of an arrow, and at all. env: names
    def ty(env,d):
        c=r.random()
        if d<=0 or c<.22:
            ns=[(n,v) for n,v in env]
            if ns and r.random()<.75:
                n,v=r.choice(ns)
                if v[0]=='t': return (n,)+v[1:]
                if v[0]=='f':
                    z,s=v[1],v[2]; w=r.random()
                    if w<.25: return ('(%s Z)'%n,)+z
                    if w<.45: return ('(%s (S Z))'%n,)+s
                    k=new('n'); return ('((%s : Nat) -> %s %s)'%(k,n,k),z[0] or s[0],z[1] or s[1])
                if v[0]=='g':
                    a=ty([],1); body=v[1](a); return ('(%s %s)'%(n,a[0]),)+body
            return ('Nat',False,False) if r.random()<.6 else ('Bad',False,True)
        if c<.5:
            a=ty(env,d-1); b=ty(env,d-1); return ('(%s -> %s)'%(a[0],b[0]),a[1] or a[2] or b[1],a[2] or b[2])
        if c<.68:
            n=new('b'); a=ty(env,d-1); b=ty(env+[(n,('t',a[1],a[2]))],d-1); return ('(let %s = %s in %s)'%(n,a[0],b[0]),b[1],b[2])
        if c<.9:
            f=new('f'); z=ty(env,d-1); s=ty(env,d-1); b=ty(env+[(f,('f',(z[1],z[2]),(s[1],s[2])))],d-1)
            return ('(let { %s : Nat -> Type; %s Z = %s; %s (S m) = %s } in %s)'%(f,f,z[0],f,s[0],b[0]),b[1],b[2])
        g=new('g'); left=r.random()<.5; t=ty(env,d-1)
        def app(a): return (a[1] or a[2] or t[1],a[2] or t[2]) if left else (t[1] or t[2] or a[1],a[2] or t[2])
        b=ty(env+[(g,('g',app))],d-1)
        return ('(let { %s : Type -> Type; %s a = %s } in %s)'%(g,g,('a -> %s'%t[0]) if left else ('%s -> a'%t[0]),b[0]),b[1],b[2])
    t=ty([],r.choice([3,4,5])); form=r.random()
    pre='data Nat = Z | S Nat\nuse Nat.*\n'
    if form<.5: return pre+'data Bad = MkBad (%s)\n1\n'%t[0],t[1]
    if form<.75: return pre+'data Bad : Type where\n  MkBad : %s -> Bad\n1\n'%t[0],t[1]
    return pre+'data Bad = MkBad Oth\ndata Oth = MkOth (%s)\n1\n'%t[0],t[1]
seed,n=int(sys.argv[1]),int(sys.argv[2]); r=random.Random(seed); os.makedirs('fzt',exist_ok=True); L=[]
for i in range(n):
    src,neg=gen(r); fn=os.path.abspath('fzt/s%d_%d.idl'%(seed,i)); open(fn,'w',newline='\n').write(src); L.append((fn,neg))
with T(2) as ex: R=list(ex.map(lambda x:run([N,'--ascii',x[0]],40),L))
c=Counter(); res={}
for (fn,neg),o in zip(L,R):
    es=errs(o); v='TIMEOUT' if o=='TIMEOUT' else 'ok' if not rej(es) else 'REJ' if all('strictly positive' in x or 'Warning' in x for x in es) else 'ILL'
    res[fn]=v; c[(v,'negative' if neg else 'fine')]+=1
    if v=='ok' and neg: print('UNSOUND',fn)
    if v in ('ILL','TIMEOUT') and c['shown']<3: c['shown']+=1; print(v,fn,es[:1])
print(seed,dict(c))
if len(sys.argv)>3:
    m=front('messages',[f for f,_ in L],NF); d=0
    for f,_ in L:
        t=m[os.path.basename(f)]; fv='REJ' if 'strictly positive' in t else 'ok' if not t.strip() else 'ILL'
        if fv!=res[f]: d+=1; print('DIFFER',f,res[f],fv,t[:150])
    print('front differs on',d)
