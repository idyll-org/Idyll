//! Well-typed programs, made up: a type is chosen, then a term of it is made
//! of what is in scope, down to literals. What programs are made of is what
//! the back end has got wrong before (docs/TESTING.md): a value held one way
//! where it is made and another where it is used. So functions are generic,
//! given only some of what they take, kept in data, and handed what is
//! erased; types are worked out from values; and handlers leave early, or go
//! on twice.
//!
//! Every program ends: a function calls only those defined before it, and
//! itself on a piece of what it was given. None stops: nothing divides by
//! what could be zero.
//!
//! Each term knows its type ([`syntax`]), so a program that fails is made
//! smaller by putting a smaller term of the same type where one was
//! ([`shrink`]), which leaves a program that is still well typed.

pub mod print;
pub mod shrink;
pub mod syntax;

use idyllic_builtins::Width;
use print::EXPR;
use proptest::prelude::Rng;
use proptest::strategy::{NewTree, Strategy};
use proptest::test_runner::{TestRng, TestRunner};
use std::collections::HashSet;
use std::rc::Rc;
use syntax::*;

/// Several programs, to be one program's text: what a program costs to check
/// and run is mostly the prelude and starting a runtime, once for them all.
#[derive(Clone, Debug)]
pub struct Batch(pub Vec<Program>);

impl Batch {
    /// Each program's declarations, its names apart from the others', and
    /// one expression: every program's answer.
    pub fn text(&self) -> String {
        if let [only] = &self.0[..] {
            let (decls, main, ty) = print::written(only, "");
            return format!("{decls}\n({main} : {ty})\n");
        }
        let mut out = String::new();
        for (i, p) in self.0.iter().enumerate() {
            let (decls, main, ty) = print::written(p, &format!("_{i}"));
            out += &format!("{decls}\nanswer_{i} : () -> {ty} ! Mut\nanswer_{i} () = {main}\n\n");
        }
        let answers = (0..self.0.len()).rev().fold(String::from("()"), |rest, i| format!("(answer_{i} (), {rest})"));
        out + &answers + "\n"
    }
}

/// `each` programs at a time, made up.
#[derive(Clone, Copy, Debug)]
pub struct Programs {
    pub each: usize,
    /// what they are to run on
    pub on: On,
}

/// What programs are to run on, which may have to go without something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum On {
    /// anything
    Any,
    /// `idyllic_cut::run`, which has no `!=`, `<=`, `>` or `>=` of an `Int`
    Cut,
    /// Glade, which takes `-0.0` for `0.0` where a program has both
    /// (`known_bug_glade_tells_the_two_zeros_apart`)
    Glade,
}

impl Strategy for Programs {
    type Tree = shrink::Smaller;
    type Value = Batch;

    fn new_tree(&self, runner: &mut TestRunner) -> NewTree<Self> {
        Ok(shrink::Smaller::new(Batch((0..self.each).map(|_| program(runner.rng(), self.on)).collect())))
    }
}

/// One program.
pub fn program(rng: &mut TestRng, on: On) -> Program {
    let mut g = Gen { rng, on, next: EXPR + 1, nameless: HashSet::new(), fuel: 0, program: Program { datas: Vec::new(), codatas: Vec::new(), effects: Vec::new(), traits: Vec::new(), instances: Vec::new(), of: Vec::new(), defs: Vec::new(), main: term(Ty::Unit, Is::Lit(Lit::Unit)), once: Vec::new() } };
    g.declare();
    for _ in 0..g.below(4) + 1 {
        g.fuel = 60;
        let d = g.def(None);
        g.program.defs.push(d);
    }
    g.fuel = 60;
    let row = Row { mutates: g.chance(30), ..Row::default() };
    let env = Env { row, ..Env::default() };
    let parts: Vec<Term> = (0..g.below(3) + 1).map(|_| g.answer(&env)).collect();
    g.program.main = parts.into_iter().rev().reduce(|rest, p| term(pair(p.ty.clone(), rest.ty.clone()), Is::Pair(p, rest))).expect("a part");
    g.program
}

/// What may be used where a term is made.
#[derive(Clone, Default)]
struct Env {
    vars: Vec<(Id, Ty)>,
    /// variables that are not there as the program runs
    erased: Vec<(Id, Ty)>,
    /// those of `vars` that are erased, where nothing is worked out: they may
    /// be used there, but not told apart
    unseen: Vec<Id>,
    /// local functions
    funs: Vec<Rc<Sig>>,
    /// type variables in scope, by name
    types: Vec<Id>,
    /// variables of type `Tag` not told apart yet
    tags: Vec<Id>,
    /// traits that type variables in scope have
    wants: Vec<(Id, Id)>,
    row: Row,
    /// whether something this is part of may be resumed more than once: its
    /// row's variable says so, or this does nothing, inside what may
    many: bool,
    /// the functions being defined, and for each which of its parameters it
    /// takes apart and the pieces of that in scope
    selves: Vec<(Rc<Sig>, usize, Vec<Id>)>,
}

impl Env {
    fn with(&self, vars: impl IntoIterator<Item = (Id, Ty)>) -> Env {
        let mut env = self.clone();
        env.vars.extend(vars);
        env
    }

    /// Whether `e` is a variable that may not be told apart here.
    fn is_unseen(&self, e: &Term) -> bool {
        matches!(&*e.is, Is::Var(x) if self.unseen.contains(x))
    }

    /// Where a pure function's body is.
    fn doing(&self, row: &Row) -> Env {
        Env { row: row.clone(), many: self.many && row.var.is_some(), ..self.clone() }
    }

    /// Where nothing may be done, in the body of what may: a guard.
    fn quiet(&self, many: bool) -> Env {
        Env { row: Row::default(), many, ..self.clone() }
    }

    /// The same, knowing what `t` is.
    fn knowing(&self, t: Id, n: usize, of: &[Ty]) -> Env {
        let sub = Sub { tags: [(t, TagIs::Known(n))].into(), of: of.to_vec(), ..Sub::default() };
        let mut env = self.clone();
        env.vars.iter_mut().chain(&mut env.erased).for_each(|(_, ty)| *ty = sub.ty(ty));
        env.tags.retain(|x| *x != t);
        // (what a local function's type says of `t` is not told)
        env.funs.retain(|s| !Ty::Fun(s.params.iter().map(|p| p.arg.clone()).collect(), Rc::new(s.gives.clone()), s.row.clone()).mentions(t));
        env
    }
}

struct Gen<'r> {
    rng: &'r mut TestRng,
    on: On,
    next: Id,
    /// type variables with no name, those a pattern finds
    nameless: HashSet<Id>,
    /// how many more terms may be made before only small ones are
    fuel: i32,
    program: Program,
}

const EDGES: [i64; 14] = [0, 1, 2, 3, 5, 7, 10, -1, -2, 255, 65536, 140698833649664, i64::MAX, i64::MIN];
const FLOATS: [f64; 10] = [0.0, 1.0, 1.5, -2.5, 0.1, 100.0, 9007199254740993.0, -0.0, 1e-7, 12345678.875];
const STRINGS: [&str; 7] = ["", "a", "bc", "x y", "é", "\"q\"\n", "λ$"];
const CHARS: [char; 6] = ['a', 'Z', ' ', '\n', '\'', 'é'];

/// How to make a term: one of these, by how often it is wanted.
#[derive(Clone, Copy, Debug)]
enum How {
    Var,
    Small,
    Made,
    Call,
    Apply,
    Prelude,
    If,
    Case,
    Let,
    Handle,
    Perform,
    Method,
    Redex,
    Field,
    Pipe,
    Cell,
    Again,
    Later,
}

