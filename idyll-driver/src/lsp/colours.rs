//! A file's colours: which stretches of it are a keyword, a function, a
//! type, a constructor ([`TOKEN_TYPES`]), as the server's semantic tokens,
//! the REPL's prompt and the notebook's cells all show them (see
//! docs/EDITOR.md).
//!
//! A keyword is one of [`idyllic_lexer::keyword`]'s, and a soft one where it
//! stands as one ([`soft_at`]). A name is what the compiler resolved it to
//! ([`resolved`]). Where nothing did, as in code that does not parse, it is
//! what the caller knows of its spelling, or what the file itself declares
//! ([`Declared`]), or a plain variable or type by its first letter: no name
//! is left without a colour.

use super::features::imports;
use super::state::{Facts, Package};
use super::text::{Encoding, Lines, Shift};
use crate::editor::names::{self, Kind, Names, Target};
use crate::editor::tree::{self, Tree};
use idyllic_lexer::keyword::{self, Soft};
use serde_json::{json, Value};
use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, HashMap};

pub const TOKEN_TYPES: &[&str] = &[
    "namespace", "type", "interface", "typeParameter", "parameter", "variable", "property", "enumMember", "function",
    "method", "keyword", "comment", "string", "number", "operator", "decorator", "event", "macro", "boolean",
];
pub const TOKEN_MODIFIERS: &[&str] = &["declaration", "defaultLibrary"];

/// A stretch of a text, its token type and its modifiers.
type Coloured = ((usize, usize), &'static str, u32);

fn token_type(name: &str) -> u32 {
    TOKEN_TYPES.iter().position(|t| *t == name).unwrap_or(0) as u32
}

fn kind_token(k: Kind, name: &str, ty: Option<&str>) -> &'static str {
    match k {
        Kind::Parameter => "parameter",
        // (an operator is one whether or not its type is known: the
        // compiler's own, `++`, says none)
        Kind::Let | Kind::Value if names::is_operator(name) => "function",
        // (a `let`'s or a `where`'s function is one, as at the top)
        Kind::Let if ty.is_some_and(|t| t.contains("->")) => "function",
        Kind::Pattern | Kind::Let | Kind::Instance => "variable",
        // `effect Both = {Log | State}`
        Kind::Value if name.starts_with(char::is_uppercase) => "type",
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
            resolved.insert(span, (kind_token(d.kind, names::short(&d.name), d.ty.as_deref()), 1));
        }
    }
    for r in &names.references {
        let Some(span) = now(r.span) else { continue };
        let (ty, std) = match &r.target {
            Target::Here(d) => {
                let d = &names.definitions[*d];
                (kind_token(d.kind, names::short(&d.name), d.ty.as_deref()), false)
            }
            Target::External { module, name, kind, ty } => {
                (kind_token(*kind, names::short(name), ty.as_deref()), module == "Prelude" || module == "Std" || module.starts_with("Std."))
            }
        };
        resolved.entry(span).or_insert((ty, if std { 2 } else { 0 }));
    }
    resolved
}

/// What a file's declarations are, by their names, as its tree has them:
/// what a name is where nothing has been resolved.
struct Declared<'t> {
    by_name: HashMap<&'t str, &'static str>,
}

impl<'t> Declared<'t> {
    fn of(t: &'t Tree<'t>) -> Declared<'t> {
        let mut by_name = HashMap::new();
        for d in &t.declarations {
            // `Inner.f`, `(<+>)`
            let operator = d.name.strip_prefix('(').and_then(|n| n.strip_suffix(')'));
            let name = operator.unwrap_or_else(|| names::short(&d.name));
            let ty = match d.kind {
                "constructor" => "enumMember",
                "field" => "property",
                "operation" => "event",
                "method" => "method",
                "type" => "type",
                "effect" | "trait" => "interface",
                "value" if operator.is_some() || written_function(&t.source[d.span.0..d.span.1], name) => "function",
                "value" => "variable",
                _ => continue,
            };
            // (a value is a function if its signature or any equation says so)
            let known = by_name.entry(name).or_insert(ty);
            if ty == "function" {
                *known = ty;
            }
        }
        Declared { by_name }
    }

    fn get(&self, name: &str) -> Option<&'static str> {
        self.by_name.get(name).copied()
    }
}

/// Whether `code` defines `name` as a function, by what is written: a
/// signature with an arrow in it (`f : Int -> Int`), or an equation with
/// a parameter (`f x = ...`, `f x impossible`), at the start of a line.
pub fn written_function(code: &str, name: &str) -> bool {
    code.lines().any(|line| {
        let Some(rest) = line.trim_start().strip_prefix(name) else { return false };
        if rest.starts_with(|c: char| c.is_alphanumeric() || c == '_' || c == '\'') {
            return false;
        }
        let rest = rest.trim_start();
        match rest.strip_prefix(':') {
            Some(ty) => ty.contains("->") || ty.contains('→'),
            None => rest.split_once('=').map(|(params, _)| params).or(rest.strip_suffix(" impossible")).is_some_and(|params| !params.trim().is_empty()),
        }
    })
}

