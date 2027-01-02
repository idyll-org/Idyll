//! Whether a group ends, with what it calls gone into.
//!
//! The size-change test (see [`super::termination`]) looks at the calls a
//! group's bodies make themselves. A call made by something else is not
//! there: `size` in `sum (map size kids)` is called by `map`, and `show kids`
//! in `instance Show a => Show (Rose a)` by the instance for lists, which is
//! given this one. All that is seen is that each is given to something, that
//! may call it with anything.
//!
//! So where a group is not seen to end as it is, it is looked at again with
//! what it is given to a definition *of its own*: `map` given `size` is
//! `map_size (x :: xs) = size x :: map_size xs`, a node of the graph of calls
//! beside `size`'s. `size` calls it with `kids`, a piece of what it is given,
//! and it calls `size` with a piece of that. What is given to a definition
//! that mentions no member of the group is a parameter of its node, as is
//! each variable in what does; so one node does for every call that gives it
//! the same function, `map_size xs` in `map_size` among them.
//!
//! An instance is a record of its methods, which call one another, and
//! themselves, by taking the record apart again: `show @{showList @{d}} xs`.
//! Each method of each instance is a node of its own, given what the
//! instance is; and what an instance works out when it is made, a field that
//! is no function, is worked out by each.
//!
//! What cannot be gone into, a native, or a function that is itself only a
//! parameter, is taken to call what it is given with anything, as ever. So
//! is what would make too many nodes: a function given to itself, built up
//! at each round, is another definition each time.

use super::core::{Core, Lvl};
use super::judging::{after_term, bare, first_then, is_around, Group, AROUND};
use super::termination::{self, Callees, Found, Walk};
use super::value::{vvar, Elim, Env, Value};
use super::{Checker, Ctx};
use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Write;
use std::rc::Rc;

/// How many nodes there may be, and how many of one definition, for a group
/// of `n`: an instance for lists is looked at for each type in it that has
/// one.
fn most_nodes(n: usize) -> usize {
    400 + 16 * n
}

fn most_of_one(n: usize) -> usize {
    48 + 4 * n
}

/// How many instances may be taken out of one another.
const MOST_DEEP: usize = 32;

/// How many parts what a node is made for may have.
const MOST_PARTS: usize = 2000;

/// What a node is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Target {
    Definition(usize),
    /// a field of an instance
    Method(usize, usize),
}

impl Target {
    fn of(self) -> usize {
        let (Target::Definition(u) | Target::Method(u, _)) = self;
        u
    }
}

/// What a node's definition is given.
#[derive(Clone)]
enum Given {
    /// one of the node's parameters
    Parameter,
    /// a term made under `lvl` variables, of which those `free` are
    /// parameters of the node
    Fixed { term: Rc<Core>, lvl: Lvl, free: Vec<Lvl>, key: String },
}

struct Node {
    target: Target,
    given: Vec<Given>,
    parameters: usize,
}

/// What a term does, if it is known.
enum Does {
    Call(Call),
    /// what this does: a method of an instance that is written out
    Same(Rc<Core>),
}

/// What an instance is.
enum Instance {
    /// one of a definition, given that
    Of(usize, Vec<Rc<Core>>),
    /// a record's fields
    Made(Vec<Rc<Core>>),
}

/// A call, of something that can be gone into.
struct Call {
    target: Target,
    args: Vec<Rc<Core>>,
    /// how many it takes before it does anything
    takes: usize,
}

/// The graph of a group's calls, as it is found.
pub(super) struct Graph<'a> {
    chk: &'a Checker,
    ctx: &'a Ctx,
    group: Group,
    /// the bodies of the group's members, and of what has been given what is
    /// around it as they have
    bodies: &'a [(usize, Rc<Core>)],
    nodes: Vec<Node>,
    known: HashMap<(Target, Vec<Option<String>>), usize>,
    count: HashMap<Target, usize>,
    /// how many arguments the methods take
    methods: HashMap<(usize, usize), usize>,
    /// the terms made here, so that the address of one is not another's
    kept: Vec<Rc<Core>>,
    /// how many instances are being taken out of one another
    depth: usize,
}

