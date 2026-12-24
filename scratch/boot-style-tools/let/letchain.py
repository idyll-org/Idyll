#!/usr/bin/env python3
"""Merge chained `let .. in let .. in body` into one `let` block.

Works on `idyll tree --json`'s lossless tree.  A chain of lets, each the
body of the one before, becomes one block of all their lines, when that
keeps every name meaning what it did: the bindings of one `let` are one
recursive group, so a later let may join only if it binds no name the
earlier ones bind, and the earlier ones' text mentions none of the names
it binds.  A chain that cannot join whole is cut into runs that can.

usage: letchain.py [--write] [--report] FILE...
"""
import json, subprocess, sys

IDYLL = "idyll"
NAME_KINDS = {"LowerIdent", "OpIdent"}

def tree(path):
    out = subprocess.run([IDYLL, "tree", "--json", path], capture_output=True)
    if out.returncode != 0:
        raise RuntimeError(out.stderr.decode())
    return json.loads(out.stdout)

def nontrivia(n):
    return [c for c in n.get("children", []) if not c.get("trivia")]

def leaves(n):
    if "children" in n:
        for c in n["children"]:
            yield from leaves(c)
    else:
        yield n

class Skip(Exception):
    pass

def col_of(src, pos):
    ls = src.rfind(b"\n", 0, pos) + 1
    return len(src[ls:pos].decode("utf-8"))

def let_parts(node):
    """(lines, in_node, body) of a laid-out LetE, or None."""
    ch = node.get("children", [])
    kinds = [c["kind"] for c in ch]
    if "LBrace" in kinds or "VLBrace" not in kinds or "In" not in kinds:
        return None
    i_in = kinds.index("In")
    lines = [c for c in ch[:i_in] if c["kind"] == "Line"]
    others = [c for c in ch[:i_in] if not c.get("trivia") and c["kind"] not in
              ("Let", "VLBrace", "VRBrace", "Line", "LaidSemi", "Semi")]
    if others or not lines:
        return None
    body = [c for c in ch[i_in + 1:] if not c.get("trivia")]
    if len(body) != 1:
        return None
    return lines, ch[i_in], body[0]

def bound_of_line(line):
    nt = nontrivia(line)
    if not nt or nt[0]["kind"] != "Op":
        raise Skip("line shape")
    lhs = nt[0]
    lhs_nt = nontrivia(lhs)
    if not lhs_nt or lhs_nt[0]["kind"] != "Chain":
        raise Skip("lhs shape")
    chain = lhs_nt[0]
    cnt = nontrivia(chain)
    if len(cnt) == 1 and cnt[0]["kind"] == "App":
        app = nontrivia(cnt[0])
        if app and app[0]["kind"] == "Name":
            nm = nontrivia(app[0])
            if len(nm) == 1 and nm[0]["kind"] == "LowerIdent":
                return {nm[0]["text"]}
    # a pattern, or an operator's definition: every name in it
    return {l["text"] for l in leaves(chain) if l.get("kind") in NAME_KINDS}

def info(lines):
    bound, mentions = set(), set()
    for ln in lines:
        bound |= bound_of_line(ln)
        mentions |= {l["text"] for l in leaves(ln) if l.get("kind") in NAME_KINDS}
    return bound, mentions

def comments_in(node, a, b):
    return [l for l in leaves(node) if l.get("kind") == "Comment" and a <= l["span"][0] < b]

def shift(text, d):
    if d == 0 or "\n" not in text:
        return text
    lines = text.split("\n")
    out = [lines[0]]
    for ln in lines[1:]:
        if ln.strip() == "":
            out.append("")
        elif d > 0:
            out.append(" " * d + ln)
        else:
            if not ln.startswith(" " * (-d)):
                raise Skip("dedent")
            out.append(ln[-d:])
    return "\n".join(out)

def chains(node, out, parent_is_let_body=False):
    """Every maximal chain of lets, outermost first."""
    parts = let_parts(node) if node.get("kind") == "LetE" else None
    if parts and not parent_is_let_body:
        chain = [node]
        cur = parts
        while cur and cur[2]["kind"] == "LetE" and let_parts(cur[2]):
            chain.append(cur[2])
            cur = let_parts(cur[2])
        if len(chain) > 1:
            out.append(chain)
    for c in node.get("children", []):
        is_body = bool(parts) and c is parts[2] and c.get("kind") == "LetE"
        chains(c, out, is_body)

