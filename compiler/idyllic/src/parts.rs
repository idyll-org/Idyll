//! **Parts**: a package's modules, compiled a strongly connected component
//! of their imports at a time.
//!
//! Modules may import each other in a circle, so the unit a module can be
//! checked in is not the module but the SCC of the import graph it is in:
//! the modules that reach each other through `use`s (or qualified names). A
//! package is checked a part at a time, in an order where each comes after
//! the parts it imports, each part against the compiled packages it depends
//! on and the compiled parts it imports, as a package is checked against its
//! dependencies. Inside a part the modules are renamed and checked together,
//! in one batch, as a whole package was.
//!
//! The graph is of files: a module written inside another's file (`module M
//! where ..`) is in that file's part. Every module of Std imports its
//! `Prelude`, whose names it has in scope as every module does, so the
//! prelude and the modules it takes those names from are one part (an
//! editor reads them in smaller ones: see [`parts_by_name`]). An import is
//! a `use` whose path starts with a module's, or a qualified name that does
//! (`Collections.List.map`), read from the text: more edges than there are
//! uses at worst, which only puts more modules in one part.
//!
//! The root module's part is last: every part that imports it is in it, so
//! that its body, which runs after every definition, is the last thing the
//! package defines.
//!
//! An instance is a hint to the parts that import (perhaps through others)
//! the module it is in, and to its own: as in Haskell, it is seen where its
//! module is.

use idyllic_lexer::token::Token;
use idyllic_span::Spanned;
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeSet, HashMap};
use std::hash::{Hash, Hasher};

/// One part: its modules, by their index in the package, the root's first
/// if it is here; the earlier parts it imports, directly or not; and whether
/// it holds the root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub modules: Vec<usize>,
    pub imports: Vec<usize>,
    pub root: bool,
}

/// The parts of the package `package` whose modules are `paths` (the
/// root's empty, first) with these texts. A module is named by its path, or
/// by its path under the package's name (`Std.Bool`).
pub fn parts(package: &str, paths: &[Vec<String>], texts: &[&str]) -> Vec<Part> {
    let mut edges: Vec<BTreeSet<usize>> = texts.iter().enumerate().map(|(i, text)| imported(package, paths, text, i)).collect();
    if let Some(p) = prelude(package, paths) {
        for (_, imports) in edges.iter_mut().enumerate().filter(|(i, _)| *i != p) {
            imports.insert(p);
        }
    }
    in_parts(paths, edges)
}

/// What each module of a package imports, by the module's index, as an
/// analysis found it, with the fingerprint of what it was found from: what
/// saves the next reading every module again for one that was edited.
pub(crate) type Known = HashMap<usize, (u64, BTreeSet<usize>)>;

/// [`parts`], as an editor reads a package: a module of Std imports, not
/// `Prelude`, but the modules that the prelude takes from the names that
/// module writes. The modules the prelude is made of are then in many parts
/// rather than one, so that an edit to one is not an edit to them all. A
/// part without `Prelude` in it or behind it is renamed with what the
/// prelude gives of the modules it does have
/// ([`idyllic_rename::PartOf::prelude`]). `homes` is what [`given`] says.
pub(crate) fn parts_by_name(package: &str, paths: &[Vec<String>], texts: &[&str], tokens: &[&[Spanned<Token>]], homes: &Homes, known: &mut Known) -> Vec<Part> {
    let prelude = prelude(package, paths);
    let mut whole = DefaultHasher::new();
    (package, paths, homes).hash(&mut whole);
    let mut edges: Vec<BTreeSet<usize>> = (0..paths.len())
        .map(|i| {
            let mut h = whole.clone();
            texts[i].hash(&mut h);
            let key = h.finish();
            if let Some((_, imports)) = known.get(&i).filter(|(k, _)| *k == key) {
                return imports.clone();
            }
            let mut imports = imported(package, paths, texts[i], i);
            if Some(i) != prelude {
                for name in tokens[i].iter().flat_map(|t| written(&t.node)) {
                    imports.extend(homes.iter().filter(|(x, home)| x == name && *home != i).map(|(_, home)| *home));
                }
            }
            known.insert(i, (key, imports.clone()));
            imports
        })
        .collect();
    // (`Fin : Nat -> Type` adds in its constructors' types. A data type is
    // checked before the instances of its part, but for one that names a
    // definition of the part, which comes after it: `+` has to be one)
    if let (Some(ops), Some(nat), Some(_)) = (module(paths, &["Ops"]), module(paths, &["Num", "Nat"]), prelude) {
        edges[ops].insert(nat);
    }
    in_parts(paths, edges)
}

