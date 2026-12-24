#!/usr/bin/env python3
"""Rewrite equations whose whole right-hand side is an if-chain (or a case on
a Bool) into guarded equations.  Works on `idyll tree --json`'s lossless tree.

usage: guards.py [--write] [--report] FILE...
"""
import json, subprocess, sys

IDYLL = "idyll"
ALTS = False
LETS = False
MIN_IFS = 2
EXPR_ANCESTORS = {"Plain", "Guard", "Guards", "AltPlain", "AltGuard", "AltGuards",
                  "IfE", "CaseE", "WithRhs"}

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
    """Column (in characters) of byte offset pos."""
    ls = src.rfind(b"\n", 0, pos) + 1
    return len(src[ls:pos].decode("utf-8"))

def trivia_between(parent, a_end, b_start):
    """Comments among `parent`'s leaves lying in [a_end, b_start)."""
    return [l for l in leaves(parent) if l["kind"] == "Comment"
            and a_end <= l["span"][0] < b_start]

def reindent(text, oldcol, newcol):
    """`text`, which started at column `oldcol`, starting at `newcol`: its
    later lines moved so that the leftmost of it (its first line or a later
    one) lands where its first line now starts."""
    if "\n" not in text:
        return text
    lines = text.split("\n")
    conts = [len(l) - len(l.lstrip(" ")) for l in lines[1:] if l.strip()]
    base = min([oldcol] + conts)
    d = newcol - base
    out = [lines[0]]
    for ln in lines[1:]:
        if ln.strip() == "":
            out.append("")
        elif d >= 0:
            out.append(" " * d + ln)
        else:
            if not ln.startswith(" " * (-d)):
                raise Skip("dedent")
            out.append(ln[-d:])
    return "\n".join(out)

def is_function_line(line):
    """An equation `f p..` (or an operator's `a <+> b`) with a parameter."""
    nt = nontrivia(line)
    if not nt or nt[0]["kind"] != "Op":
        return False
    lhs = nt[0]
    ch = nontrivia(lhs)
    if len(ch) != 1 or ch[0]["kind"] != "Chain":
        return False
    chain = nontrivia(ch[0])
    if any(c["kind"] == "Link" for c in chain):
        return True
    if len(chain) == 1 and chain[0]["kind"] == "App":
        return len(nontrivia(chain[0])) >= 2
    return False

def where_ok(where):
    """Each name a `where` defines is a function: a value would be computed
    again in each guard, for `where` is put around each guard and body."""
    for n in where.get("children", []):
        if n.get("trivia") or n["kind"] in ("Where", "VLBrace", "VRBrace", "LBrace",
                                             "RBrace", "LaidSemi", "Semi"):
            continue
        if n["kind"] != "Line":
            return False
        nt = nontrivia(n)
        if len(nt) == 1 and nt[0]["kind"] == "Op":
            # a signature `g : ..`
            continue
        if not is_function_line(n):
            return False
    return True

def flatten_if(node, src):
    """[(cond, branch, gap comments)], final"""
    guards = []
    cur = node
    while True:
        nt = nontrivia(cur)
        if [c["kind"] for c in nt[::2]] != ["If", "Then", "Else"] or len(nt) != 6:
            raise Skip("if shape")
        _if, cond, _then, a, _else, b = nt
        guards.append((cond, a, cur, _else))
        if b["kind"] == "IfE":
            cur = b
        else:
            return guards, b, cur