impl Gen<'_> {
    fn below(&mut self, n: usize) -> usize {
        // (the numbers are small: what is lost to rounding is nothing)
        (self.rng.next_u32() as usize) % n.max(1)
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    fn pick<T: Clone>(&mut self, from: &[T]) -> T {
        from[self.below(from.len())].clone()
    }

    fn id(&mut self) -> Id {
        self.next += 1;
        self.next
    }

    fn of(&self) -> Vec<Ty> {
        self.program.of.iter().map(|(t, _)| t.clone()).collect()
    }

    fn sub(&self) -> Sub {
        Sub { of: self.of(), ..Sub::default() }
    }

    // -- what a program declares --

    fn declare(&mut self) {
        self.built_in();
        for _ in 0..self.below(3) + 1 {
            self.data();
        }
        if self.chance(40) {
            self.codata();
        }
        for _ in 0..3 {
            let mut t = if self.chance(25) { fun(vec![Ty::Int], Ty::Int) } else { self.ty(1, &[]) };
            // (a codata type a value says is not lowered yet)
            while matches!(t, Ty::Co(..)) {
                t = self.ty(1, &[]);
            }
            let made = self.small(&Env::default(), &t);
            self.program.of.push((t, made));
        }
        self.effects();
        if self.chance(50) {
            self.trait_();
        }
    }

    /// `Maybe`, `List` and the expression language, whose constructors are
    /// made and matched as any others are.
    fn built_in(&mut self) {
        let data = |id, style, params, ctors, large| Data { id, style, params, ctors, large };
        let ctor = |vars: Vec<Id>, fields: Vec<Ty>, gives: Ty| Ctor { vars, fields: fields.into_iter().map(arg).collect(), gives: vec![gives] };
        let a = self.id();
        let b = self.id();
        let (va, vb) = (Ty::Var(a), Ty::Var(b));
        let ex = |t: Ty| Ty::Data(EXPR, vec![t]);
        self.program.datas = vec![
            data(MAYBE, Style::Plain, vec![a], vec![ctor(vec![], vec![], va.clone()), ctor(vec![], vec![va.clone()], va.clone())], false),
            data(LIST, Style::Plain, vec![a], vec![ctor(vec![], vec![], va.clone()), ctor(vec![], vec![va.clone(), list(va.clone())], va.clone())], false),
            data(
                EXPR,
                Style::Indexed,
                vec![a],
                vec![
                    ctor(vec![a], vec![va.clone()], va.clone()),
                    ctor(vec![], vec![ex(Ty::Int), ex(Ty::Int)], Ty::Int),
                    ctor(vec![], vec![ex(Ty::Str), ex(Ty::Str)], Ty::Str),
                    ctor(vec![a], vec![ex(Ty::Bool), ex(va.clone()), ex(va.clone())], va.clone()),
                    ctor(vec![a, b], vec![ex(va.clone()), ex(vb.clone())], pair(va.clone(), vb.clone())),
                    ctor(vec![a, b], vec![ex(pair(va.clone(), vb.clone()))], va.clone()),
                    ctor(vec![], vec![ex(Ty::Float), ex(Ty::Float)], Ty::Bool),
                    ctor(vec![a, b], vec![fun(vec![va.clone()], vb.clone()), ex(va)], vb),
                ],
                true,
            ),
        ];
    }

    fn data(&mut self) {
        let id = self.program.datas.len() as Id;
        let style = self.pick(&[Style::Plain, Style::Plain, Style::Plain, Style::Record, Style::Indexed]);
        let params: Vec<Id> = (0..self.below(3)).map(|_| self.id()).collect();
        let own: Vec<Ty> = params.iter().map(|v| Ty::Var(*v)).collect();
        // one of an unknown type, with what can be done to it
        let large = style == Style::Indexed && self.chance(60);
        let count = if style == Style::Record { 1 } else { self.below(3) + 1 };
        let mut ctors = Vec::new();
        for i in 0..count {
            let mut vars = Vec::new();
            let mut fields = Vec::new();
            for _ in 0..self.below(3) + usize::from(style == Style::Record) {
                let ty = match self.below(10) {
                    0..=2 if i > 0 => Ty::Data(id, own.clone()),
                    3 if i > 0 && !large => list(Ty::Data(id, own.clone())),
                    4 => {
                        let takes = self.ty(0, &[]);
                        let gives = self.ty(0, &params);
                        fun(vec![takes], gives)
                    }
                    _ => self.ty(1, &params),
                };
                // (what a field is erased for is shown as `_`)
                fields.push(Arg { ty, erased: style == Style::Indexed && self.chance(20) });
            }
            if large && i == 0 {
                let v = self.id();
                vars = params.iter().copied().chain([v]).collect();
                fields.push(arg(Ty::Var(v)));
                fields.push(arg(fun(vec![Ty::Var(v)], Ty::Int)));
            }
            fields.truncate(3.max(if large && i == 0 { 4 } else { 3 }));
            ctors.push(Ctor { vars, fields, gives: own.clone() });
        }
        self.program.datas.push(Data { id, style, params, ctors, large });
    }

    fn codata(&mut self) {
        let id = self.id();
        let params: Vec<Id> = (0..self.below(2)).map(|_| self.id()).collect();
        let mut dtors = Vec::new();
        for _ in 0..self.below(3) + 1 {
            let takes = (0..self.below(3)).map(|_| self.ty(1, &[])).collect();
            let gives = self.ty(1, &params);
            dtors.push((takes, gives));
        }
        self.program.codatas.push(Codata { id, params, dtors });
    }

    fn effects(&mut self) {
        // a state, of any type
        let (id, s) = (self.id(), self.id());
        let op = |takes, gives| Op { many: false, takes, gives };
        self.program.effects.push(Effect { id, params: vec![s], ops: vec![op(vec![], Ty::Var(s)), op(vec![Ty::Var(s)], Ty::Unit)] });
        for _ in 0..self.below(2) + 1 {
            let id = self.id();
            let many = self.chance(40);
            let ops = (0..self.below(2) + 1)
                .map(|_| {
                    let takes = (0..self.below(3)).map(|_| self.ty(1, &[])).collect();
                    // (an operation has as many arguments as its type has
                    // arrows)
                    let gives = match self.ty(1, &[]) {
                        f @ Ty::Fun(..) => maybe(f),
                        t => t,
                    };
                    Op { many, takes, gives }
                })
                .collect();
            self.program.effects.push(Effect { id, params: Vec::new(), ops });
        }
    }

    fn trait_(&mut self) {
        let (id, var) = (self.id(), self.id());
        let own = Ty::Var(var);
        let shapes = [
            (vec![own.clone()], Ty::Int),
            (vec![own.clone(), own.clone()], own.clone()),
            (vec![Ty::Int], own.clone()),
            (vec![own.clone()], Ty::Str),
            (vec![own.clone(), Ty::Int], pair(own.clone(), Ty::Int)),
            (vec![own.clone()], fun(vec![own.clone()], Ty::Bool)),
            (vec![Ty::Str, own.clone()], maybe(own)),
        ];
        let methods: Vec<(Vec<Ty>, Ty)> = (0..self.below(3) + 1).map(|_| self.pick(&shapes)).collect();
        self.program.traits.push(Trait { id, var, methods });
        for at in [Ty::Int, Ty::Str, Ty::Float] {
            if self.chance(70) {
                self.instance(id, Vec::new(), at);
            }
        }
        let v = self.id();
        if self.chance(70) {
            self.instance(id, vec![v], list(Ty::Var(v)));
        }
        let (v, w) = (self.id(), self.id());
        if self.chance(40) {
            self.instance(id, vec![v, w], pair(Ty::Var(v), Ty::Var(w)));
        }
    }

    /// An instance at `at`, whose type variables have the trait too.
    fn instance(&mut self, of: Id, vars: Vec<Id>, at: Ty) {
        let Trait { var, methods, .. } = self.program.traits[0].clone();
        let sub = Sub::types(&[var], std::slice::from_ref(&at));
        let mut made = Vec::new();
        for (takes, gives) in &methods {
            self.fuel = 15;
            let params: Vec<Param> = takes.iter().map(|t| Param { id: self.id(), arg: arg(sub.ty(t)) }).collect();
            let gives = sub.ty(gives);
            let sig = Sig { id: self.id(), vars: vars.clone(), wants: vars.iter().map(|v| (of, *v)).collect(), row_var: None, params, gives, row: Row::default() };
            // (what a method calls of the program's could call it back)
            let env = Env { types: Vec::new(), wants: sig.wants.clone(), ..Env::default() };
            made.push(self.equations(&Rc::new(sig), &env, 2, false));
        }
        self.program.instances.push(Instance { of, wants: vars.clone(), vars, at, methods: made });
    }

    // -- types --

    /// A type of values that can be kept in others, with the type variables
    /// `vars`.
    fn ty(&mut self, depth: usize, vars: &[Id]) -> Ty {
        if !vars.is_empty() && self.chance(35) {
            return Ty::Var(self.pick(vars));
        }
        if depth == 0 || self.chance(45) {
            return match self.below(16) {
                0..=4 => Ty::Int,
                5 | 6 => Ty::Float,
                7 | 8 => Ty::Str,
                9 | 10 => Ty::Bool,
                11 => Ty::Char,
                12 => Ty::Unit,
                13 => Ty::Float32,
                _ => Ty::Word(self.pick(&Width::ALL)),
            };
        }
        let depth = depth - 1;
        match self.below(13) {
            0 | 1 => pair(self.ty(depth, vars), self.ty(depth, vars)),
            2 | 3 => maybe(self.ty(depth, vars)),
            4 | 5 => list(self.ty(depth, vars)),
            6 => Ty::Array(Rc::new(self.ty(depth, vars))),
            7 | 8 => {
                let takes = (0..self.below(2) + 1).map(|_| self.ty(depth, vars)).map(|ty| Arg { ty, erased: false }).collect();
                Ty::Fun(takes, Rc::new(self.ty(depth, vars)), Row::default())
            }
            9 => match self.program.codatas.first().cloned() {
                Some(c) => Ty::Co(c.id, c.params.iter().map(|_| self.ty(0, vars)).collect()),
                None => Ty::Int,
            },
            _ => {
                let small: Vec<Data> = self.program.datas.iter().filter(|d| !d.large).cloned().collect();
                let d = self.pick(&small);
                Ty::Data(d.id, d.params.iter().map(|_| self.ty(depth.min(1), vars)).collect())
            }
        }
    }

    /// What an effect is of: no function, which the checker takes for no
    /// type but itself there (`known_bug_an_effect_is_of_a_function`).
    fn state(&mut self, vars: &[Id]) -> Ty {
        loop {
            let t = self.ty(1, vars);
            if !t.any(&|t| matches!(t, Ty::Fun(..))) {
                return t;
            }
        }
    }

    /// Whether `t` is one a type variable can stand for: one that holds no
    /// type.
    fn small_type(&self, t: &Ty) -> bool {
        !t.any(&|t| matches!(t, Ty::Data(id, _) if self.program.datas[*id as usize].large))
    }

    /// Whether what is of type `t` can be shown, so that it can be a
    /// program's answer.
    fn shown(&self, t: &Ty, inside: &mut Vec<Id>) -> bool {
        match t {
            Ty::Fun(..) | Ty::Co(..) | Ty::Ref(_) | Ty::Var(_) | Ty::Of(_) => false,
            Ty::Pair(a, b) => self.shown(a, inside) && self.shown(b, inside),
            Ty::Array(a) | Ty::Vec(_, a) => self.shown(a, inside),
            Ty::Data(id, args) => {
                let d = &self.program.datas[*id as usize];
                if d.large || !args.iter().all(|a| self.shown(a, inside)) {
                    return false;
                }
                if inside.contains(id) {
                    return true;
                }
                inside.push(*id);
                let sub = Sub::types(&d.params, args);
                let all = d.ctors.iter().flat_map(|c| &c.fields).all(|f| self.shown(&sub.ty(&f.ty), inside));
                inside.pop();
                all
            }
            _ => true,
        }
    }

    /// One part of what a program comes to: more often than not, what one of
    /// its functions gives.
    fn answer(&mut self, env: &Env) -> Term {
        let sigs: Vec<Rc<Sig>> = self.program.defs.iter().map(|d| d.sig.clone()).collect();
        for _ in 0..8 {
            let sig = self.pick(&sigs);
            let mut sub = self.sub();
            for v in &sig.vars {
                let t = self.type_for(&sig, *v, env);
                sub.types.insert(*v, t);
            }
            if let Some(p) = sig.params.iter().find(|p| p.arg.ty == Ty::Tag) {
                let n = self.below(3);
                sub.tags.insert(p.id, TagIs::Known(n));
            }
            let gives = sub.ty(&sig.gives);
            if self.shown(&gives, &mut Vec::new()) {
                if let Some(t) = self.call(env, &sig, sub, sig.params.len(), 3) {
                    return t;
                }
            }
        }
        loop {
            let ty = self.ty(2, &[]);
            if self.shown(&ty, &mut Vec::new()) {
                return self.term(env, &ty, 4);
            }
        }
    }

    // -- functions --

    /// A function: the program's, or with `around`, one local to where that
    /// is.
    fn def(&mut self, around: Option<&Env>) -> Def {
        let local = around.is_some();
        let outer = around.cloned().unwrap_or_default();
        let mut vars = Vec::new();
        let mut wants = Vec::new();
        let mut params = Vec::new();
        for _ in 0..if local { usize::from(self.chance(25)) } else { [0, 0, 1, 1, 2][self.below(5)] } {
            let v = self.id();
            vars.push(v);
            if let Some(t) = self.program.traits.first().map(|t| t.id) {
                if !local && self.chance(50) {
                    wants.push((t, v));
                }
            }
        }
        let mut types: Vec<Id> = outer.types.clone();
        types.extend(&vars);
        let tag = !local && self.chance(25);
        let mut tags = Vec::new();
        if tag {
            let t = self.id();
            tags.push(t);
            params.push(Param { id: t, arg: arg(Ty::Tag) });
            for _ in 0..self.below(2) + 1 {
                let ty = if self.chance(70) { Ty::Of(t) } else { maybe(Ty::Of(t)) };
                params.push(Param { id: self.id(), arg: arg(ty) });
            }
        }
        // something of each type there may be nothing else of
        for v in &vars {
            params.push(Param { id: self.id(), arg: arg(Ty::Var(*v)) });
        }
        if self.chance(45) {
            // what it can go down
            let ty = match self.below(3) {
                0 => self.recursive(&types).unwrap_or(list(Ty::Int)),
                _ => list(self.ty(1, &types)),
            };
            params.push(Param { id: self.id(), arg: arg(ty) });
        }
        let mut row = Row::default();
        if self.chance(if local { 0 } else { 25 }) {
            let effects = self.program.effects.clone();
            let e = self.pick(&effects);
            let at: Vec<Ty> = e.params.iter().map(|_| self.state(&types)).collect();
            row = row.with(e.id, at);
        }
        if local && self.chance(40) {
            row = outer.row.clone();
        }
        let mut row_var = None;
        if !local && row.is_empty() && self.chance(15) {
            let e = self.id();
            row_var = Some((e, self.chance(40)));
            row.var = Some(e);
            let (takes, gives) = (self.ty(1, &types), self.ty(1, &types));
            params.push(Param { id: self.id(), arg: arg(Ty::Fun(vec![arg(takes)], Rc::new(gives), row.clone())) });
        }
        for _ in 0..self.below(3) {
            let mut ty = self.ty(2, &types);
            if self.chance(10) {
                // one that takes something erased
                let (erased, takes, gives) = (self.ty(0, &types), self.ty(1, &types), self.ty(1, &types));
                ty = Ty::Fun(vec![Arg { ty: erased, erased: true }, arg(takes)], Rc::new(gives), Row::default());
            }
            let erased = self.chance(15);
            params.push(Param { id: self.id(), arg: Arg { ty, erased } });
        }
        if self.chance(12) {
            let large: Vec<Data> = self.program.datas.iter().filter(|d| d.large).cloned().collect();
            let d = self.pick(&large);
            let ty = Ty::Data(d.id, d.params.iter().map(|_| self.ty(1, &types)).collect());
            params.push(Param { id: self.id(), arg: arg(ty) });
        }
        if params.iter().all(|p| p.arg.erased) {
            params.push(Param { id: self.id(), arg: arg(self.ty(1, &types)) });
        }
        params.truncate(6);
        // the tag first, as the rest may mention it; the others anyhow
        let from = usize::from(tag);
        for i in (from + 1..params.len()).rev() {
            let j = from + self.below(i + 1 - from);
            params.swap(i, j);
        }
        let gives = match tags.first() {
            Some(t) if self.chance(50) => self.pick(&[Ty::Of(*t), maybe(Ty::Of(*t)), pair(Ty::Int, Ty::Of(*t))]),
            _ => self.ty(2, &types),
        };
        let sig = Rc::new(Sig { id: self.id(), vars, wants: wants.clone(), row_var, params, gives, row });
        let many = sig.row_var.map_or(outer.many && sig.row.var.is_some(), |(_, many)| many);
        let mut env = Env { types, row: sig.row.clone(), many, ..outer };
        env.wants.extend(wants);
        env.tags.extend(tags);
        let depth = if local { 2 } else { 4 };
        let eqs = self.equations(&sig, &env, depth, true);
        Def { sig, eqs }
    }

    /// A data type of the program's own that has pieces of its own type.
    fn recursive(&mut self, vars: &[Id]) -> Option<Ty> {
        let own: Vec<Data> = self.program.datas[EXPR as usize + 1..]
            .iter()
            .filter(|d| !d.large && d.ctors.iter().any(|c| c.fields.iter().any(|f| matches!(f.ty, Ty::Data(id, _) if id == d.id))))
            .cloned()
            .collect();
        if own.is_empty() {
            return None;
        }
        let d = self.pick(&own);
        Some(Ty::Data(d.id, d.params.iter().map(|_| self.ty(1, vars)).collect()))
    }

    /// The equations of `sig`: one, or one for each way one of its
    /// parameters can be.
    fn equations(&mut self, sig: &Rc<Sig>, env: &Env, depth: usize, calls_itself: bool) -> Vec<Eq> {
        let can: Vec<usize> = (0..sig.params.len()).filter(|i| !sig.params[*i].arg.erased && self.splits(&sig.params[*i].arg.ty)).collect();
        let split = if can.is_empty() || self.chance(25) { None } else { Some(self.pick(&can)) };
        let ways = match split {
            Some(i) => self.cover(&sig.params[i].arg.ty, 2),
            None => vec![Way::default()],
        };
        let mut eqs = Vec::new();
        for (n, way) in ways.into_iter().enumerate() {
            let mut env = env.clone();
            let mut gives = sig.gives.clone();
            // (each equation has variables of its own, except for the tag's,
            // which types mention)
            let mut pats = Vec::new();
            for (i, p) in sig.params.iter().enumerate() {
                if split == Some(i) {
                    pats.push(way.pat.clone().expect("a pattern"));
                    continue;
                }
                let x = if n == 0 || p.arg.ty == Ty::Tag { p.id } else { self.id() };
                pats.push(Pat::Var(x));
                let place = if p.arg.erased { &mut env.erased } else { &mut env.vars };
                place.push((x, p.arg.ty.clone()));
            }
            env.vars.extend(way.vars.clone());
            env.erased.extend(way.erased.clone());
            if let (Some(i), Some(Pat::Lit(Lit::Tag(t)))) = (split, &way.pat) {
                let of = self.of();
                env = env.knowing(sig.params[i].id, *t, &of);
                let sub = Sub { tags: [(sig.params[i].id, TagIs::Known(*t))].into(), of, ..Sub::default() };
                gives = sub.ty(&gives);
            }
            if let (Some(i), true) = (split, calls_itself) {
                let pieces: Vec<Id> = way.vars.iter().filter(|(x, t)| *t == sig.params[i].arg.ty && !way.whole.contains(x)).map(|(x, _)| *x).collect();
                // (a function told which tag it has gives what its type says
                // of that one only)
                if !pieces.is_empty() && sig.params.iter().all(|p| p.arg.ty != Ty::Tag) {
                    env.selves.push((sig.clone(), i, pieces));
                }
            }
            let body = self.body(&env, &gives, depth);
            eqs.push(Eq { pats, body });
        }
        eqs
    }

    fn body(&mut self, env: &Env, gives: &Ty, depth: usize) -> Body {
        let mut env = env.clone();
        let mut locals = Vec::new();
        if self.chance(20) {
            for _ in 0..self.below(2) + 1 {
                // (what a `where` defines is worked out where a guard asks
                // for it, or once for all: it does nothing else)
                let pure = env.quiet(self.often(&env));
                let l = self.local(&pure, 2, false);
                self.defines(&mut env, &l);
                locals.push(l);
            }
        }
        let mut guards = Vec::new();
        if self.chance(25) {
            for _ in 0..self.below(2) + 1 {
                let pure = env.quiet(self.often(&env));
                let when = self.term(&pure, &Ty::Bool, 2);
                guards.push((when, self.term(&env, gives, depth - 1)));
            }
        }
        Body { guards, last: self.term(&env, gives, depth), locals }
    }

    fn local(&mut self, env: &Env, depth: usize, pats: bool) -> Local {
        match self.below(4) {
            0 => {
                self.fuel -= 5;
                Local::Def(self.def(Some(env)))
            }
            1 if pats => {
                let ty = pair(self.ty(1, &env.types), self.ty(1, &env.types));
                let (x, y) = (self.id(), self.id());
                Local::Pat(Pat::Pair(Box::new(Pat::Var(x)), Box::new(Pat::Var(y))), self.term(env, &ty, depth))
            }
            _ => {
                let ty = self.ty(2, &env.types);
                let is = self.term(env, &ty, depth);
                let uses = is.uses();
                // (what has effects cannot be a value of a type that is written)
                let signed = self.chance(50) && uses.effects.is_empty() && !uses.mutates;
                Local::Val { id: self.id(), signed, is }
            }
        }
    }

    /// What `l` defines is in scope.
    fn defines(&self, env: &mut Env, l: &Local) {
        match l {
            Local::Val { id, is, .. } => env.vars.push((*id, is.ty.clone())),
            Local::Def(d) => env.funs.push(d.sig.clone()),
            Local::Pat(Pat::Pair(a, b), e) => {
                if let (Pat::Var(x), Pat::Var(y), Ty::Pair(s, t)) = (&**a, &**b, &e.ty) {
                    env.vars.push((*x, Ty::clone(s)));
                    env.vars.push((*y, Ty::clone(t)));
                }
            }
            Local::Pat(..) => {}
        }
    }

    // -- patterns --

    /// Whether what is of this type can be told apart.
    fn splits(&self, t: &Ty) -> bool {
        match t {
            Ty::Data(EXPR, _) => false,
            Ty::Data(..) | Ty::Pair(..) | Ty::Bool | Ty::Int | Ty::Char | Ty::Str | Ty::Tag | Ty::Word(_) | Ty::Float => true,
            _ => false,
        }
    }

    /// Patterns that cover what is of type `t`, and no two of which match
    /// the same, but for one that may come last.
    fn cover(&mut self, t: &Ty, depth: usize) -> Vec<Way> {
        let mut ways = self.split(t, depth);
        if ways.len() > 2 && *t != Ty::Tag && self.chance(35) {
            // the last few are one
            let keep = ways.len() - 1 - self.below(ways.len() - 2);
            ways.truncate(keep);
            ways.push(self.any(t));
        }
        if self.chance(10) {
            for w in &mut ways {
                if let Some(p @ (Pat::Ctor { .. } | Pat::Pair(..))) = w.pat.clone() {
                    let x = self.id();
                    w.vars.push((x, t.clone()));
                    w.whole.push(x);
                    w.pat = Some(Pat::As(x, Box::new(p)));
                }
            }
        }
        ways
    }

    fn any(&mut self, t: &Ty) -> Way {
        let x = self.id();
        Way { pat: Some(Pat::Var(x)), vars: vec![(x, t.clone())], erased: Vec::new(), whole: vec![x] }
    }

    fn split(&mut self, t: &Ty, depth: usize) -> Vec<Way> {
        if depth == 0 || !self.splits(t) {
            return vec![self.any(t)];
        }
        let lit = |l| Way { pat: Some(Pat::Lit(l)), ..Way::default() };
        match t {
            Ty::Bool => vec![lit(Lit::Bool(true)), lit(Lit::Bool(false))],
            Ty::Tag => (0..3).map(|i| lit(Lit::Tag(i))).collect(),
            Ty::Int | Ty::Char | Ty::Str | Ty::Word(_) | Ty::Float => {
                let mut ways: Vec<Way> = Vec::new();
                for _ in 0..self.below(2) + 1 {
                    let l = self.literal(t);
                    // (-0.0 is 0.0, and what is no number is no pattern)
                    let odd = matches!(&l, Lit::Float(x) if x.is_sign_negative()) || matches!(&l, Lit::Int(n) if *n < 0);
                    if !odd && ways.iter().all(|w| !matches!(&w.pat, Some(Pat::Lit(m)) if *m == l)) {
                        ways.push(lit(l));
                    }
                }
                ways.push(self.any(t));
                ways
            }
            Ty::Pair(a, b) => {
                let first = self.chance(50);
                let ways = self.split(if first { a } else { b }, depth - 1);
                let other: &Ty = if first { b } else { a };
                ways.into_iter()
                    .map(|w| {
                        let o = self.any(other);
                        let (p, q) = (w.pat.clone().expect("a pattern"), o.pat.clone().expect("a pattern"));
                        let (p, q) = if first { (p, q) } else { (q, p) };
                        Way { pat: Some(Pat::Pair(Box::new(p), Box::new(q))), whole: Vec::new(), ..w.and(o) }
                    })
                    .collect()
            }
            Ty::Data(id, args) => {
                let d = self.program.datas[*id as usize].clone();
                let sub = Sub::types(&d.params, args);
                let mut ways = Vec::new();
                for (n, c) in d.ctors.iter().enumerate() {
                    // (a type of its own has no name here: nothing says it)
                    let mut sub = sub.clone();
                    for v in c.vars.iter().filter(|v| !d.params.contains(v)) {
                        let fresh = self.id();
                        self.nameless.insert(fresh);
                        sub.types.insert(*v, Ty::Var(fresh));
                    }
                    let fields: Vec<Arg> = c.fields.iter().map(|f| Arg { ty: sub.ty(&f.ty), erased: f.erased }).collect();
                    let further = self.below(fields.len().max(1) * 2);
                    let mut so_far = vec![(Vec::new(), Way::default())];
                    for (i, f) in fields.iter().enumerate() {
                        let each = if i == further && !f.erased { self.split(&f.ty, depth - 1) } else { vec![self.any(&f.ty)] };
                        let mut more = Vec::new();
                        for (pats, way) in &so_far {
                            for e in &each {
                                // (no two patterns bind one variable)
                                let mut e = if so_far.len() > 1 { self.any(&f.ty) } else { e.clone() };
                                if f.erased {
                                    e.erased = std::mem::take(&mut e.vars);
                                }
                                let mut pats: Vec<Pat> = pats.clone();
                                pats.push(e.pat.clone().expect("a pattern"));
                                more.push((pats, way.clone().and(e)));
                            }
                        }
                        so_far = more;
                    }
                    for (args, way) in so_far {
                        ways.push(Way { pat: Some(Pat::Ctor { data: *id, ctor: n, args }), whole: Vec::new(), ..way });
                    }
                }
                ways
            }
            _ => vec![self.any(t)],
        }
    }

    // -- terms --

    fn literal(&mut self, t: &Ty) -> Lit {
        match t {
            Ty::Int if self.chance(70) => Lit::Int(self.below(10) as i64),
            Ty::Int => Lit::Int(self.pick(&EDGES)),
            Ty::Word(w) => {
                let n = self.pick(&EDGES);
                let bits = w.wrap(n.into());
                // (one that fits, so that it can be written)
                Lit::Int(w.value(bits) as i64)
            }
            Ty::Float => match self.pick(&FLOATS) {
                x if x == 0.0 && self.on == On::Glade => Lit::Float(0.0),
                x => Lit::Float(x),
            },
            Ty::Float32 => Lit::Float(self.pick(&[0.0, 1.5, -2.25, 0.1, 16777217.0])),
            Ty::Bool => Lit::Bool(self.chance(50)),
            Ty::Char => Lit::Char(self.pick(&CHARS)),
            Ty::Str => Lit::Str(self.pick(&STRINGS).to_string()),
            Ty::Tag => Lit::Tag(self.below(3)),
            _ => Lit::Unit,
        }
    }

    /// A term that is as good as a value.
    fn small(&mut self, env: &Env, t: &Ty) -> Term {
        let here = self.vars(env, t);
        if !here.is_empty() && self.chance(60) {
            return term(t.clone(), Is::Var(self.pick(&here)));
        }
        let is = match t {
            Ty::Var(_) => match here.is_empty() {
                false => Is::Var(self.pick(&here)),
                true => return self.reached(env, t).unwrap_or_else(|| panic!("nothing of type {t:?} in scope")),
            },
            Ty::Of(x) => Is::Call("mk", vec![term(Ty::Tag, Is::Var(*x))]),
            Ty::Pair(a, b) => Is::Pair(self.small(env, a), self.small(env, b)),
            Ty::Array(a) if !self.can_be(env, a) => {
                let none = term(list(Ty::clone(a)), Is::Ctor { data: LIST, ctor: 0, args: Vec::new() });
                Is::Call("Std.Collections.Array.fromList", vec![none])
            }
            Ty::Array(a) => Is::Array(vec![self.small(env, a), self.small(env, a)]),
            Ty::Vec(n, a) => Is::Vec((0..*n).map(|_| self.small(env, a)).collect()),
            Ty::Data(..) => return self.built(env, t, 0),
            Ty::Co(..) => return self.cocase(env, t, 0),
            Ty::Fun(args, gives, row) => return self.lambda(env, args, gives, row, 0),
            Ty::Ref(_) => panic!("a cell is only ever made by hand"),
            t => Is::Lit(self.literal(t)),
        };
        term(t.clone(), is)
    }

    /// Whether there is something of type `t` to be had: not of a type nothing
    /// is known of, `v` where an instance is for any `List v`.
    fn can_be(&mut self, env: &Env, t: &Ty) -> bool {
        match t {
            Ty::Var(_) => self.reached(env, t).is_some(),
            Ty::Pair(a, b) => self.can_be(env, a) && self.can_be(env, b),
            Ty::Vec(n, a) => *n == 0 || self.can_be(env, a),
            // (a function might be given one, but that is not looked for)
            Ty::Fun(_, a, _) => self.can_be(env, a),
            Ty::Data(id, args) => {
                // (the first constructor has nothing of its own type)
                let d = self.program.datas[*id as usize].clone();
                let sub = Sub::types(&d.params, args);
                let c = &d.ctors[0];
                *id == EXPR || c.fields.iter().all(|f| f.erased || matches!(f.ty, Ty::Var(v) if c.vars.contains(&v)) || self.can_be(env, &sub.ty(&f.ty)))
            }
            Ty::Co(id, args) => {
                let c = self.program.codatas.iter().find(|c| c.id == *id).expect("a codata type").clone();
                let sub = Sub::types(&c.params, args);
                c.dtors.iter().all(|(_, gives)| self.can_be(env, &sub.ty(gives)))
            }
            _ => true,
        }
    }

    /// Something of a type nothing is known of, where no variable is one:
    /// half of a pair that is, or what the trait it has makes of an `Int`.
    fn reached(&mut self, env: &Env, t: &Ty) -> Option<Term> {
        fn within(p: Term, t: &Ty, g: &mut Gen<'_>) -> Option<Term> {
            let Ty::Pair(a, b) = p.ty.clone() else { return (p.ty == *t).then_some(p) };
            let (x, y) = (g.id(), g.id());
            let half = |z: Id, u: &Ty| term(u.clone(), Is::Var(z));
            let e = within(half(x, &a), t, g).or_else(|| within(half(y, &b), t, g))?;
            let pat = Pat::Pair(Box::new(Pat::Var(x)), Box::new(Pat::Var(y)));
            Some(term(t.clone(), Is::Case(p, vec![Alt { pat, guard: None, body: e }])))
        }
        for (x, u) in &env.vars {
            if let Some(e) = within(term(u.clone(), Is::Var(*x)), t, self) {
                return Some(e);
            }
        }
        let tr = self.program.traits.first().filter(|_| self.has_trait(env, t)).cloned();
        let (of, method) = tr.and_then(|tr| tr.methods.iter().position(|(takes, gives)| *takes == [Ty::Int] && *gives == Ty::Var(tr.var)).map(|n| (tr.id, n)))?;
        let f = term(fun(vec![Ty::Int], t.clone()), Is::Method { of, method, at: t.clone() });
        Some(term(t.clone(), Is::App(f, vec![term(Ty::Int, Is::Lit(Lit::Int(1)))])))
    }

    /// The variables of type `t`.
    fn vars(&self, env: &Env, t: &Ty) -> Vec<Id> {
        env.vars.iter().filter(|(_, u)| u == t).map(|(x, _)| *x).collect()
    }

    fn lambda(&mut self, env: &Env, args: &[Arg], gives: &Ty, row: &Row, depth: usize) -> Term {
        let params: Vec<(Id, Arg)> = args.iter().map(|a| (self.id(), a.clone())).collect();
        let mut inside = env.doing(row);
        for (x, a) in &params {
            if a.erased { &mut inside.erased } else { &mut inside.vars }.push((*x, a.ty.clone()));
        }
        let body = self.term(&inside, gives, depth);
        term(Ty::Fun(args.to_vec(), Rc::new(gives.clone()), row.clone()), Is::Lam(params, body))
    }

    /// A constructor and its fields.
    fn built(&mut self, env: &Env, t: &Ty, depth: usize) -> Term {
        let Ty::Data(id, args) = t else { panic!("no data type") };
        let d = self.program.datas[*id as usize].clone();
        let own = |f: &Arg| f.ty.any(&|t| matches!(t, Ty::Data(i, _) if i == id));
        let mut can = Vec::new();
        for (n, c) in d.ctors.iter().enumerate() {
            let mut sub = Sub::default();
            let free: Vec<Id> = c.vars.iter().chain(&d.params).copied().collect();
            let fits = c.gives.iter().zip(args).all(|(g, a)| matches(g, a, &free, &mut sub));
            // (the first is made of nothing of its own type)
            if fits && (n == 0 || depth > 0 || !c.fields.iter().any(own)) {
                can.push((n, sub));
            }
        }
        can.retain(|(n, sub)| {
            // (a type of its own is any there is)
            let c = &d.ctors[*n];
            let own = |t: &Ty| matches!(t, Ty::Var(v) if c.vars.contains(v));
            c.fields.iter().all(|f| f.erased || own(&sub.ty(&f.ty)) || self.can_be(env, &sub.ty(&f.ty)))
        });
        assert!(!can.is_empty(), "nothing of type {t:?} can be made");
        let (n, mut sub) = self.pick(&can);
        let c = &d.ctors[n];
        for v in &c.vars {
            if !sub.types.contains_key(v) {
                let ty = self.ty(1, &env.types);
                sub.types.insert(*v, ty);
            }
        }
        let args = c.fields.iter().map(|f| self.given(env, f, &sub.ty(&f.ty), depth.saturating_sub(1))).collect();
        term(t.clone(), Is::Ctor { data: *id, ctor: n, args })
    }

    /// Something for a parameter or a field: anything at all for one that is
    /// erased, which is never worked out.
    fn given(&mut self, env: &Env, to: &Arg, ty: &Ty, depth: usize) -> Term {
        if !to.erased {
            return self.term(env, ty, depth);
        }
        let mut env = env.quiet(self.often(env));
        let erased = std::mem::take(&mut env.erased);
        // (and what was erased where this is, in another such place)
        env.unseen.extend(erased.iter().map(|(x, _)| *x));
        env.vars.extend(erased);
        term(ty.clone(), Is::Erased(self.term(&env, ty, depth.min(1))))
    }

    fn cocase(&mut self, env: &Env, t: &Ty, depth: usize) -> Term {
        let Ty::Co(id, args) = t else { panic!("no codata type") };
        let c = self.program.codatas.iter().find(|c| c.id == *id).expect("a codata type").clone();
        let sub = Sub::types(&c.params, args);
        let pure = env.quiet(self.often(env));
        let methods = c
            .dtors
            .iter()
            .map(|(takes, gives)| {
                let takes: Vec<Arg> = takes.iter().map(|t| arg(sub.ty(t))).collect();
                match takes.is_empty() {
                    true => self.term(&pure, &sub.ty(gives), depth),
                    false => self.lambda(&pure, &takes, &sub.ty(gives), &Row::default(), depth),
                }
            })
            .collect();
        term(t.clone(), Is::Cocase(methods))
    }

    fn term(&mut self, env: &Env, t: &Ty, depth: usize) -> Term {
        self.fuel -= 1;
        if depth == 0 || self.fuel <= 0 {
            return self.small(env, t);
        }
        use How::*;
        let hows = [
            (Var, 5), (Small, 1), (Made, 5), (Call, 8), (Apply, 5), (Prelude, 5), (If, 2), (Case, 5), (Let, 4), (Handle, 3),
            (Perform, 6), (Method, 4), (Redex, 1), (Field, 3), (Pipe, 1), (Cell, 2), (Again, 6), (Later, 3),
        ];
        let total: usize = hows.iter().map(|(_, n)| n).sum();
        for _ in 0..12 {
            let mut at = self.below(total);
            let how = hows.iter().find(|(_, n)| if at < *n { true } else { at -= n; false }).expect("one of them").0;
            if let Some(e) = self.make(how, env, t, depth - 1) {
                debug_assert_eq!(e.ty, *t, "{how:?}");
                return e;
            }
        }
        self.small(env, t)
    }

    /// A term of type `t` made as `how` says, if it can be.
    fn make(&mut self, how: How, env: &Env, t: &Ty, depth: usize) -> Option<Term> {
        // (what has a type with no name is made only as needs no type written)
        let nameless = t.any(&|t| matches!(t, Ty::Var(v) if self.nameless.contains(v)));
        if nameless && !matches!(how, How::Var | How::Small | How::Apply) {
            return None;
        }
        let is = match how {
            How::Var => {
                let here = self.vars(env, t);
                if here.is_empty() {
                    return None;
                }
                Is::Var(self.pick(&here))
            }
            How::Small => return Some(self.small(env, t)),
            How::Made => match t {
                Ty::Pair(a, b) => Is::Pair(self.term(env, a, depth), self.term(env, b, depth)),
                Ty::Array(a) if self.can_be(env, a) => Is::Array((0..self.below(3) + 2).map(|_| self.term(env, a, depth)).collect()),
                Ty::Vec(n, a) => Is::Vec((0..*n).map(|_| self.term(env, a, depth)).collect()),
                Ty::Data(..) => return Some(self.built(env, t, depth)),
                Ty::Co(..) => return Some(self.cocase(env, t, depth)),
                Ty::Fun(args, gives, row) => return Some(self.lambda(env, args, gives, row, depth)),
                _ => return None,
            },
            How::Call => return self.called(env, t, depth),
            How::Apply => {
                let gives = |u: &Ty| match u {
                    Ty::Fun(args, gives, row) if row.within(&env.row) => (0..=args.len()).find(|n| {
                        *n > 0 && if *n == args.len() { **gives == *t } else { Ty::Fun(args[*n..].to_vec(), gives.clone(), row.clone()) == *t }
                    }),
                    _ => None,
                };
                let can: Vec<(Id, Ty, usize)> = env.vars.iter().filter_map(|(x, u)| gives(u).map(|n| (*x, u.clone(), n))).collect();
                if can.is_empty() {
                    return None;
                }
                let (x, u, n) = self.pick(&can);
                let Ty::Fun(takes, ..) = &u else { unreachable!() };
                let args = takes[..n].iter().map(|a| self.given(env, a, &a.ty, depth)).collect();
                Is::App(term(u.clone(), Is::Var(x)), args)
            }
            How::Prelude => return self.prelude(env, t, depth),
            How::If => Is::If(self.term(env, &Ty::Bool, depth), self.term(env, t, depth), self.term(env, t, depth)),
            How::Case => return self.case(env, t, depth),
            How::Let => {
                let mut inside = env.clone();
                let mut locals = Vec::new();
                for _ in 0..self.below(3) + 1 {
                    let l = self.local(&inside, depth, true);
                    self.defines(&mut inside, &l);
                    locals.push(l);
                }
                Is::Let(locals, self.term(&inside, t, depth))
            }
            How::Handle => return self.handle(env, t, depth),
            How::Perform => {
                let mut can = Vec::new();
                for (id, at) in &env.row.effects {
                    let e = self.program.effects.iter().find(|e| e.id == *id).expect("an effect");
                    let sub = Sub::types(&e.params, at);
                    for (n, op) in e.ops.iter().enumerate() {
                        if sub.ty(&op.gives) == *t {
                            can.push((*id, n, op.takes.iter().map(|t| sub.ty(t)).collect::<Vec<_>>()));
                        }
                    }
                }
                if can.is_empty() {
                    return None;
                }
                let (effect, op, takes) = self.pick(&can);
                Is::Perform { effect, op, args: takes.iter().map(|t| self.term(env, t, depth)).collect() }
            }
            How::Method => return self.method(env, t, depth),
            How::Redex => {
                let takes = vec![arg(self.ty(1, &env.types))];
                let f = self.lambda(env, &takes, t, &env.row.clone(), depth);
                let x = self.term(env, &takes[0].ty, depth);
                Is::App(f, vec![x])
            }
            How::Field => return self.field(env, t, depth),
            How::Pipe => {
                // (its row variable takes what is resumed once at most)
                if self.often(env) || !self.small_type(t) {
                    return None;
                }
                let ty = self.ty(1, &env.types);
                let f = self.term(env, &fun(vec![ty.clone()], t.clone()), depth);
                Is::Pipe(self.term(env, &ty, depth), f)
            }
            How::Cell => {
                if !env.row.mutates {
                    return None;
                }
                let cells: Vec<(Id, Ty)> = env.vars.iter().filter(|(_, u)| matches!(u, Ty::Ref(_))).cloned().collect();
                let cell = |t: &Ty| Ty::Ref(Rc::new(t.clone()));
                if let Some((x, _)) = cells.iter().find(|(_, u)| *u == cell(t)) {
                    Is::Call("Std.Ref.get", vec![term(cell(t), Is::Var(*x))])
                } else if let (Some((x, u @ Ty::Ref(of))), Ty::Unit) = (cells.first(), t) {
                    let new = self.term(env, of, depth);
                    Is::Call("Std.Ref.set", vec![term(u.clone(), Is::Var(*x)), new])
                } else {
                    // a new one, and something done with it
                    let ty = if self.small_type(t) && self.chance(50) { t.clone() } else { self.ty(1, &env.types) };
                    let x = self.id();
                    let first = self.term(env, &ty, depth);
                    let made = Local::Val { id: x, signed: false, is: term(cell(&ty), Is::Call("Std.Ref.new", vec![first])) };
                    let inside = env.with([(x, cell(&ty))]);
                    Is::Let(vec![made], self.term(&inside, t, depth))
                }
            }
            How::Later => return self.later(env, t, depth),
            How::Again => {
                // the function being defined, on a piece of what it was given
                let can: Vec<_> = env.selves.iter().filter(|(s, ..)| s.gives == *t && s.row.within(&env.row)).cloned().collect();
                if can.is_empty() {
                    return None;
                }
                let (sig, at, pieces) = self.pick(&can);
                let params: Vec<Arg> = sig.params.iter().map(|p| p.arg.clone()).collect();
                let args = params
                    .iter()
                    .enumerate()
                    .map(|(i, p)| if i == at { term(p.ty.clone(), Is::Var(self.pick(&pieces))) } else { self.given(env, p, &p.ty, depth.min(1)) })
                    .collect();
                let own = sig.vars.iter().map(|v| Ty::Var(*v)).collect();
                let f = term(Ty::Fun(params, Rc::new(sig.gives.clone()), sig.row.clone()), Is::Def { def: sig.id, at: own, written: false, any_row: sig.row_var.is_some() });
                Is::App(f, args)
            }
        };
        Some(term(t.clone(), is))
    }

    /// A type for `v`, one of `sig`'s variables: one that has the trait it
    /// wants.
    fn type_for(&mut self, sig: &Sig, v: Id, env: &Env) -> Ty {
        if !sig.wants.iter().any(|(_, w)| *w == v) {
            return self.ty(1, &env.types);
        }
        self.with_trait(env, 1)
    }

    /// A type that has the program's trait; `Int` if none is found, which
    /// may not.
    fn with_trait(&mut self, env: &Env, depth: usize) -> Ty {
        let mut can: Vec<Ty> = env.wants.iter().map(|(_, v)| Ty::Var(*v)).collect();
        can.retain(|t| self.reached(env, t).is_some());
        let instances: Vec<(Vec<Id>, Ty)> = self.program.instances.iter().map(|i| (i.vars.clone(), i.at.clone())).collect();
        for (vars, at) in instances {
            if vars.is_empty() {
                can.push(at);
            } else if depth > 0 {
                let args: Vec<Ty> = vars.iter().map(|_| self.with_trait(env, depth - 1)).collect();
                can.push(Sub::types(&vars, &args).ty(&at));
            }
        }
        if can.is_empty() { Ty::Int } else { self.pick(&can) }
    }

    /// Whether `t` has the program's trait, given what is known in `env`.
    fn has_trait(&self, env: &Env, t: &Ty) -> bool {
        if let Ty::Var(v) = t {
            return env.wants.iter().any(|(_, w)| w == v);
        }
        self.program.instances.iter().any(|i| {
            let mut sub = Sub::default();
            matches(&i.at, t, &i.vars, &mut sub) && i.wants.iter().all(|v| sub.types.get(v).is_some_and(|t| self.has_trait(env, t)))
        })
    }

    /// One of the program's functions, or a local one, that gives `t`, given
    /// all it takes; or, if `t` is a function, only what comes before that.
    fn called(&mut self, env: &Env, t: &Ty, depth: usize) -> Option<Term> {
        let mut sigs: Vec<Rc<Sig>> = self.program.defs.iter().map(|d| d.sig.clone()).collect();
        sigs.extend(env.funs.iter().cloned());
        let mut can = Vec::new();
        for sig in sigs {
            let mut free: Vec<Id> = sig.vars.clone();
            free.extend(sig.params.iter().filter(|p| p.arg.ty == Ty::Tag).map(|p| p.id));
            let mut sub = self.sub();
            if matches(&sig.gives, t, &free, &mut sub) {
                can.push((sig.clone(), sub, sig.params.len()));
            }
            // (one performing what it is given is not told what that is)
            let Ty::Fun(takes, ..) = t else { continue };
            let Some(n) = sig.params.len().checked_sub(takes.len()).filter(|_| sig.row_var.is_none()) else { continue };
            // (what a type mentions has to be given)
            if sig.params[n..].iter().any(|p| p.arg.ty == Ty::Tag) {
                continue;
            }
            let rest = Ty::Fun(sig.params[n..].iter().map(|p| p.arg.clone()).collect(), Rc::new(sig.gives.clone()), sig.row.clone());
            let mut sub = self.sub();
            if matches(&rest, t, &free, &mut sub) {
                can.push((sig.clone(), sub, n));
            }
        }
        if can.is_empty() {
            return None;
        }
        let (sig, sub, n) = self.pick(&can);
        self.call(env, &sig, sub, n, depth)
    }

    /// `sig` given the first `n` things it takes, where its variables are
    /// what `sub` says, and whatever does for the others.
    fn call(&mut self, env: &Env, sig: &Rc<Sig>, mut sub: Sub, n: usize, depth: usize) -> Option<Term> {
        for v in &sig.vars {
            if !sub.types.contains_key(v) {
                let t = self.type_for(sig, *v, env);
                sub.types.insert(*v, t);
            }
        }
        if !sub.types.values().all(|t| self.small_type(t)) || !sig.wants.iter().all(|(_, v)| self.has_trait(env, &sub.types[v])) {
            return None;
        }
        if let Some((e, many)) = sig.row_var {
            // it does what is done here, which is resumed no more often than
            // it allows
            if !many && self.often(env) {
                return None;
            }
            sub.rows.insert(e, env.row.clone());
        }
        let tag = sig.params.iter().find(|p| p.arg.ty == Ty::Tag).map(|p| p.id);
        if let Some(t) = tag {
            if !sub.tags.contains_key(&t) {
                let is = if env.tags.is_empty() || self.chance(50) { TagIs::Known(self.below(3)) } else { TagIs::Var(self.pick(&env.tags)) };
                sub.tags.insert(t, is);
            }
        }
        let row = sub.row(&sig.row);
        if n == sig.params.len() && !row.within(&env.row) {
            return None;
        }
        // (`known_bug_an_effect_is_of_a_function`)
        if row.effects.iter().flat_map(|(_, at)| at).any(|t| t.any(&|t| matches!(t, Ty::Fun(..)))) {
            return None;
        }
        let mut args = Vec::new();
        for p in &sig.params[..n] {
            args.push(match (&p.arg.ty, sub.tags.get(&p.id)) {
                (Ty::Tag, Some(TagIs::Known(i))) => term(Ty::Tag, Is::Lit(Lit::Tag(*i))),
                (Ty::Tag, Some(TagIs::Var(x))) => term(Ty::Tag, Is::Var(*x)),
                (ty, _) => self.given(env, &p.arg, &sub.ty(ty), depth),
            });
        }
        let params: Vec<Arg> = sig.params.iter().map(|p| Arg { ty: sub.ty(&p.arg.ty), erased: p.arg.erased }).collect();
        let gives = sub.ty(&sig.gives);
        let at = sig.vars.iter().map(|v| sub.types[v].clone()).collect();
        let whole = Ty::Fun(params.clone(), Rc::new(gives.clone()), row.clone());
        let f = term(whole.clone(), Is::Def { def: sig.id, at, written: self.chance(30), any_row: sig.row_var.is_some() });
        if n == 0 {
            return Some(f);
        }
        let ty = if n == params.len() { gives } else { Ty::Fun(params[n..].to_vec(), Rc::new(gives), row) };
        Some(term(ty, Is::App(f, args)))
    }

    /// A function, or a constructor, given the first of what it takes; then
    /// the rest, for its answer to be used in what gives `t`.
    fn later(&mut self, env: &Env, t: &Ty, depth: usize) -> Option<Term> {
        // (what is given is worked out here, and does nothing else)
        let pure = env.quiet(self.often(env));
        let first = if self.chance(70) { self.some_of_call(&pure, t, depth) } else { self.some_of_built(&pure, depth) }?;
        let Ty::Fun(rest, gives, row) = first.ty.clone() else { unreachable!("a function") };
        let f = self.id();
        let mut inside = env.with([(f, first.ty.clone())]);
        let mut locals = vec![Local::Val { id: f, signed: self.chance(50), is: first.clone() }];
        if !row.within(&env.row) {
            return Some(term(t.clone(), Is::Let(locals, self.term(&inside, t, depth))));
        }
        let args = rest.iter().map(|a| self.given(&inside, a, &a.ty, depth.min(1))).collect();
        let all = term(Ty::clone(&gives), Is::App(term(first.ty, Is::Var(f)), args));
        let last = if *gives == *t {
            all
        } else {
            let x = self.id();
            inside.vars.push((x, all.ty.clone()));
            locals.push(Local::Val { id: x, signed: false, is: all });
            self.term(&inside, t, depth)
        };
        Some(term(t.clone(), Is::Let(locals, last)))
    }

    /// One of the functions here, one that gives `t` if there is one, and not
    /// all it takes.
    fn some_of_call(&mut self, env: &Env, t: &Ty, depth: usize) -> Option<Term> {
        let sigs = self.program.defs.iter().map(|d| &d.sig).chain(&env.funs);
        // (one performing what it is given is not told what that is)
        let sigs: Vec<Rc<Sig>> = sigs.filter(|s| s.params.len() > 1 && s.row_var.is_none()).cloned().collect();
        let of = self.sub();
        let to_give = |sig: &Rc<Sig>| {
            let mut free = sig.vars.clone();
            free.extend(sig.params.iter().filter(|p| p.arg.ty == Ty::Tag).map(|p| p.id));
            let mut sub = of.clone();
            matches(&sig.gives, t, &free, &mut sub).then(|| (sig.clone(), sub))
        };
        let mut can: Vec<(Rc<Sig>, Sub)> = sigs.iter().filter_map(to_give).collect();
        if can.is_empty() {
            can = sigs.into_iter().map(|s| (s, self.sub())).collect();
        }
        if can.is_empty() {
            return None;
        }
        let (sig, sub) = self.pick(&can);
        // (the tag, which the rest may mention, is the first)
        let n = self.below(sig.params.len() - 1) + 1;
        self.call(env, &sig, sub, n, depth)
    }

    /// A constructor, and not all its fields.
    fn some_of_built(&mut self, env: &Env, depth: usize) -> Option<Term> {
        let mut can = Vec::new();
        for d in self.program.datas.iter().filter(|d| d.style != Style::Record && d.id != LIST) {
            can.extend(d.ctors.iter().enumerate().filter(|(_, c)| c.fields.len() > 1).map(|(n, c)| (d.id, d.params.clone(), n, c.clone())));
        }
        if can.is_empty() {
            return None;
        }
        let (data, params, ctor, c) = self.pick(&can);
        let mut sub = self.sub();
        for v in c.vars.iter().chain(&params) {
            sub.types.insert(*v, self.ty(1, &env.types));
        }
        let fields: Vec<Arg> = c.fields.iter().map(|f| Arg { ty: sub.ty(&f.ty), erased: f.erased }).collect();
        if !fields.iter().all(|f| f.erased || self.can_be(env, &f.ty)) {
            return None;
        }
        let n = self.below(fields.len() - 1) + 1;
        let args = fields[..n].iter().map(|f| self.given(env, f, &f.ty, depth)).collect();
        let gives = Ty::Data(data, c.gives.iter().map(|g| sub.ty(g)).collect());
        Some(term(Ty::Fun(fields[n..].to_vec(), Rc::new(gives), Row::default()), Is::Ctor { data, ctor, args }))
    }

    /// Whether something that may be done here may be resumed more than once.
    fn often(&self, env: &Env) -> bool {
        let many = |id: &Id| self.program.effects.iter().any(|e| e.id == *id && e.ops.iter().any(|o| o.many));
        env.row.effects.iter().any(|(id, _)| many(id)) || env.many
    }

    fn method(&mut self, env: &Env, t: &Ty, depth: usize) -> Option<Term> {
        let Trait { id, var, methods } = self.program.traits.first()?.clone();
        let mut can = Vec::new();
        for (n, (takes, gives)) in methods.iter().enumerate() {
            let mut sub = Sub::default();
            if !matches(gives, t, &[var], &mut sub) {
                continue;
            }
            if sub.types.is_empty() {
                let at = self.with_trait(env, 1);
                sub.types.insert(var, at);
            }
            if self.has_trait(env, &sub.types[&var]) {
                can.push((n, sub, takes.clone()));
            }
        }
        if can.is_empty() {
            return None;
        }
        let (n, sub, takes) = self.pick(&can);
        let takes: Vec<Ty> = takes.iter().map(|t| sub.ty(t)).collect();
        let args = takes.iter().map(|t| self.term(env, t, depth)).collect();
        let f = term(fun(takes, t.clone()), Is::Method { of: id, method: n, at: sub.types[&var].clone() });
        Some(term(t.clone(), Is::App(f, args)))
    }

    fn case(&mut self, env: &Env, t: &Ty, depth: usize) -> Option<Term> {
        let vars: Vec<(Id, Ty)> = env.vars.iter().filter(|(x, u)| self.splits(u) && !env.unseen.contains(x)).cloned().collect();
        let e = if !vars.is_empty() && self.chance(65) {
            let (x, u) = self.pick(&vars);
            term(u, Is::Var(x))
        } else {
            let mut u = self.ty(2, &env.types);
            if !self.splits(&u) {
                u = maybe(u);
            }
            self.term(env, &u, depth)
        };
        if env.is_unseen(&e) {
            return None;
        }
        let mut alts = Vec::new();
        let ways = self.cover(&e.ty, 2);
        for way in ways {
            let mut inside = env.with(way.vars.clone());
            inside.erased.extend(way.erased.clone());
            let mut gives = t.clone();
            if let (Some(Pat::Lit(Lit::Tag(n))), Is::Var(x)) = (&way.pat, &*e.is) {
                let of = self.of();
                inside = inside.knowing(*x, *n, &of);
                gives = Sub { tags: [(*x, TagIs::Known(*n))].into(), of, ..Sub::default() }.ty(t);
            }
            // a piece of what a function takes apart is a piece of a piece
            if let Is::Var(x) = *e.is {
                for (_, _, pieces) in &mut inside.selves {
                    if pieces.contains(&x) {
                        pieces.extend(way.vars.iter().filter(|(_, u)| *u == e.ty).map(|(y, _)| *y));
                    }
                }
            }
            let pat = way.pat.expect("a pattern");
            if self.chance(15) {
                let pure = inside.quiet(self.often(&inside));
                let guard = Some(self.term(&pure, &Ty::Bool, depth.min(1)));
                // (the two alternatives have a pattern each, of the same
                // variables, which each binds for itself)
                alts.push(Alt { pat: pat.clone(), guard, body: self.term(&inside, &gives, depth) });
            }
            alts.push(Alt { pat, guard: None, body: self.term(&inside, &gives, depth) });
        }
        Some(term(t.clone(), Is::Case(e, alts)))
    }

    fn handle(&mut self, env: &Env, t: &Ty, depth: usize) -> Option<Term> {
        let can: Vec<Effect> = self.program.effects.iter().filter(|e| !env.row.has(e.id)).cloned().collect();
        if can.is_empty() || env.row.var.is_some() {
            return None;
        }
        // (a handler that gives back a function would have to say what
        // calling it may do; and its clauses, functions of what is still to
        // come, would make it one to be called once, which where it goes may
        // not be: `linear.rs`, *Call-once functions*)
        if matches!(t, Ty::Fun(..)) {
            return None;
        }
        let e = self.pick(&can);
        let at: Vec<Ty> = e.params.iter().map(|_| self.state(&env.types)).collect();
        let sub = Sub::types(&e.params, &at);
        // the state passed along, if there is one; or any answer
        let state = at.first().filter(|_| env.row.is_empty() && self.below(4) > 0).cloned();
        let gives = match &state {
            Some(s) => fun(vec![s.clone()], t.clone()),
            None => t.clone(),
        };
        let x = self.id();
        let (ty, last) = self.returned(env, x, &gives, depth);
        // (a function being defined is not called in what is handled, which
        // it would be again for each time that goes on)
        let mut inside = env.doing(&env.row.with(e.id, at.clone()));
        inside.selves.clear();
        let body = self.term(&inside, &ty, depth);
        let mut env = env.clone();
        env.selves.clear();
        let result = (x, last);
        let mut clauses = Vec::new();
        for op in &e.ops {
            let args: Vec<(Id, Ty)> = op.takes.iter().map(|t| (self.id(), sub.ty(t))).collect();
            let k = self.id();
            let goes = Ty::Fun(vec![arg(sub.ty(&op.gives))], Rc::new(gives.clone()), env.row.clone());
            let resume = term(goes.clone(), Is::Var(k));
            let mut here = env.with(args.clone());
            let answer = |g: &mut Self, here: &Env| {
                let a = g.term(here, &sub.ty(&op.gives), depth.min(2));
                term(gives.clone(), Is::App(resume.clone(), vec![a]))
            };
            let body = match (&state, self.below(6)) {
                (Some(s), _) => {
                    let x = self.id();
                    here.vars.push((x, s.clone()));
                    let next = answer(self, &here);
                    let state = match args.first() {
                        Some((new, _)) if self.chance(80) => term(s.clone(), Is::Var(*new)),
                        _ => self.term(&here, s, depth.min(1)),
                    };
                    let Is::App(k, a) = *next.is else { unreachable!() };
                    let next = term(gives.clone(), Is::App(k, a));
                    term(gives.clone(), Is::Lam(vec![(x, arg(s.clone()))], term(t.clone(), Is::App(next, vec![state]))))
                }
                // goes on twice, and something is done with both
                (_, 0..=3) if op.many && self.chance(60) => {
                    let mut locals = Vec::new();
                    for _ in 0..2 {
                        let (x, next) = (self.id(), answer(self, &here));
                        here.vars.push((x, t.clone()));
                        locals.push(Local::Val { id: x, signed: false, is: next });
                    }
                    let both = match (t, &here.vars[here.vars.len() - 2..]) {
                        (Ty::Int | Ty::Word(_) | Ty::Float, [(x, _), (y, _)]) => Is::Bin("-", term(t.clone(), Is::Var(*x)), term(t.clone(), Is::Var(*y))),
                        (Ty::Str, [(x, _), (y, _)]) => Is::Bin("++", term(t.clone(), Is::Var(*x)), term(t.clone(), Is::Var(*y))),
                        _ => *self.term(&here, t, depth).is,
                    };
                    term(t.clone(), Is::Let(locals, term(t.clone(), both)))
                }
                // as often as it likes
                (_, 0..=3) if op.many => {
                    here.vars.push((k, goes.clone()));
                    self.term(&here, t, depth)
                }
                (_, 0) => self.term(&here, t, depth),
                // goes on, and then something is done with what comes back
                (_, 1 | 2) => {
                    let next = answer(self, &here);
                    let x = self.id();
                    // (used once: used more, going on would count as often)
                    let after = (0..4).map(|_| self.returned(&here, x, t, depth.min(1))).find(|(ty, _)| ty == t);
                    match after {
                        Some((_, body)) => term(t.clone(), Is::Let(vec![Local::Val { id: x, signed: false, is: next }], body)),
                        None => next,
                    }
                }
                (_, 3) => {
                    let when = self.term(&here, &Ty::Bool, depth.min(1));
                    let next = answer(self, &here);
                    let leave = self.term(&here, t, depth.min(1));
                    term(t.clone(), Is::If(when, next, leave))
                }
                _ => answer(self, &here),
            };
            clauses.push(Clause { args: args.iter().map(|(x, _)| *x).collect(), resume: k, goes, body });
        }
        let handled = term(gives, Is::Handle { effect: e.id, inside: inside.row, body, result, clauses });
        Some(match state {
            Some(s) => {
                let first = self.term(&env, &s, depth.min(1));
                term(t.clone(), Is::App(handled, vec![first]))
            }
            None => handled,
        })
    }

    /// What a handler's `return x` gives, of type `t`, and the type of `x`,
    /// which it uses once, unless there is nothing to it.
    fn returned(&mut self, env: &Env, x: Id, t: &Ty, depth: usize) -> (Ty, Term) {
        let mut pure = env.clone();
        pure.selves.clear();
        let is = |t: &Ty| term(t.clone(), Is::Var(x));
        if self.chance(15) {
            return (Ty::Unit, self.term(&pure, t, depth));
        }
        self.program.once.push(x);
        match t {
            Ty::Fun(args, gives, row) if self.chance(80) => {
                let params: Vec<(Id, Arg)> = args.iter().map(|a| (self.id(), a.clone())).collect();
                let inside = pure.doing(row).with(params.iter().filter(|(_, a)| !a.erased).map(|(x, a)| (*x, a.ty.clone())));
                let (ty, e) = self.returned(&inside, x, gives, depth);
                (ty, term(t.clone(), Is::Lam(params, e)))
            }
            Ty::Int | Ty::Word(_) | Ty::Float if self.chance(50) => {
                let more = self.term(&pure, t, depth.min(1));
                (t.clone(), term(t.clone(), Is::Bin("+", is(t), more)))
            }
            Ty::Str if self.chance(50) => {
                let more = self.term(&pure, t, depth.min(1));
                (t.clone(), term(t.clone(), Is::Bin("++", more, is(t))))
            }
            Ty::Pair(a, b) if self.chance(70) => {
                let more = self.term(&pure, a, depth.min(1));
                (Ty::clone(b), term(t.clone(), Is::Pair(more, is(b))))
            }
            Ty::Data(..) if self.chance(70) => {
                // in one of the constructor's fields
                let mut e = self.built(&pure, t, 1);
                let Is::Ctor { data, ctor, args } = &mut *e.is else { unreachable!("a constructor") };
                let c = &self.program.datas[*data as usize].ctors[*ctor];
                let erased = c.fields.last().is_some_and(|f| f.erased);
                // (one with a type of its own takes a field any number of
                // times: see `known_bug_a_field_after_a_type_is_taken_once`)
                let own = c.vars.iter().any(|v| !c.gives.iter().any(|t| t.mentions(*v)));
                match args.last_mut() {
                    Some(last) if !erased && !own => {
                        let ty = last.ty.clone();
                        *last = is(&ty);
                        (ty, e)
                    }
                    _ => (t.clone(), is(t)),
                }
            }
            _ => (t.clone(), is(t)),
        }
    }

    /// A record's field, a record with one changed, or what a codata value
    /// gives.
    fn field(&mut self, env: &Env, t: &Ty, depth: usize) -> Option<Term> {
        if let Ty::Data(id, args) = t {
            let d = self.program.datas[*id as usize].clone();
            if d.style == Style::Record {
                let n = self.below(d.ctors[0].fields.len());
                let of = Sub::types(&d.params, args).ty(&d.ctors[0].fields[n].ty);
                let old = self.term(env, t, depth);
                // (its other fields are read, as a pattern would)
                if env.is_unseen(&old) {
                    return Some(old);
                }
                return Some(term(t.clone(), Is::Update(old, *id, n, self.term(env, &of, depth))));
            }
        }
        let mut can = Vec::new();
        for d in self.program.datas.iter().filter(|d| d.style == Style::Record) {
            for (n, f) in d.ctors[0].fields.iter().enumerate() {
                let mut sub = Sub::default();
                if self.small_type(t) && matches(&f.ty, t, &d.params, &mut sub) {
                    can.push((true, d.id, d.params.clone(), n, sub, Vec::new()));
                }
            }
        }
        for c in &self.program.codatas {
            for (n, (takes, gives)) in c.dtors.iter().enumerate() {
                let mut sub = Sub::default();
                if self.small_type(t) && matches(gives, t, &c.params, &mut sub) {
                    can.push((false, c.id, c.params.clone(), n, sub, takes.clone()));
                }
            }
        }
        if can.is_empty() {
            return None;
        }
        let (record, id, params, n, mut sub, takes) = self.pick(&can);
        for v in &params {
            if !sub.types.contains_key(v) {
                let ty = self.ty(1, &env.types);
                sub.types.insert(*v, ty);
            }
        }
        let args: Vec<Ty> = params.iter().map(|v| sub.types[v].clone()).collect();
        let whole = if record { Ty::Data(id, args) } else { Ty::Co(id, args) };
        if !self.can_be(env, &whole) {
            return None;
        }
        let e = self.term(env, &whole, depth);
        let is = if record { Is::Field(e, id, n) } else { Is::Observe(e, id, n, takes.iter().map(|t| self.term(env, &sub.ty(t), depth)).collect()) };
        Some(term(t.clone(), is))
    }

    /// What the prelude gives of type `t`: an operator, a conversion, or a
    /// function of arrays or of [`print::VECTORS`].
    fn prelude(&mut self, env: &Env, t: &Ty, depth: usize) -> Option<Term> {
        let any = |g: &mut Self| g.ty(1, &env.types);
        let generic = self.small_type(t);
        let ex = |t: Ty| Ty::Data(EXPR, vec![t]);
        // first what gives any type
        let is = match (self.below(3), t) {
            (0, _) if generic => match self.below(4) {
                0 => {
                    let at = term(Ty::Int, Is::Lit(Lit::Int(self.below(4) as i64 - 1)));
                    let from = Ty::Array(Rc::new(t.clone()));
                    Is::Call("Std.Collections.Array.getOr", vec![self.term(env, t, depth), self.term(env, &from, depth), at])
                }
                1 => {
                    let from = Ty::Vec(self.pick(&[1, 2]), Rc::new(t.clone()));
                    Is::Call("vhead", vec![self.term(env, &from, depth)])
                }
                // (what a value of it holds could be of a type with no name)
                _ if t.any(&|t| matches!(t, Ty::Of(_))) => return None,
                _ => Is::Call("ev", vec![self.term(env, &ex(t.clone()), depth)]),
            },
            (_, Ty::Int) => match self.below(8) {
                0..=2 => self.arithmetic(env, t, depth),
                3 => {
                    let from = Ty::Array(Rc::new(any(self)));
                    Is::Call("Std.Collections.Array.length", vec![self.term(env, &from, depth)])
                }
                4 => Is::Call("Std.String.byteLength", vec![self.term(env, &Ty::Str, depth)]),
                5 => Is::Call("Std.Char.code", vec![self.term(env, &Ty::Char, depth)]),
                6 => Is::Call("Std.String.compareBytes", vec![self.term(env, &Ty::Str, depth), self.term(env, &Ty::Str, depth)]),
                _ => {
                    let w = Ty::Word(self.pick(&Width::ALL));
                    Is::Call("toInt", vec![self.term(env, &w, depth)])
                }
            },
            (_, Ty::Word(w)) if self.chance(30) => {
                let from = self.pick(&[Ty::Int, Ty::Word(Width::I8), Ty::Word(Width::U64)]);
                Is::Call(narrow(*w), vec![self.term(env, &from, depth)])
            }
            (_, Ty::Word(_) | Ty::Float | Ty::Float32) => self.arithmetic(env, t, depth),
            (_, Ty::Bool) => {
                let of = self.pick(&[Ty::Int, Ty::Int, Ty::Float, Ty::Str, Ty::Char, Ty::Word(Width::I16), Ty::Word(Width::U64), Ty::Float32]);
                let op = self.pick(&["==", "<", "!=", "<=", ">", ">="][..if self.on == On::Cut { 2 } else { 6 }]);
                Is::Bin(op, self.term(env, &of, depth), self.term(env, &of, depth))
            }
            (_, Ty::Str) if self.chance(50) => Is::Bin("++", self.term(env, t, depth), self.term(env, t, depth)),
            (_, Ty::Str) => {
                let of = self.pick(&[Ty::Int, Ty::Str, Ty::Bool, Ty::Char, Ty::Float, Ty::Word(Width::I8), Ty::Word(Width::U64), Ty::Unit]);
                let (before, after) = (self.pick(&STRINGS), self.pick(&STRINGS));
                Is::Holes(before.into(), self.term(env, &of, depth), after.into())
            }
            (_, Ty::Data(LIST, args)) if self.chance(50) => Is::Call("Std.Collections.Array.toList", vec![self.term(env, &Ty::Array(Rc::new(args[0].clone())), depth)]),
            (_, Ty::Data(LIST, args)) => match &args[0] {
                e if !self.can_be(env, e) => Is::Call("vlist", vec![term(Ty::Vec(0, Rc::new(e.clone())), Is::Vec(Vec::new()))]),
                Ty::Pair(a, b) => {
                    let n = self.below(3);
                    let (xs, ys) = (self.term(env, &Ty::Vec(n, a.clone()), depth), self.term(env, &Ty::Vec(n, b.clone()), depth));
                    let both = term(Ty::Vec(n, Rc::new(args[0].clone())), Is::Call("vzip", vec![xs, ys]));
                    Is::Call("vlist", vec![both])
                }
                _ => {
                    let from = Ty::Vec(self.below(4), Rc::new(args[0].clone()));
                    Is::Call("vlist", vec![self.term(env, &from, depth)])
                }
            },
            (_, Ty::Array(a)) => match self.below(4) {
                0 => Is::Call("Std.Collections.Array.fromList", vec![self.term(env, &list(Ty::clone(a)), depth)]),
                1 | 2 if self.can_be(env, a) => Is::Call("Std.Collections.Array.push", vec![self.term(env, t, depth), self.term(env, a, depth)]),
                _ => Is::Call("Std.Collections.Array.append", vec![self.term(env, t, depth), self.term(env, t, depth)]),
            },
            (_, Ty::Vec(n, b)) => {
                let a = any(self);
                let f = self.term(env, &fun(vec![a.clone()], Ty::clone(b)), depth);
                Is::Call("vmap", vec![f, self.term(env, &Ty::Vec(*n, Rc::new(a)), depth)])
            }
            _ => return None,
        };
        Some(term(t.clone(), is))
    }

    fn arithmetic(&mut self, env: &Env, t: &Ty, depth: usize) -> Is {
        let whole = !matches!(t, Ty::Float | Ty::Float32);
        let op = self.pick(&["+", "-", "*", "/", "%"][..if whole { 5 } else { 4 }]);
        let a = self.term(env, t, depth);
        if whole && matches!(op, "/" | "%") {
            // by what is not zero, whatever the width
            let by = self.pick(&[1, 2, 3, 7, 100]);
            return Is::Bin(op, a, term(t.clone(), Is::Lit(Lit::Int(by))));
        }
        Is::Bin(op, a, self.term(env, t, depth))
    }
}

/// The conversion to a sized integer.
fn narrow(w: Width) -> &'static str {
    match w {
        Width::I8 => "toInt8",
        Width::I16 => "toInt16",
        Width::I32 => "toInt32",
        Width::U8 => "toUInt8",
        Width::U16 => "toUInt16",
        Width::U32 => "toUInt32",
        Width::U64 => "toUInt64",
    }
}

/// One of the patterns that cover a type, and what it binds.
#[derive(Clone, Default)]
struct Way {
    pat: Option<Pat>,
    vars: Vec<(Id, Ty)>,
    erased: Vec<(Id, Ty)>,
    /// those of them that are all of what is matched, and no piece of it
    whole: Vec<Id>,
}

impl Way {
    fn and(mut self, other: Way) -> Way {
        self.vars.extend(other.vars);
        self.erased.extend(other.erased);
        self
    }
}
