//! What calls what in a recursive group, for [`super::termination`] to see
//! whether every way round ends.
//!
//! A node is a definition of the group, or what it passes itself to: what a
//! definition gives itself to may call it. `size (Node kids) = 1 + sum (map
//! size kids)` is seen to end by looking at `map` given `size`, which calls it
//! with what is in the list it is given. That is a definition like the others,
//! with a parameter that is known ([`Known`]), and it is so for a function
//! that names one of the group, `map (\k -> 2 * size k) kids`. What is given
//! one and cannot be looked at, as it does not unfold, may call it with
//! anything.
//!
//! # Instances
//!
//! An instance is a record, and each of its methods a definition: so it has a
//! node for each field, and a method of a known instance is a call of that,
//! given what the instance is given, and then what the method is. `instance
//! Show a => Show (Rose a)`, whose `show (Node x kids)` is `show x ++ show
//! kids`, shows the list by `List`'s instance, given this one for what is in
//! it: which is looked at with it, as `map` is above.
//!
//! The record itself is made of those fields, and one more node does that:
//! what the fields that are no functions compute. It is done when the instance
//! is used, if it has parameters. With none it is done once, before anything
//! uses it, so only its own making can go round: `instance K Int where lo = f
//! 3; f x = x + 1` uses the record to make `lo`, before it is made.
//!
//! # What is accounted for
//!
//! Every place that names one of the group is a call of it: with what it is
//! given there; or, where it is only named, given on or kept, with anything,
//! for nothing is known of who calls it. The one place that may leave it out is
//! what some node is given, and there only as that node knows it: its body is
//! what is computed with that very argument in it, so wherever it goes there it
//! is named there, and the same is asked of that. So `known` is said of an
//! argument in these cases and no others ([`Graph::calls_of`]):
//!
//! * it is one of those [`Graph::called_with`] gave the node, a function or a
//!   record of them;
//! * it is a method's instance, and each thing that is given which names one of
//!   the group is such a one in the method's node. The instance is named by the
//!   call itself, which is of its method, and of making it;
//! * it is a method's instance given nothing that names one.
//!
//! One of the group's own is no different: an instance or a maker of records in
//! the group, given something of the group, is another node than its own, which
//! knows nothing of what it is given. (`mk k = M { m = \n -> k n }` calls
//! nothing for all that its own node says; `m @{mk f}` calls `f`.)
//!
//! What computing an argument does before it is given on, `h (f n)`'s `f n`, is
//! done where it is written and not where it goes, so a known one is still
//! walked for that ([`Walk::given`]). Making a record is the same, and is seen
//! in what is thrown away ([`super::trace`]), as [`Walk::term`]'s `Unbox`.
//!
//! Nothing else is left out. A definition not looked at, for it does not
//! unfold, or there would be too many, makes no node, and so knows nothing:
//! what it is given is walked. One with `! Div` in its type is not gone
//! through, and its callers say so too.
//!
//! # What is looked at
//!
//! A definition's body, normal, with what normalising it throws away
//! ([`super::trace`]). One whose type says `! Div` is not looked at: whatever
//! calls it has `Div` too, so all of a way round that goes through it says so.

use super::core::{Core, Head, Lvl};
use super::termination::{arity, lambdas, lambdas_of, place, slot, slots, spine, terminates, Call, Counted, Ends, Rel, Slot, Summary};
use super::trace::{names, Trace};
use super::value::{vvar, Env, Value};
use super::{Checker, Ctx};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// What is looked at for calls: one of the group's definitions, or something
/// it calls with one of them, as it is then.
struct Node {
    /// what it is of
    of: usize,
    /// of an instance, a field; or, with none, making its record
    field: Option<usize>,
    /// the arguments known to have something of the group in them, as they
    /// are given
    known: Vec<(usize, Known)>,
    /// what it computes, under its parameters: the variables of what is
    /// known, and then those of its own that are not
    body: Rc<Core>,
    arity: usize,
    /// whether it is making a record
    making: bool,
    /// whether its type says that it may not end
    says_so: bool,
}

/// An argument, as a function of so many variables in it.
#[derive(Clone, PartialEq)]
struct Known {
    variables: usize,
    term: Rc<Core>,
}

/// The definitions being looked at, and the calls found among them.
pub(super) struct Graph<'a> {
    chk: &'a Checker,
    ctx: &'a Ctx,
    members: &'a [(usize, Rc<Core>)],
    /// whether a call of one is given all that is around it, as it is here
    lifted: bool,
    watched: HashSet<usize>,
    nodes: Vec<Node>,
    calls: HashSet<Call>,
    counted: Counted,
    /// what uses an instance with no parameters, which is made by now unless
    /// this is done in making it: which node does, and which makes that
    uses: HashSet<(usize, usize)>,
    /// what a definition inside another is, once it has been asked for
    inner: RefCell<HashMap<usize, Option<(Env, Rc<Core>)>>>,
    /// how many of the nodes are the group's own
    own: usize,
    /// whether there were too many to look at
    many: bool,
    /// the calls of one that is given to what cannot be looked at
    handed: HashSet<Call>,
}

