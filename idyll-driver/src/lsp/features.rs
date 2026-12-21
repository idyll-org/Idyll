//! What the server answers about a file: each request of the protocol it
//! serves, from the file's package as last analysed (see [`super::state`]).
//!
//! Everything here is read from what `idyll names`, `idyll tree` and
//! `idyll rename` work from (crate::editor), so that the editor and those
//! commands never disagree.

use super::state::{Facts, Package};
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

    fn names(&self) -> Names {
        names::names_in(&self.pkg.read, &self.facts.analysis, &self.facts.index, self.module)
    }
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
    let (file, text) = source_of(&module)?;
    let span = declared(&text, &name, kind)?;
    Some(Home::File(file, text, span))
}

/// The source of a module of Std, or of the prelude, as a file on disk (in
/// a directory of the temporary one, made for these sources): where going
/// to a definition Std gives lands.
fn source_of(module: &str) -> Option<(PathBuf, String)> {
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
    if std::fs::read_to_string(&file).ok().as_deref() != Some(text) {
        std::fs::create_dir_all(file.parent()?).ok()?;
        std::fs::write(&file, text).ok()?;
    }
    Some((file, text.to_string()))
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
    Some(std::env::temp_dir().join(format!("idyll-std-{hash:016x}")))
}

/// Where `name`, a `kind`, is declared in `text`: the name itself, in the
/// first declaration of it.
fn declared(text: &str, name: &str, kind: Kind) -> Option<(usize, usize)> {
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
            None => external(at, u).map(|e| e.0),
        };
        if let Some(k) = kind {
            out.push_str(&format!("\n\n*{}*", k.as_str()));
            if let Some(w) = whose {
                out.push_str(&format!(" in `{w}`"));
            }
        }
        let doc = match home_of(at, u).filter(|_| !kind.is_some_and(Kind::local)) {
            Some(Home::Module(m, span)) => doc_comment(&at.facts.analysis.sources.file(m).text, span.0),
            Some(Home::File(_, text, span)) => doc_comment(&text, span.0),
            None => None,
        };
        if let Some(doc) = doc {
            out.push_str("\n\n---\n\n");
            out.push_str(&doc);
        }
        return json!({ "contents": { "kind": "markdown", "value": out }, "range": lines.range(o.span) });
    }
    // a term that is no name: its type, the innermost the checker gave one
    match term_type(at) {
        Some((span, ty)) => json!({
            "contents": { "kind": "markdown", "value": format!("```idyll\n{ty}\n```") },
            "range": lines.range(span),
        }),
        None => Value::Null,
    }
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

pub fn definition(at: &At, docs: &HashMap<PathBuf, String>) -> Value {
    let index = &at.facts.index;
    let Some(o) = occ_at(index, at.module, at.offset) else { return Value::Null };
    let u = meaning(index, &o);
    match home_of(at, u) {
        Some(home) => json!([location(at, &home, docs)]),
        None => Value::Null,
    }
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
        Kind::Trait => 8,
    }
}

const KEYWORDS: &[&str] = &[
    "module", "use", "data", "record", "trait", "instance", "effect", "handle", "with", "let", "in", "where", "case", "of",
    "if", "then", "else", "and", "or", "infixl", "infixr", "infix", "Type",
];

