# pk.py [cmd] PKG.. : run each package with the drivers: front new, rust new, front master, rust master
import h,sys,os,re,time
P=h.W+"/pkgs"
NF=h.FRONT; MF=h.MFRONT
RN=h.R+"/tnew/release/idyll"; RM=h.R+"/tmas/release/idyll"
which=dict(fn=(NF,"home"),rn=(RN,"home"),fm=(MF,"homem"),rm=(RM,"homem"))
if __name__!="__main__": sys.argv=["x","-c"]
a=sys.argv[1:]; ws="fn rn fm rm".split(); cmd=["run"]
if a[0].startswith("-w"): ws=a.pop(0)[2:].split(",")
if a[0].startswith("-c"): cmd=a.pop(0)[2:].split(",")
import shutil
src=os.environ.get("SRC",P)
for p in a:
    res={}
    for w in ws:
        x,hm=which[w]
        W=h.W+"/"+os.environ.get("WK","wk_")+w; 
        shutil.copytree(src,W,dirs_exist_ok=True,ignore=shutil.ignore_patterns("target"))
        o=os.getcwd(); os.chdir(W+"/"+p); s=time.time()
        r=h.run([x]+(["--offline"] if w[0]=="f" else [])+cmd,170,dict(h.env,IDYLL_HOME=h.W+"/"+hm)); os.chdir(o)
        t=[l for l in (r[1]+"\n--err\n"+r[2]).split("\n") if l.strip() and not re.match(r"\s*(Fresh|Compiled|Compiling|Linked|Finished|Running|Checked|idyll: \d|--err$)",l)]
        t="\n".join(t); res[w]=t
        same=[v for v in res if res[v]==t and v!=w]
        print(f"== {p} {w} [{r[0]}] {time.time()-s:.1f}s", ("same as "+same[0]) if same else "\n"+t[:int(os.environ.get('N','1500'))],flush=True)
