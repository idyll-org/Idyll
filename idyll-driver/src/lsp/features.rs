//! What the server answers about a file: each request of the protocol it
//! serves, from the file's package as last analysed (see [`super::state`]).
//!
//! Everything here is read from what `idyll names`, `idyll tree` and
//! `idyll rename` work from (crate::editor), so that the editor and those
//! commands never disagree.

use super::state::{guarded, Facts, Package};
use super::text::{uri_of, Encoding, Lines, Shift};
use crate::editor::names::{self, Index, Kind, Names, Occ, Target};
use crate::editor::tree;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// A file of the package, at a byte of it: what most requests ask about.
pub struct At<'a> {
    pub pkg: &'a Package,
    pub facts: &'a Facts,
    pub module: usize,
    pub text: &'a str,
    pub offset: usize,
    pub encoding: Encoding,
}

impl At<'_> {
    fn lines(&self) -> Lines<'_> {
        Lines::new(self.text, self.encoding)
    }

    fn names(&self) -> std::rc::Rc<Names> {
        self.facts.names(&self.pkg.read, self.module)
    }
}

/// Module `m`'s text as the analysis read it, as Idyll: a literate
/// module's code cells, blanked around, at the same offsets.
fn analysed_code(facts: &Facts, m: usize) -> std::borrow::Cow<'_, str> {
    let file = facts.analysis.sources.file(m);
    idyllic::literate::code(&file.name, &file.text)
}

/// Whether module `m` of the package is analysed as it is now.
pub fn current(pkg: &Package, facts: &Facts, m: usize) -> bool {
    facts.analysis.sources.files().get(m).is_some_and(|f| f.text == pkg.read.modules[m].text)
}

// --- names -----------------------------------------------------------------

/// The name written at byte `at` of module `m`: the innermost over it, or
/// one that ends at it (the cursor just after a name).
pub fn occ_at(index: &Index, m: usize, at: usize) -> Option<Occ> {
    index
        .in_module(m)
        .filter(|o| o.span.0 <= at && at < o.span.1)
        .min_by_key(|o| o.span.1 - o.span.0)
        .or_else(|| index.in_module(m).filter(|o| o.span.1 == at).min_by_key(|o| o.span.1 - o.span.0))
        .copied()
}

/// What a name means: the unique it was bound with, the binder's own where
/// it is a binding.
fn meaning(index: &Index, o: &Occ) -> usize {
    if o.binds { index.defined_at(o.module, o.span).unwrap_or(o.unique) } else { o.unique }
}

/// Where a name is defined, as a file and the bytes of the name there.
pub enum Home {
    /// in a module of the package
    Module(usize, (usize, usize)),
    /// in a file on disk: Std's, or the prelude's, written out
    File(PathBuf, String, (usize, usize)),
}

/// The module and name another package (or the prelude) gives `u` as.
fn external(at: &At, u: usize) -> Option<(String, String, Kind)> {
    let index = &at.facts.index;
    if let Some((m, x, k)) = index.external.get(&u) {
        return Some((m.clone(), x.clone(), *k));
    }
    let info = index.info.get(&u)?;
    (!index.own.contains(&u)).then(|| ("Prelude".to_string(), names::short(&info.text).to_string(), info.kind))
}

/// Where the name `u` is defined.
pub fn home_of(at: &At, u: usize) -> Option<Home> {
    if let Some(&(m, span)) = at.facts.index.binder.get(&u) {
        return Some(Home::Module(m, span));
    }
    let (module, name, kind) = external(at, u)?;
    // (a name another part of the package gives, where the part asked
    // about was read alone: where it is declared in that module)
    if let Some(m) = own_module(at, &module) {
        let text = &at.facts.analysis.sources.file(m).text;
        let span = declared(text, &name, kind)?;
        // (where it is bound, as the package read whole has it: a
        // definition's first equation, rather than its signature)
        return Some(Home::Module(m, equation(text, span, &name).unwrap_or(span)));
    }
    let (file, text) = source_of(&module)?;
    let span = declared(&text, &name, kind)?;
    Some(Home::File(file, text, span))
}

/// The module of the package that `module`, as [`external`] names one,
/// is: one of another part, where the part asked about was read alone.
fn own_module(at: &At, module: &str) -> Option<usize> {
    let read = &at.pkg.read;
    let path = if module == read.package { "" } else { module.strip_prefix(&format!("{}.", read.package))? };
    read.modules.iter().position(|m| m.path.join(".") == path)
}

/// The source of a module of Std, or of the prelude, as a file on disk (in
/// a directory of the user's cache, made for these sources): where going
/// to a definition Std gives lands.
pub fn source_of(module: &str) -> Option<(PathBuf, String)> {
    let (rel, text): (String, &str) = if module == "Prelude" {
        ("prelude.idl".to_string(), idyllic::pipeline::PRELUDE)
    } else {
        let path = if module == idyllic::stdlib::NAME { "" } else { module.strip_prefix("Std.")? };
        let (p, text) = idyllic::stdlib::MODULES.iter().find(|(p, _)| *p == path)?;
        let rel = if p.is_empty() { "Lib.idl".to_string() } else { format!("{}.idl", p.replace('.', "/")) };
        (rel, *text)
    };
    let dir = sources_dir()?;
    let file = dir.join(&rel);
    let is_file = std::fs::symlink_metadata(&file).is_ok_and(|m| m.is_file());
    if !is_file || std::fs::read_to_string(&file).ok().as_deref() != Some(text) {
        crate::user_dirs::ensure(file.parent()?).ok()?;
        replace(&file, text).ok()?;
    }
    Some((file, text.to_string()))
}