/// What may be written at the cursor. `facts` is the package analysed as it
/// is now, if this module parses, or as it was when it last did: a file half
/// written is completed from what it was.
pub fn completion(at: &At) -> Value {
    let text = at.text;
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '\'';
    let start = text[..at.offset].char_indices().rev().take_while(|(_, c)| word(*c)).last().map_or(at.offset, |(i, _)| i);
    // `Mod.Path.` before it: what that module gives
    let before = &text[..start];
    if let Some(q) = before.strip_suffix('.') {
        let qstart = q.char_indices().rev().take_while(|(_, c)| word(*c) || *c == '.').last().map_or(q.len(), |(i, _)| i);
        let qualifier = &q[qstart..];
        if qualifier.chars().next().is_some_and(char::is_uppercase) {
            return json!({ "isIncomplete": false, "items": members(at, qualifier) });
        }
    }
    let index = &at.facts.index;
    let fresh = current(at.pkg, at.facts, at.module);
    let names = at.names();
    let mut items: BTreeMap<String, Value> = BTreeMap::new();
    let mut put = |label: &str, kind: u32, detail: Option<&str>, rank: &str| {
        if label.is_empty() || label.starts_with('#') || label.contains('.') {
            return;
        }
        let label = if names::is_operator(label) { format!("({label})") } else { label.to_string() };
        items.entry(label.clone()).or_insert_with(|| {
            let mut item = json!({ "label": label, "kind": kind, "sortText": format!("{rank}{label}") });
            if let Some(d) = detail {
                item["detail"] = Value::String(d.to_string());
            }
            item
        });
    };
    // the locals of the definition the cursor is in
    let analysed_text = &at.facts.analysis.sources.file(at.module).text;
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
            put(&d.name, completion_kind(d.kind, d.ty.as_deref()), d.ty.as_deref(), "0");
        }
    }
    // what the definition being written binds, where it does not parse
    // yet and so was never analysed
    if !fresh {
        for x in written_binders(&text[item_start(text, at.offset)..at.offset]) {
            put(&x, 6, None, "0");
        }
    }
    // the file's own
    for d in names.definitions.iter().filter(|d| !d.kind.local() && d.kind != Kind::Instance) {
        put(&d.name, completion_kind(d.kind, d.ty.as_deref()), d.ty.as_deref(), "1");
    }
    // what it uses from elsewhere: what it imports
    for r in &names.references {
        if let Target::External { name, kind, ty, .. } = &r.target {
            put(name, completion_kind(*kind, ty.as_deref()), ty.as_deref(), "2");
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
        put(names::short(&info.text), completion_kind(info.kind, ty.as_deref()), ty.as_deref(), "3");
    }
    for k in KEYWORDS {
        put(k, 14, None, "4");
    }
    json!({ "isIncomplete": false, "items": items.into_values().collect::<Vec<_>>() })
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
    // another package's module
    for (u, (module, name, kind)) in &index.external {
        if *module == path {
            put(name, *kind, names::type_of(&at.pkg.read, &at.facts.analysis, index, *u));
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
        Kind::Effect | Kind::Trait => "interface",
        Kind::Type => "type",
    }
}

const KEYWORD_TOKENS: &[&str] = &[
    "Mod", "Module", "Use", "Data", "TypeUpper", "Let", "In", "Where", "Effect", "Handle", "With", "Case", "And", "Or",
    "Of", "If", "Then", "Else", "Inf", "Infinity",
];

/// The file coloured: each token by what it is, each name by what it was
/// resolved to (where the package was analysed as the file is now).
pub fn semantic_tokens(pkg: &Package, facts: &Facts, module: usize, text: &str, shift: Option<&Shift>, encoding: Encoding) -> Value {
    let t = tree::read("", text);
    // what each name resolved to, by where it is now
    let mut resolved: HashMap<(usize, usize), (&'static str, u32)> = HashMap::new();
    let now = |span: (usize, usize)| match shift {
        Some(s) => s.span_to_new(span),
        None => Some(span),
    };
    {
        let names = names::names_in(&pkg.read, &facts.analysis, &facts.index, module);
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
    }
    let mut spans: Vec<((usize, usize), u32, u32)> = Vec::new();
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
        let plain = |name: &str| Some((token_type(name), 0));
        let what = match k {
            _ if in_attr => plain("decorator"),
            "Comment" => plain("comment"),
            "Str" | "Char" | "InterpStart" | "InterpMid" | "InterpEnd" => plain("string"),
            "Decimal" | "Binary" | "Octal" | "Hexadecimal" | "Float" => plain("number"),
            _ if KEYWORD_TOKENS.contains(&k) => plain("keyword"),
            "LowerIdent" | "UpperIdent" | "QualLower" | "QualUpper" | "BacktickIdent" | "OpIdent" | "ConOpIdent" => {
                // the name part, and the module path before it
                let hit = resolved.iter().find(|((a, b), _)| s <= *a && *b <= e).map(|(span, v)| (*span, *v));
                if let Some(((a, b), (ty, modifiers))) = hit {
                    if a > s && text[s..a].ends_with('.') {
                        spans.push(((s, a - 1), token_type("namespace"), 0));
                    }
                    spans.push(((a, b), token_type(ty), modifiers));
                    continue;
                }
                if matches!(k, "OpIdent" | "ConOpIdent") {
                    plain("operator")
                } else if k == "LowerIdent" && matches!(&text[s..e], "record" | "trait" | "instance" | "infixl" | "infixr" | "infix") {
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
    // relative to the one before, a line each (no token spans lines)
    let lines = Lines::new(text, encoding);
    let mut data: Vec<u32> = Vec::new();
    let (mut last_line, mut last_col) = (0usize, 0usize);
    let mut end_seen = 0;
    for ((s, e), ty, m) in spans {
        if s < end_seen {
            continue;
        }
        end_seen = e;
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
pub fn inlay_hints(at: &At, text: &str, shift: Option<&Shift>, range: (usize, usize)) -> Value {
    let lines = Lines::new(text, at.encoding);
    let names = at.names();
    let mut out = Vec::new();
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
            "label": format!(": {shown}"),
            "kind": 1,
            "paddingLeft": false,
            "tooltip": ty,
        }));
    }
    Value::Array(out)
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
/// `idyll test --exact` takes it.
pub fn code_lenses(uri: &str, path: &[String], text: &str, encoding: Encoding) -> Value {
    let lines = Lines::new(text, encoding);
    Value::Array(
        tests_in(text)
            .into_iter()
            .map(|(name, s, e)| {
                let whole = if path.is_empty() { name } else { format!("{}.{name}", path.join(".")) };
                json!({
                    "range": lines.range((s, e)),
                    "command": { "title": "\u{25B6} Test", "command": "idyll.testFunction", "arguments": [{ "uri": uri, "test": whole }] },
                })
            })
            .collect(),
    )
}

// --- formatting ------------------------------------------------------------

/// The file set out as `idyll fmt` sets it out: one edit of the whole, or
/// none, if it is set out already or does not parse.
pub fn formatting(text: &str, encoding: Encoding) -> Value {
    match idyllic_format::format(text) {
        Ok(out) if out != text => {
            let lines = Lines::new(text, encoding);
            json!([{ "range": lines.range((0, text.len())), "newText": out }])
        }
        _ => json!([]),
    }
}

// --- the compiler's IRs ----------------------------------------------------

/// `idyll/ir`: the definition the cursor is in, as `ir` (`hir` or `cut`)
/// makes it, and where the name the cursor is on is in that text.
pub fn ir(text: &str, offset: usize, ir: &str, encoding: Encoding) -> Value {
    let ir = if ir == "hir" { "hir" } else { "cut" };
    let t = tree::read("", text);
    let Some(d) = t.declarations.iter().filter(|d| !d.id.contains('/') && d.span.0 <= offset).max_by_key(|d| d.span.0) else {
        return Value::Null;
    };
    let name = d.name.rsplit('.').next().unwrap_or(&d.name).trim_start_matches('(').trim_end_matches(')').to_string();
    let opts = idyllic::pipeline::Options { debug: false, style: idyllic_diagnostics::OutputStyle::PLAIN, live: false };
    let inspection = idyllic::inspect::inspect("", text, &opts, &[ir]);
    let whole = match inspection.stages.into_iter().find(|(n, _)| *n == ir) {
        Some((_, Ok(t))) => t,
        Some((_, Err(why))) => format!("-- no {ir}: {why}"),
        None => format!("-- no {ir}: the file has errors\n\n{}", inspection.errors.unwrap_or_default()),
    };
    let shown = definition_in(ir, &name, &whole);
    let word = word_at(text, offset);
    let lines = Lines::new(&shown, encoding);
    let focus: Vec<Value> = if word.is_empty() { Vec::new() } else { named_in(&shown, &word).into_iter().map(|s| lines.range(s)).collect() };
    json!({ "text": shown, "focus": focus })
}

/// What of `whole`, the file as one IR, is the top-level definition `name`:
/// in Cut, each `def` of it (a function lifted out of it among them), in the
/// HIR the groups that bind it (`name: double#12`). All of it if it says nothing of `name`.
pub fn definition_in(ir: &str, name: &str, whole: &str) -> String {
    let mine: Vec<&str> = whole
        .split("\n\n")
        .filter(|b| {
            if ir == "hir" {
                b.contains(&format!("name: {name}#"))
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