impl Checker {
    /// Whether every loop of calls in `group`, defined in `ctx`, ends, with
    /// what it calls gone into. `bodies` are its members' (and those of what
    /// else is given what is around it, as they are).
    pub(super) fn follow(&self, ctx: &Ctx, group: Group, bodies: &[(usize, Rc<Core>)]) -> bool {
        // what is vouched for ends, whatever it calls; but one that is
        // derived is no one's word
        let vouched = |u: &usize| self.terminating.contains(u);
        let arities = group.arities.iter().filter(|(u, _)| !vouched(u) || self.hints.contains(u)).map(|(u, n)| (*u, *n));
        let group = Group { arities: Rc::new(arities.collect()), ..group };
        let judged: Vec<usize> = bodies.iter().map(|(u, _)| *u).filter(|u| group.arities.contains_key(u) && !vouched(u)).collect();
        if judged.is_empty() {
            return false;
        }
        let graph = RefCell::new(Graph {
            chk: self,
            ctx,
            group,
            bodies,
            nodes: Vec::new(),
            known: HashMap::new(),
            count: HashMap::new(),
            methods: HashMap::new(),
            kept: Vec::new(),
            depth: 0,
        });
        for &u in &judged {
            if graph.borrow_mut().start(u).is_none() {
                return false;
            }
        }
        let mut found = Found::default();
        let mut at = 0;
        while at < graph.borrow().nodes.len() {
            let Some(body) = graph.borrow().body(at) else { return false };
            graph.borrow_mut().kept.push(body.clone());
            let n = graph.borrow().nodes[at].parameters;
            Walk::of(self, ctx.lvl, (at, n), Callees::Followed(&graph), &mut found).term_at(Some(0), &body, ctx.lvl + n);
            at += 1;
        }
        let nodes = &graph.borrow().nodes;
        let sizes: Vec<usize> = nodes.iter().map(|n| termination::slots(n.parameters)).collect();
        !found.lost && termination::terminates(found.calls, &sizes, &|i| judged.contains(&nodes[i].target.of()))
    }
}

