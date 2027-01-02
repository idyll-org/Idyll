//! Top-level declarations, Granule-style: a signature `f : a` and a defining
//! equation `f p1 p2 = e` with patterns; the variables of a signature's
//! implicit binders, `{a : Type} -> ..`, scope over the equation.

use idyllic_diagnostics::{OutputStyle, Severity};
use idyllic::pipeline::{self, Options};

struct Checked {
    /// `name : type` for each definition, in source order
    decls: Vec<String>,
    body: Option<String>,
    /// `headline: label`
    diags: Vec<String>,
}

const OPTS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

fn diags(out: &pipeline::Output) -> Vec<String> {
    out.diagnostics
        .iter()
        .map(|d| match d.labels.first() {
            Some(l) => format!("{}: {}", d.message, l.message),
            None => d.message.clone(),
        })
        .collect()
}

fn run(src: &str) -> Checked {
    let out = pipeline::run(src, &OPTS);
    let diags = diags(&out);
    Checked { decls: out.decls.iter().map(|(x, ty)| format!("{x} : {ty}")).collect(), body: out.body_type, diags }
}

fn ok(src: &str, decls: &[&str], body: Option<&str>) {
    let got = run(src);
    assert!(got.diags.is_empty(), "{src}\nunexpected diagnostics: {:#?}", got.diags);
    assert_eq!(got.decls, decls, "{src}");
    assert_eq!(got.body.as_deref(), body, "{src}");
}

fn rejects(src: &str, expected: &[&str]) {
    assert_eq!(run(src).diags, expected, "{src}");
}

// ---------------------------------------------------------------------------
// Signatures and equations
// ---------------------------------------------------------------------------

#[test]
fn a_signature_and_an_equation() {
    ok("id : {a : Type} -> a -> a\nid x = x\n", &["id : {a : Type} -> (_ : [1] a) -> a"], None);
}

#[test]
fn a_program_may_end_in_an_expression() {
    ok("id : {a : Type} -> a -> a\nid x = x\n\nid 3\n", &["id : {a : Type} -> (_ : [1] a) -> a"], Some("Int"));
}

#[test]
fn a_signature_is_optional_when_the_type_can_be_inferred() {
    ok("one = 1\nsucc (n : Int) = n + one\n", &["one : Int", "succ : (n : [1] Int) -> Int"], None);
    // and can be written inline, as in a `let`
    ok("one : Int = 1\n", &["one : Int"], None);
}

#[test]
fn a_signature_may_come_after_its_equation_or_far_from_it() {
    ok("f x = x\ng = f 1\nf : Int -> Int\n", &["f : (_ : [1] Int) -> Int", "g : Int"], None);
}

#[test]
fn a_signature_may_run_over_several_lines() {
    ok(
        "flip : {a b c : Type}\n    -> (a -> b -> c)\n    -> b -> a -> c\nflip f y x = f x y\n",
        &["flip : {a : Type} -> {b : Type} -> {c : Type} -> (_ : [1] a -> b -> c) -> b -> a -> c"],
        None,
    );
}

#[test]
fn comments_and_blank_lines_mean_nothing() {
    // a comment-only line used to glue the next declaration onto the last
    ok(
        "-- the identity\nid : {a : Type} -> a -> a\nid x = x   -- linear\n\n  -- indented comment\n   \none = id 1\n\n",
        &["id : {a : Type} -> (_ : [1] a) -> a", "one : Int"],
        None,
    );
    // and a blank line used to end a `let` block
    ok("let x = 1\n\n    -- two\n    y = 2\n in x + y\n", &["x : Int", "y : Int"], Some("Int"));
}

// ---------------------------------------------------------------------------
// Order and recursion
// ---------------------------------------------------------------------------

#[test]
fn definitions_may_be_used_before_they_are_made() {
    ok("two = one + one\none = 1\n", &["two : Int", "one : Int"], None);
}

#[test]
fn recursion_needs_a_signature() {
    ok("loop : Int -> Int ! Div\nloop n = loop (n + 1)\n", &["loop : (_ : [1] Int) -> Int ! Div"], None);
    // and a recursion that may not end says so
    rejects(
        "loop : Int -> Int\nloop n = loop (n + 1)\n",
        &["loop may not terminate: no argument gets smaller on every round of its recursion, so it has the effect Div"],
    );
    // just the one error: with no signature there is nothing to check the
    // body against, so it is not elaborated into a pile of unsolved metas
    rejects(
        "loop n = loop (n + 1)\n",
        &["the recursive binding loop needs a type signature: its type cannot be inferred from a recursive definition"],
    );
}

// A definition written with fewer parameters than the arrows before its
// `! Div` says what its signature says: a call of it may not end, and nothing
// need be said of it. It was said to be one that may not terminate.
#[test]
fn a_recursion_that_says_div_with_a_parameter_left_to_its_body() {
    ok(
        "loop : Int -> Int -> Int ! Div\nloop n acc = if n <= 0 then acc else step n acc\n\
         step : Int -> Int -> Int ! Div\nstep n = loop (n - 1)\n",
        &["loop : Int -> Int -> Int ! Div", "step : Int -> Int -> Int ! Div"],
        None,
    );
    // and one that does not say it still is
    rejects(
        "loop : Int -> Int -> Int\nloop n acc = step n acc\nstep : Int -> Int -> Int\nstep n = loop n\n",
        &[
            "loop may not terminate: no argument gets smaller on every round of its recursion, so it has the effect Div",
            "step may not terminate: no argument gets smaller on every round of its recursion, so it has the effect Div",
        ],
    );
}

// Nothing is said of whether a recursion found wrong ends.
#[test]
fn a_recursion_found_wrong_is_not_also_said_to_go_on() {
    rejects(
        "loop : Int -> Int\nloop n = loop (n + True)\n",
        &["type mismatch: expected Int, but this has type Bool"],
    );
}

#[test]
fn mutual_recursion() {
    ok(
        "ping : Int -> Int ! Div\nping n = pong (n + 1)\npong : Int -> Int ! Div\npong n = ping n\n",
        &["ping : Int -> Int ! Div", "pong : Int -> Int ! Div"],
        None,
    );
}

