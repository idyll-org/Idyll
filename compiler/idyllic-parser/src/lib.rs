//! Surface parser, via [chumsky].
//!
//! The grammar, loosest to tightest:
//!
//! ```text
//! program ::= item (';' item)*             -- an expression may only come last
//! item    ::= data | effect | decl | term
//! effect  ::= 'effect' upperIdent tparam* 'where' '{' opSig (';' opSig)* '}'
//!           | 'effect' upperIdent tparam* '=' row     -- a name for a row
//! opSig   ::= lowerIdent ':' term
//! data    ::= seqAttr? 'data' upperIdent tparam* (':' term)?
//!             ('=' ctor ('|' ctor)* | 'where' '{' ctorSig (';' ctorSig)* '}')?
//! seqAttr ::= '@' 'seq' '(' 'nil' '=' ctorName ',' 'cons' '=' ctorName ')' ';'?
//! tparam  ::= lowerIdent | '(' lowerIdent ':' term ')'
//! ctor    ::= ctorAttr* (upperIdent | '(' conOp ')') field*   -- a field is an atom
//! ctorSig ::= ctorAttr* (upperIdent | '(' conOp ')') ':' term
//! ctorAttr ::= (cfgAttr | otherAttr) ';'?              -- in any order
//! otherAttr ::= '@' lowerIdent ('(' literal (',' literal)* ')')?   -- not `cfg`; for a derive
//! item    ::= attr* (data | effect | use | decl | term)
//! attr    ::= seqAttr | '@' 'pub' ('(' ('pkg' | 'super') ')')? | '@' 'native'
//!           | cfgAttr                                -- see [`cfg`]
//!           | otherAttr                              -- tried last
//! decl    ::= name ':' comp                            -- signature (native, with @native)
//!           | name param* (':' comp)? rhs              -- equation
//!           | operand op operand rhs                   -- operator equation
//!           | name param* 'impossible'                 -- nothing can match
//! name    ::= lowerIdent | '(' op ')'
//! rhs     ::= '=' term | ('|' term '=' term)+          -- guards
//!
//! term    ::= lambda | letBox | let | case | if | handle | piOrArrow
//! handle  ::= 'handle' term 'with' '{' clause (';' clause)* '}'
//! clause  ::= lowerIdent cparam* '->' term        -- `return x`, or `op x k`
//! cparam  ::= lowerIdent | '_' | '(' (lowerIdent | '_')+ ':' grades? term ')'
//! lambda  ::= '\' (binder | bpat)+ '->' term      -- a pattern: a `case` on it
//! letBox  ::= 'let' '[' lowerIdent ']' '=' term 'in' term
//! let     ::= 'let' line (';' line)* 'in' term
//! line    ::= bpat (':' term)? '=' term | decl     -- a pattern: a `case` on it
//! bpat    ::= '(' pat (',' pat)* ')' | upperIdent '{' .. '}'   -- a tuple's, a record's
//! case    ::= 'case' term 'of' alt (';' alt)*
//! alt     ::= pat ('->' term | ('|' term '->' term)+ | 'impossible')
//! if      ::= 'if' term 'then' term 'else' term    -- a case on a Bool
//! piOrArrow
//!         ::= domain+ '->' comp            -- dependent: {a : Type} (x : a) -> c
//!           | annExpr ('->' comp)?         -- non-dependent arrow, right assoc
//! comp    ::= term ('!' row)?              -- a result and its effects
//! row     ::= '{' '}' | '{' term (',' term)* ('|' term)? '}' | appExpr
//! annExpr ::= range (':' term)?
//! range   ::= cmpExpr ('..' cmpExpr)?      -- a grade interval, 0..1
//! cmpExpr ::= consExpr (('<' | '==') consExpr)?    -- does not chain
//! consExpr ::= addExpr ('::' consExpr)?    -- right assoc
//! addExpr ::= mulExpr (('+' | '-') mulExpr)*       -- left assoc
//! mulExpr ::= appExpr (('*' | '/' | '%') appExpr)*   -- left assoc
//! appExpr ::= atom atom*                   -- application, left assoc
//! atom    ::= 'Type' | '_' | '∞' | literal | ident | '(' op ')' | '(' term ')'
//!           | '[' term ']' | '[' ']' | '#[' (term (',' term)*)? ']'
//!           | '#[' term (';' term)* ';'? ']' | '#[' ';' ']'          -- an array
//! domain  ::= '(' lowerIdent+ ':' grades? term ')'    -- explicit
//!           | '{' lowerIdent+ ':' grades? term '}'    -- implicit, erased by default
//! binder  ::= lowerIdent | '_' | '[' lowerIdent ']'
//!           | '(' lowerIdent+ (':' grades? term)? ')'
//! param   ::= '(' lowerIdent+ ':' grades? term ')' | apat
//! pat     ::= operand ('::' pat)?                    -- `::` to the right
//! operand ::= upperIdent apat+ | apat
//! apat    ::= lowerIdent | lowerIdent '@' apat | '_' | literal | upperIdent
//!           | '.' (ident | '(' term ')') | '[' lowerIdent ']' | '(' pat ')'
//!           | '#[' (pat (',' pat)*)? ']'
//! grades  ::= '[' term ']' | '(' term ',' term ')'
//! ```
//!
//! The graded syntax is Granule's.  `a [r]` is the graded modality, written
//! postfix; `[e]` promotes; `[x]` as a pattern unboxes; `a []` abbreviates
//! `a [0..∞]`.  Granule has no dependent functions (its `forall` binds type
//! variables only), so binders follow the dependently typed family instead.
//! An implicit argument is a binder in braces, as in Agda: `{a : Type} -> t`.
//! The grades of a binder are Gerty's: `(x : (s, r) a) -> b` uses `x` `s`
//! times and mentions it `r` times in `b`, and `(x : [s] a) -> b` gives just
//! the first.  A braced binder is erased (`s` is `0`) unless it says otherwise.
//!
//! There is no separate grammar for grades or for types: both are terms.  So
//! `a [r]` is parsed as the application of `a` to the bracketed `r`, and it is
//! the type checker that reads it as a modality once it sees `a : Type`.
//!
//! Binders (lambda parameters, Pi domains, definitions) are lower-case,
//! Haskell-style; an upper-case name is only a reference (`atom`).
//!
//! The parser runs over the *post-layout* token stream (see
//! `idyllic_layout`); the virtual braces and semicolons it inserted are what
//! delimit declarations and `let` blocks here. A `-` right before a number,
//! and not right after an operand, is first made part of the number (see
//! [`negative_literals`]).

use idyllic_ast::*;
use idyllic_diagnostics::Diagnostic;
use idyllic_span::{Span, Spanned};
use idyllic_lexer::keyword::Soft;
use idyllic_lexer::token::Token;
use chumsky::input::ValueInput;
use chumsky::prelude::*;
use num_bigint::BigInt;

type Extra<'t> = extra::Err<Rich<'t, Token, SimpleSpan>>;

pub mod fixity;
pub use fixity::{Assoc, Fixities, Fixity};
pub mod cfg;
pub use cfg::Cfg;
pub mod depth;

/// chumsky's span as ours.
fn span_of(s: SimpleSpan) -> Span {
    Span::new(s.start, s.end)
}

enum Item {
    Data(LData),
    /// a record, and its fields' projections
    Record(LData, Vec<LDecl>),
    Effect(LEffect),
    Decl(LDecl),
    Use(Spanned<Use>),
    Expr(LTerm),
    /// `module M where ..`, and what is in it
    Module(Ident, Vec<Attributed>),
    /// `instance ..`: its definition, its name, and whether that was given
    /// (a named instance is not a hint)
    Instance(Vec<LDecl>, Ident, bool),
    /// a data type or a record with `@derive(..)` on it, and the instances
    /// it derives (each an `Instance`), after a record's fields' projections
    /// (each a `Decl`)
    Derived(LData, Vec<Item>),
    /// `infixl 6 <+>`: read off the tokens before the file is parsed (see
    /// [`fixity::declared`]), and so nothing to the program
    Fixity,
}

/// What can be written in front of a top-level item, each on a line of its
/// own or before the item on its line.
#[derive(Clone)]
enum Attribute {
    /// `@seq(nil = .., cons = ..)`, on a data type
    Seq(SeqCtors),
    /// `@pub`, `@pub(pkg)`, `@pub(super)`
    Vis(Visibility),
    /// `@native`, on a signature
    Native,
    /// `@terminating`, on a signature or an instance: the definition ends,
    /// whatever the termination checker can see
    Terminating,
    /// `@test`, on a signature: the definition is a test, `() -> ()`, which
    /// `idyll test` runs
    Test,
    /// `@export`, `@export(c_name)`, on a signature: the function is one C
    /// may call, by its own name or the one given, and a program of them is
    /// built as a library
    Export(Option<String>),
    /// `@extract`, `@extract(c_name)`, on a signature: the function is in
    /// `Std.Low`'s fragment, and `idyllic --extract` makes C of it, called
    /// by its own name or the one given (docs/LOW.md)
    Extract(Option<String>),
    /// `@linear`, at the top of a module: its unannotated binders are linear
    Linear,
    /// `@hint`, on a signature: the definition is offered to the search for
    /// an auto argument
    Hint,
    /// `@match_pattern`, on a signature: a pattern may name the definition,
    /// and matching unfolds it (docs/VIEWS.md)
    MatchPattern,
    /// `@derive(Display, PartialEq)`, on a data type: the traits whose
    /// instances are written for it, and the derives (functions, run by the
    /// pipeline) that write the rest
    Derive(Vec<Ident>),
    /// `@derive_macro(Lexer)`, on a signature: the function is what
    /// `@derive(Lexer)` runs, a derive others import by that name
    DeriveMacro(Ident),
    /// `@cfg(condition)`, on anything but an expression or a fixity: it is
    /// compiled only where the condition holds (see [`cfg`])
    Cfg(cfg::CfgAttr),
    /// any other, `@skip("--")`: on a data type that has a derive, for the
    /// derive to read (docs/ELAB.md)
    Other(LAttr),
}

/// The traits `@derive` writes instances of itself; any other name in it is
/// a derive function's (docs/ELAB.md).
pub const BUILTIN_DERIVES: &[&str] = &["Display", "Debug", "PartialEq", "PartialOrd"];

/// The item with its attributes, or what is wrong with them.
/// An item, how visible it is, whether `@terminating` is on it, whether
/// `@linear` came before it (which is the module's, not the item's),
/// whether `@hint` is on it, whether `@test` is, whether `@match_pattern`
/// is, the derive it is if `@derive_macro` is, and the name C calls it
/// by if `@export` is (or, with `true`, the name its C has if `@extract` is),
/// and the `@cfg`s on it, which must all hold for it to be compiled.
type Attributed = (Item, Option<Visibility>, bool, bool, bool, bool, bool, Option<Ident>, Option<(Option<String>, bool)>, Vec<cfg::CfgAttr>);

fn attributed(attrs: Vec<(Attribute, Span)>, item: Item) -> Result<Attributed, (Span, String)> {
    let mut seq = None;
    let mut vis = None;
    let mut native = None;
    let mut terminating = None;
    let mut test = None;
    let mut hint = None;
    let mut match_pattern = None;
    let mut derive_macro = None;
    let mut linear = false;
    let mut derive = None;
    let mut export = None;
    let mut others: Vec<LAttr> = Vec::new();
    let mut cfgs = Vec::new();
    for (attr, at) in attrs {
        match attr {
            Attribute::Cfg(c) => cfgs.push(c),
            // `@allow("guards")` is `idyll lint`'s, which reads it off the
            // source: the compiler has nothing to do with it (docs/LINT.md)
            Attribute::Other(a) if a.node.name.node == "allow" => {
                if a.node.args.is_empty() || a.node.args.iter().any(|l| !matches!(l, Lit::Str(_))) {
                    return Err((a.span, "@allow takes the names of lints, each a string: @allow(\"guards\")".into()));
                }
            }
            Attribute::Other(a) => others.push(a),
            Attribute::Derive(ts) if derive.is_none() => derive = Some((ts, at)),
            Attribute::Seq(s) if seq.is_none() => seq = Some(s),
            Attribute::Vis(v) if vis.is_none() => vis = Some(v),
            Attribute::Native if native.is_none() => native = Some(at),
            Attribute::Terminating if terminating.is_none() => terminating = Some(at),
            Attribute::Test if test.is_none() => test = Some(at),
            Attribute::Hint if hint.is_none() => hint = Some(at),
            Attribute::MatchPattern if match_pattern.is_none() => match_pattern = Some(at),
            Attribute::DeriveMacro(name) if derive_macro.is_none() => derive_macro = Some((name, at)),
            Attribute::Export(name) if export.is_none() => export = Some(((name, false), at)),
            Attribute::Extract(name) if export.is_none() => export = Some(((name, true), at)),
            Attribute::Linear => linear = true,
            _ => return Err((at, "this attribute is given twice".into())),
        }
    }
    // `@native f : a` is a signature with nothing to define it, on purpose
    let item = match (native, item) {
        // an upper-case signature, which reads as an annotated expression
        // (see `signature_of`), with an attribute on it
        (None, Item::Expr(e))
            if vis.is_some()
                || terminating.is_some()
                || hint.is_some()
                || match_pattern.is_some()
                || derive_macro.is_some()
                || test.is_some()
                || export.is_some()
                || !cfgs.is_empty() =>
        {
            match signature_of(e) {
                Ok(sig) => Item::Decl(sig),
                Err(e) => Item::Expr(e),
            }
        }
        (None, item) => item,
        (Some(_), Item::Decl(Spanned { node: Decl::Sig(name, ty), span })) => {
            Item::Decl(Spanned::new(Decl::Native(name, ty), span))
        }
        // a native type, `@native Array : Type -> Type`, which (its name
        // being upper case) reads as an annotated expression
        (Some(at), Item::Expr(e)) => match signature_of(e) {
            Ok(Spanned { node: Decl::Sig(name, ty), span }) => Item::Decl(Spanned::new(Decl::Native(name, ty), span)),
            _ => return Err((at, "@native goes on a signature, f : a".into())),
        },
        (Some(at), _) => return Err((at, "@native goes on a signature, f : a".into())),
    };
    if let Some(at) = terminating {
        if !matches!(item, Item::Decl(Spanned { node: Decl::Sig(..), .. }) | Item::Instance(..)) {
            return Err((at, "@terminating goes on a definition's signature, f : a".into()));
        }
    }
    if let Some(at) = hint {
        if !matches!(item, Item::Decl(Spanned { node: Decl::Sig(..), .. })) {
            return Err((at, "@hint goes on a definition's signature, f : a".into()));
        }
    }
    if let Some(at) = match_pattern {
        if !matches!(item, Item::Decl(Spanned { node: Decl::Sig(..), .. })) {
            return Err((at, "@match_pattern goes on a definition's signature, f : a".into()));
        }
    }
    if let Some((name, at)) = &derive_macro {
        if !matches!(item, Item::Decl(Spanned { node: Decl::Sig(..), .. })) {
            return Err((*at, "@derive_macro goes on a function's signature, f : Data -> List Decl ! Elab".into()));
        }
        if BUILTIN_DERIVES.contains(&name.node.as_str()) {
            return Err((name.span, format!("{} is a derive of the compiler's own", name.node)));
        }
    }
    if let Some(at) = test {
        if !matches!(item, Item::Decl(Spanned { node: Decl::Sig(..), .. })) {
            return Err((at, "@test goes on a definition's signature, f : () -> ()".into()));
        }
    }
    if let Some(((_, extract), at)) = &export {
        if !matches!(item, Item::Decl(Spanned { node: Decl::Sig(..), .. })) {
            let what = if *extract { "@extract" } else { "@export" };
            return Err((*at, format!("{what} goes on a function's signature, f : Int -> Int")));
        }
    }
    let item = match item {
        Item::Data(mut d) => {
            d.node.seq = seq.take();
            d.node.visibility = vis.unwrap_or_default();
            Item::Data(d)
        }
        Item::Effect(mut e) => {
            e.node.visibility = vis.unwrap_or_default();
            Item::Effect(e)
        }
        Item::Record(mut d, projections) => {
            d.node.visibility = vis.unwrap_or_default();
            Item::Record(d, projections)
        }
        Item::Use(mut u) => {
            u.node.public = vis.is_some();
            if vis.is_some_and(|v| v != Visibility::Public) {
                return Err((u.span, "a use is given on with @pub, or not at all".into()));
            }
            Item::Use(u)
        }
        Item::Expr(e) if vis.is_some() || seq.is_some() || !cfgs.is_empty() => {
            return Err((e.span, "an expression has no attributes; only a declaration can".into()));
        }
        Item::Fixity if !cfgs.is_empty() => {
            return Err((cfgs[0].span, "@cfg goes on a declaration, not a fixity: operators are grouped before any condition is read".into()));
        }
        other => other,
    };
    // a record's are written by its constructor, as a data type's are, after
    // its fields' projections
    let (item, projections) = match item {
        Item::Record(d, projections) if derive.is_some() && !d.node.is_trait => (Item::Data(d), Some(projections)),
        item => (item, None),
    };
    if seq.is_some() {
        return Err((Span::at(0), "@seq goes on a data type".into()));
    }
    // the instances `@derive` writes, beside the data type; the names it
    // does not write are derives, which the pipeline runs
    let item = match (derive, item) {
        (None, item) => item,
        (Some((traits, at)), Item::Data(mut d)) => {
            let (builtin, derives): (Vec<Ident>, Vec<Ident>) =
                traits.into_iter().partition(|t| BUILTIN_DERIVES.contains(&t.node.as_str()));
            let mut instances = Vec::new();
            for (k, t) in builtin.iter().enumerate() {
                instances.push(derived(&d, t, k)?);
            }
            let _ = at;
            d.node.derives = derives;
            Item::Derived(d, instances)
        }
        (Some((_, at)), _) => return Err((at, "@derive goes on a data type".into())),
    };
    // attributes the compiler does not read are a derive's, and only where
    // there is one to read them: anywhere else one is a mistake
    let item = match item {
        Item::Derived(mut d, instances) if !d.node.derives.is_empty() => {
            d.node.attrs = others;
            Item::Derived(d, instances)
        }
        item => {
            let ctor_attr = match &item {
                Item::Data(d) | Item::Derived(d, _) => d.node.ctor_attrs.iter().flatten().next().cloned(),
                _ => None,
            };
            if let Some(a) = others.first().or(ctor_attr.as_ref()) {
                let why = if matches!(item, Item::Data(_) | Item::Derived(..)) {
                    format!("@{} is not an attribute Idyll reads; on a data type, one is for a derive to read, and this one has none (`@derive(Name)`, from a package it depends on)", a.node.name.node)
                } else {
                    format!("@{} is not an attribute Idyll knows", a.node.name.node)
                };
                return Err((a.span, why));
            }
            item
        }
    };
    let item = match (item, projections) {
        (Item::Derived(d, instances), Some(projections)) => Item::Derived(d, projections.into_iter().map(Item::Decl).chain(instances).collect()),
        (item, _) => item,
    };
    Ok((item, vis, terminating.is_some(), linear, hint.is_some(), match_pattern.is_some(), test.is_some(), derive_macro.map(|(name, _)| name), export.map(|(name, _)| name), cfgs))
}

