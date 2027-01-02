//! Strict positivity: a data type or an effect may appear in what it is made
//! of only to the right of every arrow.
//!
//! Without this, a data type can loop with no recursion in sight.  From
//! `data Bad = Bad (Bad -> Int)` one writes `\b -> case b of Bad f -> f b`
//! and applies it to itself wrapped in `Bad`: the same trick as `Type : Type`,
//! and just as fatal to the promise that a term with an empty effect row
//! terminates.  So this sits beside the universe hierarchy in phase 0 of the
//! roadmap.
//!
//! # What an effect is made of
//!
//! An effect loops the same way, with no data type at all: a handler is given
//! what an operation takes, and gives what it gives back.  So the two are one
//! calculation, over the data types and the effects of a module together.  The
//! signs come from what a computation is.  `() -> x ! E`, for an effect with
//! operations `op : A -> B`, is a tree: it is done, with an `x`, or it has
//! performed an `op`, and is an `A` and a tree for each `B` it might be
//! answered with,
//!
//! ```text
//! Tree E x  =  Done x  |  Op A (B -> Tree E x)
//! ```
//!
//! and a handler is a fold over it.  (That is the tree of the effect's
//! operations as a signature, and it is well founded if each of its parts is:
//! a function whose result is a smaller tree is as smaller a thing as a field
//! is.)  So for a fold to end, reading it as the data type it is:
//!
//! * what an operation *takes* is a field of the tree.  `fork : (() -> () !
//!   Sched) -> ()` is as fine as `data Task = Fork Task Task`;
//! * what an operation *gives* is to the left of an arrow in it: the handler
//!   supplies it.  `get : () -> Thunk E` could be answered with the very
//!   computation being handled, as `Bad` is applied to itself;
//! * a function's row is what its tree is made of, so `A -> b ! E` has `E`
//!   where it has `b`, to the right of its arrow; and a type that takes an
//!   effect, `data Thunk (e : Effect) = T (() -> Int ! e)`, uses it strictly
//!   positively by the same test as it would a type.
//!
//! An effect's parameters have polarities as a data type's do: `Yield a`, with
//! `yield : a -> ()`, uses `a` strictly positively, `Ask a`, with `ask : () ->
//! a`, does not, and neither does `State s`, which gives an `s`.
//!
//! # What is looked at
//!
//! Each type has an edge to each that what it is made of mentions, and a
//! mention is good, where a least fixed point can be taken of it (a tree with
//! trees in it), or bad.  A type is refused if a bad edge of its is on a circle,
//! however many data types and effects that goes round through: for one strongly
//! connected group at a time, no member may be mentioned badly in a member.
//! With no bad edge in it, a group is the least fixed point of an operator that
//! is strictly positive in all of its members at once, and every value of one
//! is a well-founded tree.  Of a group's members, in a field or in what an
//! operation takes:
//!
//! * a field that does not mention them is fine;
//! * in a function type, they may not appear in the domain at all, and the
//!   codomain and the row must be positive in turn;
//! * applied to arguments, they may not appear in those arguments (`T (T a)`),
//!   though one like it is a least fixed point too, of an operator on types
//!   with a parameter: it is refused for the rule to be simple to say;
//! * inside another data type or effect `D`, they may appear only in arguments
//!   for parameters that `D` itself uses strictly positively, so a rose tree
//!   `Node a (List (Rose a))` is fine, and positivity is compositional;
//! * anywhere else, under a type variable, `f (T a)`, where `f` could be
//!   anything, they are rejected; and so they are in what a type waits on: a
//!   `case`, or a recursion, `f n` with an `f Z = T a -> Int`, which is
//!   looked for them where it is defined ([`Checker::made_of`]) and in what
//!   is around it there, which it is applied to (see [`super::around`]).
//!
//! And what a constructor makes mentions what its *indices* do, badly. `IsA :
//! Is (Ask X)` is an equation, `e = Ask X`, that whoever matches on it has. It
//! holds for one `X` and not for a larger, so no fixed point can be taken of
//! it; and it lets a field of a type that is a variable, `{e : Effect} -> Is e
//! -> (() -> Void ! e) -> X`, be one with `X` in it. (The parameters of a
//! constructor in an index, the `a` of `x :: xs`, are not looked at: the kind
//! of the type says what they are, so matching finds nothing out.)
//!
//! A parameter's polarity is decided by the same test, treating the
//! parameter as what is being looked for.  Within a group the answer is the
//! greatest fixed point: every parameter starts positive and is demoted until
//! nothing changes.
//!
//! # Variance
//!
//! Subtyping widens a data type's argument where the type uses its parameter
//! strictly positively: `Maybe (Int -> Int)` is wanted, a `Maybe ((x : [1]
//! Int) -> Int)` fits.  That holds of what is only ever read; not of what
//! may be written as well.  A `Ref` uses its parameter strictly positively,
//! and is no less a well-founded tree for it, but `data Cell a = Cell (Ref
//! a)` seen as a wider `Cell` could be set to a value of the wider type and
//! read back as one of the narrower.  So which parameters a type may be
//! widened in, its *covariant* ones, are decided apart, by the same test with
//! one change: inside another type `D`, a parameter may appear only in
//! arguments for `D`'s covariant parameters, and of the native types only an
//! array's is one.  They are a subset of the positive ones, and start as
//! those.

