//! What a made-up program is: a small language of its own, every term of
//! which says its type, so that one can be put in the place of another, and
//! so that whoever prints it knows where a type has to be written.
//!
//! What a program declares is found by number ([`Id`]), never by name: names
//! are given as it is printed (`print.rs`).

use idyllic_builtins::Width;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

pub type Id = u32;

/// `Maybe` and `List`, which every program has: the numbers of the data
/// types a program declares come after them.
pub const MAYBE: Id = 0;
pub const LIST: Id = 1;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Ty {
    Int,
    Word(Width),
    Float,
    Float32,
    Bool,
    Char,
    Str,
    Unit,
    Pair(Rc<Ty>, Rc<Ty>),
    Array(Rc<Ty>),
    Ref(Rc<Ty>),
    Data(Id, Vec<Ty>),
    /// a codata type
    Co(Id, Vec<Ty>),
    /// `Vec n a`, `n` written out
    Vec(usize, Rc<Ty>),
    Var(Id),
    /// the program's enumeration of three, which [`Ty::Of`] is a family over
    Tag,
    /// `Of t`, of a variable `t : Tag`
    Of(Id),
    /// a function: what it takes, what it gives, and what it may perform
    Fun(Vec<Arg>, Rc<Ty>, Row),
}

/// What a function takes, or a constructor has: its type, and whether it is
/// erased, `(x : [0] a)`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Arg {
    pub ty: Ty,
    pub erased: bool,
}

/// The effects of a function: some of the program's, `Mut`, and a variable.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Row {
    /// in the order of their numbers, one of each at most
    pub effects: Vec<(Id, Vec<Ty>)>,
    pub mutates: bool,
    pub var: Option<Id>,
}

impl Row {
    pub fn is_empty(&self) -> bool {
        *self == Row::default()
    }

    pub fn has(&self, effect: Id) -> bool {
        self.effects.iter().any(|(e, _)| *e == effect)
    }

    pub fn with(&self, effect: Id, args: Vec<Ty>) -> Row {
        let mut row = self.clone();
        row.effects.push((effect, args));
        row.effects.sort_by_key(|(e, _)| *e);
        row
    }

    /// Whether what has this row may be run where `other` is allowed.
    pub fn within(&self, other: &Row) -> bool {
        self.effects.iter().all(|e| other.effects.contains(e)) && (!self.mutates || other.mutates) && (self.var.is_none() || self.var == other.var)
    }
}

/// A type said of one argument, as most are.
pub fn arg(ty: Ty) -> Arg {
    Arg { ty, erased: false }
}

pub fn maybe(a: Ty) -> Ty {
    Ty::Data(MAYBE, vec![a])
}

pub fn list(a: Ty) -> Ty {
    Ty::Data(LIST, vec![a])
}

pub fn pair(a: Ty, b: Ty) -> Ty {
    Ty::Pair(Rc::new(a), Rc::new(b))
}

pub fn fun(args: Vec<Ty>, gives: Ty) -> Ty {
    Ty::Fun(args.into_iter().map(arg).collect(), Rc::new(gives), Row::default())
}

/// `Of t`'s `t`, where it is known, and where it is another variable.
#[derive(Clone, Debug, PartialEq)]
pub enum TagIs {
    Known(usize),
    Var(Id),
}

/// What the variables of a type stand for.
#[derive(Clone, Debug, Default)]
pub struct Sub {
    pub types: HashMap<Id, Ty>,
    pub tags: HashMap<Id, TagIs>,
    pub rows: HashMap<Id, Row>,
    /// what `Of` is at each tag
    pub of: Vec<Ty>,
}

impl Sub {
    pub fn types(params: &[Id], args: &[Ty]) -> Sub {
        Sub { types: params.iter().copied().zip(args.iter().cloned()).collect(), ..Sub::default() }
    }

