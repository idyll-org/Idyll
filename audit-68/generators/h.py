# h.py [-old] [-nosilo] [-nofront] [-v] [-w] SET.txt|glob...   blocks separated by %%; first block "--PRE" is prepended
import sys, os, re, subprocess, glob, hashlib
from concurrent.futures import ThreadPoolExecutor as T
sys.stdout.reconfigure(encoding="utf8")
W = os.path.dirname(os.path.abspath(__file__)); os.chdir(W)
env = dict(os.environ, IDYLL_HOME=W + "/home", NO_COLOR="1")
R = os.environ.get("R", os.path.expanduser("~/a"))
NEW = R + "/tnew/release/examples/refr"; OLD = os.environ.get("OLDX", R + "/tmas/release/examples/refr")
FRONT = R + "/new/front/target/release/native/silo/Idyll"; MFRONT = R + "/mas/front/target/release/native/silo/Idyll"
PRE = R + "/new/compiler/idyllic/src/prelude.idl"
fl = [a for a in sys.argv[1:] if a.startswith("-")]
N = int(os.environ.get("N", "3"))

import resource, signal
CAP = int(float(os.environ.get("MEMCAP", "4e9")))
def run(a, t=120, e=env):
    lim = (lambda: resource.setrlimit(resource.RLIMIT_AS, (CAP, CAP))) if "refr" in a[0] else None
    p = subprocess.Popen(a, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=e, stdin=subprocess.DEVNULL, start_new_session=True, preexec_fn=lim)
    d = lambda b: b.decode("utf8", "replace")
    try: o, r = p.communicate(timeout=t)
    except subprocess.TimeoutExpired:
        os.killpg(p.pid, signal.SIGKILL); p.communicate(); return -999, "TIMEOUT", "TIMEOUT"
    return p.returncode, d(o), d(r)

np = lambda s: s.replace("(", "").replace(")", "")
def rd(p):
    try: return open(p, encoding="utf8", errors="replace").read().replace("\r\n", "\n")
    except OSError: return None

def collect(args):
    files = []
    for a in args:
        if a.startswith("-"): continue
        if a.endswith(".txt"):
            n = os.path.basename(a)[:-4]; n = os.path.basename(os.path.dirname(os.path.abspath(a)))[-3:] + "_" + n if os.path.dirname(a) else n
            os.makedirs("t", exist_ok=True)
            sep = "\n%%%\n" if "\n%%%\n" in rd(a) else "\n%%\n"
            pre = ""; i = 0
            for b in rd(a).split(sep):
                if b.lstrip().startswith("--PRE"): pre = b.strip() + "\n\n"; continue
                i += 1; p = f"t/{n}{i:03d}.idl"
                open(p, "w", encoding="utf8", newline="\n").write(pre + b.strip() + "\n"); files.append(p)
        else: files += sorted(x.replace("\\", "/") for x in glob.glob(a))
    return files

def canon(t):
    starts = ("data ", "roles {", "native {", "effect ", "val ", "def "); h = []; ds = []
    for l in t.split("\n"):
        if l.startswith(starts): ds.append([l])
        elif ds: ds[-1].append(l)
        else: h.append(l)
    def fresh(d):
        m = {}; d = "".join("".join(x.split()) for x in d)
        return re.sub(r"(?<![A-Za-z0-9_])[A-Za-z0-9_]*[A-Za-z0-9_]_\d+(?![A-Za-z0-9_])", lambda q: m.setdefault(q.group(0), "#%d" % len(m)), d)
    return ["".join("".join(h).split())] + sorted(fresh(d) for d in ds)

def refr(exe, files, ext):
    # batch, falling back one at a time
    for f in files:
        for x in (".cut", ".cut2", ".want", ".chk", ".run"):
            if os.path.exists(f[:-4] + x): os.remove(f[:-4] + x)
    c, o, r = run([exe] + files, 60 + 20 * len(files))
    for f in files:
        if not os.path.exists(f[:-4] + ".want"):
            c, o, r = run([exe, f], 120)
            if not os.path.exists(f[:-4] + ".want"):
                open(f[:-4] + ".want", "w", encoding="utf8").write(f"CRASH {c} {r[-300:]}")
    if ext:
        for f in files:
            for x in (".cut", ".cut2", ".want"):
                if os.path.exists(f[:-4] + x): os.replace(f[:-4] + x, f[:-4] + ext + x)

def glade(b, want):
    c, g, e = run(["meadow", "cut", b + ".cut"])
    return (c == 0 and np(g).strip() == np(want).strip()), f"GLADE[{c}] {g[:400]!r} {e[:400]}"
def silo(b, want):
    c, g, e = run(["meadow", "cut", "--runtime", "silo", b + ".cut"], 240)
    return (c == 0 and np(g).strip().endswith(np(want).strip())), f"SILO[{c}] {g[-400:]!r} {e[-400:]}"

def front(files):
    c, o, r = run([FRONT, "cut", "--prelude", PRE] + (["--std", R + "/new/lib/Std/src"] if any("use Std" in rd(f) for f in files) else []) + files, 60 + 15 * len(files)); out = {}
    parts = re.split(r"^== (.*)$", o, flags=re.M)
    for i in range(1, len(parts), 2): out[parts[i].strip()] = parts[i + 1].strip()
    if c != 0 and len(files) > 1:
        out = {}
        for f in files: out.update(front([f]))
        return out
    if c != 0: return {files[0]: f"crash[{c}] {o[-200:]} {r[-200:]}"}
    return out

