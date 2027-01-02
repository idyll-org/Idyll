//! `pipe`: a chain of calls on one value is written with `|>` (docs/
//! STYLE.md, "Pipes", Chris, 2026-12-24: "where you have some data and you
//! want to call successive functions on it like OO languages have `.`
//! chains").
//!
//! Fires on three or more calls, one inside the next, each given the one
//! inside it as its last argument: `f a (g b (h x))` is `x |> h |> g b |> f
//! a`, and `sum (map sq (filter even xs))` is `xs |> filter even |> map sq
//! |> sum`. Two calls, `showInt (length xs)`, are left as they are.
//!
//! A step is a name (a path in front of it or not) applied to what it is
//! given before the value, if anything. Not a step, so a chain stops before
//! it: a constructor (`Just (Left (f x))`), an operator or a section, a
//! function that is an expression of its own (a lambda, a `case`, an `if`),
//! and a call given a type, an implicit or an `auto` argument. Nothing is
//! looked for in a type, a pattern, a macro's call or a string's hole. A
//! chain that gives its value to a step again (`stringSlice s i
//! (stringByteLength s)`) is none.
//!
//! What is piped is the data the calls work on (Chris, 2026-12-24: chains
//! that pipe an index or a literal key are skipped): where the innermost
//! call is given a literal (`getHeader h "Connection"`), an empty start
//! (`V.empty`, `Nil`), a `Bool`, or an `Int` or `Nat` beside other
//! arguments (`S.take s i`), that call is the value ([`is_data`]). The
//! value is a name, a call or a field: `f x` checks `x` against what `f`
//! takes, but `x |> f` works out `x`'s type from `x` alone, which a lambda,
//! a sequence or an operator such as `::` may not give. Further out, the
//! chain stops at a call given something other than the data: a function,
//! a bound or an index beside other arguments, a second value of a kind, or
//! an element added to what the call gives ([`takes_data`]; Chris,
//! 2026-12-26: "Tighten the pipe lint").
//!
//! A finding is a warning where its fix is safe, and a hint otherwise, so
//! that CI denying the rule asks only for what `idyll lint --fix` makes.
//!
//! Two places the checker would not take a chain the types allow: a call
//! of the function the chain is in is no step (given to `|>`, it is a
//! value whose unwritten grades the checker has not settled inside its
//! own definition); and a local value with no signature that a condition
//! splits on is not looked in ([`split_value`]). A chain inside
//! parentheses, an argument, an operand or a field is reported only where
//! it fits on its line piped: `idyll fmt` would break it inside them.
//!
//! `|>`'s type does not depend on what it is given, `(x : [r] a) -> (f : (y
//! : [r] a) -> b ! e) -> b ! e`, so a step is only one where the checker's
//! type of its function takes the value by an explicit binder that what
//! comes after it does not name, and that no implicit or `auto` binder
//! follows: `replicate : (n : Nat) -> a -> Vec n a` given `n` is a step, `vec
//! : (n : Nat) -> Vec n Int` is not. `|>` takes `a` and `b` in `Type`, as
//! type parameters that may be shared: so no step takes or gives a type,
//! one the file declares above `Type`, or a linear one (`MArray`, `StArray`,
//! what the file uses of `Std.Collections.Mut`, and what it declares to
//! hold one). With no types (a
//! file being typed, a package with errors), the rule is quiet.
//!
//! The fix is safe where it gives the same Cut, which with the pipes
//! lowered as the call they are (idyll-org/idyll#219) is where each step is
//! given only values before the value it pipes (names given no implicit
//! arguments, literals of builtin types, lambdas, sections, constructors
//! given values; a literal of another type is a call of `fromInt`, and a
//! polymorphic name or a method, `V.empty` or `show`, is a call on its
//! implicit arguments): `x |> f` computes `x` before `f`,
//! and `f (k z) x` computes `k z` first. Where a step is given a call, the
//! fix is unsafe: that call is made after the value, not before. No fix
//! where a comment sits inside the chain, or in a function no signature
//! gives a type, whose effects the checker works out from its body: there
//! `|>`'s own effect variable is left unknown.

use crate::syntax::{self, column, is_token, kids, reindent, text, unwrap};
use crate::{Context, Facts};
use idyllic_diagnostics::{Applicability, Diagnostic, Edit, Fix, Severity};
use idyllic_format::tree::{Branch, Kind, Syntax};
use idyllic_span::Span;
use std::collections::HashSet;
use std::rc::Rc;

/// `idyll fmt`'s width.
const WIDTH: usize = 100;

/// How many calls make a chain.
const LEAST: usize = 3;

/// Nodes not looked into: types, patterns' declarations, what a macro or a
/// string's hole holds, and what is not an expression.
const SKIPPED: &[Kind] = &[
    Kind::Annot,
    Kind::Arrow,
    Kind::DataDecl,
    Kind::RecordDecl,
    Kind::EffectDecl,
    Kind::EffectAlias,
    Kind::UseDecl,
    Kind::FixityDecl,
    Kind::AttrLine,
    Kind::MacroCall,
    Kind::MacroDecl,
    Kind::InterpA,
    Kind::InterpHole,
    Kind::Error,
];

pub fn check(cx: &Context<'_>, out: &mut Vec<Diagnostic>) {
    let mut big = large_types(cx.text);
    big.extend(linear_types(cx.text, cx.tree));
    let mut names = HashSet::new();
    signed(cx.text, cx.tree, &mut names);
    let cx = Rule { cx, big: &big, signed: &names };
    walk(&cx, cx.cx.tree, None, &Scope::default(), out);
}

