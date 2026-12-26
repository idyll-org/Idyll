//! Reading the formatter's lossless tree: what the rules ask of it.

use idyllic_format::tree::{Branch, Kind, Syntax};

/// The node's children that are not spaces or comments: its tokens (the
/// layout's, which have no text, among them) and its nodes.
pub fn kids(b: &Branch) -> Vec<&Syntax> {
    b.kids.iter().filter(|k| !k.is_trivia()).collect()
}

pub fn branch(s: &Syntax) -> Option<&Branch> {
    match s {
        Syntax::Branch(b) => Some(b),
        Syntax::Leaf(_) => None,
    }
}

/// Where the node's first token starts.
pub fn start(s: &Syntax) -> usize {
    match s {
        Syntax::Leaf(l) => l.from,
        Syntax::Branch(b) => b.from,
    }
}

/// Where the node's last token ends, spaces and comments after it left out.
pub fn end(s: &Syntax) -> usize {
    match s {
        Syntax::Leaf(l) => l.to,
        Syntax::Branch(b) => b.kids.iter().rev().find(|k| !k.is_trivia()).map_or(b.from, end),
    }
}

/// The source of a node, from its first token to its last.
pub fn text<'s>(s: &Syntax, src: &'s str) -> &'s str {
    &src[start(s)..end(s).max(start(s))]
}

/// Whether `s` is the token `word`: a keyword, `=` or `->`.
pub fn is_token(s: &Syntax, src: &str, word: &str) -> bool {
    matches!(s, Syntax::Leaf(l) if &src[l.from..l.to] == word)
}

/// `s` with what only wraps it looked through: an operator chain of one
/// operand, an application of nothing.
pub fn unwrap(mut s: &Syntax) -> &Syntax {
    while let Syntax::Branch(b) = s {
        if !matches!(b.kind, Kind::Op | Kind::Chain | Kind::App) {
            break;
        }
        match kids(b).as_slice() {
            [one] => s = one,
            _ => break,
        }
    }
    s
}

/// `s` with its parentheses taken off, if it has some and nothing but what
/// they hold is in them (no comment around it).
pub fn unparen<'t>(s: &'t Syntax, src: &str) -> &'t Syntax {
    let inner = unwrap(s);
    let Syntax::Branch(p) = inner else { return s };
    if p.kind != Kind::Paren {
        return s;
    }
    match kids(p).as_slice() {
        [open, held, close] if is_token(open, src, "(") && is_token(close, src, ")") => {
            let commented = comments(p, src).iter().any(|&(f, _)| f < start(held) || f >= end(held));
            if commented { s } else { held }
        }
        _ => s,
    }
}

/// Every comment under `s`, as the bytes it covers.
pub fn comments(b: &Branch, src: &str) -> Vec<(usize, usize)> {
    let _ = src;
    let mut out = Vec::new();
    fn walk(s: &Syntax, out: &mut Vec<(usize, usize)>) {
        match s {
            Syntax::Leaf(l) if l.kind == Kind::Comment => out.push((l.from, l.to)),
            Syntax::Leaf(_) => {}
            Syntax::Branch(b) => b.kids.iter().for_each(|k| walk(k, out)),
        }
    }
    b.kids.iter().for_each(|k| walk(k, &mut out));
    out
}

/// Every token under `s` that is not trivia, with its kind.
pub fn tokens(s: &Syntax, out: &mut Vec<(Kind, usize, usize)>) {
    match s {
        Syntax::Leaf(l) if !l.kind.is_trivia() => out.push((l.kind, l.from, l.to)),
        Syntax::Leaf(_) => {}
        Syntax::Branch(b) => b.kids.iter().for_each(|k| tokens(k, out)),
    }
}

/// The column of byte `at`, in characters.
pub fn column(src: &str, at: usize) -> usize {
    let line = src[..at].rfind('\n').map_or(0, |i| i + 1);
    src[line..at].chars().count()
}

/// The column the last line of `text` ends at, in characters.
pub fn last_column(text: &str) -> usize {
    text[text.rfind('\n').map_or(0, |i| i + 1)..].chars().count()
}

/// `text`, which started at column `old`, to start at column `new`: its
/// later lines moved so that the leftmost of it lands where its first line
/// now starts. `None` if a line would have to move left past its indent.
pub fn reindent(text: &str, old: usize, new: usize) -> Option<String> {
    if !text.contains('\n') {
        return Some(text.to_string());
    }
    let lines: Vec<&str> = text.split('\n').collect();
    let indent = |l: &str| l.len() - l.trim_start_matches(' ').len();
    let base = lines[1..].iter().filter(|l| !l.trim().is_empty()).map(|l| indent(l)).chain([old]).min().unwrap_or(old);
    let mut out = vec![lines[0].to_string()];
    for line in &lines[1..] {
        if line.trim().is_empty() {
            out.push(String::new());
        } else if new >= base {
            out.push(format!("{}{line}", " ".repeat(new - base)));
        } else {
            let cut = base - new;
            if indent(line) < cut {
                return None;
            }
            out.push(line[cut..].to_string());
        }
    }
    Some(out.join("\n"))
}

/// Whether a line is an equation with a parameter: `f x = ..`, or an
/// operator's, `a <+> b = ..`.
pub fn is_function_line(line: &Branch) -> bool {
    let Some(Syntax::Branch(lhs)) = kids(line).first().copied() else { return false };
    if lhs.kind != Kind::Op {
        return false;
    }
    let [Syntax::Branch(chain)] = kids(lhs).as_slice() else { return false };
    if chain.kind != Kind::Chain {
        return false;
    }
    let parts = kids(chain);
    if parts.iter().any(|p| p.kind() == Kind::Link) {
        return true;
    }
    // (`Just x = e` binds a pattern: it is no function)
    match parts.as_slice() {
        [Syntax::Branch(app)] if app.kind == Kind::App => {
            let args = kids(app);
            let mut first = Vec::new();
            if let Some(f) = args.first() {
                tokens(f, &mut first);
            }
            args.len() >= 2 && matches!(first.as_slice(), [(Kind::Lower, _, _)])
        }
        _ => false,
    }
}