/// Put `text` at `file` by writing it beside it and renaming it over: what
/// was there, a link included, is replaced rather than written through.
fn replace(file: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .and_then(|mut f| f.write_all(text.as_bytes()))
        .and_then(|()| std::fs::rename(&tmp, file));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

/// The directory Std's sources are written out to: one for each set of
/// them, so that a server of another `idyll` never reads this one's.
fn sources_dir() -> Option<PathBuf> {
    let mut hash: u64 = 0xcbf29ce484222325;
    let mut eat = |s: &str| {
        for b in s.bytes() {
            hash ^= b as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
    };
    eat(idyllic::pipeline::PRELUDE);
    for (p, t) in idyllic::stdlib::MODULES {
        eat(p);
        eat(t);
    }
    Some(crate::user_dirs::cache_dir()?.join(format!("std-{hash:016x}")))
}

/// Where `name`, a `kind`, is declared in `text`: the name itself, in the
/// first declaration of it.
fn declared(text: &str, name: &str, kind: Kind) -> Option<(usize, usize)> {
    if kind == Kind::Derive {
        return derive_macro(text, name);
    }
    let t = tree::read("", text);
    let wanted = if names::is_operator(name) { format!("({name})") } else { name.to_string() };
    let member = matches!(kind, Kind::Constructor | Kind::Field | Kind::Operation | Kind::Method);
    let d = t.declarations.iter().find(|d| {
        let last = d.name.rsplit('.').next().unwrap_or(&d.name);
        let is_member = matches!(d.kind, "constructor" | "field" | "operation" | "method");
        (d.name == wanted || last == wanted) && is_member == member && !matches!(d.kind, "use" | "fixity")
    })?;
    name_in(text, d.span, name).or(Some(d.span))
}

/// Where `@derive_macro(name)` makes a function of `text` the derive
/// `name`: the name in it.
fn derive_macro(text: &str, name: &str) -> Option<(usize, usize)> {
    use idyllic_lexer::token::Token;
    let lexed = idyllic_lexer::tokenize(text);
    lexed.tokens.windows(4).find_map(|w| match [&w[0].node, &w[1].node, &w[2].node, &w[3].node] {
        [Token::At, Token::LowerIdent(a), Token::LParen, Token::UpperIdent(x)] if a == "derive_macro" && x == name => Some((w[3].span.start, w[3].span.end)),
        _ => None,
    })
}

/// Where the first equation of the definition whose name is at `span` of
/// `text` names it, if a signature comes first: the line after it that
/// starts with the name, not followed by a `:`.
fn equation(text: &str, span: (usize, usize), name: &str) -> Option<(usize, usize)> {
    let signature = text.get(span.0..)?.strip_prefix(name)?;
    if !signature.trim_start().starts_with(':') {
        return None;
    }
    let mut lines = text[span.0..].split_inclusive('\n');
    let mut at = span.0 + lines.next()?.len();
    for line in lines {
        let starts = line.strip_prefix(name).is_some_and(|after| after.chars().next().is_some_and(|c| c == ' ' || c == '\n' || c == '='));
        if starts && !line[name.len()..].trim_start().starts_with(':') {
            return Some((at, at + name.len()));
        }
        if !line.starts_with([' ', '\t', '\n']) && !line.starts_with(name) {
            return None;
        }
        at += line.len();
    }
    None
}

/// Where `name` is first written, as a whole name, in the bytes `span` of
/// `text`.
fn name_in(text: &str, (s, e): (usize, usize), name: &str) -> Option<(usize, usize)> {
    let part = text.get(s..e)?;
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '\'';
    let mut from = 0;
    while let Some(i) = part[from..].find(name) {
        let a = from + i;
        let b = a + name.len();
        let before = part[..a].chars().next_back();
        let after = part[b..].chars().next();
        let whole = if name.chars().all(word) {
            !before.is_some_and(word) && !after.is_some_and(word)
        } else {
            let op = |c: char| !word(c) && !c.is_whitespace() && !"()[]{},;`\"".contains(c);
            !before.is_some_and(op) && !after.is_some_and(op)
        };
        if whole {
            return Some((s + a, s + b));
        }
        from = b;
    }
    None
}

/// The `--` comment just above the declaration at byte `at` of `text` (above
/// its signature, for a value that has one), as markdown.
pub fn doc_comment(text: &str, at: usize) -> Option<String> {
    let t = tree::read("", text);
    // the declaration the byte is in, and the first of its id
    let d = t.declarations.iter().filter(|d| d.span.0 <= at && at <= d.span.1).min_by_key(|d| d.span.1 - d.span.0)?;
    let start = t.declarations.iter().filter(|e| e.id == d.id).map(|e| e.span.0).min().unwrap_or(d.span.0);
    let line_start = text[..start].rfind('\n').map_or(0, |i| i + 1);
    let mut lines: Vec<&str> = Vec::new();
    let mut end = line_start;
    while end > 0 {
        let above = text[..end - 1].rfind('\n').map_or(0, |i| i + 1);
        let line = text[above..end - 1].trim();
        match line.strip_prefix("--") {
            Some(rest) => {
                lines.push(rest.strip_prefix(' ').unwrap_or(rest).trim_end());
            }
            _ => break,
        }
        end = above;
    }
    if lines.is_empty() {
        return None;
    }
    lines.reverse();
    Some(lines.join("\n"))
}

// --- hover -----------------------------------------------------------------

pub fn hover(at: &At) -> Value {
    let index = &at.facts.index;
    let lines = at.lines();
    if let Some(o) = occ_at(index, at.module, at.offset) {
        let u = meaning(index, &o);
        let written = &at.text[o.span.0..o.span.1];
        let kind = index.info.get(&u).map(|i| i.kind).or_else(|| external(at, u).map(|e| e.2));
        let ty = names::type_of(&at.pkg.read, &at.facts.analysis, index, u);
        let shown_name = if names::is_operator(written) { format!("({written})") } else { written.to_string() };
        let mut out = match &ty {
            Some(t) => format!("```idyll\n{shown_name} : {t}\n```"),
            None => format!("```idyll\n{shown_name}\n```"),
        };
        let whose = match index.binder.get(&u) {
            Some(&(m, _)) if m == at.module => None,
            Some(&(m, _)) => {
                let path = &at.pkg.read.modules[m].path;
                Some(if path.is_empty() { at.pkg.read.package.clone() } else { path.join(".") })
            }
            None => external(at, u).map(|e| match own_module(at, &e.0) {
                Some(m) => {
                    let path = &at.pkg.read.modules[m].path;
                    if path.is_empty() { at.pkg.read.package.clone() } else { path.join(".") }
                }
                None => e.0,
            }),
        };
        if let Some(k) = kind {
            out.push_str(&format!("\n\n*{}*", k.as_str()));
            if let Some(w) = whose {
                out.push_str(&format!(" in `{w}`"));
            }
        }
        let doc = match home_of(at, u).filter(|_| !kind.is_some_and(Kind::local)) {
            Some(Home::Module(m, span)) => doc_comment(&analysed_code(at.facts, m), span.0),
            Some(Home::File(file, text, span)) => doc_comment(&idyllic::literate::code(&file.to_string_lossy(), &text), span.0),
            None => None,
        };
        if let Some(doc) = doc {
            out.push_str("\n\n---\n\n");
            out.push_str(&doc);
        }
        return json!({ "contents": { "kind": "markdown", "value": out }, "range": lines.range(o.span) });
    }
    // a term that is no name: its type, the innermost the checker gave one;
    // and over a space or a comment, nothing
    if in_trivia(at.text, at.offset) {
        return Value::Null;
    }
    match term_type(at) {
        Some((span, ty)) => json!({
            "contents": { "kind": "markdown", "value": format!("```idyll\n{ty}\n```") },
            "range": lines.range(span),
        }),
        None => Value::Null,
    }
}

/// Whether the byte `at` of `text` is in a space or a comment, or past
/// every token.
fn in_trivia(text: &str, at: usize) -> bool {
    fn leaf_at(n: &tree::Node, at: usize) -> Option<&tree::Node> {
        if n.leaf {
            return (n.span.0 <= at && at < n.span.1).then_some(n);
        }
        n.children.iter().find_map(|c| leaf_at(c, at))
    }
    let t = tree::read("", text);
    leaf_at(&t.root, at).is_none_or(|l| matches!(l.kind.as_str(), "Whitespace" | "Comment"))
}

/// The innermost term over the cursor that the checker gave a type, and it.
fn term_type(at: &At) -> Option<((usize, usize), String)> {
    let analysis = &at.facts.analysis;
    let checked = analysis.checked.as_ref()?;
    let base = analysis.sources.file(at.module).base;
    let here = base + at.offset;
    let mut best: Option<((usize, usize), usize)> = None;
    for id in 0..analysis.spans.len() {
        let Some(span) = analysis.spans.get(idyllic_hir::NodeId(id)) else { continue };
        if span.start > here || here > span.end || span.end > base + at.text.len() || span.start < base {
            continue;
        }
        if checked.node_types.get(id).is_some_and(Option::is_some) && best.is_none_or(|(b, _)| span.end - span.start < b.1 - b.0) {
            best = Some(((span.start, span.end), id));
        }
    }
    let ((s, e), id) = best?;
    let ty = checked.node_types[id].clone()?.zonked(&checked.meta_solutions);
    if ty.mentions_error() {
        return None;
    }
    Some(((s - base, e - base), ty.to_string()))
}

// --- going to a definition, and its uses -------------------------------------

/// A place as the protocol has a location, in the package's module `m` or a
/// file on disk.
fn location(at: &At, home: &Home, docs: &HashMap<PathBuf, String>) -> Value {
    match home {
        Home::Module(m, span) => {
            let disk = &at.pkg.read.modules[*m].disk;
            let text = &at.facts.analysis.sources.file(*m).text;
            json!({ "uri": uri_for(disk, docs), "range": Lines::new(text, at.encoding).range(*span) })
        }
        Home::File(file, text, span) => json!({ "uri": uri_of(file), "range": Lines::new(text, at.encoding).range(*span) }),
    }
}

/// The URI the editor knows a file by, if it has it open.
fn uri_for(disk: &Path, docs: &HashMap<PathBuf, String>) -> String {
    docs.get(disk).cloned().unwrap_or_else(|| uri_of(disk))
}

/// Where the name at the cursor is defined: what [`definition`] answers, as
/// a place rather than the protocol's location, for a caller in the same
/// process (the notebook).
pub fn definition_home(at: &At) -> Option<Home> {
    let index = &at.facts.index;
    let o = occ_at(index, at.module, at.offset)?;
    home_of(at, meaning(index, &o))
}

pub fn definition(at: &At, docs: &HashMap<PathBuf, String>) -> Value {
    let index = &at.facts.index;
    let Some(o) = occ_at(index, at.module, at.offset) else { return Value::Null };
    // (a `use` that brings a type and the derive of its name goes to both)
    let mut meant = vec![meaning(index, &o)];
    let derive = |u: usize| index.info.get(&u).map(|i| i.kind).or_else(|| external(at, u).map(|e| e.2)) == Some(Kind::Derive);
    for other in index.in_module(at.module).filter(|x| !x.binds && x.span == o.span) {
        if !meant.contains(&other.unique) && (derive(other.unique) || derive(meant[0])) {
            meant.push(other.unique);
        }
    }
    let homes: Vec<Value> = meant.into_iter().filter_map(|u| home_of(at, u)).map(|home| location(at, &home, docs)).collect();
    if homes.is_empty() { Value::Null } else { Value::Array(homes) }
}

pub fn references(at: &At, declaration: bool, docs: &HashMap<PathBuf, String>) -> Value {
    let index = &at.facts.index;
    let Some(o) = occ_at(index, at.module, at.offset) else { return Value::Null };
    let u = meaning(index, &o);
    // what is bound at the binder's place is the same name (a trait's
    // method and its record's field)
    let mut same: HashSet<usize> = HashSet::from([u]);
    if let Some(&(m, span)) = index.binder.get(&u) {
        same.extend(index.occs.iter().filter(|x| x.binds && x.module == m && x.span == span).map(|x| x.unique));
    }
    let mut places: Vec<(usize, (usize, usize))> =
        index.occs.iter().filter(|x| same.contains(&x.unique) && (declaration || !x.binds)).map(|x| (x.module, x.span)).collect();
    places.sort();
    places.dedup();
    Value::Array(places.into_iter().map(|(m, span)| location(at, &Home::Module(m, span), docs)).collect())
}

/// The uses of the name at the cursor in this file, for the editor to mark.
pub fn highlights(at: &At) -> Value {
    let index = &at.facts.index;
    let Some(o) = occ_at(index, at.module, at.offset) else { return Value::Null };
    let u = meaning(index, &o);
    let lines = at.lines();
    let mut spans: Vec<((usize, usize), bool)> =
        index.in_module(at.module).filter(|x| meaning(index, x) == u).map(|x| (x.span, x.binds)).collect();
    spans.sort();
    spans.dedup_by_key(|s| s.0);
    Value::Array(spans.into_iter().map(|(span, binds)| json!({ "range": lines.range(span), "kind": if binds { 3 } else { 2 } })).collect())
}

// --- renaming --------------------------------------------------------------

pub fn prepare_rename(at: &At) -> Result<Value, String> {
    let index = &at.facts.index;
    let o = occ_at(index, at.module, at.offset).ok_or("there is no name here to rename")?;
    let u = meaning(index, &o);
    if !index.own.contains(&u) {
        let whose = external(at, u).map_or("the prelude".to_string(), |e| e.0);
        return Err(format!("`{}` is defined outside the package, in {whose}, and cannot be renamed here", &at.text[o.span.0..o.span.1]));
    }
    Ok(json!({ "range": at.lines().range(o.span), "placeholder": &at.text[o.span.0..o.span.1] }))
}

pub fn rename(at: &At, to: &str, docs: &HashMap<PathBuf, String>) -> Result<Value, String> {
    let edits = crate::editor::rename::rename_in(&at.pkg.read, at.module, at.offset, to)?;
    let mut by_file: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for e in &edits {
        let Some(m) = at.pkg.module_of(&e.disk) else { continue };
        let text = &at.pkg.read.modules[m].text;
        let range = Lines::new(text, at.encoding).range(e.span);
        by_file.entry(uri_for(&e.disk, docs)).or_default().push(json!({ "range": range, "newText": e.text }));
    }
    Ok(json!({ "changes": by_file }))
}

// --- completion ------------------------------------------------------------

/// The protocol's kind of completion for a kind of name.
fn completion_kind(k: Kind, ty: Option<&str>) -> u32 {
    match k {
        Kind::Parameter | Kind::Pattern | Kind::Let => 6,
        Kind::Value if ty.is_some_and(|t| t.contains("->")) => 3,
        Kind::Value | Kind::Instance => 6,
        Kind::Operation => 23,
        Kind::Constructor => 20,
        Kind::Field => 5,
        Kind::Method => 2,
        Kind::Effect => 8,
        Kind::Type => 7,
        Kind::Trait | Kind::Derive => 8,
    }
}

const KEYWORDS: &[&str] = &[
    "module", "use", "data", "codata", "record", "trait", "instance", "effect", "handle", "with", "let", "in", "where", "case", "cocase", "of",
    "if", "then", "else", "and", "or", "infixl", "infixr", "infix", "Type",
];

/// What may be written at the cursor. `facts` is the package analysed as it
/// is now, if this module parses, or as it was when it last did: a file half
/// written is completed from what it was.
///
/// Each offer replaces the word being written, from its start to the cursor
/// (a path's last segment only), and is filtered by its label as more is
/// typed. Where the cursor is asks for one of:
///
/// - after `x |>`: what `x` can be piped into (`x |> f` is `f x`): a
///   function that takes it as its only argument, or as its last
///   (`xs |> foldl f z`), then one that takes it first of several; those
///   that take its own type before those that take any; and among each,
///   what the module of its type gives (`V.map` after a `Vector`, under the
///   file's alias for that module), then what is nearer. After `x |> V.`,
///   what of `V` it can be piped into, ranked the same;
/// - in `@derive( )`, the derives in scope, the compiler's own among them;
/// - in a `use`'s path, the modules under what is written; in its `( )`,
///   what that module gives;
/// - after `Q.`: what the module `Q` names (by its path or its alias)
///   gives, or the constructors of the type `Q`;
/// - anywhere else, the names in scope.
pub fn completion(at: &At) -> Value {
    let text = at.text;
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '\'';
    let start = text[..at.offset].char_indices().rev().take_while(|(_, c)| word(*c)).last().map_or(at.offset, |(i, _)| i);
    let lines = at.lines();
    let range = lines.range((start, at.offset));
    let finish = |items: Vec<Value>, incomplete: bool| -> Value {
        let items: Vec<Value> = items
            .into_iter()
            .map(|mut i| {
                let label = i["label"].as_str().unwrap_or("").to_string();
                // (a qualified offer, `V.map`, is filtered by its last
                // segment, which is what is typed)
                if i.get("filterText").is_none() {
                    i["filterText"] = Value::String(label.clone());
                }
                i["textEdit"] = json!({ "range": range, "newText": label });
                i
            })
            .collect();
        json!({ "isIncomplete": incomplete, "items": items })
    };
    let line_start = text[..start].rfind('\n').map_or(0, |i| i + 1);
    let line = &text[line_start..start];
    // a `use`
    if let Some(rest) = line.trim_start().strip_prefix("use ") {
        if let Some((path, _)) = rest.split_once('(') {
            let path = path.split_whitespace().next().unwrap_or("").trim_end_matches('.');
            return finish(members(at, path), false);
        }
        let segments: Vec<&str> = rest.trim().split('.').filter(|s| !s.is_empty()).collect();
        return finish(modules_under(at, &segments), false);
    }
    let before = &text[..start];
    // a derive
    if let Some(items) = derives(at, before) {
        return finish(items, false);
    }
    // a pipe
    if let Some(head) = before.trim_end().strip_suffix("|>") {
        let pipe_at = head.len();
        if let Some(items) = piped(at, pipe_at, start, None) {
            return finish(items, true);
        }
    }
    // `Mod.Path.` or `Type.` before it
    if let Some(q) = before.strip_suffix('.') {
        let qstart = q.char_indices().rev().take_while(|(_, c)| word(*c) || *c == '.').last().map_or(q.len(), |(i, _)| i);
        let qualifier = &q[qstart..];
        if qualifier.chars().next().is_some_and(char::is_uppercase) {
            // `x |> V.`: what of `V` the value can be piped into
            if let Some(head) = q[..qstart].trim_end().strip_suffix("|>")
                && let Some(items) = piped(at, head.len(), qstart, Some(qualifier))
            {
                return finish(items, true);
            }
            return finish(members(at, qualifier), false);
        }
    }
    let items = in_scope(at).into_iter().map(|c| c.item()).collect();
    finish(items, false)
}

/// What may be derived, where `before` ends in a `@derive(` that is still
/// open: the compiler's own, and the derives the file's `use`s bring; after
/// `D.`, those of the module `D`.
fn derives(at: &At, before: &str) -> Option<Vec<Value>> {
    let (_, written) = before.rsplit_once("@derive(")?;
    if !written.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '\'' | '.' | ',') || c.is_whitespace()) {
        return None;
    }
    let index = &at.facts.index;
    let item = |name: &str| json!({ "label": name, "kind": completion_kind(Kind::Derive, None) });
    let all = names::given_by(&at.pkg.read);
    let given = |path: &str| -> Vec<String> {
        let here = all.iter().filter(|(m, _)| m == path).filter_map(|(_, u)| index.external.get(u));
        here.filter(|(_, _, k)| *k == Kind::Derive).map(|(_, x, _)| x.clone()).collect()
    };
    let last = written.rsplit([',', ' ', '\n']).next().unwrap_or("");
    let mut found: Vec<String> = match last.strip_suffix('.') {
        Some(q) => given(imports(at.text).get(q).map_or(q, String::as_str)),
        None => {
            let mut found: Vec<String> = idyllic_parser::BUILTIN_DERIVES.iter().map(|x| x.to_string()).collect();
            // those a `use` lists, and all of a module used whole
            for r in &at.names().references {
                if let Target::External { name, kind: Kind::Derive, .. } = &r.target {
                    found.push(name.clone());
                }
            }
            for path in at.text.lines().filter_map(|l| l.trim().strip_prefix("use ")).filter(|p| !p.contains([' ', '('])) {
                found.extend(given(path.trim_end_matches(".*")));
            }
            found
        }
    };
    found.sort();
    found.dedup();
    Some(found.iter().map(|x| item(x)).collect())
}