/// A token of a file's tree, but for its spaces and comments, with what it
/// is in.
struct Leaf<'t> {
    kind: &'t str,
    text: &'t str,
    span: (usize, usize),
    /// in an attribute, `@derive(Display)`
    attribute: bool,
    /// in a macro's declaration or the body of a call of one, whose `$x` are
    /// the macro's
    in_macro: bool,
}

impl Leaf<'_> {
    /// Whether an item, a clause or an alternative ends here.
    fn ends_item(&self) -> bool {
        matches!(self.kind, "VSemi" | "Semi" | "VRBrace" | "RBrace")
    }

    /// Whether what parts two items is here.
    fn parts_items(&self) -> bool {
        matches!(self.kind, "VSemi" | "Semi")
    }

    fn opens_block(&self) -> bool {
        matches!(self.kind, "VLBrace" | "LBrace")
    }

    fn touches(&self, next: &Leaf<'_>) -> bool {
        self.span.1 == next.span.0
    }
}

fn leaves<'t>(node: &'t tree::Node, source: &'t str, within: (bool, bool), out: &mut Vec<Leaf<'t>>, spans: &mut Vec<Coloured>) {
    if node.leaf {
        match node.kind.as_str() {
            "Whitespace" => {}
            "Comment" => spans.push((node.span, "comment", 0)),
            kind => out.push(Leaf { kind, text: &source[node.span.0..node.span.1], span: node.span, attribute: within.0, in_macro: within.1 }),
        }
        return;
    }
    let within = (
        within.0 || matches!(node.kind.as_str(), "AttrLine" | "UseAttr" | "CtorAttr" | "OpAttr"),
        within.1 || matches!(node.kind.as_str(), "MacroDecl" | "MacroCall"),
    );
    for c in &node.children {
        leaves(c, source, within, out, spans);
    }
}

