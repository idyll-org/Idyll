//! Changes to a program that change nothing of what it means. Each is made
//! to its text, at places its syntax gives ([`crate::written`]).

use crate::verdict::{Housed, OTHER};
use crate::written::{words, At, Is, Item, Spot, Written};
use idyllic::pipeline::{analyse_package, Deps, PackageSource};
use idyllic_ast::{Ctor, Decl, Icit, LTerm, Term};
use idyllic_span::Span;
use proptest::prelude::*;
use std::collections::BTreeSet;

/// What is done.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum How {
    /// `e` to `(case 0 of { _ -> e })`
    InCase,
    /// `e` to `(let { u = 0 } in e)`
    UnderLet,
    /// `e` to `(if True then e else e)`
    InBoth,
    /// `e` to `(e : t)`, `t` what its signature says
    Said,
    /// `e` to `(let { x : t; x = e } in x)`
    Named,
    /// `e` to `(let { f : () -> t; f u = e } in f ())`
    Local,
    /// `f p = e` to `f p = g () where { g : () -> t; g u = e }`
    Where,
    /// `e` to `(case D (e : t) of { D x -> x })`
    InData,
    /// `e` to `(case R { it = (e : t) } of { R { it = x } -> x })`
    InRecord,
    /// `e` to `(\(x : [1] t) -> x) e`
    Applied,
    /// `f x` to `x |> f`
    PipedTo,
    /// `f x` to `f <| x`
    PipedFrom,
    /// `f x` to `g x`, where `g = f`
    Alias,
    /// `f x` to `g x`, where `g a b = f a b`
    Through,
    /// a type `t` to `Same t`, where `Same a = a`
    TypeAlias,
    /// `t` to `(let { a : Type; a = t } in a)`
    TypeLet,
    /// `t` to `((case 0 of { _ -> t }) : Type)`
    TypeCase,
    /// a definition or a binder called something else
    Renamed,
    /// a binder called as another thing is that it does not hide a use of
    Hiding,
    /// something declared that has nothing to do with the rest
    Beside,
    /// a constructor of the program declared again, of another type
    Overloaded,
    /// two things declared in the other order
    Moved,
    /// a definition with the signature the checker shows for it
    Signed,
    /// the declarations in a module inside the file
    InModule,
    /// some of them in another module of the package
    InFile,
    /// some of them in another package
    InPackage,
    /// as `idyll fmt` sets it out
    SetOut,
}

use How::*;

/// What may be done to a program that is refused, with it refused still, and
/// for the same kinds of thing.
pub const REFUSED: &[How] = &[
    InCase, UnderLet, InBoth, Said, Named, Local, Where, InData, InRecord, Applied, PipedTo, PipedFrom, Alias, Through, TypeAlias, TypeLet, TypeCase, Renamed, Hiding, Beside, Overloaded, Moved,
    InModule, InFile, InPackage, SetOut,
];

/// And to one that is not, with it the same. Not `Overloaded`: a name by
/// itself may then not say which it is; nor `Alias`: `g = f` is found to use
/// what it is given any number of times, where `f` is found to use it once.
pub const ACCEPTED: &[How] = &[
    InCase, UnderLet, InBoth, Said, Named, Local, Where, InData, InRecord, Applied, PipedTo, PipedFrom, Through, TypeAlias, TypeLet, TypeCase, Renamed, Hiding, Beside, Moved, Signed, InModule, InFile,
    InPackage, SetOut,
];

/// One change, at a place: a number of any size, taken modulo how many
/// places there are when it is made.
#[derive(Clone, Copy, Debug)]
pub struct Edit {
    pub how: How,
    pub at: usize,
}

/// What a change comes to.
pub enum Done {
    Text(String),
    /// with things called something else: that, and what each is shown as
    /// without it
    Renamed { text: String, called: Vec<(String, String)> },
    Housed(Housed),
}

/// One to `most` changes.
pub fn edits(hows: Vec<How>, most: usize) -> impl Strategy<Value = Vec<Edit>> {
    let one = (prop::sample::select(hows), 0usize..100_000).prop_map(|(how, at)| Edit { how, at });
    prop::collection::vec(one, 1..=most)
}

fn pick<T>(mut from: Vec<T>, at: usize) -> Option<T> {
    let i = at.checked_rem(from.len())?;
    Some(from.swap_remove(i))
}

