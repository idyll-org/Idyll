//! `idyll rename FILE --at BYTE --to NEW`: the name written at a place,
//! renamed wherever it is meant -- its definition, its signature and
//! equations, its uses, in this file and in every other module of its
//! package (a `use` that lists it, a use with its path, `M.f`) -- and
//! nowhere else.
//!
//! Where several things are bound at one place they are renamed together:
//! a trait's method with its record's projection and its default, a
//! record's field with the projection that reads it, a data type with the
//! constructor of the same name, a derive with the type or trait of its name
//! that one `use` brings with it. A name is renamed only to another of its
//! class (lower case, upper case, an operator, a constructor operator),
//! never to a keyword, and only if it is the package's own. And only if the
//! package means the same after it as before: renamed again with the new
//! name, every use of the name must still be of it, and every other use of
//! what it was before, with no new error -- which is how a clash with a name
//! in the same scope, or a capture (the new name shadowed where it is used,
//! or shadowing what a use under it means), is found.

use super::names::{short, Index, Kind, Read};
use idyllic_lexer::token::Token;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::path::PathBuf;

/// What `idyll rename --json` writes: its `format`.
pub const FORMAT: &str = "idyll-rename/1";

/// Words the parser reads as keywords where they start a declaration or a
/// clause, though the lexer takes them for names.
const SOFT_KEYWORDS: &[&str] = &["trait", "instance", "record", "infix", "infixl", "infixr", "return"];

/// One change to one file: the bytes `span` of it become `text`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    /// as the command says it: relative to the current directory, if it is
    /// in it
    pub file: String,
    pub disk: PathBuf,
    pub span: (usize, usize),
    pub text: String,
}

/// What a name is written as: the lexer's word for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Lower,
    Upper,
    Operator,
    ConstructorOperator,
}

impl Class {
    fn of(token: &Token) -> Option<Class> {
        match token {
            Token::LowerIdent(_) => Some(Class::Lower),
            Token::UpperIdent(_) => Some(Class::Upper),
            Token::OpIdent(_) => Some(Class::Operator),
            Token::ConOpIdent(_) => Some(Class::ConstructorOperator),
            _ => None,
        }
    }

    fn described(self) -> &'static str {
        match self {
            Class::Lower => "a lower-case name",
            Class::Upper => "an upper-case name",
            Class::Operator => "an operator",
            Class::ConstructorOperator => "a constructor operator (one starting with `:`)",
        }
    }
}

/// The one token `s` is, if it is one.
fn token(s: &str) -> Option<Token> {
    let lexed = idyllic_lexer::tokenize(s);
    let tokens: Vec<_> = lexed.tokens.iter().filter(|t| t.node != Token::Newline).collect();
    match &tokens[..] {
        [t] if t.span.start == 0 && t.span.end == s.len() && lexed.diagnostics.is_empty() => Some(t.node.clone()),
        _ => None,
    }
}

/// Whether `new` may stand where `old` is written: a name of the same
/// class, and no keyword.
fn check_name(old: &str, new: &str) -> Result<(), String> {
    let class = token(old).as_ref().and_then(Class::of).ok_or_else(|| format!("`{old}` is not a name that can be renamed"))?;
    if SOFT_KEYWORDS.contains(&new) {
        return Err(format!("`{new}` is a keyword"));
    }
    match token(new) {
        Some(t) => match Class::of(&t) {
            Some(c) if c == class => Ok(()),
            Some(_) => Err(format!("`{new}` is not {}, as `{old}` is", class.described())),
            // a keyword, or punctuation the language has a use for
            None if new.chars().all(|c| c.is_alphanumeric() || c == '_') => Err(format!("`{new}` is a keyword")),
            None => Err(format!("`{new}` is reserved: it is not {}", class.described())),
        },
        None => Err(format!("`{new}` is not a name: it is not {}", class.described())),
    }
}

/// Where a name is meant: by where it is bound in the package, which is the
/// same before a rename and after it (once moved by the edits); or for a
/// name from elsewhere, by its unique, which a rename does not change.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Meant {
    Bound(usize, (usize, usize)),
    Elsewhere(usize),
}

/// The renames to make: every place the name at byte `at` of the file is
/// written, as `to`. Refuses, saying why, as the module docs say.
pub fn rename(read: &Read, at: usize, to: &str) -> Result<Vec<Edit>, String> {
    rename_in(read, read.this, at, to)
}