/// A name that may be offered: what it is, and its type.
struct Offer {
    label: String,
    kind: u32,
    detail: Option<String>,
    rank: String,
    /// what it names, where it is a name of the package or one it reaches
    unique: Option<usize>,
}

impl Offer {
    fn item(&self) -> Value {
        let mut item = json!({ "label": self.label, "kind": self.kind, "sortText": format!("{}{}", self.rank, self.label) });
        if let Some(d) = &self.detail {
            item["detail"] = Value::String(d.clone());
        }
        item
    }
}

/// The names in scope at the cursor: the locals of the definition it is
/// in, the file's own, what it uses from elsewhere, the prelude's, and the
/// keywords; one of each label, in that order.
fn in_scope(at: &At) -> Vec<Offer> {
    let text = at.text;
    let index = &at.facts.index;
    let fresh = current(at.pkg, at.facts, at.module);
    let names = at.names();
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<Offer> = Vec::new();
    let mut put = |label: &str, kind: u32, detail: Option<&str>, rank: &str, unique: Option<usize>| {
        if label.is_empty() || label.starts_with('#') || label.contains('.') {
            return;
        }
        let label = if names::is_operator(label) { format!("({label})") } else { label.to_string() };
        if seen.insert(label.clone()) {
            out.push(Offer { label, kind, detail: detail.map(str::to_string), rank: rank.to_string(), unique });
        }
    };
    let unique_at = |span: (usize, usize)| index.defined_at(at.module, span);
    // the locals of the definition the cursor is in
    let analysed_text = &*analysed_code(at.facts, at.module);
    let now = tree::read("", text);
    let enclosing = now.declarations.iter().filter(|d| !d.id.contains('/') && d.span.0 <= at.offset).max_by_key(|d| d.span.0);
    let then = tree::read("", analysed_text);
    let spans: Vec<(usize, usize)> = match enclosing {
        // (where it is in the text analysed: the same, or, from a text that
        // since changed, what has its id)
        Some(d) if fresh => vec![(d.span.0, at.offset)],
        Some(d) => then.declarations.iter().filter(|e| e.id == d.id).map(|e| e.span).collect(),
        None => Vec::new(),
    };
    for d in names.definitions.iter().filter(|d| d.kind.local()) {
        if spans.iter().any(|&(s, e)| s <= d.span.0 && d.span.1 <= e) {
            put(&d.name, completion_kind(d.kind, d.ty.as_deref()), d.ty.as_deref(), "0", unique_at(d.span));
        }
    }
    // what the definition being written binds, where it does not parse
    // yet and so was never analysed
    if !fresh {
        for x in written_binders(&text[item_start(text, at.offset)..at.offset]) {
            put(&x, 6, None, "0", None);
        }
    }
    // the file's own
    for d in names.definitions.iter().filter(|d| !d.kind.local() && !matches!(d.kind, Kind::Instance | Kind::Derive)) {
        put(&d.name, completion_kind(d.kind, d.ty.as_deref()), d.ty.as_deref(), "1", unique_at(d.span));
    }
    // what it uses from elsewhere: what it imports
    for r in &names.references {
        if let Target::External { name, kind, ty, .. } = &r.target
            && *kind != Kind::Derive
        {
            let u = index.in_module(at.module).find(|o| o.span == r.span).map(|o| o.unique);
            put(name, completion_kind(*kind, ty.as_deref()), ty.as_deref(), "2", u);
        }
    }
    // the prelude's
    for (u, info) in &index.info {
        if index.own.contains(u) || info.kind.local() || index.external.contains_key(u) || info.kind == Kind::Instance {
            continue;
        }
        if info.parent.is_some() && !matches!(info.kind, Kind::Constructor | Kind::Method | Kind::Operation) {
            continue;
        }
        let ty = names::type_of(&at.pkg.read, &at.facts.analysis, index, *u);
        put(names::short(&info.text), completion_kind(info.kind, ty.as_deref()), ty.as_deref(), "3", Some(*u));
    }
    for k in KEYWORDS {
        put(k, 14, None, "4", None);
    }
    out
}