/// The most definitions looked at that are not the group's own, and the
/// largest argument known.
const MOST_NODES: usize = 400;
const LARGEST_KNOWN: usize = 300;

/// What an application may call: each with what it is given; and which of its
/// own arguments those account for.
struct Calls {
    made: Vec<(usize, Vec<Rc<Core>>)>,
    known: Vec<bool>,
}

impl<'a> Graph<'a> {
    pub(super) fn new(chk: &'a Checker, ctx: &'a Ctx, members: &'a [(usize, Rc<Core>)]) -> Graph<'a> {
        let watched = members.iter().map(|(u, _)| *u).collect();
        let (calls, uses) = (HashSet::new(), HashSet::new());
        Graph { chk, ctx, members, lifted: false, watched, nodes: Vec::new(), calls, counted: Counted::No, uses, inner: RefCell::default(), own: 0, many: false, handed: HashSet::new() }
    }

    /// The same of definitions taken out from where they are: see
    /// [`Checker::all_end`].
    pub(super) fn of_lifted(chk: &'a Checker, ctx: &'a Ctx, members: &'a [(usize, Rc<Core>)]) -> Graph<'a> {
        Graph { lifted: true, ..Graph::new(chk, ctx, members) }
    }

    /// The group's own: each definition, or of an instance each field, and
    /// the record.
    pub(super) fn roots(&mut self) {
        for (u, core) in self.members {
            match self.chk.trait_record(core) {
                None => {
                    self.node(*u, None, Vec::new());
                }
                Some((_, fields)) => {
                    self.node(*u, None, Vec::new());
                    for i in 0..fields.len() {
                        self.node(*u, Some(i), Vec::new());
                    }
                }
            }
        }
    }

    /// All that one of them computes.
    pub(super) fn computed(&self, u: usize) -> Rc<Core> {
        let bodies = self.nodes.iter().filter(|n| n.of == u).map(|n| n.body.clone());
        Rc::new(Core::Row(bodies.collect(), Vec::new()))
    }

    pub(super) fn judge(&mut self) -> Ends {
        self.roots();
        self.own = self.nodes.len();
        // (more are found as they are gone through)
        let mut at = 0;
        while at < self.nodes.len() && !self.many {
            if self.nodes[at].says_so {
                at += 1;
                continue;
            }
            let (body, n) = (self.nodes[at].body.clone(), self.nodes[at].arity);
            let (found, inner) = lambdas(&body, n);
            let base = self.ctx.lvl;
            let counted = self.counted;
            let mut walk = Walk {
                base,
                origin: (0..found).map(|p| Some((p, Rel::Same))).collect(),
                splits: Vec::new(),
                facts: Vec::new(),
                counted,
                from: at,
                graph: self,
            };
            walk.term(inner, base + found);
            self.counted = walk.counted;
            at += 1;
        }
        self.used_in_making();
        let sizes: Vec<usize> = self.nodes.iter().map(|n| slots(n.arity)).collect();
        let calls: Vec<Call> = self.calls.iter().cloned().collect();
        let ends = !self.many && terminates(&calls, &sizes);
        let says_so = self.nodes.iter().any(|n| n.says_so);
        let without = |is: &dyn Fn(&Call) -> bool| terminates(&calls.iter().filter(|c| !is(c)).cloned().collect::<Vec<Call>>(), &sizes);
        let counted = match ends {
            true => Counted::No,
            false if self.many => Counted::Many,
            false if without(&|(_, to, _)| self.nodes[*to].making) => Counted::Made,
            false if without(&|c| self.handed.contains(c)) => Counted::Handed,
            false => self.counted,
        };
        Ends { ends, counted, unknown: false, itself: false, says_so }
    }

    /// The uses of an instance with no parameters in what making it calls,
    /// which are calls of the making.
    fn used_in_making(&mut self) {
        let makings: HashSet<usize> = self.uses.iter().map(|(_, to)| *to).collect();
        for making in makings {
            let (mut reached, mut next) = (HashSet::from([making]), vec![making]);
            while let Some(at) = next.pop() {
                next.extend(self.calls.iter().filter(|(f, ..)| *f == at).map(|(_, to, _)| *to).filter(|to| reached.insert(*to)));
            }
            self.calls.extend(self.uses.iter().filter(|(from, to)| *to == making && reached.contains(from)).map(|(from, to)| (*from, *to, Vec::new())));
        }
    }

    /// Where a definition is, and what it is: one of the group's, or one that
    /// unfolds.
    fn definition(&self, u: usize) -> Option<(Env, Rc<Core>)> {
        if let Some((_, core)) = self.members.iter().find(|(v, _)| *v == u) {
            return Some((self.ctx.env.clone(), core.clone()));
        }
        if let Some(f) = self.chk.transparent.get(&u) {
            return Some(f.whole());
        }
        // (one inside another, which is done with but does not unfold)
        if !self.chk.inner.contains_key(&u) {
            return None;
        }
        if let Some(known) = self.inner.borrow().get(&u) {
            return known.clone();
        }
        let found = self.chk.taken_out(u);
        self.inner.borrow_mut().insert(u, found.clone());
        found
    }

    /// The node of a definition, or of a field of it, given what is known:
    /// made, if there is none yet.
    fn node(&mut self, of: usize, field: Option<usize>, known: Vec<(usize, Known)>) -> Option<usize> {
        if let Some(i) = self.nodes.iter().position(|n| n.of == of && n.field == field && n.known == known) {
            return Some(i);
        }
        if !known.is_empty() && self.nodes.len() >= self.own + MOST_NODES {
            self.many = true;
            return None;
        }
        let (env, core) = self.definition(of)?;
        let record = self.chk.trait_record(&core);
        let (n, base) = (arity(&core), self.ctx.lvl);
        // (one taken out takes what was around it too)
        let around = match self.members.iter().any(|(u, _)| *u == of) {
            true => self.chk.rec_defs.iter().rev().find(|d| self.lifted && d.unique == of).map_or(0, |d| d.lvl - base),
            false => self.chk.around.get(&of).map_or(0, |(k, _)| *k),
        };
        let own = n - around;
        let method = field.and_then(|i| self.method(&env, &core, n, i));
        let more = match (&record, field) {
            (None, _) => self.chk.more_arguments(of, own),
            (Some((_, fields)), Some(i)) => method.as_ref().map_or_else(|| arity(&fields[i]), |(_, m)| *m),
            (Some(_), None) => 0,
        };
        // one that says it may not end is called by nothing that does not
        // say so too, so no way round goes through it that does not
        let says_so = match (&record, &method) {
            (Some(_), Some((ty, m))) => self.chk.declares_div(base + n, ty.clone(), *m),
            (Some(_), None) => false,
            (None, _) => self.chk.type_of(of, base).is_some_and(|(lvl, ty)| self.chk.declares_div(lvl, ty, own)),
        };
        let (mut next, mut values) = (base, vec![None; n + more]);
        for (at, k) in &known {
            let term = self.chk.eval(&self.ctx.env, &k.term);
            let whole = (0..k.variables).fold(term, |f, i| self.chk.vapp(f, vvar(next + i, "x")));
            next += k.variables;
            // (past all the arguments it is taken to have, it is not looked
            // at)
            *values.get_mut(*at)? = Some(whole);
        }
        let values: Vec<Rc<Value>> = values
            .into_iter()
            .map(|v| {
                v.unwrap_or_else(|| {
                    next += 1;
                    vvar(next - 1, "x")
                })
            })
            .collect();
        let instance = |u: usize| self.is_instance(u);
        let function = |c: &Rc<Core>| self.is_function(c);
        let trace = Trace::new(self.chk, &env, &self.watched, &function, &instance);
        let making = record.is_some() && field.is_none();
        let body = match (record, field) {
            (None, _) => trace.computed(&env, next, &core, values),
            (Some((_, fields)), Some(i)) => {
                let env = values[..n].iter().fold(env.clone(), |env, v| env.push(v.clone()));
                trace.computed(&env, next, &fields[i], values[n..].to_vec())
            }
            (Some((_, fields)), None) => {
                let env = values[..n].iter().fold(env.clone(), |env, v| env.push(v.clone()));
                trace.making(&env, next, &fields)
            }
        };
        let arity = next - base;
        let body = (0..arity).fold(body, |c, _| Rc::new(Core::Lam("x".into(), c)));
        self.nodes.push(Node { of, field, known, body, arity, making, says_so });
        Some(self.nodes.len() - 1)
    }

    /// The type of an instance's `i`th field, by the trait's constructor and
    /// what the instance is for, `n` parameters being variables; and how many
    /// arguments it takes.
    fn method(&self, env: &Env, core: &Rc<Core>, n: usize, i: usize) -> Option<(Rc<Value>, usize)> {
        let (_, mut body) = lambdas_of(core);
        while let Core::Runtime(_, inner) = &**body {
            body = inner;
        }
        let (head, args) = spine(body);
        let Core::Opaque(c, _) = &**head else { return None };
        let base = self.ctx.lvl;
        let env = (base..base + n).fold(env.clone(), |env, l| env.push(vvar(l, "x")));
        let mut ty = self.chk.constants.get(c)?.clone();
        for a in args.iter().take(self.chk.ctors.get(c)?.params + i) {
            let Value::Pi { cod, .. } = &*self.chk.force(ty) else { return None };
            ty = self.chk.apply(cod, self.chk.eval(&env, a));
        }
        let Value::Pi { dom, .. } = &*self.chk.force(ty) else { return None };
        Some((dom.clone(), self.chk.arguments(base + n, dom.clone())))
    }

    /// Which field of a trait's record a definition gives of what it is
    /// given last, if that is what it is, and how many arguments come before:
    /// what a trait's method is.
    fn projection(&self, u: usize) -> Option<(usize, usize)> {
        let (_, core) = self.definition(u)?;
        let (n, body) = lambdas_of(&core);
        let plain = |mut c: &'_ Rc<Core>| {
            while let Core::Runtime(_, inner) = &**c {
                c = inner;
            }
            c.clone()
        };
        let body = plain(body);
        let Core::Case(scrutinee, alts) = &*body else { return None };
        let ([alt], Core::Var(0, _)) = (&alts[..], &*plain(scrutinee)) else { return None };
        let (Head::Con(c), Core::Var(k, _)) = (alt.head, &*plain(&alt.body)) else { return None };
        let info = self.chk.ctors.get(&c).filter(|i| self.chk.traits.contains(&i.data))?;
        Some((alt.vars.len().checked_sub(k + 1)?.checked_sub(alt.vars.len() - info.fields)?, n.checked_sub(1)?))
    }

    /// How many arguments a reference to a definition of the group names before
    /// its own: what is around it, which is the same for all of them here.
    fn around(&self, u: usize) -> usize {
        match !self.lifted && self.watched.contains(&u) {
            true => self.chk.around.get(&u).map_or(0, |(k, _)| *k),
            false => 0,
        }
    }

    /// Whether a definition is an instance of a trait, its record written out.
    fn is_instance(&self, u: usize) -> bool {
        self.definition(u).is_some_and(|(_, c)| self.chk.trait_record(&c).is_some())
    }

    /// Whether a term is a function, or a record of them, whose computing is
    /// all in using it.
    fn is_function(&self, c: &Rc<Core>) -> bool {
        match &**c {
            Core::Runtime(_, c) => self.is_function(c),
            Core::Lam(..) => true,
            Core::App(..) | Core::Opaque(..) => {
                let (head, args) = spine(c);
                let Core::Opaque(u, _) = &**head else { return false };
                // (one written out: an instance that is not recursive is
                // what it is)
                if let Some((_, fields)) = self.chk.trait_record(c) {
                    return fields.iter().all(|f| !self.names(f) || self.is_function(f));
                }
                // (and a method of one, given less than it has lambdas for)
                if let Some((field, params)) = self.projection(*u) {
                    let Some(mut dictionary) = args.get(params).copied().filter(|d| self.is_function(d)) else { return false };
                    while let Core::Runtime(_, inner) = &**dictionary {
                        dictionary = inner;
                    }
                    let Core::Opaque(v, _) = &**spine(dictionary).0 else { return false };
                    let record = self.definition(*v).and_then(|(_, c)| self.chk.trait_record(&c));
                    return record.is_some_and(|(_, fields)| args.len() - params - 1 < arity(&fields[field]));
                }
                let Some((_, core)) = self.definition(*u) else { return false };
                match self.chk.trait_record(&core) {
                    Some((n, _)) => args.len() == n,
                    // (given those it has lambdas for, it computes)
                    None => args.len() < self.around(*u) + arity(&core),
                }
            }
            _ => false,
        }
    }

    /// The node of making the record of one of the group's instances, where
    /// using it does that: with no parameters, it is made once.
    fn making(&mut self, from: usize, u: usize, given: usize) -> Option<usize> {
        let at = self.nodes.iter().position(|n| n.of == u && n.field.is_none() && n.known.is_empty())?;
        if given == 0 {
            self.uses.insert((from, at));
        }
        (given > 0).then_some(at)
    }

    pub(super) fn names(&self, c: &Rc<Core>) -> bool {
        names(c, &self.watched)
    }

    /// What `head`, given `args` at `lvl`, may call.
    fn calls_of(&mut self, from: usize, head: &Rc<Core>, args: &[&Rc<Core>], lvl: Lvl) -> Calls {
        let mut out = Calls { made: Vec::new(), known: vec![false; args.len()] };
        let Core::Opaque(u, _) = &**head else { return out };
        let owned = |args: &[&Rc<Core>]| -> Vec<Rc<Core>> { args.iter().map(|a| (*a).clone()).collect() };
        // a method, of an instance that is known
        if let Some((field, params)) = self.projection(*u) {
            let Some(dictionary) = args.get(params) else { return out };
            let mut dictionary = *dictionary;
            while let Core::Runtime(_, inner) = &**dictionary {
                dictionary = inner;
            }
            let (instance, given) = spine(dictionary);
            let Core::Opaque(v, _) = &**instance else { return out };
            let given = &given[self.around(*v).min(given.len())..];
            let rest = &args[params + 1..];
            let watched = self.watched.contains(v);
            if !watched && !self.is_instance(*v) {
                return out;
            }
            let whole: Vec<&Rc<Core>> = given.iter().chain(rest).copied().collect();
            // given something of the group, it is another, which knows that
            match self.called_with(*v, None, given, lvl) {
                Some((to, given, _)) => out.made.push((to, given)),
                None if watched => out.made.extend(self.making(from, *v, given.len()).map(|to| (to, owned(given)))),
                None => {}
            }
            if let Some((to, given, known)) = self.called_with(*v, Some(field), &whole, lvl) {
                out.made.push((to, given));
                let (of_it, of_call) = known.split_at(whole.len() - rest.len());
                // (what its dictionary is given is all in that)
                out.known[params] = whole.iter().zip(of_it).all(|(a, k)| *k || !self.names(a));
                out.known[params + 1..].copy_from_slice(of_call);
            } else if watched {
                if let Some(to) = self.node(*v, Some(field), Vec::new()) {
                    out.made.push((to, owned(&whole)));
                }
                // (what is not known of it is walked, with what it is given)
                out.known[params] = !given.iter().any(|a| self.names(a));
            }
            return out;
        }
        if self.watched.contains(u) {
            let core = self.definition(*u).expect("a member").1;
            let Some((_, fields)) = self.chk.trait_record(&core) else {
                if let Some(to) = self.node(*u, None, Vec::new()) {
                    out.made.push((to, owned(&args[self.around(*u).min(args.len())..])));
                }
                return out;
            };
            // an instance, for something that is not known: it may call any
            // method of it, with anything
            let args = &args[self.around(*u).min(args.len())..];
            for i in 0..fields.len() {
                if let Some(to) = self.node(*u, Some(i), Vec::new()) {
                    out.made.push((to, owned(args)));
                }
            }
            if let Some(to) = self.making(from, *u, args.len()) {
                out.made.push((to, owned(args)));
            }
            return out;
        }
        if self.chk.ctors.contains_key(u) || !args.iter().any(|a| self.names(a)) {
            return out;
        }
        // another instance, given something of the group, for something that
        // is not known: the same
        let fields = match self.definition(*u).and_then(|(_, c)| self.chk.trait_record(&c)) {
            Some((_, fields)) => (0..fields.len()).map(Some).chain([None]).collect(),
            None => vec![None],
        };
        for field in fields {
            if let Some((to, given, known)) = self.called_with(*u, field, args, lvl) {
                out.made.push((to, given));
                out.known = known;
            }
        }
        out
    }

    /// The node of a definition that is not the group's, given something of
    /// the group: which that is, what it is given in turn, and which of the
    /// arguments are known in it.
    fn called_with(&mut self, u: usize, field: Option<usize>, args: &[&Rc<Core>], lvl: Lvl) -> Option<(usize, Vec<Rc<Core>>, Vec<bool>)> {
        let mut known = Vec::new();
        let mut is_known = vec![false; args.len()];
        let mut given: Vec<Rc<Core>> = Vec::new();
        for (i, a) in args.iter().enumerate() {
            if !self.names(a) || !self.is_function(a) {
                continue;
            }
            let base = self.ctx.lvl;
            // as a function of its variables, in the order they come
            let vars = std::cell::RefCell::new(Vec::new());
            let size = std::cell::Cell::new(0);
            a.transform(0, &|c, d| {
                size.set(size.get() + 1);
                if let Core::Var(i, _) = &**c {
                    let l = (lvl + d).checked_sub(i + 1).filter(|l| *i >= d && *l >= base);
                    if let Some(l) = l.filter(|l| !vars.borrow().contains(l)) {
                        vars.borrow_mut().push(l);
                    }
                }
                None
            });
            let vars: Vec<Lvl> = vars.into_inner();
            if size.get() > LARGEST_KNOWN {
                continue;
            }
            let m = vars.len();
            let term = a.transform(0, &|c, d| {
                let Core::Var(i, _) = &**c else { return None };
                let l = (lvl + d).checked_sub(i + 1).filter(|_| *i >= d)?;
                let at = match vars.iter().position(|v| *v == l) {
                    Some(p) => d + m - p - 1,
                    None => base + m + d - l - 1,
                };
                Some(Rc::new(Core::Var(at, "x".into())))
            });
            let term = (0..m).fold(term, |c, _| Rc::new(Core::Lam("x".into(), c)));
            given.extend(vars.iter().map(|l| Rc::new(Core::Var(lvl - l - 1, "x".into()))));
            known.push((i, Known { variables: m, term }));
            is_known[i] = true;
        }
        if known.is_empty() {
            return None;
        }
        let to = self.node(u, field, known)?;
        given.extend(args.iter().zip(&is_known).filter(|(_, k)| !**k).map(|(a, _)| (*a).clone()));
        Some((to, given, is_known))
    }
}

/// A variable, or a number, in a comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Atom {
    Var(Lvl),
    Lit(i64),
}

