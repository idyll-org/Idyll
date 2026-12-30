import sys,json,subprocess,re
boot=open(sys.argv[1]).read().split('\n')
files=sys.argv[2:]
idy='/home/user/idyll-treeinv/target/release/idyll'
res={}
for i,l in enumerate(boot):
    if l.startswith('== '):
        res[l[3:]]=boot[i+1] if i+1<len(boot) else ''
same=0
for f in files:
    out=subprocess.run([idy,'tree','--json',f],capture_output=True,text=True).stdout
    j=json.loads(out)
    errs=j['errors']
    r=out[out.index(',"tree":')+8:-2]
    r=re.sub(r',"id":"(?:[^"\\\\]|\\\\.)*","role":"[a-z]+"','',r)
    b=res.get(f,'(none)')
    if b==r:
        same+=1; print('SAME', f, 'rust-errors=%d'%len(errs))
    else:
        k=next((i for i in range(min(len(b),len(r))) if b[i]!=r[i]),min(len(b),len(r)))
        print('DIFF', f, 'rust-errors=%d'%len(errs), 'at', k)
        print('  boot', b[max(0,k-250):k+150])
        print('  rust', r[max(0,k-250):k+150])
print(same,'of',len(files),'same')