/// After `x |>`, `pipe_at` being where the `|>` is and `start` where the
/// name being written starts (after `x |> Q.`, where the qualifier starts,
/// and `qualified` is `Q`): what `x` can be piped into, ranked, or None if
/// the type of `x` cannot be told.
///
/// What can take `x` is told by the checker's types as a search compares
/// them ([`crate::find::shape`]): implicit and `auto` binders are not
/// arguments, and grades and effects are left out, so `xs |> show` is
/// offered after `xs : List Int` though `show` asks for `Display a`, and an
/// effectful step as readily as a pure one. Each offer's `sortText` is its
/// fit, then where it is from, then its name:
///
/// - the fit: `0` takes `x`'s own type as its only argument or its last,
///   `1` as the first of several (a function given `x` alone, still to be
///   given the rest), `2` and `3` the same for one that takes any type
///   there (`id`, `show`);
/// - where from: `0` the module that declares `x`'s type (Std's
///   `Collections.Vector` for a `Vector`), then the definition's locals, the
///   file's own, what it imports, the prelude's.
///
/// The type's module's functions are offered under the file's alias for
/// that module (`V.map`), or its whole path, where they are not in scope
/// unqualified; such an offer is filtered by its last segment.
///
/// A half-written pipe does not parse, so the file is read with the pipe and
/// the name after it taken out, and `x` is then a term like any other.
fn piped(at: &At, pipe_at: usize, start: usize, qualified: Option<&str>) -> Option<Vec<Value>> {
    use crate::find::shape::{rename, Sig, Subst, Ty, DECL};
    let text = at.text;
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '\'' || c == '.';
    let word_end = text[start..].char_indices().find(|(_, c)| !word(*c)).map_or(text.len(), |(i, _)| start + i);
    let lhs_end = text[..pipe_at].trim_end().len();
    let repaired = format!("{}{}", &text[..lhs_end], &text[word_end..]);
    let read = &at.pkg.read;
    let mut texts: Vec<String> = read.modules.iter().map(|m| m.text.clone()).collect();
    texts[at.module] = repaired;
    // (read as the answer it completes was: its part alone, if the
    // package is read in parts)
    let parted = at.pkg.parted.then(|| guarded(|| read.focus(&mut at.pkg.memory.borrow_mut(), at.module, Some(&texts))).ok()).flatten();
    let analysis = match parted {
        Some(idyllic::editing::Focused::Part(a)) => a,
        _ => read.analyse(Some(&texts), true),
    };
    let checked = analysis.checked.as_ref()?;
    let base = analysis.sources.file(at.module).base;
    let bound = base + term_start(text, lhs_end);
    // the largest term ending where `x` does, and no further back than it
    let mut best: Option<(usize, usize)> = None;
    for id in 0..analysis.spans.len() {
        let Some(span) = analysis.spans.get(idyllic_hir::NodeId(id)) else { continue };
        if span.end != base + lhs_end || span.start < bound {
            continue;
        }
        if checked.node_types.get(id).is_some_and(Option::is_some) && best.is_none_or(|(s, _)| span.start < s) {
            best = Some((span.start, id));
        }
    }
    let (_, id) = best?;
    let ty = checked.node_types[id].clone()?.zonked(&checked.meta_solutions);
    if ty.mentions_error() {
        return None;
    }
    let value = Sig::of_core(&ty).as_ty();
    // what is in scope is told from this reading too, which has the file as
    // it is now but for the pipe, where the last that parsed may be older
    let facts = Facts::of(read, analysis);
    let (analysis, index) = (&facts.analysis, &facts.index);
    let now = At { pkg: at.pkg, facts: &facts, module: at.module, text: at.text, offset: at.offset, encoding: at.encoding };
    // the modules that declare the value's type, as a `use` writes them
    let home: HashSet<String> = match &value {
        Ty::Con(name, _) => index
            .external
            .values()
            .filter(|(_, n, k)| *k == Kind::Type && n == name)
            .map(|(m, ..)| m.clone())
            .collect(),
        _ => HashSet::new(),
    };
    // how a function takes the value: as its only or last argument, or the
    // first of several; and whether as itself or as any type at all
    let fit = |sig: &Sig| -> Option<u8> {
        let takes = |arg: &Ty| -> Option<bool> {
            let exact = !matches!(arg, Ty::Var(_)) || matches!(value, Ty::Var(_));
            let mut s = Subst::rigid();
            s.unify(&value, &rename(arg, DECL)).then_some(exact)
        };
        let n = sig.args.len();
        let last = sig.args.last().and_then(takes).map(|exact| (exact, true));
        let first = if n > 1 { sig.args.first().and_then(takes).map(|exact| (exact, false)) } else { None };
        // the better of the two: exact before any, natural before first
        let tier = |(exact, natural): (bool, bool)| u8::from(!exact) * 2 + u8::from(!natural);
        [last, first].into_iter().flatten().map(tier).min()
    };
    let core = |u: usize| names::core_type_of(read, analysis, index, u).map(|t| Sig::of_core(&t));
    let mut ranked: Vec<(String, Value)> = Vec::new();
    let mut push = |rank: u8, near: &str, label: String, filter: Option<&str>, kind: u32, detail: Option<String>| {
        let sort = format!("{rank}{near}{label}");
        let mut item = json!({ "label": label, "kind": kind, "sortText": sort });
        if let Some(f) = filter {
            item["filterText"] = Value::String(f.to_string());
        }
        if let Some(d) = detail {
            item["detail"] = Value::String(d);
        }
        ranked.push((sort, item));
    };
    let near = |u: usize, otherwise: &str| -> String {
        if index.external.get(&u).is_some_and(|(m, ..)| home.contains(m)) { "0".to_string() } else { format!("{}", otherwise.parse::<u8>().unwrap_or(4) + 1) }
    };
    let public = names::public_externals(read);
    let pipeable = |name: &str, kind: Kind| !name.starts_with('#') && !names::is_operator(name) && matches!(kind, Kind::Value | Kind::Method | Kind::Operation | Kind::Constructor);
    match qualified {
        // after `Q.`: what that module gives, by its last segment
        Some(q) => {
            let path = imports(text).get(q).cloned().unwrap_or_else(|| q.to_string());
            for (u, (module, name, kind)) in &index.external {
                if *module != path || !public.contains(u) || !pipeable(name, *kind) {
                    continue;
                }
                let Some(rank) = core(*u).as_ref().and_then(fit) else { continue };
                let detail = names::type_of(read, analysis, index, *u);
                push(rank, &near(*u, "1"), name.clone(), None, completion_kind(*kind, detail.as_deref()), detail);
            }
        }
        None => {
            let mut offered: HashSet<usize> = HashSet::new();
            // (an operator is written between its arguments, not after a pipe)
            for offer in in_scope(&now).into_iter().filter(|o| !o.label.starts_with('(')) {
                let Some(u) = offer.unique else { continue };
                let Some(rank) = core(u).as_ref().and_then(fit) else { continue };
                offered.insert(u);
                push(rank, &near(u, &offer.rank), offer.label.clone(), None, offer.kind, offer.detail.clone());
            }
            // the type's module's functions not in scope unqualified, under
            // the file's alias for the module or its path
            let aliases = imports(text);
            for (u, (module, name, kind)) in &index.external {
                if !home.contains(module) || !public.contains(u) || offered.contains(u) || !pipeable(name, *kind) || *kind == Kind::Constructor {
                    continue;
                }
                let Some(rank) = core(*u).as_ref().and_then(fit) else { continue };
                let alias = aliases.iter().filter(|(a, p)| *p == module && *a != module).map(|(a, _)| a.as_str()).min_by_key(|a| a.len());
                let label = format!("{}.{name}", alias.unwrap_or(module));
                let detail = names::type_of(read, analysis, index, *u);
                push(rank, "0", label, Some(name), completion_kind(*kind, detail.as_deref()), detail);
            }
        }
    }
    ranked.sort_by(|a, b| a.0.cmp(&b.0));
    Some(ranked.into_iter().map(|(_, v)| v).collect())
}