/// The instance of trait `t` that `@derive` writes for the data type `d`,
/// the `k`th it derives: each of its parameters given the trait too, and
/// its methods by the constructors.
/// `Debug` writes a value as its literal is, `Just 5`, `Just (Ok 3)`,
/// `Point { x = 1, y = 2 }`; `Display` renders a constructor and its fields,
/// `Just(5)`;
/// `PartialEq` says two values are the same constructor with equal fields;
/// `PartialOrd` orders them by constructor, in the order they are
/// declared, and then by their fields, left to right.
fn derived(d: &LData, t: &Ident, k: usize) -> Result<Item, (Span, String)> {
    let span = d.span;
    let at = |x: Term| Spanned::new(x, span);
    let var = |x: &str| at(Term::Var(Spanned::new(x.to_string(), span)));
    let app = |f: LTerm, a: LTerm| at(Term::App(Box::new(f), Box::new(a)));
    let lit = |l: Lit| at(Term::Lit(l));
    let text = |s: String| lit(Lit::Str(s));
    let truth = |b: bool| lit(Lit::Bool(b));
    // the prelude's, whatever is in scope by these names (as a string's
    // holes are joined)
    let append = |a: LTerm, b: LTerm| app(app(var("#append"), a), b);
    let if_then = |c: LTerm, a: LTerm, b: LTerm| {
        let alt = |v: bool, body: LTerm| Alt { pat: Spanned::new(Pat::Lit(Lit::Bool(v)), span), rhs: Rhs::Plain(body) };
        at(Term::Case(Box::new(c), vec![alt(true, a), alt(false, b)]))
    };
    let name = &d.node.name.node;
    let mut ctors = Vec::new();
    // the types of the constructors' fields
    let mut fields: Vec<&LTerm> = Vec::new();
    for (c, shape) in &d.node.ctors {
        match shape {
            Ctor::Fields(fs) => {
                ctors.push((c.node.clone(), fs.len()));
                fields.extend(fs);
            }
            // a record's constructor, a field each
            Ctor::Sig(ty) if d.node.fields.is_some() => {
                let mut ty = ty;
                let mut n = 0;
                while let Term::Pi(_, _, _, dom, cod) = &ty.node {
                    fields.push(dom);
                    n += 1;
                    ty = cod;
                }
                ctors.push((c.node.clone(), n));
            }
            Ctor::Sig(_) => return Err((c.span, "@derive writes instances for constructors given by their fields, `C a b`".into())),
        }
    }
    let bind = |x: String| Spanned::new(Pat::Bind(Param { name: Spanned::new(x, span), unbox: false, grade: None, ty: None }), span);
    let wild = || Spanned::new(Pat::Wild, span);
    let con = |c: &str, args: Vec<LPat>| Spanned::new(Pat::Con(Spanned::new(format!("{name}.{c}"), span), args), span);
    let vars = |p: &str, n: usize| (0..n).map(|i| format!("#{p}{i}")).collect::<Vec<String>>();
    let eq = |f: &str, pats: Vec<LPat>, body: LTerm| Spanned::new(Decl::Def(Spanned::new(f.to_string(), span), pats, None, Rhs::Plain(body)), span);
    let entries: Vec<LDecl> = match t.node.as_str() {
        // as its literal is written: `Just 5`, `Just (Ok 3)`, a record
        // `Point { x = 1, y = 2 }`; each field as an argument is, by
        // `Std.Debug.debugArg`
        "Debug" => {
            let record = d.node.fields.as_ref();
            ctors
                .iter()
                .map(|(c, n)| {
                    let xs = vars("a", *n);
                    let shown = |x: &String| app(var("#debug"), var(x));
                    let body = match record.filter(|fs| fs.len() == *n) {
                        _ if *n == 0 => text(c.clone()),
                        Some(names) => {
                            let mut parts = vec![text(format!("{c} {{ "))];
                            for (i, (x, f)) in xs.iter().zip(names).enumerate() {
                                let sep = if i == 0 { "" } else { ", " };
                                parts.push(text(format!("{sep}{} = ", f.node)));
                                parts.push(shown(x));
                            }
                            parts.push(text(" }".into()));
                            parts.into_iter().rev().reduce(|acc, p| append(p, acc)).expect("parts")
                        }
                        None => {
                            let mut parts = vec![text(c.clone())];
                            for x in &xs {
                                parts.push(text(" ".into()));
                                parts.push(app(var("Std.Debug.debugArg"), shown(x)));
                            }
                            parts.into_iter().rev().reduce(|acc, p| append(p, acc)).expect("parts")
                        }
                    };
                    eq("debug", vec![con(c, xs.into_iter().map(bind).collect())], body)
                })
                .collect()
        }
        "Display" => {
            let (method, render) = ("display", "#display");
            ctors
                .iter()
                .map(|(c, n)| {
                    let xs = vars("a", *n);
                    let body = if *n == 0 {
                        text(c.clone())
                    } else {
                        let mut parts = vec![text(format!("{c}("))];
                        for (i, x) in xs.iter().enumerate() {
                            if i > 0 {
                                parts.push(text(", ".into()));
                            }
                            parts.push(app(var(render), var(x)));
                        }
                        parts.push(text(")".into()));
                        parts.into_iter().rev().reduce(|acc, p| append(p, acc)).expect("parts")
                    };
                    eq(method, vec![con(c, xs.into_iter().map(bind).collect())], body)
                })
                .collect()
        }
        "PartialEq" => {
            let mut eqs: Vec<LDecl> = ctors
                .iter()
                .map(|(c, n)| {
                    let (xs, ys) = (vars("a", *n), vars("b", *n));
                    let body = (0..*n).rev().fold(None, |rest: Option<LTerm>, i| {
                        let same = app(app(var("#eq"), var(&xs[i])), var(&ys[i]));
                        Some(match rest {
                            None => same,
                            Some(rest) => if_then(same, rest, truth(false)),
                        })
                    });
                    let pats = vec![con(c, xs.iter().cloned().map(bind).collect()), con(c, ys.iter().cloned().map(bind).collect())];
                    eq("==", pats, body.unwrap_or_else(|| truth(true)))
                })
                .collect();
            if ctors.len() > 1 {
                eqs.push(eq("==", vec![wild(), wild()], truth(false)));
            }
            eqs
        }
        "PartialOrd" => {
            let mut eqs = Vec::new();
            for (i, (c, n)) in ctors.iter().enumerate() {
                for (j, (c2, n2)) in ctors.iter().enumerate() {
                    let body = if i == j {
                        let (xs, ys) = (vars("a", *n), vars("b", *n));
                        let lex = (0..*n).rev().fold(None, |rest: Option<LTerm>, f| {
                            let less = app(app(var("#lt"), var(&xs[f])), var(&ys[f]));
                            Some(match rest {
                                None => less,
                                Some(rest) => {
                                    let same = app(app(var("#eq"), var(&xs[f])), var(&ys[f]));
                                    if_then(less, truth(true), if_then(same, rest, truth(false)))
                                }
                            })
                        });
                        let pats = vec![con(c, xs.iter().cloned().map(bind).collect()), con(c, ys.iter().cloned().map(bind).collect())];
                        eqs.push(eq("<", pats, lex.unwrap_or_else(|| truth(false))));
                        continue;
                    } else {
                        truth(i < j)
                    };
                    let pats = vec![con(c, (0..*n).map(|_| wild()).collect()), con(c2, (0..*n2).map(|_| wild()).collect())];
                    eqs.push(eq("<", pats, body));
                }
            }
            eqs
        }
        other => return Err((t.span, format!("@derive writes Display, Debug, PartialEq and PartialOrd, not {other}"))),
    };
    // `Display a => Display b => Display (T a b)`: each parameter that is a
    // type, and a field's type mentions, wants the trait too (one no field
    // mentions, `Proxy a`'s, has no value to be shown or compared)
    let whole = d.node.params.iter().fold(var(name), |acc, (p, _)| app(acc, var(&p.node)));
    let types: Vec<&Ident> = d
        .node
        .params
        .iter()
        .filter(|(_, k)| k.as_ref().is_none_or(|k| matches!(k.node, Term::Type)))
        .filter(|(p, _)| fields.iter().any(|f| mentions(f, &p.node)))
        .map(|(p, _)| p)
        .collect();
    let head = types.iter().rev().fold(app(var(&t.node), whole), |acc, p| {
        at(Term::Pi(None, Icit::Auto, None, Box::new(app(var(&t.node), var(&p.node))), Box::new(acc)))
    });
    // a name of its own, `#instance@<where>`, one for each trait derived
    let span_k = Span::new(span.start + k, span.end);
    instance_parts(None, head, entries, span_k)
}

/// Whether `t` mentions `name` where nothing binds it again, as
/// [`idyllic_ast::substitute`] would replace it.
fn mentions(t: &LTerm, name: &str) -> bool {
    let marker = Spanned::new(Term::Var(Spanned::new(format!("#{name}"), t.span)), t.span);
    idyllic_ast::substitute(t, name, &marker) != *t
}

/// `Name : a`, read as an annotated expression, as the signature it is when
/// it is not the program's last item: an upper-case name's, which only an
/// equation's left-hand side can tell from a constructor.
fn signature_of(e: LTerm) -> Result<LDecl, LTerm> {
    match e.node {
        Term::Ann(x, ty) => match x.node {
            Term::Var(name) if !name.node.contains('.') && name.node.starts_with(char::is_uppercase) => {
                Ok(Spanned::new(Decl::Sig(name, *ty), e.span))
            }
            node => Err(Spanned::new(Term::Ann(Box::new(Spanned::new(node, x.span)), ty), e.span)),
        },
        node => Err(Spanned::new(node, e.span)),
    }
}

/// Parse a program from a post-layout token stream.  `src_len` positions the
/// end-of-input span for errors that run off the end.
pub fn parse(src_len: usize, tokens: &[Spanned<Token>]) -> Result<Program, Vec<Diagnostic>> {
    parse_file(0, src_len, tokens)
}

std::thread_local! {
    /// Where the file being parsed starts in the source map its spans are
    /// in: what an instance with no name of its own is named from, so that
    /// its name is where it is in its file (`#instance@<byte>`), whatever
    /// else was read before the file, as front/ names it.
    static BASE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Which text of its module is being parsed, when that is not the
    /// module's file but what a derive wrote (see [`parse_derived`]).
    static WITHIN: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    /// The operators' fixities, for the file being parsed: what its
    /// operator chains are grouped by.
    static FIXITIES: std::cell::RefCell<Fixities> = std::cell::RefCell::new(Fixities::new());
    /// What the file's `@cfg` conditions are tested against.
    static CFG: std::cell::RefCell<Cfg> = std::cell::RefCell::new(Cfg::host());
    /// What is wrong with the `@cfg`s read so far, each said once.
    static CFG_ERRORS: std::cell::RefCell<Vec<Diagnostic>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Whether every one of `attrs` holds for the file being parsed, a
/// declaration with none always; what is wrong with one is kept for the
/// parse to report (and it is taken to hold).
fn cfg_holds(attrs: &[cfg::CfgAttr]) -> bool {
    if attrs.is_empty() {
        return true;
    }
    let (on, errors) = CFG.with(|c| cfg::enabled(attrs, &c.borrow()));
    CFG_ERRORS.with(|kept| {
        let mut kept = kept.borrow_mut();
        for e in errors {
            if !kept.contains(&e) {
                kept.push(e);
            }
        }
    });
    on
}

/// Where `at` is in the file being parsed, rather than in the source map:
/// what a name made up for something written there is made of, as front/
/// makes it. In what a derive wrote, it says whose text that is too, since
/// a module takes in many and all of them start at 0.
fn in_file(at: usize) -> String {
    let at = at.saturating_sub(BASE.with(std::cell::Cell::get));
    WITHIN.with(|w| format!("{}{at}", w.borrow()))
}

/// The same, for a file whose first byte is at `base` in the source map
/// its tokens' spans are in, with the fixities its own declarations say
/// (and the language's own): for a file read alone.
pub fn parse_file(base: usize, src_len: usize, tokens: &[Spanned<Token>]) -> Result<Program, Vec<Diagnostic>> {
    let (fixities, _) = fixity::table(&fixity::declared(tokens));
    parse_file_with(base, src_len, tokens, &fixities)
}

/// The same, with the operators' fixities given: what every file of the
/// package, the prelude and the packages it depends on declare (see
/// [`fixity::table`]).
pub fn parse_file_with(base: usize, src_len: usize, tokens: &[Spanned<Token>], fixities: &Fixities) -> Result<Program, Vec<Diagnostic>> {
    parse_file_cfg(base, src_len, tokens, fixities, &Cfg::host())
}

/// The same, its `@cfg` conditions tested against `cfg`: what is not
/// compiled under it is not in the program.
pub fn parse_file_cfg(base: usize, src_len: usize, tokens: &[Spanned<Token>], fixities: &Fixities, cfg: &Cfg) -> Result<Program, Vec<Diagnostic>> {
    let outer = BASE.with(|b| b.replace(base));
    let outer_fixities = FIXITIES.with(|f| f.replace(fixities.clone()));
    let outer_cfg = CFG.with(|c| c.replace(cfg.clone()));
    let outer_errors = CFG_ERRORS.with(|e| e.take());
    let parsed = parse_tokens(src_len, tokens);
    let cfg_errors = CFG_ERRORS.with(|e| e.replace(outer_errors));
    BASE.with(|b| b.set(outer));
    FIXITIES.with(|f| f.replace(outer_fixities));
    CFG.with(|c| c.replace(outer_cfg));
    match parsed {
        Ok(program) if cfg_errors.is_empty() => Ok(program),
        Ok(_) => Err(cfg_errors),
        Err(mut errors) => {
            errors.extend(cfg_errors);
            Err(errors)
        }
    }
}

/// The same, for what a derive wrote, which goes in the module of its data
/// type: `within`, which no other text of that module has, is in the names
/// made up from where something is written (`#instance@<within>:<byte>`).
/// Such a name only tells an instance from the module's others: what one is
/// called in the end says its trait and type (`idyllic_typecheck`'s
/// `instance_names`).
pub fn parse_derived(within: &str, base: usize, src_len: usize, tokens: &[Spanned<Token>], fixities: &Fixities, cfg: &Cfg) -> Result<Program, Vec<Diagnostic>> {
    let outer = WITHIN.with(|w| w.replace(format!("{within}:")));
    let parsed = parse_file_cfg(base, src_len, tokens, fixities, cfg);
    WITHIN.with(|w| w.replace(outer));
    parsed
}

/// Whether a token ends an operand: a name, a literal, a closing bracket.
/// A `-` written right after one, with no space, is subtraction.
fn ends_operand(t: &Token) -> bool {
    matches!(
        t,
        Token::UpperIdent(_)
            | Token::QualUpper(_)
            | Token::QualLower(_)
            | Token::LowerIdent(_)
            | Token::Goal(_)
            | Token::Int(_)
            | Token::Float(_)
            | Token::Str(_)
            | Token::InterpEnd(_)
            | Token::Char(_)
            | Token::RParen
            | Token::RBrace
            | Token::RBracket
            | Token::Underscore
            | Token::Infinity
            | Token::Type
    )
}

/// The tokens with each negative number made one: a `-` with a number
/// right after it, no space between, is that number's sign, unless the `-`
/// is itself right after an operand (Haskell's `NegativeLiterals`, as
/// `LexicalNegation` refines it). So `-1`, `f -1` (`f (-1)`), `(-1)`,
/// `#[1, -2]`, `x - -1` and `case n of -1 -> ..` have the number `-1`,
/// and `x - 1`, `x-1`, `f x-1` and `(- 1)`, a section, are subtraction as
/// ever. The number is negated as it was read: `-9223372036854775808` is
/// an `Int`, and `-0.0` is negative zero. The formatter reads the tokens
/// so too, so that it never puts a space in one.
pub fn negative_literals(tokens: &[Spanned<Token>]) -> Vec<Spanned<Token>> {
    let mut out: Vec<Spanned<Token>> = Vec::with_capacity(tokens.len());
    // the last two tokens written (not laid out), the later last
    let mut written: [Option<(Token, Span)>; 2] = [None, None];
    for t in tokens {
        if matches!(t.node, Token::Newline | Token::VLBrace | Token::VRBrace | Token::VSemi) {
            out.push(t.clone());
            continue;
        }
        let negated = match (&t.node, &written) {
            (Token::Int(_) | Token::Float(_), [before, Some((Token::OpIdent(minus), m))])
                if minus == "-"
                    && m.end == t.span.start
                    && !before.as_ref().is_some_and(|(b, at)| at.end == m.start && ends_operand(b)) =>
            {
                Some(match &t.node {
                    Token::Int(n) => Token::Int(-n.clone()),
                    Token::Float(x) => Token::Float(x ^ (1 << 63)),
                    _ => unreachable!("a number"),
                })
            }
            _ => None,
        };
        match negated {
            Some(number) => {
                // the `-` is the last token kept that is not laid out
                let at = out.iter().rposition(|u| matches!(&u.node, Token::OpIdent(s) if s == "-")).expect("the `-` was kept");
                let start = out[at].span.start;
                out.remove(at);
                let span = Span::new(start, t.span.end);
                out.push(Spanned::new(number.clone(), span));
                written = [written[0].clone(), Some((number, span))];
            }
            None => {
                out.push(t.clone());
                written = [written[1].clone(), Some((t.node.clone(), t.span))];
            }
        }
    }
    out
}

fn parse_tokens(src_len: usize, tokens: &[Spanned<Token>]) -> Result<Program, Vec<Diagnostic>> {
    let tokens = &negative_literals(tokens)[..];
    // Post-layout, bare newlines carry no meaning (the significant ones have
    // become virtual `;`/`{`/`}`), but a few can survive; drop them.
    //
    // And a block's virtual `}` is found at the next thing written, after any
    // blank lines and comments, which what the block is in does not go up to:
    // it ends with the last thing written in it. (An error at one is still
    // said where it is found.)
    let mut toks: Vec<(Token, SimpleSpan)> = Vec::with_capacity(tokens.len());
    let mut closed_at: std::collections::HashMap<usize, Span> = std::collections::HashMap::new();
    let mut written = 0;
    for t in tokens.iter().filter(|t| t.node != Token::Newline) {
        let span = match t.node {
            Token::VRBrace => {
                closed_at.entry(written).or_insert(t.span);
                Span::at(written)
            }
            Token::VLBrace | Token::VSemi => t.span,
            _ => {
                written = t.span.end;
                t.span
            }
        };
        toks.push((t.node.clone(), SimpleSpan::from(span.range())));
    }
    // what would nest the parser deeper than the passes after it can go is
    // said, and not parsed
    let right = |op: &str| FIXITIES.with(|f| fixity::of(op, &f.borrow()).assoc == Assoc::Right);
    if let Some(at) = depth::guard(toks.iter().map(|(t, s)| (t, span_of(*s))), &right) {
        return Err(vec![too_deep(at)]);
    }
    let eoi = SimpleSpan::from(src_len..src_len);
    let input = toks.as_slice().map(eoi, |(t, s)| (t, s));
    // The errors borrow from `toks`, so turn them into owned diagnostics (and
    // drop the parser's temporaries) before `toks` goes out of scope.
    let items: Result<Vec<Attributed>, Vec<Diagnostic>> =
        top().parse(input).into_result().map_err(|errs| {
            errs.into_iter()
                .map(|e| {
                    let at = span_of(*e.span());
                    let at = match e.found() {
                        Some(Token::VRBrace) => closed_at.get(&at.start).copied().unwrap_or(at),
                        _ => at,
                    };
                    Diagnostic::error("parse error").label(at, e.to_string())
                })
                .collect()
        });
    let program = build(items?, false)?;
    match depth::deepest(&program) {
        None => Ok(program),
        Some(at) => {
            depth::dismantle(program);
            Err(vec![too_deep(at)])
        }
    }
}

/// That the program nests deeper than [`depth::LIMIT`], at `at`.
fn too_deep(at: Span) -> Diagnostic {
    Diagnostic::error(format!("this nests more than {} deep", depth::LIMIT))
        .label(at, "nested too deeply here")
        .help(
            "every pass of the compiler walks a program's structure, so it refuses one nested deeper than this \
             (the operands of an operator chain, the arguments of an application and the elements of a sequence \
             literal each nest in the one before): name some of the parts in definitions of their own, or join \
             shorter literals, `#[..] ++ #[..]`",
        )
}

/// A program of its items; `nested` for a module inside a file, which has no
/// expression of its own.
fn build(items: Vec<Attributed>, nested: bool) -> Result<Program, Vec<Diagnostic>> {
    let mut program = Program {
        datas: Vec::new(),
        effects: Vec::new(),
        decls: Vec::new(),
        uses: Vec::new(),
        visibility: Vec::new(),
        terminating: Vec::new(),
        judged: Vec::new(),
        tests: Vec::new(),
        exports: Vec::new(),
        extracts: Vec::new(),
        hints: Vec::new(),
        match_patterns: Vec::new(),
        derive_macros: Vec::new(),
        linear: false,
        body: None,
        modules: Vec::new(),
    };
    let mut items = items.into_iter().peekable();
    // the name of the definition a `@cfg` just left out, whose equations
    // after it go with it
    let mut left_out: Option<String> = None;
    // the name a definition's visibility is for
    let defined = |d: &LDecl| match &d.node {
        Decl::Sig(x, _) | Decl::Def(x, ..) | Decl::Native(x, _) => x.clone(),
    };
    while let Some((item, vis, terminating, linear, hint, match_pattern, test, derive_macro, export, cfgs)) = items.next() {
        program.linear |= linear;
        // (gone before anything else looks at it: see [`cfg`]) A `@cfg` is
        // written on a definition's signature, or its first equation, and
        // is the whole definition's.
        let name = match &item {
            Item::Decl(d) => Some(defined(d).node),
            _ => None,
        };
        let equation = matches!(&item, Item::Decl(Spanned { node: Decl::Def(..), .. }));
        if cfgs.is_empty() && equation && left_out.is_some() && name == left_out {
            continue;
        }
        if !cfg_holds(&cfgs) {
            left_out = name;
            continue;
        }
        left_out = None;
        match item {
            Item::Data(d) => program.datas.push(d),
            // a data type, and the instances `@derive` wrote: as visible as it
            Item::Derived(d, instances) => {
                let dvis = d.node.visibility;
                program.datas.push(d);
                for i in instances {
                    match i {
                        // (taken to end)
                        Item::Instance(decls, name, _) => {
                            program.hints.push(name.clone());
                            program.terminating.push(name.clone());
                            if dvis != Visibility::Private {
                                program.visibility.push((name, dvis));
                            }
                            program.decls.extend(decls);
                        }
                        // a record's field's projection, as visible as it
                        Item::Decl(p) => {
                            if dvis != Visibility::Private && matches!(p.node, Decl::Sig(..)) {
                                program.visibility.push((defined(&p), dvis));
                            }
                            program.decls.push(p);
                        }
                        _ => {}
                    }
                }
            }
            // a field is as visible as its record
            Item::Record(d, projections) => {
                let vis = d.node.visibility;
                for p in projections {
                    if vis != Visibility::Private && matches!(p.node, Decl::Sig(..)) {
                        program.visibility.push((defined(&p), vis));
                    }
                    program.decls.push(p);
                }
                program.datas.push(d);
            }
            Item::Effect(e) => program.effects.push(e),
            Item::Decl(d) => {
                program.visibility.extend(vis.map(|v| (defined(&d), v)));
                if terminating {
                    program.terminating.push(defined(&d));
                }
                if hint {
                    program.hints.push(defined(&d));
                }
                if match_pattern {
                    program.match_patterns.push(defined(&d));
                }
                if test {
                    program.tests.push(defined(&d));
                }
                if let Some(name) = derive_macro {
                    program.derive_macros.push((defined(&d), name));
                }
                if let Some((name, extract)) = &export {
                    let f = defined(&d);
                    let c = name.clone().unwrap_or_else(|| f.node.clone());
                    if *extract {
                        program.extracts.push((f, c));
                    } else {
                        program.exports.push((f, c));
                    }
                }
                program.decls.push(d);
            }
            Item::Use(u) => program.uses.push(u),
            Item::Fixity => {}
            // an instance is a hint, unless it is named
            Item::Instance(decls, name, named) => {
                if !named {
                    program.hints.push(name.clone());
                }
                program.terminating.push(name.clone());
                if !terminating {
                    program.judged.push(name.clone());
                }
                program.visibility.extend(vis.map(|v| (name.clone(), v)));
                program.decls.extend(decls);
            }
            Item::Module(name, inner) => {
                if vis.is_some() || terminating || linear || hint || match_pattern || test || derive_macro.is_some() || export.is_some() {
                    return Err(vec![Diagnostic::error("parse error")
                        .label(name.span, "a module takes no attribute: what is in it does")]);
                }
                program.modules.push((name, build(inner, true)?));
            }
            Item::Expr(e) if items.peek().is_none() && !nested => program.body = Some(e),
            Item::Expr(e) if nested && signature_of(e.clone()).is_err() => {
                return Err(vec![Diagnostic::error("parse error")
                    .label(e.span, "a module inside a file has no expression of its own")
                    .help("only the root module's last line may be an expression")]);
            }
            // `Matrix : Nat -> Nat -> Type`, with more after it: an
            // upper-case name's signature
            Item::Expr(e) if signature_of(e.clone()).is_ok() => {
                program.decls.extend(signature_of(e).ok());
            }
            Item::Expr(e) => {
                return Err(vec![Diagnostic::error("parse error")
                    .label(e.span, "an expression can only come last in a program")
                    .help("declarations look like f : a or f x = e")]);
            }
        }
    }
    Ok(program)
}

/// The name `w`, where it says something and is no name: the parts of an
/// attribute. A keyword is [`soft`], so that it is one to an editor too.
fn word<'t, I>(w: &'static str) -> impl Parser<'t, I, (), Extra<'t>> + Clone
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    select! { Token::LowerIdent(s) if s == w => () }
}