// ---------------------------------------------------------------------------
// Patterns
// ---------------------------------------------------------------------------

#[test]
fn equations_take_granules_unboxing_patterns() {
    ok(
        "drop : {a : Type} -> a [0] -> ()\ndrop [x] = ()\n\ncopy : Int [2] -> Int\ncopy [x] = x + x\n",
        &["drop : {a : Type} -> (_ : [1] a [0]) -> ()", "copy : (_ : [1] Int [2]) -> Int"],
        None,
    );
    rejects("copy : Int [2] -> Int\ncopy [x] = x\n", &["usage mismatch: x has grade 2, but is used once"]);
}

#[test]
fn equations_take_annotated_and_graded_patterns() {
    ok("dup (n : [2] Int) : Int = n + n\n", &["dup : (n : [2] Int) -> Int"], None);
    rejects("@linear\n\ndup (n : Int) : Int = n + n\n", &["usage mismatch: n has grade 1, but is used 2 times"]);
    // which is a linear module's default; elsewhere `n` may be used freely
    ok("dup (n : Int) : Int = n + n\n", &["dup : (n : Int) -> Int"], None);
}

// ---------------------------------------------------------------------------
// Implicit binders
// ---------------------------------------------------------------------------

#[test]
fn an_implicit_binder_is_an_ordinary_binder_in_braces() {
    // braces and parentheses mix in one telescope; several names share a pair
    // (quantifying over types puts it a universe up)
    ok("{a b : Type} {r : Grade} (f : a [r] -> b) -> a [r] -> b\n", &[], Some("Type 1"));
    ok(
        "@linear\n\n(\\f [x] -> f [x]) : {a b : Type} {r : Grade} (f : a [r] -> b) -> a [r] -> b\n",
        &[],
        Some("{a : Type} -> {b : Type} -> {r : Grade} -> (f : a [r] -> b) -> a [r] -> b"),
    );
    // erased unless it says otherwise, and then the grade is shown
    ok("{n : [1] Int} -> Int\n", &[], Some("Type"));
    ok("(\\(x : Int) -> x) : {n : [0..1] Int} -> Int -> Int\n", &[], Some("{n : [0..1] Int} -> Int -> Int"));
    ok("{a : (0, 2) Type} -> a -> a\n", &[], Some("Type 1"));
    rejects(
        "{a : (0, 1) Type} -> a -> a\n",
        &["usage mismatch: a has grade 1 in this type, but the type mentions it 2 times"],
    );
}

#[test]
fn forall_is_gone_and_is_just_a_name() {
    ok("let forall = 1 in forall + 1\n", &["forall : Int"], Some("Int"));
    assert!(run("forall {a : Type} . a -> a\n").diags[0].starts_with("parse error"));
}

#[test]
fn explicit_let_blocks_still_use_braces() {
    // `{` after `let` opens a block of declarations, not a binder
    ok("let { x = 1; y = 2 } in x + y\n", &["x : Int", "y : Int"], Some("Int"));
    // the `in` on a later line, as a long one is set out
    ok("f : Int -> Int\nf n =\n  let {\n    x : Int; x = n }\n  in x + 1\nf 3\n", &["f : (_ : [1] Int) -> Int"], Some("Int"));
    ok("let { id : {a : Type} -> a -> a; id x = x } in id 1\n", &["id : {a : Type} -> (_ : [1] a) -> a"], Some("Int"));
}

#[test]
fn quantified_variables_scope_over_the_equation() {
    ok("id : {a : Type} -> a -> a\nid x = (x : a)\n", &["id : {a : Type} -> (_ : [1] a) -> a"], None);
    // they are erased, so the equation cannot compute with them
    rejects(
        "ty : {a : Type} -> () [0] -> Type\nty [u] = a\n",
        &["usage mismatch: a has grade 0, but is used once"],
    );
    // and a pattern may shadow one
    ok("k : {a : Type} -> a -> a\nk a = a\n", &["k : {a : Type} -> (_ : [1] a) -> a"], None);
    // but only as a value: in a type, a type variable's name is the type
    // variable, as it is nowhere else a value could be
    ok(
        "firstOr : {m : Type} -> m -> Maybe m -> m\n\
         firstOr d x = case x of\n  Just m -> (\\(acc : m) -> acc) m\n  Nothing -> d\n\n\
         firstOr 0 (Just 4)\n",
        &["firstOr : {m : Type} -> (_ : [0..1] m) -> Maybe m -> m"],
        Some("Int"),
    );
    // the same of one the signature binds for you
    ok(
        "keep : m -> Maybe m -> m\nkeep d x = case x of\n  Just m -> (m : m)\n  Nothing -> d\n",
        &["keep : {m : Type} -> (_ : [0..1] m) -> (_ : [1] Maybe m) -> m"],
        None,
    );
}

#[test]
fn implicit_arguments_are_inferred_at_each_use() {
    let prelude = "id : {a : Type} -> a -> a\nid x = x\n\n";
    ok(&format!("{prelude}id (id True)\n"), &["id : {a : Type} -> (_ : [1] a) -> a"], Some("Bool"));
    // a bare name keeps its implicit binder
    ok(&format!("{prelude}id\n"), &["id : {a : Type} -> (_ : [1] a) -> a"], Some("{a : Type} -> (_ : [1] a) -> a"));
    // and instantiates where a particular type is wanted
    ok(&format!("{prelude}(id : Int -> Int)\n"), &["id : {a : Type} -> (_ : [1] a) -> a"], Some("Int -> Int"));
}

