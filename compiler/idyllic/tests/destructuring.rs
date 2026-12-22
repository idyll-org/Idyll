//! Patterns bound by `let`, by a `where` clause and by a lambda: `let (a, b)
//! = e in ..`, `\(x, _) y -> ..`, `\Point { x, y } -> ..`. Each is a `case`
//! on what is bound, which the checker takes apart as any other: a tuple's
//! or a record's type is worked out from the pattern where nothing else says
//! it, a pattern that can fail to match is refused as a `case` that does not
//! cover every value is, and the parts are graded as a `case`'s are.

use idyllic::pipeline::{self, Evaluation, Options};
use idyllic_diagnostics::OutputStyle;

fn run(src: &str) -> pipeline::Output {
    pipeline::run(src, &Options { debug: false, style: OutputStyle::PLAIN, live: false })
}

fn diags(out: &pipeline::Output) -> Vec<String> {
    out.diagnostics
        .iter()
        .map(|d| match d.labels.first() {
            Some(l) => format!("{}: {}", d.message, l.message),
            None => d.message.clone(),
        })
        .collect()
}

/// `value : type`, as the REPL prints it.
fn result(src: &str) -> String {
    let out = run(src);
    assert!(out.diagnostics.is_empty(), "{src}\nunexpected diagnostics: {:#?}", diags(&out));
    match (&out.evaluation, &out.body_type) {
        (Some(Evaluation::Value(v)), Some(ty)) => format!("{v} : {ty}"),
        other => panic!("{src}\nexpected a value, got {other:?}"),
    }
}

/// The type, where nothing is to be run.
fn typed(src: &str) -> String {
    let out = run(src);
    assert!(out.diagnostics.is_empty(), "{src}\nunexpected diagnostics: {:#?}", diags(&out));
    out.body_type.unwrap_or_default()
}

fn rejects(src: &str, expected: &[&str]) {
    assert_eq!(diags(&run(src)), expected, "{src}");
}

const LISTS: &str = "map : (a -> b) -> List a -> List b\nmap f Nil = Nil\nmap f (x :: xs) = f x :: map f xs\n\n\
                     foldl : (b -> a -> b) -> b -> List a -> b\nfoldl f z Nil = z\nfoldl f z (x :: xs) = foldl f (f z x) xs\n\n";

// ---------------------------------------------------------------------------
// `let`
// ---------------------------------------------------------------------------

#[test]
fn a_let_takes_a_tuple_apart() {
    assert_eq!(result("let (a, b) = (1, 2) in a + b\n"), "3 : Int");
    assert_eq!(result("let ((a, b), c) = ((1, 2), 30) in a + b + c\n"), "33 : Int");
    assert_eq!(result("let (a, (b, c)) = (1, (\"x\", 3)) in a + c\n"), "4 : Int");
    assert_eq!(result("let (_, b) = (1, \"b\") in b\n"), "\"b\" : String");
    // with the type of what is bound
    assert_eq!(result("let (a, b) : (Int, Int) = (5, 6) in a - b\n"), "-1 : Int");
}

#[test]
fn a_pattern_line_splits_its_block() {
    // the lines after it see what it binds, and it sees the lines before it
    let src = "let\n  x = 10\n  (a, b) = (x, 2)\n  y = a * b\n  (c, d) = (y, a)\nin c + d + x\n";
    assert_eq!(result(src), "40 : Int");
    // but the lines before it do not: a `case` is no recursive group
    rejects(
        "let\n  y = a\n  (a, b) = (1, 2)\nin y\n",
        &["name not in scope: a: used here", "unsolved metavariable: could not infer the type of this case"],
    );
    // on one line, with braces
    assert_eq!(result("let { (a, b) = (3, 4); c = a * b } in c\n"), "12 : Int");
}