/// Where the walk is: what the chains under it may become.
#[derive(Clone, Default)]
struct Scope<'s> {
    /// in a function with no signature, whose type, its effects among it,
    /// is worked out from its body
    inferred: bool,
    /// the definitions it is inside, by name: a step that calls one of
    /// them is a recursive call
    defs: Vec<&'s str>,
    /// the names the definition at the top splits on: an `if`'s condition,
    /// a `case`'s scrutinee or a guard writes them
    split: Rc<HashSet<&'s str>>,
    /// in the right-hand side of a local value with no signature that one
    /// of those splits on
    split_value: bool,
    /// inside parentheses, an argument, an operand or a field: a chain
    /// there that `idyll fmt` would break over lines breaks inside them
    nested: bool,
}

/// What the rule reads: the file, and the types no value of which `|>`
/// can take: those above `Type`, and linear ones.
struct Rule<'a> {
    cx: &'a Context<'a>,
    big: &'a HashSet<String>,
    /// the names a signature gives a type
    signed: &'a HashSet<String>,
}

/// The types known to be linear, whose values are never shared: `|>` takes
/// its `a` and `b` as type parameters that may be, and the checker refuses
/// a linear type for one (`MArray`, the one native linear type, and Std's
/// `StArray` and `Std.Collections.Mut`'s, which are or hold one), and the
/// data types and type synonyms the file declares that hold one. One
/// declared so in another package is not seen here.
///
/// The mutable collections are named as the persistent ones are, and a type
/// is read here as it is written, so `HashMap` is taken for a linear one
/// wherever the file names `Std.Collections.Mut.HashMap`, both or not.
fn linear_types(src: &str, tree: &Syntax) -> HashSet<String> {
    let mut linear: HashSet<String> = ["MArray", "StArray"].into_iter().map(String::from).collect();
    linear.extend(src.split("Std.Collections.Mut.").skip(1).map(|rest| rest.chars().take_while(|c| c.is_alphanumeric()).collect::<String>()).filter(|name| !name.is_empty()));
    let mut decls = Vec::new();
    fn find<'t>(s: &'t Syntax, out: &mut Vec<&'t Branch>) {
        let Syntax::Branch(b) = s else { return };
        if matches!(b.kind, Kind::DataDecl | Kind::RecordDecl) {
            out.push(b);
            return;
        }
        b.kids.iter().for_each(|k| find(k, out));
    }
    find(tree, &mut decls);
    let mut named: Vec<(String, &str)> = decls
        .iter()
        .filter_map(|d| {
            let mut toks = Vec::new();
            syntax::tokens(&Syntax::Branch((*d).clone()), &mut toks);
            let name = toks.iter().find(|t| t.0 == Kind::Upper)?;
            Some((src[name.1..name.2].to_string(), text(&Syntax::Branch((*d).clone()), src)))
        })
        .collect();
    // (a synonym, `StArray a = MArray a`)
    for line in src.lines() {
        let Some((lhs, rhs)) = line.split_once(" = ") else { continue };
        let mut words = lhs.split_whitespace();
        let Some(name) = words.next().filter(|n| n.starts_with(char::is_uppercase) && n.chars().all(|c| c.is_alphanumeric() || c == '_')) else { continue };
        if words.all(|w| w.starts_with(char::is_lowercase)) {
            named.push((name.to_string(), rhs));
        }
    }
    loop {
        let more: Vec<String> = named.iter().filter(|(n, t)| !linear.contains(n) && linear.iter().any(|l| mentions(t, l))).map(|(n, _)| n.clone()).collect();
        if more.is_empty() {
            return linear;
        }
        linear.extend(more);
    }
}

/// The types (and type functions) the file declares to live in `Type 1` or
/// above: `data Tm : Type -> Type 1 where`, `Nt : Type 1`. `|>` takes
/// its value and what it gives in `Type`, so a step that takes or gives one
/// of these is none (a type declared so in another module is not seen
/// here: `idyll lint --fix` checks the package after its fixes, and keeps
/// none that do not check).
fn large_types(src: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    for line in src.lines() {
        let line = line.strip_prefix("data ").unwrap_or(line);
        let Some((name, kind)) = line.split_once(" : ") else { continue };
        let name = name.trim();
        if !name.starts_with(char::is_uppercase) || !name.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '\'') {
            continue;
        }
        let kind = kind.trim().trim_end_matches(" where").trim();
        let last = binders(kind).last().map_or(kind, |p| p.text);
        if last.strip_prefix("Type ").is_some_and(|n| n.trim().parse::<u32>().is_ok_and(|n| n >= 1)) {
            out.insert(name.to_string());
        }
    }
    out
}