/// `w` where it is a keyword (see [`idyllic_lexer::keyword`]).
fn soft<'t, I>(w: Soft) -> impl Parser<'t, I, (), Extra<'t>> + Clone
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    word(w.word())
}

/// `@w`
fn attribute_word<'t, I>(w: &'static str) -> impl Parser<'t, I, (), Extra<'t>> + Clone
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    just(Token::At).ignore_then(word(w))
}

/// `infixl 6 <+>`, `infixr 5 ++, <:>`, `infix 4 (===)`: how the operators
/// named group (see [`fixity`]). `infixl` is a keyword only before a number.
fn fixity_decl<'t, I>() -> impl Parser<'t, I, Item, Extra<'t>> + Clone
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    let op = select! { Token::OpIdent(s) => s, Token::ConOpIdent(s) => s, Token::BacktickIdent(s) => s };
    choice((soft(Soft::Infixl), soft(Soft::Infixr), soft(Soft::Infix)))
        .ignore_then(select! { Token::Int(n) = e => (n, e.span()) })
        .validate(|(n, span): (BigInt, SimpleSpan), _, emitter| match u8::try_from(n) {
            Ok(level) if level <= 9 => (),
            _ => emitter.emit(Rich::custom(span, "a fixity's level is from 0 to 9")),
        })
        .then(
            op.clone()
                .or(op.delimited_by(just(Token::LParen), just(Token::RParen)))
                .separated_by(just(Token::Comma))
                .at_least(1),
        )
        .map(|_| Item::Fixity)
}

/// An attribute, with where it is written, and the `;` after it if it is on
/// a line of its own: on a top-level item, or on a local definition (see
/// [`local_attributed`]).
fn attribute<'t, I>() -> impl Parser<'t, I, (Attribute, Span), Extra<'t>> + Clone
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    let native = attribute_word("native").to(Attribute::Native);
    let terminating =
        attribute_word("terminating").to(Attribute::Terminating);
    let hint = attribute_word("hint").to(Attribute::Hint);
    let match_pattern =
        attribute_word("match_pattern").to(Attribute::MatchPattern);
    let linear = attribute_word("linear").to(Attribute::Linear);
    // `@derive(Display, PartialEq)`, `@derive(Scythe.Lexer)`
    let derive = attribute_word("derive")
        .ignore_then(
            select! { Token::UpperIdent(s) = e => Spanned::new(s, span_of(e.span())), Token::QualUpper(s) = e => Spanned::new(s, span_of(e.span())) }
                .separated_by(just(Token::Comma))
                .at_least(1)
                .collect::<Vec<Ident>>()
                .delimited_by(just(Token::LParen), just(Token::RParen)),
        )
        .map(Attribute::Derive);
    // `@derive_macro(Lexer)`
    let derive_macro = attribute_word("derive_macro")
        .ignore_then(
            select! { Token::UpperIdent(s) = e => Spanned::new(s, span_of(e.span())) }
                .delimited_by(just(Token::LParen), just(Token::RParen)),
        )
        .map(Attribute::DeriveMacro);
    let test = attribute_word("test").to(Attribute::Test);
    // `@export`, or `@export(c_name)`
    let export = attribute_word("export")
        .ignore_then(select! { Token::LowerIdent(s) => s }.delimited_by(just(Token::LParen), just(Token::RParen)).or_not())
        .map(Attribute::Export);
    // `@extract`, or `@extract(c_name)`
    let extract = attribute_word("extract")
        .ignore_then(select! { Token::LowerIdent(s) => s }.delimited_by(just(Token::LParen), just(Token::RParen)).or_not())
        .map(Attribute::Extract);
    choice((
        seq_attribute().map(Attribute::Seq),
        visibility().map(Attribute::Vis),
        cfg_attr().map(Attribute::Cfg),
        native,
        terminating,
        test,
        export,
        extract,
        hint,
        match_pattern,
        linear,
        derive,
        derive_macro,
        // (after every attribute Idyll reads, `@cfg` among them)
        other_attribute().map(Attribute::Other),
    ))
        .map_with(|a, e| (a, span_of(e.span())))
        .then_ignore(just(Token::VSemi).or(just(Token::Semi)).or_not())
}

/// The layout pass always wraps the input in a virtual block, so a program is
/// a virtual-braced list of items.
fn top<'t, I>() -> impl Parser<'t, I, Vec<Attributed>, Extra<'t>>
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    let term = term();
    let semi = just(Token::VSemi).or(just(Token::Semi));
    let attribute = attribute();
    let item = recursive(|item| {
        // `module M where`, and a block of items
        let upper = select! { Token::UpperIdent(s) = e => Spanned::new(s, span_of(e.span())) };
        let block = semi
            .clone()
            .repeated()
            .ignore_then(item.separated_by(semi.clone()).allow_trailing().collect::<Vec<_>>());
        let module = just(Token::Module)
            .ignore_then(upper)
            .then_ignore(just(Token::Where))
            .then(choice((
                block.clone().delimited_by(just(Token::VLBrace), just(Token::VRBrace)),
                block.delimited_by(just(Token::LBrace), just(Token::RBrace)),
            )))
            .map(|(name, items)| Item::Module(name, items));
        attribute
        .clone()
        .repeated()
        .collect::<Vec<_>>()
        .then(choice((
            module,
            fixity_decl(),
            data(term.clone()).map(Item::Data),
            record(term.clone()).map(|(d, ps)| Item::Record(d, ps)),
            trait_decl(term.clone()).map(|(d, ps)| Item::Record(d, ps)),
            instance(term.clone()),
            effect(term.clone()),
            use_item().map(Item::Use),
            decl(term.clone()).map(Item::Decl),
            term.clone().map(Item::Expr),
        )))
        .validate(|(attrs, item), e, emitter| match attributed(attrs, item) {
            Ok(done) => done,
            Err((at, why)) => {
                let at = if at == Span::at(0) { span_of(e.span()) } else { at };
                emitter.emit(Rich::custom(SimpleSpan::from(at.range()), why));
                // (reported; what is left is nothing)
                (Item::Decl(Spanned::new(Decl::Sig(Spanned::new("_".into(), at), Spanned::new(Term::Hole, at)), at)), None, false, false, false, false, false, None, None, Vec::new())
            }
        })
    });
    // a separator with nothing before it is what a leading comment or blank
    // line leaves behind; a file with nothing in it is an empty module
    let items = semi
        .clone()
        .repeated()
        .ignore_then(item.separated_by(semi).allow_trailing().collect::<Vec<_>>());
    items.delimited_by(just(Token::VLBrace), just(Token::VRBrace)).then_ignore(end())
}

/// A literal: a number, a string, `True`, `False` or `()`.
fn literal<'t, I>() -> impl Parser<'t, I, Lit, Extra<'t>> + Clone
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    // the lexer reads any number; an `Int` holds 64 bits of it
    let int = select! { Token::Int(n) => n }.validate(|n: BigInt, e, emitter| {
        Lit::Int(i64::try_from(&n).unwrap_or_else(|_| {
            emitter.emit(Rich::custom(e.span(), format!("{n} does not fit in an Int, which is 64 bits")));
            0
        }))
    });
    choice((
        int,
        select! {
            Token::Float(x) => Lit::Float(x),
            Token::Str(s) => Lit::Str(s),
            Token::Char(c) => Lit::Char(c),
            Token::UpperIdent(s) if s == "True" => Lit::Bool(true),
            Token::UpperIdent(s) if s == "False" => Lit::Bool(false),
        },
        just(Token::LParen).then(just(Token::RParen)).to(Lit::Unit),
    ))
    .labelled("literal")
}

/// `"a ${x} b ${y:?}"`: its pieces and each hole's rendering joined,
/// `"a " ++ display x ++ " b " ++ debug y`, with no empty piece. The names
/// are the prelude's, whatever is in scope (see `#display` in the renamer).
fn interpolation(first: String, hole: (LTerm, bool), rest: Vec<(String, (LTerm, bool))>, last: String, span: Span) -> LTerm {
    let at = |t: Term| Spanned::new(t, span);
    let var = |x: &str| at(Term::Var(Spanned::new(x.to_string(), span)));
    let mut parts = Vec::new();
    let piece = |text: String, parts: &mut Vec<LTerm>| {
        if !text.is_empty() {
            parts.push(at(Term::Lit(Lit::Str(text))));
        }
    };
    let rendered = |(e, debug): (LTerm, bool)| {
        let f = var(if debug { "#debug" } else { "#display" });
        Spanned::new(Term::App(Box::new(f), Box::new(e)), span)
    };
    piece(first, &mut parts);
    parts.push(rendered(hole));
    for (text, h) in rest {
        piece(text, &mut parts);
        parts.push(rendered(h));
    }
    piece(last, &mut parts);
    parts
        .into_iter()
        .rev()
        .reduce(|acc, p| at(Term::App(Box::new(at(Term::App(Box::new(var("#append")), Box::new(p)))), Box::new(acc))))
        .unwrap_or_else(|| at(Term::Lit(Lit::Str(String::new()))))
}

/// An operator that can be defined: `+`, `==`, `<>` (not one starting with
/// a colon: those are constructors).
fn operator_name<'t, I>() -> impl Parser<'t, I, Ident, Extra<'t>> + Clone
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    select! { Token::OpIdent(s) = e => Spanned::new(s, span_of(e.span())) }.labelled("operator")
}

/// A constructor's name: upper-case, or an operator that starts with a colon
/// (in a declaration, parenthesised: `(::)`).
fn constructor<'t, I>() -> impl Parser<'t, I, Ident, Extra<'t>> + Clone
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    select! {
        Token::UpperIdent(s) = e => Spanned::new(s, span_of(e.span())),
        Token::ConOpIdent(s) = e => Spanned::new(s, span_of(e.span())),
    }
    .labelled("constructor")
}

/// `data List a = Nil | Cons a (List a)`.  A constructor's fields are atoms,
/// so a compound type is parenthesised, as in Haskell; a tuple's type,
/// `W (Int, Bool)`, `()` and a qualified name, `C M.Loc`, are atoms already.
fn data<'t, I>(term: impl Parser<'t, I, LTerm, Extra<'t>> + Clone + 't) -> Boxed<'t, 't, I, LData, Extra<'t>>
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    let upper = select! { Token::UpperIdent(s) = e => Spanned::new(s, span_of(e.span())) };
    let param = choice((
        lower().map(|x| (x, None)),
        lower()
            .then_ignore(just(Token::Colon))
            .then(term.clone())
            .delimited_by(just(Token::LParen), just(Token::RParen))
            .map(|(x, kind)| (x, Some(kind))),
    ));
    // a field is one atom of the term grammar; reuse it by asking for a term
    // and insisting it was written as one
    let field = choice((
        select! {
            Token::UpperIdent(s) = e => Spanned::new(Term::Var(Spanned::new(s, span_of(e.span()))), span_of(e.span())),
            Token::LowerIdent(s) = e => Spanned::new(Term::Var(Spanned::new(s, span_of(e.span()))), span_of(e.span())),
            // a qualified name, `M.Loc`, is a name like any other
            Token::QualUpper(s) = e => Spanned::new(Term::Var(Spanned::new(s, span_of(e.span()))), span_of(e.span())),
            Token::QualLower(s) = e => Spanned::new(Term::Var(Spanned::new(s, span_of(e.span()))), span_of(e.span())),
        },
        just(Token::Type).map_with(|_, e| Spanned::new(Term::Type, span_of(e.span()))),
        just(Token::LParen).then(just(Token::RParen)).map_with(|_, e| Spanned::new(Term::Lit(Lit::Unit), span_of(e.span()))),
        // `(t)`, or a tuple's type, `(a, b)`, as the term grammar reads them
        term.clone()
            .separated_by(just(Token::Comma))
            .at_least(1)
            .collect::<Vec<LTerm>>()
            .delimited_by(just(Token::LParen), just(Token::RParen))
            .map_with(|items, e| tuple_term(items, span_of(e.span()))),
    ));
    let name = choice((upper, constructor().delimited_by(just(Token::LParen), just(Token::RParen))));
    // a constructor's attributes: `@cfg`s, which say whether it is one at
    // all, and any other, `@token("+") Plus`, for a derive to read; a
    // constructor whose `@cfg` does not hold is not one, and its other
    // attributes go with it
    let attrs = ctor_attrs();
    let ctor = attrs
        .clone()
        .then(name.clone().then(field.repeated().collect::<Vec<LTerm>>().map(Ctor::Fields)))
        .map(|((cfgs, attrs), c)| cfg_holds(&cfgs).then_some((attrs, c)));
    let ctors = just(Token::Eq)
        .ignore_then(ctor.separated_by(just(Token::Bar)).at_least(1).collect::<Vec<_>>())
        .map(|cs| cs.into_iter().flatten().collect::<Vec<_>>());
    // `where` opens a layout block of constructor signatures
    let semi = just(Token::VSemi).or(just(Token::Semi));
    let sig = attrs
        .then(name.then_ignore(just(Token::Colon)).then(term.clone().map(Ctor::Sig)))
        .map(|((cfgs, attrs), c)| cfg_holds(&cfgs).then_some((attrs, c)));
    let sigs = semi
        .clone()
        .repeated()
        .ignore_then(sig.separated_by(semi).allow_trailing().collect::<Vec<_>>())
        .map(|cs| cs.into_iter().flatten().collect::<Vec<_>>());
    let block = choice((
        sigs.clone().delimited_by(just(Token::LBrace), just(Token::RBrace)),
        sigs.delimited_by(just(Token::VLBrace), just(Token::VRBrace)),
    ));
    let body = choice((ctors.map(|cs| (true, cs)), just(Token::Where).ignore_then(block).map(|cs| (false, cs))))
        .or_not()
        .map(|b| b.unwrap_or((false, Vec::new())));
    // `codata T where D : T -> a`: a type of destructors, each written with
    // its whole type, the value observed its first explicit argument
    let keyword = choice((just(Token::Data).to(false), just(Token::Codata).to(true)));
    keyword
        .then(upper)
        .then(param.repeated().collect::<Vec<_>>())
        .then(just(Token::Colon).ignore_then(term).or_not())
        .then(body)
        .validate(|((((codata, name), params), kind), (fields, ctors)), e, emitter| {
            if codata && fields {
                emitter.emit(Rich::custom(e.span(), "a codata type is declared by its destructors' types, `codata T where D : T -> a`"));
            }
            let visibility = Visibility::Private;
            let ctor_attrs: Vec<Vec<LAttr>> = ctors.iter().map(|(a, _): &(Vec<LAttr>, _)| a.clone()).collect();
            let ctor_attrs = if ctor_attrs.iter().all(Vec::is_empty) { Vec::new() } else { ctor_attrs };
            let ctors: Vec<(Ident, Ctor)> = ctors.into_iter().map(|(_, c)| c).collect();
            // a destructor takes the value it observes at `[0..1]`, as a
            // record's projection does, unless it says otherwise
            let ctors = if codata { ctors.into_iter().map(|(d, c)| (d, observing(c))).collect() } else { ctors };
            let data = Data { name, params, kind, ctors, seq: None, visibility, fields: None, defaults: Vec::new(), is_trait: false, codata, attrs: Vec::new(), ctor_attrs, derives: Vec::new() };
            Spanned::new(data, span_of(e.span()))
        })
        .labelled("data declaration")
        .boxed()
}