/// What a branch knows, of a test it is under: `lo < hi`, or `lo <= hi`.
#[derive(Clone, Copy, Debug)]
struct Fact {
    lo: Atom,
    hi: Atom,
    strict: bool,
}

/// Where a variable came from: which of the definition's parameters, and
/// how it relates to it.
type Origin = Option<(usize, Rel)>;

/// Collecting a definition's calls to its group.
struct Walk<'a, 'b> {
    /// the level of the definition's first parameter
    base: Lvl,
    /// for each variable from `base` on: which parameter it came out of,
    /// and whether it is smaller than it
    origin: Vec<Origin>,
    /// the splits around here: the constructor, the levels its arguments
    /// were bound at, and where the variable split came from.  That
    /// constructor applied to those variables is the variable again, so
    /// `ack (S m) n` passes `ack`'s own first argument back.
    splits: Vec<(usize, Vec<Lvl>, Origin)>,
    /// what the tests around here say
    facts: Vec<Fact>,
    /// whether a call counts with no test to stop it
    counted: Counted,
    from: usize,
    graph: &'a mut Graph<'b>,
}

impl Walk<'_, '_> {
    fn origin_of(&self, c: &Core, lvl: Lvl) -> Origin {
        if let Core::Var(i, _) = c {
            let at = (lvl - i - 1).checked_sub(self.base)?;
            return self.origin.get(at).copied().flatten();
        }
        // a split variable, put back together
        let mut args = Vec::new();
        let mut head = c;
        while let Core::App(f, a) = head {
            args.push(&**a);
            head = f;
        }
        let Core::Opaque(u, _) = head else { return None };
        args.reverse();
        // (its type's parameters are no part of it, and are written where it is
        // put back together: the `a` of `x :: xs`)
        let params = self.graph.chk.ctors.get(u).map_or(0, |c| c.params);
        self.splits.iter().rev().find_map(|(c, vars, origin)| {
            let same = c == u
                && args.len() == vars.len()
                && args.iter().zip(vars).skip(params).all(|(a, v)| matches!(a, Core::Var(i, _) if lvl - i - 1 == *v));
            same.then_some(*origin).flatten()
        })
    }

