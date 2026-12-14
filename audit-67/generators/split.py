# split.py FILE: each check by itself, time of fn and fm
import sys,re,time
import h
from concurrent.futures import ThreadPoolExecutor as T
t=open(sys.argv[1]).read().split('\n'); chk=[i for i,l in enumerate(t) if re.match(r'(c|o|oh)\d+ : ',l)]
base=[l for i,l in enumerate(t) if not any(i in(c,c+1) for c in chk)][:-2]
h.TL=15
def one(c):
    f='/home/audit67d/tmp/sp_%d.idl'%c; open(f,'w').write('\n'.join(base+([t[c],t[c+1]] if c>=0 else []))+'\n'); r=[]
    for v in 'nm':
        b=time.time(); s=h.front(v,f)[0]; r.append('%s %.1f'%(s,time.time()-b))
    return r
with T(6) as ex:
    for c,r in zip([-1]+chk,ex.map(one,[-1]+chk)):
        if 'TIMEOUT' in r[0] or 'CRASH' in r[0] or c==-1: print(t[c][:90] if c>=0 else 'none',r)