/// `parent` is the node `s` is a child of, to see what the rewritten chain
/// sits in.
fn walk<'t>(cx: &Rule<'_>, s: &'t Syntax, parent: Option<&'t Branch>, scope: &Scope<'t>, out: &mut Vec<Diagnostic>) {
    let Syntax::Branch(b) = s else { return };
    if SKIPPED.contains(&b.kind) {
        return;
    }
    let src = cx.cx.text;
    let mut scope = scope.clone();
    match b.kind {
        Kind::Item => scope.split = Rc::new(split_on(src, b)),
        Kind::Line => {
            scope.inferred |= unsigned_function(cx, b);
            if let Some(name) = defined(src, b) {
                scope.defs.push(name);
                scope.split_value |= parent.is_some_and(|p| split_value(src, p, b, name, &scope.split));
            }
        }
        _ => {}
    }
    // (a line of its own again, or not)
    match b.kind {
        Kind::Item | Kind::Line | Kind::Plain | Kind::Guards | Kind::Guard | Kind::AltPlain | Kind::AltGuards | Kind::AltGuard | Kind::LetE | Kind::WhereClause => {
            scope.nested = false
        }
        Kind::Paren | Kind::Link | Kind::SeqA | Kind::Braced | Kind::BracedItem | Kind::RecordLit | Kind::FieldValue | Kind::FieldVal | Kind::EqField => {
            scope.nested = true
        }
        _ => {}
    }
    if b.kind == Kind::App && !scope.split_value {
        if let Some(chain) = chain(cx, b, &scope.defs) {
            report(cx, b, parent, &chain, &scope, out);
            // (what is inside the steps' other arguments, and the value,
            // may hold chains of their own)
            let inner = Scope { nested: true, ..scope.clone() };
            for step in &chain.steps {
                for a in &step.args {
                    walk(cx, a, None, &inner, out);
                }
            }
            walk(cx, chain.value, None, &inner, out);
            return;
        }
    }
    let ks = kids(b);
    for (i, k) in ks.iter().enumerate() {
        // (an equation's left-hand side, and an alternative's, is a pattern)
        if i == 0 && matches!(b.kind, Kind::Line | Kind::Alt | Kind::WithClause) {
            continue;
        }
        // (an argument)
        if i > 0 && b.kind == Kind::App {
            let arg = Scope { nested: true, ..scope.clone() };
            walk(cx, k, Some(b), &arg, out);
            continue;
        }
        walk(cx, k, Some(b), &scope, out);
    }
}

/// The name an equation defines, `f` of `f x = ..` or `x = ..`: its
/// left-hand side's first token, a lower-case name.
fn defined<'s>(src: &'s str, line: &Branch) -> Option<&'s str> {
    if signature_name(src, line).is_some() {
        return None;
    }
    let lhs = kids(line).first().copied()?;
    let mut toks = Vec::new();
    syntax::tokens(lhs, &mut toks);
    toks.first().filter(|t| t.0 == Kind::Lower).map(|t| &src[t.1..t.2])
}

/// The names that are the whole of an `if`'s condition, a `case`'s
/// scrutinee or a guard, anywhere in `item`: what is split on there is
/// the variable, refined in each branch (`if b and c` splits on a call).
fn split_on<'s>(src: &'s str, item: &Branch) -> HashSet<&'s str> {
    fn find<'s>(src: &'s str, s: &Syntax, out: &mut HashSet<&'s str>) {
        let Syntax::Branch(b) = s else { return };
        if matches!(b.kind, Kind::IfE | Kind::CaseE | Kind::Guard | Kind::AltGuard) {
            if let Some(cond) = kids(b).get(1) {
                let bare = unwrap(syntax::unparen(cond, src));
                let mut toks = Vec::new();
                syntax::tokens(bare, &mut toks);
                if let [(Kind::Lower, from, to)] = toks[..] {
                    out.insert(&src[from..to]);
                }
            }
        }
        b.kids.iter().for_each(|k| find(src, k, out));
    }
    let mut out = HashSet::new();
    find(src, &Syntax::Branch(item.clone()), &mut out);
    out
}

/// Whether `line`, in the block `parent`, binds the local value `name`
/// with no signature, which a condition splits on. Its right-hand side's
/// type is worked out from it, and a call there of a function whose effects
/// are a variable, as `|>`'s are, leaves them unknown while the `let` is
/// checked: the checker then takes the value for one with effects, which
/// has none for the types to see (`define_opaque`), and an `if` on it
/// refines it to `True` and `False` in each branch, where what is still to
/// be solved in the branches' types (`V.empty`'s element) can't be.
fn split_value(src: &str, parent: &Branch, line: &Branch, name: &str, split: &HashSet<&str>) -> bool {
    if !matches!(parent.kind, Kind::LetE | Kind::WhereClause) || syntax::is_function_line(line) || !split.contains(name) {
        return false;
    }
    let signed = kids(parent).iter().any(|k| matches!(k, Syntax::Branch(l) if l.kind == Kind::Line && signature_name(src, l) == Some(name)));
    !signed
}

/// Whether `line` defines a function, by its parameters or a lambda, that
/// no signature in the file gives a type: the checker works its effects
/// out from its body, and `|>`'s effect, a variable of its own, is left
/// unknown there (`effects not allowed`).
fn unsigned_function(cx: &Rule<'_>, line: &Branch) -> bool {
    let src = cx.cx.text;
    if signature_name(src, line).is_some() {
        return false;
    }
    let ks = kids(line);
    let Some(lhs) = ks.first() else { return false };
    let mut toks = Vec::new();
    syntax::tokens(lhs, &mut toks);
    let Some(name) = toks.first().filter(|t| t.0 == Kind::Lower).map(|t| &src[t.1..t.2]) else { return false };
    let lambda = ks.get(1).is_some_and(|rhs| text(rhs, src).trim_start_matches('=').trim_start().starts_with('\\'));
    (syntax::is_function_line(line) || lambda) && !cx.signed.contains(name)
}

/// The name a signature line gives a type, `f` of `f : Int -> Int`.
fn signature_name<'s>(src: &'s str, line: &Branch) -> Option<&'s str> {
    let [Syntax::Branch(op)] = kids(line)[..] else { return None };
    match kids(op)[..] {
        [name, Syntax::Branch(annot)] if annot.kind == Kind::Annot => Some(text(name, src)),
        _ => None,
    }
}

