//! The REPL's session: every entry a package of its own, compiled against
//! the entries kept before it, which a `use` brings into scope.

use idyllic::pipeline::{Evaluation, Mode, Options, Output, Session};
use idyllic_diagnostics::OutputStyle;

const OPTS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

fn errors(out: &Output) -> String {
    out.diagnostics.iter().map(|d| d.message.clone()).collect::<Vec<_>>().join("; ")
}

/// The type of an expression, checked only.
fn type_of(session: &mut Session, expr: &str) -> String {
    let out = session.enter_in(expr, &OPTS, Mode::Check).output;
    assert!(!out.has_errors(), "{expr}: {}", errors(&out));
    out.body_type.unwrap_or_else(|| panic!("{expr} has no type"))
}

/// Declarations, which must check: what they define.
fn define(session: &mut Session, decls: &str) -> Vec<(String, String)> {
    let out = session.enter_in(decls, &OPTS, Mode::Lower).output;
    assert!(!out.has_errors(), "{decls}: {}", errors(&out));
    out.decls
}

fn names(decls: Vec<(String, String)>) -> Vec<String> {
    decls.into_iter().map(|(x, _)| x).collect()
}

#[test]
fn an_entry_uses_what_was_defined_before_it() {
    let mut s = Session::default();
    assert_eq!(names(define(&mut s, "double : Int -> Int\ndouble n = n * 2")), ["double"]);
    assert_eq!(names(define(&mut s, "quad n = double (double n)")), ["quad"]);
    assert_eq!(type_of(&mut s, "quad 3"), "Int");
    assert_eq!(s.entries().len(), 2);
}

#[test]
fn an_entry_is_compiled_on_its_own() {
    // what came before is a package it depends on, not text it is checked
    // after again
    let mut s = Session::default();
    define(&mut s, "earlierThing = 41");
    let out = s.enter_in("earlierThing + 1", &OPTS, Mode::Check).output;
    assert!(!out.has_errors(), "{}", errors(&out));
    let texts: String = out.sources.files().iter().map(|f| f.text.clone()).collect();
    assert!(!texts.contains("earlierThing = 41"), "{texts}");
}

#[test]
fn a_definition_entered_again_replaces_the_earlier() {
    let mut s = Session::default();
    define(&mut s, "x = 1");
    define(&mut s, "useX = x + 1");
    define(&mut s, "x = \"one\"");
    assert_eq!(type_of(&mut s, "x"), "String");
    // what was defined with the earlier one keeps it
    assert_eq!(type_of(&mut s, "useX"), "Int");
    // (a definition's own name, in it, is itself, as in a file)
    let out = s.enter_in("useX = useX * 10", &OPTS, Mode::Lower).output;
    assert!(errors(&out).contains("recursive"), "{}", errors(&out));
    let own = names(s.own());
    assert_eq!(own, ["useX", "x"]);
}

#[test]
fn a_type_its_constructors_and_a_use_of_them_carry_on() {
    let mut s = Session::default();
    define(&mut s, "data Shape = Circle Int | Square Int");
    assert_eq!(type_of(&mut s, "Shape.Circle 2"), "Shape");
    define(&mut s, "use Shape.*");
    assert_eq!(type_of(&mut s, "Square 3"), "Shape");
    define(&mut s, "area : Shape -> Int\narea (Circle r) = 3 * r * r\narea (Square w) = w * w");
    assert_eq!(type_of(&mut s, "area (Circle 2)"), "Int");
}

#[test]
fn an_operator_and_its_fixity_carry_on() {
    let mut s = Session::default();
    define(&mut s, "infixl 6 +++\n(+++) : Int -> Int -> Int\na +++ b = a + b");
    assert_eq!(type_of(&mut s, "1 +++ 2 * 3"), "Int");
    // replaced, it is the new one
    define(&mut s, "(+++) : String -> String -> String\na +++ b = a ++ b");
    assert_eq!(type_of(&mut s, "\"a\" +++ \"b\""), "String");
}