impl Edit {
    /// `w` with this done to it; `None` if there is nowhere to.
    pub fn apply(&self, w: &Written) -> Option<Done> {
        let at = self.at;
        let text = match self.how {
            InCase | UnderLet | InBoth => {
                // (what a `case` gives has to be known before its
                // alternatives are looked into)
                let known = |s: &Spot| self.how == UnderLet || s.at.is_some();
                let spot = pick(w.spots().into_iter().filter(known).collect(), at)?;
                let e = w.at(spot.span);
                let u = w.fresh("u");
                w.put(spot.span, &match self.how {
                    InCase => format!("(case 0 of {{ _ -> {e} }})"),
                    UnderLet => format!("(let {{ {u} = 0 }} in {e})"),
                    _ => format!("(if True then {e} else {e})"),
                })
            }
            Said | Named | Local | Where | InData | InRecord | Applied => around(self.how, w, at)?,
            PipedTo | PipedFrom => {
                let (call, f, x) = pick(w.calls().into_iter().filter(|(_, f, _)| plain(w, *f)).collect(), at)?;
                let (f, x) = (w.at(f), w.at(x));
                w.put(call, &if self.how == PipedTo { format!("({x} |> {f})") } else { format!("({f} <| {x})") })
            }
            Alias | Through => by_another(self.how, w, at)?,
            TypeAlias | TypeLet | TypeCase => {
                // (nor of what may be an addition, which would then not look one)
                let additions = w.additions();
                let of_one = |t: Span| additions.iter().any(|a| a.start <= t.start && t.end <= a.end);
                let span = pick(w.types().into_iter().filter(|(t, bound)| !of_one(*t) && computed(self.how, w, *t, bound) && !(self.how == TypeAlias && of_an_effect(w, *t))).collect(), at)?.0;
                let ty = w.at(span);
                let a = w.fresh("t");
                match self.how {
                    TypeLet => w.put(span, &format!("(let {{ {a} : Type; {a} = {ty} }} in {a})")),
                    TypeCase => w.put(span, &format!("((case 0 of {{ _ -> {ty} }}) : Type)")),
                    _ => {
                        let same = w.fresh("Same");
                        with(&w.put(span, &format!("({same} ({ty}))")), &format!("{same} : Type -> Type\n{same} {a} = {a}\n"), 0)
                    }
                }
            }
            Renamed | Hiding => return renamed(self.how, w, at),
            Beside => {
                let what = beside(w, at);
                let places = w.items().len() + 1;
                with(&w.text, &what, (at / BESIDE) % places)
            }
            Overloaded => overloaded(w, at)?,
            Moved => moved(w, at)?,
            Signed => return signed(w, at),
            InModule | InFile | InPackage => return housed(self.how, w, at).map(Done::Housed),
            SetOut => idyllic_format::format(&w.text).ok().filter(|t| *t != w.text)?,
        };
        (text != w.text).then_some(Done::Text(text))
    }
}

/// `text` with `item` before what is `place`th in it, but never after the
/// expression at its end.
fn with(text: &str, item: &str, place: usize) -> String {
    let w = Written::again(text.to_string()).map(|w| w.items()).unwrap_or_default();
    let last = w.iter().find(|i| i.is == Is::Body).map_or(text.len(), |i| i.span.start);
    let at = w.get(place).map_or(last, |i| i.span.start.min(last));
    format!("{}{item}{}", &text[..at], &text[at..])
}

/// Whether a type is one that a type variable may stand for: not `Type`, nor
/// one of the program's that is as large.
fn small(w: &Written, ty: &str) -> bool {
    let has_type = |t: &LTerm| words(w.at(t.span)).any(|w| w == "Type");
    let holds_one = |c: &Ctor| match c {
        Ctor::Fields(tys) => tys.iter().any(has_type),
        Ctor::Sig(ty) => has_type(ty),
    };
    let large = |x: &str| {
        let of = |d: &idyllic_ast::Data| d.kind.as_ref().is_some_and(|k| w.at(k.span).contains("Type 1")) || ((d.is_trait || d.fields.is_some()) && d.ctors.iter().any(|(_, c)| holds_one(c)));
        w.program.datas.iter().any(|d| d.node.name.node == x && of(&d.node))
    };
    // (and what a function works out may be one: `Ei a b = (c : Type) -> ..`;
    // or a variable stand for one)
    let gives_one = |x: &str| w.signature(x).is_some_and(|t| w.at(t.span).contains("Type 1")) || w.text.contains(&format!("{x} : Type 1"));
    !words(ty).any(|x| x == "Type" || x == "Effect" || large(x) || gives_one(x))
}