/// Every name a signature in the file gives a type.
fn signed(src: &str, s: &Syntax, out: &mut HashSet<String>) {
    let Syntax::Branch(b) = s else { return };
    if b.kind == Kind::Line {
        if let Some(name) = signature_name(src, b) {
            out.insert(name.to_string());
        }
    }
    b.kids.iter().for_each(|k| signed(src, k, out));
}

/// One call of a chain: its function and what it is given before the
/// value.
struct Step<'t> {
    head: &'t Syntax,
    args: Vec<&'t Syntax>,
    /// every argument before the value is a value
    values: bool,
}

/// A chain, outermost call first, and the value the innermost is given.
struct Chain<'t> {
    steps: Vec<Step<'t>>,
    value: &'t Syntax,
}

/// The chain `app` starts, if it is one of [`LEAST`] calls or more: as far
/// as its calls are steps by how they are written, and then as far as the
/// checker's types make them steps. `defs` are the definitions it is in:
/// a call of one of them is no step (see [`recursive`]).
fn chain<'t>(cx: &Rule<'_>, app: &'t Branch, defs: &[&str]) -> Option<Chain<'t>> {
    let src = cx.cx.text;
    let recursive = |a: &Branch| kids(a).first().is_some_and(|h| defs.contains(&text(h, src)));
    if recursive(app) {
        return None;
    }
    let mut written = Vec::new();
    let mut at = app;
    loop {
        let (step, last) = step(src, at)?;
        written.push((step, last));
        match inner_app(src, last).filter(|next| self::step(src, next).is_some() && !recursive(next)) {
            Some(next) => at = next,
            None => break,
        }
    }
    if written.len() < LEAST {
        return None;
    }
    let typed = written.iter().take_while(|(s, _)| takes_plainly(cx.cx.facts, cx.big, s.head, s.args.len())).count();
    if typed < LEAST {
        return None;
    }
    written.truncate(typed);
    // (what a call is given is no data the calls work on: the chain on the
    // data stops at that call, which is the value, `S.take n i |> S.toInt
    // |> ..`; what is inside it may be a chain of its own)
    let whole = Syntax::Branch(app.clone());
    while let Some(k) = (0..written.len()).find(|&k| {
        let at = if k == 0 { &whole } else { written[k - 1].1 };
        !takes_data(cx, at, &written[k].0, written[k].1, k + 1 == written.len())
    }) {
        written.truncate(k);
        if written.len() < LEAST {
            return None;
        }
    }
    if written.len() < LEAST {
        return None;
    }
    let value = written.last()?.1;
    // (the value is piped once: a chain that gives it to a step again, as
    // `stringSlice s i (stringByteLength s)` does, is no chain on it)
    if let Some(name) = name_of(src, value) {
        if written.iter().any(|(s, _)| s.args.iter().any(|a| writes(src, a, name))) {
            return None;
        }
    }
    // (and the value has to be one whose type is worked out from it alone:
    // `f x` checks `x` against what `f` takes, where `x |> f` works out
    // `x`'s type first, which a lambda, a sequence, an operator such as
    // `::` or a literal can't be without it)
    let bare = unwrap(syntax::unparen(value, src));
    let named_call = || syntax::branch(bare).and_then(|b| kids(b).first().copied()).is_some_and(|h| matches!(h.kind(), Kind::Name | Kind::DotA));
    if !(matches!(bare.kind(), Kind::Name | Kind::DotA) || bare.kind() == Kind::App && named_call()) {
        return None;
    }
    let mut steps: Vec<Step<'t>> = written.into_iter().map(|(s, _)| s).collect();
    for s in &mut steps {
        s.values = s.args.iter().all(|a| is_value(cx, a)) && !given_instances(cx, s.head);
    }
    Some(Chain { steps, value })
}

/// Whether `value`, which the innermost call `first` is given, is data the
/// calls work on, as an object language's `.` chain starts from one
/// (Chris, 2026-12-24: chains that pipe an index or a literal key are
/// skipped). Not data: a literal of any kind (`"Connection"`, `3`, `'c'`,
/// `#[..]`, `()`), an empty start (`V.empty`, `Nil`, a constructor given
/// nothing), a flag (a `Bool`), and an `Int` or `Nat` that `first` is
/// given beside other arguments: an index, a count or an offset into
/// them, `S.take n i`. An `Int` that is the data, `abs n`, is data.
fn is_data(cx: &Rule<'_>, value: &Syntax, first: &Step<'_>) -> bool {
    let src = cx.cx.text;
    let bare = unwrap(syntax::unparen(value, src));
    if matches!(bare.kind(), Kind::Number | Kind::CharLit | Kind::StrLit | Kind::SeqA) || matches!(text(bare, src), "()" | "[]") {
        return false;
    }
    if bare.kind() == Kind::Name {
        let name = text(bare, src);
        let last = name.rsplit('.').next().unwrap_or(name);
        if last.starts_with(char::is_uppercase) || matches!(last, "empty" | "mempty" | "none" | "nil") {
            return false;
        }
    }
    let ty = cx.cx.facts.type_at(Span::new(syntax::start(bare), syntax::end(bare)));
    let ty = ty.as_deref().map(|t| t.rsplit('.').next().unwrap_or(t));
    match ty {
        Some("Bool") => false,
        Some("Int" | "Nat") => first.args.is_empty(),
        _ => true,
    }
}