def one(f, fr):
    b = f[:-4]; w = rd(b + ".want"); o = []; bad = []
    st = w[:3]
    if w.startswith("OK "):
        want = w[3:]; st = "OK"
        if re.search(r"^answer none", (rd(b + ".cut") or "")[:300], re.M): st = "noshow"
        ok, s = glade(b, want)
        if not ok: bad.append("glade"); o.append(s)
        if "-nosilo" not in fl:
            ok, s = silo(b, want)
            if not ok: bad.append("silo"); o.append(s)
    elif w.startswith("STOP"):
        pr = w.split("\n", 1)[1] if "\n" in w else ""
        if "Steps" in w[:60] or "Fuel" in w[:60]: pass
        else:
            c, g, e = run(["meadow", "cut", b + ".cut"])
            if c == 0 or g.strip() != pr.strip(): bad.append("stop"); o.append(f"GLADE[{c}] {g[-300:]!r} {e[-300:]}")
            if "-nosilo" not in fl:
                c, g, e = run(["meadow", "cut", "--runtime", "silo", b + ".cut"], 240)
                if c == 0 or not g.strip().endswith(pr.strip()): bad.append("stopsilo"); o.append(f"SILO[{c}] {g[-300:]!r} {e[-300:]}")
    elif w.startswith(("PANIC", "CRASH", "NONE", "STOP", "EXIT")): bad.append(st)
    ck = rd(b + ".chk")
    rn = rd(b + ".run") or ""
    if st in ("OK", "noshow") and rn.startswith("OK ") and np(rn[3:]).strip() != np(w[3:]).strip(): bad.append("machine"); o.append("MACHINE " + rn[-300:])
    if bad and rn.startswith("OK ") and "machine" not in bad and "glade" in bad: bad.append("RUNTIME-ONLY")
    if ck: bad.append("chk"); o.append("CHK " + ck[:500])
    if fr is not None:
        a = fr.get(f, "MISSING"); r = (rd(b + ".cut2") or "(error)").strip()
        if w.startswith("ILL") : r = "(error)"
        if a.startswith("cut 0") and r.startswith("cut 0"):
            x, y = canon(a), canon(r)
            if x != y:
                bad.append("frontdiff"); dx = [d for d in x if d not in y]; dy = [d for d in y if d not in x]
                o.append(f"FRONT only {len(dx)}: {dx[:1]}"[:700]); o.append(f"RUST only {len(dy)}: {dy[:1]}"[:700])
        elif a != r: bad.append("frontmis"); o.append("FRONT " + a[:500]); o.append("RUST  " + r[:500])
    if "-old" in fl:
        ow = rd(b + ".o.want") or "?"
        if ow.startswith("OK ") and os.path.exists(b + ".o.cut"):
            ok, s = glade(b + ".o", ow[3:]); o.append("OLD " + ("ran right" if ok else "WRONG " + s))
            if bad or "-os" in fl: k2, s2 = silo(b + ".o", ow[3:]); o.append("OLDSILO " + ("ran right" if k2 else "WRONG " + s2[:300]))
            if (st == "REF" or ck) and ok: bad.append("newrefusal")
        elif st != "ILL": o.append("OLD " + ow[:200].replace("\n", " | "))
    return f, st, bad, w, o

def main():
    files = collect(sys.argv[1:])
    chunk = lambda n: [files[i:i + n] for i in range(0, len(files), n)]
    with T(N) as ex:
        list(ex.map(lambda c: refr(NEW, c, ""), chunk(12)))
        if "-old" in fl:
            # separate copies so that the two do not write to one place
            os.makedirs("told", exist_ok=True)
            def o(c):
                d = []
                for f in c:
                    p = "told/" + os.path.basename(f); open(p, "w", encoding="utf8", newline="\n").write(rd(f)); d.append(p)
                refr(OLD, d, "")
                for f, p in zip(c, d):
                    for x in (".cut", ".cut2", ".want"):
                        if os.path.exists(f[:-4] + ".o" + x): os.remove(f[:-4] + ".o" + x)
                        if os.path.exists(p[:-4] + x): os.replace(p[:-4] + x, f[:-4] + ".o" + x)
            list(ex.map(o, chunk(12)))
        fr = None
        if "-nofront" not in fl:
            fr = {}
            for d in ex.map(front, chunk(10)): fr.update(d)
        n = {}; k = 0
        for f, st, bad, w, o in ex.map(lambda f: one(f, fr), files):
            n[st] = n.get(st, 0) + 1
            if bad: k += 1
            if bad or "-v" in fl:
                src = rd(f).strip().split("\n")[-1]
                print(f"{'!! ' + ','.join(bad) if bad else 'ok'} {f}: {src[:200]}\n   {(w[:330] if st==chr(73)+chr(76)*2 else w[:600]).strip()}")
                for l in o: print("   " + l)
                sys.stdout.flush()
        print("programs", len(files), n, "flagged", k)
if __name__ == "__main__": main()