/// The soft keyword `leaves[i]` is, if it stands where the parser reads it
/// as one. Told from the tokens around it rather than from the tree's
/// nodes, so that it is one too in an item that does not parse yet.
fn soft_at(leaves: &[Leaf<'_>], i: usize) -> Option<Soft> {
    let leaf = &leaves[i];
    if leaf.kind != "LowerIdent" {
        return None;
    }
    let soft = Soft::of(leaf.text)?;
    let before = i.checked_sub(1).map(|j| &leaves[j]);
    let next = leaves.get(i + 1).map_or("", |l| l.kind);
    let starts_item = before.is_none_or(|b| b.parts_items() || b.opens_block() || b.attribute);
    // the first `where` or `=` of the item, or its end
    let then = || leaves[i..].iter().position(|l| matches!(l.kind, "Where" | "Equals") || l.parts_items() || l.kind == "VRBrace").map(|n| i + n);
    let before_where = || match then().map(|n| leaves[n].kind) {
        Some("Where") => true,
        Some("Equals") => false,
        // (half written)
        _ => next == "UpperIdent",
    };
    let is = match soft {
        // (`record True = 1` is an equation of a function's)
        Soft::Record => {
            let fields = || then().filter(|n| leaves[*n].kind == "Equals").and_then(|n| leaves.get(n + 1));
            starts_item && next == "UpperIdent" && fields().is_none_or(|l| l.kind == "LBrace" || l.ends_item())
        }
        // `trait (Eq a) => Foo a where`
        Soft::Trait => starts_item && matches!(next, "UpperIdent" | "LParen") && before_where(),
        Soft::Instance => starts_item && matches!(next, "UpperIdent" | "LParen" | "LowerIdent") && before_where(),
        Soft::Macro => starts_item && next == "LowerIdent" && leaves.get(i + 2).is_none_or(|l| l.kind == "Where"),
        Soft::Infixl | Soft::Infixr | Soft::Infix => starts_item && matches!(next, "Decimal" | "Binary" | "Octal" | "Hexadecimal"),
        // `use M as N`, `use M.* as N`
        Soft::As => leaves[..i].iter().rev().take(3).take_while(|l| !l.ends_item()).any(|l| l.kind == "Use"),
        Soft::Auto => before.is_some_and(|b| b.kind == "LBrace") && matches!(next, "LowerIdent" | "Underscore" | "UpperIdent"),
        // first in a clause of a `handle`'s, whose block a `with` opens
        Soft::Return => starts_item && opener(leaves, i).is_some_and(|o| o > 0 && leaves[o - 1].kind == "With"),
        // after the last pattern of an equation or an alternative
        Soft::Impossible => {
            let patterns = &leaves[item_start(leaves, i)..i];
            leaves.get(i + 1).is_none_or(Leaf::ends_item)
                && !patterns.is_empty()
                && !patterns.iter().any(|l| matches!(l.kind, "Equals" | "RArrow" | "Colon" | "If" | "Then" | "Else" | "In" | "Case"))
        }
    };
    is.then_some(soft)
}

/// Where the item `leaves[i]` is in starts, the braces closed since (an
/// implicit pattern's, a block's) being part of it.
fn item_start(leaves: &[Leaf<'_>], i: usize) -> usize {
    let mut depth = 0usize;
    for j in (0..i).rev() {
        match leaves[j].kind {
            "VRBrace" | "RBrace" => depth += 1,
            "VLBrace" | "LBrace" if depth == 0 => return j + 1,
            "VLBrace" | "LBrace" => depth -= 1,
            "VSemi" | "Semi" if depth == 0 => return j + 1,
            _ => {}
        }
    }
    0
}

/// The `{`, written or the layout's, that opens the block `leaves[i]` is in.
fn opener(leaves: &[Leaf<'_>], i: usize) -> Option<usize> {
    let mut at = item_start(leaves, i);
    while at > 0 && !leaves[at - 1].opens_block() {
        at = item_start(leaves, at - 1);
    }
    at.checked_sub(1)
}

/// `text` cut into the stretches an editor colours, each with its token
/// type (one of [`TOKEN_TYPES`]) and modifiers, in order and none inside
/// another: each token by what the lexer made of it, and each name by
/// what `resolved` says it is (see [`resolved`]).  A name `resolved` does
/// not have is what `spelled` says of its spelling, if anything (the
/// REPL's guess, for an entry that does not read yet), then what `text`
/// declares it as, and then a variable, a type or an operator by how it is
/// spelled.  What is not in any stretch, punctuation, is not coloured.  The
/// language server's semantic tokens and the REPL's prompt are both made
/// from this, so that they agree.
pub fn classified(
    text: &str,
    resolved: &BTreeMap<(usize, usize), (&'static str, u32)>,
    spelled: &dyn Fn(&str) -> Option<&'static str>,
) -> Vec<Coloured> {
    let t = tree::read("", text);
    let mut spans: Vec<Coloured> = Vec::new();
    let mut leaves_of = Vec::new();
    leaves(&t.root, text, (false, false), &mut leaves_of, &mut spans);
    let words = Words { leaves: &leaves_of, resolved, spelled, declared: OnceCell::new(), imports: OnceCell::new(), tree: &t };
    for (i, leaf) in leaves_of.iter().enumerate().filter(|(_, l)| l.span.0 < l.span.1) {
        let what = match leaf.kind {
            _ if leaf.attribute || words.attribute_at(i) => "decorator",
            "Str" | "Char" | "InterpStart" | "InterpMid" | "InterpEnd" => "string",
            "Decimal" | "Binary" | "Octal" | "Hexadecimal" | "Float" => "number",
            // a hole left for later, `?name`: gold in our themes
            "Goal" => "decorator",
            "LowerIdent" | "UpperIdent" | "QualLower" | "QualUpper" | "BacktickIdent" | "OpIdent" | "ConOpIdent" => {
                words.name(i, &mut spans);
                continue;
            }
            _ if keyword::RESERVED.contains(&leaf.text) => "keyword",
            _ => continue,
        };
        spans.push((leaf.span, what, 0));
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

/// The names of a text, and what is known of each.
struct Words<'t> {
    leaves: &'t [Leaf<'t>],
    resolved: &'t BTreeMap<(usize, usize), (&'static str, u32)>,
    spelled: &'t dyn Fn(&str) -> Option<&'static str>,
    /// what the text declares, read once something is not resolved
    declared: OnceCell<Declared<'t>>,
    /// the modules its `use`s name
    imports: OnceCell<HashMap<String, String>>,
    tree: &'t Tree<'t>,
}

impl Words<'_> {
    fn kind(&self, i: usize) -> &str {
        self.leaves.get(i).map_or("", |l| l.kind)
    }

    fn before(&self, i: usize) -> &str {
        i.checked_sub(1).map_or("", |j| self.kind(j))
    }

    fn declared(&self, name: &str) -> Option<&'static str> {
        self.declared.get_or_init(|| Declared::of(self.tree)).get(name)
    }

    /// Whether `leaves[i]` is the `@` or the name of an attribute in an item
    /// that did not parse: `@pub`, and not the `x@p` of a pattern.
    fn attribute_at(&self, i: usize) -> bool {
        let at = |i: usize| {
            let named = self.leaves.get(i + 1).is_some_and(|n| n.kind == "LowerIdent" && self.leaves[i].touches(n));
            self.kind(i) == "At" && named && i.checked_sub(1).is_none_or(|j| !self.leaves[j].touches(&self.leaves[i]) || self.leaves[j].ends_item())
        };
        at(i) || i > 0 && at(i - 1)
    }

    /// Whether `leaves[i]` is the name of a macro called, `twice!( .. )`.
    fn called(&self, i: usize) -> bool {
        let bang = self.leaves.get(i + 1).is_some_and(|b| b.kind == "Bang" && self.leaves[i].touches(b));
        bang && matches!(self.kind(i), "LowerIdent" | "QualLower") && matches!(self.kind(i + 2), "LParen" | "LBracket" | "LBrace")
    }

    /// Whether `leaves[i]` is the `$` of a macro's `$x`.
    fn sigil(&self, i: usize) -> bool {
        self.leaves[i].in_macro
            && self.leaves[i].text == "$"
            && !self.resolved.contains_key(&self.leaves[i].span)
            && self.leaves.get(i + 1).is_some_and(|x| x.kind == "LowerIdent" && self.leaves[i].touches(x))
    }

    /// What the name `leaves[i]` is coloured, and its path.
    fn name(&self, i: usize, spans: &mut Vec<Coloured>) {
        let leaf = &self.leaves[i];
        let (s, e) = leaf.span;
        let mut put = |span: (usize, usize), ty: &'static str, modifiers: u32| spans.push((span, ty, modifiers));
        // a macro's
        if self.sigil(i) {
            return put((s, self.leaves[i + 1].span.1), "parameter", 0);
        }
        if i > 0 && self.sigil(i - 1) {
            return;
        }
        // (`$x:term`)
        if i > 2 && self.kind(i - 1) == "Colon" && self.sigil(i - 3) && self.leaves[i - 1].touches(leaf) {
            return put((s, e), "type", 0);
        }
        let called = self.called(i);
        let written = leaf.text.trim_matches('`');
        let start = s + (leaf.text.len() - leaf.text.trim_start_matches('`').len());
        let qualified = matches!(leaf.kind, "QualLower" | "QualUpper" | "BacktickIdent");
        let short = if qualified { names::short(written) } else { written };
        let end = start + written.len();
        // the name part, and the module path before it (of several, `M.x`
        // and `x`, the last: the name, after its module's); not a name that
        // was there before the one now written was (`area` in `areas`)
        let whole = |a: usize, b: usize| b == end && (a == start || a > start && self.tree.source[start..a].ends_with('.'));
        let hit = self.resolved.range((start, start)..=(end, end)).filter(|((a, b), _)| whole(*a, *b)).last().map(|(span, v)| (*span, *v));
        let ((a, b), ty, modifiers) = match hit {
            Some((span, (ty, modifiers))) if !called => (span, ty, modifiers),
            _ => {
                let span = (end - short.len(), end);
                if called {
                    (span, "macro", 0)
                } else if soft_at(self.leaves, i).is_some() {
                    (span, "keyword", 0)
                } else if self.names_module(i) {
                    return put((start, end), "namespace", 0);
                } else {
                    (span, self.guessed(i, written, short), 0)
                }
            }
        };
        if a > start && self.tree.source[start..a].ends_with('.') {
            self.path((start, a - 1), ty, &mut put);
        }
        put((a, if called { b + 1 } else { b }), ty, modifiers);
    }

    /// The path before a name: modules, but for the type a constructor, or a
    /// field or a method written under its type (`Point.x`), is of.
    fn path(&self, (s, e): (usize, usize), of: &str, put: &mut impl FnMut((usize, usize), &'static str, u32)) {
        let written = &self.tree.source[s..e];
        let last = names::short(written);
        let ty = match of {
            "enumMember" => Some("type"),
            "property" | "method" | "event" if !self.imports.get_or_init(|| imports(self.tree.source)).contains_key(written) => {
                (self.spelled)(last).or_else(|| self.declared(last)).filter(|ty| matches!(*ty, "type" | "interface"))
            }
            _ => None,
        };
        let Some(ty) = ty else { return put((s, e), "namespace", 0) };
        if last.len() < written.len() {
            put((s, e - last.len() - 1), "namespace", 0);
        }
        put((e - last.len(), e), ty, 0);
    }

    /// Whether `leaves[i]`, which nothing resolved, stands where a module is
    /// named: `module M where`, `use M`, `as M`.
    fn names_module(&self, i: usize) -> bool {
        if !matches!(self.kind(i), "UpperIdent" | "QualUpper") {
            return false;
        }
        match self.before(i) {
            "Module" => true,
            // (but for `use T.*` and `use T.C`, of a type `T`)
            "Use" => {
                let is = |name: &str, ty: &str| (self.spelled)(name).or_else(|| self.declared(name)) == Some(ty);
                let path = self.leaves[i].text;
                let last = names::short(path);
                let of_type = self.kind(i + 1) == "OpIdent" && is(last, "type");
                let of_constructor = path.strip_suffix(last).is_some_and(|t| is(names::short(t.trim_end_matches('.')), "type"));
                // (in a file that parses, a type would be resolved)
                self.tree.errors.is_empty() || !(of_type || of_constructor && is(last, "enumMember"))
            }
            _ => i > 0 && soft_at(self.leaves, i - 1) == Some(Soft::As),
        }
    }

    /// What a name nothing resolved is, by its spelling.
    fn guessed(&self, i: usize, written: &str, short: &str) -> &'static str {
        if self.before(i) == "LowerIdent" && soft_at(self.leaves, i - 1) == Some(Soft::Macro) {
            return "macro";
        }
        let known = || (self.spelled)(written).or_else(|| self.declared(short));
        match self.kind(i) {
            // An operator the compiler did not resolve is the language's own
            // (`..`, the `*` of grades), but where nothing is resolved: in
            // `infixl 6 <+>`, and in a text that does not parse.
            "OpIdent" | "ConOpIdent" => {
                let first = (item_start(self.leaves, i)..i).find(|&j| !self.leaves[j].text.is_empty());
                let in_fixity = matches!(first.and_then(|j| soft_at(self.leaves, j)), Some(Soft::Infixl | Soft::Infixr | Soft::Infix));
                if in_fixity || !self.tree.errors.is_empty() { known().unwrap_or("operator") } else { "operator" }
            }
            _ if matches!(written, "True" | "False") => "boolean",
            // (a field's name is any other's too: it is one after a `.` and
            // where it is given or declared)
            _ if known() == Some("property") && self.before(i) != "Period" && !matches!(self.kind(i + 1), "Equals" | "Colon") => "variable",
            _ => known().unwrap_or(if short.starts_with(char::is_uppercase) { "type" } else { "variable" }),
        }
    }
}

/// What the package knows of a spelling nothing resolved where it is
/// written: what module `module` declared and used when it last parsed, what
/// the modules it imports give, and the prelude's names.
struct Known<'a> {
    pkg: &'a Package,
    facts: &'a Facts,
    names: std::rc::Rc<Names>,
    text: &'a str,
    /// what each spelling asked for was, and what the module's own names and
    /// those it uses are: a file is asked about name by name
    asked: RefCell<HashMap<String, Option<&'static str>>>,
    here: OnceCell<HashMap<String, &'static str>>,
    /// the prelude's and the imported names, by what they are written as:
    /// `map`, `L.map`
    others: OnceCell<HashMap<String, usize>>,
}