/// A destructor's type, its first argument, the value observed, at
/// `[0..1]` if it says no grade (docs/CODATA.md).
fn observing(c: Ctor) -> Ctor {
    let Ctor::Sig(ty) = c else { return c };
    let Spanned { node, span } = ty;
    let node = match node {
        Term::Pi(x, Icit::Explicit, None, dom, cod) => {
            let at = |t| Spanned::new(t, dom.span);
            let droppable = GradeAnn {
                subject: Box::new(at(Term::Range(Box::new(at(Term::Lit(Lit::Int(0)))), Box::new(at(Term::Lit(Lit::Int(1))))))),
                in_type: None,
            };
            Term::Pi(x, Icit::Explicit, Some(droppable), dom, cod)
        }
        other => other,
    };
    Ctor::Sig(Spanned::new(node, span))
}

/// `record Point = { x : Int, y : Int }`: a data type with one constructor,
/// named for the type, whose fields have names; each field's type may
/// mention the fields before it. With it come the fields' projections,
/// `Point.x : (r : [0..1] Point) -> Int`, which live under the type as its
/// constructor does (they are named `Point.x` here, which the renamer
/// finds through the type). A later field's type, in its projection,
/// mentions the earlier ones as their projections of `r`.
fn record<'t, I>(term: impl Parser<'t, I, LTerm, Extra<'t>> + Clone + 't) -> Boxed<'t, 't, I, (LData, Vec<LDecl>), Extra<'t>>
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    let upper = select! { Token::UpperIdent(s) = e => Spanned::new(s, span_of(e.span())) };
    let param = choice((
        lower().map(|x| (x, None)),
        lower()
            .then_ignore(just(Token::Colon))
            .then(term.clone())
            .delimited_by(just(Token::LParen), just(Token::RParen))
            .map(|(x, kind)| (x, Some(kind))),
    ));
    // (a field whose `@cfg` does not hold is not one)
    let field = cfg_attrs()
        .then(lower().then_ignore(just(Token::Colon)).then(term))
        .map(|(cfgs, f)| cfg_holds(&cfgs).then_some(f));
    let fields = field
        .separated_by(just(Token::Comma))
        .allow_trailing()
        .collect::<Vec<Option<(Ident, LTerm)>>>()
        .delimited_by(just(Token::LBrace), just(Token::RBrace))
        .map(|fs| fs.into_iter().flatten().collect::<Vec<(Ident, LTerm)>>());
    soft(Soft::Record)
        .ignore_then(upper)
        .then(param.repeated().collect::<Vec<_>>())
        .then_ignore(just(Token::Eq))
        .then(fields)
        .map_with(|((name, params), fields), e| record_parts(name, params, fields, span_of(e.span())))
        .labelled("record declaration")
        .boxed()
}

/// `trait Describe (a : Type) where` and a block of its methods' signatures
/// and the defaults some have: a record of the methods, as `record` makes
/// one, then a function for each, `describe : {a : Type} -> {auto self :
/// Describe a} -> a -> String`, reading it off the record found for it, and
/// a definition for each default, `Describe.#twice`, of the same type, whose
/// equations are the default's.
fn trait_decl<'t, I>(term: impl Parser<'t, I, LTerm, Extra<'t>> + Clone + 't) -> Boxed<'t, 't, I, (LData, Vec<LDecl>), Extra<'t>>
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    let semi = just(Token::VSemi).or(just(Token::Semi));
    // a method's signature, or an associated type's, `Elem : Type`; or a
    // default's equation
    let upper = select! { Token::UpperIdent(s) = e => Spanned::new(s, span_of(e.span())) };
    let associated = upper
        .then_ignore(just(Token::Colon))
        .then(term.clone())
        .map_with(|(x, ty), e| Spanned::new(Decl::Sig(x, ty), span_of(e.span())));
    let entry = associated.or(decl(term.clone()));
    let entries = semi.clone().repeated().ignore_then(entry.separated_by(semi.clone()).allow_trailing().collect::<Vec<LDecl>>());
    // the head, read as a term: `Describe a => Loud (a : Type)`, its
    // superclasses its auto binders, then the trait's name and parameters
    let head = term.try_map(|t: LTerm, at| trait_head(t).map_err(|why| Rich::custom(at, why)));
    soft(Soft::Trait)
        .ignore_then(head)
        .then_ignore(just(Token::Where))
        .then(choice((
            entries.clone().delimited_by(just(Token::VLBrace), just(Token::VRBrace)).map(|entries| (entries, true)),
            entries.delimited_by(just(Token::LBrace), just(Token::RBrace)).map(|entries| (entries, false)),
        )))
        .validate(|((name, params, supers), (entries, laid_out)), e, emitter| {
            let mut span = span_of(e.span());
            // (a block that is laid out is closed where what follows it
            // starts, which is after the lines between)
            if let (true, Some(last)) = (laid_out, entries.last()) {
                span.end = last.span.end;
            }
            let supers: Vec<(Ident, LTerm)> =
                supers.into_iter().enumerate().map(|(i, c)| (Spanned::new(format!("#super{i}"), c.span), c)).collect();
            let sigs: Vec<(Ident, LTerm)> = entries
                .iter()
                .filter_map(|d| match &d.node {
                    Decl::Sig(x, ty) => Some((x.clone(), ty.clone())),
                    _ => None,
                })
                .collect();
            let defaults: Vec<&LDecl> = entries.iter().filter(|d| matches!(d.node, Decl::Def(..))).collect();
            for d in &defaults {
                if let Decl::Def(x, ..) = &d.node {
                    if !sigs.iter().any(|(m, _)| m.node == x.node) {
                        emitter.emit(Rich::custom(SimpleSpan::from(x.span.range()), format!("{} is no method of {}: a default is for a method it declares", x.node, name.node)));
                    }
                }
            }
            if entries.iter().any(|d| matches!(d.node, Decl::Native(..))) {
                emitter.emit(Rich::custom(e.span(), "a trait's methods are written as signatures, with no @native"));
            }
            trait_parts(name, params, supers, sigs, defaults, span)
        })
        .labelled("trait declaration")
        .boxed()
}

/// A trait's head: its superclasses, then its name applied to its
/// parameters, each `a` or `(a : k)`.
#[allow(clippy::type_complexity)]
fn trait_head(t: LTerm) -> Result<(Ident, Vec<(Ident, Option<LTerm>)>, Vec<LTerm>), String> {
    let mut supers = Vec::new();
    let mut t = t;
    while let Term::Pi(None, Icit::Auto, None, dom, cod) = t.node {
        supers.push(*dom);
        t = *cod;
    }
    let mut params = Vec::new();
    let mut head = t;
    loop {
        match head.node {
            Term::App(f, a) => {
                let param = match a.node {
                    Term::Var(x) if x.node.starts_with(|c: char| c.is_ascii_lowercase()) => (x, None),
                    Term::Ann(x, k) => match x.node {
                        Term::Var(x) => (x, Some(*k)),
                        _ => return Err("a trait's parameter is a name, `a` or `(a : k)`".into()),
                    },
                    _ => return Err("a trait's parameter is a name, `a` or `(a : k)`".into()),
                };
                params.push(param);
                head = *f;
            }
            Term::Var(name) if name.node.starts_with(|c: char| c.is_ascii_uppercase()) && !name.node.contains('.') => {
                params.reverse();
                return Ok((name, params, supers));
            }
            _ => return Err("a trait is declared as `trait Name params where`, its superclasses first, `C a =>`".into()),
        }
    }
}

/// A trait's record, its methods and its defaults: see [`trait_decl`].
/// Its superclasses are fields of the record too, before its methods.
fn trait_parts(
    name: Ident,
    params: Vec<(Ident, Option<LTerm>)>,
    supers: Vec<(Ident, LTerm)>,
    sigs: Vec<(Ident, LTerm)>,
    defaults: Vec<&LDecl>,
    span: Span,
) -> (LData, Vec<LDecl>) {
    let at = |t: Term| Spanned::new(t, span);
    let var = |x: &str| at(Term::Var(Spanned::new(x.to_string(), span)));
    let app = |f: LTerm, a: LTerm| at(Term::App(Box::new(f), Box::new(a)));
    let whole = params.iter().fold(var(&name.node), |acc, (p, _)| app(acc, var(&p.node)));
    let fields: Vec<(Ident, LTerm)> = supers.iter().cloned().chain(sigs.iter().cloned()).collect();
    let (mut data, mut decls) = record_parts(name.clone(), params.clone(), fields, span);
    data.node.is_trait = true;
    // `{a : Type} -> {auto self : Describe a} -> ..`: the trait's parameters,
    // then the record found for them
    let under = |ty: &LTerm| {
        let found = at(Term::Pi(Some(Spanned::new("self".into(), span)), Icit::Auto, None, Box::new(whole.clone()), Box::new(ty.clone())));
        params.iter().rev().fold(found, |acc, (p, k)| {
            let kind = k.clone().unwrap_or_else(|| at(Term::Type));
            at(Term::Pi(Some(p.clone()), Icit::Implicit, None, Box::new(kind), Box::new(acc)))
        })
    };
    // An associated type, a field that is a type (`Elem : Type`): nothing in
    // its type says which instance it is of, so its accessor takes the
    // trait's parameters, `Elem c`, and the other methods' types read it off
    // the instance they are of, `Container.Elem self`.
    let associated: Vec<&Ident> = sigs.iter().filter(|(_, ty)| ends_in_type(ty)).map(|(m, _)| m).collect();
    let read_off = |ty: &LTerm| {
        associated.iter().fold(ty.clone(), |ty, g| {
            idyllic_ast::substitute(&ty, &g.node, &app(var(&format!("{}.{}", name.node, g.node)), var("self")))
        })
    };
    for (m, ty) in &sigs {
        let projection = format!("{}.{}", name.node, m.node);
        let body = app(var(&projection), var("self"));
        if associated.iter().any(|g| g.node == m.node) {
            // `(c : Type) -> {auto self : Container c} -> Type`, and
            // `Elem c @{self} = Container.Elem self`
            // (the parameters only say which instance: erased, as a linear
            // module would otherwise have them used once)
            let found = at(Term::Pi(Some(Spanned::new("self".into(), span)), Icit::Auto, None, Box::new(whole.clone()), Box::new(read_off(ty))));
            let sig = params.iter().rev().fold(found, |acc, (p, k)| {
                let kind = k.clone().unwrap_or_else(|| at(Term::Type));
                let erased = GradeAnn { subject: Box::new(at(Term::Lit(Lit::Int(0)))), in_type: None };
                at(Term::Pi(Some(p.clone()), Icit::Explicit, Some(erased), Box::new(kind), Box::new(acc)))
            });
            decls.push(Spanned::new(Decl::Sig(m.clone(), sig), m.span));
            let bind = |x: &str| Spanned::new(Pat::Bind(Param { name: Spanned::new(x.to_string(), span), unbox: false, grade: None, ty: None }), span);
            let mut pats: Vec<LPat> = params.iter().map(|(p, _)| bind(&p.node)).collect();
            pats.push(Spanned::new(Pat::Implicit(Icit::Auto, Box::new(bind("self"))), span));
            decls.push(Spanned::new(Decl::Def(m.clone(), pats, None, Rhs::Plain(body)), m.span));
            continue;
        }
        decls.push(Spanned::new(Decl::Sig(m.clone(), under(&read_off(ty))), m.span));
        decls.push(Spanned::new(Decl::Def(m.clone(), Vec::new(), None, Rhs::Plain(body)), m.span));
    }
    for (m, ty) in &sigs {
        let equations: Vec<&LDecl> = defaults.iter().copied().filter(|d| matches!(&d.node, Decl::Def(x, ..) if x.node == m.node)).collect();
        if equations.is_empty() {
            continue;
        }
        let default = Spanned::new(format!("{}.#{}", name.node, m.node), m.span);
        decls.push(Spanned::new(Decl::Sig(default.clone(), under(&read_off(ty))), m.span));
        for eq in equations {
            if let Decl::Def(_, pats, ty, rhs) = &eq.node {
                decls.push(Spanned::new(Decl::Def(default.clone(), pats.clone(), ty.clone(), rhs.clone()), eq.span));
            }
        }
        // a function, past its implicit binders: `.. -> ..`
        let mut t = ty;
        while let Term::Pi(_, Icit::Implicit | Icit::Auto, _, _, cod) = &t.node {
            t = cod;
        }
        let function = matches!(t.node, Term::Pi(_, Icit::Explicit, ..));
        data.node.defaults.push((m.clone(), default.node, function));
    }
    (data, decls)
}

/// Whether a field's type is a universe, or a function to one: a type the
/// field is, `Elem : Type`, or a type constructor, `F : Type -> Type`.
fn ends_in_type(t: &LTerm) -> bool {
    match &t.node {
        Term::Pi(_, _, _, _, cod) => ends_in_type(cod),
        Term::Type => true,
        Term::App(f, _) => matches!(f.node, Term::Type),
        _ => false,
    }
}

/// Whether a field's type binds a type, at any depth of its arrows: `{a :
/// Type} -> Visitor a -> a`, or `(f : {a : Type} -> a -> a) -> Int`, whose
/// argument does. A function type is as large as its domain and its
/// codomain, and one over `Type`, a type itself or a type constructor, lives
/// in `Type 1`.
fn quantifies_over_type(t: &LTerm) -> bool {
    match &t.node {
        Term::Pi(_, _, _, dom, cod) => ends_in_type(dom) || quantifies_over_type(dom) || quantifies_over_type(cod),
        // (`a -> b ! e`, and a type that may be used so many times, `a [r]`)
        Term::Eff(ty, _) => quantifies_over_type(ty),
        Term::App(f, r) if matches!(r.node, Term::BoxIntro(_)) => quantifies_over_type(f),
        _ => false,
    }
}

/// `instance Describe Int where` and a block of its methods' equations, or
/// with what it needs first, `instance Describe a => Describe (List a)
/// where`; or named, `instance loud : Describe Int where`, which only being
/// given by hand uses. A definition of the record whose type the head is:
/// each method, its equations as one lambda; what it leaves out, the
/// trait's default.
fn instance<'t, I>(term: impl Parser<'t, I, LTerm, Extra<'t>> + Clone + 't) -> Boxed<'t, 't, I, Item, Extra<'t>>
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    let semi = just(Token::VSemi).or(just(Token::Semi));
    let entries = semi
        .clone()
        .repeated()
        .ignore_then(decl(term.clone()).separated_by(semi.clone()).allow_trailing().collect::<Vec<LDecl>>());
    soft(Soft::Instance)
        .ignore_then(lower().then_ignore(just(Token::Colon)).or_not())
        .then(term)
        .then_ignore(just(Token::Where))
        .then(choice((
            entries.clone().delimited_by(just(Token::VLBrace), just(Token::VRBrace)),
            entries.delimited_by(just(Token::LBrace), just(Token::RBrace)),
        )))
        .validate(|((name, head), entries), e, emitter| {
            // (it ends with its last entry, not where its block is closed,
            // which is the next thing written)
            let whole = span_of(e.span());
            let span = entries.last().map_or(whole, |d: &LDecl| Span::new(whole.start, d.span.end));
            match instance_parts(name, head, entries, span) {
                Ok(item) => item,
                Err((at, why)) => {
                    emitter.emit(Rich::custom(SimpleSpan::from(at.range()), why));
                    Item::Instance(Vec::new(), Spanned::new("_".into(), span), true)
                }
            }
        })
        .labelled("instance declaration")
        .boxed()
}

/// An instance's definition: see [`instance`].
fn instance_parts(name: Option<Ident>, head: LTerm, entries: Vec<LDecl>, span: Span) -> Result<Item, (Span, String)> {
    let at = |t: Term| Spanned::new(t, span);
    // the trait: what the head comes to, past what it needs, applied
    let mut result = &head;
    while let Term::Pi(_, Icit::Auto, _, _, cod) = &result.node {
        result = cod;
    }
    let mut trait_name = result;
    let mut args = Vec::new();
    while let Term::App(f, a) = &trait_name.node {
        args.push((**a).clone());
        trait_name = f;
    }
    args.reverse();
    let Term::Var(trait_name) = &trait_name.node else {
        return Err((head.span, "an instance is of a trait applied to its arguments, as `Describe Int`".into()));
    };
    let named = name.is_some();
    let name = name.unwrap_or_else(|| Spanned::new(format!("#instance@{}", in_file(span.start)), head.span));
    // each method's equations, in the order the first of each comes
    let mut methods: Vec<(Ident, Vec<(Vec<LPat>, Rhs)>)> = Vec::new();
    for d in entries {
        match d.node {
            Decl::Def(m, pats, _, rhs) => match methods.iter_mut().find(|(x, _)| x.node == m.node) {
                Some((_, eqs)) => eqs.push((pats, rhs)),
                None => methods.push((m, vec![(pats, rhs)])),
            },
            Decl::Sig(x, _) | Decl::Native(x, _) => {
                return Err((x.span, "an instance's methods are given by equations; their types are the trait's".into()));
            }
        }
    }
    let mut fields = Vec::new();
    for (m, eqs) in methods {
        let arity = eqs[0].0.len();
        if eqs.iter().any(|(ps, _)| ps.len() != arity) {
            return Err((m.span, format!("the equations of {} have different numbers of arguments", m.node)));
        }
        fields.push((m, equations(eqs, arity, span)));
    }
    let body = at(Term::RecordOf(trait_name.clone(), args, fields, name.clone()));
    let decls = vec![
        Spanned::new(Decl::Sig(name.clone(), head), span),
        Spanned::new(Decl::Def(name.clone(), Vec::new(), None, Rhs::Plain(body)), span),
    ];
    Ok(Item::Instance(decls, name, named))
}

/// Equations of `arity` patterns each as one term: a function by matching,
/// as a definition's equations are (`Term::Equations`), or with none, the
/// one equation's right-hand side.
fn equations(eqs: Vec<(Vec<LPat>, Rhs)>, arity: usize, span: Span) -> LTerm {
    let at = |t: Term| Spanned::new(t, span);
    if arity == 0 {
        // (one equation; a guarded one as a `case` on `()`)
        let (_, rhs) = eqs.into_iter().next().expect("an equation");
        return match rhs {
            Rhs::Plain(e) => e,
            rhs => at(Term::Case(Box::new(at(Term::Lit(Lit::Unit))), vec![Alt { pat: Spanned::new(Pat::Lit(Lit::Unit), span), rhs }])),
        };
    }
    at(Term::Equations(eqs))
}

/// A record's data type and its projections: see [`record`].
fn record_parts(name: Ident, params: Vec<(Ident, Option<LTerm>)>, fields: Vec<(Ident, LTerm)>, span: Span) -> (LData, Vec<LDecl>) {
    let at = |t: Term| Spanned::new(t, span);
    let var = |x: &str| at(Term::Var(Spanned::new(x.to_string(), span)));
    let app = |f: LTerm, a: LTerm| at(Term::App(Box::new(f), Box::new(a)));
    // `Point a b`, the type
    let whole = params.iter().fold(var(&name.node), |acc, (p, _)| app(acc, var(&p.node)));
    // the constructor: a field each, in order, which later ones may mention
    let ctor_ty = fields.iter().rev().fold(whole.clone(), |acc, (f, ty)| {
        at(Term::Pi(Some(f.clone()), Icit::Explicit, None, Box::new(ty.clone()), Box::new(acc)))
    });
    // one with a field that is a type (a trait's associated type), or that
    // binds one (`walk : {a : Type} -> Visitor a -> a`), lives in `Type 1`
    let large = fields.iter().any(|(_, ty)| ends_in_type(ty) || quantifies_over_type(ty));
    let data = Spanned::new(
        Data {
            name: name.clone(),
            params,
            kind: large.then(|| app(at(Term::Type), at(Term::Lit(Lit::Int(1))))),
            ctors: vec![(name.clone(), Ctor::Sig(ctor_ty))],
            seq: None,
            visibility: Visibility::Private,
            fields: Some(fields.iter().map(|(f, _)| f.clone()).collect()),
            defaults: Vec::new(),
            is_trait: false,
            codata: false,
            attrs: Vec::new(),
            ctor_attrs: Vec::new(),
            derives: Vec::new(),
        },
        span,
    );
    let r = "self";
    let droppable = GradeAnn {
        subject: Box::new(at(Term::Range(Box::new(at(Term::Lit(Lit::Int(0)))), Box::new(at(Term::Lit(Lit::Int(1))))))),
        in_type: None,
    };
    let mut decls = Vec::new();
    for (i, (f, ty)) in fields.iter().enumerate() {
        let projection = format!("{}.{}", name.node, f.node);
        // where its field is: a field's projection is listed, and reported,
        // as declared there
        let span = f.span;
        let at = |t: Term| Spanned::new(t, span);
        // the earlier fields, as read off `r`
        let ty = fields[..i]
            .iter()
            .fold(ty.clone(), |ty, (g, _)| idyllic_ast::substitute(&ty, &g.node, &app(var(&format!("{}.{}", name.node, g.node)), var(r))));
        let sig = at(Term::Pi(
            Some(Spanned::new(r.to_string(), span)),
            Icit::Explicit,
            Some(droppable.clone()),
            Box::new(whole.clone()),
            Box::new(ty),
        ));
        decls.push(Spanned::new(Decl::Sig(Spanned::new(projection.clone(), span), sig), span));
        let pats = fields
            .iter()
            .enumerate()
            .map(|(j, (g, _))| {
                let p = if j == i { Pat::Bind(Param { name: g.clone(), unbox: false, grade: None, ty: None }) } else { Pat::Wild };
                Spanned::new(p, span)
            })
            .collect();
        let pattern = Spanned::new(Pat::Con(name.clone(), pats), span);
        decls.push(Spanned::new(
            Decl::Def(Spanned::new(projection, span), vec![pattern], None, Rhs::Plain(var(&f.node))),
            span,
        ));
    }
    (data, decls)
}