impl Graph<'_> {
    pub(super) fn is_member(&self, u: usize) -> bool {
        self.group.arities.contains_key(&u)
    }

    /// The nodes of the definition `u`, or of its methods, given anything.
    fn start(&mut self, u: usize) -> Option<()> {
        let n = self.group.arities[&u];
        for field in self.fields(u)? {
            let (target, n) = match field {
                None => (Target::Definition(u), n),
                Some(k) => (Target::Method(u, k), self.method_takes(u, k)?),
            };
            self.node(target, vec![Given::Parameter; n])?;
        }
        Some(())
    }

    /// The fields of `u`, if it is an instance; or else the one thing it is.
    fn fields(&self, u: usize) -> Option<Vec<Option<usize>>> {
        if !self.chk.gives_instance(u) {
            return Some(vec![None]);
        }
        let n = self.takes(u)?;
        let fields = self.evaluated(|| {
            let given = (0..n).map(|i| vvar(self.ctx.lvl + i, "_")).collect();
            self.record(u, given).map(|fields| fields.len())
        })?;
        Some((0..fields).map(Some).collect())
    }

    /// The node of `target` given that, made if there is none yet; `None` if
    /// there are too many.
    fn node(&mut self, target: Target, given: Vec<Given>) -> Option<usize> {
        let key = |g: &Given| match g {
            Given::Parameter => None,
            Given::Fixed { key, .. } => Some(key.clone()),
        };
        let key = (target, given.iter().map(key).collect());
        if let Some(&known) = self.known.get(&key) {
            return Some(known);
        }
        let count = self.count.entry(target).or_default();
        let n = self.group.arities.len();
        if self.nodes.len() >= most_nodes(n) || *count >= most_of_one(n) {
            return None;
        }
        *count += 1;
        let parameters = given.iter().map(|g| match g {
            Given::Parameter => 1,
            Given::Fixed { free, .. } => free.len(),
        });
        let parameters = parameters.sum();
        self.known.insert(key, self.nodes.len());
        self.nodes.push(Node { target, given, parameters });
        Some(self.nodes.len() - 1)
    }

    /// `go`, while the group is judged (see [`Checker::judging`]).
    fn evaluated<T>(&self, go: impl FnOnce() -> T) -> T {
        self.chk.judging(self.group.clone(), || self.chk.sharing(|| self.chk.consing(go)))
    }

    /// The body of a node, under its parameters.
    fn body(&self, at: usize) -> Option<Rc<Core>> {
        let node = &self.nodes[at];
        let base = self.ctx.lvl;
        // its own parameters first, and then those of what it is made for
        let own = node.given.iter().filter(|g| matches!(g, Given::Parameter)).count();
        let (mut next, mut inner) = (base, base + own);
        let bound = |next: &mut Lvl| {
            *next += 1;
            vvar(*next - 1, "_")
        };
        self.evaluated(|| {
            let args = node.given.iter().map(|g| match g {
                Given::Parameter => bound(&mut next),
                Given::Fixed { term, lvl, free, .. } => {
                    let env = (base..*lvl).fold(self.ctx.env.clone(), |env, l| {
                        env.push(if free.contains(&l) { bound(&mut inner) } else { Rc::new(Value::Error) })
                    });
                    self.chk.eval(&env, term)
                }
            });
            let args: Vec<Rc<Value>> = args.collect();
            let value = match node.target {
                Target::Definition(u) => self.applied(u, args)?,
                Target::Method(u, k) => {
                    let mut args = args;
                    let rest = args.split_off(self.takes(u)?);
                    let fields = self.record(u, args)?;
                    self.method(&fields, k, rest)?
                }
            };
            Some(self.chk.quote(base + node.parameters, value))
        })
    }

    /// How many arguments the definition `u` takes, what is around it first.
    fn takes(&self, u: usize) -> Option<usize> {
        match self.body_of(u) {
            Some(core) => Some(termination::arity(core)),
            None => self.chk.definition(u).map(|d| d.around.len() + d.arity),
        }
    }

    fn body_of(&self, u: usize) -> Option<&Rc<Core>> {
        self.bodies.iter().find(|(v, _)| *v == u).map(|(_, core)| core)
    }

    fn applied_to(&self, f: Rc<Value>, args: Vec<Rc<Value>>) -> Rc<Value> {
        self.chk.apply_spine(f, &args.into_iter().map(Elim::App).collect::<Vec<_>>())
    }

    /// The field `k` of an instance given that, with what else is worked out
    /// as the instance is made.
    fn method(&self, fields: &[Rc<Value>], k: usize, args: Vec<Rc<Value>>) -> Option<Rc<Value>> {
        let method = self.applied_to(fields.get(k)?.clone(), args);
        let made = fields.iter().enumerate().filter(|(j, f)| *j != k && self.chk.runs(f));
        Some(made.fold(method, |then, (_, f)| first_then(f, then)))
    }

    /// The definition `u` given that, and gone into, with what is around it
    /// first.
    fn applied(&self, u: usize, mut args: Vec<Rc<Value>>) -> Option<Rc<Value>> {
        if let Some(core) = self.body_of(u) {
            return Some(self.applied_to(self.chk.eval(&self.ctx.env, core), args));
        }
        let d = self.chk.definition(u)?;
        let rest = args.split_off(d.around.len());
        let before = match d.before {
            0 => Env::empty(),
            n => self.ctx.env.outer(self.ctx.env.len().checked_sub(n)?),
        };
        let env = (0..d.local).fold(before, |env, at| {
            let given = d.around.binary_search(&at).ok().map(|i| args[i].clone());
            env.push(given.unwrap_or_else(|| Rc::new(Value::Error)))
        });
        Some(self.applied_to(self.chk.eval(&env, &d.core), rest))
    }

    /// The fields of the instance `u` given that.
    fn record(&self, u: usize, args: Vec<Rc<Value>>) -> Option<Vec<Rc<Value>>> {
        let record = self.chk.force(self.applied(u, args)?);
        let Value::Opaque(ctor, _, sp) = &*record else { return None };
        let info = self.chk.ctors.get(ctor).filter(|i| self.chk.traits.contains(&i.data) && sp.len() == i.params + i.fields)?;
        let fields = sp[info.params..].iter().map(|e| match e {
            Elim::App(a) => Some(a.clone()),
            _ => None,
        });
        fields.collect()
    }

    /// How many arguments a method takes, after the instance's.
    fn method_takes(&mut self, u: usize, k: usize) -> Option<usize> {
        if let Some(&n) = self.methods.get(&(u, k)) {
            return Some(n);
        }
        let n = self.takes(u)?;
        let field = self.evaluated(|| {
            let given = (0..n).map(|i| vvar(self.ctx.lvl + i, "_")).collect();
            let fields = self.record(u, given)?;
            Some(self.chk.quote(self.ctx.lvl + n, fields.get(k)?.clone()))
        })?;
        let n = n + termination::arity(&field);
        self.methods.insert((u, k), n);
        Some(n)
    }

    /// The call a term is, if it is one of something that can be gone into.
    fn does(&mut self, c: &Core, lvl: Lvl) -> Option<Does> {
        let (head, mut args) = spine(c);
        match head {
            Core::Opaque(u, _) => {
                let args = self.around_first(*u, args)?;
                Some(Does::Call(Call { target: Target::Definition(*u), args, takes: self.takes(*u)? }))
            }
            Core::Case(..) => {
                let (of, k) = self.chk.field_read(head)?;
                match self.instance(of, lvl)? {
                    Instance::Of(u, mut given) => {
                        given.append(&mut args);
                        Some(Does::Call(Call { target: Target::Method(u, k), args: given, takes: self.method_takes(u, k)? }))
                    }
                    Instance::Made(fields) => {
                        let method = self.evaluated(|| {
                            let fields: Vec<Rc<Value>> = fields.iter().map(|f| self.known(f, lvl)).collect();
                            let given = args.iter().map(|a| self.known(a, lvl)).collect();
                            Some(self.chk.quote(lvl, self.method(&fields, k, given)?))
                        })?;
                        self.kept.push(method.clone());
                        Some(Does::Same(method))
                    }
                }
            }
            _ => None,
        }
    }

    /// Whether a term is a method of an instance, given less than it takes
    /// before it does anything.
    fn waits(&mut self, c: &Core, lvl: Lvl) -> bool {
        let (head, args) = spine(c);
        let read = match head {
            Core::Opaque(u, _) => self.chk.method_field(*u).zip(self.takes(*u)).and_then(|(k, n)| Some((args.get(n - 1)?, k, args.len() - n))),
            _ => self.chk.field_read(head).map(|(of, k)| (of, k, args.len())),
        };
        let Some((of, k, given)) = read else { return false };
        // (the method itself, whatever that is, was worked out as its
        // instance was made)
        given == 0
            || match self.instance(of, lvl) {
                Some(Instance::Of(u, around)) => self.method_takes(u, k).is_some_and(|n| around.len() + given < n),
                _ => false,
            }
    }

    /// What `u` is given, with each thing around it an argument.
    fn around_first(&self, u: usize, mut args: Vec<Rc<Core>>) -> Option<Vec<Rc<Core>>> {
        if self.body_of(u).is_some() || !self.chk.says_around(u, &*self.chk.definition(u)?) {
            return Some(args);
        }
        let first = args.first().filter(|a| is_around(a))?.clone();
        args.splice(0..1, spine(&first).1);
        Some(args)
    }

    /// The instance a term is, and what that is given: one named, or one
    /// that is a field of such, a superclass's.
    fn instance(&mut self, c: &Rc<Core>, lvl: Lvl) -> Option<Instance> {
        let (head, args) = spine(c);
        let made = match head {
            Core::Opaque(u, _) => {
                if let Some(info) = self.chk.ctors.get(u) {
                    return (args.len() == info.params + info.fields).then(|| Instance::Made(args[info.params..].to_vec()));
                }
                if !self.chk.gives_instance(*u) || self.takes(*u)? != args.len() {
                    return None;
                }
                if self.fields(*u).is_some() {
                    return Some(Instance::Of(*u, args));
                }
                // (what takes one out of another, given that)
                self.evaluated(|| {
                    let args = args.iter().map(|a| self.known(a, lvl)).collect();
                    Some(self.chk.quote(lvl, self.applied(*u, args)?))
                })?
            }
            _ => {
                let (of, k) = self.chk.field_read(head)?;
                let of = self.instance(of, lvl)?;
                self.evaluated(|| {
                    let fields = match of {
                        Instance::Of(u, given) => self.record(u, given.iter().map(|a| self.known(a, lvl)).collect())?,
                        Instance::Made(fields) => fields.iter().map(|f| self.known(f, lvl)).collect(),
                    };
                    // (one that calls something as it is made is not gone into)
                    let still = !fields.iter().any(|f| self.chk.runs(f));
                    let field = fields.get(k).filter(|_| still)?.clone();
                    Some(self.chk.quote(lvl, self.applied_to(field, args.iter().map(|a| self.known(a, lvl)).collect())))
                })?
            }
        };
        self.kept.push(made.clone());
        // (one that is what it is taken out of again is not known)
        self.depth += 1;
        let found = if self.depth > MOST_DEEP { None } else { self.instance(&made, lvl) };
        self.depth -= 1;
        found
    }

    /// The value of a term under `lvl` variables, each itself.
    fn known(&self, c: &Rc<Core>, lvl: Lvl) -> Rc<Value> {
        let env = (self.ctx.lvl..lvl).fold(self.ctx.env.clone(), |env, l| env.push(vvar(l, "_")));
        self.chk.eval(&env, c)
    }

    /// A term a definition is given, for a node to be made for: `None` if it
    /// is too large, or not known by itself.
    fn fixed(&self, term: &Rc<Core>, lvl: Lvl) -> Option<Given> {
        let mut key = Key { graph: self, lvl, free: Vec::new(), parts: 0, key: String::new() };
        key.of(term, 0)?;
        let Key { free, key, .. } = key;
        // (its parameters are in the order of their levels, and its key says
        // which is which)
        let mut sorted = free.clone();
        sorted.sort_unstable();
        let order: Vec<usize> = sorted.iter().filter_map(|l| free.iter().position(|m| m == l)).collect();
        Some(Given::Fixed { term: term.clone(), lvl, free: sorted, key: format!("{key}{order:?}") })
    }
}

