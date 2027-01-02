//! The SMT-LIB writer and the solver runner, on obligations written by
//! hand. What needs a solver is skipped where there is none (`z3`, `cvc5`,
//! or what `IDYLL_SOLVER` names), as the extraction's tests are without cc.

use idyllic_verify::smt::{BvCmp, BvOp, Command, IntCmp, IntOp, Script, Sort, Term, Value};
use idyllic_verify::solver::{parse_answer, Answer, Solver};
use std::time::Duration;

fn solver() -> Option<Solver> {
    let s = Solver::find();
    if s.is_none() {
        eprintln!("no SMT solver (z3, cvc5, or IDYLL_SOLVER) to run: skipped");
    }
    s
}

fn u32v(x: &str) -> Term {
    Term::var(x, Sort::BitVec(32))
}

fn lit(n: u128) -> Term {
    Term::bv(32, n)
}

const LIMIT: Duration = Duration::from_secs(10);

#[test]
fn terms_are_written_as_smt_lib() {
    let t = Term::and(vec![
        Term::bv_cmp(BvCmp::Ult, u32v("i"), u32v("len")),
        Term::not(Term::eq(Term::bv_bin(BvOp::Add, u32v("i"), lit(1)), lit(0))),
    ]);
    assert_eq!(t.to_string(), "(and (bvult i len) (not (= (bvadd i #x00000001) #x00000000)))");
    assert_eq!(Term::bv(3, 5).to_string(), "#b101");
    assert_eq!(Term::extract(7, 0, u32v("x")).to_string(), "((_ extract 7 0) x)");
    assert_eq!(Term::zext(32, u32v("x")).to_string(), "((_ zero_extend 32) x)");
    assert_eq!(Term::Int(-3).to_string(), "(- 3)");
    assert_eq!(Term::var("a b", Sort::Int).to_string(), "|a b|");
    assert_eq!(Sort::BitVec(8).to_string(), "(_ BitVec 8)");
}

#[test]
fn a_script_declares_what_it_uses_and_picks_its_logic() {
    let bv = Script::satisfiable(&[Term::bv_cmp(BvCmp::Ult, u32v("i"), lit(4))]);
    let text = bv.to_string();
    assert!(text.contains("(set-logic QF_BV)"), "{text}");
    assert!(text.contains("(declare-const i (_ BitVec 32))"), "{text}");
    assert!(text.ends_with("(check-sat)\n(get-model)\n(exit)\n"), "{text}");
    bv.check().expect("well sorted");
    let lia = Script::satisfiable(&[Term::int_cmp(IntCmp::Lt, Term::var("n", Sort::Int), Term::Int(3))]);
    assert!(lia.to_string().contains("(set-logic QF_LIA)"));
    lia.check().expect("well sorted");
}

#[test]
fn ill_sorted_terms_are_refused() {
    let mixed = Term::bv_bin(BvOp::Add, u32v("x"), Term::var("y", Sort::BitVec(8)));
    assert!(mixed.sort().unwrap_err().contains("one width"));
    let nonlinear = Term::int_bin(IntOp::Mul, Term::var("a", Sort::Int), Term::var("b", Sort::Int));
    assert!(nonlinear.sort().unwrap_err().contains("linear"));
    assert!(Term::extract(40, 0, u32v("x")).sort().is_err());
    let undeclared = Script { commands: vec![Command::Assert(Term::eq(u32v("x"), lit(1)))] };
    assert!(undeclared.check().unwrap_err().contains("not declared"));
    let not_bool = Script { commands: vec![Command::Declare("x".into(), Sort::BitVec(32)), Command::Assert(u32v("x"))] };
    assert!(not_bool.check().is_err());
}