/// The names a file's `use`s list, each with its module: `use M (a, B)`.
fn listed(text: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    for (at, _) in text.match_indices("use ").filter(|(at, _)| *at == 0 || text[..*at].ends_with('\n')) {
        let rest = &text[at + 4..];
        let Some((path, names)) = rest.split_once('(') else { break };
        if path.contains('\n') {
            continue;
        }
        let names = names.split(')').next().unwrap_or("");
        out.extend(names.split(',').map(|n| (path.trim(), n.trim())).filter(|(_, n)| !n.is_empty()));
    }
    out
}

/// The types whose constructors a file's `use`s bring: `use M.T.*`.
fn globbed(text: &str) -> impl Iterator<Item = &str> {
    text.lines().filter_map(|l| l.strip_prefix("use ")?.trim_end().strip_suffix(".*"))
}

impl Known<'_> {
    fn of(&self, written: &str) -> Option<&'static str> {
        if let Some(known) = self.asked.borrow().get(written) {
            return *known;
        }
        let known = self.find(written);
        self.asked.borrow_mut().insert(written.to_string(), known);
        known
    }

    fn find(&self, written: &str) -> Option<&'static str> {
        let short = names::short(written);
        let here = self.here.get_or_init(|| {
            let own = self.names.definitions.iter().filter(|d| !d.kind.local()).map(|d| (&d.name, d.kind, &d.ty));
            let used = self.names.references.iter().filter_map(|r| match &r.target {
                Target::External { name, kind, ty, .. } => Some((name, *kind, ty)),
                Target::Here(_) => None,
            });
            let mut here = HashMap::new();
            for (name, kind, ty) in own.chain(used) {
                let name = names::short(name);
                if !here.contains_key(name) {
                    here.insert(name.to_string(), kind_token(kind, name, ty.as_deref()));
                }
            }
            here
        });
        if let Some(ty) = here.get(short) {
            return Some(ty);
        }
        let index = &self.facts.index;
        let others = self.others.get_or_init(|| {
            // (a derive is a name only in an attribute: elsewhere it is the
            // type or the trait that shares its name)
            let mut others = HashMap::new();
            for (u, info) in &index.info {
                if !index.own(*u) && !info.kind.local() && !matches!(info.kind, Kind::Instance | Kind::Derive) {
                    others.insert(names::short(&info.text).to_string(), *u);
                }
            }
            let modules = imports(self.text);
            for (called, path) in &modules {
                for (u, (_, name, _)) in index.external.iter().filter(|(_, (module, _, kind))| module == path && *kind != Kind::Derive) {
                    others.insert(format!("{called}.{name}"), *u);
                }
            }
            // `use M (area, Shape)`, `M` another module of the package or not
            for (path, name) in listed(self.text) {
                let external = || index.external.iter().find(|(_, (module, x, kind))| module == path && x == name && *kind != Kind::Derive).map(|(u, _)| *u);
                let own = || index.info.iter().find(|(u, i)| index.own(**u) && !i.kind.local() && i.kind != Kind::Derive && i.text == name).map(|(u, _)| *u);
                if let Some(u) = external().or_else(own) {
                    others.insert(name.to_string(), u);
                }
            }
            // `use M.T.*`, the constructors of `T`
            for path in globbed(self.text) {
                let of = names::short(path);
                for (u, i) in &index.info {
                    let parent = i.parent.and_then(|p| index.info.get(&p));
                    if i.kind == Kind::Constructor && parent.is_some_and(|p| names::short(&p.text) == of) {
                        others.insert(names::short(&i.text).to_string(), *u);
                    }
                }
                let module = path.strip_suffix(of).map(|m| m.trim_end_matches('.'));
                for (u, (m, name, kind)) in &index.external {
                    if *kind == Kind::Constructor && (m == path || Some(m.as_str()) == module) {
                        others.insert(name.clone(), *u);
                    }
                }
            }
            others
        });
        let u = *others.get(written)?;
        let kind = index.info.get(&u).map(|i| i.kind).or_else(|| index.external.get(&u).map(|e| e.2))?;
        let ty = names::type_of(&self.pkg.read, &self.facts.analysis, index, u);
        Some(kind_token(kind, short, ty.as_deref()))
    }
}