/// Whether the call `at`, the step `step` given `input`, takes the data
/// the calls work on as `input`, as an object language's method is called
/// on the object (Chris, 2026-12-24, and the chains he kept nested when the
/// sweep made them: docs/LINT.md). Not where `input` is:
///
/// - for the innermost call, no data ([`is_data`]), or given beside a value
///   of a type of its own that is not a function's: `preCompare v c`'s `v`;
/// - a function, a predicate or a handler: `comma (runUntil isComma)`;
/// - an `Int` or a `Nat` given beside other arguments, a bound or an index:
///   `V.range 0 (V.len xs)`, `V.getOr d kids (fst r)`;
/// - given beside another value of its type: `combine a b`, `alt p q`;
/// - given beside a value of the type the call gives, which it adds to:
///   `V.pushBack acc x`, `Array.replace xs i v`.
///
/// A literal, a constructor and a function given beside it are none of
/// these: `S.join "" xs`, `M.insert k v m` with a `String` key, `V.map f xs`.
fn takes_data(cx: &Rule<'_>, at: &Syntax, step: &Step<'_>, input: &Syntax, innermost: bool) -> bool {
    let src = cx.cx.text;
    if innermost && !is_data(cx, input, step) {
        return false;
    }
    let Some(given) = type_of(cx, input) else { return true };
    if is_function(&given) {
        return false;
    }
    if matches!(short(&given), "Int" | "Nat") && !step.args.is_empty() {
        return false;
    }
    let gives = type_of(cx, at);
    for a in &step.args {
        if literalish(src, a) {
            continue;
        }
        let Some(t) = type_of(cx, a) else { continue };
        if is_function(&t) {
            continue;
        }
        if t == given {
            return false;
        }
        if gives.as_deref() == Some(t.as_str()) && t != given {
            return false;
        }
        let bare = unwrap(syntax::unparen(a, src));
        if innermost && bare.kind() == Kind::Name && !primitive(&t) {
            return false;
        }
    }
    true
}

/// The checker's type of `s`, if it has one.
fn type_of(cx: &Rule<'_>, s: &Syntax) -> Option<String> {
    let bare = unwrap(syntax::unparen(s, cx.cx.text));
    cx.cx.facts.type_at(Span::new(syntax::start(bare), syntax::end(bare))).map(|t| t.trim().to_string())
}

/// Whether a printed type is a function's: an arrow at its top.
fn is_function(ty: &str) -> bool {
    binders(ty).len() > 1
}

/// A printed type's name without its module's path.
fn short(ty: &str) -> &str {
    ty.rsplit('.').next().unwrap_or(ty)
}

/// Whether a printed type is one of the builtin types of plain values.
fn primitive(ty: &str) -> bool {
    matches!(short(ty), "Int" | "Nat" | "Bool" | "Char" | "Float" | "String" | "Byte" | "Unit" | "()")
}

/// Whether `s` is written as a constant: a literal, or a constructor alone
/// or given arguments.
fn literalish(src: &str, s: &Syntax) -> bool {
    let bare = unwrap(syntax::unparen(s, src));
    if matches!(bare.kind(), Kind::Number | Kind::CharLit | Kind::StrLit | Kind::SeqA) || matches!(text(bare, src), "()" | "[]") {
        return true;
    }
    let head = match syntax::branch(bare) {
        Some(b) if b.kind == Kind::App => kids(b).first().copied(),
        _ => Some(bare),
    };
    head.is_some_and(|h| is_constructor(src, h))
}

/// What a parenthesised argument holds, if it is nothing but an
/// application of something to arguments.
fn inner_app<'t>(src: &str, arg: &'t Syntax) -> Option<&'t Branch> {
    let held = syntax::unparen(arg, src);
    if std::ptr::eq(held, arg) {
        return None;
    }
    let app = syntax::branch(unwrap(held)).filter(|a| a.kind == Kind::App)?;
    (kids(app).len() >= 2).then_some(app)
}

/// `app` as a step by how it is written, and its last argument, if it is
/// one.
fn step<'t>(src: &str, app: &'t Branch) -> Option<(Step<'t>, &'t Syntax)> {
    let ks = kids(app);
    let (head, rest) = ks.split_first()?;
    let (last, args) = rest.split_last()?;
    if !is_function_name(src, head) || args.iter().chain([last]).any(|a| !plain_arg(a)) {
        return None;
    }
    Some((Step { head, args: args.to_vec(), values: false }, last))
}

/// Whether `s` is a function's name: a lower-case name, a path in front of
/// it or not.
fn is_function_name(src: &str, s: &Syntax) -> bool {
    let Some(b) = syntax::branch(s).filter(|b| b.kind == Kind::Name) else { return false };
    let [Syntax::Leaf(l)] = kids(b)[..] else { return false };
    let name = &src[l.from..l.to];
    let (path, last) = name.rsplit_once('.').unwrap_or(("", name));
    // (a path is modules', upper case: `r.f` is a field of `r`)
    let modules = path.is_empty() || path.split('.').all(|m| m.starts_with(char::is_uppercase));
    matches!(l.kind, Kind::Lower | Kind::Other)
        && modules
        && last.starts_with(|c: char| c.is_lowercase() || c == '_')
        && last.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '\'')
}

/// Whether an argument is an ordinary explicit one: not a type, an implicit
/// or an `auto` argument.
fn plain_arg(s: &Syntax) -> bool {
    !matches!(s.kind(), Kind::TypeA | Kind::InfA | Kind::AutoA | Kind::Braced | Kind::GoalA | Kind::Hole)
}

