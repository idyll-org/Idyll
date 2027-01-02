//! The verification conditions given to a solver: what each function may
//! assume inferred first (Houdini's way, see [`crate::vc`]), then each
//! obligation proved, refuted with a counterexample, or left unknown.

use crate::smt::{mask, BvCmp, Model, Script, Sort, Term, Value};
use crate::solver::{Answer, Solver, SolverError};
use crate::vc::{Generated, Kind, Obligation, Ty};
use idyllic_typecheck::core::Place;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

/// What became of an obligation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Proved,
    /// refuted: what the function's unknowns were (by the names the
    /// program has for them), where it fails
    Failed(Vec<(String, String)>),
    Unknown(String),
}

/// An obligation, and what became of it.
#[derive(Clone, Debug)]
pub struct Checked {
    pub obligation: Obligation,
    pub status: Status,
}

/// What a function was found to assume on entry: each as it reads.
#[derive(Clone, Debug)]
pub struct Assumed {
    pub function: String,
    pub facts: Vec<String>,
}

/// Everything checked.
#[derive(Clone, Debug)]
pub struct Report {
    pub assumed: Vec<Assumed>,
    pub checked: Vec<Checked>,
    pub notes: Vec<String>,
}

impl Report {
    pub fn count(&self, f: impl Fn(&Status) -> bool) -> usize {
        self.checked.iter().filter(|c| f(&c.status)).count()
    }
}

/// A candidate fact about a function's parameters, as a term over them,
/// and as it reads.
#[derive(Clone, Debug)]
struct Candidate {
    term: Term,
    text: String,
}

/// Check what was generated with `solver`, each query allowed `limit`.
pub fn check(g: &Generated, solver: &Solver, limit: Duration) -> Result<Report, SolverError> {
    let assumed = infer(g, solver, limit)?;
    let mut checked = Vec::new();
    for o in &g.obligations {
        let mut facts: Vec<Term> = assumed[o.at].iter().map(|c| c.term.clone()).collect();
        facts.extend(o.path.iter().cloned());
        facts.push(Term::not(o.goal.clone()));
        let status = match solver.run(&Script::satisfiable(&facts), limit)? {
            Answer::Unsat => Status::Proved,
            Answer::Sat(m) => Status::Failed(counterexample(g, o, &facts, &m)),
            Answer::Unknown(why) => Status::Unknown(why),
        };
        checked.push(Checked { obligation: o.clone(), status });
    }
    let assumed = g
        .functions
        .iter()
        .zip(&assumed)
        .filter(|(_, a)| !a.is_empty())
        .map(|(f, a)| Assumed { function: f.name.clone(), facts: a.iter().map(|c| c.text.clone()).collect() })
        .collect();
    Ok(Report { assumed, checked, notes: g.notes.clone() })
}

/// The candidates for each function: for one no one else calls, bounds on
/// its parameters from the constants its calls give, and orders between
/// its parameters of one type.
fn candidates(g: &Generated) -> Vec<Vec<Candidate>> {
    g.functions
        .iter()
        .enumerate()
        .map(|(k, f)| {
            let mut out = Vec::new();
            if f.open {
                return out;
            }
            let params: Vec<_> = f.params.iter().flatten().filter(|p| matches!(p.ty, Ty::Num(_))).collect();
            for (at, p) in f.params.iter().enumerate() {
                let Some(p) = p else { continue };
                let Ty::Num(_) = p.ty else { continue };
                let Sort::BitVec(w) = p.ty.sort() else { continue };
                let signed = p.ty.signed();
                let key = |bits: u128| if signed { Value::signed(w, bits) } else { bits as i128 };
                let consts: Vec<u128> = g
                    .calls
                    .iter()
                    .filter(|c| c.callee == k)
                    .filter_map(|c| match c.args.get(at) {
                        Some(Some(Term::Bv { bits, .. })) => Some(*bits),
                        _ => None,
                    })
                    .collect();
                let name = p.name.clone().unwrap_or_else(|| p.smt.clone());
                let var = Term::var(p.smt.clone(), p.ty.sort());
                let shown = |bits: u128| key(bits).to_string();
                let (le, _) = if signed { (BvCmp::Sle, BvCmp::Slt) } else { (BvCmp::Ule, BvCmp::Ult) };
                // (the type's own least and greatest say nothing)
                let (least, greatest) = if signed { (1u128 << (w - 1), mask(w - 1)) } else { (0, mask(w)) };
                if let (Some(lo), Some(hi)) = (consts.iter().copied().min_by_key(|b| key(*b)), consts.iter().copied().max_by_key(|b| key(*b))) {
                    if lo != least {
                        out.push(Candidate { term: Term::bv_cmp(le, Term::bv(w, lo), var.clone()), text: format!("{name} >= {}", shown(lo)) });
                    }
                    if hi != greatest {
                        out.push(Candidate { term: Term::bv_cmp(le, var.clone(), Term::bv(w, hi)), text: format!("{name} <= {}", shown(hi)) });
                    }
                }
                for q in &params {
                    if q.smt == p.smt || q.ty != p.ty {
                        continue;
                    }
                    let qname = q.name.clone().unwrap_or_else(|| q.smt.clone());
                    out.push(Candidate {
                        term: Term::bv_cmp(le, var.clone(), Term::var(q.smt.clone(), q.ty.sort())),
                        text: format!("{name} <= {qname}"),
                    });
                }
            }
            out
        })
        .collect()
}