/// Where the term that ends at `end` can start at the earliest: just after
/// the `=`, `(`, `,`, `->`, or the `let`, `in`, `then`, `else` or `of`, at its
/// own depth of brackets, that comes before it in its item.
fn term_start(text: &str, end: usize) -> usize {
    use idyllic_lexer::token::Token;
    let from = item_start(text, end);
    let lexed = idyllic_lexer::tokenize(&text[from..end]);
    let mut depth: i32 = 0;
    let mut start = from;
    for t in &lexed.tokens {
        match &t.node {
            Token::LParen | Token::LBracket | Token::LBrace => {
                depth += 1;
                if depth > 0 {
                    // (an opening that is not closed before the end)
                    start = from + t.span.end;
                }
            }
            Token::RParen | Token::RBracket | Token::RBrace => depth -= 1,
            Token::Eq | Token::Comma | Token::RArrow | Token::Let | Token::In | Token::Then | Token::Else | Token::Of | Token::Semi => {
                start = from + t.span.end;
            }
            _ => {}
        }
    }
    start
}

/// The modules under the path `segments`, for a `use`: each one segment
/// further on, as written there.
fn modules_under(at: &At, segments: &[&str]) -> Vec<Value> {
    let mut paths: HashSet<String> = HashSet::new();
    for (p, _) in idyllic::stdlib::MODULES {
        paths.insert(if p.is_empty() { "Std".to_string() } else { format!("Std.{p}") });
    }
    for (m, ..) in at.facts.index.external.values() {
        paths.insert(m.clone());
    }
    for m in &at.pkg.read.modules {
        if !m.path.is_empty() {
            paths.insert(m.path.join("."));
        }
    }
    let mut next: BTreeMap<String, Value> = BTreeMap::new();
    for path in paths {
        let parts: Vec<&str> = path.split('.').collect();
        if parts.len() > segments.len() && parts[..segments.len()] == *segments {
            let label = parts[segments.len()].to_string();
            next.entry(label.clone()).or_insert_with(|| json!({ "label": label, "kind": 9 }));
        }
    }
    next.into_values().collect()
}

/// Where the item the byte `at` is in starts: the last line before it that
/// starts at the first column, and not with a comment.
fn item_start(text: &str, at: usize) -> usize {
    let mut start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    loop {
        let line = &text[start..];
        if line.starts_with(|c: char| !c.is_whitespace()) && !line.starts_with("--") {
            return start;
        }
        if start == 0 {
            return 0;
        }
        start = text[..start - 1].rfind('\n').map_or(0, |i| i + 1);
    }
}

/// The names `text`, the start of a definition, binds as it is written:
/// its name and parameters, before its `=`; each `let`'s; each lambda's;
/// each alternative's pattern's. (Read from its tokens alone: it need not
/// parse.)
pub fn written_binders(text: &str) -> Vec<String> {
    use idyllic_lexer::token::Token;
    let lexed = idyllic_lexer::tokenize(text);
    let mut out = Vec::new();
    // whether the names now are bound: before the first `=`, after `let`
    // to its `=`, after `\` or `|` to `->`
    let mut binding = true;
    for t in &lexed.tokens {
        match &t.node {
            Token::LowerIdent(x) if binding => {
                if !out.contains(x) {
                    out.push(x.clone());
                }
            }
            Token::Let | Token::BackSlash | Token::Bar | Token::Of => binding = true,
            Token::Eq | Token::RArrow | Token::In => binding = false,
            _ => {}
        }
    }
    out
}

/// The modules `use` names in a file, by what the file calls each: its
/// alias, or its path.
pub fn imports(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for line in text.lines() {
        let Some(rest) = line.trim_start().strip_prefix("use ") else { continue };
        let mut words = rest.split_whitespace();
        let Some(path) = words.next() else { continue };
        let path = path.trim_end_matches(['(', '.']);
        out.insert(path.to_string(), path.to_string());
        if words.next() == Some("as")
            && let Some(alias) = words.next()
        {
            let alias = alias.trim_end_matches(|c: char| !(c.is_alphanumeric() || c == '_'));
            out.insert(alias.to_string(), path.to_string());
        }
    }
    out
}

/// What the module the file calls `qualifier` gives.
fn members(at: &At, qualifier: &str) -> Vec<Value> {
    let path = imports(at.text).get(qualifier).cloned().unwrap_or_else(|| qualifier.to_string());
    let index = &at.facts.index;
    let mut items: BTreeMap<String, Value> = BTreeMap::new();
    let mut put = |name: &str, kind: Kind, ty: Option<String>| {
        if name.starts_with('#') || kind.local() || kind == Kind::Instance {
            return;
        }
        let label = if names::is_operator(name) { format!("({name})") } else { name.to_string() };
        let mut item = json!({ "label": label, "kind": completion_kind(kind, ty.as_deref()) });
        if let Some(t) = ty {
            item["detail"] = Value::String(t);
        }
        items.entry(label).or_insert(item);
    };
    // another package's module: what it gives anyone, not its own
    let public = names::public_externals(&at.pkg.read);
    // (a derive after a type of its name, which is offered as it is)
    let mut given: Vec<_> = index.external.iter().collect();
    given.sort_by_key(|(u, (.., kind))| (*kind == Kind::Derive, **u));
    let on: HashSet<usize> = names::given_by(&at.pkg.read).into_iter().filter(|(m, _)| *m == path).map(|(_, u)| u).collect();
    for (u, (module, name, kind)) in given {
        if (*module == path && public.contains(u)) || on.contains(u) {
            put(name, *kind, names::type_of(&at.pkg.read, &at.facts.analysis, index, *u));
        }
    }
    // a type's constructors, `Shape.Circle`
    let short = qualifier.rsplit('.').next().unwrap_or(qualifier);
    for (t, info) in &index.info {
        if info.kind != Kind::Type || names::short(&info.text) != short {
            continue;
        }
        for (u, c) in &index.info {
            if c.kind == Kind::Constructor && c.parent == Some(*t) {
                put(names::short(&c.text), c.kind, names::type_of(&at.pkg.read, &at.facts.analysis, index, *u));
            }
        }
    }
    // one of the package's own
    let read = &at.pkg.read;
    let own = path.strip_prefix(&format!("{}.", read.package)).unwrap_or(&path);
    let m = read.modules.iter().position(|m| m.path.join(".") == own || (m.path.is_empty() && path == read.package));
    if let Some(m) = m {
        for (u, &(bm, _)) in &index.binder {
            if bm != m {
                continue;
            }
            if let Some(info) = index.info.get(u).filter(|i| i.parent.is_none() || matches!(i.kind, Kind::Constructor)) {
                put(names::short(&info.text), info.kind, names::type_of(read, &at.facts.analysis, index, *u));
            }
        }
    }
    items.into_values().collect()
}

// --- the file's outline ----------------------------------------------------

fn symbol_kind(kind: &str) -> u32 {
    match kind {
        "value" => 12,
        "type" => 5,
        "effect" => 11,
        "trait" => 11,
        "instance" => 19,
        "constructor" => 22,
        "field" => 8,
        "operation" => 6,
        "method" => 6,
        _ => 13,
    }
}

pub fn document_symbols(text: &str, encoding: Encoding) -> Value {
    let t = tree::read("", text);
    let lines = Lines::new(text, encoding);
    // one symbol for each id: a signature with its equations
    let mut order: Vec<&str> = Vec::new();
    let mut whole: HashMap<&str, (usize, usize)> = HashMap::new();
    let mut first: HashMap<&str, &tree::Declaration> = HashMap::new();
    for d in t.declarations.iter().filter(|d| !matches!(d.kind, "use" | "fixity")) {
        let span = whole.entry(d.id.as_str()).or_insert(d.span);
        *span = (span.0.min(d.span.0), span.1.max(d.span.1));
        if !first.contains_key(d.id.as_str()) {
            order.push(&d.id);
            first.insert(&d.id, d);
        }
    }
    let symbol = |id: &str| -> Value {
        let d = first[id];
        let span = whole[id];
        let short = d.name.rsplit('.').next().unwrap_or(&d.name);
        let bare = short.trim_start_matches('(').trim_end_matches(')');
        let selection = name_in(text, d.span, bare).unwrap_or((d.span.0, d.span.0));
        json!({
            "name": d.name,
            "kind": symbol_kind(d.kind),
            "range": lines.range(span),
            "selectionRange": lines.range(selection),
            "children": [],
        })
    };
    let mut out: Vec<Value> = Vec::new();
    let mut at_id: HashMap<&str, usize> = HashMap::new();
    for id in order {
        match id.split_once('/') {
            Some((parent, _)) if at_id.contains_key(parent) => {
                let s = symbol(id);
                if let Some(Value::Array(children)) = out[at_id[parent]].get_mut("children") {
                    children.push(s);
                }
            }
            _ => {
                at_id.insert(id, out.len());
                out.push(symbol(id));
            }
        }
    }
    Value::Array(out)
}

// --- every declaration there is ---------------------------------------------