def edits_for(src, root, report, where):
    found = []
    chains(root, found)
    edits = []
    for chain in found:
        runs, run = [], [chain[0]]
        try:
            b, m = info(let_parts(chain[0])[0])
        except Skip:
            continue
        for prev, nxt in zip(chain, chain[1:]):
            pl, pin, _ = let_parts(prev)
            nl, _, _ = let_parts(nxt)
            why = None
            try:
                nb, nm = info(nl)
            except Skip as e:
                why, nb, nm = str(e), set(), set()
            def unboxed(ls):
                return any(next((l for l in leaves(x) if not l.get("trivia")), {}).get("kind") == "LBracket" for x in ls)
            if why is None and (unboxed(nl) or unboxed(pl)):
                why = "unboxed [x] binding, which the parser takes only as a block's one line"
            if why is None and nb & b:
                why = "shadows " + ",".join(sorted(nb & b))
            if why is None and nb & m:
                why = "captures " + ",".join(sorted(nb & m))
            if why is None:
                run.append(nxt)
                b |= nb
                m |= nm
            else:
                report.append("%s:%d: KEEP (%s)" % (where, src[:nxt["span"][0]].count(b"\n") + 1, why))
                runs.append(run)
                run = [nxt]
                try:
                    b, m = info(nl)
                except Skip:
                    b, m = set(), set()
        runs.append(run)
        for run in runs:
            if len(run) < 2:
                continue
            try:
                first = let_parts(run[0])[0]
                start = first[0]["span"][0]
                col = col_of(src, start)
                text = src[start:first[-1]["span"][1]].decode("utf-8")
                for p, l in zip(run, run[1:]):
                    ls = let_parts(l)[0]
                    s = ls[0]["span"][0]
                    # comments between the lines before and these: each on
                    # a line of its own, above these
                    for c in comments_in(p, let_parts(p)[0][-1]["span"][1], s):
                        ct = src[c["span"][0]:c["span"][1]].decode("utf-8")
                        if "\n" in ct.rstrip("\n"):
                            raise Skip("block comment between")
                        text += "\n" + " " * col + ct.rstrip("\n")
                    t = src[s:ls[-1]["span"][1]].decode("utf-8")
                    text += "\n" + " " * col + shift(t, col - col_of(src, s))
                end = let_parts(run[-1])[0][-1]["span"][1]
            except Skip as e:
                report.append("%s:%d: SKIP (%s)" % (where, src[:run[0]["span"][0]].count(b"\n") + 1, e))
                continue
            edits.append((start, end, text.encode("utf-8"), len(run)))
            report.append("%s:%d: MERGE %d lets" % (where, src[:start].count(b"\n") + 1, len(run)))
    return edits

def process(path, write, report):
    total = 0
    for _ in range(20):
        src = open(path, "rb").read()
        t = tree(path)
        if t.get("errors"):
            report.append("%s: PARSE-ERRORS, skipped" % path)
            return total
        rep = []
        edits = edits_for(src, t["tree"], rep, path)
        chosen, last_end = [], -1
        for e in sorted(edits):
            if e[0] >= last_end:
                chosen.append(e)
                last_end = e[1]
        # report only what is applied in this pass (nested ones come again)
        report.extend(r for r in rep if "MERGE" not in r or any(
            "%s:%d:" % (path, src[:c[0]].count(b"\n") + 1) in r for c in chosen))
        if not chosen or not write:
            return total + sum(c[3] - 1 for c in chosen)
        out = bytearray(src)
        for s, e, txt, n in sorted(chosen, reverse=True):
            out[s:e] = txt
            total += n - 1
        open(path, "wb").write(bytes(out))
        after = tree(path)
        if after.get("errors"):
            open(path, "wb").write(src)
            report.append("%s: REWRITE BROKE PARSE, reverted: %s" % (path, after["errors"][:1]))
            return total
    return total

def main():
    args = sys.argv[1:]
    write = "--write" in args
    files = [a for a in args if not a.startswith("--")]
    report = []
    n = 0
    for f in files:
        try:
            n += process(f, write, report)
        except Exception as e:
            report.append("%s: ERROR %s" % (f, e))
    seen = set()
    for r in report:
        if r not in seen:
            seen.add(r)
            print(r)
    print("joined lets:", n)

main()
