# A scripted LSP client like VS Code: open a file, ask what VS Code asks on
# opening, then sit idle and sample the server's CPU from /proc.
import json, os, subprocess, sys, time, threading
exe, file = sys.argv[1], os.path.abspath(sys.argv[2])
idle = float(sys.argv[3]) if len(sys.argv) > 3 else 20
root = os.path.dirname(file)
p = subprocess.Popen([exe, "lsp", "--stdio"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, cwd=root)
got = []
def reader():
    f = p.stdout
    while True:
        line = f.readline()
        if not line: return
        n = None
        while line.strip():
            if line.lower().startswith(b"content-length:"): n = int(line.split(b":")[1])
            line = f.readline()
        got.append((time.time(), json.loads(f.read(n))))
threading.Thread(target=reader, daemon=True).start()
nid = [0]
def send(method, params, req=True):
    m = {"jsonrpc": "2.0", "method": method, "params": params}
    if req: nid[0] += 1; m["id"] = nid[0]
    b = json.dumps(m).encode()
    p.stdin.write(b"Content-Length: %d\r\n\r\n" % len(b) + b); p.stdin.flush()
uri = "file://" + file
send("initialize", {"processId": os.getpid(), "rootUri": "file://" + root, "capabilities": {"general": {"positionEncodings": ["utf-16"]}, "workspace": {"didChangeWatchedFiles": {"dynamicRegistration": True}, "inlayHint": {"refreshSupport": True}, "semanticTokens": {"refreshSupport": True}, "codeLens": {"refreshSupport": True}}}})
time.sleep(0.5)
send("initialized", {}, False)
send("textDocument/didOpen", {"textDocument": {"uri": uri, "languageId": "idyll", "version": 1, "text": open(file).read()}}, False)
td = {"textDocument": {"uri": uri}}
for m, extra in [("textDocument/semanticTokens/full", {}), ("textDocument/documentSymbol", {}), ("textDocument/codeLens", {}), ("textDocument/inlayHint", {"range": {"start": {"line": 0, "character": 0}, "end": {"line": 200, "character": 0}}})]:
    send(m, {**td, **extra})
def cpu():
    t = subprocess.run(["ps", "-o", "time=", "-p", str(p.pid)], capture_output=True, text=True).stdout.strip().replace("-", ":")
    secs = 0.0
    for part in t.split(":"): secs = secs * 60 + float(part)
    return secs
T = time.time()
# let the first analysis finish
last = len(got)
while True:
    time.sleep(0.5)
    if len(got) >= 5: break
    last = len(got)
t0, c0 = time.time(), cpu()
for i in range(int(idle // 5)):
    time.sleep(5)
    t, c = time.time(), cpu()
    print(f"at {t-T:5.1f}s  cpu {100*(c-c0)/(t-t0):6.1f}%  messages {len(got)}", flush=True)
    if 100*(c-c0)/(t-t0) > 5 and sys.platform == "darwin":
        subprocess.run(["sample", str(p.pid), "3", "-mayDie"])
    t0, c0 = t, c
print("methods from server:", sorted({m.get('method', 'response') for _, m in got}))
send("shutdown", None); send("exit", None, False); p.wait(5)
