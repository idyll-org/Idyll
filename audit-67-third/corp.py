# corp.py A B : verdicts of two Rust checkers on the corpora (errors only), where they differ
import sys; sys.path.insert(0,'/home/audit67c'); import h,os
from concurrent.futures import ThreadPoolExecutor as T
A,B=sys.argv[1:3]; d='/home/audit67c/corp'; os.makedirs(d,exist_ok=True); F=[]
for n in ('recursions','idioms','handwritten','generated','errors'):
    p='/home/soundness/compiler/idyllic/tests/corpus/%s.txt'%n
    if not os.path.exists(p): continue
    for i,s in enumerate(open(p,encoding='utf8').read().replace('\r\n','\n').split('\n%%%\n')):
        f='%s/%s%03d.idl'%(d,n[:3],i); open(f,'w').write(s); F.append(f)
def one(a): b,f=a; c,o=h.run([b,'--ascii',f],30); return c,h.brief(o),o
with T(12) as ex: R=list(ex.map(one,[(b,f) for b in (A,B) for f in F]))
n=len(F); print(n,'programs')
for f,x,y in zip(F,R[:n],R[n:]):
    if x[1]!=y[1] or (x[0]<0)!=(y[0]<0): print(f,x[0],x[1][:2],'||',y[0],y[1][:2])
