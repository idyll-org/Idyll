//! Named holes, `?name` (phase 6 of the roadmap): a goal left for later, as
//! Idris and Agda have them. It is checked as whatever is wanted where it
//! is, and reported with its type and the variables of its definition: as
//! an error, so that nothing is built with one (a goal in an erased proof is
//! never reached, and a program built with it would run on a false proof),
//! but in the REPL and a notebook, which keep it, as a warning, to work on.
//! There, a goal reached stops the program.

use idyllic::pipeline::{self, Evaluation, Mode, Options, PackageSource, Session};
use idyllic_diagnostics::{OutputStyle, Severity};

const OPTIONS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

fn run(src: &str) -> pipeline::Output {
    pipeline::run(src, &OPTIONS)
}

/// The goals a program's check reports: each its label, and what its help
/// says is in scope.
fn goals(out: &pipeline::Output) -> Vec<(String, Vec<String>)> {
    out.diagnostics
        .iter()
        .filter(|d| d.message.starts_with("goal ?"))
        .map(|d| (d.labels.first().map(|l| l.message.clone()).unwrap_or_default(), d.help.clone()))
        .collect()
}

#[test]
fn a_goal_is_an_error_with_its_type_and_context() {
    let out = run("double : Int -> Int\ndouble n = ?twice\n\nfst : Int\nfst = 1\n");
    let found = goals(&out);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "?twice : Int");
    assert!(found[0].1.iter().any(|h| h.contains("n : Int")), "{:?}", found[0].1);
    let goal = out.diagnostics.iter().find(|d| d.message == "goal ?twice").expect("the goal");
    assert_eq!(goal.severity, Severity::Error);
}

#[test]
fn a_goal_takes_the_type_wanted_where_it_is() {
    let out = run("pick : Bool -> String\npick b = if b then \"yes\" else ?no\n");
    assert_eq!(goals(&out)[0].0, "?no : String");
}

/// A goal standing for an erased proof is never reached: a program built
/// with one would run on whatever the false proof let it (here, call the
/// number 12345 as a function). It is not built (TC2-02).
#[test]
fn a_program_with_a_goal_for_a_proof_is_not_run() {
    let src = "data Void\n\nlemma : () -> Void\nlemma u = ?hole\n\n\
               absurd : {a : Type} -> Void -> a\nabsurd v impossible\n\n\
               data TEq : Type -> Type -> Type where\n  TRefl : TEq a a\n\n\
               coerce : {a : Type} -> {b : Type} -> (p : [0] TEq a b) -> a -> b\ncoerce TEq.TRefl x = x\n\n\
               (coerce (absurd (lemma ())) 12345 : Int -> Int) 1\n";
    let out = run(src);
    assert!(out.has_errors(), "{:#?}", out.diagnostics);
    assert_eq!(goals(&out).len(), 1, "{:#?}", out.diagnostics);
    assert_eq!(out.evaluation, None);
}

/// Nor is a package with one, as a dependency or not.
#[test]
fn a_package_with_a_goal_does_not_compile() {
    let lib = PackageSource::single("Lib", "Lib.idl", "@pub\nlemma : Int -> Int\nlemma n = ?todo\n");
    let out = pipeline::compile_package(&lib, &OPTIONS);
    assert!(out.has_errors(), "{:#?}", out.diagnostics);
    assert!(out.checked.and_then(|c| c.compiled).is_none());
}

#[test]
fn a_goals_context_is_its_definitions_own_variables() {
    let out = run("f : (a : Int) -> (b : Bool) -> Int\nf a b = let c = a + 1 in ?here\n");
    let help = goals(&out)[0].1.join("\n");
    for x in ["a : Int", "b : Bool", "c : Int"] {
        assert!(help.contains(x), "{x} in {help}");
    }
    // nothing of the prelude's
    assert!(!help.contains("putStrLn"), "{help}");
}

/// The REPL keeps a definition with a goal, said as a warning, to be worked
/// on (`:goals`, `:prove`): what never reaches it runs, and what does stops.
#[test]
fn in_the_repl_a_goal_is_a_warning_and_kept() {
    let mut s = Session::default();
    let out = s.enter_in("pick : (b : Bool) -> (x : Int) -> Int\npick b x = if b then x else ?other\n", &OPTIONS, Mode::Lower).output;
    assert!(!out.has_errors(), "{:#?}", out.diagnostics);
    assert!(out.diagnostics.iter().any(|d| d.message == "goal ?other" && d.severity == Severity::Warning), "{:#?}", out.diagnostics);
    assert_eq!(s.goals().len(), 1);
    let ran = s.enter("pick True 3", &OPTIONS).output;
    assert!(matches!(ran.evaluation, Some(Evaluation::Value(ref v)) if v == "3"), "{:?}", ran.evaluation);
    let reached = s.enter("pick False 3", &OPTIONS).output;
    assert!(matches!(reached.evaluation, Some(Evaluation::Exited(1))), "{:?}", reached.evaluation);
    // and outside the REPL, the same is an error still
    assert!(run("x : Int\nx = ?later\n").has_errors());
}