/// Houdini: the candidates every call establishes, assuming its caller's.
fn infer(g: &Generated, solver: &Solver, limit: Duration) -> Result<Vec<Vec<Candidate>>, SolverError> {
    let mut have = candidates(g);
    loop {
        let mut dropped = false;
        for call in &g.calls {
            let callee = &g.functions[call.callee];
            let subst: HashMap<String, Option<Term>> =
                callee.params.iter().zip(&call.args).filter_map(|(p, a)| p.as_ref().map(|p| (p.smt.clone(), a.clone()))).collect();
            let mut keep = Vec::new();
            for c in have[call.callee].clone() {
                let ok = match substitute(&c.term, &subst) {
                    None => false,
                    Some(at_call) => {
                        let mut facts: Vec<Term> = have[call.caller].iter().map(|c| c.term.clone()).collect();
                        facts.extend(call.path.iter().cloned());
                        facts.push(Term::not(at_call));
                        solver.run(&Script::satisfiable(&facts), limit)? == Answer::Unsat
                    }
                };
                if ok {
                    keep.push(c);
                } else {
                    dropped = true;
                }
            }
            have[call.callee] = keep;
        }
        if !dropped {
            return Ok(have);
        }
    }
}

/// `t` with each of `subst`'s constants replaced; `None` if one is to be
/// replaced by what the logic does not follow.
fn substitute(t: &Term, subst: &HashMap<String, Option<Term>>) -> Option<Term> {
    let go = |x: &Term| substitute(x, subst).map(Box::new);
    Some(match t {
        Term::Const(x, _) => match subst.get(x) {
            Some(Some(r)) => r.clone(),
            Some(None) => return None,
            None => t.clone(),
        },
        Term::True | Term::False | Term::Int(_) | Term::Bv { .. } => t.clone(),
        Term::Not(a) => Term::Not(go(a)?),
        Term::BvNot(a) => Term::BvNot(go(a)?),
        Term::BvNeg(a) => Term::BvNeg(go(a)?),
        Term::IntNeg(a) => Term::IntNeg(go(a)?),
        Term::Extract { hi, lo, of } => Term::Extract { hi: *hi, lo: *lo, of: go(of)? },
        Term::ZeroExtend(n, a) => Term::ZeroExtend(*n, go(a)?),
        Term::SignExtend(n, a) => Term::SignExtend(*n, go(a)?),
        Term::And(ts) => Term::And(ts.iter().map(|x| substitute(x, subst)).collect::<Option<_>>()?),
        Term::Or(ts) => Term::Or(ts.iter().map(|x| substitute(x, subst)).collect::<Option<_>>()?),
        Term::Implies(a, b) => Term::Implies(go(a)?, go(b)?),
        Term::Eq(a, b) => Term::Eq(go(a)?, go(b)?),
        Term::Ite(c, a, b) => Term::Ite(go(c)?, go(a)?, go(b)?),
        Term::BvBin(op, a, b) => Term::BvBin(*op, go(a)?, go(b)?),
        Term::BvCmp(op, a, b) => Term::BvCmp(*op, go(a)?, go(b)?),
        Term::IntBin(op, a, b) => Term::IntBin(*op, go(a)?, go(b)?),
        Term::IntCmp(op, a, b) => Term::IntCmp(*op, go(a)?, go(b)?),
    })
}