/// The name `s` is, if it is one, parentheses around it or not.
fn name_of<'s>(src: &'s str, s: &Syntax) -> Option<&'s str> {
    let s = unwrap(syntax::unparen(s, src));
    syntax::branch(s).filter(|b| b.kind == Kind::Name).map(|_| text(s, src))
}

/// Whether `s` writes the name `name` anywhere in it.
fn writes(src: &str, s: &Syntax, name: &str) -> bool {
    let mut toks = Vec::new();
    syntax::tokens(s, &mut toks);
    toks.iter().any(|t| &src[t.1..t.2] == name)
}

/// Whether computing `s` only makes a value: a name, a literal of a
/// builtin type (one of another type is `fromInt` called), a lambda, a
/// section, a constructor given values, parentheses around one.
fn is_value(cx: &Rule<'_>, s: &Syntax) -> bool {
    let src = cx.cx.text;
    let s = unwrap(syntax::unparen(s, src));
    let Syntax::Branch(b) = s else { return false };
    let typed = |want: &[&str]| cx.cx.facts.type_at(Span::new(syntax::start(s), syntax::end(s))).is_some_and(|t| want.contains(&t.as_str()));
    match b.kind {
        Kind::Lam => true,
        // (a name given implicit arguments, a polymorphic one or a
        // method, `V.empty` or `show`, is the call of it on them)
        Kind::Name => {
            let known = cx.cx.facts.type_at(Span::new(syntax::start(s), syntax::end(s))).is_some();
            let name = text(s, src);
            let at = syntax::end(s) - name.rsplit('.').next().unwrap_or(name).len();
            known && cx.cx.facts.declared_type(Span::new(at, syntax::end(s))).is_none_or(|t| !given_implicitly(&t))
        }
        Kind::Number => typed(&["Int", "Float"]),
        Kind::CharLit => typed(&["Char"]),
        Kind::StrLit => !has_hole(b) && typed(&["String"]),
        Kind::Paren => {
            // `()`, `(+)`, a section `(+ 1)` or `(1 +)`, a tuple of values
            let inner: Vec<&Syntax> = kids(b);
            match inner.as_slice() {
                [o, c] if is_token(o, src, "(") && is_token(c, src, ")") => true,
                [_, held, _] => match held.kind() {
                    Kind::OpName | Kind::BareOp | Kind::ParenOp => {
                        let at = Span::new(syntax::start(held), syntax::end(held));
                        cx.cx.facts.type_at(at).is_some() && cx.cx.facts.declared_type(at).is_none_or(|t| !given_implicitly(&t))
                    }
                    _ => section_of_value(cx, held),
                },
                _ => {
                    // a tuple: `(` value `,` value ... `)`
                    inner.len() > 3
                        && inner[1..inner.len() - 1].iter().all(|k| matches!(k, Syntax::Leaf(l) if l.kind == Kind::Comma) || is_value(cx, k))
                }
            }
        }
        Kind::App => {
            let ks = kids(b);
            let Some((head, args)) = ks.split_first() else { return false };
            is_constructor(src, head) && args.iter().all(|a| is_value(cx, a))
        }
        _ => false,
    }
}

/// Whether a name of type `ty`, as the checker gives it where it is
/// written, is given implicit or `auto` arguments there: its type begins
/// with an implicit binder or a constraint.
fn given_implicitly(ty: &str) -> bool {
    let parts = binders(ty);
    parts.first().is_some_and(|p| p.sep.is_some() && (p.text.starts_with('{') || p.sep == Some("=>")))
}

/// Whether the function `head` names is given an instance where it is
/// written (a method, `debug`, or a function with a constraint): that is a
/// call, which `|>` would make after the value rather than before it.
fn given_instances(cx: &Rule<'_>, head: &Syntax) -> bool {
    let src = cx.cx.text;
    let name = text(head, src);
    let end = syntax::end(head);
    let at = Span::new(end - name.rsplit('.').next().unwrap_or(name).len(), end);
    let Some(ty) = cx.cx.facts.declared_type(at) else { return false };
    binders(&ty).iter().any(|p| p.sep == Some("=>") || p.text.starts_with("{auto "))
}

/// Whether a string literal has a hole, `"{x}"`.
fn has_hole(b: &Branch) -> bool {
    b.kids.iter().any(|k| matches!(k, Syntax::Branch(h) if matches!(h.kind, Kind::InterpA | Kind::InterpHole | Kind::InterpRest)))
}

/// Whether `s`, inside parentheses, is a section of a value: `+ 1`, `1 +`.
fn section_of_value(cx: &Rule<'_>, s: &Syntax) -> bool {
    let src = cx.cx.text;
    let Some(op) = syntax::branch(s).filter(|b| b.kind == Kind::Op) else { return false };
    let [Syntax::Branch(chain)] = kids(op)[..] else { return false };
    if chain.kind != Kind::Chain {
        return false;
    }
    let parts = kids(chain);
    let operand = |p: &Syntax| -> bool {
        match syntax::branch(p).filter(|b| b.kind == Kind::Link) {
            Some(l) => kids(l).get(1).is_none_or(|o| is_value(cx, o)),
            None => is_value(cx, p),
        }
    };
    // `+ 1` reads as a link alone; `1 +` as an operand and an operator
    parts.len() == 1 && parts.iter().all(|p| operand(p)) && parts.iter().any(|p| p.kind() == Kind::Link || kids_end_in_op(src, p))
}