/// Whether a type may be put where it is worked out: it is a `Type`, and,
/// inside a `let` or a `case`, every variable in it is bound (one that is
/// not is bound before the whole signature, if it stands in it as it is).
fn computed(how: How, w: &Written, ty: Span, bound: &[String]) -> bool {
    let ty = w.at(ty);
    let lower = |x: &str| x.starts_with(|c: char| c.is_ascii_lowercase());
    let known = |x: &str| !lower(x) || bound.iter().any(|b| b == x) || w.signature(x).is_some();
    small(w, ty) && (how == How::TypeAlias || words(ty).all(known))
}

/// Whether `name` is one thing wherever it is, and not another's name too, in
/// some part of the program: what a function or an alternative is given.
fn is_one(w: &Written, name: &str) -> bool {
    occurrences(&w.text).is_some_and(|all| {
        let mut of = all.iter().filter(|(s, ..)| w.at(*s) == name).map(|(_, u, _)| *u);
        of.next().is_some_and(|first| of.all(|u| u == first))
    })
}

/// Whether a type is in what is not a signature, in a program with an effect,
/// which may be of data that then goes by a function:
/// `known_bug_an_effect_is_of_data_that_goes_by_a_function`.
fn of_an_effect(w: &Written, ty: Span) -> bool {
    !w.program.effects.is_empty() && w.items().iter().any(|i| i.is == Is::Other && i.span.start <= ty.start && ty.end <= i.span.end)
}

/// Whether what is called is a function of the program's own whose type does
/// not go by what it is given, as those `|>` takes: and does nothing `@many`,
/// which its row does not allow. Nor is it one that does not use what it is
/// given, which `|>` does; and nothing is written to be used once, as what
/// `|>` is given may be used more.
fn plain(w: &Written, f: Span) -> bool {
    let Some(mut ty) = words(w.at(f)).next().and_then(|name| w.signature(name)) else { return false };
    if w.has("many") || w.text.contains("[1]") || w.at(ty.span).contains("[0]") || !words(w.at(f)).next().is_some_and(|name| is_one(w, name)) || !small(w, w.at(ty.span)) {
        return false;
    }
    while let Term::Pi(x, _, _, dom, cod) = &ty.node {
        // (nor one that takes a function, whose own type may, and which has to
        // use what it is given just as often as is written)
        if w.at(w.whole(dom.span)).contains("->") {
            return false;
        }
        if x.as_ref().is_some_and(|x| words(w.at(cod.span)).any(|w| w == x.node)) {
            return false;
        }
        ty = cod;
    }
    true
}

/// What is put around an expression that says its type.
fn around(how: How, w: &Written, at: usize) -> Option<String> {
    let pure = |s: &Spot| s.at.as_ref().is_some_and(|a| a.row.is_none());
    let small = |s: &Spot| s.at.as_ref().is_some_and(|a| small(w, &a.ty));
    let fits = |s: &Spot| match how {
        Where => s.whole && s.at.is_some(),
        Said | Local => s.at.is_some(),
        Named => pure(s),
        _ => small(s),
    };
    let spot = pick(w.spots().into_iter().filter(fits).collect(), at)?;
    let At { ty, row } = spot.at.as_ref()?;
    let e = w.at(spot.span);
    let (x, u) = (w.fresh("x"), w.fresh("u"));
    // (a row is of the arrow before it: a function given back is one apart)
    let gives = if ty.contains("->") { format!("({ty})") } else { ty.clone() };
    let row = row.as_ref().map_or(String::new(), |r| format!(" ! {r}"));
    let put = |with: String| w.put(spot.span, &with);
    Some(match how {
        Said => put(format!("(({e}) : {ty})")),
        Named => put(format!("(let {{ {x} : {ty}; {x} = {e} }} in {x})")),
        Local => put(format!("(let {{ {x} : () -> {gives}{row}; {x} {u} = {e} }} in {x} ())")),
        Where => put(format!("{x} () where {{ {x} : () -> {gives}{row}; {x} {u} = {e} }}")),
        Applied => put(format!("((\\({x} : [1] {ty}) -> {x}) ({e}))")),
        // (all of it is taken: a part that is not makes how often it is used
        // `[0..1]`)
        InData => {
            let d = w.fresh("D");
            with(&put(format!("(case {d}.{d} (({e}) : {ty}) of {{ {d}.{d} {x} -> {x} }})")), &format!("data {d} ({u} : Type) = {d} {u}\n"), 0)
        }
        _ => {
            let (r, it) = (w.fresh("R"), w.fresh("it"));
            with(&put(format!("(case {r} {{ {it} = (({e}) : {ty}) }} of {{ {r} {{ {it} = {x} }} -> {x} }})")), &format!("record {r} ({u} : Type) = {{ {it} : {u} }}\n"), 0)
        }
    })
}