/// The unknowns a failed obligation's facts mention that the program names,
/// parameters first, with the values the model gives them.
fn counterexample(g: &Generated, o: &Obligation, facts: &[Term], m: &Model) -> Vec<(String, String)> {
    let mut consts = Vec::new();
    for f in facts {
        f.constants(&mut consts);
    }
    // the function's parameters, in order, then what else has a name
    let mut shown = Vec::new();
    for p in g.functions[o.at].params.iter().flatten() {
        if consts.iter().any(|(x, _)| *x == p.smt) {
            shown.push(p.clone());
        }
    }
    for (x, _) in &consts {
        if let Some(u) = g.unknowns.get(x) {
            if !u.param && u.name.is_some() {
                shown.push(u.clone());
            }
        }
    }
    shown
        .into_iter()
        .filter_map(|u| {
            let v = m.get(&u.smt)?;
            Some((u.name.clone().unwrap_or(u.smt.clone()), show(v, u.ty)))
        })
        .collect()
}

fn show(v: &Value, ty: Ty) -> String {
    match (v, ty) {
        (Value::Bv { width, bits }, ty) if ty.signed() => Value::signed(*width, *bits).to_string(),
        (v, _) => v.to_string(),
    }
}

/// Where a place is, as `file:line:column`, and the text written there (its
/// first line), read from the file.
pub fn locate(place: &Rc<Place>, files: &mut HashMap<String, Option<String>>) -> (String, String) {
    let text = files.entry(place.file.path.clone()).or_insert_with(|| std::fs::read_to_string(&place.file.path).ok());
    let Some(text) = text else { return (format!("{}:@{}", place.file.name, place.start), String::new()) };
    let start = (place.start as usize).min(text.len());
    let end = (place.end as usize).min(text.len()).max(start);
    let before = &text[..start];
    let line = before.matches('\n').count() + 1;
    let col = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
    let what = text[start..end].lines().next().unwrap_or("").trim();
    let what = if what.chars().count() > 60 { format!("{}..", what.chars().take(58).collect::<String>()) } else { what.to_string() };
    (format!("{}:{line}:{col}", place.file.name), what)
}

/// The report, as `idyllic --verify` prints it.
pub fn render(r: &Report) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    let mut files = HashMap::new();
    for a in &r.assumed {
        let _ = writeln!(out, "{} assumes, as every call of it establishes: {}", a.function, a.facts.join(", "));
    }
    if !r.assumed.is_empty() {
        out.push('\n');
    }
    let mut order: Vec<&Checked> = r.checked.iter().collect();
    order.sort_by_key(|c| c.obligation.place.as_ref().map(|p| (p.file.name.clone(), p.start)));
    for c in order {
        let o = &c.obligation;
        let (at, what) = match &o.place {
            Some(p) => locate(p, &mut files),
            None => ("(no place)".into(), String::new()),
        };
        let status = match &c.status {
            Status::Proved => "proved".to_string(),
            Status::Failed(cx) if cx.is_empty() => "FAILED".to_string(),
            Status::Failed(cx) => {
                format!("FAILED, as when {}", cx.iter().map(|(x, v)| format!("{x} = {v}")).collect::<Vec<_>>().join(", "))
            }
            Status::Unknown(why) => format!("unknown ({why})"),
        };
        let what = if what.is_empty() { String::new() } else { format!(": {what}") };
        let _ = writeln!(out, "{at}: {}: {}{what}: {status}", o.function, o.kind.describe());
    }
    let (p, f, u) = (r.count(|s| *s == Status::Proved), r.count(|s| matches!(s, Status::Failed(_))), r.count(|s| matches!(s, Status::Unknown(_))));
    let _ = writeln!(out, "\n{} obligations: {p} proved, {f} failed, {u} unknown", r.checked.len());
    for n in &r.notes {
        let _ = writeln!(out, "note: {n}");
    }
    out
}

/// Whether the kind is of bounds.
pub fn is_bounds(k: &Kind) -> bool {
    matches!(k, Kind::Bounds(_))
}
