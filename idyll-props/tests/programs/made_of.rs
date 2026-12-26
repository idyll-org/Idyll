//! What made-up programs are made of: a property of all of them says nothing
//! of what none has in it.

use super::*;
use idyll_props::generate::syntax::*;
use idyll_props::generate::Programs;
use std::collections::BTreeMap;

/// What programs are to have in them.
const THINGS: &[&str] = &[
    "a field of a type of the constructor's own",
    "a function given one of its arguments later",
    "a constructor given one of its fields later",
    "a constructor of only some of its type's arguments",
    "a constructor that is its record's",
    "a type worked out from a value",
    "a type variable written at a call",
    "a function of any effects",
    "a function that wants an instance",
    "an instance that wants an instance",
    "a method called",
    "an erased argument",
    "a literal pattern",
    "an as-pattern",
    "a pattern in a pattern",
    "a guard on a case",
    "a guard on an equation",
    "a function of several equations",
    "a where",
    "a local function",
    "a local function that is generic",
    "a function made and called where it is",
    "a pipe",
    "a codata value",
    "a codata value observed",
    "a Vec",
    "an array",
    "a hole in a string",
    "a field of a record",
    "a record with another field",
    "an effect with a type",
    "a handler",
    "a handler that never goes on",
    "a handler that goes on once",
    "a handler that goes on twice",
    "a handler under a handler",
];

/// The things `program` has in it.
fn has(program: &Program) -> Vec<&'static str> {
    let mut has = Vec::new();
    let data = |id: Id| program.datas.iter().find(|d| d.id == id);
    for d in &program.datas {
        for c in &d.ctors {
            has.extend((!c.vars.is_empty() && !c.fields.is_empty()).then_some("a field of a type of the constructor's own"));
            let same = c.gives.iter().zip(&d.params).all(|(g, p)| *g == Ty::Var(*p));
            has.extend((d.style == Style::Indexed && !same && !d.params.is_empty()).then_some("a constructor of only some of its type's arguments"));
        }
    }
    has.extend(program.effects.iter().any(|e| !e.params.is_empty()).then_some("an effect with a type"));
    has.extend(program.instances.iter().any(|i| !i.wants.is_empty()).then_some("an instance that wants an instance"));
    let arity = |id: Id| program.defs.iter().find(|d| d.sig.id == id).map(|d| d.sig.params.len());
    let mut pieces = |piece: Piece<'_>| match piece {
        Piece::Term(t) => match &*t.is {
            Is::Def { written: true, at, .. } if !at.is_empty() => has.push("a type variable written at a call"),
            Is::Method { .. } => has.push("a method called"),
            Is::App(f, args) => match &*f.is {
                Is::Lam(..) => has.push("a function made and called where it is"),
                Is::Def { def, .. } if arity(*def).is_some_and(|n| args.len() < n) => has.push("a function given one of its arguments later"),
                _ => {}
            },
            Is::Pipe(..) => has.push("a pipe"),
            Is::Ctor { data: d, ctor, args } => {
                let fields = data(*d).map(|d| d.ctors[*ctor].fields.len());
                has.extend(fields.is_some_and(|n| args.len() < n).then_some("a constructor given one of its fields later"));
                has.extend(data(*d).is_some_and(|d| d.style == Style::Record).then_some("a constructor that is its record's"));
            }
            Is::Array(_) => has.push("an array"),
            Is::Vec(_) => has.push("a Vec"),
            Is::Holes(..) => has.push("a hole in a string"),
            Is::Case(_, alts) => {
                has.extend(alts.iter().any(|a| a.guard.is_some()).then_some("a guard on a case"));
                alts.iter().for_each(|a| patterns(&a.pat, &mut has));
            }
            Is::Let(locals, _) => locals.iter().for_each(|l| local(l, &mut has)),
            Is::Field(..) => has.push("a field of a record"),
            Is::Update(..) => has.push("a record with another field"),
            Is::Cocase(_) => has.push("a codata value"),
            Is::Observe(..) => has.push("a codata value observed"),
            Is::Handle { body, clauses, .. } => {
                has.push("a handler");
                let mut inside = false;
                walk(Piece::Term(&mut body.clone()), &mut |p| inside |= matches!(p, Piece::Term(t) if matches!(*t.is, Is::Handle { .. })));
                has.extend(inside.then_some("a handler under a handler"));
                for c in clauses {
                    let mut goes_on = 0;
                    let is_it = |t: &Term| matches!(*t.is, Is::Var(x) if x == c.resume);
                    walk(Piece::Term(&mut c.body.clone()), &mut |p| goes_on += usize::from(matches!(p, Piece::Term(t) if is_it(t))));
                    has.push(match goes_on {
                        0 => "a handler that never goes on",
                        1 => "a handler that goes on once",
                        _ => "a handler that goes on twice",
                    });
                }
            }
            _ => {}
        },
        Piece::Body(b) => {
            has.extend((!b.guards.is_empty()).then_some("a guard on an equation"));
            has.extend((!b.locals.is_empty()).then_some("a where"));
            b.locals.iter().for_each(|l| local(l, &mut has));
        }
    };
    program.clone().walk(&mut pieces);
    for d in &program.defs {
        function(d, &mut has);
    }
    has
}