/// An attribute the compiler does not read, `@skip` or `@token("+")`: kept, on
/// a data type and its constructors, for a derive to read (docs/ELAB.md).
fn other_attribute<'t, I>() -> impl Parser<'t, I, LAttr, Extra<'t>> + Clone
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    let args = literal().separated_by(just(Token::Comma)).collect::<Vec<Lit>>().delimited_by(just(Token::LParen), just(Token::RParen));
    // (`@cfg` is never one: a malformed one is reported as a `@cfg`)
    just(Token::At)
        .ignore_then(lower().filter(|x: &Ident| x.node != "cfg"))
        .then(args.or_not())
        .map_with(|(name, args), e| Spanned::new(Attr { name, args: args.unwrap_or_default() }, span_of(e.span())))
        .labelled("attribute")
}

/// `@seq(nil = Nil, cons = (::))`, in front of a data type: what a sequence
/// literal of the type is built with.
fn seq_attribute<'t, I>() -> impl Parser<'t, I, SeqCtors, Extra<'t>> + Clone
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    let name = choice((
        select! { Token::UpperIdent(s) = e => Spanned::new(s, span_of(e.span())) },
        constructor().delimited_by(just(Token::LParen), just(Token::RParen)),
    ));
    let nil = word("nil").ignore_then(just(Token::Eq)).ignore_then(name.clone());
    let cons = word("cons").ignore_then(just(Token::Eq)).ignore_then(name);
    just(Token::At)
        .ignore_then(word("seq"))
        .ignore_then(
            nil.then_ignore(just(Token::Comma))
                .then(cons)
                .delimited_by(just(Token::LParen), just(Token::RParen)),
        )
        .map(|(nil, cons)| SeqCtors { nil, cons })
        .labelled("@seq attribute")
}

/// `@cfg(condition)`: see [`cfg`].
fn cfg_attr<'t, I>() -> impl Parser<'t, I, cfg::CfgAttr, Extra<'t>> + Clone
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    enum Tail {
        Value(Spanned<String>),
        Args(Vec<cfg::Cond>),
    }
    let name = select! {
        Token::LowerIdent(s) = e => Spanned::new(s, span_of(e.span())),
        Token::UpperIdent(s) = e => Spanned::new(s, span_of(e.span())),
    }
    .labelled("condition");
    let cond = recursive(|cond| {
        let value = select! { Token::Str(s) = e => Spanned::new(s, span_of(e.span())) }.labelled("string");
        let args = cond.separated_by(just(Token::Comma)).collect::<Vec<cfg::Cond>>().delimited_by(just(Token::LParen), just(Token::RParen));
        name
            .then(choice((just(Token::Eq).ignore_then(value).map(Tail::Value), args.map(Tail::Args))).or_not())
            .map(|(name, tail)| match tail {
                None => cfg::Cond::Word(name),
                Some(Tail::Value(v)) => cfg::Cond::Value(name, v),
                Some(Tail::Args(args)) => cfg::Cond::Call(name, args),
            })
    });
    attribute_word("cfg")
        .ignore_then(
            cond.separated_by(just(Token::Comma))
                .at_least(1)
                .collect::<Vec<cfg::Cond>>()
                .delimited_by(just(Token::LParen), just(Token::RParen)),
        )
        .map_with(|conds, e| cfg::CfgAttr { conds, span: span_of(e.span()) })
        .labelled("@cfg attribute")
}

/// `@cfg(..)`s before a part of a declaration (a field, a constructor, an
/// operation), each on a line of its own or on the part's line.
fn cfg_attrs<'t, I>() -> impl Parser<'t, I, Vec<cfg::CfgAttr>, Extra<'t>> + Clone
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    cfg_attr().then_ignore(just(Token::VSemi).or(just(Token::Semi)).or_not()).repeated().collect()
}

/// A constructor's attributes, in any order, each on a line of its own or
/// on the constructor's: its `@cfg`s, and the others, for a derive to read.
fn ctor_attrs<'t, I>() -> impl Parser<'t, I, (Vec<cfg::CfgAttr>, Vec<LAttr>), Extra<'t>> + Clone
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    choice((cfg_attr().map(Ok), other_attribute().map(Err)))
        .then_ignore(just(Token::VSemi).or(just(Token::Semi)).or_not())
        .repeated()
        .collect::<Vec<Result<cfg::CfgAttr, LAttr>>>()
        .map(|attrs| {
            let (mut cfgs, mut others) = (Vec::new(), Vec::new());
            for a in attrs {
                match a {
                    Ok(c) => cfgs.push(c),
                    Err(a) => others.push(a),
                }
            }
            (cfgs, others)
        })
}

/// `@pub`, `@pub(pkg)`, `@pub(super)`.
fn visibility<'t, I>() -> impl Parser<'t, I, Visibility, Extra<'t>> + Clone
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    let narrowed = choice((word("pkg").to(Visibility::Package), word("super").to(Visibility::Super)))
        .delimited_by(just(Token::LParen), just(Token::RParen));
    just(Token::At)
        .ignore_then(word("pub"))
        .ignore_then(narrowed.or_not())
        .map(|v| v.unwrap_or(Visibility::Public))
        .labelled("visibility")
}

/// A dotted path, `App.Syntax` or `Nat`, a segment each.
fn path<'t, I>() -> impl Parser<'t, I, Vec<Ident>, Extra<'t>> + Clone
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    select! {
        Token::UpperIdent(s) = e => vec![Spanned::new(s, span_of(e.span()))],
        Token::QualUpper(s) = e => segments(&s, span_of(e.span())),
    }
    .labelled("module or type")
}

/// The segments of a qualified name, each with its own span.
fn segments(dotted: &str, span: Span) -> Vec<Ident> {
    let mut at = span.start;
    dotted
        .split('.')
        .map(|seg| {
            let ident = Spanned::new(seg.to_string(), Span::new(at, at + seg.len()));
            at += seg.len() + 1;
            ident
        })
        .collect()
}

/// `use App.Math`, `use App.Math as M`, `use App.Math (double, Expr)`,
/// `use Nat.*`.
fn use_item<'t, I>() -> impl Parser<'t, I, Spanned<Use>, Extra<'t>> + Clone
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    let glob = select! { Token::OpIdent(s) if s == ".*" => () };
    let upper = select! { Token::UpperIdent(s) = e => Spanned::new(s, span_of(e.span())) };
    let alias = soft(Soft::As).ignore_then(upper);
    let name = choice((
        lower(),
        upper,
        choice((operator_name(), constructor())).delimited_by(just(Token::LParen), just(Token::RParen)),
    ));
    let names = name
        .separated_by(just(Token::Comma))
        .at_least(1)
        .collect::<Vec<Ident>>()
        .delimited_by(just(Token::LParen), just(Token::RParen));
    just(Token::Use)
        .ignore_then(path())
        .then(glob.or_not().map(|g| g.is_some()))
        .then(alias.or_not())
        .then(names.or_not())
        .validate(|(((path, glob), alias), names), e, emitter| {
            if glob && (alias.is_some() || names.is_some()) {
                emitter.emit(Rich::custom(e.span(), "use M.* brings everything in M; it takes no names and no alias"));
            }
            Spanned::new(Use { public: false, path, glob, alias, names }, span_of(e.span()))
        })
        .labelled("use")
}

/// A sequence literal, `#[a, b]`, or an array literal, `#[a; b]`, of terms
/// or of patterns: its elements, and whether it is an array.  An array's
/// last `;` may end it (`#[x;]`), and `#[;]` is the empty array.
fn seq_items<'t, I, T>(
    item: impl Parser<'t, I, T, Extra<'t>> + Clone + 't,
) -> impl Parser<'t, I, (Vec<T>, bool), Extra<'t>> + Clone
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
    T: 't,
{
    let sep = just(Token::Comma).to(false).or(just(Token::Semi).to(true));
    just(Token::Hash)
        .ignore_then(
            item.clone()
                .or_not()
                .then(sep.then(item.or_not()).repeated().collect::<Vec<_>>())
                .delimited_by(just(Token::LBracket), just(Token::RBracket)),
        )
        // (reported, but parsed all the same: backtracking out of the literal
        // would lose the message)
        .validate(|(first, rest), e, emitter| {
            let array = rest.iter().any(|(semi, _)| *semi);
            let n = rest.len();
            if array {
                let empty = first.is_none() && n == 1 && rest[0].1.is_none();
                // every element there, but for a last `;` with nothing after
                let filled = first.is_some()
                    && rest.iter().enumerate().all(|(i, (_, item))| item.is_some() || i + 1 == n);
                if rest.iter().any(|(semi, _)| !*semi) {
                    emitter.emit(Rich::custom(e.span(), "an array's elements are separated by ;, a sequence's by ,"));
                } else if !empty && !filled {
                    emitter.emit(Rich::custom(e.span(), "an array's elements are separated by single semicolons"));
                }
            } else if first.is_none() && !rest.is_empty() || rest.iter().any(|(_, item)| item.is_none()) {
                emitter.emit(Rich::custom(e.span(), "a sequence's elements are separated by single commas"));
            }
            let items = first.into_iter().chain(rest.into_iter().filter_map(|(_, item)| item)).collect();
            (items, array)
        })
}

/// A name a binder can have: a lower-case one, or `_` for none.
fn binder_name<'t, I>() -> impl Parser<'t, I, Ident, Extra<'t>> + Clone
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    let wild = just(Token::Underscore).map_with(|_, e| Spanned::new("_".to_string(), span_of(e.span())));
    lower().or(wild)
}

/// A parameter of a handler's clause: a name, `_`, or names annotated as a
/// lambda's binder's are, `(x : [0] a)`, each its own parameter.
fn clause_param<'t, I>(
    term: impl Parser<'t, I, LTerm, Extra<'t>> + Clone + 't,
) -> Boxed<'t, 't, I, Vec<LParam>, Extra<'t>>
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    choice((
        binder_name().map(|name| {
            let span = name.span;
            vec![Spanned::new(Param { name, unbox: false, grade: None, ty: None }, span)]
        }),
        binder_name()
            .repeated()
            .at_least(1)
            .collect::<Vec<Ident>>()
            .then(annotation(term))
            .delimited_by(just(Token::LParen), just(Token::RParen))
            .map_with(|(names, (grade, ty)), e| params(names, grade, Some(ty), span_of(e.span()))),
    ))
    .labelled("binder")
    .boxed()
}

/// `effect State (s : Type) where get : () -> s; put : s -> ()`.  The
/// operations come in a layout block, as a `data`'s constructors do.
///
/// Or `effect App = {Log, Ask}`, a name for a row.  That is a definition like
/// any other, of a term of type `Effect`, with parameters taken as an
/// effect's are: `effect St s = {State s, Div}` is
///
/// ```text
/// St : (s : Type) -> Effect
/// St s = {State s, Div}
/// ```
fn effect<'t, I>(term: impl Parser<'t, I, LTerm, Extra<'t>> + Clone + 't) -> Boxed<'t, 't, I, Item, Extra<'t>>
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    let upper = select! { Token::UpperIdent(s) = e => Spanned::new(s, span_of(e.span())) };
    let param = choice((
        lower().map(|x| (x, None)),
        lower()
            .then_ignore(just(Token::Colon))
            .then(term.clone())
            .delimited_by(just(Token::LParen), just(Token::RParen))
            .map(|(x, kind)| (x, Some(kind))),
    ));
    let semi = just(Token::VSemi).or(just(Token::Semi));
    let many = attribute_word("many").labelled("@many");
    // (an operation whose `@cfg` does not hold is not one)
    let op = cfg_attrs()
        .then(many.or_not())
        .then(lower())
        .then_ignore(just(Token::Colon))
        .then(term.clone())
        .map(|(((cfgs, many), name), ty)| cfg_holds(&cfgs).then_some(OpSig { name, ty, many: many.is_some() }));
    let ops = semi
        .clone()
        .repeated()
        .ignore_then(op.separated_by(semi).allow_trailing().collect::<Vec<_>>())
        .map(|ops| ops.into_iter().flatten().collect::<Vec<_>>());
    let block = choice((
        ops.clone().delimited_by(just(Token::LBrace), just(Token::RBrace)),
        ops.delimited_by(just(Token::VLBrace), just(Token::VRBrace)),
    ));
    let declared = just(Token::Where).ignore_then(block).map(Ok);
    let alias = just(Token::Eq).ignore_then(row(term)).map(Err);
    just(Token::Effect)
        .ignore_then(upper)
        .then(param.repeated().collect::<Vec<_>>())
        .then(declared.or(alias))
        .map_with(|((name, params), body), e| {
            let span = span_of(e.span());
            let row = match body {
                Ok(ops) => {
                    let visibility = Visibility::Private;
                    return Item::Effect(Spanned::new(EffectDecl { name, params, ops, visibility }, span));
                }
                Err(row) => row,
            };
            // a definition whose type is worked out from it: each parameter,
            // used as often as the row mentions it (`[]`), and then the row,
            // whose kind is `Effect`, or `Effect []` if it has an operation
            // declared `@many`
            let any = |at: Span| {
                let zero = Spanned::new(Term::Lit(Lit::Int(0)), at);
                let any = Term::Range(Box::new(zero), Box::new(Spanned::new(Term::Inf, at)));
                GradeAnn { subject: Box::new(Spanned::new(any, at)), in_type: None }
            };
            let body = params.into_iter().rev().fold(row, |acc, (x, kind)| {
                let at = x.span;
                let kind = kind.unwrap_or_else(|| Spanned::new(Term::Type, at));
                let param = Param { name: x, unbox: false, grade: Some(any(at)), ty: Some(kind) };
                Spanned::new(Term::Lam(Box::new(Spanned::new(param, at)), Box::new(acc)), span)
            });
            Item::Decl(Spanned::new(Decl::Def(name, Vec::new(), None, Rhs::Plain(body)), span))
        })
        .labelled("effect declaration")
        .boxed()
}

fn lower<'t, I>() -> impl Parser<'t, I, Ident, Extra<'t>> + Clone
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    select! { Token::LowerIdent(s) = e => Spanned::new(s, span_of(e.span())) }.labelled("identifier")
}

/// Several names sharing one annotation, `(x y : [2] a)`: each becomes its
/// own parameter, all carrying the span of the whole group so a Pi built
/// from one reads as `(x : a) -> b` rather than starting mid-token.
fn params(names: Vec<Ident>, grade: Option<GradeAnn>, ty: Option<LTerm>, span: Span) -> Vec<LParam> {
    names
        .into_iter()
        .map(|name| Spanned::new(Param { name, unbox: false, grade: grade.clone(), ty: ty.clone() }, span))
        .collect()
}

/// The inside of a parenthesised binder after its names: `: grades? type`.
fn annotation<'t, I>(
    term: impl Parser<'t, I, LTerm, Extra<'t>> + Clone + 't,
) -> impl Parser<'t, I, (Option<GradeAnn>, LTerm), Extra<'t>> + Clone
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    let grades = choice((
        // `[]`, any number of uses; as an atom it already means `[0..∞]`
        just(Token::LBracket).then(just(Token::RBracket)).map_with(|_, e| {
            let span = span_of(e.span());
            let zero = Spanned::new(Term::Lit(Lit::Int(0)), span);
            let any = Term::Range(Box::new(zero), Box::new(Spanned::new(Term::Inf, span)));
            GradeAnn { subject: Box::new(Spanned::new(any, span)), in_type: None }
        }),
        term.clone()
            .delimited_by(just(Token::LBracket), just(Token::RBracket))
            .map(|subject| GradeAnn { subject: Box::new(subject), in_type: None }),
        term.clone()
            .then_ignore(just(Token::Comma))
            .then(term.clone())
            .delimited_by(just(Token::LParen), just(Token::RParen))
            .map(|(subject, in_type)| GradeAnn { subject: Box::new(subject), in_type: Some(Box::new(in_type)) }),
    ));
    // With grades, or failing that without: `(x : (f y) a)` and
    // `(f : (a, b) -> c)`, types that merely start with a parenthesis (or a
    // tuple), still parse. A tuple applied to something is never a type, so
    // `(x : (s, r) a)` is always the grades.
    let graded = grades.then(term.clone()).map(|(g, t)| (Some(g), t));
    just(Token::Colon).ignore_then(graded.or(term.map(|t| (None, t))))
}

/// A lambda's binder; a parenthesised group yields one parameter per name.
/// `_` is a binder nothing can refer to.
fn binder<'t, I>(
    term: impl Parser<'t, I, LTerm, Extra<'t>> + Clone + 't,
) -> Boxed<'t, 't, I, Vec<LParam>, Extra<'t>>
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    let wild = just(Token::Underscore).map_with(|_, e| Spanned::new("_".to_string(), span_of(e.span())));
    choice((
        lower().or(wild).map(|name| {
            let span = name.span;
            vec![Spanned::new(Param { name, unbox: false, grade: None, ty: None }, span)]
        }),
        lower()
            .delimited_by(just(Token::LBracket), just(Token::RBracket))
            .map_with(|name, e| {
                vec![Spanned::new(Param { name, unbox: true, grade: None, ty: None }, span_of(e.span()))]
            }),
        // `()`: a binder of type `()`, which nothing refers to, as an
        // equation's `()` pattern is
        just(Token::LParen).then(just(Token::RParen)).map_with(|_, e| {
            let span = span_of(e.span());
            let unit = Spanned::new(Term::Lit(Lit::Unit), span);
            let name = Spanned::new("_".to_string(), span);
            vec![Spanned::new(Param { name, unbox: false, grade: None, ty: Some(unit) }, span)]
        }),
        binder_name()
            .repeated()
            .at_least(1)
            .collect::<Vec<Ident>>()
            .then(annotation(term).or_not())
            .delimited_by(just(Token::LParen), just(Token::RParen))
            .map_with(|(names, ann), e| {
                let (grade, ty) = ann.map_or((None, None), |(g, ty)| (g, Some(ty)));
                params(names, grade, ty, span_of(e.span()))
            }),
    ))
    .labelled("binder")
    .boxed()
}

/// A lambda's binder, or `{x}` or `@{x}`, naming its next implicit or auto
/// argument: each as a pattern, a parameter's being `Pat::Bind`.
fn lambda_binder<'t, I>(
    term: impl Parser<'t, I, LTerm, Extra<'t>> + Clone + 't,
) -> Boxed<'t, 't, I, Vec<LPat>, Extra<'t>>
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    let named = |icit: Icit| {
        move |name: Ident, span: Span| {
            let param = Spanned::new(Pat::Bind(Param { name, unbox: false, grade: None, ty: None }), span);
            vec![Spanned::new(Pat::Implicit(icit, Box::new(param)), span)]
        }
    };
    choice((
        binder(term.clone()).map(|ps| ps.into_iter().map(|p| p.map(Pat::Bind)).collect()),
        lower()
            .delimited_by(just(Token::LBrace), just(Token::RBrace))
            .map_with(move |x, e| named(Icit::Implicit)(x, span_of(e.span()))),
        just(Token::At)
            .ignore_then(lower().delimited_by(just(Token::LBrace), just(Token::RBrace)))
            .map_with(move |x, e| named(Icit::Auto)(x, span_of(e.span()))),
        // (where it starts, the `(`, what it is matched through is named by)
        bound_pattern(term).map_with(|p, e| vec![Spanned::new(p.node, span_of(e.span()))]),
    ))
    .boxed()
}