/// What is applied, and to what.
pub(super) fn spine(c: &Core) -> (&Core, Vec<Rc<Core>>) {
    let mut args = Vec::new();
    let mut head = bare(c);
    while let Core::App(f, a) = head {
        args.push(a.clone());
        head = bare(f);
    }
    args.reverse();
    (head, args)
}

/// A term written out, its variables from outside numbered as they come: the
/// same for two that are the same but for which those are.
struct Key<'g, 'a> {
    graph: &'g Graph<'a>,
    lvl: Lvl,
    free: Vec<Lvl>,
    parts: usize,
    key: String,
}

impl Key<'_, '_> {
    fn of(&mut self, c: &Core, depth: usize) -> Option<()> {
        self.parts += 1;
        if self.parts > MOST_PARTS {
            return None;
        }
        let c = bare(c);
        if let (Core::Opaque(u, _), args) = spine(c) {
            // (what is around it would not be found again)
            self.graph.around_first(*u, args).or_else(|| self.graph.takes(*u).is_none().then(Vec::new))?;
        }
        let mut under = 0;
        match c {
            Core::Var(i, _) => {
                match i.checked_sub(depth) {
                    None => write!(self.key, "b{i}"),
                    Some(i) if self.lvl - i - 1 < self.graph.ctx.lvl => write!(self.key, "t{}", self.lvl - i - 1),
                    Some(i) => {
                        let l = self.lvl - i - 1;
                        let at = self.free.iter().position(|m| *m == l).unwrap_or_else(|| {
                            self.free.push(l);
                            self.free.len() - 1
                        });
                        write!(self.key, "f{at}")
                    }
                }
                .ok()?;
            }
            Core::Opaque(u, _) => write!(self.key, "c{u}").ok()?,
            Core::Meta(m) => write!(self.key, "m{m}").ok()?,
            Core::Type(n) => write!(self.key, "T{n}").ok()?,
            Core::LitTy(b) => write!(self.key, "L{b:?}").ok()?,
            Core::Lit(l) => write!(self.key, "l{l:?}").ok()?,
            Core::Prim(p) => write!(self.key, "p{p:?}").ok()?,
            Core::GradeLit(g) => write!(self.key, "g{g:?}").ok()?,
            Core::Proj(_, d, _) => write!(self.key, "d{d}").ok()?,
            Core::Lam(..) => {
                self.key.push('\\');
                under = 1;
            }
            Core::App(..) => self.key.push('@'),
            Core::Let(_, e, b) => {
                self.key.push_str("=(");
                self.of(e, depth)?;
                self.of(b, depth + 1)?;
                self.key.push(')');
                return Some(());
            }
            Core::Pi { grade, in_type, dom, cod, .. } => {
                self.key.push_str("P(");
                [grade, in_type, dom].into_iter().try_for_each(|c| self.of(c, depth))?;
                self.of(cod, depth + 1)?;
                self.key.push(')');
                return Some(());
            }
            Core::Case(s, alts) => {
                self.key.push_str("C(");
                self.of(s, depth)?;
                for a in alts.iter() {
                    write!(self.key, "|{:?}", a.head).ok()?;
                    self.of(&a.body, depth + a.vars.len())?;
                }
                self.key.push(')');
                return Some(());
            }
            Core::Cocase(ms) => ms.iter().try_for_each(|m| write!(self.key, "o{}", m.dtor)).ok()?,
            Core::Handle(_, _, ops) => write!(self.key, "h{}", ops.len()).ok()?,
            Core::Row(labels, tails) => write!(self.key, "r{},{}", labels.len(), tails.len()).ok()?,
            Core::BoxIntro(_) => self.key.push('['),
            Core::Unbox(_) => self.key.push('u'),
            Core::BoxTy(..) => self.key.push('B'),
            Core::Once(_) => self.key.push('1'),
            Core::GradeAdd(..) => self.key.push('+'),
            Core::GradeMul(..) => self.key.push('*'),
            Core::GradeRange(..) => self.key.push('.'),
            Core::Comp(..) => self.key.push('!'),
            Core::Error => self.key.push('e'),
            Core::Runtime(..) => {}
        }
        let mut all = Some(());
        self.key.push('(');
        c.each_child(&mut |k| {
            if all.is_some() {
                all = self.of(k, depth + under);
            }
        });
        self.key.push(')');
        all
    }
}