    /// The parameter a variable is, as it is.
    fn param(&self, c: &Core, lvl: Lvl) -> Option<usize> {
        match c {
            Core::Runtime(_, inner) => self.param(inner, lvl),
            Core::Var(..) => match self.origin_of(c, lvl) {
                Some((p, Rel::Same)) => Some(p),
                _ => None,
            },
            _ => None,
        }
    }

    /// A parameter plus or minus a number: which, and by how much.
    fn stepped(&self, c: &Core, lvl: Lvl) -> Option<(usize, i64)> {
        let Core::App(f, b) = c else {
            return match c {
                Core::Runtime(_, inner) => self.stepped(inner, lvl),
                _ => None,
            };
        };
        let Core::App(op, a) = &**f else { return None };
        let number = |c: &Core| match c {
            Core::Lit(idyllic_ast::Lit::Int(k)) if *k >= 1 => Some(*k),
            _ => None,
        };
        match &**op {
            Core::Prim(idyllic_builtins::Prim::IntSub) => Some((self.param(a, lvl)?, -number(b)?)),
            Core::Prim(idyllic_builtins::Prim::IntAdd) => match (self.param(a, lvl), number(b), number(a), self.param(b, lvl)) {
                (Some(p), Some(k), ..) | (.., Some(k), Some(p)) => Some((p, k)),
                _ => None,
            },
            _ => None,
        }
    }