#[test]
fn a_polymorphic_argument_stays_polymorphic_when_nothing_says_otherwise() {
    // An implicit argument is not filled in while the expected type is still
    // unknown, so `(\x -> x) id` is `id` itself.
    let prelude = "id : {a : Type} -> a -> a\nid x = x\n\n";
    let id_ty = "{a : Type} -> (_ : [1] a) -> a";
    let sig = format!("id : {id_ty}");
    ok(&format!("{prelude}id id id 2\n"), &[&sig], Some("Int"));
    ok(&format!("{prelude}(\\x -> x) id\n"), &[&sig], Some(id_ty));
    // the result really is polymorphic: here it is used at two types
    ok(
        &format!("@linear\n\n{prelude}let [f] = ([id id] : ({{a : Type}} -> a -> a) [2]) in f (f True)\n"),
        // (in a linear module, a parameter that says no grade is linear:
        // nothing is worked out)
        &["id : {a : Type} -> a -> a"],
        Some("Bool"),
    );
    // and a known expected type still instantiates, as before
    ok(&format!("{prelude}(id id : Int -> Int)\n"), &[&sig], Some("Int -> Int"));
    // But `id id` cannot give the outer `id` the inner one whole: `a` would
    // be `{a : Type} -> a -> a`, which is in `Type 1`, not `Type`.  So the
    // inner one is instantiated, and nothing says at what.
    rejects(
        &format!("{prelude}id id\n"),
        &["unsolved metavariable: could not infer the implicit argument a"],
    );
}

#[test]
fn a_polymorphic_definition_can_be_passed_where_one_is_wanted() {
    ok(
        "id : {a : Type} -> a -> a\nid x = x\n\napply : ({a : Type} -> a -> a) -> Int\napply f = f 1\n\napply id\n",
        &["id : {a : Type} -> (_ : [1] a) -> a", "apply : (_ : [1] {a : Type} -> a -> a) -> Int"],
        Some("Int"),
    );
}

#[test]
fn an_implicit_argument_nothing_determines_is_reported() {
    rejects(
        "phantom : {a : Type} -> Int -> Int\nphantom n = n\n\nphantom 1\n",
        &["unsolved metavariable: could not infer the implicit argument a"],
    );
}

/// A variable a signature mentions without binding it is bound for it, and
/// if nothing says what its type is, that type is bound too, in front, as
/// `{a : Type}`: Agda and Idris generalise so. A type something does say
/// is as it was.
#[test]
fn a_variable_whose_type_nothing_says_is_generalised_over_one() {
    let eq = "data Eq : {a : Type} -> a -> a -> Type where\n  Refl : Eq x x\n\nuse Eq.*\n\n";
    ok(
        &format!("{eq}sym : Eq x y -> Eq y x\nsym Refl = Refl\n\nsym (Refl : Eq True True)\n"),
        &[
            "Eq : {a : Type} -> a -> a -> Type",
            "Eq.Refl : {a : Type} -> {x : a} -> Eq a x x",
            "sym : {a : Type} -> {x : a} -> {y : a} -> (_ : [1] Eq a x y) -> Eq a y x",
        ],
        Some("Eq Bool True True"),
    );
    // in a constructor's signature too
    ok(
        "data NonEmpty : {a : Type} -> List a -> Type where\n  IsNonEmpty : NonEmpty (x :: xs)\n\nuse NonEmpty.*\n\n\
         (IsNonEmpty : NonEmpty (True :: Nil))\n",
        &["NonEmpty : {a : Type} -> List a -> Type", "NonEmpty.IsNonEmpty : {a : Type} -> {x : a} -> {xs : List a} -> NonEmpty a (:: a x xs)"],
        Some("NonEmpty Bool (:: Bool True (Nil Bool))"),
    );
    // a name the signature has already is not the one it is given
    ok(
        &format!("{eq}g : Eq a b -> Int\ng Refl = 1\n"),
        &[
            "Eq : {a : Type} -> a -> a -> Type",
            "Eq.Refl : {a : Type} -> {x : a} -> Eq a x x",
            "g : {c : Type} -> {a : c} -> {b : c} -> (_ : [1] Eq c a b) -> Int",
        ],
        None,
    );
}

/// Inside another definition, a signature may wait for the rest of it to
/// say what a number is: then nothing is generalised. One that waits for
/// nothing is, as at the top level.
#[test]
fn a_local_signature_is_generalised_unless_it_is_waiting() {
    let ok_ = "data Ok : Bool -> Type where\n  Yes : Ok True\n\nuse Ok.*\n\n";
    ok(
        &format!("{ok_}g : Int -> Int\ng k =\n  let h : (p : [] Ok (n < 3)) -> Int\n      h p = k\n   in h {{2}} Yes\n\ng 4\n"),
        &["Ok : Bool -> Type", "Ok.Yes : Ok True", "g : (_ : [1] Int) -> Int"],
        Some("Int"),
    );
    let eq = "data Eq : {a : Type} -> a -> a -> Type where\n  Refl : Eq x x\n\nuse Eq.*\n\n";
    ok(
        &format!("{eq}turned : Eq True True\nturned =\n  let sym : Eq x y -> Eq y x\n      sym Refl = Refl\n   in sym Refl\n"),
        &["Eq : {a : Type} -> a -> a -> Type", "Eq.Refl : {a : Type} -> {x : a} -> Eq a x x", "turned : Eq Bool True True"],
        None,
    );
}

/// What a signature inside another definition says of a variable bound
/// outside it is the outer one's to say: its type is not the signature's to
/// bind, so it is worked out from the rest, as it would be without it.
#[test]
fn a_type_from_outside_a_signature_is_not_generalised() {
    let eq = "data Nat = Z | S Nat\nuse Nat.*\n\ndata Eq : {a : Type} -> a -> a -> Type where\n  Refl : Eq x x\n\nuse Eq.*\n\n";
    let inner = "\n  let g : Eq x y -> Int\n      g p = 1\n   in";
    // a proof of anything, if `x` could be of every type at once
    rejects(
        &format!("{eq}wrong : Eq Z (S Z)\nwrong = (\\x -> {inner} x) Z\n"),
        &["type mismatch: expected Eq Nat Z (S Z), but this has type Nat"],
    );
    rejects(&format!("{eq}conv : Int -> String\nconv n = (\\x -> {inner} x) n\n"), &["type mismatch: expected String, but this has type Int"]);
    let got = run(&format!("{eq}f = \\x -> {inner} x + 1\n\nf 2\n"));
    assert!(got.diags.is_empty(), "{:#?}", got.diags);
    assert_eq!(got.body.as_deref(), Some("Int"));
}

