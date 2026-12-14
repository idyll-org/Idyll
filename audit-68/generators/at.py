# at.py FILES: what each error of the new Rust compiler points at
import sys,subprocess,re,os
os.chdir('/home/results/audit68'); env=dict(os.environ,IDYLL_HOME=os.getcwd()+'/home',NO_COLOR='1')
X=os.environ.get('X','new')
for f in sys.argv[1:]:
    src=open(f).read(); 
    o=subprocess.run([f'r/{X}/front/target/release/native/silo/Idyll','messages','--prelude',f'r/{X}/compiler/idyllic/src/prelude.idl',f],env=env,capture_output=True,text=True).stdout
    b=src.encode()
    print('##',f)
    for l in o.split('\n')[1:]:
        m=re.match(r'(\d+)-(\d+) (.*)',l)
        if m:
            i,j=int(m[1]),int(m[2]); w=int(os.environ.get('C','250')); print('  ',m[3][:200]); print('     before:',b[max(0,i-w):i].decode('utf8','replace').split('\n')[-1]); print('     AT:',b[i:j].decode('utf8','replace')[:int(os.environ.get('A','400'))])
            if not os.environ.get('ALL'): break