/// [`rename`], of the name at byte `at` of module `this` of the package.
pub fn rename_in(read: &Read, this: usize, at: usize, to: &str) -> Result<Vec<Edit>, String> {
    // Read without checking, unless some name's meaning is the checker's
    // to choose (a field more than one record has): then the place is
    // renamed only where the record renamed is the one meant.
    let analysis = read.analyse(None, false);
    let check = analysis.occurrences.iter().any(|o| o.choice.is_some());
    let analysis = if check { read.analyse(None, true) } else { analysis };
    let index = Index::new(read, &analysis);
    let text = &read.modules[this].text;
    let file = if this == read.this { read.file.clone() } else { relative(&read.modules[this].disk) };

    // the name there: the innermost written over the byte, or ending at it
    let here = index
        .in_module(this)
        .filter(|o| o.span.0 <= at && at < o.span.1)
        .min_by_key(|o| o.span.1 - o.span.0)
        .or_else(|| index.in_module(this).filter(|o| o.span.1 == at).min_by_key(|o| o.span.1 - o.span.0))
        .copied()
        .ok_or_else(|| format!("there is no name at byte {at} of {file}"))?;
    let old = &text[here.span.0..here.span.1];
    let unique = if here.binds { index.defined_at(this, here.span).unwrap_or(here.unique) } else { here.unique };
    if !index.own.contains(&unique) {
        let whose = match index.external.get(&unique) {
            Some((module, ..)) => module.clone(),
            None => "the prelude".to_string(),
        };
        return Err(format!("`{old}` is defined outside the package, in {whose}, and cannot be renamed here"));
    }
    if index.info.get(&unique).is_some_and(|i| i.kind == Kind::Instance && i.text.starts_with('#')) {
        return Err(format!("there is no name at byte {at} of {file}: an instance with no name of its own"));
    }
    check_name(old, to)?;

    // everything renamed with it
    let mut at_place: HashMap<(usize, (usize, usize)), Vec<usize>> = HashMap::new();
    for o in index.occs.iter().filter(|o| o.binds) {
        at_place.entry((o.module, o.span)).or_default().push(o.unique);
    }
    let mut twins: HashMap<usize, Vec<usize>> = HashMap::new();
    for d in &analysis.module.datas {
        for c in d.ctors.iter().filter(|c| c.name.text == d.name.text) {
            if let (Some(t), Some(c)) = (d.name.unique, c.name.unique) {
                twins.entry(t).or_default().push(c);
                twins.entry(c).or_default().push(t);
            }
        }
    }
    // a derive and what else one `use` brings by its name, `use Std.Macro
    // (Reflect)`: one name is written there for both
    let derive = |u: usize| index.info.get(&u).is_some_and(|i| i.kind == Kind::Derive);
    for (i, d) in index.occs.iter().enumerate().filter(|(_, o)| !o.binds && derive(o.unique)) {
        let here = |o: &&super::names::Occ| (o.module, o.span) == (d.module, d.span) && o.unique != d.unique;
        for o in index.occs[..i].iter().rev().take_while(|o| (o.module, o.span) == (d.module, d.span)).chain(index.occs[i..].iter().take_while(|o| (o.module, o.span) == (d.module, d.span))).filter(here) {
            twins.entry(d.unique).or_default().push(o.unique);
            twins.entry(o.unique).or_default().push(d.unique);
        }
    }
    let mut group: BTreeSet<usize> = BTreeSet::from([unique]);
    let mut todo = vec![unique];
    while let Some(u) = todo.pop() {
        let mut with: Vec<usize> = twins.get(&u).cloned().unwrap_or_default();
        for o in index.occs.iter().filter(|o| o.binds && o.unique == u) {
            with.extend(at_place.get(&(o.module, o.span)).into_iter().flatten().copied());
        }
        for v in with {
            if group.insert(v) {
                todo.push(v);
            }
        }
    }
    if let Some(&v) = group.iter().find(|v| !index.own.contains(v)) {
        let name = index.info.get(&v).map_or(old.to_string(), |i| short(&i.text).to_string());
        return Err(format!("`{old}` is `{name}` from outside the package as well, and cannot be renamed here"));
    }

    // every place it is written
    let mut places: BTreeSet<(usize, (usize, usize))> =
        index.occs.iter().filter(|o| group.contains(&o.unique)).map(|o| (o.module, o.span)).collect();
    // what a fixity declaration of the package says of it, which is said
    // of its spelling
    for m in 0..read.modules.len() {
        let file = analysis.sources.file(m);
        if !file.text.contains(old) {
            continue;
        }
        let text = &*idyllic::literate::code(&file.name, &file.text);
        let lexed = idyllic_lexer::tokenize(text);
        let laid_out = idyllic_layout::layout(&idyllic_span::LineIndex::new(text), &lexed.tokens);
        for (op, _) in idyllic_parser::fixity::declared(&laid_out.tokens) {
            if op.node == old {
                let (s, e) = (op.span.start, op.span.end);
                let ticked = text[s..e].starts_with('`');
                places.insert((m, if ticked { (s + 1, e - 1) } else { (s, e) }));
            }
        }
    }
    // An instance's method given by several equations: the parser keeps
    // where the first is named, and each of the others starts a line of
    // the instance as it does.
    for b in analysis.module.groups.iter().flat_map(idyllic_hir::BindGroup::binds) {
        let instance = b.name.unique.and_then(|u| index.info.get(&u)).is_some_and(|i| i.kind == Kind::Instance);
        let Some(whole) = analysis.spans.get(b.id).filter(|_| instance) else { continue };
        let Some((m, from)) = analysis.sources.locate(whole.start).filter(|(m, _)| *m < read.modules.len()) else { continue };
        let text = &analysis.sources.file(m).text;
        let to_end = (from + whole.len()).min(text.len());
        let firsts: Vec<(usize, usize)> = places.iter().filter(|(pm, s)| *pm == m && from <= s.0 && s.1 <= to_end).map(|(_, s)| *s).collect();
        for (s, e) in firsts {
            let line = text[..s].rfind('\n').map_or(0, |i| i + 1);
            if !text[line..s].chars().all(|c| c == ' ') {
                continue;
            }
            let name = &text[s..e];
            let indent = s - line;
            let mut at = e;
            while let Some(next) = text[at..to_end].find('\n').map(|i| at + i + 1) {
                at = next;
                let head = next + indent;
                let starts = text.get(next..head).is_some_and(|pad| pad.chars().all(|c| c == ' '))
                    && text[head..].starts_with(name)
                    && !text[head + name.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_' || c == '\'');
                if starts && head + name.len() <= to_end {
                    places.insert((m, (head, head + name.len())));
                }
            }
        }
    }
    let mut texts: Vec<String> = analysis.sources.files()[..read.modules.len()].iter().map(|f| f.text.clone()).collect();
    let mut by_module: HashMap<usize, Vec<(usize, usize)>> = HashMap::new();
    for &(m, span) in &places {
        by_module.entry(m).or_default().push(span);
    }
    for (m, spans) in &by_module {
        texts[*m] = edited(&texts[*m], spans, to);
    }

    // the package, read again with them: does it mean what it did?
    let again = read.analyse(Some(&texts), check);
    let after = Index::new(read, &again);
    let moved = |m: usize, pos: usize| -> usize {
        let spans = by_module.get(&m).map_or(&[][..], Vec::as_slice);
        let mut shift: isize = 0;
        for &(s, e) in spans {
            if e <= pos {
                shift += to.len() as isize - (e - s) as isize;
            } else if s <= pos {
                // (inside a name renamed: its start, or its new end)
                return (s as isize + shift) as usize + if pos == s { 0 } else { to.len() };
            }
        }
        (pos as isize + shift) as usize
    };
    let moved_span = |m: usize, (s, e): (usize, usize)| (moved(m, s), moved(m, e));
    let meant_before = |u: usize| match index.binder.get(&u) {
        Some(&(m, span)) => Meant::Bound(m, moved_span(m, span)),
        None => Meant::Elsewhere(u),
    };
    let meant_after = |u: usize| match after.binder.get(&u) {
        Some(&(m, span)) => Meant::Bound(m, span),
        None => Meant::Elsewhere(u),
    };
    let mut before: HashMap<(usize, (usize, usize)), BTreeSet<Meant>> = HashMap::new();
    for o in index.occs.iter().filter(|o| !o.binds) {
        before.entry((o.module, moved_span(o.module, o.span))).or_default().insert(meant_before(o.unique));
    }
    let mut now: HashMap<(usize, (usize, usize)), BTreeSet<Meant>> = HashMap::new();
    for o in after.occs.iter().filter(|o| !o.binds) {
        now.entry((o.module, o.span)).or_default().insert(meant_after(o.unique));
    }
    // a name bound twice in one scope, or a name made ambiguous
    let mut said: HashMap<String, usize> = HashMap::new();
    for d in analysis.diagnostics.iter().filter(|d| d.is_error()) {
        *said.entry(d.message.clone()).or_default() += 1;
    }
    for d in again.diagnostics.iter().filter(|d| d.is_error()) {
        let as_before = d.message.replace(&format!(" {to}"), &format!(" {old}"));
        match said.get_mut(&as_before).filter(|n| **n > 0) {
            Some(n) => *n -= 1,
            None => return Err(format!("renaming `{old}` to `{to}` would clash: {}", d.message)),
        }
    }

    let renamed: HashSet<(usize, (usize, usize))> = places.iter().map(|&(m, span)| (m, moved_span(m, span))).collect();
    let mut changed: Vec<&(usize, (usize, usize))> = before.iter().filter(|(k, was)| now.get(k) != Some(was)).map(|(k, _)| k).collect();
    changed.sort();
    if let Some(&&(m, span)) = changed.first() {
        let place = where_(read, &texts[m], m, span.0);
        let written = &texts[m][span.0..span.1];
        return Err(if renamed.contains(&(m, span)) {
            format!("renaming `{old}` to `{to}` would change what `{to}` means at {place}: another `{to}` is in scope there")
        } else {
            format!("renaming `{old}` to `{to}` would capture the use of `{written}` at {place}")
        });
    }
    let mut edits: Vec<Edit> = places
        .iter()
        .map(|&(m, span)| Edit { file: relative(&read.modules[m].disk), disk: read.modules[m].disk.clone(), span, text: to.to_string() })
        .collect();
    edits.sort_by(|a, b| (&a.file, a.span).cmp(&(&b.file, b.span)));
    Ok(edits)
}