/// A pattern that a lambda's binder or a `let`'s line may be, beside a
/// name: one in parentheses, `(a, b)`, `((a, b), c)`, `(Pair x _)`, or a
/// record's, `Point { x, y }`. Any pattern may be written so; one that
/// can fail to match, `(Just x)`, is the checker's to refuse, as a `case`
/// that does not cover every value is.
fn bound_pattern<'t, I>(
    term: impl Parser<'t, I, LTerm, Extra<'t>> + Clone + 't,
) -> Boxed<'t, 't, I, LPat, Extra<'t>>
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    let upper = select! { Token::UpperIdent(_) => (), Token::QualUpper(_) => () };
    let starts = just(Token::LParen).ignored().or(upper.then(just(Token::LBrace)).ignored());
    starts.rewind().ignore_then(apattern(term)).boxed()
}

/// The name a pattern bound by a lambda or a `let` is matched through:
/// one no program can write, from where the pattern is.
fn matched_name(at: Span) -> Ident {
    Spanned::new(format!("#match@{}", in_file(at.start)), at)
}

/// A lambda's patterns and its body: a parameter for each, and a pattern
/// that is not a name matched by a `case` on its parameter, `\(a, b) -> e`
/// being `\p -> case p of (a, b) -> e`.
fn lambda_of(pats: Vec<LPat>, body: LTerm, span: Span) -> LTerm {
    pats.into_iter().rev().fold(body, |acc, p| {
        let at = p.span;
        let param = match p.node {
            Pat::Bind(param) => param,
            other => {
                let x = matched_name(at);
                let scrutinee = Spanned::new(Term::Var(x.clone()), at);
                let alt = Alt { pat: Spanned::new(other, at), rhs: Rhs::Plain(acc) };
                let matched = Spanned::new(Term::Case(Box::new(scrutinee), vec![alt]), span);
                return Spanned::new(Term::Lam(Box::new(Spanned::new(Param { name: x, unbox: false, grade: None, ty: None }, at)), Box::new(matched)), span);
            }
        };
        Spanned::new(Term::Lam(Box::new(Spanned::new(param, at)), Box::new(acc)), span)
    })
}

/// A line of a `let` block or a `where` clause: a declaration, whether
/// `@terminating` is on it, and the `@cfg`s on it; or a pattern bound to
/// what a term is, `(a, b) = e`.
#[derive(Clone)]
enum Line {
    Decl(LDecl, bool, Vec<cfg::CfgAttr>),
    Bind(LPat, LTerm, Span),
}

/// A line of a `let` block or a `where` clause, with the attributes written
/// in front of it, each on a line of its own or before it on its line: the
/// `attribute`s a top-level item may have, of which a local definition may
/// have `@terminating`, `@cfg` and `@allow` (see [`local_attributed`]).
fn local_line<'t, I>(
    term: impl Parser<'t, I, LTerm, Extra<'t>> + Clone + 't,
    decl: impl Parser<'t, I, LDecl, Extra<'t>> + Clone + 't,
) -> Boxed<'t, 't, I, Line, Extra<'t>>
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    attribute()
        .repeated()
        .collect::<Vec<_>>()
        .then(bound_line(term).or(decl.map(|d| Line::Decl(d, false, Vec::new()))))
        .validate(|(attrs, line), _, emitter| match local_attributed(attrs, line) {
            Ok(line) => line,
            Err((at, why, line)) => {
                emitter.emit(Rich::custom(SimpleSpan::from(at.range()), why));
                line
            }
        })
        .boxed()
}

/// A local definition with the attributes on it: `@terminating` on its
/// signature, which vouches for it as it does for a top-level one; `@cfg`
/// on its signature or its first equation, which leaves the definition out
/// where it does not hold (see [`configured`]); and `@allow`, which is
/// `idyll lint`'s. Any other says what is wrong with it, with the line
/// as it is, to go on with.
fn local_attributed(attrs: Vec<(Attribute, Span)>, line: Line) -> Result<Line, (Span, String, Line)> {
    let Some(&(_, first)) = attrs.first() else { return Ok(line) };
    let (d, mut cfgs) = match line {
        Line::Decl(d, _, cfgs) => (d, cfgs),
        Line::Bind(..) => {
            return Err((first, "an attribute goes on a declaration; (a, b) = e binds a pattern".into(), line));
        }
    };
    let mut terminating = None;
    let mut wrong = None;
    for (attr, at) in attrs {
        let top_only = |what: &str| format!("@{what} goes on a top-level declaration: a local definition is seen only where it is bound");
        let why = match attr {
            Attribute::Cfg(c) => {
                cfgs.push(c);
                continue;
            }
            Attribute::Terminating if terminating.is_none() => {
                terminating = Some(at);
                continue;
            }
            Attribute::Terminating => "this attribute is given twice".to_string(),
            // (`idyll lint`'s, read off the source, as at the top level)
            Attribute::Other(a) if a.node.name.node == "allow" => {
                if a.node.args.is_empty() || a.node.args.iter().any(|l| !matches!(l, Lit::Str(_))) {
                    "@allow takes the names of lints, each a string: @allow(\"guards\")".to_string()
                } else {
                    continue;
                }
            }
            Attribute::Other(a) => format!("@{} is not an attribute Idyll knows", a.node.name.node),
            Attribute::Seq(_) => top_only("seq"),
            Attribute::Vis(_) => top_only("pub"),
            Attribute::Native => top_only("native"),
            Attribute::Test => top_only("test"),
            Attribute::Export(_) => top_only("export"),
            Attribute::Extract(_) => top_only("extract"),
            Attribute::Linear => top_only("linear"),
            Attribute::Hint => top_only("hint"),
            Attribute::MatchPattern => top_only("match_pattern"),
            Attribute::Derive(_) => top_only("derive"),
            Attribute::DeriveMacro(_) => top_only("derive_macro"),
        };
        wrong = wrong.or(Some((at, why)));
    }
    if wrong.is_none() && terminating.is_some() && !matches!(d.node, Decl::Sig(..)) {
        wrong = terminating.map(|at| (at, "@terminating goes on a definition's signature, f : a".to_string()));
    }
    let line = Line::Decl(d, terminating.is_some(), cfgs);
    match wrong {
        Some((at, why)) => Err((at, why, line)),
        None => Ok(line),
    }
}

/// A block's lines without those a `@cfg` leaves out, as [`build`] leaves
/// out top-level ones: a `@cfg` is written on a definition's signature, or
/// its first equation, and is the whole definition's.
fn configured(lines: Vec<Line>) -> Vec<Line> {
    let mut left_out: Option<String> = None;
    let mut kept = Vec::with_capacity(lines.len());
    for line in lines {
        let Line::Decl(d, terminating, cfgs) = line else {
            left_out = None;
            kept.push(line);
            continue;
        };
        let name = match &d.node {
            Decl::Sig(x, _) | Decl::Def(x, ..) | Decl::Native(x, _) => x.node.clone(),
        };
        let equation = matches!(d.node, Decl::Def(..));
        if cfgs.is_empty() && equation && left_out.as_deref() == Some(name.as_str()) {
            continue;
        }
        if !cfg_holds(&cfgs) {
            left_out = Some(name);
            continue;
        }
        left_out = None;
        kept.push(Line::Decl(d, terminating, Vec::new()));
    }
    kept
}

/// A pattern bound in a `let` block or a `where` clause: `(a, b) = e`, or
/// with a type, `(a, b) : (Int, Int) = e`, which is `e`'s.
fn bound_line<'t, I>(
    term: impl Parser<'t, I, LTerm, Extra<'t>> + Clone + 't,
) -> Boxed<'t, 't, I, Line, Extra<'t>>
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    bound_pattern(term.clone())
        .then(just(Token::Colon).ignore_then(term.clone()).or_not())
        .then_ignore(just(Token::Eq))
        .then(term)
        .map_with(|((pat, ty), value), e| {
            let span = span_of(e.span());
            let value = match ty {
                None => value,
                Some(ty) => {
                    let at = value.span.merge(ty.span);
                    Spanned::new(Term::Ann(Box::new(value), Box::new(ty)), at)
                }
            };
            Line::Bind(pat, value, span)
        })
        .boxed()
}

/// A `let` block's lines around `body`. Its declarations are one group, as
/// they always were; a pattern bound is a `case` on what it is bound to,
/// `let (a, b) = e in body` being `case e of (a, b) -> body`, and splits
/// the block, so that the lines before it are not in its scope, and it is
/// in the scope of the lines after it.
fn let_lines(lines: Vec<Line>, body: LTerm, span: Span) -> LTerm {
    let mut acc = body;
    let mut decls: Vec<LDecl> = Vec::new();
    let mut vouched: Vec<Ident> = Vec::new();
    let wrap = |decls: &mut Vec<LDecl>, vouched: &mut Vec<Ident>, acc: LTerm| {
        if decls.is_empty() {
            return acc;
        }
        decls.reverse();
        vouched.reverse();
        let at = decls[0].span.merge(acc.span);
        Spanned::new(Term::Let(std::mem::take(decls), std::mem::take(vouched), Box::new(acc)), at)
    };
    for line in configured(lines).into_iter().rev() {
        match line {
            Line::Decl(d, terminating, _) => {
                if terminating {
                    if let Decl::Sig(x, _) = &d.node {
                        vouched.push(x.clone());
                    }
                }
                decls.push(d);
            }
            Line::Bind(pat, value, at) => {
                acc = wrap(&mut decls, &mut vouched, acc);
                let whole = at.merge(acc.span);
                acc = Spanned::new(Term::Case(Box::new(value), vec![Alt { pat, rhs: Rhs::Plain(acc) }]), whole);
            }
        }
    }
    let rest = wrap(&mut decls, &mut vouched, acc);
    Spanned::new(rest.node, span)
}

/// A pattern that needs no parentheses to be an argument: a variable, `_`,
/// a literal, a constructor on its own, `x@p`, `.e`, `[x]`, or anything in
/// parentheses.
fn apattern<'t, I>(
    term: impl Parser<'t, I, LTerm, Extra<'t>> + Clone + 't,
) -> Boxed<'t, 't, I, LPat, Extra<'t>>
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    recursive(|apat| {
        let upper = select! {
            Token::UpperIdent(s) = e => Spanned::new(s, span_of(e.span())),
            Token::QualUpper(s) = e => Spanned::new(s, span_of(e.span())),
        };
        let var = |name: Ident| Pat::Bind(Param { name, unbox: false, grade: None, ty: None });
        // `.x` or `.(e)`: a term, not a pattern
        let dotted = choice((
            lower().or(upper).map(|x| {
                let span = x.span;
                Spanned::new(Term::Var(x), span)
            }),
            term.delimited_by(just(Token::LParen), just(Token::RParen)),
        ));
        choice((
            // (`x @{p}` is `x` and then `@{p}`, not `x` as `{p}`)
            lower()
                .then_ignore(just(Token::At).then(just(Token::LBrace).not().rewind()))
                .then(apat.clone())
                .map(|(x, p)| Pat::As(x, Box::new(p))),
            // `{p}`, the next implicit argument, and `@{p}`, the next auto one
            pattern(apat.clone())
                .delimited_by(just(Token::LBrace), just(Token::RBrace))
                .map(|p| Pat::Implicit(Icit::Implicit, Box::new(p))),
            just(Token::At)
                .ignore_then(pattern(apat.clone()).delimited_by(just(Token::LBrace), just(Token::RBrace)))
                .map(|p| Pat::Implicit(Icit::Auto, Box::new(p))),
            literal().map(Pat::Lit),
            just(Token::Underscore).to(Pat::Wild),
            lower().map(var),
            // `Point { x = p }`; `Point { x }` is `Point { x = x }`
            upper
                .then(
                    lower()
                        .then(just(Token::Eq).ignore_then(pattern(apat.clone())).or_not())
                        .map(move |(x, p): (Ident, Option<LPat>)| {
                            let p = p.unwrap_or_else(|| Spanned::new(var(x.clone()), x.span));
                            (x, p)
                        })
                        .separated_by(just(Token::Comma))
                        .allow_trailing()
                        .collect::<Vec<(Ident, LPat)>>()
                        .delimited_by(just(Token::LBrace), just(Token::RBrace)),
                )
                .map(|(r, fields)| Pat::Record(r, fields)),
            upper.map(|c| Pat::Con(c, Vec::new())),
            // `M.two`: a qualified name binds nothing, so it is a constructor
            // or a definition `@match_pattern` lets a pattern name
            select! { Token::QualLower(s) = e => Spanned::new(s, span_of(e.span())) }.map(|c| Pat::Con(c, Vec::new())),
            just(Token::Period).ignore_then(dotted).map(|e| Pat::Dot(Box::new(e))),
            lower()
                .delimited_by(just(Token::LBracket), just(Token::RBracket))
                .map(|name| Pat::Bind(Param { name, unbox: true, grade: None, ty: None })),
            seq_items(pattern(apat.clone())).validate(|(items, array), e, emitter| {
                if array {
                    emitter.emit(Rich::custom(e.span(), "array patterns, #[a; b], are not supported yet; match a sequence, #[a, b], or index the array"));
                }
                Pat::Seq(items)
            }),
        ))
        .map_with(|p, e| Spanned::new(p, span_of(e.span())))
        .or(pattern(apat)
            .separated_by(just(Token::Comma))
            .at_least(1)
            .collect::<Vec<LPat>>()
            .delimited_by(just(Token::LParen), just(Token::RParen))
            .map_with(|items, e| tuple_pattern(items, span_of(e.span()))))
    })
    .labelled("pattern")
    .boxed()
}

/// A pattern: a constructor applied to argument patterns, or patterns
/// joined by `::` (to the right, as in terms).
fn pattern<'t, I>(
    apat: impl Parser<'t, I, LPat, Extra<'t>> + Clone + 't,
) -> impl Parser<'t, I, LPat, Extra<'t>> + Clone
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    let operand = operand(apat);
    let cons_op = select! { Token::ConOpIdent(s) = e if s == "::" => Spanned::new(s, span_of(e.span())) };
    operand.clone().then(cons_op.then(operand).repeated().collect::<Vec<(Ident, LPat)>>()).map(|(first, rest)| {
        let mut operands = vec![first];
        let mut ops = Vec::new();
        for (op, p) in rest {
            ops.push(op);
            operands.push(p);
        }
        let mut acc = operands.pop().expect("there is a first operand");
        while let (Some(op), Some(lhs)) = (ops.pop(), operands.pop()) {
            let span = lhs.span.merge(acc.span);
            acc = Spanned::new(Pat::Con(op, vec![lhs, acc]), span);
        }
        acc
    })
}

/// A constructor applied to argument patterns, or an argument pattern.
fn operand<'t, I>(
    apat: impl Parser<'t, I, LPat, Extra<'t>> + Clone + 't,
) -> impl Parser<'t, I, LPat, Extra<'t>> + Clone
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    // (a lower-case name applied to patterns is a definition `@match_pattern`
    // lets a pattern name, which only the renamer can tell: docs/VIEWS.md)
    let head = select! {
        Token::UpperIdent(s) = e => Spanned::new(s, span_of(e.span())),
        Token::QualUpper(s) = e => Spanned::new(s, span_of(e.span())),
        Token::LowerIdent(s) = e => Spanned::new(s, span_of(e.span())),
        Token::QualLower(s) = e => Spanned::new(s, span_of(e.span())),
    };
    let applied = head
        .then(apat.clone().repeated().at_least(1).collect::<Vec<LPat>>())
        .map_with(|(c, args), e| Spanned::new(Pat::Con(c, args), span_of(e.span())));
    applied.or(apat)
}

/// `f Nil impossible` parses as an equation with a last pattern named
/// `impossible` and nothing after it; this takes that pattern off again.
fn impossible(mut pats: Vec<LPat>) -> Option<Vec<LPat>> {
    match pats.pop()?.node {
        Pat::Bind(Param { name, unbox: false, grade: None, ty: None }) if name.node == Soft::Impossible.word() => Some(pats),
        _ => None,
    }
}

/// `b` or `b ! e`: a result type, and the effects of computing it.
fn comp<'t, I>(
    term: impl Parser<'t, I, LTerm, Extra<'t>> + Clone + 't,
) -> impl Parser<'t, I, LTerm, Extra<'t>> + Clone
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    term.clone().then(just(Token::Bang).ignore_then(row(term)).or_not()).map(|(t, row)| match row {
        None => t,
        Some(row) => {
            let span = t.span.merge(row.span);
            Spanned::new(Term::Eff(Box::new(t), Box::new(row)), span)
        }
    })
}

/// A row of effects, in braces, `{Log, Div | e}`, or a single effect, `Div`
/// or `State Int`.
fn row<'t, I>(term: impl Parser<'t, I, LTerm, Extra<'t>> + Clone + 't) -> impl Parser<'t, I, LTerm, Extra<'t>> + Clone
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    let ident = select! {
        Token::UpperIdent(s) = e => Spanned::new(s, span_of(e.span())),
        Token::QualUpper(s) = e => Spanned::new(s, span_of(e.span())),
        Token::QualLower(s) = e => Spanned::new(s, span_of(e.span())),
        Token::LowerIdent(s) = e => Spanned::new(s, span_of(e.span())),
    };
    let atom = choice((
        ident.map(|x| {
            let span = x.span;
            Spanned::new(Term::Var(x), span)
        }),
        just(Token::LParen).then(just(Token::RParen)).map_with(|_, e| Spanned::new(Term::Lit(Lit::Unit), span_of(e.span()))),
        // `(t)`, or a tuple's type, `State (String, Int)`
        term.clone()
            .separated_by(just(Token::Comma))
            .at_least(1)
            .collect::<Vec<LTerm>>()
            .delimited_by(just(Token::LParen), just(Token::RParen))
            .map_with(|items, e| tuple_term(items, span_of(e.span()))),
    ));
    let single = atom.clone().foldl_with(atom.repeated(), |f: LTerm, a: LTerm, e| {
        let span = span_of(e.span());
        Spanned::new(Term::App(Box::new(f), Box::new(a)), span)
    });
    braced_row(term).or(single)
}

/// A row in braces, `{Log, Div | e}`, `{Div}` or `{}`.
fn braced_row<'t, I>(term: impl Parser<'t, I, LTerm, Extra<'t>> + Clone + 't) -> impl Parser<'t, I, LTerm, Extra<'t>> + Clone
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    term.clone()
        .separated_by(just(Token::Comma))
        .collect::<Vec<LTerm>>()
        .then(just(Token::Bar).ignore_then(term).or_not())
        .delimited_by(just(Token::LBrace), just(Token::RBrace))
        .map_with(|(labels, tail), e| Spanned::new(Term::Row(labels, tail.map(Box::new)), span_of(e.span())))
}

/// A signature or a defining equation.
fn decl<'t, I>(
    term: impl Parser<'t, I, LTerm, Extra<'t>> + Clone + 't,
) -> Boxed<'t, 't, I, LDecl, Extra<'t>>
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    recursive(|decl| decl_with(term, decl)).boxed()
}

/// Guards whose last one always holds, as the `if` chain they are:
/// `| g = a | h = b | otherwise = c` is
/// `if g then a else if h then b else c`.
fn guard_chain(gs: Vec<(LTerm, LTerm)>) -> LTerm {
    let mut gs = gs.into_iter().rev();
    let (_, last) = gs.next().expect("guards");
    gs.fold(last, |acc, (g, e)| {
        let span = g.span.merge(acc.span);
        let alt = |b: bool, body: LTerm| Alt { pat: Spanned::new(Pat::Lit(Lit::Bool(b)), g.span), rhs: Rhs::Plain(body) };
        let alts = vec![alt(true, e), alt(false, acc)];
        Spanned::new(Term::Case(Box::new(g), alts), span)
    })
}