use super::core::{Core, Lvl};
use super::value::{vvar, Elim, Spine, Value};
use super::{Checker, Ctx, Positivity, TypeErrorKind};
use idyllic_hir::{self as hir, NodeId};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// What a part of a type is to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// a constructor's field
    Field,
    /// an index of what a constructor makes
    Index,
    /// what an operation takes
    Takes,
    /// what an operation gives back
    Gives,
}

/// A part of what a data type or an effect is made of, as positivity sees it:
/// its type (or what an index is), and the size of the context it was
/// elaborated in (the parameters, then the fields before it).
pub(super) struct Field {
    pub node: NodeId,
    /// the constructor, or the operation
    pub ctor: String,
    pub part: Part,
    pub lvl: Lvl,
    pub ty: Rc<Value>,
}

/// A data type or an effect declared in this module.
pub(super) struct DataShape {
    pub unique: usize,
    pub name: String,
    /// the level of its first parameter, in its fields' contexts
    pub params_at: Lvl,
    pub params: usize,
    pub fields: Vec<Field>,
}

/// What an occurrence is being looked for.
#[derive(Clone, Copy)]
enum Target<'a> {
    /// These data types and effects: one group being checked.
    Types(&'a HashSet<usize>),
    /// A parameter, by its level, when deciding the parameter's polarity,
    /// or its variance.
    Param(Lvl, Table),
}

/// Which of a type's parameters are being decided: those it uses strictly
/// positively, or those it may be widened in (see the module docs).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Table {
    Positive,
    Covariant,
}

impl Target<'_> {
    fn is_type(&self, u: usize) -> bool {
        matches!(self, Target::Types(set) if set.contains(&u))
    }

    fn is_param(&self, k: Lvl) -> bool {
        matches!(self, Target::Param(p, _) if *p == k)
    }
}

/// What was found: its unique (or a parameter's level), and its name.
type Found = (usize, String);

/// The offending name, and what is wrong with where it appears.
type Violation = (Found, Positivity);

impl Checker {
    /// The module's effects, whose operations are declared, as the types
    /// their trees are.
    pub(super) fn effect_shapes(&self, ctx: &Ctx, effects: &[hir::EffectDecl]) -> Vec<DataShape> {
        let shape = |e: &hir::EffectDecl| {
            let params = e.params.len();
            let mut fields = Vec::new();
            for op in &e.ops {
                let Some(mut ty) = op.name.unique.and_then(|u| self.constants.get(&u).cloned()) else { continue };
                let field = |part, lvl, ty| Field { node: op.ty.id, ctor: op.name.text.clone(), part, lvl, ty };
                let mut lvl = ctx.lvl;
                loop {
                    let forced = self.force(ty);
                    let Value::Pi { dom, cod, .. } = &*forced else {
                        ty = forced;
                        break;
                    };
                    if lvl >= ctx.lvl + params {
                        fields.push(field(Part::Takes, lvl, dom.clone()));
                    }
                    ty = self.apply(cod, vvar(lvl, "_"));
                    lvl += 1;
                }
                // (its own row aside, which is the effect)
                fields.push(field(Part::Gives, lvl, self.split_comp(ty).0));
            }
            Some(DataShape { unique: e.name.unique?, name: e.name.text.clone(), params_at: ctx.lvl, params, fields })
        };
        effects.iter().filter_map(shape).collect()
    }