    /// The parameter a fact's variable is, as it is.
    fn fact_param(&self, a: Atom) -> Option<usize> {
        match a {
            Atom::Var(l) => match self.origin.get(l.checked_sub(self.base)?) {
                Some(Some((p, Rel::Same))) => Some(*p),
                _ => None,
            },
            Atom::Lit(_) => None,
        }
    }

    /// A variable or a number, in a comparison.
    fn atom(c: &Core, lvl: Lvl) -> Option<Atom> {
        match c {
            Core::Runtime(_, inner) => Self::atom(inner, lvl),
            Core::Var(i, _) => Some(Atom::Var(lvl - i - 1)),
            Core::Lit(idyllic_ast::Lit::Int(n)) => Some(Atom::Lit(*n)),
            _ => None,
        }
    }

    /// What a test says where it is true, and where it is false: `a < b`,
    /// or else `b <= a`; `not t` (a `case` of `t` giving the other `Bool`)
    /// the other way round.
    fn condition(c: &Core, lvl: Lvl) -> Option<(Fact, Fact)> {
        match c {
            Core::Runtime(_, inner) => Self::condition(inner, lvl),
            Core::App(f, b) => match &**f {
                Core::App(op, a) if matches!(**op, Core::Prim(idyllic_builtins::Prim::IntLt)) => {
                    let (a, b) = (Self::atom(a, lvl)?, Self::atom(b, lvl)?);
                    Some((Fact { lo: a, hi: b, strict: true }, Fact { lo: b, hi: a, strict: false }))
                }
                _ => None,
            },
            Core::Case(scrutinee, alts) => {
                let (yes, no) = Self::condition(scrutinee, lvl)?;
                let gives = |b: bool| {
                    alts.iter().find(|a| a.head == Head::Bool(b)).and_then(|a| match &*a.body {
                        Core::Lit(idyllic_ast::Lit::Bool(v)) => Some(*v),
                        _ => None,
                    })
                };
                match (gives(true)?, gives(false)?) {
                    (true, false) => Some((yes, no)),
                    (false, true) => Some((no, yes)),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// Whether a test around here says `p` is above a number, and far enough
    /// above the smallest there is for `k` less not to be past it.
    fn below(&self, p: usize, k: i64) -> bool {
        self.facts.iter().any(|f| match f.lo {
            Atom::Lit(n) if self.fact_param(f.hi) == Some(p) => n.saturating_add(f.strict.into()).checked_sub(k).is_some(),
            _ => false,
        })
    }

    /// Whether one says it is below a number, and `k` more is not past the
    /// largest.
    fn above(&self, p: usize, k: i64) -> bool {
        self.facts.iter().any(|f| match f.hi {
            Atom::Lit(n) if self.fact_param(f.lo) == Some(p) => n.saturating_sub(f.strict.into()).checked_add(k).is_some(),
            _ => false,
        })
    }

    /// Whether one says it is below the parameter `q`, or below some other
    /// if there is none, and `k` more is not past the largest: one more is
    /// not, of what is below anything.
    fn under_param(&self, p: usize, q: Option<usize>, k: i64) -> bool {
        let of = |f: &&Fact| self.fact_param(f.lo) == Some(p) && matches!(f.hi, Atom::Var(_));
        let under = self.facts.iter().filter(of).any(|f| {
            let hi = self.fact_param(f.hi);
            if q.is_some() { hi == q } else { hi.is_some() }
        });
        under && (self.above(p, k) || (k == 1 && self.facts.iter().filter(of).any(|f| f.strict)))
    }

    /// Whether one says that it is at most something.
    fn at_most(&self, p: usize) -> bool {
        self.facts.iter().any(|f| self.fact_param(f.lo) == Some(p))
    }

    /// The summary of a call of a definition of `m` parameters with `args`.
    fn summary(&mut self, m: usize, args: &[&Core], lvl: Lvl) -> Summary {
        let n = self.graph.nodes[self.from].arity;
        let origins: Vec<Origin> = (0..m).map(|j| args.get(j).and_then(|a| self.origin_of(a, lvl))).collect();
        let params: Vec<Option<usize>> = (0..m).map(|j| args.get(j).and_then(|a| self.param(a, lvl))).collect();
        let steps: Vec<Option<(usize, i64)>> = (0..m).map(|j| args.get(j).and_then(|a| self.stepped(a, lvl))).collect();
        for &(p, k) in steps.iter().flatten() {
            let tested = |k: i64| if k < 0 { self.below(p, -k) } else { self.above(p, k) || self.under_param(p, None, k) };
            if tested(k) {
                continue;
            }
            self.counted = match self.counted {
                Counted::No | Counted::Up if k > 0 && self.at_most(p) => Counted::Around,
                _ if k < 0 => Counted::Down,
                Counted::No => Counted::Up,
                said => said,
            };
        }
        let from = |s: Slot, rel: Rel| place(s, n).map(|i| (i, rel));
        (0..slots(m))
            .map(|c| match slot(c, m) {
                Slot::Param(j) => origins[j],
                Slot::Down(j) => match (params[j], steps[j]) {
                    (Some(p), _) => from(Slot::Down(p), Rel::Same),
                    (_, Some((p, k))) if k < 0 && self.below(p, -k) => from(Slot::Down(p), Rel::Smaller),
                    _ => None,
                },
                Slot::Up(j) => match (params[j], steps[j]) {
                    (Some(p), _) => from(Slot::Up(p), Rel::Same),
                    (_, Some((p, k))) if k > 0 && self.above(p, k) => from(Slot::Up(p), Rel::Smaller),
                    _ => None,
                },
                Slot::Gap(jq, jp) => match (params[jq]?, params[jp], steps[jp]) {
                    (q, Some(p), _) if p != q => from(Slot::Gap(q, p), Rel::Same),
                    (q, _, Some((p, k))) if p != q && k > 0 && self.under_param(p, Some(q), k) => from(Slot::Gap(q, p), Rel::Smaller),
                    _ => None,
                },
            })
            .map(|s| s.filter(|(_, rel)| *rel != Rel::Unknown))
            .collect()
    }

    fn under(&mut self, n: usize, origin: Origin, body: &Rc<Core>, lvl: Lvl) {
        self.origin.extend(std::iter::repeat_n(origin, n));
        self.term(body, lvl + n);
        self.origin.truncate(self.origin.len() - n);
    }

    /// A function given to something that is looked at with it: what making it
    /// does, which is what it is given itself, `h (f n)`. (The rest is done
    /// where it is used.)
    fn given(&mut self, c: &Rc<Core>, lvl: Lvl) {
        match &**c {
            Core::Runtime(_, inner) => self.given(inner, lvl),
            Core::App(..) => {
                for a in spine(c).1 {
                    if self.graph.is_function(a) {
                        self.given(a, lvl);
                    } else {
                        self.term(a, lvl);
                    }
                }
            }
            _ => {}
        }
    }

    fn term(&mut self, c: &Rc<Core>, lvl: Lvl) {
        match &**c {
            Core::Lam(_, body) => self.under(1, None, body, lvl),
            Core::Pi { grade, in_type, dom, cod, .. } => {
                self.term(grade, lvl);
                self.term(in_type, lvl);
                self.term(dom, lvl);
                self.under(1, None, cod, lvl);
            }
            Core::Let(_, e, body) => {
                self.term(e, lvl);
                let o = self.origin_of(e, lvl);
                self.under(1, o, body, lvl);
            }
            // what comes out of a split is smaller than what went in; and a
            // branch of a test knows what the test said
            Core::Case(scrutinee, alts) => {
                self.term(scrutinee, lvl);
                let whole = self.origin_of(scrutinee, lvl);
                let o = whole.map(|(p, _)| (p, Rel::Smaller));
                let test = Self::condition(scrutinee, lvl);
                for alt in alts.iter() {
                    if let Head::Con(c) = alt.head {
                        self.splits.push((c, (lvl..lvl + alt.vars.len()).collect(), whole));
                    }
                    let fact = match (alt.head, test) {
                        (Head::Bool(true), Some((yes, _))) => Some(yes),
                        (Head::Bool(false), Some((_, no))) => Some(no),
                        _ => None,
                    };
                    self.facts.extend(fact);
                    self.under(alt.vars.len(), o, &alt.body, lvl);
                    if fact.is_some() {
                        self.facts.pop();
                    }
                    if let Head::Con(_) = alt.head {
                        self.splits.pop();
                    }
                }
            }
            Core::App(..) | Core::Opaque(..) => {
                let (head, args) = spine(c);
                let calls = self.graph.calls_of(self.from, head, &args, lvl);
                if !matches!(&**head, Core::Opaque(..)) {
                    self.term(head, lvl);
                }
                for (to, given) in calls.made {
                    let given: Vec<&Core> = given.iter().map(|a| &**a).collect();
                    let arity = self.graph.nodes[to].arity;
                    let summary = self.summary(arity, &given, lvl);
                    if given.len() < arity {
                        self.graph.handed.insert((self.from, to, summary.clone()));
                    }
                    self.graph.calls.insert((self.from, to, summary));
                }
                for (a, known) in args.iter().zip(calls.known) {
                    if known {
                        self.given(a, lvl);
                    } else {
                        self.term(a, lvl);
                    }
                }
            }
            // an instance's record made, and not used: see [`super::trace`]
            Core::Unbox(a) if matches!(&**spine(a).0, Core::Opaque(u, _) if self.graph.is_instance(*u)) => {
                let (head, all) = spine(a);
                let Core::Opaque(u, _) = &**head else { return };
                let args = &all[self.graph.around(*u).min(all.len())..];
                let owned = || args.iter().map(|a| (*a).clone()).collect();
                let (made, known) = match self.graph.called_with(*u, None, args, lvl) {
                    Some((to, given, known)) => (Some((to, given)), known),
                    None if self.graph.watched.contains(u) => (self.graph.making(self.from, *u, args.len()).map(|to| (to, owned())), vec![false; args.len()]),
                    None => (None, vec![false; args.len()]),
                };
                if let Some((to, given)) = made {
                    let given: Vec<&Core> = given.iter().map(|a| &**a).collect();
                    let summary = self.summary(self.graph.nodes[to].arity, &given, lvl);
                    self.graph.calls.insert((self.from, to, summary));
                }
                for (a, known) in args.iter().zip(known) {
                    if known {
                        self.given(a, lvl);
                    } else {
                        self.term(a, lvl);
                    }
                }
            }
            Core::Row(labels, tails) => labels.iter().chain(tails).for_each(|c| self.term(c, lvl)),
            Core::Handle(body, ret, ops) => {
                self.term(body, lvl);
                self.term(ret, lvl);
                ops.iter().for_each(|op| self.term(&op.body, lvl));
            }
            Core::BoxTy(a, b) | Core::Comp(a, b) | Core::GradeAdd(a, b) | Core::GradeMul(a, b) | Core::GradeRange(a, b) => {
                self.term(a, lvl);
                self.term(b, lvl);
            }
            Core::BoxIntro(a) | Core::Unbox(a) | Core::Runtime(_, a) => self.term(a, lvl),
            Core::Type(_)
            | Core::LitTy(_)
            | Core::Lit(_)
            | Core::Prim(_)
            | Core::Var(..)
            | Core::Meta(_)
            | Core::GradeLit(_)
            | Core::Error => {}
        }
    }
}
