# shr.py FILE OUT 'regex rn must have' rm-status [front-regex]: greedy shrinker
import sys,re,os
import h
from concurrent.futures import ThreadPoolExecutor as TP
src,out,rx,ms=sys.argv[1:5]
k=[0]
def ok(t):
    k[0]+=1; f='/home/audit67d/tmp/shr%d_%d.idl'%(os.getpid(),k[0]); open(f,'w').write(t)
    s,e,o=h.rust('n',f); r=bool(re.search(rx,o)) and not [x for x in e if 'terminate' not in x and not x.startswith('Warning')]
    if r and ms!='-': r=h.rust('m',f)[0]==ms
    os.remove(f); return r
def cands(t):
    ls=t.split('\n')
    for n in (8,4,2,1):
        for i in range(0,len(ls)-n+1): yield '\n'.join(ls[:i]+ls[i+n:])
    # bracketed groups
    st=[]; g=[]
    for i,c in enumerate(t):
        if c in '([{': st.append(i)
        elif c in ')]}' and st: g.append((st.pop(),i+1))
    for a,b in sorted(g,key=lambda z:z[0]-z[1]):
        if t[a]=='(': yield t[:a]+'0'+t[b:]; yield t[:a]+'1'+t[b:]
        if t[a]=='(' : yield t[:a]+t[a+1:b-1]+t[b:]
        for q in g:
            if a<q[0] and q[1]<b and t[a]=='(' and t[q[0]]=='(': yield t[:a]+t[q[0]:q[1]]+t[b:]
    for m in re.finditer(r' \+ [^ ()]+| [^ ()]+ \+ ',t): yield t[:m.start()]+' '+t[m.end():]
    for m in re.finditer(r'; [^;{}]*',t): yield t[:m.start()]+t[m.end():]
t=open(src).read(); t='\n'.join(l for l in t.split('\n'))
assert ok(t),'does not hold'
ch=True
while ch:
    ch=False
    C=[c for c in cands(t) if len(c)<len(t)]; W=16
    for i in range(0,len(C),W):
        with TP(6) as ex: R=list(ex.map(ok,C[i:i+W]))
        if any(R): t=C[i+R.index(True)]; ch=True; open(out,'w').write(t); break
open(out,'w').write(t); print(t); print(k[0])