#[test]
fn an_implicit_argument_may_be_given_by_hand() {
    // `f {a}` gives the implicit argument the type binds next; what is not
    // given is worked out as ever
    let pair = "pair : {a b : Type} -> a -> b -> (a, b)\npair x y = (x, y)\n\n";
    ok(&format!("{pair}pair {{Int}} 1 True\n"), &["pair : {a : Type} -> {b : Type} -> (_ : [1] a) -> (_ : [1] b) -> (a, b)"], Some("(Int, Bool)"));
    ok(&format!("{pair}pair {{Int}} {{String}} 1 \"s\"\n"), &["pair : {a : Type} -> {b : Type} -> (_ : [1] a) -> (_ : [1] b) -> (a, b)"], Some("(Int, String)"));
    // and it is what the argument is checked against
    rejects(&format!("{pair}pair {{Int}} True 1\n"), &["type mismatch: expected Int, but this has type Bool"]);
    // which says what nothing else could
    let phantom = "phantom : {a : Type} -> Int -> Int\nphantom n = n\n\n";
    ok(&format!("{phantom}phantom {{Bool}} 1\n"), &["phantom : {a : Type} -> (_ : [1] Int) -> Int"], Some("Int"));
    // to something that takes none next, it is an error
    rejects(
        "f : Int -> Int\nf x = x\n\nf {Int} 3\n",
        &["no implicit argument is taken here: given by hand, but what it is given to has type (_ : [1] Int) -> Int"],
    );
}

#[test]
fn grade_polymorphic_declarations() {
    ok(
        "@linear\n\napp : {a b : Type} -> {r : Grade} -> (a [r] -> b) -> a [r] -> b\napp f [x] = f [x]\n\n\
         copy : Int [2] -> Int\ncopy [x] = x + x\n\napp copy [4]\n",
        &["app : {a : Type} -> {b : Type} -> {r : Grade} -> (a [r] -> b) -> a [r] -> b", "copy : Int [2] -> Int"],
        Some("Int"),
    );
}

// ---------------------------------------------------------------------------
// let blocks hold the same declarations
// ---------------------------------------------------------------------------