    /// Check data types and effects declared together for strict positivity,
    /// reporting each part that fails, and record each type's parameter
    /// polarities for the types that mention it.
    pub(super) fn check_positivity(&mut self, shapes: &[DataShape]) {
        for d in shapes {
            self.positive_params.insert(d.unique, vec![true; d.params]);
        }
        let index_of: HashMap<usize, usize> = shapes.iter().enumerate().map(|(i, d)| (d.unique, i)).collect();
        // which of the others each has in it: the one its fields have first,
        // then the first of the rest, till none is left (asked of each of
        // the others in turn, a module of thousands of types took time in
        // the square of how many it has)
        let all: HashSet<usize> = index_of.keys().copied().collect();
        let edges: Vec<Vec<usize>> = shapes
            .iter()
            .map(|d| {
                let first = |left: &HashSet<usize>| d.fields.iter().find_map(|f| self.has(f, &Target::Types(left)));
                let Some((u, _)) = first(&all) else { return Vec::new() };
                let mut left = all.clone();
                let mut has = vec![index_of[&u]];
                left.remove(&u);
                while let Some((u, _)) = first(&left) {
                    has.push(index_of[&u]);
                    left.remove(&u);
                }
                has.sort_unstable();
                has
            })
            .collect();
        for group in strongly_connected(&edges) {
            self.decide_polarities(shapes, &group, Table::Positive);
            for &i in &group {
                let positive = self.positive_params[&shapes[i].unique].clone();
                self.covariant_params.insert(shapes[i].unique, positive);
            }
            self.decide_polarities(shapes, &group, Table::Covariant);
            let members: HashSet<usize> = group.iter().map(|&i| shapes[i].unique).collect();
            let target = Target::Types(&members);
            for &i in &group {
                for f in &shapes[i].fields {
                    let Err(((found, data), why)) = self.part_holds(f, &target) else { continue };
                    let round = round(&edges, &group, i, index_of[&found]);
                    let names: Vec<&str> = round.iter().map(|&j| shapes[j].name.as_str()).collect();
                    let kind = TypeErrorKind::NotStrictlyPositive { data, ctor: f.ctor.clone(), part: f.part, why };
                    self.error(f.node, kind);
                    if let [first, second, rest @ ..] = names.as_slice() {
                        if !rest.is_empty() {
                            let rest: String = rest.iter().map(|x| format!(", which has {x} in it")).collect();
                            self.errors.last_mut().expect("just made").notes.push(format!("{first} has {second} in it{rest}"));
                        }
                    }
                }
            }
        }
    }

    /// The parameters of a group of types that each type uses strictly
    /// positively, or (`table`) may be widened in: start with all of them
    /// (of the second, the first), and demote until stable.
    fn decide_polarities(&mut self, shapes: &[DataShape], group: &[usize], table: Table) {
        loop {
            let mut changed = false;
            for &i in group {
                let d = &shapes[i];
                for p in 0..d.params {
                    if !self.polarities(table)[&d.unique][p] {
                        continue;
                    }
                    let target = Target::Param(d.params_at + p, table);
                    if d.fields.iter().any(|f| self.part_holds(f, &target).is_err()) {
                        let polarities = match table {
                            Table::Positive => &mut *self.positive_params,
                            Table::Covariant => &mut *self.covariant_params,
                        };
                        polarities.get_mut(&d.unique).expect("inserted above")[p] = false;
                        changed = true;
                    }
                }
            }
            if !changed {
                return;
            }
        }
    }

    /// What is known of each type's parameters, of the kind `table` says.
    fn polarities(&self, table: Table) -> &HashMap<usize, Vec<bool>> {
        match table {
            Table::Positive => &self.positive_params,
            Table::Covariant => &self.covariant_params,
        }
    }

    /// `target` in a part of a type, anywhere.
    fn has(&self, f: &Field, target: &Target) -> Option<Found> {
        match f.part {
            Part::Index => self.index_mentions(f.lvl, &f.ty, target),
            _ => self.mentions(f.lvl, &f.ty, target),
        }
    }

    /// Whether a part of a type is strictly positive in `target`.
    fn part_holds(&self, f: &Field, target: &Target) -> Result<(), Violation> {
        match f.part {
            Part::Field | Part::Takes => self.positive(f.lvl, &f.ty, target),
            Part::Index | Part::Gives => self.has(f, target).map_or(Ok(()), |found| Err((found, Positivity::AtAll))),
        }
    }