/// A call made of another definition, that is or calls the one it was of.
fn by_another(how: How, w: &Written, at: usize) -> Option<String> {
    let own = |f: &Span| {
        let name = words(w.at(*f)).next()?;
        is_one(w, name).then_some(())?;
        w.at(*f).starts_with(name).then_some(())?;
        w.signature(name).map(|ty| (name.to_string(), ty.clone()))
    };
    let calls: Vec<_> = w.calls().into_iter().filter_map(|(_, f, _)| Some((f, own(&f)?))).collect();
    let (f, (name, ty)) = pick(calls, at)?;
    let g = w.fresh("g");
    let sig = w.at(w.whole(ty.span)).to_string();
    // called as the signature calls what it takes, which the rest of the
    // type may go by; what is left to be found comes first there, and is
    // given too.
    let (mut args, mut found) = (String::new(), String::new());
    let mut ty = &ty;
    while let Term::Pi(x, icit, _, dom, cod) = &ty.node {
        let n = args.len();
        match (icit, x) {
            _ if how == Alias => break,
            // (one that takes something implicitly itself is given it as soon
            // as it is named)
            (Icit::Explicit, _) if w.at(w.whole(dom.span)).contains('{') => return None,
            (Icit::Implicit, Some(x)) if args.is_empty() => found += &format!(" {{{}}}", x.node),
            (Icit::Explicit, x) => args += &format!(" {}", x.as_ref().map_or(format!("a{n}{g}"), |x| x.node.clone())),
            _ => {}
        }
        ty = cod;
    }
    // (a variable it does not bind is bound before the rest, and is not one
    // of those given)
    let free = |x: &str| x.starts_with(|c: char| c.is_ascii_lowercase()) && w.signature(x).is_none() && !binds(&sig, x);
    if !found.is_empty() && words(&sig).any(free) {
        return None;
    }
    // (a signature may call two things it takes by one name)
    let mut given: Vec<&str> = words(&args).chain(words(&found)).collect();
    given.sort_unstable();
    given.windows(2).all(|two| two[0] != two[1]).then_some(())?;
    let called = w.put(Span::new(f.start, f.start + name.len()), &g);
    Some(with(&called, &format!("{g} : {sig}\n{g}{args} = {name}{found}{args}\n"), 0))
}

/// How many things there are to declare beside a program's own.
const BESIDE: usize = 7;

fn beside(w: &Written, at: usize) -> String {
    // (a trait's `a` is taken for a definition called `a`:
    // `known_bug_a_parameter_hides_a_definition`)
    let (t, f, a) = (w.fresh("T"), w.fresh("f"), w.fresh("a"));
    match at % BESIDE {
        0 => format!("data {t} = {t} Int | {t}N {t}\n"),
        1 => format!("{f} : Int -> Int\n{f} n = n + 1\n"),
        2 => format!("{f} = 1\n"),
        3 => format!("effect {t} where {{ {f} : () -> Int }}\n"),
        4 => format!("trait {t} ({a} : Type) where {{ {f} : {a} -> Int }}\ninstance {t} Int where {{ {f} n = n }}\n"),
        5 => format!("data {t} = {t}\ninstance Display {t} where {{ display x = \"\" }}\n"),
        _ => format!("module {t} where {{ {f} = 1 }}\n"),
    }
}