def rewrite_line(src, line, report):
    nt = nontrivia(line)
    if len(nt) < 2:
        return None
    lhs = nt[0]
    plain = nt[1]
    if plain["kind"] != "Plain":
        return None
    rest = nt[2:]
    if rest and (len(rest) != 1 or rest[0]["kind"] != "WhereClause"):
        return None
    pnt = nontrivia(plain)
    if len(pnt) != 2 or pnt[0]["kind"] != "Equals":
        return None
    body = pnt[1]
    eq_start = line["span"][0]
    if trivia_between(line, lhs["span"][1], pnt[0]["span"][0]):
        raise Skip("comment before =")
    let_lines = []
    let_blocks = []
    if LETS:
        if rest:
            return None
        b = body
        while b["kind"] == "LetE":
            ln = nontrivia(b)
            if not ln or ln[0]["kind"] != "Let":
                return None
            try:
                i_in = [c["kind"] for c in ln].index("In")
            except ValueError:
                return None
            blk = len(set(x[1] for x in let_blocks)) if let_blocks else 0
            for c in ln[1:i_in]:
                if c["kind"] == "Line":
                    let_lines.append(c)
                    let_blocks.append((c, blk))
                elif c["kind"] not in ("LaidSemi", "Semi", "VLBrace", "VRBrace", "LBrace", "RBrace"):
                    return None
            if len(ln) != i_in + 2:
                return None
            b = ln[i_in + 1]
            while b["kind"] in ("Op", "Chain", "App") and len(nontrivia(b)) == 1:
                b = nontrivia(b)[0]
        if not let_lines or b["kind"] != "IfE":
            return None
        g0, _, _ = flatten_if(b, src)
        if len(g0) < MIN_IFS:
            return None
        names = []
        for l in let_lines:
            lhs_t = src[nontrivia(l)[0]["span"][0]:nontrivia(l)[0]["span"][1]].decode()
            names.append(lhs_t.split()[0] if not lhs_t.startswith("(") else lhs_t)
        if len(set(names)) != len(names):
            raise Skip("a name bound twice in the lets")
        # a name a later let binds, used by an earlier one, would now mean
        # the later binding
        import re as _re
        for (l, k), nm in zip(let_blocks, names):
            for (l2, k2) in let_blocks:
                if k2 < k and _re.search(r"(?<![\w.])" + _re.escape(nm) + r"(?![\w'])",
                                         src[l2["span"][0]:l2["span"][1]].decode()):
                    raise Skip("a later let's name used in an earlier one")
        # comments in the let outside its lines and the if chain
        keep = let_lines + [b]
        for c in trivia_between(body, body["span"][0], body["span"][1]):
            if not any(x["span"][0] <= c["span"][0] < x["span"][1] for x in keep):
                raise Skip("comment in the let")
        outer_plain_end = plain["span"][1]
        body = b
    elif rest and not where_ok(rest[0]):
        raise Skip("where binds a value")
    if body["kind"] == "IfE":
        guards, final, last = flatten_if(body, src)
        items = []
        prev_end = pnt[0]["span"][1]
        for cond, br, ifn, els in guards:
            items.append((cond, br, prev_end))
            prev_end = br["span"][1]
        kind = "if"
        # gaps: everything that is not a cond or a branch
        segs = [(c, b) for c, b, _ in items]
        final_start = final["span"][0]
    elif body["kind"] == "CaseE":
        cnt = nontrivia(body)
        if cnt[0]["kind"] != "Case" or cnt[2]["kind"] != "Of":
            return None
        scrut = cnt[1]
        alts = [c for c in cnt[3:] if c["kind"] == "Alt"]
        if len(alts) != 2:
            return None
        pats = []
        for a in alts:
            ant = nontrivia(a)
            if len(ant) != 2 or ant[1]["kind"] != "AltPlain":
                return None
            pats.append(src[ant[0]["span"][0]:ant[0]["span"][1]].decode().strip())
        bodies = []
        for a in alts:
            ap = nontrivia(nontrivia(a)[1])
            if len(ap) != 2 or ap[0]["kind"] != "RArrow":
                return None
            bodies.append(ap[1])
        if sorted(pats) == ["False", "True"]:
            t = bodies[pats.index("True")]
            f = bodies[pats.index("False")]
        elif pats == ["True", "_"]:
            t, f = bodies
        else:
            return None
        # no comments outside the alternatives' bodies and the scrutinee
        inside = [scrut, t, f]
        for c in trivia_between(body, body["span"][0], body["span"][1]):
            if not any(x["span"][0] <= c["span"][0] < x["span"][1] for x in inside):
                raise Skip("comment in case")
        segs = [(scrut, t)]
        final = f
        kind = "case"
    else:
        return None

    # comments between the pieces of the chain (not inside a cond or branch)
    pieces = []
    for c, b in segs:
        pieces += [c, b]
    pieces.append(final)
    def inside_piece(pos):
        return any(p["span"][0] <= pos < p["span"][1] for p in pieces)
    gap_comments = [c for c in trivia_between(plain, plain["span"][0], plain["span"][1])
                    if not inside_piece(c["span"][0])
                    and not any(l["span"][0] <= c["span"][0] < l["span"][1] for l in let_lines)]

    eqcol = col_of(src, eq_start)
    ind = " " * (eqcol + 2)
    out = src[eq_start:lhs["span"][1]].decode()

    def last_col(s):
        return len(s) - (s.rfind("\n") + 1)

    def piece_text(p):
        t = src[p["span"][0]:p["span"][1]].decode()
        return t

    def unparen(p):
        q = p
        while q["kind"] in ("Op", "Chain", "App") and len(nontrivia(q)) == 1:
            q = nontrivia(q)[0]
        if q["kind"] != "Paren":
            return p
        p = q
        nt = nontrivia(p)
        if p["kind"] == "Paren" and len(nt) == 3 and nt[0]["kind"] == "LParen" \
                and nt[2]["kind"] == "RParen" and nt[1]["kind"] not in ("Comma",):
            if trivia_between(p, p["span"][0], p["span"][1]) and not trivia_between(nt[1], nt[1]["span"][0], nt[1]["span"][1]):
                return p
            return nt[1]
        return p

    def emit(prefix_out, p):
        p = unparen(p)
        t = piece_text(p)
        return reindent(t, col_of(src, p["span"][0]), last_col(prefix_out))

    def emit_body(prefix_out, p):
        """after `= `: on the guard's line, or if it takes more than a line,
        on the next, a level in"""
        q = unparen(p)
        t = piece_text(q)
        if "\n" not in t:
            return " " + t
        lead = "\n" + ind + "  "
        return lead + reindent(t, col_of(src, q["span"][0]), len(ind) + 2)

    def comments_for(lo, hi):
        """Comments in the gaps in [lo, hi): (trailing?, text)"""
        res = []
        for c in gap_comments:
            s = c["span"][0]
            if lo <= s < hi:
                # trailing if no newline between the last code before it and it
                before = src[lo:s]
                res.append(("\n" not in before.decode(), c["text"]))
        return res

    piece_ends = [pnt[0]["span"][1]]
    for i, (c, b) in enumerate(segs):
        # comments before this guard's condition (after previous branch)
        lo = piece_ends[-1]
        for trailing, text in comments_for(lo, c["span"][0]):
            if trailing and i > 0:
                out += " " + text
            else:
                out += "\n" + ind + text
        out += "\n" + ind + "| "
        out += emit(out, c)
        mid = comments_for(c["span"][1], b["span"][0])
        if mid:
            raise Skip("comment between condition and branch")
        out += " ="
        out += emit_body(out, b)
        piece_ends.append(b["span"][1])
    lo = piece_ends[-1]
    for trailing, text in comments_for(lo, final["span"][0]):
        if trailing:
            out += " " + text
        else:
            out += "\n" + ind + text
    out += "\n" + ind + "| otherwise ="
    out += emit_body(out, final)
    for trailing, text in comments_for(final["span"][1], plain["span"][1] + 1):
        raise Skip("comment after final")
    if let_lines:
        out += "\n" + ind + "where"
        for l in let_lines:
            t = src[l["span"][0]:l["span"][1]].decode()
            out += "\n" + ind + "  " + reindent(t, col_of(src, l["span"][0]), len(ind) + 2)
        kind = "let-if"
    name = src[lhs["span"][0]:lhs["span"][1]].decode().split()[0]
    report.append((kind, name, src[:eq_start].count(b"\n") + 1, len(segs) + 1))
    return (eq_start, plain["span"][1], out.encode())


