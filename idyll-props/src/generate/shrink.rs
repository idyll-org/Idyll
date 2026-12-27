//! Making a program that fails smaller, a piece at a time: a batch down to
//! one of its programs, then a term down to one inside it of the same type,
//! or to a literal, and what is defined and not used left out. What comes of
//! it is a program as well typed as the first.

use super::syntax::*;
use super::Batch;
use proptest::strategy::ValueTree;
use std::collections::VecDeque;

/// A batch, and the smaller ones there are to try.
#[derive(Debug)]
pub struct Smaller {
    /// the smallest known to fail
    best: Batch,
    trying: Option<Batch>,
    /// the piece looked at, counting from the first, and what may be put in
    /// its place
    at: usize,
    left: VecDeque<Change>,
    /// whether anything changed since the first piece was looked at
    changed: bool,
    /// (the programs of a batch are tried alone first)
    alone: usize,
}

/// What may be done to one piece.
#[derive(Clone, Debug)]
enum Change {
    Term(Term),
    Body(Body),
}

impl Smaller {
    pub fn new(batch: Batch) -> Smaller {
        Smaller { best: batch, trying: None, at: 0, left: VecDeque::new(), changed: false, alone: 0 }
    }

    /// The next smaller one to try, if there is one.
    fn next(&mut self) -> bool {
        if self.best.0.len() > 1 {
            // one alone; and if none fails so, they are left together
            self.trying = self.best.0.get(self.alone).map(|p| Batch(vec![p.clone()]));
            self.alone += 1;
            return self.trying.is_some();
        }
        loop {
            if let Some(change) = self.left.pop_front() {
                let mut program = self.best.0[0].clone();
                change_at(&mut program, self.at, change);
                self.trying = Some(Batch(vec![program]));
                return true;
            }
            self.at += 1;
            if !self.look() {
                if !self.changed {
                    return false;
                }
                self.changed = false;
                self.at = 0;
                self.look();
            }
        }
    }

    /// What may be done to the piece looked at; whether there is one.
    fn look(&mut self) -> bool {
        let mut found = None;
        let mut program = self.best.0[0].clone();
        let once = program.once.clone();
        piece(&mut program, self.at, &mut |p| {
            found = Some(match p {
                Piece::Term(t) => of_term(t, &once).into_iter().map(Change::Term).collect(),
                Piece::Body(b) => of_body(b).into_iter().map(Change::Body).collect(),
            });
        });
        self.left = found.clone().unwrap_or_default();
        found.is_some()
    }
}

impl ValueTree for Smaller {
    type Value = Batch;

    fn current(&self) -> Batch {
        self.trying.as_ref().unwrap_or(&self.best).clone()
    }

    fn simplify(&mut self) -> bool {
        match self.trying.take() {
            // it fails too: go on from it, at the same place
            Some(smaller) => {
                let alone = smaller.0.len() < self.best.0.len();
                self.best = smaller;
                self.changed = true;
                if alone {
                    self.at = 0;
                }
                self.look();
            }
            None if self.best.0.len() == 1 => {
                self.look();
            }
            None => {}
        }
        self.next()
    }

    fn complicate(&mut self) -> bool {
        self.trying = None;
        self.next()
    }
}

