#!/usr/bin/env python3
"""Type a declaration at the end of FILE a key at a time, as VS Code sends it
(each key a change and a request for the semantic tokens, the one before it
cancelled if it is not answered yet), and time how long after the last key
the hover on the new name and the semantic tokens come back; then one edit
on its own, and a hover. See bench/README.md, "The language server".

usage: python3 bench/lsp/typing.py IDYLL FILE [DECL] [GAP_MS]

DECL is what is typed (`foo = True`), GAP_MS the time between keys (80).
"""
import json, subprocess, sys, time, threading, queue, os

binary, file = sys.argv[1], os.path.abspath(sys.argv[2])
decl = sys.argv[3] if len(sys.argv) > 3 else "foo = True"
gap = (int(sys.argv[4]) if len(sys.argv) > 4 else 80) / 1000
uri = "file://" + file
text = open(file).read()
if not text.endswith("\n"):
    text += "\n"

p = subprocess.Popen([binary, "lsp", "--stdio"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, cwd=os.path.dirname(file))
q = queue.Queue()
def reader():
    out = p.stdout
    while True:
        length = None
        while True:
            l = out.readline()
            if not l:
                return
            l = l.strip()
            if not l:
                break
            if l.startswith(b"Content-Length:"):
                length = int(l.split(b":")[1])
        q.put((time.time(), json.loads(out.read(length))))
threading.Thread(target=reader, daemon=True).start()
nid = [0]
def send(m):
    b = json.dumps(m).encode()
    p.stdin.write(b"Content-Length: %d\r\n\r\n" % len(b) + b)
    p.stdin.flush()
def ask(method, params):
    nid[0] += 1
    send({"jsonrpc": "2.0", "id": nid[0], "method": method, "params": params})
    return nid[0]
def tell(method, params):
    send({"jsonrpc": "2.0", "method": method, "params": params})
answers = {}
def collect(until=None, timeout=600):
    end = time.time() + timeout
    while True:
        if until is not None and until():
            return
        try:
            at, m = q.get(timeout=max(0.01, end - time.time()))
        except queue.Empty:
            return
        if "id" in m:
            answers[m["id"]] = (at, m)

doc = {"uri": uri}
i = ask("initialize", {"capabilities": {"general": {"positionEncodings": ["utf-16"]}}})
collect(lambda: i in answers)
tell("initialized", {})
tell("textDocument/didOpen", {"textDocument": {"uri": uri, "languageId": "idyll", "version": 1, "text": text}})
t0 = time.time()
s = ask("textDocument/semanticTokens/full", {"textDocument": doc})
collect(lambda: s in answers)
print(f"open: semantic tokens {answers[s][0] - t0:.3f}s", flush=True)
line = text.count("\n")
v = 1
pending = []
# typing: each keystroke a change, then (as VS Code does) a request for the
# semantic tokens, the one before it cancelled
last_tokens = None
for k in range(1, len(decl) + 1):
    v += 1
    tell("textDocument/didChange", {"textDocument": {"uri": uri, "version": v}, "contentChanges": [{"text": text + decl[:k] + "\n"}]})
    if last_tokens is not None and last_tokens not in answers:
        tell("$/cancelRequest", {"id": last_tokens})
    last_tokens = ask("textDocument/semanticTokens/full", {"textDocument": doc})
    time.sleep(gap)
    collect(timeout=0)
t1 = time.time()
h = ask("textDocument/hover", {"textDocument": doc, "position": {"line": line, "character": 1}})
collect(lambda: h in answers and last_tokens in answers)
ht, hm = answers[h]
st, sm = answers[last_tokens]
print(f"after last keystroke: hover {ht - t1:.3f}s, semantic tokens {st - t1:.3f}s", flush=True)
print("  hover:", json.dumps(hm.get("result"))[:160])
print("  tokens:", "error" if "error" in sm else len(sm.get("result", {}).get("data", [])) // 5, "tokens")
# a second, quiet edit: one change, then hover
v += 1
t2 = time.time()
tell("textDocument/didChange", {"textDocument": {"uri": uri, "version": v}, "contentChanges": [{"text": text + decl + "\n\n"}]})
h2 = ask("textDocument/hover", {"textDocument": doc, "position": {"line": line, "character": 1}})
collect(lambda: h2 in answers)
print(f"one edit, then hover: {answers[h2][0] - t2:.3f}s", flush=True)
ask("shutdown", None)
tell("exit", None)
p.wait(timeout=30)