/// An equation's right-hand side, with what its `where` clause defines in
/// scope: in its body, or in each guard and what the guard chooses.
fn with_where(rhs: Rhs, local: Option<Vec<Line>>) -> Rhs {
    let Some(local) = local else { return rhs };
    let local = configured(local);
    let within = |e: LTerm| {
        let span = e.span;
        let_lines(local.clone(), e, span)
    };
    // A guard that always holds, `True` or `otherwise`, needs nothing a
    // pattern binds, and is left as it is where one does, so that it is
    // still seen to hold: `case p of (a, b) -> True` holds only once `p` is
    // known.
    let binds = local.iter().any(|l| matches!(l, Line::Bind(..)));
    // `otherwise` is a name, not a keyword: the prelude's holds, but one the
    // `where` binds is whatever it says
    let own_otherwise = local.iter().any(|l| line_binds(l, "otherwise"));
    let always = |g: &LTerm| match &g.node {
        Term::Lit(Lit::Bool(true)) => true,
        Term::Var(x) => x.node == "otherwise" && !own_otherwise,
        _ => false,
    };
    match rhs {
        Rhs::Plain(e) => Rhs::Plain(within(e)),
        // When the last guard always holds, the next equation is never
        // tried, so the guards are an `if` chain, and the `where` is put
        // around it once: what it binds is computed once, before the
        // first guard, not again in each guard.
        Rhs::Guarded(gs) if gs.last().is_some_and(|(g, _)| always(g)) => {
            // `otherwise` stays, as the guard over the whole chain: the
            // parser can't tell that it is the prelude's, and where it is a
            // parameter (or any other local) that is false, the next
            // equation is tried. The prelude's is seen to hold, and costs
            // nothing at run time.
            let last = gs.last().map(|(g, _)| g.clone()).filter(|g| matches!(g.node, Term::Var(_)));
            let chain = guard_chain(gs);
            let span = chain.span;
            let body = let_lines(local, chain, span);
            match last {
                Some(otherwise) => Rhs::Guarded(vec![(otherwise, body)]),
                None => Rhs::Plain(body),
            }
        }
        Rhs::Guarded(gs) => {
            Rhs::Guarded(gs.into_iter().map(|(g, e)| (if binds && always(&g) { g } else { within(g) }, within(e))).collect())
        }
        Rhs::Impossible => Rhs::Impossible,
        // (a `with`'s equations have `where`s of their own)
        Rhs::With(e, clauses) => Rhs::With(e, clauses),
    }
}

/// Whether a line of a `let` block or a `where` clause binds `x`.
fn line_binds(line: &Line, x: &str) -> bool {
    match line {
        Line::Decl(d, ..) => matches!(&d.node, Decl::Def(f, ..) if f.node == x),
        Line::Bind(p, ..) => pat_binds(p, x),
    }
}

/// Whether a pattern binds `x`.
fn pat_binds(p: &LPat, x: &str) -> bool {
    match &p.node {
        Pat::Bind(param) => param.name.node == x,
        // a lower-case name with nothing after it is a variable
        Pat::Con(c, args) => (args.is_empty() && c.node == x) || args.iter().any(|q| pat_binds(q, x)),
        Pat::As(n, q) => n.node == x || pat_binds(q, x),
        Pat::Seq(ps) => ps.iter().any(|q| pat_binds(q, x)),
        Pat::Record(_, fields) => fields.iter().any(|(_, q)| pat_binds(q, x)),
        Pat::Implicit(_, q) => pat_binds(q, x),
        _ => false,
    }
}

/// Whether every equation under a `with` (and under those under it) is
/// for the function the equation above it defines: `f`, or `...`.
fn with_names_agree(f: &Ident, rhs: &Rhs) -> Result<(), Span> {
    let Rhs::With(_, clauses) = rhs else { return Ok(()) };
    for c in clauses {
        if let Some((g, _)) = &c.node.lhs {
            if g.node != f.node {
                return Err(g.span);
            }
        }
        with_names_agree(f, &c.node.rhs)?;
    }
    Ok(())
}

/// `f p | q impossible` parses with the pattern `q impossible`: take the
/// `impossible` off again.
fn impossible_with(q: LPat) -> Option<LPat> {
    let Pat::Con(c, args) = q.node else { return None };
    let args = impossible(args)?;
    let lower = c.node.chars().next().is_some_and(|ch| ch.is_lowercase() || ch == '_') && !c.node.contains('.');
    let node = match c.node.as_str() {
        "True" | "False" if args.is_empty() => Pat::Lit(Lit::Bool(c.node == "True")),
        _ if args.is_empty() && lower => Pat::Bind(Param { name: c, unbox: false, grade: None, ty: None }),
        _ => Pat::Con(c, args),
    };
    Some(Spanned::new(node, q.span))
}

/// How deep `with`s may nest: past it, an equation has no `with` of its
/// own (write a function of its own).
const WITH_DEPTH: usize = 4;

/// An equation's right-hand side, at `depth` `with`s deep: `= e`, guards, or
/// `with e` and a block of equations. Each of those is `... | q` and a
/// right-hand side, or the equation's name, its patterns, and then a `| q`
/// for each `with` it is under: as many as `depth` says, so that a guard
/// after them is never taken for one more.
fn with_rhs<'t, I>(
    depth: usize,
    plain: &Boxed<'t, 't, I, Rhs, Extra<'t>>,
    lhs: &Boxed<'t, 't, I, (Ident, Vec<LPat>), Extra<'t>>,
    pat: &Boxed<'t, 't, I, LPat, Extra<'t>>,
    term: &Boxed<'t, 't, I, LTerm, Extra<'t>>,
) -> Boxed<'t, 't, I, Rhs, Extra<'t>>
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    if depth > WITH_DEPTH {
        return plain.clone();
    }
    let inner = with_rhs(depth + 1, plain, lhs, pat, term);
    let bar_pat = just(Token::Bar).ignore_then(pat.clone());
    let ellipsis = select! { Token::OpIdent(s) if s == "..." => () };
    let head = choice((
        ellipsis.ignore_then(bar_pat.clone()).map(|q| (None, q)),
        lhs.clone().then(bar_pat.repeated().exactly(depth).collect::<Vec<LPat>>()).map(|((f, mut ps), mut qs)| {
            let q = qs.pop().expect("at least one");
            ps.extend(qs);
            (Some((f, ps)), q)
        }),
    ));
    let semi = just(Token::VSemi).or(just(Token::Semi));
    let clause = head
        .then(inner.map(Some).or(none_of([Token::Eq, Token::Bar, Token::With]).rewind().ignored().or(end()).to(None)))
        .try_map(|((lhs, with), rhs), span| {
            let (with, rhs) = match rhs {
                Some(rhs) => (with, rhs),
                None => match impossible_with(with) {
                    Some(with) => (with, Rhs::Impossible),
                    None => return Err(Rich::custom(span, "expected '=', a guard or 'with'")),
                },
            };
            Ok(Spanned::new(WithClause { lhs, with, rhs }, span_of(span)))
        });
    let clauses = clause.separated_by(semi).allow_trailing().at_least(1).collect::<Vec<Spanned<WithClause>>>();
    let with = just(Token::With).ignore_then(term.clone()).then(choice((
        clauses.clone().delimited_by(just(Token::VLBrace), just(Token::VRBrace)),
        clauses.delimited_by(just(Token::LBrace), just(Token::RBrace)),
    )));
    choice((with.map(|(e, clauses)| Rhs::With(Box::new(e), clauses)), plain.clone())).boxed()
}

fn decl_with<'t, I>(
    term: impl Parser<'t, I, LTerm, Extra<'t>> + Clone + 't,
    decl: impl Parser<'t, I, LDecl, Extra<'t>> + Clone + 't,
) -> Boxed<'t, 't, I, LDecl, Extra<'t>>
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    let apat = apattern(term.clone());
    // `(x y : [2] a)` gives each name the annotation
    let group = binder_name()
        .repeated()
        .at_least(1)
        .collect::<Vec<Ident>>()
        .then(annotation(term.clone()))
        .delimited_by(just(Token::LParen), just(Token::RParen))
        .map_with(|(names, (grade, ty)), e| {
            params(names, grade, Some(ty), span_of(e.span())).into_iter().map(|p| p.map(Pat::Bind)).collect()
        });
    let params = group.or(apat.clone().map(|p| vec![p])).repeated().collect::<Vec<Vec<LPat>>>();
    let guard = just(Token::Bar).ignore_then(term.clone()).then_ignore(just(Token::Eq)).then(term.clone());
    // `where`, and a block of declarations, as a `let` has
    let semi = just(Token::VSemi).or(just(Token::Semi));
    let line = local_line(term.clone(), decl);
    let local = line.separated_by(semi.clone()).allow_trailing().at_least(1).collect::<Vec<Line>>();
    let where_clause = just(Token::Where).ignore_then(choice((
        local.clone().delimited_by(just(Token::VLBrace), just(Token::VRBrace)),
        local.delimited_by(just(Token::LBrace), just(Token::RBrace)),
    )));
    let plain_rhs_choice = choice((
        just(Token::Eq).ignore_then(term.clone()).map(Rhs::Plain),
        guard.repeated().at_least(1).collect::<Vec<(LTerm, LTerm)>>().map(Rhs::Guarded),
    ))
    .then(where_clause.or_not())
    .map(|(rhs, local)| with_where(rhs, local));
    let plain_rhs = plain_rhs_choice.boxed();
    let plain_rhs_again = plain_rhs.clone();
    let name = lower().or(operator_name().delimited_by(just(Token::LParen), just(Token::RParen)));
    // `f n with e`, and a block of equations, `f p | q = ..` or `... | q =
    // ..`, each perhaps with a `with` of its own (docs/VIEWS.md)
    let flat_params = params.clone().map(|groups| groups.into_iter().flatten().collect::<Vec<LPat>>());
    let rhs = with_rhs(
        1,
        &plain_rhs,
        &name.clone().then(flat_params.clone()).boxed(),
        &pattern(apat.clone()).boxed(),
        &term.clone().boxed(),
    );
    // an equation may define an upper-case name, a type's, as `Matrix r c =
    // Vec r (Vec c Int)` does (its signature, `Matrix : ..`, reads as an
    // annotated expression, and the program makes it a signature: see
    // `signature_of`)
    let upper = select! { Token::UpperIdent(s) = e => Spanned::new(s, span_of(e.span())) };
    let def_name = name.clone().or(upper);
    // No right-hand side only where no `=` or `|` comes next: once one does,
    // the equation is committed to, and a mistake in its right-hand side is
    // reported there, not at the `=` that an alternative stopped at.
    let no_rhs = none_of([Token::Eq, Token::Bar, Token::With]).rewind().ignored().or(end()).to(None);
    let prefix = def_name
        .then(flat_params.clone())
        .then(just(Token::Colon).ignore_then(comp(term.clone())).or_not())
        .then(rhs.clone().map(Some).or(no_rhs))
        .try_map(|(((f, pats), ty), rhs), span| match rhs {
            Some(rhs) => Ok(Decl::Def(f, pats, ty, rhs)),
            None => match impossible(pats) {
                Some(pats) if !pats.is_empty() && ty.is_none() => Ok(Decl::Def(f, pats, None, Rhs::Impossible)),
                _ => Err(Rich::custom(span, "expected '=' or a guard")),
            },
        })
        .validate(|d, _, emitter| {
            if let Decl::Def(f, _, _, rhs) = &d {
                if let Err(at) = with_names_agree(f, rhs) {
                    let why = format!("an equation under a `with` defines what the one above it does, `{}`, or says `...`", f.node);
                    emitter.emit(Rich::custom(SimpleSpan::from(at.start..at.end), why));
                }
            }
            d
        });
    // `(f p).D q = e`, `((f p).D q).E r = e`, `(f p).D.E = e`: an equation
    // for what destructors observe of `f p` (docs/CODATA.md). Its patterns
    // are `f`'s, then `.D` and what `D` takes, and so on; the projection
    // follows a closing parenthesis, as `.e` is a dot pattern anywhere else.
    let dtor_path = select! {
        Token::UpperIdent(s) = e => vec![Spanned::new(s, span_of(e.span()))],
        Token::QualUpper(s) = e => segments(&s, span_of(e.span())),
    }
    .labelled("destructor");
    let projections = just(Token::Period)
        .ignore_then(dtor_path)
        .then(params.clone().map(|groups| groups.into_iter().flatten().collect::<Vec<LPat>>()));
    // (`ones.Head = 1`: what has no arguments needs no parentheses)
    let bare = name.clone().map(|f| (f, Vec::new()));
    let copattern_lhs = recursive(|lhs: Recursive<dyn Parser<'t, I, (Ident, Vec<LPat>), Extra<'t>>>| {
        choice((lhs, name.clone().then(flat_params.clone())))
            .delimited_by(just(Token::LParen), just(Token::RParen))
            .or(bare)
            .then(projections)
            .map(|((f, mut pats), (dtors, args)): ((Ident, Vec<LPat>), (Vec<Ident>, Vec<LPat>))| {
                for d in dtors {
                    let span = d.span;
                    pats.push(Spanned::new(Pat::Proj(d), span));
                }
                pats.extend(args);
                (f, pats)
            })
    });
    let copattern = copattern_lhs.then(plain_rhs_again).map(|((f, pats), rhs)| Decl::Def(f, pats, None, rhs));
    // `Z + m = m`, `S n + m = S (n + m)`, ``a `plus` b = ..``
    let backticked = select! { Token::BacktickIdent(s) = e if !s.contains('.') => Spanned::new(s, span_of(e.span())) };
    let infix = operand(apat.clone())
        .then(operator_name().or(backticked))
        .then(operand(apat))
        .then(rhs)
        .map(|(((lhs, op), rhs_pat), rhs)| Decl::Def(op, vec![lhs, rhs_pat], None, rhs));
    // `_ = e`: `e` run for what it does, its value named by nothing (a name
    // no program can write, so two of them in one `let` are two bindings)
    let wild = just(Token::Underscore)
        .map_with(|_, e| {
            let s: SimpleSpan = e.span();
            Spanned::new(format!("#_@{}", in_file(s.start)), span_of(s))
        })
        .then(just(Token::Colon).ignore_then(comp(term.clone())).or_not())
        .then_ignore(just(Token::Eq))
        .then(term.clone())
        .map(|((f, ty), body)| Decl::Def(f, vec![], ty, Rhs::Plain(body)));
    let sig = name.then_ignore(just(Token::Colon)).then(comp(term)).map(|(f, ty)| Decl::Sig(f, ty));
    // `x : a = e` and `x : a` share a prefix; the equation is tried first and
    // backtracks at the missing `=`
    choice((wild, copattern, prefix, infix, sig)).map_with(|d, e| Spanned::new(d, span_of(e.span()))).labelled("declaration").boxed()
}

/// An operator between operands: any but `..`, an interval's, which is
/// not one, and `:?`, which ends a string's hole; a name in backticks; and
/// `and` and `or`.
fn chain_operator<'t, I>() -> impl Parser<'t, I, Ident, Extra<'t>> + Clone
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    select! {
        Token::OpIdent(s) = e if s != ".." => Spanned::new(s, span_of(e.span())),
        Token::ConOpIdent(s) = e if s != ":?" => Spanned::new(s, span_of(e.span())),
        Token::BacktickIdent(s) = e => Spanned::new(s, span_of(e.span())),
        Token::And = e => Spanned::new("and".to_string(), span_of(e.span())),
        Token::Or = e => Spanned::new("or".to_string(), span_of(e.span())),
    }
    .labelled("operator")
}

/// A section, `(+ 1)` or `(1 +)`: a function of the operand it is missing,
/// `\x -> x + 1` or `\x -> 1 + x`, named from where the section is written
/// (a name no program can write).
fn section(op: Ident, lhs: Option<LTerm>, rhs: Option<LTerm>, at: SimpleSpan) -> LTerm {
    let span = span_of(at);
    let x = Spanned::new(format!("#section@{}", in_file(at.start)), op.span);
    let here = op.span;
    let var = || Spanned::new(Term::Var(x.clone()), here);
    let body = fixity::binary(lhs.unwrap_or_else(var), op, rhs.unwrap_or_else(var));
    let param = Param { name: x.clone(), unbox: false, grade: None, ty: None };
    Spanned::new(Term::Lam(Box::new(Spanned::new(param, x.span)), Box::new(body)), span)
}

/// `(a, b, c)`: `Pair a (Pair b c)`, a pair nesting to the right; `(a)` is
/// `a`.
fn tuple_term(mut items: Vec<LTerm>, span: Span) -> LTerm {
    let last = items.pop().expect("at least one");
    items.into_iter().rev().fold(last, |rest, x| {
        let pair = Spanned::new(Term::Var(Spanned::new(idyllic_ast::TUPLE.to_string(), span)), span);
        let at = Span::new(x.span.start, span.end);
        Spanned::new(Term::App(Box::new(Spanned::new(Term::App(Box::new(pair), Box::new(x)), at)), Box::new(rest)), at)
    })
}

/// `wanted => body`: an auto binder with no name for the trait `wanted` is,
/// or one for each of a list of them, `(C a, D b)`, in order. A list was
/// read as the tuple it would be anywhere else; an auto argument that is a
/// tuple is written `{auto p : (a, b)}`.
fn constrained(wanted: &LTerm, body: LTerm, span: Span) -> LTerm {
    fn traits<'t>(t: &'t LTerm, out: &mut Vec<&'t LTerm>) {
        if let Term::App(f, rest) = &t.node {
            if let Term::App(tuple, first) = &f.node {
                if matches!(&tuple.node, Term::Var(x) if x.node == idyllic_ast::TUPLE) {
                    traits(first, out);
                    return traits(rest, out);
                }
            }
        }
        out.push(t);
    }
    let mut each = Vec::new();
    traits(wanted, &mut each);
    // (the first's from the parenthesis the list starts with)
    each.iter().enumerate().rev().fold(body, |body, (i, &t)| {
        let from = if i == 0 { span.start } else { t.span.start };
        Spanned::new(Term::Pi(None, Icit::Auto, None, Box::new(t.clone()), Box::new(body)), Span::new(from, span.end))
    })
}

/// The same, as a pattern.
fn tuple_pattern(mut items: Vec<LPat>, span: Span) -> LPat {
    let last = items.pop().expect("at least one");
    items.into_iter().rev().fold(last, |rest, x| {
        let at = Span::new(x.span.start, span.end);
        Spanned::new(Pat::Con(Spanned::new(idyllic_ast::TUPLE.to_string(), span), vec![x, rest]), at)
    })
}