#[test]
fn a_let_block_is_a_block_of_declarations() {
    ok(
        "let id : {a : Type} -> a -> a\n    id x = x\n    n = id 2\n in id n\n",
        &["id : {a : Type} -> (_ : [1] a) -> a", "n : Int"],
        Some("Int"),
    );
    // nested, they are not the program's declarations
    ok("\\(u : Unit) -> let one : Int; one = 1 in u\n", &[], Some("(u : ()) -> ()"));
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

#[test]
fn a_signature_needs_a_definition() {
    rejects("f : Int -> Int\n", &["the signature for f has no definition: declared here, but never defined"]);
}

#[test]
fn duplicates_are_reported() {
    rejects("x = 1\nx = 2\n", &["duplicate binding of x: bound again here"]);
    rejects("x : Int\nx : Int\nx = 1\n", &["duplicate binding of x: bound again here"]);
    rejects("x : Int\nx = 1\nx : Int\n", &["duplicate binding of x: bound again here"]);
}

// A definition left in twice, an older one above a newer, each with its
// signature: two definitions, each checked against its own, and one error
// that says so, where the second starts. They were one definition, of the
// first's equations and then the second's, checked against the second's
// signature: equations with different numbers of arguments.
#[test]
fn a_signature_again_starts_another_definition() {
    let src = "f : Int -> Int\nf x = x\n\nf : Int -> Int -> Int\nf x y = x + y\n";
    let out = pipeline::run(src, &OPTS);
    assert_eq!(diags(&out), ["duplicate binding of f: bound again here"], "{src}");
    let labels: Vec<(usize, &str)> = out.diagnostics[0].labels.iter().map(|l| (l.span.start, l.message.as_str())).collect();
    let (first, again) = (src.find("f x =").unwrap(), src.find("f x y").unwrap());
    assert_eq!(labels, [(again, "bound again here"), (first, "first bound here")], "{src}");
    // the same of equations by matching
    rejects(
        "f : Int -> Int\nf 0 = 1\nf n = n\nf : Int -> Int -> Int\nf 0 m = m\nf n m = n\n",
        &["duplicate binding of f: bound again here"],
    );
    // a signature of another name between them does not end one
    ok("f : Int -> Int\nf 0 = 1\ng : Int\nf n = n\ng = 2\n", &["f : Int -> Int", "g : Int"], None);
    // and one after its only definition is its
    ok("f x = x + 1\nf : Int -> Int\n", &["f : (_ : [1] Int) -> Int"], None);
}

#[test]
fn an_expression_can_only_come_last() {
    let got = run("1 + 1\nx = 2\n");
    assert_eq!(got.diags, ["parse error: an expression can only come last in a program"]);
}

#[test]
fn a_definition_is_checked_against_its_signature() {
    rejects("n : Int\nn = True\n", &["type mismatch: expected Int, but this has type Bool"]);
}

// ---------------------------------------------------------------------------
// Natives and @terminating
// ---------------------------------------------------------------------------

#[test]
fn a_native_is_declared_with_its_type_and_must_be_one() {
    // a program declares none: what a native is, its type included, is
    // taken at its word, so one of a false type would prove anything
    rejects(
        "data Void\n\n@native\narrayLen : {a : Type} -> (xs : [0..1] Array a) -> Void\n\n1",
        &["@native is for Std: a native is whatever its declaration says it is, so a program declares none of its own: arrayLen as another type could prove anything"],
    );
    // Std does, and each declaration must be of a native, and of its shape
    let in_std = |src: &str, expected: &str| {
        let package = pipeline::PackageSource::single("Std", "Lib.idl", &format!("@native\nArray : Type -> Type\n\n{src}"));
        let out = pipeline::check_package_with(&package, pipeline::Deps::default(), &OPTS, false);
        assert_eq!(diags(&out), [expected], "{src}");
    };
    in_std(
        "@native\nfrobnicate : Int -> Int\n",
        "there is no native called frobnicate: @native declares something every back end implements, and this is not one of them",
    );
    in_std(
        "@native\narrayLen : {a : Type} -> Array a -> Int -> Int\n",
        "the type of the native arrayLen does not fit it: it takes 1 argument at run time, after any implicit ones, and has no effects",
    );
    // (`arrayAt` without the proof it takes)
    in_std(
        "@native\narrayAt : {a : Type} -> (xs : [0..1] Array a) -> (i : Int) -> a\n",
        "the type of the native arrayAt does not fit it: it takes 2 arguments at run time, after any implicit ones, then a proof at grade 0, and has no effects",
    );
    rejects("@native\nf x = x\n\n1", &["parse error: @native goes on a signature, f : a"]);
}

#[test]
fn terminating_vouches_for_a_recursion_the_checker_cannot_see_end() {
    ok(
        "@terminating\ncountdown : (n : [] Int) -> Int\ncountdown n = if n < 1 then 0 else countdown (n - 1)\n\ncountdown 5",
        &["countdown : (n : Int) -> Int"],
        Some("Int"),
    );
    rejects(
        "@terminating\ndata T = A\n\n1",
        &["parse error: @terminating goes on a definition's signature, f : a"],
    );
}

/// Chris's program: a loop in a `where` that counts an `Int` down to 0,
/// which the checker cannot see end, vouched for as a top-level one is.
#[test]
fn terminating_vouches_for_a_local_definition() {
    let fib = "fib : Int -> Int\nfib = loop 0 1\n  where\n    @terminating\n    loop : Int -> Int -> Int -> Int\n    loop a b i\n      | i == 0 = a\n      | otherwise = loop b (a + b) (i - 1)\n\nfib 10";
    ok(fib, &["fib : Int -> Int"], Some("Int"));
    // and without it, the loop is refused as it always was
    assert_eq!(run(&fib.replace("    @terminating\n", "")).diags.first().map(|d| d.split(':').next().unwrap_or("").to_string()).as_deref(), Some("loop may not terminate"));
    // in a `let`, on the line of the signature, and in a one-line block
    ok(
        "f : Int -> Int\nf n =\n  let @terminating\n      down : Int -> Int\n      down k = if k == 0 then 0 else down (k - 1)\n  in down n\n\nf 3",
        &["f : Int -> Int"],
        Some("Int"),
    );
    ok(
        "f : Int -> Int\nf n = let @terminating down : Int -> Int; down k = if k == 0 then 0 else down (k - 1) in down n\n\nf 3",
        &["f : Int -> Int"],
        Some("Int"),
    );
    // in a program that is a `let` alone, whose declarations are its own
    ok(
        "let @terminating\n    down : Int -> Int\n    down k = if k == 0 then 0 else down (k - 1)\nin down 3",
        &["down : Int -> Int"],
        Some("Int"),
    );
    // in an instance method's `where`
    ok(
        "trait Count (a : Type) where\n  count : a -> Int\n\ninstance Count Int where\n  count n = go n\n    where\n      @terminating\n      go : Int -> Int\n      go k = if k == 0 then 0 else 1 + go (k - 1)\n\ncount 4",
        &[
            "Count : (a : Type) -> Type",
            "Count.Count : {a : Type} -> (count : [1] a -> Int) -> Count a",
            "Count.count : {a : Type} -> (self : [0..1] Count a) -> a -> Int",
            "count : {a : Type} -> {auto self : Count a} -> a -> Int",
            "#instance@Main/Count-Int : Count Int",
        ],
        Some("Int"),
    );
}

/// What `@terminating` vouches for is only the definition it is on: a
/// local that is vouched for vouches for nothing it goes round with.
#[test]
fn a_local_terminating_vouches_only_for_its_own_definition() {
    rejects(
        "g : Int -> Int\ng n = h n\n  where\n    @terminating\n    h : Int -> Int\n    h k = k\n    loop : Int -> Int\n    loop k = loop (k - 1)\n\ng 1",
        &["loop may not terminate: no argument gets smaller on every round of its recursion, so it has the effect Div"],
    );
    // a local of the same name elsewhere is not vouched for
    rejects(
        "f : Int -> Int\nf n = go n\n  where\n    @terminating\n    go : Int -> Int\n    go k = if k == 0 then 0 else go (k - 1)\n\ng : Int -> Int\ng n = go n\n  where\n    go : Int -> Int\n    go k = go (k - 1)\n\ng 1",
        &["go may not terminate: no argument gets smaller on every round of its recursion, so it has the effect Div"],
    );
}

#[test]
fn a_local_attribute_is_one_a_local_definition_can_have() {
    rejects(
        "f : Int -> Int\nf n = g n\n  where\n    @terminating\n    g k = k\n\nf 1",
        &["parse error: @terminating goes on a definition's signature, f : a"],
    );
    rejects(
        "f : Int -> Int\nf n = g n\n  where\n    @pub\n    g : Int -> Int\n    g k = k\n\nf 1",
        &["parse error: @pub goes on a top-level declaration: a local definition is seen only where it is bound"],
    );
    rejects(
        "f : Int -> Int\nf n = let @hint g : Int -> Int; g k = k in g n\n\nf 1",
        &["parse error: @hint goes on a top-level declaration: a local definition is seen only where it is bound"],
    );
    rejects(
        "f : Int -> Int\nf n = g n\n  where\n    @frobnicate\n    g : Int -> Int\n    g k = k\n\nf 1",
        &["parse error: @frobnicate is not an attribute Idyll knows"],
    );
    rejects(
        "f : Int -> Int\nf n = g n\n  where\n    @terminating\n    @terminating\n    g : Int -> Int\n    g k = k\n\nf 1",
        &["parse error: this attribute is given twice"],
    );
}

/// `@cfg` on a local definition leaves it out where its condition does not
/// hold, as it does a top-level one: two of one name under opposite
/// conditions are fine, and its equations go with its signature.
#[test]
fn cfg_leaves_out_a_local_definition() {
    ok(
        "f : Int -> String\nf n = g n\n  where\n    @cfg(never_set)\n    g : Int -> Int\n    g k = k\n    @cfg(not(never_set))\n    g : Int -> String\n    g k = \"off\"\n\nf 1",
        &["f : (_ : [0..1] Int) -> String"],
        Some("String"),
    );
    // on the first equation of one with no signature, whose equations after
    // it go with it
    ok(
        "f : Int -> Int\nf n = let @cfg(never_set) g k = \"no\"; @cfg(not(never_set)) g k = k + 1 in g n\n\nf 1",
        &["f : (_ : [1] Int) -> Int"],
        Some("Int"),
    );
    // a pattern bound is no declaration to leave out
    rejects(
        "f : Int -> Int\nf n = let @cfg(never_set) (a, b) = (n, n) in n\n\nf 1",
        &["parse error: an attribute goes on a declaration; (a, b) = e binds a pattern"],
    );
}

#[test]
fn a_closing_parenthesis_closes_the_blocks_opened_inside_it() {
    // the `)` ends the `of` block, as Haskell's parse-error rule would, and
    // the `in` then the `let`'s
    ok(
        "f : (m : Maybe Int) -> Int\nf m =\n  let x = (case m of\n    Just n -> n\n    Nothing -> 0) in\n  x + 1\n\nf (Just 4)",
        &["f : (m : [1] Maybe Int) -> Int"],
        Some("Int"),
    );
    // and so does a `]`, and indentation inside either is free
    ok(
        "g : (m : Maybe Int) -> List Int\ng m = #[case m of\n    Just n -> n\n    Nothing -> 0, 7]\n\ng Nothing",
        &["g : (m : [1] Maybe Int) -> List Int"],
        Some("List Int"),
    );
    ok("h : Int\nh =\n  let y = (1 +\n 2) in\n  y\n\nh", &["h : Int"], Some("Int"));
}

#[test]
fn a_lambda_may_take_unit() {
    // `\()` as an equation's `()`: a binder of type `()`
    ok("f : (g : () -> Int) -> Int\nf g = g ()\n\nf (\\() -> 1)", &["f : (g : [1] () -> Int) -> Int"], Some("Int"));
}

#[test]
fn a_parse_error_in_a_right_hand_side_is_reported_where_it_is() {
    // not at the `=` (or `->`) that another reading of the line stopped at
    rejects(
        "main : () -> () ! Eff\nmain () =\n  let s = (\\y -> ) in ()\n",
        &["parse error: found ')' expected '\\', 'let', 'case', 'cocase', 'if', 'handle', '(', '{', or atom"],
    );
    rejects(
        "f : (m : Maybe Int) -> Int\nf m = case m of\n  Just n -> (n, )\n  Nothing -> 0\n\nf Nothing",
        &["parse error: found ')' expected '\\', 'let', 'case', 'cocase', 'if', 'handle', '(', '{', or atom"],
    );
}

#[test]
fn a_definition_may_give_a_type() {
    // its body is a type, so `(a, a)` is the pair type, not a pair of types
    ok(
        "pairOf : Type -> Type\npairOf a = (a, a)\n\nx : pairOf Int\nx = (1, 2)\n\nx",
        &["pairOf : Type -> Type", "x : (Int, Int)"],
        Some("(Int, Int)"),
    );
    // and its name may be upper case, as a type's is; its signature, which
    // reads as an annotated expression, is one when more comes after it
    ok(
        "Matrix : Type -> Type\nMatrix a = (a, a)\n\nswap : (m : Matrix Int) -> Matrix Int\nswap (a, b) = (b, a)\n\nswap (1, 2)",
        &["Matrix : Type -> Type", "swap : (m : [1] (Int, Int)) -> (Int, Int)"],
        Some("(Int, Int)"),
    );
    // but last, it is still the program's expression
    ok("Nil : List Int", &[], Some("List Int"));
}

// `type` and `do` are names like any other: an alias is an ordinary
// definition of a type, and sequencing is `let _ =`.
#[test]
fn type_and_do_are_ordinary_names() {
    ok("type : Int\ntype = 1\n\ndo : Int\ndo = type + 1\n\ndo", &["type : Int", "do : Int"], Some("Int"));
}

#[test]
fn an_alias_is_an_ordinary_definition() {
    ok(
        "Point : Type\nPoint = (Int, Int)\n\nPair : Type -> Type\nPair a = (a, a)\n\norigin : Pair Int\norigin = (0, 0)\n\norigin",
        &["Point : Type", "Pair : Type -> Type", "origin : (Int, Int)"],
        Some("(Int, Int)"),
    );
}

// `where` gives an equation definitions of its own, in scope in its body,
// and in each guard and what the guard chooses
#[test]
fn a_where_clause_defines_what_its_equation_uses() {
    let src = "area : (w : Int) -> (h : Int) -> Int\narea w h = inner * 2\n  where inner = w * h\n\n\
               sign : (n : Int) -> Int\nsign n\n  | m < 0 = 0 - 1\n  | m == 0 = 0\n  | otherwise = 1\n  where\n    m = n * 3\n\n\
               hyp : (a : Int) -> (b : Int) -> Int\nhyp a b = sq a + sq b\n  where\n    sq : Int -> Int\n    sq x = x * x\n\n\
               area 2 3 + sign (0 - 4) + hyp 3 4";
    ok(src, &["area : (w : [1] Int) -> (h : [1] Int) -> Int", "sign : (n : Int) -> Int", "hyp : (a : Int) -> (b : Int) -> Int"], Some("Int"));
}

fn checked(src: &str) -> pipeline::Output {
    pipeline::run(src, &Options { debug: false, style: OutputStyle::PLAIN, live: false })
}

/// The type of a program with nothing wrong in it.
fn body(src: &str) -> String {
    let got = run(src);
    assert!(got.diags.is_empty(), "{src}\nunexpected diagnostics: {:#?}", got.diags);
    got.body.expect("an expression")
}

/// A signature means what it says, whatever its body does: a type it leaves
/// open is any type, and a body that would only do for one is wrong, and is
/// told why.
#[test]
fn a_body_does_not_say_what_a_signature_leaves_open() {
    let p = "data P : {a : Type} -> a -> Type where\n  MkP : {a : Type} -> {x : a} -> P x\n\nuse P.*\n\n";
    let helps = |src: &str| -> Vec<String> { checked(src).diagnostics.iter().flat_map(|d| d.help.clone()).collect() };
    let said = "nothing in the signature says the type of `x`, so it is any type; write `{x : Int} ->` to say";
    let on_int = "onInt : {n : Int} -> P n -> Int\nonInt p = 1\n\n";
    assert!(helps(&format!("{p}{on_int}f : P x -> Int\nf p = onInt p\n\n1\n")).contains(&said.to_string()));
    // and written so, it is right
    assert!(helps(&format!("{p}{on_int}f : {{x : Int}} -> P x -> Int\nf p = onInt p\n\n1\n")).is_empty());
    // a constructor's field of any type is too large to keep
    assert!(helps(&format!("{p}data Some : Type where\n  MkSome : P x -> Some\n\n1\n")).contains(&said.to_string()));
    // the type is the first implicit argument
    assert_eq!(body(&format!("{p}f : P x -> Int\nf p = 1\n\nf {{Int}} {{3}} (MkP {{Int}} {{3}})\n")), "Int");
    rejects(&format!("{p}f : P x -> Int\nf p = 1\n\nf {{3}} (MkP {{Int}} {{3}})\n"), &["type mismatch: expected Type, but this has type Int"]);
}

/// A type left open is bound in the universe what it is given for takes one
/// in, and one inside a larger type is too.
#[test]
fn a_type_left_open_is_bound_where_it_is_wanted() {
    let p1 = "data P1 : {a : Type 1} -> a -> Type where\n  MkP1 : P1 x\n\n";
    assert_eq!(body(&format!("{p1}a : P1 Int\na = P1.MkP1\n\n1\n")), "Int");
    // the least of several: an `x` of both is of a `Type`
    let both = "data P : {a : Type} -> a -> Type where\n  MkP : P x\n\nf : P x -> P1 x -> Int\nf p q = 1\n\n";
    assert_eq!(body(&format!("{p1}{both}f (P.MkP {{Int}} {{3}}) P1.MkP1\n")), "Int");
    let wrong = run(&format!("{p1}{both}f {{Type}} {{Int}} P.MkP P1.MkP1\n")).diags;
    assert_eq!(wrong[0], "type mismatch: expected Type, but this has type Type 1");
    let pl = "data Nat = Z | S Nat\n\nuse Nat.*\n\ndata PL : {a : Type} -> List a -> Type where\n  MkPL : {a : Type} -> {xs : List a} -> PL xs\n\nuse PL.*\n\n\
              f : PL xs -> Int\nf p = 1\n\ng : PL (x :: xs) -> PL xs\ng p = MkPL\n\n";
    assert_eq!(body(&format!("{pl}f (g (MkPL {{Nat}} {{Z :: Nil}}))\n")), "Int");
    // and what is no type, a length, after the types: at each use its own
    let q = "data Nat = Z | S Nat\n\nuse Nat.*\n\ndata Vec : Nat -> Type -> Type where\n  Nil : Vec Z a\n  Cons : a -> Vec n a -> Vec (S n) a\n\n\
             data Q : {n : Nat} -> {a : Type} -> Vec n a -> Type where\n  MkQ : {n : Nat} -> {a : Type} -> {v : Vec n a} -> Q v\n\nuse Q.*\n\n\
             f : Q v -> Int\nf q = 1\n\n";
    assert_eq!(body(&format!("{q}f (MkQ {{Z}} {{Int}} {{Vec.Nil}}) + f (MkQ {{S Z}} {{Nat}} {{Vec.Cons Z Vec.Nil}}) + f {{Int}} {{Z}} {{Vec.Nil}} MkQ\n")), "Int");
}

/// A signature generalised over what it leaves open leaves nothing to be
/// found out later: a value it does not say (the `y` of `W x`) would be one
/// for every use, at whatever type each is, so it is reported where it is
/// left out, with what to write.
#[test]
fn what_a_generalised_signature_hides_is_to_be_said() {
    let w = "data P : {a : Type} -> a -> Type where\n  MkP : {a : Type} -> {x : a} -> P x\n\ndata G : Type -> Type where\n  GI : G Int\n\n\
             data W : {a : Type} -> {y : G a} -> a -> Type where\n  MkW : {a : Type} -> {y : G a} -> {x : a} -> W {(a)} {(y)} x\n\n";
    let left_out = |src: &str| {
        let got = checked(&format!("{w}{src}"));
        let d = got.diagnostics.iter().find(|d| d.message == "the signature leaves something out").unwrap_or_else(|| panic!("{src}: {:#?}", got.diagnostics));
        (d.labels[0].message.clone(), d.help.join(" "), got.diagnostics.len())
    };
    let said = "nothing in it says the implicit argument y, of type `G a`";
    let write = "bind it, `{y : G a} ->`, and give it here by hand, as `{(y)}`, with any implicit arguments before it";
    // (and nothing more is said of what that leaves unknown where it is used)
    assert_eq!(left_out("mk : P x -> W x\nmk p = W.MkW\n\n1\n"), (said.to_string(), write.to_string(), 1));
    for src in [
        "f : W x -> Int\nf w = 1\n",
        "data E : {a : Type} -> a -> Type where\n  MkE : W x -> E x\n",
        "effect Ev where\n  op : P x -> W x\n",
        "f : Int -> Int\nf i =\n  let mk : P x -> W x\n      mk p = W.MkW\n   in i\n",
        "data Nat = Z | S Nat\n\nf : Nat -> P x -> W x\nf Nat.Z p = W.MkW\nf (Nat.S n) p = f n p\n",
        "data Nat = Z | S Nat\n\nf : Nat -> P x -> W x\ng : Nat -> P x -> W x\nf Nat.Z p = W.MkW\nf (Nat.S n) p = g n p\ng n p = f n p\n",
        "trait T (t : Type) where\n  op : t -> P x -> W x\n",
        "trait T (t : Type) where\n  op : t -> Int\n\ninstance T (W x) where\n  op w = 1\n",
        "record R = { op : P x -> W x }\n",
    ] {
        assert_eq!(left_out(src).0, said, "{src}");
    }
    // written so, each use says what it is
    let written = "mk : {y : G a} -> P x -> W {(a)} {(y)} x\nmk p = W.MkW\n\nuseInt : {x : Int} -> P x -> W {Int} {G.GI} x\nuseInt p = mk p\n\n1\n";
    assert_eq!(body(&format!("{w}{written}")), "Int");
    // a `_` is for the signature to say too
    let hole = left_out("f : P x -> List _\nf p = 1 :: Nil\n");
    assert_eq!((hole.0.as_str(), hole.1.as_str()), ("nothing in it says what `_` is, of type `Type`", "write what it is in place of `_`"));
    // and a type that is of no variable is any type, as a variable's is
    let nil = "data PL : {a : Type} -> List a -> Type where\n  MkPL : {a : Type} -> {xs : List a} -> PL xs\n\nmk : P x -> PL Nil\nmk p = PL.MkPL\n\n\
               a : PL {Int} Nil\na = mk (P.MkP {Int} {1})\n\nb : PL {String} Nil\nb = mk (P.MkP {String} {\"\"})\n\n1\n";
    assert_eq!(body(&format!("{w}{nil}")), "Int");
}

/// A grade a signature hides is for it to say, as a value is, and a row it
/// hides is none: neither is settled by a use. One in the type of a variable
/// is bound with the rest of that.
#[test]
fn what_grade_a_signature_hides_is_to_be_said() {
    let w = "data P : {a : Type} -> a -> Type where\n  MkP : {a : Type} -> {x : a} -> P x\n\n\
             data W : {a : Type} -> {r : Grade} -> a -> Type where\n  MkW : {a : Type} -> {r : Grade} -> {x : a} -> W {(a)} {(r)} x\n\n\
";
    rejects(
        &format!("{w}mk : P x -> W x\nmk p = W.MkW\n"),
        &["the signature leaves something out: nothing in it says the implicit argument r, of type `Grade`"],
    );
    let said = "mk : {r : Grade} -> P x -> W {_} {(r)} x\nmk p = W.MkW\n\n\
                u : {x : Int} -> P x -> W {Int} {2} x\nu p = mk p\n\nv : P \"\" -> W {String} {3} \"\"\nv p = mk p\n\n1\n";
    assert_eq!(checked(&format!("{w}{said}")).diagnostics.iter().filter(|d| d.severity == Severity::Error).count(), 0);
    let held = "data B : {r : Grade} -> {a : Type} -> a [r] -> Type where\n  MkB : {r : Grade} -> {a : Type} -> {x : a [r]} -> B {(r)} x\n\n\
                f : B x -> Int\nf b = 1\n\nu : {x : Int [1]} -> {y : String [2]} -> B x -> B y -> Int\nu b c = f b + f c\n\n1\n";
    assert_eq!(body(held), "Int");
}

/// What is hidden in the type of a variable may be of what is hidden beside
/// it, the `i : Fin n` of `T i`, for the second such variable as for the
/// first.
#[test]
fn a_second_variable_of_what_is_left_open_is_generalised_too() {
    let qq = "data Nat = Z | S Nat\n\nuse Nat.*\n\ndata Fin : Nat -> Type where\n  FZ : Fin (S n)\n\n\
              data T : {n : Nat} -> Fin n -> Type where\n  MkT : {n : Nat} -> {i : Fin n} -> T {(n)} i\n\n\
              data QQ : {n : Nat} -> {i : Fin n} -> T i -> Type where\n  MkQQ : {n : Nat} -> {i : Fin n} -> {t : T i} -> QQ {(n)} {(i)} t\n\n\
              g : QQ x -> QQ y -> Int\ng p q = 1\n\n";
    assert_eq!(body(&format!("{qq}g (QQ.MkQQ {{S Z}} {{Fin.FZ}} {{T.MkT}}) (QQ.MkQQ {{S (S Z)}} {{Fin.FZ}} {{T.MkT}})\n")), "Int");
}

/// What an error says of a variable a signature was generalised over is said
/// of it whatever it stands for, a value as well as a type, and of nothing
/// else that has its name.
#[test]
fn what_is_said_of_a_generalised_variable_is_said_of_it() {
    let p = "data Nat = Z | S Nat\n\nuse Nat.*\n\ndata P : {a : Type} -> a -> Type where\n  MkP : {a : Type} -> {x : a} -> P x\n\n\
             data V : Nat -> Type where\n  V0 : V Z\n\ndata PV : {n : Nat} -> V n -> Type where\n  MkPV : {n : Nat} -> {v : V n} -> PV {(n)} v\n\n";
    let helps = |src: &str| -> Vec<String> { checked(&format!("{p}{src}")).diagnostics.iter().flat_map(|d| d.help.clone()).collect() };
    let value = helps("k : {v : V Z} -> PV v -> Int\nk p = 1\n\nf : PV v -> Int\nf p = k p\n\n1\n");
    assert!(
        value.contains(&"nothing in the signature says what `n` is in the type of `v`, `V n`, so it is any `Nat`; write `{v : V ..} ->` to say".to_string()),
        "{value:#?}"
    );
    let other = helps("f : P x -> Int\nf p = g 3\n  where\n    g : {a : Type} -> a -> a\n    g y = 3\n\n1\n");
    assert!(!other.is_empty() && other.iter().all(|h| !h.starts_with("nothing in the signature says")), "{other:#?}");
}