/// `workspace/symbol`: what the REPL's `Ctrl-F` finds for `query` (by name,
/// fuzzily; or, for a type such as `Int -> String` or `: Bool`, by type),
/// among the declarations of every package open, the prelude's, and those
/// of Std and each dependency; the best 100, each where it is declared.
pub fn workspace_symbols(packages: &[(&Package, &Facts)], query: &str, encoding: Encoding, docs: &HashMap<PathBuf, String>) -> Value {
    let mut all: Vec<idyllic::pipeline::Declaration> = Vec::new();
    let mut seen_packages: HashSet<String> = HashSet::new();
    for (pkg, facts) in packages {
        if let Some(checked) = facts.analysis.checked.as_ref() {
            let own = idyllic::pipeline::declarations(checked, &facts.analysis.spans, &facts.analysis.sources);
            // (the prelude once, whichever package is first)
            let prelude_had = !seen_packages.insert("\u{0}prelude".to_string());
            all.extend(own.into_iter().filter(|d| !(d.prelude && prelude_had)));
        }
        for (name, p) in pkg.read.compiled() {
            if seen_packages.insert(name.to_string()) {
                all.extend(idyllic::pipeline::exported(name, p));
            }
        }
    }
    let decls = crate::find::Decl::all(&all, &|_| false);
    let kept: Vec<&idyllic::pipeline::Declaration> = all.iter().filter(|d| !crate::find::hidden(&d.name)).collect();
    let index = crate::find::Index::new(decls);
    // where each is: a file of a package open, or the prelude's or Std's
    // source as written out, read once each
    let mut texts: HashMap<PathBuf, String> = HashMap::new();
    let mut out = Vec::new();
    for hit in index.search(query, 100) {
        let d = &index.decls[hit.decl];
        // (`Decl::all` keeps them in order, but for the compiler's own)
        let decl = kept.get(hit.decl).copied();
        let last = d.name.rsplit('.').next().unwrap_or(&d.name).to_string();
        let place: Option<(PathBuf, (usize, usize))> = match decl {
            Some(x) if x.package.is_none() && !x.prelude => {
                let file = PathBuf::from(&x.file);
                let text = texts.entry(file.clone()).or_insert_with(|| {
                    packages.iter().flat_map(|(p, _)| &p.read.modules).find(|m| m.disk == file).map_or_else(String::new, |m| m.text.clone())
                });
                let line_start = text.split_inclusive('\n').take(x.line.saturating_sub(1)).map(str::len).sum::<usize>();
                let line_end = text[line_start..].find('\n').map_or(text.len(), |i| line_start + i);
                Some((file, name_in(text, (line_start, line_end), &last).unwrap_or((line_start, line_start))))
            }
            Some(x) => {
                let module = if x.prelude {
                    "Prelude".to_string()
                } else {
                    d.name.rsplit_once('.').map_or(d.name.clone(), |(m, _)| m.to_string())
                };
                // (a constructor is under its type, which is under its module)
                let module = if matches!(d.kind, crate::find::Kind::Constructor) && source_of(&module).is_none() {
                    module.rsplit_once('.').map_or(module.clone(), |(m, _)| m.to_string())
                } else {
                    module
                };
                source_of(&module).and_then(|(file, text)| {
                    let kind = match d.kind {
                        crate::find::Kind::Constructor => Kind::Constructor,
                        crate::find::Kind::Operation => Kind::Operation,
                        crate::find::Kind::Type => Kind::Type,
                        crate::find::Kind::Effect => Kind::Effect,
                        _ => Kind::Value,
                    };
                    let span = declared(&text, &last, kind)?;
                    texts.insert(file.clone(), text);
                    Some((file, span))
                })
            }
            None => None,
        };
        let Some((file, span)) = place else { continue };
        let text = texts.get(&file).cloned().unwrap_or_default();
        let kind = match d.kind {
            crate::find::Kind::Function => 12,
            crate::find::Kind::Value => 13,
            crate::find::Kind::Constructor => 22,
            crate::find::Kind::Operation => 6,
            crate::find::Kind::Type | crate::find::Kind::Alias => 5,
            crate::find::Kind::Effect => 11,
        };
        // `foldl` in `Std.Collections.List`
        let container = d.name.rsplit_once('.').map_or_else(|| if d.module.is_empty() { String::new() } else { d.module.clone() }, |(m, _)| m.to_string());
        let shown = if names::is_operator(&last) { format!("({last})") } else { last.clone() };
        out.push(json!({
            "name": shown,
            "kind": kind,
            "location": { "uri": uri_for(&file, docs), "range": Lines::new(&text, encoding).range(span) },
            "containerName": container,
        }));
    }
    Value::Array(out)
}

// --- colours ---------------------------------------------------------------

pub const TOKEN_TYPES: &[&str] = &[
    "namespace", "type", "interface", "typeParameter", "parameter", "variable", "property", "enumMember", "function",
    "method", "keyword", "comment", "string", "number", "operator", "decorator", "event",
];
pub const TOKEN_MODIFIERS: &[&str] = &["declaration", "defaultLibrary"];

fn token_type(name: &str) -> u32 {
    TOKEN_TYPES.iter().position(|t| *t == name).unwrap_or(0) as u32
}

fn kind_token(k: Kind, ty: Option<&str>) -> &'static str {
    match k {
        Kind::Parameter => "parameter",
        Kind::Pattern | Kind::Let | Kind::Instance => "variable",
        Kind::Value if ty.is_some_and(|t| t.contains("->")) => "function",
        Kind::Value => "variable",
        Kind::Operation => "event",
        Kind::Constructor => "enumMember",
        Kind::Field => "property",
        Kind::Method => "method",
        Kind::Effect | Kind::Trait | Kind::Derive => "interface",
        Kind::Type => "type",
    }
}

const KEYWORD_TOKENS: &[&str] = &[
    "Mod", "Module", "Use", "Data", "TypeUpper", "Let", "In", "Where", "Effect", "Handle", "With", "Case", "And", "Or",
    "Of", "If", "Then", "Else", "Inf", "Infinity",
];