/// The module whose path is `path`.
fn module(paths: &[Vec<String>], path: &[&str]) -> Option<usize> {
    paths.iter().position(|q| !q.is_empty() && q.iter().eq(path.iter()))
}

/// Std's `Prelude`, if this is Std.
pub(crate) fn prelude(package: &str, paths: &[Vec<String>]) -> Option<usize> {
    if package != idyllic_rename::STD {
        return None;
    }
    paths.iter().position(|p| *p == [idyllic_rename::PRELUDE])
}

/// The names the prelude gives, each with the module it takes it from.
pub(crate) type Homes = Vec<(String, usize)>;

/// The names the prelude, module `p`, gives, each with the module it takes
/// it from: those its `use`s list, and for a `use` of all of a type's
/// constructors (`Std.Maybe.Maybe.*`), what that type's declaration writes.
pub(crate) fn given(paths: &[Vec<String>], tokens: &[&[Spanned<Token>]], p: usize) -> Homes {
    let mut out = Vec::new();
    for (i, w) in tokens[p].windows(2).enumerate() {
        let (Token::Use, Token::UpperIdent(x) | Token::QualUpper(x)) = (&w[0].node, &w[1].node) else { continue };
        // (`Std.Maybe`, by its path in the package)
        let path: Vec<&str> = x.split('.').skip(1).collect();
        if let Some(home) = module(paths, &path) {
            let listed = tokens[p][i + 2..].iter().take_while(|t| !matches!(t.node, Token::VSemi | Token::VRBrace));
            out.extend(listed.filter_map(|t| spelled(&t.node)).map(|x| (x.to_string(), home)));
        } else if let Some((ty, path)) = path.split_last() {
            if let Some(home) = module(paths, path) {
                out.extend(constructors(tokens[home], ty).map(|x| (x.to_string(), home)));
            }
        }
    }
    out
}

/// The constructors of the data type `ty`, and the types its declaration
/// writes.
fn constructors<'a>(tokens: &'a [Spanned<Token>], ty: &str) -> impl Iterator<Item = &'a str> {
    let named = |t: &Token| matches!(t, Token::UpperIdent(x) if x == ty);
    let at = tokens.windows(2).position(|w| w[0].node == Token::Data && named(&w[1].node)).unwrap_or(tokens.len());
    // (to the end of its line, or of the block of them after its `where`)
    let mut depth = 0;
    let declaration = tokens[at..].iter().take_while(move |t| {
        match t.node {
            Token::VLBrace => depth += 1,
            Token::VRBrace => depth -= 1,
            _ => {}
        }
        depth >= 0 && (depth > 0 || t.node != Token::VSemi)
    });
    declaration.filter(|t| !matches!(t.node, Token::LowerIdent(_))).filter_map(|t| spelled(&t.node))
}

/// The name a token is, if it is one.
fn spelled(t: &Token) -> Option<&str> {
    match t {
        Token::UpperIdent(x) | Token::LowerIdent(x) | Token::OpIdent(x) | Token::ConOpIdent(x) | Token::BacktickIdent(x) => Some(x),
        _ => None,
    }
}

/// The names of the prelude's that writing a token uses: the one it is, or
/// starts with (`Maybe.Just`), and those that what it is part of means.
fn written(t: &Token) -> Vec<&str> {
    match t {
        Token::QualUpper(x) | Token::QualLower(x) => x.split('.').next().into_iter().collect(),
        // a number is read with `fromInt` or `fromFloat`, and a literal in a
        // pattern compared with `==`
        Token::Int(_) => vec!["fromInt", "=="],
        Token::Float(_) => vec!["fromFloat", "=="],
        Token::Str(_) | Token::Char(_) => vec!["=="],
        // (a string's holes, `${x}` and `${x:?}`)
        Token::InterpStart(_) => vec!["display"],
        Token::ConOpIdent(x) if x == ":?" => vec!["debug"],
        Token::Comma => vec!["Pair"],
        // `#[1, 2]`
        Token::Hash => vec!["List", "Sequence"],
        t => spelled(t).into_iter().collect(),
    }
}

/// What module `i` of a package, with this text, imports: each module it
/// names, but for the prelude every module of Std has.
fn imported(package: &str, paths: &[Vec<String>], text: &str, i: usize) -> BTreeSet<usize> {
    let names = |j: usize| [paths[j].join("."), format!("{package}.{}", paths[j].join("."))];
    let modules: Vec<String> = paths.iter().filter(|p| !p.is_empty()).map(|p| p.join(".")).collect();
    (0..paths.len())
        .filter(|&j| j != i)
        .filter(|&j| match paths[j].is_empty() {
            // the root, by the package's name alone
            true => names_root(text, package, &modules),
            false => names(j).iter().any(|p| imports(text, p)),
        })
        .collect()
}