def alt_candidates(node):
    if node.get("kind") == "Alt":
        yield node
    for c in node.get("children", []):
        if "children" in c:
            yield from alt_candidates(c)

def rewrite_alt(src, alt, report, min_ifs=2):
    """`pat -> if c1 then a else if c2 then b else d` -> alternative guards."""
    nt = nontrivia(alt)
    if len(nt) != 2 or nt[1]["kind"] != "AltPlain":
        return None
    pat, ap = nt
    apn = nontrivia(ap)
    if len(apn) != 2 or apn[0]["kind"] != "RArrow" or apn[1]["kind"] != "IfE":
        return None
    guards, final, last = flatten_if(apn[1], src)
    if len(guards) < min_ifs:
        return None
    pieces = []
    for cond, br, _, _ in guards:
        pieces += [cond, br]
    pieces.append(final)
    for c in trivia_between(alt, pat["span"][1], ap["span"][1]):
        if not any(q["span"][0] <= c["span"][0] < q["span"][1] for q in pieces):
            raise Skip("comment in the chain")
    def unparen(p):
        q = p
        while q["kind"] in ("Op", "Chain", "App") and len(nontrivia(q)) == 1:
            q = nontrivia(q)[0]
        if q["kind"] != "Paren":
            return p
        n2 = nontrivia(q)
        if len(n2) == 3 and n2[0]["kind"] == "LParen" and n2[2]["kind"] == "RParen" \
                and not trivia_between(q, q["span"][0], q["span"][1]):
            return n2[1]
        return p
    pcol = col_of(src, alt["span"][0])
    ind = " " * (pcol + 2)
    def text(p):
        p = unparen(p)
        return p, src[p["span"][0]:p["span"][1]].decode()
    out = ""
    def last_col(s_):
        return len(s_) - (s_.rfind("\n") + 1)
    def body(prefix, p):
        q, t = text(p)
        if "\n" not in t:
            return " " + t
        return "\n" + ind + "  " + reindent(t, col_of(src, q["span"][0]), len(ind) + 2)
    for cond, br, _, _ in guards:
        out += "\n" + ind + "| "
        q, t = text(cond)
        out += reindent(t, col_of(src, q["span"][0]), len(ind) + 2)
        out += " ->"
        out += body(out, br)
    out += "\n" + ind + "| otherwise ->"
    out += body(out, final)
    report.append(("alt", src[pat["span"][0]:pat["span"][1]].decode().split("\n")[0][:30],
                   src[:alt["span"][0]].count(b"\n") + 1, len(guards) + 1))
    return (pat["span"][1], ap["span"][1], out.encode())