/// What each name `names` has was resolved to, as a token type and its
/// modifiers, by where it is now (`now` takes a span of the text analysed
/// to where it is in the text coloured, if it is still there): what
/// [`classified`] colours names by.
pub fn resolved(names: &Names, now: impl Fn((usize, usize)) -> Option<(usize, usize)>) -> BTreeMap<(usize, usize), (&'static str, u32)> {
    // in order, so that the names inside a token are found without looking
    // at every other
    let mut resolved: BTreeMap<(usize, usize), (&'static str, u32)> = BTreeMap::new();
    for d in &names.definitions {
        if let Some(span) = now(d.span) {
            resolved.insert(span, (kind_token(d.kind, d.ty.as_deref()), 1));
        }
    }
    for r in &names.references {
        let Some(span) = now(r.span) else { continue };
        let (k, ty, std) = match &r.target {
            Target::Here(d) => (names.definitions[*d].kind, names.definitions[*d].ty.as_deref(), false),
            Target::External { module, kind, ty, .. } => {
                (*kind, ty.as_deref(), module == "Prelude" || module == "Std" || module.starts_with("Std."))
            }
        };
        resolved.entry(span).or_insert((kind_token(k, ty), if std { 2 } else { 0 }));
    }
    resolved
}

/// `text` cut into the stretches an editor colours, each with its token
/// type (one of [`TOKEN_TYPES`]) and modifiers, in order and none inside
/// another: each token by what the lexer made of it, and each name by
/// what `resolved` says it is (see [`resolved`]).  A name `resolved` does
/// not have is what `spelled` says of its spelling, if anything (the
/// REPL's guess, for an entry that does not read yet), and is left out if
/// not, but for an operator.  What is not in any
/// stretch is not coloured.  The language server's semantic tokens and the
/// REPL's prompt are both made from this, so that they agree.
pub fn classified(
    text: &str,
    resolved: &BTreeMap<(usize, usize), (&'static str, u32)>,
    spelled: &dyn Fn(&str) -> Option<&'static str>,
) -> Vec<((usize, usize), &'static str, u32)> {
    let t = tree::read("", text);
    let mut spans: Vec<((usize, usize), &'static str, u32)> = Vec::new();
    fn walk<'n>(node: &'n tree::Node, in_attr: bool, out: &mut Vec<(&'n tree::Node, bool)>) {
        let in_attr = in_attr || node.kind == "AttrLine";
        if node.leaf {
            out.push((node, in_attr));
        }
        for c in &node.children {
            walk(c, in_attr, out);
        }
    }
    let mut leaves = Vec::new();
    walk(&t.root, false, &mut leaves);
    for (leaf, in_attr) in leaves {
        let (s, e) = leaf.span;
        if s == e {
            continue;
        }
        let k = leaf.kind.as_str();
        let plain = |name: &'static str| Some((name, 0));
        let what = match k {
            _ if in_attr => plain("decorator"),
            "Comment" => plain("comment"),
            "Str" | "Char" | "InterpStart" | "InterpMid" | "InterpEnd" => plain("string"),
            "Decimal" | "Binary" | "Octal" | "Hexadecimal" | "Float" => plain("number"),
            _ if KEYWORD_TOKENS.contains(&k) => plain("keyword"),
            "LowerIdent" | "UpperIdent" | "QualLower" | "QualUpper" | "BacktickIdent" | "OpIdent" | "ConOpIdent" => {
                // the name part, and the module path before it
                // (of several, `M.x` and `x`, the last: the name, after its
                // module's)
                let hit = resolved.range((s, s)..=(e, e)).filter(|((_, b), _)| *b <= e).last().map(|(span, v)| (*span, *v));
                if let Some(((a, b), (ty, modifiers))) = hit {
                    if a > s && text[s..a].ends_with('.') {
                        spans.push(((s, a - 1), "namespace", 0));
                    }
                    spans.push(((a, b), ty, modifiers));
                    continue;
                }
                if let Some(ty) = spelled(&text[s..e]) {
                    plain(ty)
                } else if matches!(k, "OpIdent" | "ConOpIdent") {
                    plain("operator")
                } else if k == "LowerIdent"
                    && matches!(&text[s..e], "record" | "trait" | "instance" | "infixl" | "infixr" | "infix" | "auto" | "as")
                {
                    // words the lexer leaves names, which the parser reads as
                    // keywords where they stand: `{auto o : Ord a}`, `use M as N`
                    plain("keyword")
                } else {
                    None
                }
            }
            _ => None,
        };
        if let Some((ty, m)) = what {
            spans.push(((s, e), ty, m));
        }
    }
    spans.sort_by_key(|(s, _, _)| *s);
    let mut end_seen = 0;
    spans.retain(|((s, e), _, _)| {
        let keep = *s >= end_seen;
        if keep {
            end_seen = *e;
        }
        keep
    });
    spans
}

/// The file coloured: each token by what it is, each name by what it was
/// resolved to (where the package was analysed as the file is now).
pub fn semantic_tokens(pkg: &Package, facts: &Facts, module: usize, text: &str, shift: Option<&Shift>, encoding: Encoding) -> Value {
    let names = facts.names(&pkg.read, module);
    let resolved = resolved(&names, |span| match shift {
        Some(s) => s.span_to_new(span),
        None => Some(span),
    });
    let spans: Vec<((usize, usize), u32, u32)> =
        classified(text, &resolved, &|_| None).into_iter().map(|(span, ty, m)| (span, token_type(ty), m)).collect();
    // relative to the one before, a line each (no token spans lines)
    let lines = Lines::new(text, encoding);
    let mut data: Vec<u32> = Vec::new();
    let (mut last_line, mut last_col) = (0usize, 0usize);
    for ((s, e), ty, m) in spans {
        let mut from = s;
        while from < e {
            let to = text[from..e].find('\n').map_or(e, |i| from + i);
            if to > from {
                let (line, col) = lines.line_col(from);
                let (_, end_col) = lines.line_col(to);
                let dl = line - last_line;
                let dc = if dl == 0 { col - last_col } else { col };
                data.extend([dl as u32, dc as u32, (end_col - col) as u32, ty, m]);
                last_line = line;
                last_col = col;
            }
            from = to + 1;
        }
    }
    json!({ "data": data })
}

// --- hints -----------------------------------------------------------------

/// The type the checker gave each parameter and `let` that has none written,
/// after its name.
/// `at` is the file as analysed; `text` as it is now, `shift` how the one
/// was edited into the other, if it was.
pub fn inlay_hints(at: &At, text: &str, shift: Option<&Shift>, range: (usize, usize), docs: &HashMap<PathBuf, String>) -> Value {
    let lines = Lines::new(text, at.encoding);
    let names = at.names();
    let mut out = Vec::new();
    let mut homes: HashMap<String, Option<Value>> = HashMap::new();
    for d in &names.definitions {
        if !matches!(d.kind, Kind::Parameter | Kind::Let) || d.name.starts_with('_') {
            continue;
        }
        let Some(ty) = &d.ty else { continue };
        let Some(span) = (match shift {
            Some(s) => s.span_to_new(d.span),
            None => Some(d.span),
        }) else {
            continue;
        };
        if span.1 < range.0 || span.0 > range.1 {
            continue;
        }
        // one with its type written: `(n : Int)`, `let x : Int = ...`
        let after = at.text[d.span.1..].trim_start_matches([' ', '\t']);
        if after.starts_with(':') && !after.starts_with("::") {
            continue;
        }
        let shown: String = if ty.chars().count() > 60 { format!("{}…", ty.chars().take(59).collect::<String>()) } else { ty.clone() };
        out.push(json!({
            "position": lines.position(span.1),
            "label": label_parts(at, &format!(": {shown}"), &mut homes, docs),
            "kind": 1,
            "paddingLeft": false,
            "tooltip": ty,
        }));
    }
    Value::Array(out)
}

/// A hint's text as the parts of a label, each type named in it a part of
/// its own that goes to the type's declaration: in the package, the
/// prelude, or Std.
fn label_parts(at: &At, label: &str, homes: &mut HashMap<String, Option<Value>>, docs: &HashMap<PathBuf, String>) -> Value {
    let index = &at.facts.index;
    let mut parts: Vec<Value> = Vec::new();
    let mut plain = String::new();
    let mut rest = label;
    while let Some(i) = rest.find(|c: char| c.is_ascii_uppercase()) {
        let before = &rest[..i];
        // (a capital inside a word is no type's name)
        let inside = before.chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.');
        let len = rest[i..].find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '\'' || c == '.')).unwrap_or(rest.len() - i);
        let word = &rest[i..i + len];
        plain.push_str(before);
        let short = word.rsplit('.').next().unwrap_or(word).to_string();
        let home = if inside {
            None
        } else {
            homes
                .entry(short.clone())
                .or_insert_with(|| {
                    // the package's own type of that name, else the prelude's, else
                    // one another package gives
                    let own = index.info.iter().filter(|(u, i)| i.kind == Kind::Type && names::short(&i.text) == short && index.own.contains(u)).map(|(u, _)| *u).next();
                    let prelude = || index.info.iter().filter(|(u, i)| i.kind == Kind::Type && names::short(&i.text) == short && !index.own.contains(u)).map(|(u, _)| *u).next();
                    let other = || index.external.iter().filter(|(_, (_, x, k))| *k == Kind::Type && *x == short).map(|(u, _)| *u).next();
                    let u = own.or_else(prelude).or_else(other)?;
                    home_of(at, u).map(|h| location(at, &h, docs))
                })
                .clone()
        };
        match home {
            Some(loc) => {
                if !plain.is_empty() {
                    parts.push(json!({ "value": std::mem::take(&mut plain) }));
                }
                parts.push(json!({ "value": word, "location": loc }));
            }
            None => plain.push_str(word),
        }
        rest = &rest[i + len..];
    }
    plain.push_str(rest);
    if !plain.is_empty() {
        parts.push(json!({ "value": plain }));
    }
    Value::Array(parts)
}

// --- tests -----------------------------------------------------------------

/// Each `@test` of a file: the name the definition after it binds, and the
/// bytes of that definition's first line.
pub fn tests_in(text: &str) -> Vec<(String, usize, usize)> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut starts = vec![0usize];
    for l in &lines {
        starts.push(starts.last().unwrap() + l.len() + 1);
    }
    let mut out = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        let t = l.trim();
        if t != "@test" && !t.starts_with("@test ") {
            continue;
        }
        let mut j = i + 1;
        while j < lines.len() {
            let t = lines[j].trim();
            if t.is_empty() || t.starts_with("--") || t.starts_with('@') {
                j += 1;
                continue;
            }
            break;
        }
        let Some(line) = lines.get(j) else { continue };
        let name = line.split_whitespace().next().unwrap_or("").split(':').next().unwrap_or("");
        if !name.is_empty() {
            out.push((name.to_string(), starts[j], starts[j] + line.trim_end_matches('\r').len()));
        }
    }
    out
}

/// A "Test" lens above each `@test`, which runs that one test, by its whole
/// name (`Module.test`, a bare name in the package's root module), as
/// `idyll test --exact` takes it; and a "Debug" lens above each top-level
/// function (where the file is known as it is now: `at` is `None` while it
/// does not parse), with what a debugger asks for to run that function
/// alone: its name, its parameters' names and its type. A `@test` has its
/// Test lens first, as a runner lists running before debugging.
pub fn code_lenses(uri: &str, path: &[String], text: &str, at: Option<&At>, encoding: Encoding) -> Value {
    let lines = Lines::new(text, encoding);
    // (line, order, lens)
    let mut lenses: Vec<(usize, u8, Value)> = Vec::new();
    for (name, s, e) in tests_in(text) {
        let whole = if path.is_empty() { name } else { format!("{}.{name}", path.join(".")) };
        lenses.push((
            lines.line_col(s).0,
            0,
            json!({
                "range": lines.range((s, e)),
                "command": { "title": "\u{25B6} Test", "command": "idyll.testFunction", "arguments": [{ "uri": uri, "test": whole }] },
            }),
        ));
    }
    if let Some(at) = at {
        let names = at.names();
        let t = tree::read("", text);
        let mut done: HashSet<String> = HashSet::new();
        for d in names.definitions.iter().filter(|d| d.kind == Kind::Value) {
            let Some(ty) = d.ty.as_deref().filter(|t| t.contains("->")) else { continue };
            let Some(id) = &d.declaration else { continue };
            if !done.insert(id.clone()) {
                continue;
            }
            // its first line: its signature's, or its first equation's
            let Some(first) = t.declarations.iter().filter(|x| &x.id == id).min_by_key(|x| x.span.0) else { continue };
            let eq = t.declarations.iter().filter(|x| &x.id == id && x.role == "definition").min_by_key(|x| x.span.0);
            let params: Vec<String> = eq
                .map(|e| {
                    let head = &text[e.span.0..e.span.1];
                    let head = head.split('=').next().unwrap_or("");
                    written_binders(head).into_iter().skip(1).collect()
                })
                .unwrap_or_default();
            // (past its attributes: the line that names it)
            let mut from = first.span.0;
            while text[from..].starts_with('@') && let Some(i) = text[from..].find('\n') {
                from += i + 1;
                from += text[from..].len() - text[from..].trim_start_matches([' ', '\t']).len();
            }
            let line_end = text[from..].find('\n').map_or(text.len(), |i| from + i);
            let line = lines.line_col(from).0;
            lenses.push((
                line,
                1,
                json!({
                    "range": lines.range((from, line_end)),
                    "command": {
                        "title": "\u{25B6} Debug",
                        "command": "idyll.debugFunction",
                        "arguments": [{ "uri": uri, "name": d.name, "params": params, "signature": ty, "line": line }],
                    },
                }),
            ));
        }
    }
    lenses.sort_by_key(|(line, order, _)| (*line, *order));
    Value::Array(lenses.into_iter().map(|(_, _, l)| l).collect())
}

