import sys,os,re,subprocess,shutil
sys.path.insert(0,'/home/audit67c'); import h
from concurrent.futures import ThreadPoolExecutor as T
def mk(d,bl):
    shutil.rmtree(d,ignore_errors=True); ps=[]
    for l in bl.split('\n')[1:]:
        if l.startswith('--PKG '): ps.append((l[6:].strip(),{'Lib':[]})); cur='Lib'
        elif l.startswith('--MOD '): cur=l[6:].strip(); ps[-1][1][cur]=[]
        elif ps: ps[-1][1][cur].append(l)
    for i,(n,ms) in enumerate(ps):
        for m,b in ms.items():
            p='%s/%s/src/%s.idl'%(d,n,m); os.makedirs(os.path.dirname(p),exist_ok=True); open(p,'w').write('\n'.join(b)+'\n')
        open('%s/%s/Idyll.toml'%(d,n),'w').write('[package]\nname = "%s"\nversion = "0.1.0"\n\n[dependencies]\n'%n+''.join('%s = { path = "../%s" }\n'%(m,m) for m,_ in ps[:i]))
    return '%s/%s'%(d,ps[-1][0])
def one(a):
    n,w,bl=a; r={}
    for x in 'nm':
        d=mk('/home/audit67c/pk/%s_%s'%(n,x),bl)
        c,o=h.run([h.TR[x]+h.F,'--offline','check'],180,d); r['F'+x]=(c,o)
        c,o=h.run([h.RN if x=='n' else h.RM,'--ascii',d],60); r['R'+x]=(c,o)
    return r
def st(r):
    c,o=r; return 'T/O' if c==-99 else 'CRASH%d'%c if c<0 or 'overflowed' in o else 'REJ' if re.search(r'(?m)^\s*(Error|error)|not check',o) else 'rc%d'%c if c else 'ok'
bs=[]
for bl in re.split(r'(?m)^%%\n',open(sys.argv[1]).read()):
    m=re.match(r'-- (\S+) *(\S*)',bl)
    if m: bs.append((m.group(1),m.group(2),bl))
with T(6) as ex: R=list(ex.map(one,bs))
for (n,w,b),r in zip(bs,R):
    s={k:st(v) for k,v in r.items()}
    print('##',n,w,' '.join('%s:%s'%(k,s[k]) for k in ('Rn','Fn','Rm','Fm')),'<<< DIFFER' if s['Rn']!=s['Fn'] and 'no module or type P' not in r['Rn'][1] else '', '<<< ACC' if w=='bad' and 'ok' in (s['Rn'],s['Fn']) else '<<< REF' if w=='good' and (s['Rn'],s['Fn'])!=('ok','ok') else '')
    for k in ('Rn','Fn') if s['Rn'] in('REJ','ok') else ('Rn','Fn'):
        ls=[l.strip() for l in r[k][1].split('\n') if re.search(r'rror|not |overflow|posit',l)]
        print('    ',k,' / '.join(ls)[:420])
