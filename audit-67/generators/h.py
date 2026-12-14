# h.py blocks.txt [--run] : programs split by %% lines, first line "-- name [bad|good]"; text before the first is a prelude
import subprocess,sys,re,os,resource
from concurrent.futures import ThreadPoolExecutor as T
RN=os.environ.get("RN","/home/audit67d/bin/rn");RM="/home/audit67d/bin/rm"
F={"n":"/home/audit67d/bin/fn","m":"/home/audit67d/bin/fm"}
TR={"n":"/home/audit67d/ptree","m":"/home/audit67d/mtree"}
TL=int(os.environ.get("TL","20")); ML=int(os.environ.get("ML","8"))
env=dict(os.environ,IDYLL_HOME="/home/audit67d/home",NO_COLOR="1")
def lim(): resource.setrlimit(resource.RLIMIT_AS,(ML<<30,ML<<30)); resource.setrlimit(resource.RLIMIT_CORE,(0,0))
def run(a,t=TL,cwd=None):
    p=subprocess.Popen(a,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,stdin=subprocess.DEVNULL,env=env,preexec_fn=lim,start_new_session=True,cwd=cwd)
    try: o,_=p.communicate(timeout=t)
    except subprocess.TimeoutExpired:
        os.killpg(p.pid,9); p.wait(); return -99,"TIMEOUT"
    return p.returncode,o.decode("utf8","replace")
def brief(t):
    o=[]
    for b in re.split(r"(?m)^(?=\s*(?:Error|Warning):)",t):
        if not re.match(r"\s*(Error|Warning)",b): continue
        ln=re.search(r"idl:(\d+):(\d+)",b); m=re.findall(r"(?:`-+|\| `--) (.*)",b)
        o.append("%s @%s: %s"%(b.strip().split("\n")[0],":".join(ln.groups()) if ln else "?"," / ".join(x.strip() for x in m)[:200]))
    return o
def rust(x,f):
    c,o=run([RN if x=="n" else RM,"--ascii",f])
    e=brief(o); bad=[l for l in e if not l.startswith("Warning")]
    st="REJ" if bad else "TIMEOUT" if c==-99 else "CRASH" if c<0 or "overflowed its stack" in o or "panicked" in o else "rc%d"%c if c else "ok"
    return st,e,o
def front(x,f,cmd="messages"):
    s=TR[x]; std=["--std",s+"/lib/Std/src"] if "Std" in open(f,encoding="utf8").read() else []
    c,o=run([F[x],cmd,"--prelude",s+"/compiler/idyllic/src/prelude.idl"]+std+[f],TL*3 if std else TL)
    q=re.split(r"^== (.*)$",o,flags=re.M)
    if c==-99: return "TIMEOUT",[],o
    if len(q)<3 or c<0: return "CRASH%d"%c,[],o
    l=[a for a in q[2].strip().split("\n") if a.strip()]
    if cmd=="recheck": l=[a for a in l if not a.endswith(": accepted")]
    bad=[a for a in l if not re.search("found hole|impossible case|unreachable|[Ww]arning",a)]
    return "REJ" if bad else "ok",l,o
def all4(f):
    return dict(rn=rust("n",f),rm=rust("m",f),fn=front("n",f),fm=front("m",f))
def blocks(src):
    out=[];pre="";d=os.path.splitext(os.path.abspath(src))[0]+"_d"; os.makedirs(d,exist_ok=True)
    for i,bl in enumerate(re.split(r"^%%\n",open(src,encoding="utf8").read().replace("\r\n","\n"),flags=re.M)):
        n=re.match(r"-- (\S+)[ ]*(\S*)",bl)
        if i==0 and not n: pre=bl; continue
        np="nopre" in bl.split("\n")[0]
        fn="%s/%s.idl"%(d,n.group(1)); open(fn,"w",encoding="utf8").write(("" if np else pre+"\n")+bl); out.append((fn,n.group(2)))
    return out
def main():
    a=[x for x in sys.argv[1:] if not x.startswith("--")]
    fs=blocks(a[0]) if a[0].endswith(".txt") else [(x,"") for x in a]
    v="--v" in sys.argv; quiet="--q" in sys.argv
    with T(6) as ex: R=list(ex.map(lambda z:all4(z[0]),fs))
    for (f,w),r in zip(fs,R):
        s={k:x[0] for k,x in r.items()}
        fl=[]
        if s["rn"][:3]!=s["fn"][:3]: fl.append("DIFFER")
        if w=="bad" and (s["rn"]!="REJ" or s["fn"]!="REJ"): fl.append("ACCEPTED-BAD")
        if w=="bad" and s["rn"]=="REJ" and not any(re.search("terminate|positive|too large|universe|crash",l) for l in r["rn"][1]): fl.append("OTHER-REASON")
        if w=="good" and (s["rn"]!="ok" or s["fn"]!="ok"): fl.append("REFUSED-GOOD" if "ok" in (s["rm"],s["fm"]) else "refused-good(master too)")
        if any(x[:2] in("TI","CR") for x in (s["rn"],s["fn"])): fl.append("TIMEOUT/CRASH")
        print("##",os.path.basename(f)[:-4],w,"R:%s F:%s | Rm:%s Fm:%s"%(s["rn"],s["fn"],s["rm"],s["fm"]),"<<< "+" ".join(fl) if fl else "")
        if quiet and not fl: continue
        for l in r["rn"][1][:3]: print("    R",l[:330])
        if not r["rn"][1] and v: print("    T",r["rn"][2].strip()[-300:].replace("\n","\n      "))
        if s["rn"] not in("REJ","ok"): print("    T",r["rn"][2].strip()[-300:].replace("\n","\n      "))
        if s["rm"]!=s["rn"] or "good" in w:
            for l in r["rm"][1][:2]: print("      m",l[:250])
        if s["rn"]!=s["fn"]:
            for l in (r["fn"][1] or [r["fn"][2][-200:]])[:3]: print("    F",l[:330])
if __name__=="__main__": main()