fn term<'t, I>() -> impl Parser<'t, I, LTerm, Extra<'t>> + Clone
where
    I: ValueInput<'t, Token = Token, Span = SimpleSpan>,
{
    recursive(|term| {
        let upper = select! { Token::UpperIdent(s) = e => Spanned::new(s, span_of(e.span())) }
            .labelled("constructor");
        // a qualified name, `Nat.Z` or `M.double`, is a name like any other
        let qualified = select! {
            Token::QualUpper(s) = e => Spanned::new(s, span_of(e.span())),
            Token::QualLower(s) = e => Spanned::new(s, span_of(e.span())),
        };
        let any_ident = lower().or(upper).or(qualified);

        // `x = e, ..` in braces: a record's fields; `x` alone is `x = x`, a
        // pun (and whether it was one)
        let field_values = lower()
            .then(just(Token::Eq).ignore_then(term.clone()).or_not())
            .map(|(x, value): (Ident, Option<LTerm>)| {
                let pun = value.is_none();
                let value = value.unwrap_or_else(|| Spanned::new(Term::Var(x.clone()), x.span));
                ((x, value), pun)
            })
            .separated_by(just(Token::Comma))
            .allow_trailing()
            .collect::<Vec<((Ident, LTerm), bool)>>();
        let record_name = select! {
            Token::UpperIdent(s) = e => Spanned::new(s, span_of(e.span())),
            Token::QualUpper(s) = e => Spanned::new(s, span_of(e.span())),
        };
        // a hole of a string, `x` in `"a ${x}"`: `display`ed, or with `:?`
        // after it, `debug`ged
        let hole = term.clone().then(select! { Token::ConOpIdent(s) if s == ":?" => () }.or_not().map(|d| d.is_some()));
        let interpolated = select! { Token::InterpStart(s) => s }
            .then(hole.clone())
            .then(select! { Token::InterpMid(s) => s }.then(hole).repeated().collect::<Vec<(String, (LTerm, bool))>>())
            .then(select! { Token::InterpEnd(s) => s })
            .map_with(|(((first, h), rest), last), e| interpolation(first, h, rest, last, span_of(e.span())));
        let atom = choice((
            // `"a ${x} b"`
            interpolated,
            // `Point { x = 1, y = 2 }`
            record_name
                .then(field_values.clone().delimited_by(just(Token::LBrace), just(Token::RBrace)))
                .map_with(|(r, fields), e| {
                    Spanned::new(Term::RecordLit(r, fields.into_iter().map(|(f, _)| f).collect()), span_of(e.span()))
                }),
            // `{ p | x = 3 }`; `{ p | x, y = 2 }` with a pun, but not `{ p |
            // x }`, which is a row's tail, as in `{Log | e}`
            term.clone()
                .then_ignore(just(Token::Bar))
                .then(field_values)
                .delimited_by(just(Token::LBrace), just(Token::RBrace))
                .try_map_with(|(r, fields), e| match &fields[..] {
                    [(_, true)] | [] => Err(Rich::custom(e.span(), "a record update says what a field becomes, { r | x = e }")),
                    _ => Ok(Spanned::new(Term::Update(Box::new(r), fields.into_iter().map(|(f, _)| f).collect()), span_of(e.span()))),
                }),
            just(Token::Type).map_with(|_, e| Spanned::new(Term::Type, span_of(e.span()))),
            just(Token::Underscore).map_with(|_, e| Spanned::new(Term::Hole, span_of(e.span()))),
            select! { Token::Goal(n) => n }.map_with(|n, e| Spanned::new(Term::Goal(n), span_of(e.span()))),
            just(Token::Infinity).map_with(|_, e| Spanned::new(Term::Inf, span_of(e.span()))),
            literal().map_with(|l, e| Spanned::new(Term::Lit(l), span_of(e.span()))),
            any_ident.map(|i| {
                let span = i.span;
                Spanned::new(Term::Var(i), span)
            }),
            // an operator on its own, `(+)`
            operator_name()
                .delimited_by(just(Token::LParen), just(Token::RParen))
                .map_with(|op, e| Spanned::new(Term::Var(op), span_of(e.span()))),
            // a section, `(+ 1)`: the operator, waiting for what goes on its
            // left, and everything after it on its right
            chain_operator()
                .then(term.clone())
                .delimited_by(just(Token::LParen), just(Token::RParen))
                .map_with(|(op, rhs), e| section(op, None, Some(rhs), e.span())),
            // `(e)`, or a tuple, `(a, b)`; or a section, `(1 +)`, everything
            // before the operator on its left
            term.clone()
                .separated_by(just(Token::Comma))
                .at_least(1)
                .collect::<Vec<LTerm>>()
                .then(chain_operator().or_not())
                .delimited_by(just(Token::LParen), just(Token::RParen))
                .validate(|(mut items, op): (Vec<LTerm>, Option<Ident>), e, emitter| match op {
                    None => tuple_term(items, span_of(e.span())),
                    Some(op) if items.len() == 1 => section(op, items.pop(), None, e.span()),
                    Some(op) => {
                        emitter.emit(Rich::custom(SimpleSpan::from(op.span.range()), "a section takes one operand, not a tuple"));
                        tuple_term(items, span_of(e.span()))
                    }
                }),
            // `[e]`: promotion, or a modality's grade
            term.clone()
                .delimited_by(just(Token::LBracket), just(Token::RBracket))
                .map_with(|t, e| Spanned::new(Term::BoxIntro(Box::new(t)), span_of(e.span()))),
            // `#[a, b]`, a sequence
            seq_items(term.clone()).map_with(|(items, array), e| {
                let literal = if array { Term::ArrayLit(items) } else { Term::Seq(items) };
                Spanned::new(literal, span_of(e.span()))
            }),
            // `[]` is Granule's shorthand for `[0..∞]`
            just(Token::LBracket).then(just(Token::RBracket)).map_with(|_, e| {
                let span = span_of(e.span());
                let zero = Spanned::new(Term::Lit(Lit::Int(0)), span);
                let any = Term::Range(Box::new(zero), Box::new(Spanned::new(Term::Inf, span)));
                Spanned::new(Term::BoxIntro(Box::new(Spanned::new(any, span))), span)
            }),
        ))
        .labelled("atom")
        .boxed();

        // `p.x`, `p.pos.x`: fields, read off what comes before; and `s.Tail`,
        // `s.Tail.Head`, a codata value's destructors (which the lexer makes
        // one qualified name, `Tail.Head`, taken apart again here)
        let projected = choice((
            lower().map(|f| vec![f]),
            select! { Token::UpperIdent(s) = e => vec![Spanned::new(s, span_of(e.span()))] },
            select! { Token::QualUpper(s) = e => segments(&s, span_of(e.span())) },
        ));
        let atom = atom
            .foldl(just(Token::Period).ignore_then(projected).repeated(), |e: LTerm, fs: Vec<Ident>| {
                fs.into_iter().fold(e, |e, f| {
                    let span = e.span.merge(f.span);
                    Spanned::new(Term::Proj(Box::new(e), f), span)
                })
            })
            .boxed();
        // an argument, or an implicit one given by hand, `{Int}`, or an auto
        // one, `@{loud}`; or a row that cannot be an implicit argument, of
        // none or several effects or with a tail, `Box {Fs, Console}`, as a
        // type's explicit argument (`Box {Fs}` is an implicit argument to
        // the parser, which the checker takes as a row when an effect, not
        // an implicit argument, is what comes next)
        let argument = choice((
            atom.clone().map(|a| (a, Icit::Explicit)),
            term.clone().delimited_by(just(Token::LBrace), just(Token::RBrace)).map(|a| (a, Icit::Implicit)),
            braced_row(term.clone()).map(|r| (r, Icit::Explicit)),
            just(Token::At)
                .ignore_then(term.clone().delimited_by(just(Token::LBrace), just(Token::RBrace)))
                .map(|a| (a, Icit::Auto)),
        ));
        let app = atom
            .clone()
            .foldl_with(argument.repeated(), |f: LTerm, (a, icit): (LTerm, Icit), e| {
                let span = span_of(e.span());
                let applied = match icit {
                    Icit::Explicit => Term::App(Box::new(f), Box::new(a)),
                    Icit::Implicit => Term::ImplicitApp(Box::new(f), Box::new(a)),
                    Icit::Auto => Term::AutoApp(Box::new(f), Box::new(a)),
                };
                Spanned::new(applied, span)
            })
            .boxed();

        // `a + b * c`: operands and the operators between them, grouped by
        // the operators' fixities (see [`fixity`]). `a + b` applies what `+`
        // names, so nothing downstream needs to know about infix syntax.
        let operator = |name: &'static str| {
            select! { Token::OpIdent(s) = e if s == name => Spanned::new(s, span_of(e.span())) }
                .labelled("operator")
        };
        let compare = app
            .clone()
            .then(chain_operator().then(app).repeated().collect::<Vec<(Ident, LTerm)>>())
            .validate(|(first, rest): (LTerm, Vec<(Ident, LTerm)>), _, emitter| {
                let (grouped, failed) = FIXITIES.with(|f| fixity::group(first, rest, &f.borrow()));
                // said, and read on as if they grouped to the left
                if let Some((op, why)) = failed {
                    emitter.emit(Rich::custom(SimpleSpan::from(op.span.range()), why));
                }
                grouped
            })
            .boxed();

        let range = compare.clone().then(operator("..").ignore_then(compare).or_not()).map(|(lo, hi)| match hi {
            None => lo,
            Some(hi) => {
                let span = lo.span.merge(hi.span);
                Spanned::new(Term::Range(Box::new(lo), Box::new(hi)), span)
            }
        });

        // what a guard in a `case` can be: anything short of `->`, which
        // ends it
        let guard_expr = range.clone().boxed();

        let ann = range
            .then(just(Token::Colon).ignore_then(term.clone()).or_not())
            .map(|(e, ty)| match ty {
                None => e,
                Some(ty) => {
                    let span = e.span.merge(ty.span);
                    Spanned::new(Term::Ann(Box::new(e), Box::new(ty)), span)
                }
            })
            .boxed();

        // A dependent-function domain: `(x y : a)` or `(x : [2] a)`; in braces,
        // `{a b : Type}`, the argument is implicit.
        let names_and_type = lower()
            .repeated()
            .at_least(1)
            .collect::<Vec<Ident>>()
            .then(annotation(term.clone()))
            .boxed();
        let auto = soft(Soft::Auto);
        let domain = choice((
            names_and_type.clone().delimited_by(just(Token::LParen), just(Token::RParen)).map(|d| (d, Icit::Explicit)),
            // `{auto d : Show a}`, found by search
            auto.ignore_then(names_and_type.clone()).delimited_by(just(Token::LBrace), just(Token::RBrace)).map(|d| (d, Icit::Auto)),
            names_and_type.delimited_by(just(Token::LBrace), just(Token::RBrace)).map(|d| (d, Icit::Implicit)),
        ))
        .map_with(|((names, (g, ty)), icit), e| (params(names, g, Some(ty), span_of(e.span())), icit));

        let pi_telescope = domain
            .repeated()
            .at_least(1)
            .collect::<Vec<(Vec<LParam>, Icit)>>()
            .then_ignore(just(Token::RArrow))
            .then(comp(term.clone()))
            .map(|(groups, body)| {
                let binders = groups.into_iter().flat_map(|(ps, icit)| ps.into_iter().map(move |p| (p, icit)));
                binders.rev().fold(body, |acc, (p, icit)| {
                    let span = p.span.merge(acc.span);
                    let Param { name, grade, ty, .. } = p.node;
                    let dom = ty.expect("a domain is always annotated");
                    Spanned::new(Term::Pi(Some(name), icit, grade, Box::new(dom), Box::new(acc)), span)
                })
            });

        // `a -> b`; and `C a => b`, a constraint, which is an auto binder
        // with no name: `{auto _ : C a} -> b`; and `(C a, D b) => t`,
        // several, which is `C a => D b => t`
        let arrow = ann
            .then(choice((just(Token::RArrow).to(Icit::Explicit), just(Token::RFatArrow).to(Icit::Auto))).then(comp(term.clone())).or_not())
            .map_with(|(lhs, rhs), e| match rhs {
                None => lhs,
                // (from a parenthesis it starts with to one it ends with)
                Some((Icit::Auto, rhs)) => constrained(&lhs, rhs, span_of(e.span())),
                Some((icit, rhs)) => {
                    let span = span_of(e.span());
                    Spanned::new(Term::Pi(None, icit, None, Box::new(lhs), Box::new(rhs)), span)
                }
            });

        // chumsky backtracks on `or`, so the telescope form is simply tried
        // first: `(x : a) -> b` is a telescope, `(f x) -> b` falls through.
        let pi_or_arrow = pi_telescope.or(arrow).boxed();

        let lambda = just(Token::BackSlash)
            .map_with(|_, e| span_of(e.span()))
            .then(lambda_binder(term.clone()).repeated().at_least(1).collect::<Vec<Vec<LPat>>>())
            .then_ignore(just(Token::RArrow))
            .then(term.clone())
            .map(|((backslash, groups), body)| {
                let span = backslash.merge(body.span);
                let pats: Vec<LPat> = groups.into_iter().flatten().collect();
                // `\{a} x -> e` names an implicit argument, which only an
                // equation's patterns can: such a lambda is one equation
                if pats.iter().any(|p| matches!(p.node, Pat::Implicit(..))) {
                    return Spanned::new(Term::Equations(vec![(pats, Rhs::Plain(body))]), span);
                }
                lambda_of(pats, body, span)
            });

        // Accept either the layout-inserted virtual ';' or an explicit ';',
        // so a one-line `let a = ..; b = .. in ..` and a laid-out block both
        // work.
        let semi = just(Token::VSemi).or(just(Token::Semi));
        let semi_sep = local_line(term.clone(), decl(term.clone()))
            .separated_by(semi.clone())
            .allow_trailing()
            .at_least(1)
            .collect::<Vec<Line>>();
        let let_decls = choice((
            semi_sep.clone().delimited_by(just(Token::LBrace), just(Token::RBrace)),
            semi_sep.clone().delimited_by(just(Token::VLBrace), just(Token::VRBrace)),
            semi_sep,
        ));
        let let_expr = just(Token::Let)
            .map_with(|_, e| span_of(e.span()))
            .then(let_decls)
            .then_ignore(just(Token::In))
            .then(term.clone())
            .map(|((let_span, lines), body)| {
                let span = let_span.merge(body.span);
                let_lines(lines, body, span)
            });

        // Unboxing, `let [x] = e in body`.  `let` is a layout herald, so the
        // single binding usually arrives wrapped in a virtual block.
        let unbox_bind = lower()
            .delimited_by(just(Token::LBracket), just(Token::RBracket))
            .then_ignore(just(Token::Eq))
            .then(term.clone())
            .then_ignore(semi.clone().or_not())
            .boxed();
        let let_box = just(Token::Let)
            .map_with(|_, e| span_of(e.span()))
            .then(choice((
                unbox_bind.clone().delimited_by(just(Token::LBrace), just(Token::RBrace)),
                unbox_bind.clone().delimited_by(just(Token::VLBrace), just(Token::VRBrace)),
                unbox_bind,
            )))
            .then_ignore(just(Token::In))
            .then(term.clone())
            .map(|((let_span, (x, boxed)), body)| {
                let span = let_span.merge(body.span);
                Spanned::new(Term::LetBox(x, Box::new(boxed), Box::new(body)), span)
            });

        // `case e of C x y -> a; ..`.  `of` opens a layout block, closed by
        // dedenting, or by the `)`, `]` or `,` of a group it is inside — so
        // on one line with more after it, write the braces out.
        let guard = just(Token::Bar).ignore_then(guard_expr).then_ignore(just(Token::RArrow)).then(term.clone());
        let alt_rhs = choice((
            just(Token::RArrow).ignore_then(term.clone()).map(Rhs::Plain),
            guard.repeated().at_least(1).collect::<Vec<(LTerm, LTerm)>>().map(Rhs::Guarded),
        ));
        // as with an equation's `=`, an `->` or `|` commits to the alternative
        let no_rhs = none_of([Token::RArrow, Token::Bar]).rewind().ignored().or(end()).to(None);
        let alt = pattern(apattern(term.clone())).then(alt_rhs.clone().map(Some).or(no_rhs)).try_map(|(pat, rhs), span| match rhs {
            Some(rhs) => Ok(Alt { pat, rhs }),
            // `Nil impossible`
            None => match pat.node {
                Pat::Con(c, args) => match impossible(args) {
                    Some(args) => Ok(Alt { pat: Spanned::new(Pat::Con(c, args), pat.span), rhs: Rhs::Impossible }),
                    None => Err(Rich::custom(span, "expected '->' or a guard")),
                },
                _ => Err(Rich::custom(span, "expected '->' or a guard")),
            },
        });
        let alts = alt.separated_by(semi.clone()).allow_trailing().at_least(1).collect::<Vec<Alt>>();
        let case = just(Token::Case)
            .map_with(|_, e| span_of(e.span()))
            .then(term.clone())
            .then_ignore(just(Token::Of))
            .then(choice((
                alts.clone().delimited_by(just(Token::LBrace), just(Token::RBrace)),
                alts.delimited_by(just(Token::VLBrace), just(Token::VRBrace)),
            )))
            .map_with(|((case_span, scrutinee), alts), e| {
                let span = case_span.merge(span_of(e.span()));
                Spanned::new(Term::Case(Box::new(scrutinee), alts), span)
            })
            .boxed();

        // `cocase D x -> a; E -> b`: a codata value, by what each destructor
        // gives. `cocase` opens a layout block, as `of` does; with nothing in
        // it, it is the value of a codata type with no destructors.
        let dtor_name = select! {
            Token::UpperIdent(s) = e => Spanned::new(s, span_of(e.span())),
            Token::QualUpper(s) = e => Spanned::new(s, span_of(e.span())),
        }
        .labelled("destructor");
        let co_alt = dtor_name
            .then(apattern(term.clone()).repeated().collect::<Vec<LPat>>())
            .then(alt_rhs.clone())
            .map(|((dtor, pats), rhs)| CoAlt { dtor, pats, rhs });
        let co_alts = co_alt.separated_by(semi.clone()).allow_trailing().collect::<Vec<CoAlt>>();
        let cocase = just(Token::Cocase)
            .map_with(|_, e| span_of(e.span()))
            .then(
                choice((
                    co_alts.clone().delimited_by(just(Token::LBrace), just(Token::RBrace)),
                    co_alts.delimited_by(just(Token::VLBrace), just(Token::VRBrace)),
                ))
                .or_not(),
            )
            .map_with(|(at, alts), e| {
                let span = at.merge(span_of(e.span()));
                Spanned::new(Term::Cocase(alts.unwrap_or_default()), span)
            })
            .boxed();

        // `if c then a else b` is `case c of True -> a; False -> b`
        let conditional = just(Token::If)
            .map_with(|_, e| span_of(e.span()))
            .then(term.clone())
            .then(just(Token::Then).map_with(|_, e| span_of(e.span())).then(term.clone()))
            .then(just(Token::Else).map_with(|_, e| span_of(e.span())).then(term.clone()))
            .map(|(((if_span, c), (then_span, a)), (else_span, b))| {
                let span = if_span.merge(b.span);
                let alt = |b: bool, at: Span, body: LTerm| Alt {
                    pat: Spanned::new(Pat::Lit(Lit::Bool(b)), at),
                    rhs: Rhs::Plain(body),
                };
                let alts = vec![alt(true, then_span, a), alt(false, else_span, b)];
                Spanned::new(Term::Case(Box::new(c), alts), span)
            })
            .boxed();

        // `handle e with return x -> a; op x k -> b`: a layout block of
        // clauses, as `case` has. A parameter may be annotated as a
        // lambda's binder is, `op (x : [0] a) k -> b`.
        let clause = lower()
            .then(clause_param(term.clone()).repeated().collect::<Vec<Vec<LParam>>>().map(|ps| ps.into_iter().flatten().collect()))
            .then_ignore(just(Token::RArrow))
            .then(term.clone())
            .map(|((op, params), body)| HandleClause { op, params, body });
        let clauses = clause.separated_by(semi.clone()).allow_trailing().at_least(1).collect::<Vec<HandleClause>>();
        let handle = just(Token::Handle)
            .map_with(|_, e| span_of(e.span()))
            .then(term.clone())
            .then_ignore(just(Token::With))
            .then(choice((
                clauses.clone().delimited_by(just(Token::LBrace), just(Token::RBrace)),
                clauses.delimited_by(just(Token::VLBrace), just(Token::VRBrace)),
            )))
            .map_with(|((at, body), clauses), e| {
                let span = at.merge(span_of(e.span()));
                Spanned::new(Term::Handle(Box::new(body), clauses), span)
            })
            .boxed();

        choice((lambda, let_box, let_expr, case, cocase, conditional, handle, pi_or_arrow))
    })
}

#[cfg(test)]
mod tests {
    /// A word read as a keyword is one of [`super::Soft`]'s, which is what an
    /// editor colours: this file names no other but an attribute's parts.
    #[test]
    fn every_word_the_parser_looks_for_is_a_listed_keyword() {
        let source = include_str!("lib.rs");
        let source = &source[..source.find("#[cfg(test)]").unwrap()];
        let guarded = source.split("LowerIdent(").skip(1).filter(|r| r.split_once(')').is_some_and(|(_, after)| after.starts_with(" if "))).count();
        assert_eq!(guarded, 1, "a word is read by `soft`, or `word` for an attribute's part");
        let mut words: Vec<&str> = source.split(" word(\"").chain(source.split("(word(\"")).skip(1).filter_map(|r| r.split('"').next()).collect();
        words.retain(|w| w.chars().all(|c| c.is_ascii_lowercase()));
        words.sort_unstable();
        words.dedup();
        assert_eq!(words, ["cons", "nil", "pkg", "pub", "seq", "super"]);
    }
}