/// The cells of the literate file `text` that are Idyll and no part of its
/// module, its run cells and sketches: where each starts, and what it says.
pub fn cells_beside(text: &str) -> Vec<(usize, String)> {
    let read = idyllic::literate::read(text);
    let beside = read.cells.iter().filter(|c| c.kind != idyllic::literate::Kind::Code);
    beside.map(|c| (c.body.start, read.text(text, &c.body).to_string())).collect()
}

/// The file coloured: each token by what it is, each name by what it was
/// resolved to (where the package was analysed as the file is now).
/// `beside` is a literate file's other cells ([`cells_beside`]), whose
/// names nothing resolves: each is what the module knows it as. `written` is
/// the file as it is, which `text`, its code, has the lines and bytes of and
/// not the characters.
pub fn semantic_tokens(
    pkg: &Package,
    facts: &Facts,
    module: usize,
    text: &str,
    shift: Option<&Shift>,
    beside: &[(usize, String)],
    written: &str,
    encoding: Encoding,
) -> Value {
    let names = facts.names(&pkg.read, module);
    let resolved = resolved(&names, |span| match shift {
        Some(s) => s.span_to_new(span),
        None => Some(span),
    });
    let known = Known { pkg, facts, names, text, asked: Default::default(), here: OnceCell::new(), others: OnceCell::new() };
    let spelled = |name: &str| known.of(name);
    let mut coloured = classified(text, &resolved, &spelled);
    for (at, cell) in beside {
        coloured.extend(classified(cell, &BTreeMap::new(), &spelled).into_iter().map(|((a, b), ty, m)| ((a + at, b + at), ty, m)));
    }
    coloured.sort_by_key(|(span, ..)| *span);
    let spans = coloured.into_iter().map(|(span, ty, m)| (span, token_type(ty), m));
    // relative to the one before, a line each (no token spans lines)
    let lines = Lines::new(written, encoding);
    let mut data: Vec<u32> = Vec::new();
    let (mut last_line, mut last_col) = (0usize, 0usize);
    for ((s, e), ty, m) in spans {
        let mut from = s;
        while from < e {
            let to = written[from..e].find('\n').map_or(e, |i| from + i);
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

#[cfg(test)]
mod tests {
    use super::*;

    /// What each stretch of `text` is coloured as, nothing having resolved
    /// its names: the text of each, and its token type.
    fn unresolved(text: &str) -> Vec<(String, &'static str)> {
        classified(text, &BTreeMap::new(), &|_| None).into_iter().map(|((a, b), ty, _)| (text[a..b].to_string(), ty)).collect()
    }

    /// A program for each soft keyword, in which it is one.
    fn soft_in_use(k: Soft) -> &'static str {
        match k {
            Soft::Record => "record P = { x : Int }",
            Soft::Trait => "trait Sized a where\n  size : a -> Int",
            Soft::Instance => "instance Sized Int where\n  size n = n",
            Soft::Macro => "macro twice where\n  ($x:term) => $x + $x",
            Soft::Infixl => "infixl 6 <+>",
            Soft::Infixr => "infixr 6 <+>",
            Soft::Infix => "infix 4 <+>",
            Soft::As => "use Std.Collections.List as L",
            Soft::Auto => "f : {a : Type} -> {auto o : Ord a} -> a -> a",
            Soft::Return => "f body =\n  handle body () with\n    return x -> x",
            Soft::Impossible => "f v impossible",
        }
    }

    #[test]
    fn every_keyword_is_coloured_as_one() {
        for w in keyword::RESERVED {
            // (the two the layout gives back as names where they do no work)
            let text = match *w {
                "of" => "x = case y of z -> z",
                "handle" => "x = handle y () with z k -> z",
                w => w,
            };
            assert!(unresolved(text).contains(&(w.to_string(), "keyword")), "{w}: {:?}", unresolved(text));
        }
        for k in Soft::ALL {
            let text = soft_in_use(*k);
            // (a macro is taken out before the parser, which reads none)
            assert!(*k == Soft::Macro || tree::read("", text).errors.is_empty(), "{text}");
            let word = k.word().to_string();
            assert!(unresolved(text).contains(&(word.clone(), "keyword")), "{text}: {:?}", unresolved(text));
            // and as a name where it is one
            let name = format!("f {word} = {word} + 1");
            assert!(!unresolved(&name).iter().any(|(_, ty)| *ty == "keyword"), "{name}: {:?}", unresolved(&name));
        }
    }

    #[test]
    fn a_keyword_is_one_in_code_that_does_not_parse() {
        // `(` is never closed, so nothing after it parses
        let text = "record P = { x : Int }\n\nkept body =\n  handle body () with\n    return x -> (x, Nil\n    log m k -> k (";
        assert!(!tree::read("", text).errors.is_empty());
        let got = unresolved(text);
        for w in ["record", "handle", "with", "return"] {
            assert!(got.contains(&(w.to_string(), "keyword")), "{w}: {got:?}");
        }
    }

    #[test]
    fn every_name_has_a_colour_though_nothing_resolved_it() {
        for text in Soft::ALL.iter().map(|k| soft_in_use(*k)).chain([
            "f x = case x of\n  Just y -> M.g (y `h` 1)\n  Nothing -> twice!(x)",
            "module Inner where\n  data T = A | B Int",
            "codata S where\n  Head : S -> Int\n\nones = cocase\n  Head -> 1",
            "effect E where\n  @many op : () -> Bool",
            "broken x = (g x",
        ]) {
            let spans: Vec<(usize, usize)> = classified(text, &BTreeMap::new(), &|_| None).into_iter().map(|(s, ..)| s).collect();
            for (at, c) in text.char_indices().filter(|(_, c)| c.is_alphanumeric()) {
                assert!(spans.iter().any(|(a, b)| *a <= at && at < *b), "`{c}` at {at} of {text:?} has no colour");
            }
        }
    }

    #[test]
    fn a_name_nothing_resolved_is_coloured_by_what_the_file_declares() {
        let text = "\
use Std.Collections.List as L

data Shape = Circle Int | Square Int

effect Log where
  log : String -> ()

area : Shape -> Int
area s = case s of
  Circle r -> r

broken = area (Circle (log
";
        let got = unresolved(text);
        let last = |w: &str| got.iter().rev().find(|(t, _)| t == w).map(|(_, ty)| *ty);
        assert_eq!(last("Std.Collections.List"), Some("namespace"));
        assert_eq!(last("L"), Some("namespace"));
        assert_eq!(last("Shape"), Some("type"));
        assert_eq!(last("Circle"), Some("enumMember"));
        assert_eq!(last("log"), Some("event"));
        assert_eq!(last("area"), Some("function"));
        assert_eq!(last("broken"), Some("variable"));
        assert_eq!(last("r"), Some("variable"));
    }

    #[test]
    fn a_macro_is_coloured_where_it_is_declared_and_called() {
        let text = "macro twice where\n  ($x:term) => $x + $x\n\nfour = twice!(2)";
        let got = unresolved(text);
        assert!(got.contains(&("twice".into(), "macro")), "{got:?}");
        assert!(got.contains(&("twice!".into(), "macro")), "{got:?}");
        assert_eq!(got.iter().filter(|t| **t == ("$x".into(), "parameter")).count(), 3, "{got:?}");
        assert!(got.contains(&("term".into(), "type")), "{got:?}");
    }

    #[test]
    fn a_constructors_path_ends_in_its_type() {
        let text = "x = Shapes.Shape.Circle 2";
        let resolved = BTreeMap::from([((17, 23), ("enumMember", 0))]);
        let got: Vec<(&str, &str)> = classified(text, &resolved, &|_| None).into_iter().map(|((a, b), ty, _)| (&text[a..b], ty)).collect();
        assert!(got.contains(&("Shapes", "namespace")), "{got:?}");
        assert!(got.contains(&("Shape", "type")), "{got:?}");
        assert!(got.contains(&("Circle", "enumMember")), "{got:?}");
    }

    /// The VS Code grammar, which colours a file until the server does, has
    /// every keyword and no word that is not one.
    #[test]
    fn the_grammar_has_the_keywords() {
        let grammar: Value = serde_json::from_str(include_str!("../../../editors/vscode/syntaxes/idyll.tmLanguage.json")).unwrap();
        for rule in grammar["repository"]["keyword"]["patterns"].as_array().unwrap() {
            assert!(rule["name"].as_str().unwrap().starts_with("keyword."), "{rule}");
            let hidden = rule["match"].as_str().unwrap().split("(?:").skip(1).any(|g| g.starts_with(|c: char| c.is_ascii_lowercase()));
            assert!(!hidden, "a word in a group that is not `(word|word)`: {rule}");
        }
        let mut found: std::collections::BTreeSet<&str> = Default::default();
        let rules = |of: &str| grammar["repository"][of]["patterns"].as_array().unwrap().iter();
        for rule in rules("keyword").chain(rules("module")) {
            // each word is in a group of words alone: `(case|of)`
            for group in rule["match"].as_str().unwrap().split('(').filter_map(|g| g.split(')').next()) {
                if !group.is_empty() && group.chars().all(|c| c.is_alphabetic() || c == '|' || c == '∞') {
                    found.extend(group.split('|'));
                }
            }
        }
        let words = keyword::RESERVED.iter().copied().chain(Soft::ALL.iter().map(|k| k.word()));
        assert_eq!(found, words.collect());
    }

    #[test]
    fn the_names_a_use_lists() {
        assert_eq!(listed("use A.B (c, D)\nuse E\nuse F (g)\n"), [("A.B", "c"), ("A.B", "D"), ("F", "g")]);
    }

    #[test]
    fn a_soft_keyword_in_each_form_the_parser_reads() {
        for (text, word) in [
            ("trait (Eq a) => Foo a where\n  foo : a", "trait"),
            ("instance (Eq a) => Eq (List a) where\n  eq x y = True", "instance"),
            ("instance (Sh Int) where\n  sh n = n", "instance"),
            ("infixl 0x6 <+>", "infixl"),
            ("no v {n} impossible", "impossible"),
            ("f x = case x of\n  Nil impossible", "impossible"),
            ("@pub record P = { x : Int }", "record"),
        ] {
            let got = unresolved(text);
            assert!(tree::read("", text).errors.is_empty(), "{text}: {:?}", tree::read("", text).errors);
            assert!(got.contains(&(word.to_string(), "keyword")), "{text}: {got:?}");
        }
        for text in ["record True = 1", "trait (x) = x", "f x = if x then y else impossible", "use M\nas = 1"] {
            let got = unresolved(text);
            let word = text.split(|c: char| !c.is_alphabetic()).find(|w| matches!(*w, "record" | "trait" | "impossible" | "as")).unwrap();
            assert!(!got.contains(&(word.to_string(), "keyword")), "{text}: {got:?}");
        }
    }

    #[test]
    fn a_name_is_coloured_whole_though_what_it_was_is_resolved() {
        // `area` was there, and is `areaBig` now
        let resolved = BTreeMap::from([((4, 8), ("function", 0))]);
        let got = classified("x = areaBig 3", &resolved, &|_| None);
        assert!(got.contains(&((4, 11), "variable", 0)), "{got:?}");
    }

    #[test]
    fn a_goal_is_coloured_whole() {
        assert!(unresolved("later n = ?later").contains(&("?later".into(), "decorator")));
    }
}