/// A constructor of the program's own declared by another type too, before
/// everything, both in scope by their bare name.
fn overloaded(w: &Written, at: usize) -> Option<String> {
    let mut ctors: Vec<(String, usize)> = Vec::new();
    for d in w.program.datas.iter().filter(|d| !d.node.is_trait && !d.node.codata && d.node.fields.is_none()) {
        for (c, is) in &d.node.ctors {
            // (one that is used by its bare name)
            let bare = w.text.contains(&format!("use {}.*", d.node.name.node));
            let fields = match is {
                idyllic_ast::Ctor::Fields(tys) => tys.len(),
                idyllic_ast::Ctor::Sig(_) => 1,
            };
            if bare && words(&c.node).next() == Some(c.node.as_str()) {
                ctors.push((c.node.clone(), fields));
            }
        }
    }
    let (c, fields) = pick(ctors, at)?;
    let t = w.fresh("T");
    Some(with(&w.text, &format!("data {t} = {c}{}\nuse {t}.*\n", " Int".repeat(fields)), 0))
}

/// Something declared put elsewhere. What it is does not go by where: but a
/// definition with no signature is not moved, as what an unknown in its type
/// is may be told by the first to use it.
fn moved(w: &Written, at: usize) -> Option<String> {
    let items = w.items();
    let text = |i: &Item| w.at(i.span);
    // (`@linear` is of the whole file, and is its first line)
    let may = |i: &Item| matches!(i.is, Is::Signed | Is::Other | Is::Module) && !text(i).starts_with("macro") && !text(i).starts_with("@linear");
    // (nor what a constructor's type matches on:
    // `known_bug_a_constructors_type_matches_on_a_later_type`)
    if items.iter().any(|i| i.is == Is::Other && text(i).starts_with("data") && (text(i).contains("let {") || text(i).contains("case "))) {
        return None;
    }
    let from = pick(items.iter().enumerate().filter(|(_, i)| may(i)).map(|(n, _)| n).collect(), at)?;
    let places: Vec<usize> = (0..items.len()).filter(|&n| n != from && may(&items[n])).collect();
    let to = pick(places, at / 7)?;
    let mut order: Vec<usize> = (0..items.len()).collect();
    order.swap(from, to);
    Some(order.iter().map(|&n| w.at(items[n].span)).collect())
}

/// A definition given the type the checker shows for it, for its signature
/// if it has one.
fn signed(w: &Written, at: usize) -> Option<Done> {
    let items: Vec<Item> = w.items().into_iter().filter(|i| i.defines.is_some()).collect();
    let types = crate::verdict::of(&Housed::One(w.text.clone()), false).types;
    let typed = |i: Item| {
        let name = i.defines.as_ref()?;
        let ty = types.get(name)?.clone();
        let from_std = |ty: &str, x: &str| x.starts_with(|c: char| c.is_ascii_lowercase()) && w.signature(x).is_none() && !binds(ty, x);
        // (what is unknown yet or has no name a program could use, and what
        // is given to what takes it implicitly, which is shown with no braces)
        let said = !ty.contains(['?', '#', '\n', '\\']) && !ty.contains("(instance ") && !words(&ty).any(|x| x == "_" && !ty.contains("(_ : ") || implicit(w, x) || from_std(&ty, x));
        // (nor that what goes into a `|>` is used once:
        // `known_bug_an_observation_gives_what_it_was_given_with_a_pipe`)
        let said = said && !(ty.contains("[1]") && w.text.contains("|>"));
        // (nor an operator before what it is given, with what that is of:
        // `known_bug_an_operator_is_shown_between_what_it_is_given`)
        let said = said && !ty.contains("(:");
        // (nor a constructor by its bare name, where that is not in scope)
        let bare = |d: &idyllic_ast::Data| !w.text.contains(&format!("use {}.*", d.name.node)) && d.ctors.iter().any(|(c, _)| words(&ty).any(|x| x == c.node) && c.node != d.name.node);
        (said && !w.program.datas.iter().any(|d| bare(&d.node))).then_some((i, ty))
    };
    let (item, mut ty) = pick(items.into_iter().filter_map(typed).collect(), at)?;
    // (`(_ : [1] a)` is not read as it is meant, and so each is given a name:
    // `known_bug_a_type_is_shown_as_it_is_written`)
    let a = w.fresh("a");
    let mut called = Vec::new();
    while ty.contains("(_ : ") {
        let name = format!("{a}{}", called.len());
        ty = ty.replacen("(_ : ", &format!("({name} : "), 1);
        called.push((name, "_".to_string()));
    }
    // (what it has already is no change; and a constructor of Std's is shown
    // by its own name, whatever is in scope)
    let unknown = |text: &str| crate::verdict::of(&Housed::One(text.to_string()), false).kinds.iter().any(|k| k.contains("not in scope"));
    let done = |text: String| (text != w.text && !unknown(&text)).then_some(Done::Renamed { text, called });
    let name = item.defines?;
    if let Some(old) = w.signature(&name) {
        return done(w.put(w.whole(old.span), &ty));
    }
    if item.is != Is::Unsigned {
        return None;
    }
    let name = if name.starts_with(|c: char| c.is_alphabetic() || c == '_') { name } else { format!("({name})") };
    // (an attribute goes before both)
    let before = w.at(item.span).split_inclusive('\n').take_while(|l| l.starts_with('@')).map(str::len).sum::<usize>();
    done(w.put(Span::at(item.span.start + before), &format!("{name} : {ty}\n")))
}

