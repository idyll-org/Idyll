# fz7.py SEED N [front]: fz6's programs with one of their calls given the whole again: none is to be accepted
src=open('fz6.py',encoding='utf8').read().split('seed,n=int(')[0]
exec(src)
seed,n=int(sys.argv[1]),int(sys.argv[2]); r=random.Random(seed); os.makedirs('fz7',exist_ok=True); L=[]
while len(L)<n:
    s=gen(r); i=s.index('ge p = case'); head,b=s[:i],s[i:]
    at=[m for m in re.finditer(r'\((sz|dp) k\d+\)',b)]
    if not at: continue
    m=r.choice(at); line=b[b.rfind('\n',0,m.start())+1:m.start()]; own=re.match(r'\s*(sz|dp)',line).group(1)
    b=b[:m.start()]+'(%s (T.N ks))'%own+b[m.end():]
    fn=os.path.abspath('fz7/s%d_%d.idl'%(seed,len(L))); open(fn,'w',newline='\n').write(head+b); L.append(fn)
X=os.environ.get('EXE',N)
with T(12) as ex: R=list(ex.map(lambda x:run([X,'--ascii',x],40),L))
c=Counter(); shown=0; res={}
for fn,o in zip(L,R):
    v='TIMEOUT' if o=='TIMEOUT' else 'CRASH' if 'overflowed' in o or 'panicked' in o else 'REJ' if 'may not terminate' in o else 'ILL' if 'Error' in o else 'ACCEPTED'
    if v=='ACCEPTED':
        # (one whose call is never made, under a test of numbers, is rightly accepted: so it is run, and must come to a number)
        q=fn[:-4]+'r.idl'; t=open(fn).read(); assert t.endswith('\n1\n')
        leaf='T.N (T.L 1 :: T.L 2 :: T.N Nil :: Nil)'; tree='(T.N (T.L 3 :: (%s) :: T.L 0 :: Nil))'%leaf
        main='+'.join('%s %s'%(f,tree) for f in ('sz','dp') if re.search(r'(?m)^\s*%s \(T'%f,t))
        open(q,'w').write(t[:-2]+main+'\n'); u=run([X,'--ascii',q],20).strip().split('\n')
        v='ok, never called' if re.fullmatch(r'-?\d+( : Int)?',u[-1].strip()) else 'UNSOUND' if u!=['TIMEOUT'] else 'UNSOUND (timeout)'
        if v[0]=='U': print(u[-1][:100])
    res[fn]=v; c[v]+=1
    if v not in ('REJ','ok, never called') and shown<12: shown+=1; print(v,fn)
print(seed,dict(c))
if len(sys.argv)>3:
    m=front('messages',L,NF); d=0
    for f in L:
        t=m[os.path.basename(f)]; fv='REJ' if 'may not terminate' in t else 'ACCEPTED' if not t.strip() else 'ILL'
        if fv!=(res[f] if res[f]!='ok, never called' else 'ACCEPTED'): d+=1; print('FRONT',fv,res[f],f)
    print('front differs on',d)