/// `text` with each of `spans` (in order, apart) replaced by `to`.
fn edited(text: &str, spans: &[(usize, usize)], to: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for &(s, e) in spans {
        out.push_str(&text[last..s]);
        out.push_str(to);
        last = e;
    }
    out.push_str(&text[last..]);
    out
}

/// A place in a module, as a person finds it: `src/Main.idl:3:5`.
fn where_(read: &Read, text: &str, m: usize, at: usize) -> String {
    let (line, col) = idyllic_span::LineIndex::new(text).line_col(at);
    format!("{}:{line}:{col}", relative(&read.modules[m].disk))
}

/// A file, relative to the current directory if it is under it.
fn relative(path: &std::path::Path) -> String {
    let here = std::env::current_dir().ok().and_then(|d| d.canonicalize().ok());
    match here.as_ref().and_then(|h| path.strip_prefix(h).ok()) {
        Some(rest) => rest.display().to_string(),
        None => path.display().to_string(),
    }
}

/// Make the edits, file by file.
pub fn write(edits: &[Edit]) -> Result<(), String> {
    let mut files: Vec<&PathBuf> = edits.iter().map(|e| &e.disk).collect();
    files.dedup();
    for file in files {
        let text = std::fs::read_to_string(file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
        let spans: Vec<(usize, usize)> = edits.iter().filter(|e| &e.disk == file).map(|e| e.span).collect();
        let to = &edits.iter().find(|e| &e.disk == file).expect("an edit of it").text;
        std::fs::write(file, edited(&text, &spans, to)).map_err(|e| format!("cannot write {}: {e}", file.display()))?;
    }
    Ok(())
}

/// The edits as JSON: see docs/EDITOR.md.
pub fn json(edits: &[Edit]) -> String {
    use super::names::json_string;
    let mut out = format!("{{\"format\": {}, \"edits\": [", json_string(FORMAT));
    for (i, e) in edits.iter().enumerate() {
        let sep = if i == 0 { "" } else { "," };
        let _ = write!(out, "{sep}\n  {{\"file\": {}, \"span\": [{}, {}], \"text\": {}}}", json_string(&e.file), e.span.0, e.span.1, json_string(&e.text));
    }
    out.push_str("]}\n");
    out
}

/// A refusal as JSON.
pub fn json_error(why: &str) -> String {
    use super::names::json_string;
    format!("{{\"format\": {}, \"error\": {}}}\n", json_string(FORMAT), json_string(why))
}

/// The edits as a person reads them: a line each.
pub fn text(edits: &[Edit]) -> String {
    let mut out = String::new();
    for e in edits {
        let _ = writeln!(out, "{} {}..{} -> {}", e.file, e.span.0, e.span.1, e.text);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::names::name_part;

    #[test]
    fn a_name_keeps_its_class() {
        assert!(check_name("area", "size").is_ok());
        assert!(check_name("Shape", "Form").is_ok());
        assert!(check_name("<+>", "<->").is_ok());
        assert!(check_name("area", "Size").is_err());
        assert!(check_name("Shape", "form").is_err());
        assert!(check_name("::", "++").is_err());
        assert!(check_name("area", "where").unwrap_err().contains("keyword"));
        assert!(check_name("area", "trait").unwrap_err().contains("keyword"));
        assert!(check_name("area", "a b").is_err());
        assert!(check_name("<+>", "->").unwrap_err().contains("reserved"));
    }

    #[test]
    fn a_name_is_found_in_what_is_written_for_it() {
        assert_eq!(name_part("double"), Some((0, 6)));
        assert_eq!(name_part("Math.double"), Some((5, 11)));
        assert_eq!(name_part("Nat.Z"), Some((4, 5)));
        assert_eq!(name_part("(<+>)"), Some((1, 4)));
        assert_eq!(name_part("`div`"), Some((1, 4)));
        assert_eq!(name_part("f x"), None);
        assert_eq!(short("Point.x"), "x");
        assert_eq!(short("Describe.#describe"), "describe");
        assert_eq!(short("<.>"), "<.>");
    }
}