/// Whether the type shown binds `x`: a function in it that is not the
/// program's own is Std's, and may take what is not written.
fn binds(ty: &str, x: &str) -> bool {
    ["(", "{", " "].iter().any(|before| ty.contains(&format!("{before}{x} :")))
}

/// Whether something of the program's own called `x` takes what is not
/// written where it is used.
fn implicit(w: &Written, x: &str) -> bool {
    let braces = |t: &LTerm| w.at(t.span).contains('{') || w.at(t.span).contains("=>");
    let data = w.program.datas.iter().any(|d| {
        let methods = d.node.is_trait && d.node.ctors.iter().any(|(_, c)| matches!(c, Ctor::Sig(t) if words(w.at(t.span)).any(|w| w == x)));
        let fields = d.node.fields.iter().flatten().any(|f| f.node == x);
        methods || fields || (d.node.name.node == x && d.node.kind.as_ref().is_some_and(|k| braces(k) || words(w.at(k.span)).any(|w| w.starts_with(|c: char| c.is_ascii_lowercase()))))
    });
    let lower = |t: &LTerm| words(w.at(t.span)).any(|w| w.starts_with(|c: char| c.is_ascii_lowercase()));
    data || w.signature(x).is_some_and(|t| braces(t) || lower(t))
}

/// Each name written in the program, by what it is of, and whether it is
/// bound there; `None` if the names are not all in order.
fn occurrences(text: &str) -> Option<Vec<(Span, usize, bool)>> {
    let read = analyse_package(&PackageSource::single("Main", "Main.idl", text), Deps::default(), false);
    if read.diagnostics.iter().any(|d| d.is_error()) {
        return None;
    }
    let mut all: Vec<_> = read.occurrences.iter().filter(|o| o.span.end <= text.len() && !o.span.is_empty()).map(|o| (o.span, o.unique, o.binds)).collect();
    all.sort();
    all.dedup();
    Some(all)
}

/// `all`, each thing by which of them it is first, so that two programs that
/// differ in names alone are the same.
fn resolved(all: &[(Span, usize, bool)], own: impl Fn(usize) -> bool) -> Vec<(usize, bool)> {
    let mut seen: Vec<usize> = Vec::new();
    all.iter()
        .map(|&(_, u, binds)| {
            if !own(u) {
                return (usize::MAX - u, binds);
            }
            let i = seen.iter().position(|&v| v == u).unwrap_or_else(|| {
                seen.push(u);
                seen.len() - 1
            });
            (i, binds)
        })
        .collect()
}

/// Whether Std or the prelude has a constructor of this name.
fn is_a_constructor_of_std(name: &str) -> bool {
    thread_local!(static NAMES: BTreeSet<String> = {
        let std = idyllic::stdlib::compiled();
        let ctors: BTreeSet<usize> = std.ctors.iter().map(|(u, _)| *u).collect();
        std.symbols.iter().filter(|(u, ..)| ctors.contains(u)).map(|(_, _, path)| path.rsplit('.').next().unwrap_or(path).to_string()).collect()
    });
    NAMES.with(|names| names.contains(name))
}