#[test]
fn linear_said_once_holds_for_what_follows() {
    let mut s = Session::default();
    define(&mut s, "@linear\ndata Nat = Z | S Nat");
    define(&mut s, "use Nat.*");
    let out = s.enter_in("isZero : Nat -> Bool\nisZero Z = True\nisZero (S n) = False", &OPTS, Mode::Lower).output;
    assert!(errors(&out).contains("usage mismatch"), "{}", errors(&out));
}

#[test]
fn an_entry_with_errors_is_not_kept_and_reset_forgets_everything() {
    let mut s = Session::default();
    define(&mut s, "x = 1");
    let out = s.enter_in("y = nope", &OPTS, Mode::Lower).output;
    assert!(out.has_errors());
    // an expression is not kept either
    s.enter_in("x + 1", &OPTS, Mode::Check);
    assert_eq!(s.entries(), ["x = 1"]);
    s.reset();
    assert!(s.entries().is_empty());
    assert!(s.enter_in("x", &OPTS, Mode::Check).output.has_errors());
}

#[test]
fn what_is_in_scope_is_what_the_finder_lists() {
    let mut s = Session::default();
    define(&mut s, "double n = n * 2");
    define(&mut s, "double s = s ++ s");
    let checked = s.check(&OPTS);
    let doubles: Vec<_> = checked.declarations.iter().filter(|d| d.name == "double").collect();
    assert_eq!(doubles.len(), 1, "{:?}", doubles.iter().map(|d| &d.shown).collect::<Vec<_>>());
    assert!(doubles[0].shown.contains("String"), "{}", doubles[0].shown);
    assert!(doubles[0].package.is_none());
    // the prelude's are there too
    assert!(checked.declarations.iter().any(|d| d.prelude));
}

#[test]
fn goals_left_in_a_definition_are_kept() {
    let mut s = Session::default();
    let out = s.enter_in("half : Int -> Int\nhalf n = ?todo", &OPTS, Mode::Lower).output;
    assert!(!out.has_errors(), "{}", errors(&out));
    assert_eq!(s.goals().len(), 1);
}

/// Runs on Glade, as an entry does: needs `glade`.
#[test]
fn a_replaced_definition_runs_as_replaced() {
    let mut s = Session::default();
    s.enter("double n = n * 2", &OPTS);
    s.enter("double n = n * 3", &OPTS);
    let out = s.enter("double 4", &OPTS).output;
    assert!(matches!(&out.evaluation, Some(Evaluation::Value(v)) if v == "12"), "{:?} {}", out.evaluation, errors(&out));
}

#[test]
fn an_instance_may_be_given_at_the_prompt_of_a_trait_given_earlier() {
    let mut s = Session::default();
    define(&mut s, "trait Measure a where\n  measure : a -> Int");
    define(&mut s, "instance Measure Int where\n  measure n = n");
    assert_eq!(type_of(&mut s, "measure 3"), "Int");
}

#[test]
fn a_derive_entered_is_used_by_the_entries_after_it() {
    let mut s = Session::default();
    define(&mut s, "use Std.Elab (Data, Decl, Elab)");
    define(&mut s, "@derive_macro(Named)\nnamed : Data -> List Decl ! Elab\nnamed d = Std.Elab.Decl.Source (\"nameOf\" ++ Std.Elab.dataName d ++ \" = 7\") :: Nil");
    define(&mut s, "@derive(Named)\ndata Shape = Dot");
    assert_eq!(type_of(&mut s, "nameOfShape"), "Int");
    // a type of its name entered before it is still there after it
    let mut t = Session::default();
    define(&mut t, "data Named = Is Int");
    define(&mut t, "@derive_macro(Named)\nnamed : Std.Elab.Data -> List Std.Elab.Decl ! Std.Elab.Elab\nnamed d = Nil");
    assert_eq!(type_of(&mut t, "Named.Is 1"), "Named");
    // and one of another package's
    define(&mut s, "use Std.Macro (Reflect)");
    define(&mut s, "@derive(Reflect)\ndata Size = Small | Large");
    assert_eq!(type_of(&mut s, "Std.Macro.datumOf Size.Small"), "Datum");
}
