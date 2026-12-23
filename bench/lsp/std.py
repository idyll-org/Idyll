#!/usr/bin/env python3
"""Drive `idyll lsp` as VS Code does on one file, and time each answer.

usage: python3 bench/lsp/std.py IDYLL FILE LINE COL [EDITS]

It opens FILE, asks at once for what VS Code asks for on opening one
(semantic tokens, outline, code lenses, inlay hints, and a hover at LINE and
COL, counted from 0), then for the hover again, and then EDITS times adds a
line at the end and asks for the hover once more: each a whole analysis of
FILE's package. See bench/README.md, "The language server".
"""
import json, subprocess, sys, time, threading, queue, os

binary, file, line, col = sys.argv[1], os.path.abspath(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4])
edits = int(sys.argv[5]) if len(sys.argv) > 5 else 0
uri = "file://" + file
text = open(file).read()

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
t0 = time.time()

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

def wait(ids, label):
    start = time.time()
    left = set(ids)
    while left:
        at, m = q.get(timeout=600)
        if m.get("id") in left:
            left.discard(m["id"])
            print(f"  {label}#{m['id']}: {at - start:.3f}s (t={at - t0:.3f})", flush=True)
            if "error" in m:
                print("   error:", m["error"])
            last = m
    return last

wait([ask("initialize", {"capabilities": {"general": {"positionEncodings": ["utf-16"]}}})], "initialize")
tell("initialized", {})
doc = {"uri": uri}
tell("textDocument/didOpen", {"textDocument": {"uri": uri, "languageId": "idyll", "version": 1, "text": text}})
# what VS Code asks for on opening a file, all at once
ids = [
    ask("textDocument/semanticTokens/full", {"textDocument": doc}),
    ask("textDocument/documentSymbol", {"textDocument": doc}),
    ask("textDocument/codeLens", {"textDocument": doc}),
    ask("textDocument/inlayHint", {"textDocument": doc, "range": {"start": {"line": 0, "character": 0}, "end": {"line": 200, "character": 0}}}),
    ask("textDocument/hover", {"textDocument": doc, "position": {"line": line, "character": col}}),
]
wait(ids, "open")
h = wait([ask("textDocument/hover", {"textDocument": doc, "position": {"line": line, "character": col}})], "hover again")
print("  hover:", json.dumps(h.get("result"))[:200])
v = 1
for i in range(edits):
    v += 1
    text = text + "\n"
    tell("textDocument/didChange", {"textDocument": {"uri": uri, "version": v}, "contentChanges": [{"text": text}]})
    wait([ask("textDocument/hover", {"textDocument": doc, "position": {"line": line, "character": col}})], f"hover after edit {i+1}")
ask("shutdown", None)
tell("exit", None)
p.wait(timeout=30)
print(f"total {time.time() - t0:.3f}s")