/// One thing the program names called something else, everywhere it is
/// named: something new, or, for a local one, as something else there is
/// that is not meant where it would be hidden.
fn renamed(how: How, w: &Written, at: usize) -> Option<Done> {
    let all = occurrences(&w.text)?;
    let plain = |t: &str| t.starts_with(|c: char| c.is_ascii_alphabetic()) && words(t).next() == Some(t);
    let bound: BTreeSet<usize> = all.iter().filter(|(s, _, binds)| *binds && plain(w.at(*s))).map(|(_, u, _)| *u).collect();
    let top: BTreeSet<&str> = w.program.decls.iter().filter_map(|d| match &d.node {
        Decl::Sig(x, _) | Decl::Native(x, _) | Decl::Def(x, ..) => Some(x.node.as_str()),
    })
    .collect();
    let local = |u: &usize| all.iter().any(|(s, v, _)| v == u && !top.contains(w.at(*s)) && w.at(*s).starts_with(|c: char| c.is_ascii_lowercase()));
    // (whose name says what type it has)
    let is_main = |u: &usize| all.iter().any(|(s, v, _)| v == u && w.at(*s) == "main");
    let from: Vec<usize> = bound.into_iter().filter(|u| if how == Renamed { !is_main(u) } else { local(u) }).collect();
    let u = pick(from, at)?;
    let old = all.iter().find(|(_, v, binds)| *v == u && *binds).map(|(s, ..)| w.at(*s).to_string())?;
    let upper = old.starts_with(|c: char| c.is_ascii_uppercase());
    // (which of two a constructor's name is, is told by the types, later: of
    // two here, or of one here and one of Std's, which a `use` may bring in)
    if upper && (all.iter().any(|(s, v, binds)| *binds && *v != u && w.at(*s) == old) || is_a_constructor_of_std(&old)) {
        return None;
    }
    // a field is also bound where a pattern has it for a name
    let new = match how {
        Renamed => w.fresh(if upper { "New" } else { "new" }),
        _ => {
            let others: BTreeSet<&str> = all.iter().map(|(s, ..)| w.at(*s)).filter(|t| plain(t) && t.starts_with(|c: char| c.is_ascii_lowercase()) && *t != old).chain(["map", "fst", "negate"]).collect();
            pick(others.into_iter().collect(), at / 31)?.to_string()
        }
    };
    let mut text = w.text.clone();
    for (s, v, _) in all.iter().rev() {
        if *v != u {
            continue;
        }
        let there = w.at(*s);
        // `T.C` is `C`, after what it is of
        let path = there.strip_suffix(old.as_str()).filter(|p| p.is_empty() || p.ends_with('.'))?;
        text.replace_range(s.range(), &format!("{path}{new}"));
    }
    let first = idyllic_builtins::FIRST_USER_UNIQUE;
    let own = |u: usize| u >= first.max(idyllic::stdlib::compiled().uniques.end);
    // the same names mean the same things
    (resolved(&occurrences(&text)?, own) == resolved(&all, own)).then_some(if how == Renamed { Done::Renamed { text, called: vec![(new, old)] } } else { Done::Text(text) })
}

/// The names something declares, and those it is part of the program's by.
fn declares(w: &Written, item: &Item) -> BTreeSet<String> {
    let here = |x: &idyllic_ast::Ident| item.span.start <= x.span.start && x.span.end <= item.span.end;
    let mut out = BTreeSet::new();
    let mut add = |x: &idyllic_ast::Ident| {
        if here(x) {
            out.insert(x.node.clone());
        }
    };
    for d in &w.program.datas {
        add(&d.node.name);
        d.node.ctors.iter().for_each(|(c, _)| add(c));
        d.node.fields.iter().flatten().for_each(&mut add);
    }
    for e in &w.program.effects {
        add(&e.node.name);
        e.node.ops.iter().for_each(|o| add(&o.name));
    }
    if let Some((name, _)) = w.at(item.span).trim_start_matches("@terminating\n").strip_prefix("instance ").and_then(|i| i.split_once(" : ")) {
        out.insert(name.to_string());
    }
    if item.is != Is::Other {
        out.extend(item.defines.clone());
    } else if !w.at(item.span).contains("instance") {
        for d in &w.program.decls {
            if let Decl::Sig(x, _) | Decl::Def(x, ..) = &d.node {
                if here(x) {
                    out.insert(x.node.clone());
                }
            }
        }
    }
    out
}