/// The parts of a package whose modules import each other so.
fn in_parts(paths: &[Vec<String>], edges: Vec<BTreeSet<usize>>) -> Vec<Part> {
    let n = paths.len();
    let edges: Vec<Vec<usize>> = edges.into_iter().map(|imports| imports.into_iter().collect()).collect();
    let mut comps = tarjan(&edges);
    // each module's place in an order where it comes after those it imports,
    // which is how a part's modules are checked: the root first, then each
    // after those it uses, so that a module's instances are there for the
    // searches of the modules that use it
    // (modules that import each other alike, by where they come)
    let mut rank = vec![0; n];
    for (i, c) in comps.iter().enumerate() {
        for &m in c {
            rank[m] = i;
        }
    }
    // the root's part takes in every part that reaches it
    let reaches_root = reaching(&edges, 0);
    let root = comps.iter().position(|c| c.contains(&0)).expect("the root is somewhere");
    let mut merged: BTreeSet<usize> = comps[root].iter().copied().collect();
    comps.retain(|c| {
        if c.iter().any(|m| reaches_root.contains(m)) {
            merged.extend(c.iter().copied());
            false
        } else {
            true
        }
    });
    comps.push(merged.into_iter().collect());
    // which part each module is in, and what each part imports
    let mut part_of = vec![0; n];
    for (k, c) in comps.iter().enumerate() {
        for &m in c {
            part_of[m] = k;
        }
    }
    let mut out: Vec<Part> = Vec::new();
    for (k, c) in comps.iter().enumerate() {
        let mut direct: BTreeSet<usize> = BTreeSet::new();
        for &m in c {
            direct.extend(edges[m].iter().map(|&j| part_of[j]).filter(|&p| p != k));
        }
        let mut all = direct.clone();
        for &d in &direct {
            all.extend(out[d].imports.iter().copied());
        }
        let mut modules = c.clone();
        modules.sort_unstable_by_key(|&m| (!paths[m].is_empty(), rank[m], m));
        out.push(Part { modules, imports: all.into_iter().collect(), root: k == comps.len() - 1 });
    }
    out
}

/// Whether a module written inside a file has the path of another module of
/// the package: the files are then one part, so that the renamer, which
/// reports it, sees both.
pub fn clash<P: std::borrow::Borrow<idyllic_ast::Program>>(paths: &[Vec<String>], programs: &[P]) -> bool {
    fn inner(at: &[String], p: &idyllic_ast::Program, out: &mut Vec<Vec<String>>) {
        for (name, q) in &p.modules {
            let mut path = at.to_vec();
            path.push(name.node.clone());
            inner(&path, q, out);
            out.push(path);
        }
    }
    let mut all: Vec<Vec<String>> = paths.to_vec();
    for (path, p) in paths.iter().zip(programs) {
        inner(path, p.borrow(), &mut all);
    }
    let n = all.len();
    all.sort();
    all.dedup();
    all.len() != n
}

/// Whether `text` names the root module, by the package's name alone: not
/// as the start of another module's path, `App.Syntax`.
fn names_root(text: &str, package: &str, modules: &[String]) -> bool {
    let mut from = 0;
    while let Some(at) = text[from..].find(package) {
        let start = from + at;
        let rest = &text[start + package.len()..];
        let after = rest.bytes().next();
        let follows = matches!(after, None | Some(b'.' | b' ' | b'\n' | b'\r' | b'(' | b'\t'));
        let named = after == Some(b'.') || text[..start].trim_end().ends_with("use");
        if follows && named && (start == 0 || !is_word(text.as_bytes()[start - 1])) {
            let under = rest.strip_prefix('.').map(|r| r.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.')).next().unwrap_or(""));
            let another = under.is_some_and(|u| modules.iter().any(|m| u == m || u.starts_with(&format!("{m}."))));
            if !another {
                return true;
            }
        }
        from = start + package.len();
    }
    false
}

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'\'' || b == b'.'
}

/// Whether `text` names the module at `path`: a `use` of it or of something
/// in it, or a name qualified with it.
fn imports(text: &str, path: &str) -> bool {
    let bytes = text.as_bytes();
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'\'' || b == b'.';
    let mut from = 0;
    while let Some(at) = text[from..].find(path) {
        let start = from + at;
        let end = start + path.len();
        let before = start == 0 || !word(bytes[start - 1]);
        let after = bytes.get(end).copied();
        let follows = matches!(after, None | Some(b'.' | b' ' | b'\n' | b'\r' | b'(' | b'\t'));
        // `use Odd`, `use Odd (odd)`, `Odd.odd`, `use Odd.*`
        let named = after == Some(b'.') || text[..start].trim_end().ends_with("use");
        if before && follows && named {
            return true;
        }
        from = end;
    }
    false
}