#[test]
fn a_where_clause_takes_a_tuple_apart() {
    let src = "area : (Int, Int) -> Int\narea p = w * h where\n  (w, h) = p\n\n\
               sign : (Int, Int) -> String\nsign p\n  | a > b = \"down\"\n  | True = \"up\"\n  where (a, b) = p\n\n\
               (area (6, 7), sign (1, 2))\n";
    assert_eq!(result(src), "(42, \"up\") : (Int, String)");
}

#[test]
fn a_let_takes_a_record_or_a_single_constructor_apart() {
    let src = "record Point = { x : Int, y : Int }\n\ndata Box a = Box a\n\n\
               let Point { x, y = b } = Point { x = 3, y = 4 } in let (Box v) = Box 5 in x * b + v\n";
    assert_eq!(result(src), "17 : Int");
}

#[test]
fn a_pattern_that_can_fail_is_refused_as_a_case_is() {
    rejects("let (Just x) = Just 3 in x\n", &["the patterns do not cover every case: missing: Nothing"]);
    rejects("(\\(Just x) -> x) (Just 3)\n", &["the patterns do not cover every case: missing: Nothing"]);
}

// ---------------------------------------------------------------------------
// Lambdas
// ---------------------------------------------------------------------------

#[test]
fn a_lambda_takes_a_tuple_apart() {
    assert_eq!(result("(\\(a, b) -> a + b) (3, 4)\n"), "7 : Int");
    assert_eq!(result("(\\(x, _) y -> x + y) (1, \"no\") 5\n"), "6 : Int");
    assert_eq!(result("(\\(a, (b, c)) d -> a + b + c + d) (1, (2, 3)) 4\n"), "10 : Int");
    // its parameter's type is worked out from the pattern
    assert_eq!(typed("\\(a, b) -> a + b + 1\n"), "(Int, Int) -> Int");
    assert_eq!(typed("\\(a, (b, c)) -> a + b + c + 1\n"), "(Int, Int, Int) -> Int");
}

#[test]
fn a_lambda_with_a_tuple_is_passed_where_its_type_is_not_known_yet() {
    // `map`'s `a` is worked out only from the list after the lambda
    assert_eq!(result(&format!("{LISTS}map (\\(a, b) -> a * b) ((1, 2) :: (3, 4) :: Nil)\n")), "2 :: 12 :: Nil : List Int");
    assert_eq!(result(&format!("{LISTS}foldl (\\acc (k, v) -> acc + k * v) 0 ((1, 2) :: (3, 4) :: Nil)\n")), "14 : Int");
}

#[test]
fn a_lambda_takes_a_record_apart() {
    let src = "record Point = { x : Int, y : Int }\n\n(\\Point { x, y = b } -> x * b) (Point { x = 3, y = 4 })\n";
    assert_eq!(result(src), "12 : Int");
}

#[test]
fn the_other_lambdas_are_as_they_were() {
    // a name in parentheses, annotated or not, and `()`, are binders still
    assert_eq!(result("(\\(x : Int) (y) () -> x + y) 1 2 ()\n"), "3 : Int");
}

// ---------------------------------------------------------------------------
// Grades
// ---------------------------------------------------------------------------

/// The type and the diagnostics of a program in a linear module.
fn linear(src: &str) -> (String, Vec<String>) {
    let out = run(&format!("@linear\n\n{src}\n"));
    (out.body_type.clone().unwrap_or_default(), diags(&out))
}

#[test]
fn a_pair_taken_apart_has_each_part_used_once() {
    assert_eq!(linear("(\\(a, b) -> (b, a)) : {x y : Type} -> (x, y) -> (y, x)").1, Vec::<String>::new());
    assert_eq!(linear("\\(p : (Int, Int)) -> let (a, b) = p in a + b").1, Vec::<String>::new());
    assert_eq!(linear("\\(p : (Int, Int)) -> let (a, b) = p in a + a + b").1, ["usage mismatch: a has grade 1, but is used 2 times"]);
    assert_eq!(linear("(\\(a, b) -> a) : {x y : Type} -> (x, y) -> x").1, ["usage mismatch: b has grade 1, but is used never"]);
}