// --- formatting ------------------------------------------------------------

/// The file set out as `idyll fmt` sets it out: one edit of the lines that
/// change, from the first to the last of them, so that what is the same
/// (and the cursor in it, and what the editor marks there) is left alone;
/// or none, if it is set out already or does not parse.
pub fn formatting(text: &str, literate: bool, encoding: Encoding) -> Value {
    // a literate file's code cells are set out, and its prose left alone
    let formatted = if literate { idyllic::literate::map_code(text, idyllic_format::format) } else { idyllic_format::format(text) };
    match formatted {
        Ok(out) if out != text => {
            let (from, to, new) = changed_lines(text, &out);
            let lines = Lines::new(text, encoding);
            json!([{ "range": lines.range((from, to)), "newText": new }])
        }
        _ => json!([]),
    }
}

/// Where `old` and `new` differ, in whole lines: the bytes of `old` from the
/// first line that changed to the end of the last, and what `new` has there.
fn changed_lines<'n>(old: &str, new: &'n str) -> (usize, usize, &'n str) {
    let a: Vec<&str> = old.split_inclusive('\n').collect();
    let b: Vec<&str> = new.split_inclusive('\n').collect();
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let room = a.len().min(b.len()) - head;
    let tail = a.iter().rev().zip(b.iter().rev()).take(room).take_while(|(x, y)| x == y).count();
    let from: usize = a[..head].iter().map(|l| l.len()).sum();
    let to = old.len() - a[a.len() - tail..].iter().map(|l| l.len()).sum::<usize>();
    let new_from: usize = b[..head].iter().map(|l| l.len()).sum();
    let new_to = new.len() - b[b.len() - tail..].iter().map(|l| l.len()).sum::<usize>();
    (from, to, &new[new_from..new_to])
}

// --- the compiler's IRs ----------------------------------------------------

/// The IRs `idyll/ir` shows: the HIR, the checker's Core, Cut, and what the
/// runtimes make of the Cut, AxCut.
pub const IRS: &[&str] = &["hir", "core", "cut", "axcut"];

/// `idyll/ir`: the definition the cursor is in, as `ir` (one of [`IRS`])
/// makes it, and where the name the cursor is on is in that text. The
/// module is read in its package, with the package's other modules and its
/// dependencies, as a build reads it.
pub fn ir(pkg: &Package, module: usize, text: &str, offset: usize, ir: &str, encoding: Encoding) -> Value {
    let ir = IRS.iter().find(|i| **i == ir).copied().unwrap_or("cut");
    let t = tree::read("", text);
    let Some(d) = t.declarations.iter().filter(|d| !d.id.contains('/') && d.span.0 <= offset).max_by_key(|d| d.span.0) else {
        return Value::Null;
    };
    let name = d.name.rsplit('.').next().unwrap_or(&d.name).trim_start_matches('(').trim_end_matches(')').to_string();
    let read = &pkg.read;
    let made = {
        // (a package of declarations alone has no program to lower: it is
        // given `()`, as the REPL's `:ir` gives a block)
        let mut analysis = read.analyse_program(None);
        if analysis.checked.as_ref().is_some_and(|c| c.program.is_none()) {
            let mut texts: Vec<String> = read.modules.iter().map(|m| m.text.clone()).collect();
            texts[0].push_str("\n()\n");
            analysis = read.analyse_program(Some(&texts));
        }
        let compiled = read.compiled();
        let deps: Vec<&idyllic::pipeline::CompiledPackage> = compiled.iter().map(|(_, p)| *p).collect();
        let stage = if ir == "axcut" { "cut" } else { ir };
        let made = idyllic::inspect::package_stage(&mut analysis, &deps, &read.package, module, stage);
        if ir == "axcut" { made.and_then(|cut| idyllic::runtime::axcut(&cut)) } else { made }
    };
    let whole = match made {
        Ok(t) => t,
        Err(why) => format!("-- no {ir}: {why}"),
    };
    let shown = definition_in(ir, &name, &whole);
    let word = word_at(text, offset);
    let lines = Lines::new(&shown, encoding);
    let focus: Vec<Value> = if word.is_empty() { Vec::new() } else { named_in(&shown, &word).into_iter().map(|s| lines.range(s)).collect() };
    json!({ "text": shown, "focus": focus })
}

/// What of `whole`, the module as one IR, is the top-level definition
/// `name`: in Cut and AxCut, each `def` of it (a function lifted out of it
/// among them); in Core, its `let` or `def`; in the HIR, the groups that
/// bind it (`name: double#12`). All of it if it says nothing of `name`.
pub fn definition_in(ir: &str, name: &str, whole: &str) -> String {
    let mine: Vec<&str> = whole
        .split("\n\n")
        .filter(|b| {
            if ir == "hir" {
                b.contains(&format!("name: {name}#"))
            } else if ir == "core" {
                b.lines().next().is_some_and(|l| l.starts_with(&format!("{name} ")) || l.contains(&format!(" {name} :")))
            } else {
                b.lines().any(|l| l.starts_with("def ") && (l.contains(&format!("/{name} ")) || l.contains(&format!("/{name}."))))
            }
        })
        .collect();
    if mine.is_empty() { whole.to_string() } else { mine.join("\n\n") }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '\''
}

/// The name the byte `at` of `text` is in, if it is in one.
pub fn word_at(text: &str, at: usize) -> String {
    let at = at.min(text.len());
    let left = text[..at].char_indices().rev().take_while(|(_, c)| is_word(*c)).last().map_or(at, |(i, _)| i);
    let right = text[at..].char_indices().find(|(_, c)| !is_word(*c)).map_or(text.len(), |(i, _)| at + i);
    text[left..right].to_string()
}

/// Where `word` is named in an IR's text: on its own, or as Cut and the HIR
/// write a variable, `word_12` and `word@12`.
pub fn named_in(text: &str, word: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = text[from..].find(word) {
        let a = from + i;
        let b = a + word.len();
        let starts = !text[..a].chars().next_back().is_some_and(is_word);
        let ends = text[b..].chars().next().is_none_or(|c| !is_word(c) || c == '_');
        if starts && ends {
            out.push((a, b));
        }
        from = b;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_lens_is_on_the_line_after_the_attribute() {
        let text = "@test\n-- a comment\nfoo : Bool\nfoo = True\n";
        assert_eq!(tests_in(text), vec![("foo".to_string(), 19, 29)]);
    }

    #[test]
    fn formatting_replaces_only_the_lines_that_change() {
        let old = "a = 1\nb   =   2\nc = 3\n";
        let new = "a = 1\nb = 2\nc = 3\n";
        assert_eq!(changed_lines(old, new), (6, 16, "b = 2\n"));
        assert_eq!(changed_lines("x\n", "x\ny\n"), (2, 2, "y\n"));
    }

    #[test]
    fn imports_by_alias_and_path() {
        let i = imports("use Std.Collections.List as L\nuse Std.Maybe (withDefault)\n");
        assert_eq!(i.get("L").map(String::as_str), Some("Std.Collections.List"));
        assert_eq!(i.get("Std.Maybe").map(String::as_str), Some("Std.Maybe"));
    }

    #[test]
    fn doc_comments_are_above_the_signature() {
        let text = "-- Twice n.\n-- More.\ndouble : Int -> Int\ndouble n = n * 2\n";
        let at = text.find("double n").unwrap();
        assert_eq!(doc_comment(text, at).as_deref(), Some("Twice n.\nMore."));
        assert_eq!(doc_comment("x = 1\n", 0), None);
    }

    #[test]
    fn binders_of_a_definition_half_written() {
        assert_eq!(written_binders("f count = let total = count + 1 in \\x -> to"), vec!["f", "count", "total", "x"]);
        assert_eq!(item_start("a = 1\nf x =\n  x +\n", 17), 6);
    }

    #[test]
    fn names_in_an_ir() {
        assert_eq!(named_in("f_12 = g ff_1 f", "f"), vec![(0, 1), (14, 15)]);
        let hir = "NonRec(\n  Bind {\n    name: f#3,\n  },\n)\n\nNonRec(\n  Bind {\n    name: g#4,\n  },\n)";
        assert_eq!(definition_in("hir", "g", hir), "NonRec(\n  Bind {\n    name: g#4,\n  },\n)");
        let cut = "def idyll:Main/f (k: ptr) =\n  x\n\ndef idyll:Main/g (k: ptr) =\n  y";
        assert_eq!(definition_in("cut", "g", cut), "def idyll:Main/g (k: ptr) =\n  y");
        assert_eq!(word_at("let total = 1", 6), "total");
    }
}