def candidates(node, anc=()):
    if node.get("kind") == "Line" and not any(a in EXPR_ANCESTORS for a in anc):
        if is_function_line(node):
            yield node
    for c in node.get("children", []):
        if "children" in c:
            yield from candidates(c, anc + (node["kind"],))

def process(path, write):
    src = open(path, "rb").read()
    t = tree(path)
    if t["errors"]:
        return [], [("parse-error", "", 0)]
    assert t["bytes"] == len(src)
    edits, report, skipped = [], [], []
    for line in (alt_candidates(t["tree"]) if ALTS else candidates(t["tree"])):
        try:
            e = rewrite_alt(src, line, report) if ALTS else rewrite_line(src, line, report)
        except Skip as s:
            lhs = nontrivia(line)[0]
            skipped.append((str(s), src[lhs["span"][0]:lhs["span"][1]].decode().split()[0],
                            src[:line["span"][0]].count(b"\n") + 1))
            continue
        if e:
            edits.append(e)
    if write and edits:
        new = src
        for s, e, txt in sorted(edits, reverse=True):
            new = new[:s] + txt + new[e:]
        open(path, "wb").write(new)
    return report, skipped

if __name__ == "__main__":
    args = sys.argv[1:]
    write = "--write" in args
    ALTS = "--alts" in args
    LETS = "--lets" in args
    files = [a for a in args if not a.startswith("--")]
    tot = 0
    for f in files:
        try:
            rep, sk = process(f, write)
        except Exception as ex:
            print(f"ERROR {f}: {ex}", file=sys.stderr)
            continue
        for k, n, ln, g in rep:
            print(f"{f}:{ln}: {k} {n} ({g} guards)")
        for why, n, ln in sk:
            print(f"{f}:{ln}: SKIP {n}: {why}")
        tot += len(rep)
    print(f"total {tot}", file=sys.stderr)