    /// Whether `v`, a type in a context of size `l`, is strictly positive in
    /// `target`.
    fn positive(&self, l: Lvl, v: &Rc<Value>, target: &Target) -> Result<(), Violation> {
        let v = self.force(v.clone());
        let Some(found) = self.mentions(l, &v, target) else { return Ok(()) };
        match &*v {
            Value::Pi { dom, cod, .. } => {
                if let Some(found) = self.mentions(l, dom, target) {
                    return Err((found, Positivity::LeftOfArrow));
                }
                self.positive(l + 1, &self.apply(cod, vvar(l, "_")), target)
            }
            Value::Comp(a, e) => {
                self.positive(l, e, target)?;
                self.positive(l, a, target)
            }
            // (each effect of a row, and each variable)
            Value::Row(r) => r.labels.iter().chain(&r.tails).try_for_each(|(_, e)| self.positive(l, e, target)),
            Value::BoxTy(_, a) => self.positive(l, a, target),
            Value::Opaque(u, _, sp) if target.is_type(*u) => self.not_in_arguments(l, sp, target),
            Value::Rigid(k, _, sp) if target.is_param(*k) => self.not_in_arguments(l, sp, target),
            Value::Opaque(u, outer, sp)
                if self.datas.contains_key(u) || self.natives.contains_key(u) || self.effects.contains_key(u) =>
            {
                // (deciding which parameters a type may be widened in, the
                // other type's own that it may be: see the module docs)
                let table = match target {
                    Target::Param(_, table) => *table,
                    Target::Types(_) => Table::Positive,
                };
                let polarity = self.polarities(table).get(u);
                for (i, elim) in sp.iter().enumerate() {
                    let Elim::App(arg) = elim else { return Err((found, Positivity::Unknown)) };
                    if let Some(found) = self.mentions(l, arg, target) {
                        if !polarity.and_then(|p| p.get(i)).copied().unwrap_or(false) {
                            return Err((found, Positivity::Nested(outer.clone())));
                        }
                        self.positive(l, arg, target)?;
                    }
                }
                Ok(())
            }
            _ => Err((found, Positivity::Unknown)),
        }
    }

    /// At an occurrence of what is being defined: its own arguments may not
    /// mention it again.
    fn not_in_arguments(&self, l: Lvl, sp: &Spine, target: &Target) -> Result<(), Violation> {
        for elim in sp {
            let found = match elim {
                Elim::App(arg) => self.mentions(l, arg, target),
                _ => None,
            };
            if let Some(found) = found {
                return Err((found, Positivity::OwnArgument));
            }
        }
        Ok(())
    }

    /// The first occurrence of `target` in an index, but for the parameters
    /// a constructor in it is given, which say nothing the kind does not.
    fn index_mentions(&self, l: Lvl, v: &Rc<Value>, target: &Target) -> Option<Found> {
        let v = self.force(v.clone());
        let Value::Opaque(u, _, sp) = &*v else { return self.mentions(l, &v, target) };
        let Some(ctor) = self.ctors.get(u) else { return self.mentions(l, &v, target) };
        let params = self.positive_params.get(&ctor.data).map_or(0, Vec::len);
        sp.iter().skip(params).find_map(|elim| match elim {
            Elim::App(a) => self.index_mentions(l, a, target),
            _ => None,
        })
    }

    /// The first occurrence of `target` in `v`, looking everywhere.
    fn mentions(&self, l: Lvl, v: &Rc<Value>, target: &Target) -> Option<Found> {
        let v = self.force(v.clone());
        match &*v {
            Value::Type(_) | Value::LitTy(_) | Value::Lit(_) | Value::Error | Value::Grade(_) | Value::GradeRange(..) => None,
            Value::Handle(..) | Value::Cocase(..) => self.written(l, &v, target),
            Value::Prim(_, args) => args.iter().find_map(|a| self.mentions(l, a, target)),
            Value::Nat(n) => n.atoms.iter().find_map(|(_, a, _)| self.mentions(l, a, target)),
            Value::Stuck(h, sp) => self.mentions(l, h, target).or_else(|| self.spine_mentions(l, sp, target)),
            Value::Pi { dom, cod, .. } => self
                .mentions(l, dom, target)
                .or_else(|| self.mentions(l + 1, &self.apply(cod, vvar(l, "_")), target)),
            Value::Lam(_, body) => self.mentions(l + 1, &self.apply(body, vvar(l, "_")), target),
            Value::BoxTy(_, a) | Value::BoxIntro(a) | Value::Once(a) => self.mentions(l, a, target),
            Value::Comp(a, e) => self.mentions(l, a, target).or_else(|| self.mentions(l, e, target)),
            Value::Row(r) => r.labels.iter().chain(&r.tails).find_map(|(_, a)| self.mentions(l, a, target)),
            Value::Rigid(k, name, _) if target.is_param(*k) => Some((*k, name.clone())),
            Value::Opaque(u, name, _) if target.is_type(*u) => Some((*u, name.clone())),
            Value::Opaque(u, _, sp) => self.spine_mentions(l, sp, target).or_else(|| self.made_of(*u, target, &mut HashSet::new())),
            Value::Flex(_, sp) | Value::Rigid(_, _, sp) => self.spine_mentions(l, sp, target),
        }
    }