#[test]
fn answers_are_read_as_each_solver_writes_them() {
    // Z3 4.8.12's model, and later Z3's and cvc5's
    let old = "sat\n(model \n  (define-fun i () (_ BitVec 32)\n    #x00000004)\n  (define-fun ok () Bool\n    false)\n)\n";
    let new = "sat\n(\n  (define-fun i () (_ BitVec 32) (_ bv4 32))\n  (define-fun |n m| () Int (- 7))\n)\n";
    let Answer::Sat(m) = parse_answer(old).expect("read") else { panic!() };
    assert_eq!(m["i"], Value::Bv { width: 32, bits: 4 });
    assert_eq!(m["ok"], Value::Bool(false));
    let Answer::Sat(m) = parse_answer(new).expect("read") else { panic!() };
    assert_eq!(m["i"], Value::Bv { width: 32, bits: 4 });
    assert_eq!(m["n m"], Value::Int(-7));
    assert_eq!(parse_answer("unsat\n(error \"line 5 column 10: model is not available\")\n"), Ok(Answer::Unsat));
    assert!(matches!(parse_answer("unknown\n"), Ok(Answer::Unknown(_))));
    assert!(parse_answer("(error \"line 1: unknown constant x\")\n").unwrap_err().contains("unknown constant"));
    assert!(parse_answer("").is_err());
    assert_eq!(Value::signed(8, 0xff), -1);
}

/// `i < len` proves `i < len` and `i + 1` does not wrap; `len - 1 - i` is in
/// bounds below `len` only where `i < len`.
#[test]
fn obligations_are_proved_or_refuted() {
    let Some(z) = solver() else { return };
    let (i, len) = (u32v("i"), u32v("len"));
    let lt = |a: Term, b: Term| Term::bv_cmp(BvCmp::Ult, a, b);
    let sub = |a: Term, b: Term| Term::bv_bin(BvOp::Sub, a, b);
    // i < len, and not (len - 1 - i < len): none such
    let proved = Script::satisfiable(&[lt(i.clone(), len.clone()), Term::not(lt(sub(sub(len.clone(), lit(1)), i.clone()), len.clone()))]);
    assert_eq!(z.run(&proved, LIMIT), Ok(Answer::Unsat));
    // without the guard there is one: a counterexample
    let refuted = Script::satisfiable(&[Term::not(lt(sub(sub(len.clone(), lit(1)), i.clone()), len.clone()))]);
    let Ok(Answer::Sat(m)) = z.run(&refuted, LIMIT) else { panic!("a model") };
    let get = |x: &str| match m[x] {
        Value::Bv { bits, .. } => bits,
        ref v => panic!("{v:?}"),
    };
    assert!(get("len").wrapping_sub(1).wrapping_sub(get("i")) & 0xffff_ffff >= get("len"), "{m:?}");
    // linear integer arithmetic, too
    let n = Term::var("n", Sort::Int);
    let lia = Script::satisfiable(&[
        Term::int_cmp(IntCmp::Le, Term::Int(0), n.clone()),
        Term::int_cmp(IntCmp::Lt, Term::int_bin(IntOp::Add, n.clone(), Term::Int(1)), Term::Int(1)),
    ]);
    assert_eq!(z.run(&lia, LIMIT), Ok(Answer::Unsat));
}

#[test]
fn a_solver_that_is_not_there_or_errs_says_so() {
    assert!(Solver::named("/nonexistent/z3").is_none());
    let Some(z) = solver() else { return };
    // an assertion of a constant never declared: the solver's error, kept
    let bad = Script { commands: vec![Command::Assert(Term::eq(u32v("x"), lit(1))), Command::CheckSat] };
    let why = z.run(&bad, LIMIT).expect_err("an error");
    assert!(why.0.contains("error"), "{why}");
}

#[test]
fn a_solver_past_its_time_is_stopped() {
    let Some(z) = solver() else { return };
    // x * y == 2^32 + 1 over 64 bits, factored: hard enough not to answer in a millisecond
    let (x, y) = (Term::var("x", Sort::BitVec(64)), Term::var("y", Sort::BitVec(64)));
    let one = Term::bv(64, 1);
    let hard = Script::satisfiable(&[
        Term::eq(Term::bv_bin(BvOp::Mul, x.clone(), y.clone()), Term::bv(64, 0x9e37_79b9_7f4a_7c15)),
        Term::bv_cmp(BvCmp::Ult, one.clone(), x.clone()),
        Term::bv_cmp(BvCmp::Ult, one, y.clone()),
        Term::bv_cmp(BvCmp::Ult, x, Term::bv(64, 1 << 32)),
        Term::bv_cmp(BvCmp::Ult, y, Term::bv(64, 1 << 32)),
    ]);
    let started = std::time::Instant::now();
    let r = z.run(&hard, Duration::from_millis(1)).expect("an answer");
    assert!(started.elapsed() < Duration::from_secs(5), "took {:?}", started.elapsed());
    // (whatever it came to in that time; `unknown` unless it was quick)
    let _ = r;
}