impl<'a> Walk<'a, '_> {
    /// The calls of a term that is a call of a member of the group, or of
    /// something given one: whether it is.
    pub(super) fn followed(&mut self, graph: &'a RefCell<Graph<'a>>, c: &Core, lvl: Lvl) -> bool {
        let does = graph.borrow_mut().does(c, lvl);
        let call = match does {
            Some(Does::Call(call)) => call,
            Some(Does::Same(c)) => {
                self.term_at(self.credit, &c, lvl);
                return true;
            }
            None => return false,
        };
        let u = call.target.of();
        let member = graph.borrow().is_member(u);
        let instance = matches!(call.target, Target::Definition(_)) && graph.borrow().chk.gives_instance(u);
        if instance {
            // an instance given to what is not gone into, that may use any
            // of it
            let Some(fields) = graph.borrow().fields(u).filter(|_| member) else { return false };
            for k in fields.into_iter().flatten() {
                let Some(takes) = graph.borrow_mut().method_takes(u, k) else { return false };
                self.followed_call(graph, &Call { target: Target::Method(u, k), args: call.args.clone(), takes }, lvl);
            }
            return true;
        }
        self.followed_call(graph, &call, lvl)
    }

    /// The same, of that call, with the instances it is given made first.
    fn followed_call(&mut self, graph: &'a RefCell<Graph<'a>>, call: &Call, lvl: Lvl) -> bool {
        let mut made = Vec::new();
        let followed = self.call(graph, call, lvl, &mut made);
        if followed {
            made.iter().for_each(|c| self.making(graph, c, lvl));
        }
        followed
    }

    /// The same, but for those, which go in `made`: if it is of nothing that
    /// has to do with the group, nothing is done.
    fn call(&mut self, graph: &'a RefCell<Graph<'a>>, call: &Call, lvl: Lvl, made: &mut Vec<Rc<Core>>) -> bool {
        let given: Vec<Given> = (0..call.takes.max(call.args.len()))
            .map(|i| {
                let known = call.args.get(i).filter(|a| self.mentions_member(a) && self.is_value(graph, a, lvl, made));
                known.and_then(|a| graph.borrow().fixed(a, lvl)).unwrap_or(Given::Parameter)
            })
            .collect();
        let member = graph.borrow().is_member(call.target.of());
        if !member && given.iter().all(|g| matches!(g, Given::Parameter)) {
            // (a method of an instance that has nothing to do with the group,
            // though what it was taken out of has)
            let method = matches!(call.target, Target::Method(..));
            if method {
                call.args.iter().for_each(|a| self.term_at(None, a, lvl));
            }
            return method;
        }
        let found = graph.borrow_mut().node(call.target, given.clone()).map(|to| (to, given));
        let anything = || {
            let given = vec![Given::Parameter; call.takes.max(call.args.len())];
            graph.borrow_mut().node(call.target, given.clone()).map(|to| (to, given))
        };
        let Some((to, given)) = found.or_else(|| if member { anything() } else { None }) else {
            // (a member with too many nodes: not seen to end)
            if member {
                self.found.lost = true;
            }
            return member;
        };
        // its own parameters, and then those of what the node is made for
        let mut args: Vec<Option<Rc<Core>>> = Vec::new();
        let mut inner = Vec::new();
        for (i, g) in given.iter().enumerate() {
            match g {
                Given::Parameter => {
                    let arg = call.args.get(i).cloned();
                    if let Some(a) = &arg {
                        self.term_at(None, a, lvl);
                    }
                    args.push(arg);
                }
                Given::Fixed { free, .. } => inner.extend(free.iter().map(|l| Some(Rc::new(Core::Var(lvl - l - 1, "_".into()))))),
            }
        }
        args.append(&mut inner);
        let summary = self.summary(args.len(), &args.iter().map(Option::as_deref).collect::<Vec<_>>(), lvl);
        self.found.calls.insert((self.from, to, summary));
        true
    }

    /// Whether a term is a value, or has to do with none of the group. The
    /// instances in it that work something out as they are made (see
    /// [`Checker::made_with`]) go in `made`: that may call it.
    fn is_value(&mut self, graph: &'a RefCell<Graph<'a>>, c: &Rc<Core>, lvl: Lvl, made: &mut Vec<Rc<Core>>) -> bool {
        if !self.mentions_member(c) {
            return true;
        }
        if let Some((v, then)) = after_term(c) {
            return self.is_value(graph, v, lvl, made) && self.is_value(graph, then, lvl, made);
        }
        let (head, args) = spine(c);
        let still = match head {
            Core::Lam(..) | Core::Cocase(..) => args.is_empty(),
            Core::Opaque(AROUND, _) => true,
            Core::Opaque(u, _) => {
                let mut graph = graph.borrow_mut();
                let instance = graph.chk.gives_instance(*u);
                if instance && !graph.chk.made_with(*u).is_empty() {
                    made.push(c.clone());
                }
                instance || graph.chk.ctors.contains_key(u) || graph.waits(c, lvl) || {
                    let given = graph.around_first(*u, args.clone()).map(|a| a.len());
                    graph.takes(*u).zip(given).is_some_and(|(n, given)| given < n)
                }
            }
            // (a method, or a superclass)
            Core::Case(..) => {
                let of = graph.borrow().chk.field_read(head).map(|(of, _)| of);
                of.is_some_and(|of| self.is_value(graph, of, lvl, made)) && graph.borrow_mut().waits(c, lvl)
            }
            _ => false,
        };
        still && args.iter().all(|a| self.is_value(graph, a, lvl, made))
    }

    /// The calls of a term whose value is thrown away.
    pub(super) fn thrown_away(&mut self, graph: &'a RefCell<Graph<'a>>, c: &Rc<Core>, lvl: Lvl) {
        let mut made = Vec::new();
        if self.is_value(graph, c, lvl, &mut made) {
            made.iter().for_each(|c| self.making(graph, c, lvl));
        } else {
            self.term(c, lvl);
        }
    }

    /// The calls of making the instance a term is.
    fn making(&mut self, graph: &'a RefCell<Graph<'a>>, c: &Rc<Core>, lvl: Lvl) {
        let (head, args) = spine(c);
        let Core::Opaque(u, _) = head else { return };
        let (fields, takes) = {
            let graph = graph.borrow();
            (graph.chk.made_with(*u), graph.takes(*u).unwrap_or(args.len()))
        };
        for k in fields {
            self.call(graph, &Call { target: Target::Method(*u, k), args: args.clone(), takes }, lvl, &mut Vec::new());
        }
    }
}