/// The SCCs of a graph, each after those it reaches (Tarjan's order).
fn tarjan(edges: &[Vec<usize>]) -> Vec<Vec<usize>> {
    struct T<'a> {
        edges: &'a [Vec<usize>],
        index: Vec<Option<usize>>,
        low: Vec<usize>,
        on: Vec<bool>,
        stack: Vec<usize>,
        next: usize,
        out: Vec<Vec<usize>>,
    }
    fn visit(t: &mut T<'_>, v: usize) {
        t.index[v] = Some(t.next);
        t.low[v] = t.next;
        t.next += 1;
        t.stack.push(v);
        t.on[v] = true;
        for &w in &t.edges[v] {
            match t.index[w] {
                None => {
                    visit(t, w);
                    t.low[v] = t.low[v].min(t.low[w]);
                }
                Some(i) if t.on[w] => t.low[v] = t.low[v].min(i),
                Some(_) => {}
            }
        }
        if Some(t.low[v]) == t.index[v] {
            let mut comp = Vec::new();
            while let Some(w) = t.stack.pop() {
                t.on[w] = false;
                comp.push(w);
                if w == v {
                    break;
                }
            }
            t.out.push(comp);
        }
    }
    let n = edges.len();
    let mut t = T { edges, index: vec![None; n], low: vec![0; n], on: vec![false; n], stack: Vec::new(), next: 0, out: Vec::new() };
    for v in 0..n {
        if t.index[v].is_none() {
            visit(&mut t, v);
        }
    }
    t.out
}

/// The nodes from which `to` can be reached.
fn reaching(edges: &[Vec<usize>], to: usize) -> BTreeSet<usize> {
    let mut seen = BTreeSet::from([to]);
    loop {
        let more: Vec<usize> = (0..edges.len()).filter(|v| !seen.contains(v) && edges[*v].iter().any(|w| seen.contains(w))).collect();
        if more.is_empty() {
            return seen;
        }
        seen.extend(more);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Vec<String> {
        if s.is_empty() { Vec::new() } else { s.split('.').map(String::from).collect() }
    }

    #[test]
    fn modules_that_import_each_other_are_one_part() {
        let paths = [p(""), p("Even"), p("Odd"), p("Util")];
        let texts = ["use Even (even)\n", "use Odd (odd)\nuse Util\n", "use Even (even)\n", "x = 1\n"];
        let ps = parts("Main", &paths, &texts);
        assert_eq!(ps.len(), 3, "{ps:?}");
        assert_eq!(ps[0].modules, [3]);
        assert_eq!(ps[1].modules, [1, 2]);
        assert_eq!(ps[1].imports, [0]);
        assert_eq!(ps[2], Part { modules: vec![0], imports: vec![0, 1], root: true });
    }

    #[test]
    fn a_module_that_names_the_root_is_in_its_part() {
        let paths = [p(""), p("Syntax"), p("Child")];
        let texts = ["use Child\n", "x = 1\n", "use App.Syntax\nuse App (shared)\n"];
        let ps = parts("App", &paths, &texts);
        assert_eq!(ps.iter().map(|p| p.modules.clone()).collect::<Vec<_>>(), [vec![1], vec![0, 2]]);
        // `App.Syntax` alone is the module, not the root
        let texts = ["use Child\n", "x = 1\n", "use App.Syntax\n"];
        assert_eq!(parts("App", &paths, &texts).len(), 3);
    }

    #[test]
    fn the_parts_come_before_the_root() {
        let paths = [p(""), p("A"), p("B")];
        let texts = ["use A\n", "x = Main.y\n", "Collections.List.map\n"];
        let ps = parts("Main", &paths, &texts);
        // `A` names no module `Main` here: the root has no path to name
        // and `A` names the root, `Main.y`, so it is in the root's part
        assert_eq!(ps.iter().map(|p| p.modules.clone()).collect::<Vec<_>>(), [vec![2], vec![0, 1]]);
    }

    #[test]
    fn a_qualified_name_is_an_import_and_a_longer_name_is_not() {
        assert!(imports("f = Odd.odd 3\n", "Odd"));
        assert!(imports("use Odd.*\n", "Odd"));
        assert!(!imports("f = Oddity.x\n", "Odd"));
        assert!(!imports("-- Odd numbers\n", "Odd"));
    }
}