fn kids_end_in_op(src: &str, p: &Syntax) -> bool {
    let mut toks = Vec::new();
    syntax::tokens(p, &mut toks);
    toks.last().is_some_and(|t| t.0 == Kind::Other && src[t.1..t.2].chars().all(|c| "+-*/%<>=!&|^:.~$#@?".contains(c)))
}

/// Whether `s` names a constructor: an upper-case name, a path in front of
/// it or not.
fn is_constructor(src: &str, s: &Syntax) -> bool {
    let s = unwrap(s);
    if syntax::branch(s).is_none_or(|b| b.kind != Kind::Name) {
        return false;
    }
    let t = text(s, src);
    t.rsplit('.').next().is_some_and(|l| l.starts_with(char::is_uppercase))
}

/// Whether the checker's type of the function `head` takes `given`
/// explicit arguments and then the value by an explicit binder, which
/// nothing after it names, with no implicit or `auto` binder next.
fn takes_plainly(facts: &dyn Facts, big: &HashSet<String>, head: &Syntax, given: usize) -> bool {
    let span = Span::new(syntax::start(head), syntax::end(head));
    let Some(ty) = facts.type_at(span) else { return false };
    // (a step that takes a type, or a value of a type above `Type` or of a
    // linear one)
    if big.iter().any(|b| mentions(&ty, b)) {
        return false;
    }
    let parts = binders(&ty);
    let mut i = 0;
    let explicit = |i: &mut usize| -> Option<usize> {
        // past implicit and `auto` binders and constraints, to an explicit one
        while let Some(p) = parts.get(*i) {
            if p.sep.is_none() {
                return None;
            }
            if p.text.starts_with('{') || p.sep == Some("=>") {
                *i += 1;
                continue;
            }
            let at = *i;
            *i += 1;
            return Some(at);
        }
        None
    };
    for _ in 0..given {
        if explicit(&mut i).is_none() {
            return false;
        }
    }
    // the value's binder: explicit, with no implicit one between the
    // arguments and it (those before the first argument are the
    // function's, filled where its name is written)
    if given == 0 {
        while parts.get(i).is_some_and(|p| p.sep.is_some() && (p.text.starts_with('{') || p.sep == Some("=>"))) {
            i += 1;
        }
    }
    let Some(p) = parts.get(i) else { return false };
    if p.sep != Some("->") || p.text.starts_with('{') {
        return false;
    }
    let rest = &parts[i + 1..];
    if mentions(p.text, "Type") || rest.first().is_some_and(|r| mentions(r.text, "Type")) {
        return false;
    }
    if let Some(name) = named(&p.text) {
        if rest.iter().any(|r| mentions(&r.text, name)) {
            return false;
        }
    }
    match rest.first() {
        Some(next) => !(next.text.starts_with('{') || next.sep == Some("=>")),
        None => false,
    }
}

/// A part of a printed function type: a binder, or what it gives.
struct Part<'a> {
    text: &'a str,
    /// `->` or `=>` after it; `None` for what the function gives
    sep: Option<&'static str>,
}

/// A printed type split at its outermost arrows: `{a : Type} -> (x : a) ->
/// List a ! e` is `{a : Type}`, `(x : a)`, `List a ! e`.
fn binders(ty: &str) -> Vec<Part<'_>> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut from = 0;
    let bytes = ty.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b' ' if depth == 0 && (ty[i..].starts_with(" -> ") || ty[i..].starts_with(" => ")) => {
                let sep = if ty[i..].starts_with(" -> ") { "->" } else { "=>" };
                parts.push(Part { text: ty[from..i].trim(), sep: Some(sep) });
                i += 4;
                from = i;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    parts.push(Part { text: ty[from..].trim(), sep: None });
    parts
}

/// The name an explicit binder `(x : a)` binds, if it is written with one.
fn named(binder: &str) -> Option<&str> {
    let inner = binder.strip_prefix('(')?.strip_suffix(')')?;
    let (name, _) = inner.split_once(" : ")?;
    (!name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '\'') && name != "_").then_some(name)
}

/// Whether `text` writes the name `name`, as a word of its own.
fn mentions(text: &str, name: &str) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '\'';
    text.match_indices(name).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + name.len()..].chars().next();
        !before.is_some_and(word) && !after.is_some_and(word)
    })
}

/// The value as it is written first in the chain, its parentheses taken
/// off: it is a name, a call, a field or a string, which bind tighter than
/// `|>`.
fn value_text<'s>(src: &'s str, value: &Syntax) -> &'s str {
    text(syntax::unparen(value, src), src)
}

/// Whether the rewritten chain needs parentheses where `app` is: anywhere
/// but alone in its expression, first before nothing but `|>`, or last
/// after nothing but `<|`.
fn needs_parens(src: &str, app: &Branch, parent: Option<&Branch>) -> bool {
    let Some(parent) = parent else { return true };
    let me = |k: &Syntax| matches!(k, Syntax::Branch(b) if std::ptr::eq(b, app));
    let (chain, at) = match parent.kind {
        Kind::Chain => {
            let ks = kids(parent);
            let Some(at) = ks.iter().position(|k| me(k)) else { return true };
            (ks, at)
        }
        // an operand after an operator: the chain is the link's parent,
        // which `walk` does not pass, so be careful
        Kind::Link => return true,
        Kind::App => return true,
        _ => return false,
    };
    let op = |k: &Syntax| syntax::branch(k).filter(|l| l.kind == Kind::Link).and_then(|l| kids(l).first().map(|o| text(o, src).to_string()));
    if chain.len() == 1 {
        return false;
    }
    if at == 0 {
        return !chain[1..].iter().all(|k| op(k).as_deref() == Some("|>"));
    }
    true
}