    pub fn ty(&self, t: &Ty) -> Ty {
        let rc = |t: &Rc<Ty>| Rc::new(self.ty(t));
        match t {
            Ty::Pair(a, b) => Ty::Pair(rc(a), rc(b)),
            Ty::Array(a) => Ty::Array(rc(a)),
            Ty::Ref(a) => Ty::Ref(rc(a)),
            Ty::Vec(n, a) => Ty::Vec(*n, rc(a)),
            Ty::Data(d, args) => Ty::Data(*d, args.iter().map(|a| self.ty(a)).collect()),
            Ty::Co(d, args) => Ty::Co(*d, args.iter().map(|a| self.ty(a)).collect()),
            Ty::Var(v) => self.types.get(v).cloned().unwrap_or(Ty::Var(*v)),
            Ty::Of(t) => match self.tags.get(t) {
                Some(TagIs::Known(n)) => self.of[*n].clone(),
                Some(TagIs::Var(u)) => Ty::Of(*u),
                None => Ty::Of(*t),
            },
            Ty::Fun(args, gives, row) => {
                let args = args.iter().map(|a| Arg { ty: self.ty(&a.ty), erased: a.erased }).collect();
                Ty::Fun(args, rc(gives), self.row(row))
            }
            other => other.clone(),
        }
    }

    pub fn row(&self, row: &Row) -> Row {
        let mut out = Row { effects: Vec::new(), mutates: row.mutates, var: row.var };
        if let Some(more) = row.var.and_then(|v| self.rows.get(&v)) {
            out = more.clone();
            out.mutates |= row.mutates;
        }
        for (e, args) in &row.effects {
            out = out.with(*e, args.iter().map(|a| self.ty(a)).collect());
        }
        out
    }
}

/// Make `from`, whose variables are those in `free`, the type `to`, as far as
/// what is known of them in `sub` allows.
pub fn matches(from: &Ty, to: &Ty, free: &[Id], sub: &mut Sub) -> bool {
    match (from, to) {
        (Ty::Var(v), _) if free.contains(v) => match sub.types.get(v) {
            Some(known) => known == to,
            None => {
                sub.types.insert(*v, to.clone());
                true
            }
        },
        (Ty::Of(t), _) if free.contains(t) => match (sub.tags.get(t), to) {
            (Some(TagIs::Known(n)), _) => sub.of[*n] == *to,
            (Some(TagIs::Var(u)), _) => Ty::Of(*u) == *to,
            (None, Ty::Of(u)) => {
                sub.tags.insert(*t, TagIs::Var(*u));
                true
            }
            (None, _) => match sub.of.iter().position(|a| a == to) {
                Some(n) => {
                    sub.tags.insert(*t, TagIs::Known(n));
                    true
                }
                None => false,
            },
        },
        (Ty::Pair(a, b), Ty::Pair(c, d)) => matches(a, c, free, sub) && matches(b, d, free, sub),
        (Ty::Array(a), Ty::Array(b)) | (Ty::Ref(a), Ty::Ref(b)) => matches(a, b, free, sub),
        (Ty::Vec(n, a), Ty::Vec(m, b)) => n == m && matches(a, b, free, sub),
        (Ty::Data(d, xs), Ty::Data(e, ys)) | (Ty::Co(d, xs), Ty::Co(e, ys)) => d == e && xs.iter().zip(ys).all(|(x, y)| matches(x, y, free, sub)),
        (Ty::Fun(xs, a, r), Ty::Fun(ys, b, s)) => {
            // (a function that performs less may be given where more is
            // allowed, but the two are not one type)
            r.var.is_none_or(|v| !free.contains(&v))
                && r == s
                && xs.len() == ys.len()
                && xs.iter().zip(ys).all(|(x, y)| x.erased == y.erased && matches(&x.ty, &y.ty, free, sub))
                && matches(a, b, free, sub)
        }
        _ => from == to,
    }
}

impl Ty {
    /// Whether `is` holds of this type or one in it.
    pub fn any(&self, is: &dyn Fn(&Ty) -> bool) -> bool {
        is(self)
            || match self {
                Ty::Pair(a, b) => a.any(is) || b.any(is),
                Ty::Array(a) | Ty::Ref(a) | Ty::Vec(_, a) => a.any(is),
                Ty::Data(_, args) | Ty::Co(_, args) => args.iter().any(|a| a.any(is)),
                Ty::Fun(args, gives, row) => {
                    args.iter().any(|a| a.ty.any(is)) || gives.any(is) || row.effects.iter().any(|(_, args)| args.iter().any(|a| a.any(is)))
                }
                _ => false,
            }
    }

    pub fn mentions(&self, var: Id) -> bool {
        self.any(&|t| matches!(t, Ty::Var(v) | Ty::Of(v) if *v == var))
    }

