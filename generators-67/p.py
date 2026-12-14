# p.py blocks.txt : programs split by %% lines, first line "-- name"
import subprocess,sys,glob,re,os
from concurrent.futures import ThreadPoolExecutor as T
B="D:/idyll-notes/audit65f/work"
N="D:/idyll-notes/soundness/rnew.exe"; O="D:/idyll-notes/soundness/rbase.exe"
NF="D:/idyll-notes/soundness/fnew.exe"; OF="D:/idyll-notes/soundness/fbase.exe"
S="D:/idyll-soundness"; M="D:/idyll-soundness"; P=S+"/compiler/idyllic/src/prelude.idl"; STD=S+"/lib/Std/src"
PO=M+"/compiler/idyllic/src/prelude.idl"; STDO=M+"/lib/Std/src"
env=dict(os.environ,IDYLL_HOME="D:/idyll-notes/soundness/home",TMP="D:\\tmp",TEMP="D:\\tmp",NO_COLOR="1")
sys.stdout.reconfigure(encoding="utf8")
def run(a,t=25,inp=None,cwd=None):
    p=subprocess.Popen(a,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,stdin=subprocess.PIPE if inp is not None else subprocess.DEVNULL,env=env,cwd=cwd)
    try: o,_=p.communicate(inp.encode() if inp is not None else None,timeout=t)
    except subprocess.TimeoutExpired:
        subprocess.run(["taskkill","/F","/T","/PID",str(p.pid)],capture_output=True); p.wait(); return "TIMEOUT"
    return o.decode("utf8","replace").replace("\r\n","\n")
def front(cmd,files,exe,t=600):
    pre,std=(P,STD) if exe==NF else (PO,STDO)
    res={}
    if len(files)<=1:
        def one(f):
            st=["--std",std] if "Std" in open(f,encoding="utf8").read() else []
            out=run([exe,cmd,"--prelude",pre]+st+[f],60 if st else 20)
            parts=re.split(r"^== (.*)$",out,flags=re.M)
            return os.path.basename(f),(parts[2].strip() if len(parts)>2 else "CRASH/TIMEOUT: "+out[:200])
        with T(2) as ex: return dict(ex.map(one,files))
    has=lambda f:"Std" in open(f,encoding="utf8").read()
    for grp,st in (([f for f in files if not has(f)],[]),([f for f in files if has(f)],["--std",std])):
        for i in range(0,len(grp),100):
            part=grp[i:i+100]; out=run([exe,cmd,"--prelude",pre]+st+part,t)
            parts=re.split(r"^== (.*)$",out,flags=re.M)
            if len(parts)<2*len(part)+1:
                print("FRONT BATCH SHORT",cmd,len(parts)//2,len(part),out[-200:]); 
                for f in part:
                    o=run([exe,cmd,"--prelude",pre]+st+[f],60); q=re.split(r"^== (.*)$",o,flags=re.M)
                    res[os.path.basename(f)]=q[2].strip() if len(q)>2 else "CRASH/TIMEOUT: "+o[-200:]
                continue
            res.update({os.path.basename(parts[j]):parts[j+1].strip() for j in range(1,len(parts),2)})
    return res
def errs(r): return [l for l in r.split("\n") if re.match(r"\s*(Error|Warning)",l)]
def rej(ls): return bool([l for l in ls if "warning" not in l.lower()])
def check(files):
    """{file: dict(rn,ro rust outputs; mn,mo front messages; rk recheck)}"""
    with T(4) as ex:
        mn=ex.submit(front,"messages",files,NF) if os.path.exists(NF) else None
        rk=ex.submit(front,"recheck",files,NF) if os.path.exists(NF) else None
        rn={f:ex.submit(run,[N,"--ascii",f]) for f in files}; ro={f:ex.submit(run,[O,"--ascii",f]) for f in files}
        g=lambda j:j.result() if j else {}
        mn,rk=g(mn),g(rk)
        return {f:dict(rn=rn[f].result(),ro=ro[f].result(),mn=mn.get(os.path.basename(f)),rk=rk.get(os.path.basename(f))) for f in files}
def blocks(src):
    files=[]; pre=""
    for i,bl in enumerate(re.split(r"^%%\n",open(src,encoding="utf8").read(),flags=re.M)):
        n=re.match(r"-- (\S+)",bl)
        if i==0 and not n: pre=bl; continue
        fn=os.path.abspath(src[:-4]+"_"+n.group(1)+".idl"); open(fn,"w",encoding="utf8",newline="\n").write(pre+"\n"+bl); files.append(fn)
    return files
def brief(t):
    o=[]
    for b in re.split(r"(?m)^(?=\s*(?:Error|Warning):)",t):
        if not re.match(r"\s*(Error|Warning)",b): continue
        ln=re.search(r"idl:(\d+):(\d+)",b); m=re.findall(r"(?:`-+|\| `--) (.*)",b)
        o.append("%s @%s: %s%s"%(b.strip().split("\n")[0],":".join(ln.groups()) if ln else "?"," / ".join(x.strip() for x in m)[:260],"  NOTE "+re.sub(r"\s*\n\s*\|?\s*"," ",b[b.index("| Help"):]).split("--'")[0][:400] if "| Help" in b else ""))
    return o
def show(f,r):
    e,o=errs(r["rn"]),errs(r["ro"])
    st=lambda ls,t:"CRASH" if "overflowed" in t or "panicked" in t else "REJ" if rej(ls) else ("TIMEOUT" if t=="TIMEOUT" else "ok")
    m=r["mn"]; ml=[l for l in (m or "").split("\n") if l.strip()]
    mnst=m.strip() if m and m.startswith('CRASH') else "-" if m is None else ("REJ" if [l for l in ml if not re.search("found hole|impossible case|unreachable|warning",l)] else "ok")
    rk=[l for l in (r["rk"] or "").split("\n") if l and not l.endswith(": accepted")]
    print("#####",os.path.basename(f),"rust:"+st(e,r["rn"]),"master:"+st(o,r["ro"]),"front:"+mnst,"RECHECK "+"; ".join(rk)[:200] if rk else "")
    for l in brief(r["rn"]): print("   R",l)
    if brief(r["rn"])!=brief(r["ro"]):
        for l in brief(r["ro"]): print("   O",l[:300])
    if not e and r["rn"]!=r["ro"] and "-t" in sys.argv: print("   T",r["rn"].strip()[-600:].replace("\n","\n     "))
    if m is not None and (len(ml)!=len(e) or not all(any(x.strip().split(": ",1)[1] in l for l in ml) for x in e)): print("   F <<<PARITY",m[:400])
if __name__=="__main__":
    fs=blocks(sys.argv[1]) if sys.argv[1].endswith(".txt") else [os.path.abspath(x) for a in sys.argv[1:] for x in sorted(glob.glob(a))]
    R=check(fs)
    for f in fs: show(f,R[f])
