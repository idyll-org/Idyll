# mut.py SEED N EXE: corpora programs changed a little, about effects mostly: no panic, overflow or hang
import random,sys,os,glob,re
import h
from concurrent.futures import ThreadPoolExecutor as T
from collections import Counter
seed,n,exe=int(sys.argv[1]),int(sys.argv[2]),sys.argv[3]; r=random.Random(seed)
S=[]
for c in glob.glob('/home/audit67d/ptree/compiler/idyllic/tests/corpus/*.txt'):
    S+=[s for s in open(c,encoding='utf8').read().replace('\r\n','\n').split('\n%%%\n') if ('effect' in s or 'handle' in s or ' ! ' in s or 'case' in s) and len(s)<6000]
d='/home/audit67d/mut/s%d'%seed; os.makedirs(d,exist_ok=True); fs=[]
tok=re.compile(r'[A-Za-z_][\w.\']*|\d+|"[^"]*"|[^\s\w]|\s+')
for i in range(n):
    s=r.choice(S); t=tok.findall(s); names=[x for x in t if re.match(r'[A-Za-z]',x)]
    for _ in range(r.choice([1,1,2,3])):
        c=r.random(); j=r.randrange(len(t))
        ef=[k for k,x in enumerate(t) if x=='!']; ls=s.split('\n')
        if c<.3 and ef:
            k=r.choice(ef)
            # the effects after a `!` : gone, others, or a row with a variable bound inside
            e=k+2
            t[k]=r.choice(['','! {%s, e} '%r.choice(names),'! {} ','! Div ','!','! e -> '])
            if r.random()<.5 and e<len(t): t[e]=r.choice(names)
        elif c<.55: t[j]=r.choice(names)+' '
        elif c<.7: t[j]=''
        elif c<.8: t[j]=t[j]+r.choice(['(\\q -> ','(',')',' let z = ',' in ','{e : Effect} -> ','\\(x : ',' ! {State x} '])
        elif c<.9: k=r.randrange(len(t)); t[j],t[k]=t[k],t[j]
        else:
            l=''.join(t).split('\n'); k=r.randrange(len(l)); del l[k]; t=tok.findall('\n'.join(l)) or [' ']
    f='%s/p%d.idl'%(d,i); open(f,'w',encoding='utf8').write(''.join(t)); fs.append(f)
def one(f): return h.run([exe,'--ascii',f],60)
C=Counter()
with T(int(os.environ.get('J','6'))) as ex:
    for f,(c,o) in zip(fs,ex.map(one,fs)):
        k='TIMEOUT' if c==-99 else 'PANIC' if 'panicked' in o else 'OVERFLOW' if 'overflow' in o or c<0 else 'ok'
        C[k]+=1
        if k!='ok': print(k,f,(re.search(r'panicked at [^\n]*\n[^\n]*',o) or re.search('.{0,80}$',o)).group(0)[:200].replace('\n',' '),flush=True)
print(seed,dict(C))