    /// What can be written as a number.
    pub fn is_number(&self) -> bool {
        matches!(self, Ty::Int | Ty::Word(_) | Ty::Float | Ty::Float32)
    }
}

/// What a literal is.
#[derive(Clone, Debug, PartialEq)]
pub enum Lit {
    /// of any integer type; a `UInt64` past `Int`'s, as the `Int` of its bits
    Int(i64),
    Float(f64),
    Bool(bool),
    Char(char),
    Str(String),
    Unit,
    Tag(usize),
}

/// A term, and its type.
#[derive(Clone, Debug)]
pub struct Term {
    pub ty: Ty,
    pub is: Box<Is>,
}

#[derive(Clone, Debug)]
pub enum Is {
    Lit(Lit),
    Var(Id),
    /// a function the program defines, at what its type variables stand for;
    /// written out, `f {Int}`, or left to be found; and whether its effects
    /// are any
    Def { def: Id, at: Vec<Ty>, written: bool, any_row: bool },
    /// a method of a trait, at the type whose instance it is
    Method { of: Id, method: usize, at: Ty },
    App(Term, Vec<Term>),
    /// given where nothing is worked out: it may use what is erased
    Erased(Term),
    /// `x |> f`
    Pipe(Term, Term),
    /// a constructor and what it has, or the first of it: then it is a
    /// function of the rest
    Ctor { data: Id, ctor: usize, args: Vec<Term> },
    Pair(Term, Term),
    /// `#[a; b]`, two at least
    Array(Vec<Term>),
    /// a `Vec` written out
    Vec(Vec<Term>),
    /// an operator between two
    Bin(&'static str, Term, Term),
    /// a function of the prelude, or of [`super::print::VECTORS`]
    Call(&'static str, Vec<Term>),
    /// a string with one hole
    Holes(String, Term, String),
    If(Term, Term, Term),
    Case(Term, Vec<Alt>),
    Lam(Vec<(Id, Arg)>, Term),
    Let(Vec<Local>, Term),
    Field(Term, Id, usize),
    /// a record with one field another
    Update(Term, Id, usize, Term),
    /// a codata value: a function for each destructor that takes something,
    /// and what the others give
    Cocase(Vec<Term>),
    Observe(Term, Id, usize, Vec<Term>),
    Perform { effect: Id, op: usize, args: Vec<Term> },
    /// `inside` is what the body may perform
    Handle { effect: Id, inside: Row, body: Term, result: (Id, Term), clauses: Vec<Clause> },
}

/// What a handler does with one operation.
#[derive(Clone, Debug)]
pub struct Clause {
    /// what the operation was given
    pub args: Vec<Id>,
    /// what is left to do, a function, and its type
    pub resume: Id,
    pub goes: Ty,
    pub body: Term,
}

#[derive(Clone, Debug)]
pub struct Alt {
    pub pat: Pat,
    pub guard: Option<Term>,
    pub body: Term,
}

#[derive(Clone, Debug)]
pub enum Pat {
    Var(Id),
    Lit(Lit),
    Pair(Box<Pat>, Box<Pat>),
    Ctor { data: Id, ctor: usize, args: Vec<Pat> },
    /// `x@p`
    As(Id, Box<Pat>),
}

/// What a `let` or a `where` defines.
#[derive(Clone, Debug)]
pub enum Local {
    /// with its type written, or not
    Val { id: Id, signed: bool, is: Term },
    Def(Def),
    /// `(x, y) = e`
    Pat(Pat, Term),
}

#[derive(Clone, Debug)]
pub struct Param {
    pub id: Id,
    pub arg: Arg,
}

/// What a function is, to whoever calls it.
#[derive(Clone, Debug)]
pub struct Sig {
    pub id: Id,
    pub vars: Vec<Id>,
    /// a trait each of its type variables is to have
    pub wants: Vec<(Id, Id)>,
    /// a row variable, and whether it takes effects resumed more than once
    pub row_var: Option<(Id, bool)>,
    pub params: Vec<Param>,
    pub gives: Ty,
    pub row: Row,
}

/// A function: its equations.
#[derive(Clone, Debug)]
pub struct Def {
    pub sig: Rc<Sig>,
    pub eqs: Vec<Eq>,
}

#[derive(Clone, Debug)]
pub struct Eq {
    pub pats: Vec<Pat>,
    pub body: Body,
}

/// What an equation is equal to: `| guard = e` for each guard, and
/// `| otherwise = e`; and what it defines for them.
#[derive(Clone, Debug)]
pub struct Body {
    pub guards: Vec<(Term, Term)>,
    pub last: Term,
    pub locals: Vec<Local>,
}

/// How a data type is declared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// `data D a = A a | B`
    Plain,
    /// `data D : Type -> Type 1 where A : {a : Type} -> a -> D a`
    Indexed,
    /// `record D a = { x : a }`
    Record,
}

#[derive(Clone, Debug)]
pub struct Data {
    pub id: Id,
    pub style: Style,
    pub params: Vec<Id>,
    pub ctors: Vec<Ctor>,
    /// whether it holds a type, so that it is in `Type 1`
    pub large: bool,
}

#[derive(Clone, Debug)]
pub struct Ctor {
    /// type variables of its own
    pub vars: Vec<Id>,
    pub fields: Vec<Arg>,
    /// what it makes one of: its type's arguments
    pub gives: Vec<Ty>,
}

#[derive(Clone, Debug)]
pub struct Codata {
    pub id: Id,
    pub params: Vec<Id>,
    pub dtors: Vec<(Vec<Ty>, Ty)>,
}

#[derive(Clone, Debug)]
pub struct Effect {
    pub id: Id,
    pub params: Vec<Id>,
    pub ops: Vec<Op>,
}

#[derive(Clone, Debug)]
pub struct Op {
    /// whether it may be resumed more than once
    pub many: bool,
    pub takes: Vec<Ty>,
    pub gives: Ty,
}

#[derive(Clone, Debug)]
pub struct Trait {
    pub id: Id,
    pub var: Id,
    pub methods: Vec<(Vec<Ty>, Ty)>,
}

#[derive(Clone, Debug)]
pub struct Instance {
    pub of: Id,
    pub vars: Vec<Id>,
    /// which of them are to have the trait too
    pub wants: Vec<Id>,
    pub at: Ty,
    pub methods: Vec<Vec<Eq>>,
}

/// A program: what it declares, and what it comes to.
#[derive(Clone, Debug)]
pub struct Program {
    pub datas: Vec<Data>,
    pub codatas: Vec<Codata>,
    pub effects: Vec<Effect>,
    pub traits: Vec<Trait>,
    pub instances: Vec<Instance>,
    /// what `Of` is at each of the three tags, and one of each
    pub of: Vec<(Ty, Term)>,
    pub defs: Vec<Def>,
    pub main: Term,
    /// the variables used once, no more and no less: what a handler's
    /// `return` is given
    pub once: Vec<Id>,
}

impl Program {
    /// See every piece of it.
    pub fn walk(&mut self, see: &mut See<'_>) {
        walk(Piece::Term(&mut self.main), see);
        let methods = self.instances.iter_mut().flat_map(|i| &mut i.methods).flatten();
        for eq in self.defs.iter_mut().flat_map(|d| &mut d.eqs).chain(methods) {
            walk(Piece::Body(&mut eq.body), see);
        }
    }