fn report(cx: &Rule<'_>, app: &Branch, parent: Option<&Branch>, chain: &Chain<'_>, scope: &Scope<'_>, out: &mut Vec<Diagnostic>) {
    let src = cx.cx.text;
    let whole = Syntax::Branch(app.clone());
    let (from, to) = (app.from, syntax::end(&whole));
    let parens = needs_parens(src, app, parent);
    // (a chain inside parentheses, an argument, an operand or a field that
    // would not fit on its line: `idyll fmt` would break it before each
    // `|>` inside them, which reads worse than the calls)
    if (scope.nested || parens) && !fits(src, app, chain, parens) {
        return;
    }
    let names: Vec<&str> = chain.steps.iter().map(|s| text(s.head, src)).collect();
    let mut d = Diagnostic::warning(format!("{} calls, one inside the next, on one value: pipe it through them", chain.steps.len()))
        .label(Span::new(from, to), format!("this is `{}`", piped_names(src, chain, &names)));
    let commented = !syntax::comments(app, src).is_empty();
    if commented {
        d = d.help("a comment sits inside the chain: move it, and the fix can be made");
        d.severity = Severity::Hint;
        out.push(d);
        return;
    }
    if scope.inferred {
        d = d.help("it is in a function with no signature, whose effects `|>` would leave unknown: give it one, and the fix can be made");
        d.severity = Severity::Hint;
        out.push(d);
        return;
    }
    let Some(new) = piped(src, app, chain, parens) else {
        d.severity = Severity::Hint;
        out.push(d);
        return;
    };
    let new = if parens { format!("({new})") } else { new };
    let safe = chain.steps.iter().all(|s| s.values);
    if !safe {
        d = d.help("unsafe: a step is given a call, which would be made after the value rather than before it");
        d.severity = Severity::Hint;
    }
    d = d.fix(Fix {
        title: "Pipe the value through the calls".into(),
        applicability: if safe { Applicability::Safe } else { Applicability::Unsafe },
        edits: vec![Edit { span: Span::new(from, to), text: new }],
    });
    out.push(d);
}

/// Whether the chain, piped, fits on its line: one line wide no more than
/// `idyll fmt`'s.
fn fits(src: &str, app: &Branch, chain: &Chain<'_>, parens: bool) -> bool {
    let flat = flat(src, chain);
    let whole = Syntax::Branch(app.clone());
    let to = syntax::end(&whole);
    let after = src[to..].split('\n').next().unwrap_or("").chars().count();
    !flat.contains('\n') && column(src, app.from) + flat.chars().count() + after + if parens { 2 } else { 0 } <= WIDTH
}

/// The chain piped on one line, `x |> h |> g b |> f`.
fn flat(src: &str, chain: &Chain<'_>) -> String {
    let mut out = value_text(src, chain.value).to_string();
    for s in chain.steps.iter().rev() {
        out.push_str(" |> ");
        out.push_str(step_text(src, s));
    }
    out
}

/// A step as it is written: its function and what it is given before the
/// value.
fn step_text<'s>(src: &'s str, s: &Step<'_>) -> &'s str {
    let from = syntax::start(s.head);
    let to = s.args.last().map_or_else(|| syntax::end(s.head), |a| syntax::end(a));
    &src[from..to]
}

/// `x |> h |> g |> f`, by the steps' names alone, for the label.
fn piped_names(src: &str, chain: &Chain<'_>, names: &[&str]) -> String {
    let value = value_text(src, chain.value);
    let value = if value.contains('\n') || value.len() > 20 { "..." } else { value };
    let mut out = value.to_string();
    for (step, name) in chain.steps.iter().zip(names).rev() {
        out.push_str(&format!(" |> {name}{}", if step.args.is_empty() { "" } else { " .." }));
    }
    out
}

/// The chain written with `|>`: on one line if it was written on one and
/// still fits in `idyll fmt`'s width there, and otherwise the value on the
/// first and a step a line, a level in, as `idyll fmt` sets out a long
/// chain (docs/STYLE.md, "Pipe chains").
fn piped(src: &str, app: &Branch, chain: &Chain<'_>, parens: bool) -> Option<String> {
    let whole = Syntax::Branch(app.clone());
    let (from, to) = (app.from, syntax::end(&whole));
    let value = value_text(src, chain.value);
    let flat = flat(src, chain);
    let before = column(src, from);
    let after = src[to..].split('\n').next().unwrap_or("").chars().count();
    let wide = before + flat.chars().count() + after + if parens { 2 } else { 0 };
    // (set out a step a line only where the chain ends its line and is no
    // operand: within a line, it is left to `idyll fmt`)
    let alone = !parens && src[to..].split('\n').next().is_some_and(|rest| rest.trim().is_empty());
    if !flat.contains('\n') && (wide <= WIDTH || !alone) {
        return Some(flat);
    }
    let line_start = src[..app.from].rfind('\n').map_or(0, |i| i + 1);
    let indent = src[line_start..].len() - src[line_start..].trim_start_matches(' ').len();
    let ind = indent + 2;
    let value_at = syntax::start(syntax::unparen(chain.value, src));
    let mut out = reindent(value, column(src, value_at), column(src, app.from))?;
    for s in chain.steps.iter().rev() {
        let t = reindent(step_text(src, s), column(src, syntax::start(s.head)), ind + 3)?;
        out.push_str(&format!("\n{}|> {t}", " ".repeat(ind)));
    }
    Some(out)
}