/// Everything of a program that can be made smaller, but what it declares
/// that nothing uses, which is not written.
fn pieces(p: &mut Program, see: &mut dyn FnMut(Piece<'_>)) {
    walk(Piece::Term(&mut p.main), see);
    for d in &mut p.defs {
        for e in &mut d.eqs {
            walk(Piece::Body(&mut e.body), see);
        }
    }
    for e in p.instances.iter_mut().flat_map(|i| &mut i.methods).flatten() {
        walk(Piece::Body(&mut e.body), see);
    }
}

fn piece(p: &mut Program, at: usize, see: &mut dyn FnMut(Piece<'_>)) {
    let mut n = 0;
    pieces(p, &mut |piece| {
        if n == at {
            see(piece);
        }
        n += 1;
    });
}

fn change_at(p: &mut Program, at: usize, change: Change) {
    let mut change = Some(change);
    piece(p, at, &mut |piece| match (piece, change.take()) {
        (Piece::Term(t), Some(Change::Term(new))) => *t = new,
        (Piece::Body(b), Some(Change::Body(new))) => *b = new,
        _ => unreachable!("a piece is what it was"),
    });
}

/// The simplest value of a type, if it can be written with nothing in scope.
pub fn simplest(t: &Ty) -> Option<Term> {
    let is = match t {
        Ty::Int | Ty::Word(_) => Is::Lit(Lit::Int(0)),
        Ty::Float | Ty::Float32 => Is::Lit(Lit::Float(0.0)),
        Ty::Bool => Is::Lit(Lit::Bool(true)),
        Ty::Char => Is::Lit(Lit::Char('a')),
        Ty::Str => Is::Lit(Lit::Str(String::new())),
        Ty::Unit => Is::Lit(Lit::Unit),
        Ty::Pair(a, b) => Is::Pair(simplest(a)?, simplest(b)?),
        Ty::Data(data @ (MAYBE | LIST), _) => Is::Ctor { data: *data, ctor: 0, args: Vec::new() },
        Ty::Array(a) => Is::Array(vec![simplest(a)?, simplest(a)?]),
        _ => return None,
    };
    Some(term(t.clone(), is))
}

/// Smaller terms of the same type, the smallest first.
fn of_term(t: &mut Term, once: &[Id]) -> VecDeque<Term> {
    let mut out = VecDeque::new();
    if let Some(s) = simplest(&t.ty) {
        if s.size() < t.size() || matches!((&*t.is, &*s.is), (Is::Lit(a), Is::Lit(b)) if a != b) {
            out.push_back(s);
        }
    }
    if let Is::Lit(Lit::Int(n)) = *t.is {
        for smaller in [1, n / 2] {
            if smaller != n && n.unsigned_abs() > 1 {
                out.push_back(term(t.ty.clone(), Is::Lit(Lit::Int(smaller))));
            }
        }
    }
    let uses = t.uses();
    // those inside it, but for what is typed knowing more than is known here
    let mut inside: Vec<Term> = Vec::new();
    fn look(t: &mut Term, ty: &Ty, uses: &Uses, first: bool, inside: &mut Vec<Term>) {
        // (nor those that are given where nothing is worked out)
        if matches!(*t.is, Is::Erased(_)) {
            return;
        }
        if !first && t.ty == *ty && t.uses().within(uses) {
            inside.push(t.clone());
        }
        let told = matches!(&*t.is, Is::Case(_, alts) if alts.iter().any(|a| a.pat.tells_a_tag()));
        let mut n = 0;
        t.under(&mut |p| {
            // (what is matched on is typed as what is around it)
            if told && n > 0 {
                return;
            }
            n += 1;
            match p {
                Piece::Term(t) => look(t, ty, uses, false, inside),
                Piece::Body(b) => b.under(&mut |p| {
                    if let Piece::Term(t) = p {
                        look(t, ty, uses, false, inside);
                    }
                }),
            }
        });
    }
    let ty = t.ty.clone();
    look(t, &ty, &uses, true, &mut inside);
    inside.sort_by_key(Term::size);
    out.extend(inside);
    match &*t.is {
        Is::Let(locals, e) => {
            for i in 0..locals.len() {
                let mut fewer = locals.clone();
                let gone = fewer.remove(i).binds();
                let rest = if fewer.is_empty() { e.clone() } else { term(t.ty.clone(), Is::Let(fewer, e.clone())) };
                if gone.iter().all(|x| !rest.uses().names.contains(x)) {
                    out.push_back(rest);
                }
            }
        }
        Is::Case(e, alts) => {
            for (i, a) in alts.iter().enumerate() {
                if a.guard.is_some() {
                    let mut fewer = alts.clone();
                    fewer.remove(i);
                    out.push_back(term(t.ty.clone(), Is::Case(e.clone(), fewer)));
                }
            }
        }
        Is::Ctor { data: LIST, args, .. } | Is::Vec(args) | Is::Array(args) if args.len() > 2 => {
            for i in 0..args.len() {
                let mut fewer = args.clone();
                fewer.remove(i);
                if matches!(*t.is, Is::Array(_)) {
                    out.push_back(term(t.ty.clone(), Is::Array(fewer)));
                }
            }
        }
        Is::Pipe(x, f) => out.push_back(term(t.ty.clone(), Is::App(f.clone(), vec![x.clone()]))),
        Is::Holes(a, e, b) if !(a.is_empty() && b.is_empty()) => out.push_back(term(t.ty.clone(), Is::Holes(String::new(), e.clone(), String::new()))),
        _ => {}
    }
    // (what is to be used once still is)
    out.retain(|new| {
        let kept = new.uses().names;
        once.iter().all(|x| kept.contains(x) || !uses.names.contains(x))
    });
    out
}

fn of_body(b: &mut Body) -> VecDeque<Body> {
    let mut out = VecDeque::new();
    if let Some(s) = simplest(&b.last.ty) {
        if s.size() < b.last.size() || !b.guards.is_empty() || !b.locals.is_empty() {
            out.push_back(Body { guards: vec![], last: s, locals: vec![] });
        }
    }
    for i in 0..b.guards.len() {
        let mut fewer = b.clone();
        fewer.guards.remove(i);
        out.push_back(fewer);
    }
    for i in 0..b.locals.len() {
        let mut fewer = b.clone();
        let gone = fewer.locals.remove(i).binds();
        let mut uses = Uses::default();
        uses.body(&mut fewer.clone());
        if gone.iter().all(|x| !uses.names.contains(x)) {
            out.push_back(fewer);
        }
    }
    out
}