/// Some of what is declared, with everything it goes by, in a module of its
/// own that the rest uses.
fn housed(how: How, w: &Written, at: usize) -> Option<Housed> {
    let items = w.items();
    let text = |i: &Item| w.at(i.span);
    // (a module inside a file, and an attribute of the whole of it, are not
    // taken apart)
    if items.iter().any(|i| i.is == Is::Module || ["macro", "@linear"].iter().any(|a| text(i).starts_with(a)) || attribute_alone(text(i))) {
        return None;
    }
    // (nor is a type with a recursion in it, by another module:
    // `known_bug_a_recursion_in_a_type_is_worked_out_in_another_module`)
    if how != InModule && items.iter().any(|i| i.is == Is::Other && text(i).starts_with("data") && text(i).contains("let {")) {
        return None;
    }
    let names: Vec<BTreeSet<String>> = items.iter().map(|i| declares(w, i)).collect();
    let uses: Vec<BTreeSet<&str>> = items.iter().map(|i| mentions(text(i)).collect()).collect();
    let on = |a: usize, b: usize| a != b && names[b].iter().any(|n| uses[a].contains(n.as_str()));
    // (`main` is the program's own, in its root)
    let may: Vec<usize> = (0..items.len()).filter(|&i| !matches!(items[i].is, Is::Use | Is::Body) && items[i].defines.as_deref() != Some("main")).collect();
    let instance = |i: usize| text(&items[i]).trim_start_matches("@terminating\n").starts_with("instance");
    let mut first: BTreeSet<usize> = BTreeSet::new();
    let every = how == InModule;
    first.extend(if every { may.clone() } else { vec![pick(may.clone(), at)?] });
    // what those go by; an instance goes where its trait and its type are
    loop {
        let more: Vec<usize> = may
            .iter()
            .copied()
            .filter(|i| !first.contains(i))
            .filter(|&i| {
                let needed = first.iter().any(|&f| on(f, i));
                let head: BTreeSet<&str> = words(text(&items[i]).split(" where").next().unwrap_or("")).collect();
                let mut of = may.iter().filter(|&&j| j != i && names[j].iter().any(|n| head.contains(n.as_str())));
                needed || (instance(i) && of.all(|j| first.contains(j)))
            })
            .collect();
        if more.is_empty() {
            break;
        }
        first.extend(more);
    }
    let declared: BTreeSet<&str> = first.iter().flat_map(|&i| names[i].iter().map(String::as_str)).collect();
    let of_first = |i: &Item| words(text(i)).nth(1).is_some_and(|head| declared.contains(head));
    let theirs = |i: &Item| {
        let head = words(text(i)).nth(1).unwrap_or("");
        items.iter().zip(&names).any(|(j, n)| j.is != Is::Use && n.contains(head))
    };
    let mut other = String::new();
    let mut root = format!("use {OTHER}.*\n");
    for (n, i) in items.iter().enumerate() {
        match i.is {
            Is::Use => {
                if of_first(i) {
                    other += text(i);
                    root += &text(i).replacen("use ", &format!("use {OTHER}."), 1);
                } else {
                    // (another package's)
                    if !theirs(i) {
                        other += text(i);
                    }
                    root += text(i);
                }
            }
            _ if first.contains(&n) => {
                let fixity = text(i).starts_with("infix");
                other += &if (instance(n) && names[n].is_empty()) || fixity || text(i).starts_with("@pub") { text(i).to_string() } else { format!("@pub\n{}", text(i)) };
            }
            _ => root += text(i),
        }
    }
    Some(match how {
        InFile => Housed::Modules { root, other },
        InPackage => Housed::Packages { root, other },
        _ => {
            let mut inside = String::new();
            for line in other.trim_end().split('\n') {
                let sep = if inside.is_empty() { "" } else if line.starts_with(' ') { "\n" } else { "\n; " };
                inside += &format!("{sep}{line}");
            }
            Housed::One(format!("module {OTHER} where {{ {inside} }}\n{root}"))
        }
    })
}

/// The names in `text`, operators among them.
fn mentions(text: &str) -> impl Iterator<Item = &str> {
    let operators = text.split(|c: char| !"!$%&*+./<=>?@|\\~:^-".contains(c)).filter(|w| !w.is_empty());
    words(text).chain(operators)
}

fn attribute_alone(text: &str) -> bool {
    text.lines().all(|l| l.starts_with('@') || l.is_empty())
}