    /// The functions defined inside others.
    pub fn locals(&self) -> Vec<Rc<Sig>> {
        let mut out = Vec::new();
        self.clone().walk(&mut |piece| {
            let locals = match &piece {
                Piece::Body(b) => &b.locals,
                Piece::Term(t) => match &*t.is {
                    Is::Let(locals, _) => locals,
                    _ => return,
                },
            };
            out.extend(locals.iter().filter_map(|l| if let Local::Def(d) = l { Some(d.sig.clone()) } else { None }));
        });
        out
    }
}

pub fn term(ty: Ty, is: Is) -> Term {
    Term { ty, is: Box::new(is) }
}

impl Pat {
    /// The variables it binds.
    pub fn binds(&self, out: &mut Vec<Id>) {
        match self {
            Pat::Var(x) => out.push(*x),
            Pat::Lit(_) => {}
            Pat::Pair(a, b) => {
                a.binds(out);
                b.binds(out);
            }
            Pat::Ctor { args, .. } => args.iter().for_each(|a| a.binds(out)),
            Pat::As(x, p) => {
                out.push(*x);
                p.binds(out);
            }
        }
    }

    /// Whether it tells which tag one is: what it leads to is then typed
    /// knowing that, and is no term of the same type elsewhere.
    pub fn tells_a_tag(&self) -> bool {
        match self {
            Pat::Lit(Lit::Tag(_)) => true,
            Pat::Pair(a, b) => a.tells_a_tag() || b.tells_a_tag(),
            Pat::Ctor { args, .. } => args.iter().any(Pat::tells_a_tag),
            Pat::As(_, p) => p.tells_a_tag(),
            _ => false,
        }
    }
}

impl Local {
    /// What it defines.
    pub fn binds(&self) -> Vec<Id> {
        match self {
            Local::Val { id, .. } => vec![*id],
            Local::Def(d) => vec![d.sig.id],
            Local::Pat(p, _) => {
                let mut out = Vec::new();
                p.binds(&mut out);
                out
            }
        }
    }
}

/// A piece of a program that can be made smaller.
pub enum Piece<'a> {
    Term(&'a mut Term),
    Body(&'a mut Body),
}

pub type See<'a> = dyn FnMut(Piece<'_>) + 'a;

impl Term {
    /// The pieces right under this one.
    pub fn under(&mut self, see: &mut See<'_>) {
        let all = |ts: &mut Vec<Term>, see: &mut See<'_>| ts.iter_mut().for_each(|t| see(Piece::Term(t)));
        match &mut *self.is {
            Is::Lit(_) | Is::Var(_) | Is::Def { .. } | Is::Method { .. } => {}
            Is::App(f, args) => {
                see(Piece::Term(f));
                all(args, see);
            }
            Is::Pipe(a, b) | Is::Pair(a, b) | Is::Bin(_, a, b) | Is::Update(a, _, _, b) => {
                see(Piece::Term(a));
                see(Piece::Term(b));
            }
            Is::Ctor { args, .. } | Is::Array(args) | Is::Vec(args) | Is::Call(_, args) | Is::Cocase(args) | Is::Perform { args, .. } => all(args, see),
            Is::Erased(a) | Is::Holes(_, a, _) | Is::Field(a, ..) | Is::Lam(_, a) => see(Piece::Term(a)),
            Is::If(a, b, c) => {
                see(Piece::Term(a));
                see(Piece::Term(b));
                see(Piece::Term(c));
            }
            Is::Case(e, alts) => {
                see(Piece::Term(e));
                for alt in alts {
                    alt.guard.iter_mut().for_each(|g| see(Piece::Term(g)));
                    see(Piece::Term(&mut alt.body));
                }
            }
            Is::Let(locals, e) => {
                locals.iter_mut().for_each(|l| l.under(see));
                see(Piece::Term(e));
            }
            Is::Observe(e, _, _, args) => {
                see(Piece::Term(e));
                all(args, see);
            }
            Is::Handle { body, result, clauses, .. } => {
                see(Piece::Term(body));
                see(Piece::Term(&mut result.1));
                clauses.iter_mut().for_each(|c| see(Piece::Term(&mut c.body)));
            }
        }
    }

