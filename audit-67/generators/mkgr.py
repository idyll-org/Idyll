s=open('gq.py').read()
def sub(a,b,n=1):
    global s
    assert s.count(a)>=1,a; s=s.replace(a,b,n)
sub("TY={'I':'Int','T':'T','P':'PP Int T'}","TY={'I':'Int','T':'T','P':'PP Int T','F':'(Int -> Int)'}")
sub("    if k=='call':\n        a=","    if k=='lam': return (lambda env2:(lambda v: ev(e[2],{**env2,e[1]:v},fs)))(env)\n    if k=='app': return ev(e[1],env,fs)(ev(e[2],env,fs))\n    if k=='comp': f,g=ev(e[1],env,fs),ev(e[2],env,fs); return lambda v:f(g(v))\n    if k=='call':\n        a=")
sub("    if k=='twice': return '(twice","    if k=='lam': return '(\\\\(%s : Int) -> %s)'%(e[1],sh(e[2]))\n    if k=='app': return '(%s %s)'%(sh(e[1]),sh(e[2]))\n    if k=='comp': return '(comp %s %s)'%(sh(e[1]),sh(e[2]))\n    if k=='twice': return '(twice")
sub("sz : T -> Int\n","comp : (Int -> Int) -> (Int -> Int) -> Int -> Int\ncomp f g x = f (g x)\nsz : T -> Int\n")
sub("r.choice('IIIP')) for _","r.choice('FFIFP')) for _")
sub("[['I','T']]" if 0 else "['I','T']]","['I','T'],['F']]")
sub("t=r.choice('IIITTP')","t=r.choice('IITTPFF')")
sub("        if ty=='T':\n            v=vs(env,'T')","""        if ty=='I' and d>0 and r.random()<.35: return ('app',ex('F',env,d-1),ex('I',env,d-2))
        if ty=='F':
            v=vs(env,'F')
            if v and c<.4: return ('v',r.choice(v))
            if c<.6 and d>0: return ('comp',ex('F',env,d-1),ex('F',env,d-1))
            x=nm(); return ('lam',x,ex('I',ext(env,(x,'I',False)),d-1))
        if ty=='T':
            v=vs(env,'T')""")
# move the function forms before the plain ones for Int
sub("        if ty=='I':\n            if d<=0","        if ty=='I' and d>0 and r.random()<.3: return ('app',ex('F',env,d-1),ex('I',env,d-2))\n        if ty=='I':\n            if d<=0")
sub("cost[0]=0\n            try: v=ev(('call',i,[('val',) for _ in args]),{},fs) if 0 else ev(fs[i][1],dict(zip(fs[i][0],args)),fs)",
"cost[0]=0; fa=r.randrange(1,4); X=r.randrange(5)\n            args=[(lambda v,q=fa: v+q) if x=='F' else y for x,y in zip(a,args)]\n            try:\n                v=ev(fs[i][1],dict(zip(fs[i][0],args)),fs)\n                if t=='F': v=v(X)")
sub("' '.join(val(x) for x in args))\n","' '.join('(\\\\(q : Int) -> q + %d)'%fa if y=='F' else val(x) for x,y in zip(args,a)))+(' %d'%X if t=='F' else '')\n")
s=s.replace("if t=='I' else '(case","if t in 'IF' else '(case").replace("v if t=='I' else v[1]","v if t in 'IF' else v[1]").replace("w=v+1 if t=='I' else","w=v+1 if t in 'IF' else")
# open ones: only itself, and in a later recursion
i=s.index("        # open:"); j=s.index("    lines.append(' :: '.join(")
s=s[:i]+"""        rest=['(\\\\(q : Int) -> q + 1)' if x=='F' else val(r.randrange(4)) if x=='I' else val(tree(r,1)) for x in a[1:]]
        for pat,bs in (('x','x'),('(U x)','x'),('(B x y)','x y')):
            lines+=['o%d : (%s : T) -> Eq (f%d %s %s) (f%d %s %s)'%(k,bs,i,pat,' '.join(rest),i,pat,' '.join(rest)),'o%d %s = Eq.Refl'%(k,bs)]; exp[len(lines)]='open'; k+=1
        u={'I':'%s','F':'(%s) 2','P':'(case %s of { Pr x y -> x })'}[t]
        lines+=['h%d : T -> Int'%i,'h%d L = '%i+u%('f%d L %s'%(i,' '.join(rest))),'h%d (U a) = '%i+u%('f%d a %s'%(i,' '.join(rest)))+' + h%d a'%i,
                'h%d (B a b) = '%i+u%('f%d (B b a) %s'%(i,' '.join(rest)))+' + h%d a + h%d b'%(i,i),'oh%d : (x y : T) -> Eq (h%d (B x (U y))) (h%d (B x (U y)))'%(i,i,i),'oh%d x y = Eq.Refl'%i]
        exp[len(lines)]='open'
"""+s[j:]
s=s.replace("/gq/s%d","/gr/s%d").replace("[co]\\d+ ","(c|o|oh)\\d+ ")
open('gr.py','w').write(s)
