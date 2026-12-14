import sys,os; sys.path.insert(0,'/home/audit67c'); import h
from concurrent.futures import ThreadPoolExecutor as T
d='/home/audit67c/big'; os.makedirs(d,exist_ok=True)
K={'E E':('a b','debug a ++ debug b'),'(List E)':('xs','debug xs'),'(Maybe E)':('xs','debug xs'),'(Pair E E)':('xs','debug xs'),'(List (String, E))':('xs','debug xs'),'E':('a','"(" ++ debug a ++ ")"'),
 'E E E':('a b c','"if " ++ debug a ++ " then " ++ debug b ++ " else " ++ debug c'),'(List E) E':('xs a','"f" ++ debug xs ++ debug a'),'String (List E)':('s xs','s ++ debug xs'),'(List E)m':('xs','cat (map (\\x -> debug x) xs)'),
 '(List E)n':('xs','cat (map debug xs)'),'(List (List E))':('xs','debug xs'),'(Maybe (List E))':('xs','debug xs')}
def mk(N,ks,nm,fn=False):
    s='map : {a b : Type} -> (f : a -> b) -> (xs : List a) -> List b\nmap f Nil = Nil\nmap f (x :: xs) = f x :: map f xs\ncat : List String -> String\ncat Nil = ""\ncat (x :: xs) = x ++ cat xs\n'
    s+='data E = N Int | '+' | '.join('C%d %s'%(i,ks[i%len(ks)].rstrip('mn')) for i in range(N))+'\ninstance Debug E where\n  debug (E.N n) = debug n\n'
    for i in range(N): p,b=K[ks[i%len(ks)]]; s+='  debug (E.C%d %s) = %s\n'%(i,p,b)
    f='%s/%s_%d.idl'%(d,nm,N); open(f,'w').write(s); return f
def least(ks,nm,x='n'):
    ok=lambda N: h.rust(x,mk(N,ks,nm))[0]=='ok'
    if not ok(1): return 'fails at 1'
    lo,hi=1,2
    while ok(hi):
        lo,hi=hi,hi*2
        if hi>2000: return '>1024'
    while hi-lo>1:
        m=(lo+hi)//2
        if ok(m): lo=m
        else: hi=m
    return hi
L=[([k],'k%d'%i) for i,k in enumerate(K)]+[(list(K),'all')]
with T(8) as ex:
    for (ks,n),r in zip(L,ex.map(lambda a:(least(*a),),L)): print(ks if len(ks)<3 else 'all',n,r)