    /// The variables and functions it uses that are defined outside it, and
    /// the effects it may perform there.
    pub fn uses(&self) -> Uses {
        let mut uses = Uses::default();
        let mut this = self.clone();
        uses.term(&mut this);
        uses
    }

    /// How many terms it is.
    pub fn size(&self) -> usize {
        let mut n = 0;
        walk(Piece::Term(&mut self.clone()), &mut |p| n += usize::from(matches!(p, Piece::Term(_))));
        n
    }
}

impl Local {
    fn under(&mut self, see: &mut See<'_>) {
        match self {
            Local::Val { is, .. } | Local::Pat(_, is) => see(Piece::Term(is)),
            Local::Def(d) => d.eqs.iter_mut().for_each(|e| see(Piece::Body(&mut e.body))),
        }
    }
}

impl Body {
    pub fn under(&mut self, see: &mut See<'_>) {
        for (g, e) in &mut self.guards {
            see(Piece::Term(g));
            see(Piece::Term(e));
        }
        see(Piece::Term(&mut self.last));
        self.locals.iter_mut().for_each(|l| l.under(see));
    }
}

/// Every piece from this one down, this one first.
pub fn walk(mut piece: Piece<'_>, see: &mut See<'_>) {
    match &mut piece {
        Piece::Term(t) => see(Piece::Term(t)),
        Piece::Body(b) => see(Piece::Body(b)),
    }
    match piece {
        Piece::Term(t) => t.under(&mut |p| walk(p, see)),
        Piece::Body(b) => b.under(&mut |p| walk(p, see)),
    }
}

/// What a term needs of where it is.
#[derive(Default, Debug)]
pub struct Uses {
    /// variables, and local functions
    pub names: HashSet<Id>,
    /// effects, and row variables
    pub effects: HashSet<Id>,
    pub mutates: bool,
}

impl Uses {
    pub fn within(&self, other: &Uses) -> bool {
        self.names.is_subset(&other.names) && self.effects.is_subset(&other.effects) && (!self.mutates || other.mutates)
    }

