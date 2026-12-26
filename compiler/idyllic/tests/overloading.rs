//! One spelling, several meanings, and the types to tell them apart.
//!
//! A module's own top-level names and the names its `use`s bring in live in
//! one layer, where a clash is not settled by which came last but by type:
//! whichever meaning fits where the name is used is the one meant. When none
//! does, or more than one still does once the definition is checked, that is
//! an error that lists what was in scope. Locals still shadow, and so does
//! the prelude.

use idyllic::pipeline::{self, Evaluation, ModuleFile, Options, PackageSource};
use idyllic_diagnostics::OutputStyle;

const OPTIONS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

/// A module with its own `Just`, beside the prelude's, which `use Maybe.*`
/// brings.
const BOX: &str = "use Maybe.*\nuse Box.*\n\ndata Box = Just Int | Empty\n\n\
                   unbox : Box -> Int\nunbox (Just n) = n\nunbox Empty = 0\n\n";

fn diags(out: &pipeline::Output) -> Vec<String> {
    out.diagnostics.iter().map(|d| d.message.clone()).collect()
}

/// Everything the diagnostics say, help included.
fn said(out: &pipeline::Output) -> String {
    out.diagnostics
        .iter()
        .map(|d| {
            let mut s = d.message.clone();
            for h in &d.help {
                s.push('\n');
                s.push_str(h);
            }
            s
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn value(src: &str) -> String {
    let out = pipeline::run(src, &OPTIONS);
    assert!(out.diagnostics.is_empty(), "{src}\n{:#?}", diags(&out));
    match out.evaluation {
        Some(Evaluation::Value(v)) => v,
        other => panic!("{src}\n{other:?}"),
    }
}

fn rejected(src: &str) -> pipeline::Output {
    let out = pipeline::run(src, &OPTIONS);
    assert!(out.has_errors(), "{src} checked");
    out
}

/// A package called `App`: the root's text, then each other module's path
/// and text.
fn package(root: &str, others: &[(&str, &str)]) -> PackageSource {
    let mut modules = vec![ModuleFile { path: Vec::new(), file: "src/Main.idl".into(), text: root.into() }];
    for (path, text) in others {
        let path: Vec<String> = path.split('.').map(String::from).collect();
        let file = format!("src/{}.idl", path.join("/"));
        modules.push(ModuleFile { path, file, text: (*text).into() });
    }
    PackageSource { name: "App".into(), version: None, linear: false, modules, cfg: Default::default(), root: None }
}

fn package_value(root: &str, others: &[(&str, &str)]) -> String {
    let out = pipeline::run_package(&package(root, others), &OPTIONS, Vec::new());
    assert!(out.diagnostics.is_empty(), "{root}\n{:#?}", diags(&out));
    match out.evaluation {
        Some(Evaluation::Value(v)) => v,
        other => panic!("{root}\n{other:?}"),
    }
}

// --- choosing by type ---------------------------------------------------------

#[test]
fn a_constructor_clashing_with_an_import_is_chosen_by_type() {
    assert_eq!(value(&format!("{BOX}(unbox (Just 3), case Just \"s\" of\n  Just s -> s\n  Nothing -> \"\")\n")), "(3, \"s\")");
}

#[test]
fn a_pattern_is_chosen_by_what_it_matches() {
    let src = format!("{BOX}orZero : Maybe Int -> Int\norZero (Just n) = n\norZero Nothing = 0\n\norZero (Just 4) + unbox Empty\n");
    assert_eq!(value(&src), "4");
}

#[test]
fn a_value_clashing_across_imports_is_chosen_by_type() {
    // `length` of a list and of an array, both brought in
    let src = "use Std.Collections.List (length)\nuse Std.Collections.Array (length)\n\n\
               (length (1 :: 2 :: 3 :: Nil), length #[4; 5])\n";
    assert_eq!(value(src), "(3, 2)");
}

#[test]
fn a_value_clashing_across_modules_is_chosen_by_type() {
    let shapes = "use Shape.*\n\ndata Shape = Circle Int | Square Int\n\n\
                  size : Shape -> Int\nsize (Circle r) = 3 * r * r\nsize (Square w) = w * w\n";
    let main = "use Shapes (Shape, size)\nuse Shapes.Shape.*\nuse Box.*\n\ndata Box = Box Int\n\n\
                size : Box -> Int\nsize (Box n) = n\n\n(size (Circle 2), size (Box 5))\n";
    assert_eq!(package_value(main, &[("Shapes", shapes)]), "(12, 5)");
}

#[test]
fn names_tied_together_are_chosen_together() {
    // two `length`s and two `Just`s: no one name settles it, but only one
    // pair has a type
    let src = format!("{BOX}use Std.Collections.List (length)\n\nlength : Box -> Int\nlength b = unbox b\n\nlength (Just 5)\n");
    assert_eq!(value(&src), "5");
}

#[test]
fn a_local_binding_waits_for_the_body_around_it() {
    assert_eq!(value(&format!("{BOX}let b = Just 7 in unbox b\n")), "7");
}

#[test]
fn a_local_shadows_rather_than_overloads() {
    assert_eq!(value(&format!("{BOX}let unbox = \\(x : Int) -> x + 1 in unbox 1\n")), "2");
}

#[test]
fn the_prelude_is_shadowed_not_overloaded() {
    // `map` is not overloaded by the prelude's anything: this one is meant
    assert_eq!(value("map : (Int -> Int) -> Int -> Int\nmap f x = f x\n\nmap (\\(n : Int) -> n + 1) 41\n"), "42");
}

#[test]
fn a_name_in_a_signature_is_chosen_by_its_type() {
    // the type `Box` and the module's `Box` constructor, from a `use`: in a
    // type, a type is wanted
    let src = format!("{BOX}twice : Box -> Box\ntwice (Just n) = Just (n + n)\ntwice Empty = Empty\n\nunbox (twice (Just 4))\n");
    assert_eq!(value(&src), "8");
}

// --- fields two records with parameters share --------------------------------

/// Two records with a parameter and a field `key` each, and `ignore`, which
/// takes a value of any type: what is given to it is wanted at a type nothing
/// says.
const KEYED: &str = "record P (a : Type) = { key : a, x : Int }\n\
                     record Q (a : Type) = { key : a, y : Int }\n\n\
                     ignore : {a : Type} -> a -> Int\nignore _ = 7\n\n";

#[test]
fn a_shared_field_is_chosen_by_the_record_it_is_of() {
    // no type is wanted of `p.key`, and none has to be: `p` is a `P Int`,
    // which no `Q ?a` is, whatever `?a` turns out to be
    let src = format!("{KEYED}f : P Int -> Int\nf p = ignore p.key\n\ng : Q Int -> Int\ng q = ignore q.key\n\n");
    assert_eq!(value(&format!("{src}(f (P {{ key = 1, x = 2 }}), g (Q {{ key = 3, y = 4 }}))\n")), "(7, 7)");
}

#[test]
fn shared_fields_can_be_compared() {
    let src = format!("{KEYED}f : P Int -> Q Int -> Bool\nf p q = p.key == q.key\n\n");
    assert_eq!(value(&format!("{src}let p = P {{ key = 1, x = 2 }} in (f p (Q {{ key = 1, y = 3 }}), f p (Q {{ key = 2, y = 3 }}))\n")), "(True, False)");
}

#[test]
fn a_shared_field_of_a_shared_field_is_chosen() {
    let src = format!("{KEYED}f : P (Q Int) -> Int\nf p = ignore p.key.key\n\n");
    assert_eq!(value(&format!("{src}f (P {{ key = Q {{ key = 1, y = 2 }}, x = 3 }})\n")), "7");
}

#[test]
fn a_shared_field_of_what_a_let_names_is_chosen() {
    let src = format!("{KEYED}f : P Int -> Bool\nf p = let q = p in p.key == q.key\n\n");
    assert_eq!(value(&format!("{src}f (P {{ key = 1, x = 2 }})\n")), "True");
}

#[test]
fn a_function_is_chosen_by_a_type_inside_its_arguments() {
    // the two `count`s differ only inside the list they take
    let ps = "record P (a : Type) = { px : a }\n\ncount : {a : Type} -> List (P a) -> a -> a\ncount _ n = n\n";
    let qs = "record Q (a : Type) = { qx : a }\n\ncount : {a : Type} -> List (Q a) -> a -> a\ncount _ n = n\n";
    let main = "use Ps (P, count)\nuse Qs (Q, count)\n\nignore : {a : Type} -> a -> Int\nignore _ = 7\n\n\
                f : List (P Int) -> Int\nf ps = ignore (count ps 1)\n\nf Nil\n";
    assert_eq!(package_value(main, &[("Ps", ps), ("Qs", qs)]), "7");
}

#[test]
fn a_function_of_an_array_or_a_list_is_chosen_by_which_it_is_given() {
    let src = "use Std.Collections.List (length)\nuse Std.Collections.Array (length)\n\n\
               ofArray : Array String -> Int\nofArray xs = length xs\n\n\
               ofList : List String -> Int\nofList xs = length xs\n\n\
               (ofArray #[\"a\"; \"b\"], ofList (\"c\" :: Nil))\n";
    assert_eq!(value(src), "(2, 1)");
}

#[test]
fn a_function_of_a_list_or_of_codata_is_chosen_by_which_it_is_given() {
    let src = "use Std.Collections.List (length)\n\n\
               codata Row (a : Type) where\n  Width : Row a -> Int\n  At : Row a -> Int -> a\n\n\
               length : {a : Type} -> Row a -> Int\nlength r = r.Width\n\n\
               ofRow : Row String -> Int\nofRow r = length r\n\n\
               ofList : List String -> Int\nofList xs = length xs\n\n\
               (ofRow (cocase { Width -> 5; At i -> \"\" }), ofList (\"c\" :: Nil))\n";
    assert_eq!(value(src), "(5, 1)");
}

#[test]
fn a_type_still_to_be_worked_out_is_no_mismatch() {
    // `Col ?p a` is a type once `?p` is known, and until then nothing says
    // it is no `Expr ?b`: the `name` of a `User ?p` still fits
    let src = "use Expr.*\nuse Phase.*\n\ndata Expr a = Expr Int\ndata Phase = InQuery | Fetched\n\n\
               Col : Phase -> Type -> Type\nCol InQuery a = Expr a\nCol Fetched a = a\n\n\
               record User (p : Phase) = { name : Col p String, x : Int }\n\
               record Order (p : Phase) = { name : Col p String, y : Int }\n\n\
               asc : {a : Type} -> Expr a -> Int\nasc (Expr n) = n\n\n\
               f : User InQuery -> Int\nf u = asc u.name\n\n\
               by : (User InQuery -> Int) -> Int\nby g = g (User { name = Expr 5, x = 1 })\n\n";
    assert_eq!(value(&format!("{src}(by f, by (\\u -> asc u.name))\n")), "(5, 5)");
    let e = said(&rejected(&format!("{src}g = \\u -> asc u.name\n\n1\n")));
    assert!(e.starts_with("ambiguous `name`: 2 of the candidates in scope fit"), "{e}");
}

#[test]
fn a_shared_field_of_something_else_has_no_meaning() {
    for ty in ["Int", "Maybe Int", "(Int -> Int)"] {
        let out = rejected(&format!("{KEYED}f : {ty} -> Int\nf n = ignore n.key\n\n1\n"));
        assert_eq!(diags(&out), ["no `key` in scope fits here"], "{ty}: {}", said(&out));
    }
}

#[test]
fn a_shared_field_of_nothing_known_is_ambiguous() {
    let e = said(&rejected(&format!("{KEYED}f = \\p -> ignore p.key\n\n1\n")));
    assert!(e.contains("ambiguous `key`: 2 of the candidates in scope fit"), "{e}");
}

// --- when the types do not settle it -----------------------------------------

#[test]
fn nothing_settling_it_is_ambiguous() {
    let out = rejected(&format!("{BOX}let f = \\x -> case x of {{ Just n -> 1; _ -> 0 }} in 2\n"));
    let e = said(&out);
    assert!(e.contains("ambiguous `Just`"), "{e}");
    assert!(e.contains("Maybe.Just") && e.contains("Box.Just"), "{e}");
}

#[test]
fn a_top_level_definition_settles_its_own_names() {
    // a later use does not reach back: `v`'s type is its own business
    let e = said(&rejected(&format!("{BOX}v = Just 7\n\nunbox v\n")));
    assert!(e.starts_with("ambiguous `Just`: 2 of the candidates in scope fit"), "{e}");
    assert_eq!(value(&format!("{BOX}v : Box\nv = Just 7\n\nunbox v\n")), "7");
}

#[test]
fn no_candidate_fitting_names_the_type_wanted() {
    let out = rejected(&format!("{BOX}f : Bool -> Bool\nf b = b\n\nf (Just 1)\n"));
    let e = said(&out);
    assert!(e.starts_with("no `Just` in scope has the type needed here, `Bool`"), "{e}");
    assert!(e.contains("candidates in scope:"), "{e}");
    assert!(e.contains("Box.Just : (_ : [1] Int) -> Box, from this module"), "{e}");
}

#[test]
fn no_candidate_is_a_constructor_of_a_builtin_type() {
    let e = said(&rejected(&format!("{BOX}g : Bool -> Int
g (Just n) = n
g _ = 0

g True
")));
    assert!(e.starts_with("no `Just` in scope has the type needed here, `Bool`"), "{e}");
}

#[test]
fn no_combination_fitting_is_one_error() {
    // each name fits alone -- either `length` takes *something*, either
    // `Just` makes *something* -- but no `length` takes what any `Just` makes
    let src = format!("{BOX}use Std.Collections.List (length)\nuse Shape.*\n\ndata Shape = Circle Int\n\n\
                       length : Shape -> Int\nlength (Circle r) = r\n\nlength (Just 5)\n");
    let out = rejected(&src);
    assert_eq!(diags(&out), ["no `length` in scope fits here"], "{}", said(&out));
}

#[test]
fn candidates_from_other_modules_say_where_they_are_from() {
    let shapes = "use Shape.*\n\ndata Shape = Circle Int\n\nsize : Shape -> Int\nsize (Circle r) = r\n";
    let main = "use Shapes (Shape, size)\nuse Box.*\n\ndata Box = Box Int\n\nsize : Box -> Int\nsize (Box n) = n\n\nsize True\n";
    let out = pipeline::run_package(&package(main, &[("Shapes", shapes)]), &OPTIONS, Vec::new());
    let e = said(&out);
    assert!(e.contains("size : (_ : [1] Shape) -> Int, from `Shapes`"), "{e}");
    assert!(e.contains("size : (_ : [1] Box) -> Int, from this module"), "{e}");
}

// --- duplicates ----------------------------------------------------------------

#[test]
fn defining_a_name_twice_in_one_module_is_still_an_error() {
    let out = rejected("a : Int -> Int\na x = 1\n\na : Int -> Int\na x = 2\n\na 0\n");
    assert!(!diags(&out).is_empty());
}

#[test]
fn the_same_name_in_two_modules_is_not_a_duplicate() {
    let a = "twice : Int -> Int\ntwice x = x + x\n";
    let main = "use A (twice)\n\ntwice : String -> String\ntwice s = s ++ s\n\n(twice 2, twice \"ab\")\n";
    assert_eq!(package_value(main, &[("A", a)]), "(4, \"abab\")");
}

// --- what a meaning tried leaves ----------------------------------------------

// A `let`'s value is worked out when a type first asks for it, and kept by
// the checker that worked it out; a meaning tried is tried on a copy of the
// checker, thrown away after. Here `T` waits on how long `q`'s type says the
// vector is, which trying `A.Pick` takes to be one and `B.Pick` two: what
// `T` was worked out to in the first, `Vec2 (S2 Z2) Int`, kept, made the
// second not fit either (or, tried the other way round, both fit). (`q` is
// a lambda's, so that its type's unknown is not one of `T`'s own, which a
// `let` generalises over.)
#[test]
fn what_a_let_was_worked_out_to_under_a_meaning_tried_goes_with_it() {
    let src = "use Nat2.*\nuse Vec2.*\nuse Proxy.*\nuse A.*\nuse B.*\n\n\
               data Nat2 = Z2 | S2 Nat2\n\n\
               data Vec2 : Nat2 -> Type -> Type where\n  VNil : Vec2 Z2 a\n  VCons : a -> Vec2 n a -> Vec2 (S2 n) a\n\n\
               data Proxy : Nat2 -> Type where\n  P : Proxy k\n\n\
               data A = Pick (Proxy (S2 Z2)) (Vec2 (S2 (S2 Z2)) Int)\n\n\
               data B = Pick (Proxy (S2 (S2 Z2))) (Vec2 (S2 (S2 Z2)) Int)\n\n\
               VecOf : {k : [] Nat2} -> Proxy k -> Type\nVecOf {k} _ = Vec2 k Int\n\n\
               g = (\\q -> let T = VecOf q in Pick q (VCons 1 (VCons 2 VNil) : T)) P\n\n";
    assert_eq!(diags(&pipeline::check(&format!("{src}1\n"), &OPTIONS)), Vec::<String>::new());
    // (and the length is still checked)
    let wrong = "w = (\\q -> let T = VecOf q in Pick q (VCons 1 VNil : T)) P\n\n";
    assert!(!diags(&pipeline::check(&format!("{src}{wrong}1\n"), &OPTIONS)).is_empty());
}

// --- a term put off is still charged ------------------------------------------

/// Two types with a constructor `Wrap` of one field of type `field`, both
/// in scope, and `unA` taking the first apart: a `Wrap` whose type only
/// what comes after it says is put off to the end of its definition.
fn wraps(field: &str) -> String {
    format!(
        "data A = Wrap ({field})\ndata B = Wrap ({field})\nuse A.*\nuse B.*\n\n\
         unA : A -> {field}\nunA (A.Wrap x) = x\n\n"
    )
}

#[test]
fn a_term_put_off_uses_what_it_uses() {
    // `f` is erased, and the `Wrap` chosen at the end keeps it
    let src = format!("{}useErased : (f : [0] Int -> Int) -> Int\nuseErased f =\n  let a = Wrap f\n  in unA a 41\n\nuseErased (\\x -> x + 1)\n", wraps("Int -> Int"));
    assert!(format!("{:?}", rejected(&src).diagnostics).contains("f has grade 0, but is used once"), "{src}");
    // (and under a lambda)
    let src = format!("{}useErased : (f : [0] Int -> Int) -> Int\nuseErased f = (\\(n : Int) -> let a = Wrap f in unA a n) 41\n\nuseErased (\\x -> x + 1)\n", wraps("Int -> Int"));
    assert!(format!("{:?}", rejected(&src).diagnostics).contains("f has grade 0, but is used once"), "{src}");
    // what it uses as it should is as it was
    let src = format!("{}useOnce : (f : [1] Int -> Int) -> Int\nuseOnce f =\n  let a = Wrap f\n  in unA a 41\n\nuseOnce (\\x -> x + 1)\n", wraps("Int -> Int"));
    assert_eq!(value(&src), "42");
}

#[test]
fn a_term_put_off_has_the_effects_it_has() {
    let pure = format!("{}pure : () -> Int\npure u =\n  let a = Wrap (abort \"no\")\n  in unA a\n\n", wraps("Int"));
    let out = rejected(&format!("{pure}pure ()\n"));
    assert_eq!(diags(&out), ["effects not allowed"]);
    // (as the same with the constructor written in full is)
    let full = pure.replace("Wrap (abort", "A.Wrap (abort");
    assert_eq!(diags(&rejected(&format!("{full}pure ()\n"))), ["effects not allowed"]);
    // under a lambda, and in the program's expression
    let lam = format!("{}pure : () -> Int\npure u = (\\(n : Int) -> let a = Wrap (abort \"no\") in unA a + n) 1\n\npure ()\n", wraps("Int"));
    assert_eq!(diags(&rejected(&lam)), ["effects not allowed"]);
    // a type says it may, and it may
    let said = format!("{}aborts : () -> Int ! Abort\naborts u =\n  let a = Wrap 3\n  in unA a\n\naborts ()\n", wraps("Int"));
    assert_eq!(value(&said), "3");
}

#[test]
fn a_linear_value_given_to_a_term_put_off_is_used() {
    let src = format!(
        "use Std.Collections.Mut.Array (MArray, new, write, freeze)\n\n{}\
         go : () -> (Array Int, Array Int)\ngo u =\n  let m = new 2 0\n      a = Wrap m\n  \
         in (freeze (write (unA a) 0 1), freeze (write m 1 2))\n\ngo ()\n",
        wraps("MArray Int")
    );
    assert_eq!(diags(&rejected(&src)), ["a linear value used more than once"]);
}