fn function(d: &Def, has: &mut Vec<&'static str>) {
    let sig = &d.sig;
    let of_a_value = |t: &Ty| matches!(t, Ty::Of(_));
    has.extend((sig.gives.any(&of_a_value) || sig.params.iter().any(|p| p.arg.ty.any(&of_a_value))).then_some("a type worked out from a value"));
    has.extend(sig.params.iter().any(|p| p.arg.erased).then_some("an erased argument"));
    has.extend(sig.row_var.is_some().then_some("a function of any effects"));
    has.extend((!sig.wants.is_empty()).then_some("a function that wants an instance"));
    has.extend((d.eqs.len() > 1).then_some("a function of several equations"));
    d.eqs.iter().flat_map(|e| &e.pats).for_each(|p| patterns(p, has));
}

fn local(l: &Local, has: &mut Vec<&'static str>) {
    if let Local::Def(d) = l {
        has.push("a local function");
        has.extend((!d.sig.vars.is_empty()).then_some("a local function that is generic"));
        function(d, has);
    }
}

fn patterns(p: &Pat, has: &mut Vec<&'static str>) {
    let inside: Vec<&Pat> = match p {
        Pat::Var(_) => vec![],
        Pat::Lit(_) => return has.push("a literal pattern"),
        Pat::Pair(a, b) => vec![a, b],
        Pat::Ctor { args, .. } => args.iter().collect(),
        Pat::As(_, p) => {
            has.push("an as-pattern");
            return patterns(p, has);
        }
    };
    has.extend(inside.iter().any(|p| !matches!(p, Pat::Var(_))).then_some("a pattern in a pattern"));
    inside.into_iter().for_each(|p| patterns(p, has));
}

/// Enough programs have each thing in them.
#[test]
fn made_up_programs_have_everything_in_them() {
    let with: RefCell<BTreeMap<&str, u32>> = RefCell::new(THINGS.iter().map(|t| (*t, 0)).collect());
    let show = |b: &Batch| b.text();
    holds("made_up_programs_have_everything_in_them", 300, Programs { each: 1, on: On::Any }, show, |b| {
        let mut has = has(&b.0[0]);
        has.sort();
        has.dedup();
        for thing in has {
            *with.borrow_mut().get_mut(thing).ok_or(format!("{thing} is not one of THINGS"))? += 1;
        }
        Ok(())
    });
    let (with, programs) = (with.into_inner(), 300 * check::times() as u32);
    eprintln!("of {programs} programs: {with:#?}");
    let few: Vec<String> = with.iter().filter(|(_, n)| **n < programs / 33).map(|(thing, n)| format!("{thing}: {n}")).collect();
    assert!(few.is_empty(), "few of {programs} programs have these:\n{}", few.join("\n"));
}