    fn row(&mut self, row: &Row) {
        self.effects.extend(row.effects.iter().map(|(e, _)| *e));
        self.effects.extend(row.var);
        self.mutates |= row.mutates;
    }

    fn calls(&mut self, f: &Term) {
        if let Ty::Fun(_, _, row) = &f.ty {
            self.row(row);
        }
    }

    fn piece(&mut self, p: Piece<'_>) {
        match p {
            Piece::Term(t) => self.term(t),
            Piece::Body(b) => self.body(b),
        }
    }

    fn term(&mut self, t: &mut Term) {
        match &mut *t.is {
            Is::Var(x) => {
                self.names.insert(*x);
            }
            Is::Def { def, .. } => {
                self.names.insert(*def);
            }
            Is::App(f, _) | Is::Pipe(_, f) => self.calls(&f.clone()),
            Is::Perform { effect, .. } => {
                self.effects.insert(*effect);
            }
            Is::Call(name, _) if name.starts_with("Std.Ref.") => self.mutates = true,
            Is::Handle { effect, inside: row, body, result, clauses } => {
                let mut inside = Uses::default();
                inside.term(body);
                inside.row(row);
                inside.effects.remove(effect);
                self.names.extend(inside.names);
                self.effects.extend(inside.effects);
                self.mutates |= inside.mutates;
                self.binding(&[result.0], |u| u.term(&mut result.1));
                for c in clauses {
                    let mut bound = c.args.clone();
                    bound.push(c.resume);
                    self.binding(&bound, |u| u.term(&mut c.body));
                }
                return;
            }
            Is::Lam(params, e) => {
                let bound: Vec<Id> = params.iter().map(|(x, _)| *x).collect();
                return self.binding(&bound, |u| u.term(e));
            }
            Is::Case(e, alts) => {
                self.term(e);
                for alt in alts {
                    let mut bound = Vec::new();
                    alt.pat.binds(&mut bound);
                    self.binding(&bound, |u| {
                        alt.guard.iter_mut().for_each(|g| u.term(g));
                        u.term(&mut alt.body);
                    });
                }
                return;
            }
            Is::Let(locals, e) => return self.locals(locals, |u| u.term(e)),
            _ => {}
        }
        t.under(&mut |p| self.piece(p));
    }

    pub fn body(&mut self, b: &mut Body) {
        let Body { guards, last, locals } = b;
        self.locals(locals, |u| {
            for (g, e) in guards {
                u.term(g);
                u.term(e);
            }
            u.term(last);
        });
    }

    fn locals(&mut self, locals: &mut [Local], rest: impl FnOnce(&mut Uses)) {
        let bound: Vec<Id> = locals.iter().flat_map(Local::binds).collect();
        self.binding(&bound, |u| {
            for l in locals {
                match l {
                    Local::Val { is, .. } | Local::Pat(_, is) => u.term(is),
                    Local::Def(d) => u.def(d),
                }
            }
            rest(u);
        });
    }

    pub fn def(&mut self, d: &mut Def) {
        for eq in &mut d.eqs {
            self.eq(eq);
        }
    }

    pub fn eq(&mut self, eq: &mut Eq) {
        let mut bound = Vec::new();
        eq.pats.iter().for_each(|p| p.binds(&mut bound));
        self.binding(&bound, |u| u.body(&mut eq.body));
    }

    /// What `inside` uses, but for `bound`.
    fn binding(&mut self, bound: &[Id], inside: impl FnOnce(&mut Uses)) {
        let mut u = Uses::default();
        inside(&mut u);
        self.names.extend(u.names.into_iter().filter(|n| !bound.contains(n)));
        self.effects.extend(u.effects);
        self.mutates |= u.mutates;
    }
}