    /// The same of what the constant `u` is, where it is a recursion written
    /// inside a type: `let { f : Nat -> Type; f Z = Bad -> Void; .. } in f n
    /// -> Bad` has `Bad` in it, though `f` is all there is of it while `n` is
    /// a variable. (What is around it is what it is applied to; and one that
    /// is not inside a type of the group's comes before them, or is of a
    /// definition after them, which no type of theirs names.)
    fn made_of(&self, u: usize, target: &Target, seen: &mut HashSet<usize>) -> Option<Found> {
        let (Target::Types(types), true) = (target, seen.insert(u)) else { return None };
        let constants = self.names_in(u)?;
        let of = |c: &(usize, String)| if types.contains(&c.0) { Some(c.clone()) } else { self.made_of(c.0, target, seen) };
        constants.iter().find_map(of)
    }

    /// The same of what is stuck, read back.
    fn written(&self, l: Lvl, v: &Rc<Value>, target: &Target) -> Option<Found> {
        let found = std::cell::RefCell::new(None);
        self.quote(l, v.clone()).transform(0, &|c, d| {
            let here = match &**c {
                Core::Opaque(u, name) if target.is_type(*u) => Some((*u, name.clone())),
                Core::Opaque(u, _) => self.made_of(*u, target, &mut HashSet::new()),
                Core::Var(i, name) if *i >= d && target.is_param(l + d - i - 1) => Some((l + d - i - 1, name.clone())),
                _ => None,
            };
            if here.is_some() && found.borrow().is_none() {
                *found.borrow_mut() = here;
            }
            None
        });
        found.into_inner()
    }

    fn spine_mentions(&self, l: Lvl, sp: &Spine, target: &Target) -> Option<Found> {
        sp.iter().find_map(|elim| match elim {
            Elim::App(a) => self.mentions(l, a, target),
            Elim::Unbox | Elim::Proj(..) => None,
            Elim::Case(env, alts) => alts.iter().find_map(|alt| {
                let n = alt.vars.len();
                let inner = (0..n).fold(env.clone(), |e, i| e.push(vvar(l + i, "_")));
                self.mentions(l + n, &self.eval(&inner, &alt.body), target)
            }),
        })
    }
}

/// The shortest way round a group from `from`, to `to`, which it has in it,
/// and back.
fn round(edges: &[Vec<usize>], group: &[usize], from: usize, to: usize) -> Vec<usize> {
    let mut came: HashMap<usize, usize> = HashMap::from([(to, to)]);
    let mut next = std::collections::VecDeque::from([to]);
    while let Some(i) = next.pop_front() {
        if i == from {
            break;
        }
        for &j in &edges[i] {
            if group.contains(&j) && !came.contains_key(&j) {
                came.insert(j, i);
                next.push_back(j);
            }
        }
    }
    let mut back = vec![from];
    let mut at = from;
    while at != to {
        let Some(&before) = came.get(&at) else { break };
        at = before;
        back.push(at);
    }
    back.push(from);
    back.reverse();
    back
}

/// Tarjan's algorithm.  Components come out dependencies first: a component
/// is emitted only after every component reachable from it.
pub(super) fn strongly_connected(edges: &[Vec<usize>]) -> Vec<Vec<usize>> {
    struct State<'a> {
        edges: &'a [Vec<usize>],
        next: usize,
        index: Vec<Option<usize>>,
        low: Vec<usize>,
        on_stack: Vec<bool>,
        stack: Vec<usize>,
        out: Vec<Vec<usize>>,
    }

    fn visit(v: usize, s: &mut State) {
        s.index[v] = Some(s.next);
        s.low[v] = s.next;
        s.next += 1;
        s.stack.push(v);
        s.on_stack[v] = true;
        for &w in &s.edges[v] {
            match s.index[w] {
                None => {
                    visit(w, s);
                    s.low[v] = s.low[v].min(s.low[w]);
                }
                Some(iw) if s.on_stack[w] => s.low[v] = s.low[v].min(iw),
                Some(_) => {}
            }
        }
        if Some(s.low[v]) == s.index[v] {
            let mut component = Vec::new();
            loop {
                let w = s.stack.pop().expect("v is on the stack");
                s.on_stack[w] = false;
                component.push(w);
                if w == v {
                    break;
                }
            }
            component.reverse();
            s.out.push(component);
        }
    }

    let n = edges.len();
    let mut s = State {
        edges,
        next: 0,
        index: vec![None; n],
        low: vec![0; n],
        on_stack: vec![false; n],
        stack: Vec::new(),
        out: Vec::new(),
    };
    for v in 0..n {
        if s.index[v].is_none() {
            visit(v, &mut s);
        }
    }
    s.out
}
