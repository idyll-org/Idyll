//! Packages compiled apart (phase 3 of the roadmap): a package is checked
//! against its dependencies' compiled interfaces, and a program is linked
//! from every package it uses.

use idyllic::pipeline::{self, CompiledPackage, Deps, Evaluation, ModuleFile, Options, PackageSource};
use idyllic_diagnostics::OutputStyle;

const OPTIONS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

/// Where each package's uniques start: far enough apart for these tests.
const CHUNK: usize = 1 << 16;

fn diags(out: &pipeline::Output) -> Vec<String> {
    out.diagnostics
        .iter()
        .map(|d| match d.labels.first() {
            Some(l) => format!("{}: {}", d.message, l.message),
            None => d.message.clone(),
        })
        .collect()
}

fn package(name: &str, root: &str) -> PackageSource {
    let file = format!("{name}/src/Lib.idl");
    PackageSource { name: name.into(), version: None, linear: false, modules: vec![ModuleFile { path: Vec::new(), file, text: root.into() }] }
}

/// Compile a library against what it depends on.
/// The first unique of package slot `slot`: above Std's, which every
/// package depends on, as the build tool places packages after it.
fn slot_start(slot: usize) -> usize {
    idyllic::stdlib::compiled().uniques.end.div_ceil(CHUNK) * CHUNK + slot * CHUNK
}

fn library(name: &str, root: &str, all: &[&CompiledPackage], direct: &[(&str, &CompiledPackage)], slot: usize) -> CompiledPackage {
    let out = pipeline::compile_package_with(&package(name, root), Deps { all, direct, first_unique: slot_start(slot), parts: None, tests: None }, &OPTIONS);
    assert!(out.diagnostics.is_empty(), "{name}: {:#?}", diags(&out));
    out.checked.and_then(|c| c.compiled).expect("a package that checks is compiled")
}

fn program(root: &str, all: &[&CompiledPackage], direct: &[(&str, &CompiledPackage)]) -> pipeline::Output {
    let deps = Deps { all, direct, first_unique: slot_start(9), parts: None, tests: None };
    pipeline::run_package_with(&package("App", root), deps, &OPTIONS, Vec::new())
}

const UTIL: &str = "@pub\ndouble : Int -> Int\ndouble n = n * 2\n\n\
                    @pub\ndata Nat = Z | S Nat\n\nuse Nat.*\n\n\
                    @pub\nplus : Nat -> Nat -> Nat\nplus Z m = m\nplus (S n) m = S (plus n m)\n\n\
                    @pub\ngreeting : String\ngreeting = \"hello\"\n\n\
                    secret : Int\nsecret = 7\n";

#[test]
fn a_program_uses_a_package_compiled_apart() {
    let util = library("Util", UTIL, &[], &[], 1);
    let out = program(
        "use Util (double, Nat)\nuse Util.Nat.*\n\n\
         count : Nat -> Int\ncount Z = 0\ncount (S n) = 1 + count n\n\n\
         main () = let a = printInt (double 21) in let b = printInt (count (Util.plus (S Z) (S (S Z)))) in putStrLn Util.greeting\n",
        &[&util],
        &[("Util", &util)],
    );
    assert!(out.diagnostics.is_empty(), "{:#?}", diags(&out));
    assert_eq!(out.printed, "42\n3\nhello\n");
}

#[test]
fn another_packages_definitions_compute_in_types() {
    // `plus` is transparent: its body is in Util's interface
    let util = library("Util", UTIL, &[], &[], 1);
    let src = "use Util (Nat, plus)\nuse Util.Nat.*\n\n\
               data Eq : Nat -> Nat -> Type where\n  Refl : Eq x x\n\nuse Eq.*\n\n\
               (Refl : Eq (plus (S Z) (S Z)) (S (S Z)))\n";
    let out = program(src, &[&util], &[("Util", &util)]);
    assert!(out.diagnostics.is_empty(), "{:#?}", diags(&out));
    assert_eq!(out.body_type.as_deref(), Some("Eq (S (S Z)) (S (S Z))"));
}

#[test]
fn only_what_a_package_makes_pub_crosses() {
    let util = library("Util", UTIL, &[], &[], 1);
    let out = program("use Util (secret)\n\nsecret\n", &[&util], &[("Util", &util)]);
    assert_eq!(diags(&out), ["secret is private to Util: used here"]);
    // and a package is named only by what depends on it
    let out = program("Util.double 1\n", &[&util], &[]);
    assert_eq!(diags(&out), ["no module or type Util: nothing of this name is in scope"]);
}

#[test]
fn a_chain_of_packages_links_in_order() {
    // Text uses Util, App uses both; Util's definitions are computed before
    // Text's, and Text's before App's
    let util = library("Util", UTIL, &[], &[], 1);
    let text = library(
        "Text",
        "use Util (double, greeting)\n\n@pub\nshout : Int\nshout = double (double 5)\n\n@pub\nhello : String\nhello = greeting\n",
        &[&util],
        &[("Util", &util)],
        2,
    );
    let out = program(
        "use Text (shout, hello)\nuse Util (double)\n\nmain () = let a = printInt (double shout) in putStrLn hello\n",
        &[&util, &text],
        &[("Util", &util), ("Text", &text)],
    );
    assert!(out.diagnostics.is_empty(), "{:#?}", diags(&out));
    assert_eq!(out.printed, "40\nhello\n");
    // it ran to the end: a `main` run has no answer to show
    assert_eq!(out.evaluation, Some(Evaluation::Opaque));
}

/// A package with a trait, an instance of it, and a type of its own.
const SHOWS: &str = "@pub\ntrait Describe (a : Type) where\n  describe : a -> String\n\n\
                     @pub\ninstance Describe Int where\n  describe n = showInt n\n\n\
                     @pub\ndata Shape = Square | Circle\n";

#[test]
fn another_packages_instances_are_found() {
    let shows = library("Shows", SHOWS, &[], &[], 1);
    let out = program("use Shows (Describe, describe)\n\ndescribe 42\n", &[&shows], &[("Shows", &shows)]);
    assert!(out.diagnostics.is_empty(), "{:#?}", diags(&out));
    assert_eq!(out.evaluation, Some(Evaluation::Value("\"42\"".into())));
}

#[test]
fn an_instance_lives_with_its_trait_or_its_type() {
    let shows = library("Shows", SHOWS, &[], &[], 1);
    // the trait is another package's, and so is the type: an orphan
    let orphan = program(
        "use Shows (Describe, describe, Shape)\nuse Shows.Shape.*\n\ninstance Describe Shape where\n  describe s = \"a shape\"\n\n1\n",
        &[&shows],
        &[("Shows", &shows)],
    );
    assert!(diags(&orphan).iter().any(|d| d.starts_with("an instance Describe Shape cannot be here")), "{:#?}", diags(&orphan));
    // the type is this package's: it lives with it
    let own = program(
        "use Shows (Describe, describe)\n\ndata Color = Red\n\nuse Color.*\n\ninstance Describe Color where\n  describe c = \"red\"\n\ndescribe Red\n",
        &[&shows],
        &[("Shows", &shows)],
    );
    assert!(own.diagnostics.is_empty(), "{:#?}", diags(&own));
    assert_eq!(own.evaluation, Some(Evaluation::Value("\"red\"".into())));
    // and a named one may live anywhere, given by hand
    let named = program(
        "use Shows (Describe, describe, Shape)\nuse Shows.Shape.*\n\ninstance mine : Describe Shape where\n  describe s = \"mine\"\n\ndescribe @{mine} Square\n",
        &[&shows],
        &[("Shows", &shows)],
    );
    assert!(named.diagnostics.is_empty(), "{:#?}", diags(&named));
}

#[test]
fn a_packages_types_are_its_own() {
    // two packages each declaring a `Shape` have two types
    let a = library("A", "@pub\ndata Shape = Circle Int\n", &[], &[], 1);
    let b = library("B", "@pub\ndata Shape = Circle Int\n\n@pub\nradius : Shape -> Int\nradius s = case s of\n  Shape.Circle r -> r\n", &[], &[], 2);
    let out = program("use A (Shape)\nuse B (radius)\n\nradius (Shape.Circle 1)\n", &[&a, &b], &[("A", &a), ("B", &b)]);
    assert_eq!(diags(&out), ["type mismatch: expected Shape, but this has type Shape"]);
}

#[test]
fn a_program_runs_from_compiled_packages_alone() {
    // what a build does when nothing changed: every package, the program's
    // own too, read back compiled, linked, and run
    let util = library("Util", UTIL, &[], &[], 1);
    let root = "use Util (double)\n\nmain () = printInt (double 21)\n";
    let deps = Deps { all: &[&util], direct: &[("Util", &util)], first_unique: slot_start(2), parts: None, tests: None };
    let out = pipeline::check_package_with(&package("App", root), deps, &OPTIONS, true);
    assert!(out.diagnostics.is_empty(), "{:#?}", diags(&out));
    assert!(out.evaluation.is_none(), "only checked");
    let app = out.checked.and_then(|c| c.compiled).expect("compiled");
    assert!(app.main);
    let out = pipeline::run_compiled(&[&util, &app], &OPTIONS, Vec::new());
    assert!(out.diagnostics.is_empty(), "{:#?}", diags(&out));
    assert_eq!(out.printed, "42\n");
    assert!(out.ran_main);
    // and a program with an expression shows its value
    let out = pipeline::check_package_with(&package("App", "use Util (double)\n\ndouble 4\n"), deps, &OPTIONS, true);
    let app = out.checked.and_then(|c| c.compiled).expect("compiled");
    let out = pipeline::run_compiled(&[&util, &app], &OPTIONS, Vec::new());
    assert_eq!(out.body_type.as_deref(), Some("Int"));
    assert!(matches!(&out.evaluation, Some(Evaluation::Value(v)) if v == "8"), "{:?}", out.evaluation);
}

#[test]
fn a_compiled_package_survives_being_saved() {
    // a build keeps compiled packages on disk between runs
    let util = library("Util", UTIL, &[], &[], 1);
    let bytes = postcard::to_stdvec(&util).expect("serializes");
    let back: CompiledPackage = postcard::from_bytes(&bytes).expect("deserializes");
    let out = program("use Util (double, greeting)\n\nmain () = let a = printInt (double 21) in putStrLn greeting\n", &[&back], &[("Util", &back)]);
    assert!(out.diagnostics.is_empty(), "{:#?}", diags(&out));
    assert_eq!(out.printed, "42\nhello\n");
}


#[test]
fn an_associated_type_is_read_off_another_packages_instance() {
    // `Elem (List Int)` is what the library's instance says, and its method
    // is found for the program as any other is
    let lib = library("Coll", "@pub
trait Container (c : Type) where
  Elem : Type
  first : c -> Maybe Elem

instance Container (List Int) where
  Elem = Int
  first xs = case xs of
    Nil -> Nothing
    (x :: r) -> Just x
", &[], &[], 1);
    let out = program("use Coll (Container, Elem, first)

e : Elem (List Int)
e = 3

(e, first (1 :: Nil))
", &[&lib], &[("Coll", &lib)]);
    assert!(out.diagnostics.is_empty(), "{:#?}", diags(&out));
    assert_eq!(out.evaluation, Some(Evaluation::Value("(3, Just 1)".into())));
}

// A fixity goes with the package that declares it: `<+>` binds looser than
// `*` in the program as in the package, and not as `infixl 9`, as an
// operator nothing declares would.
#[test]
fn a_packages_fixities_hold_in_the_packages_that_depend_on_it() {
    let ops = library("Ops", "infixl 6 <+>\n\n@pub\n(<+>) : Int -> Int -> Int\na <+> b = a * 10 + b\n", &[], &[], 1);
    assert_eq!(ops.fixities.len(), 1);
    let out = program("use Ops ((<+>))\n\nmain () = printInt (1 <+> 2 * 3)\n", &[&ops], &[("Ops", &ops)]);
    assert!(out.diagnostics.is_empty(), "{:#?}", diags(&out));
    assert_eq!(out.printed, "16\n");
}

/// A recursion inside a package's function is told from itself, given
/// something else, in a program that uses it too; and runs.
#[test]
fn a_recursion_inside_another_packages_function_is_known_by_what_it_is_given() {
    let source = "@pub\ndata Nat = Z | S Nat\n\nuse Nat.*\n\n@pub\ndata Eq : Nat -> Nat -> Type where\n  Refl : {x : Nat} -> Eq x x\n\n\
                  @pub\ndata Sg : Nat -> Type where\n  Sg : {t : Nat} -> (r : Nat) -> Eq r t -> Sg t\n\n\
                  @pub\nk : (t : [] Nat) -> Nat -> Sg t\nk t n = g n\n  where\n    g : Nat -> Sg t\n    g Z = Sg.Sg t Eq.Refl\n    g (S m) = g m\n";
    let util = library("Util", source, &[], &[], 1);
    let uses = "use Util (Nat, Eq, Sg, k)\nuse Util.Nat.*\nuse Util.Eq.*\n\nsnd : {t : [] Nat} -> (s : Sg t) -> Eq (case s of { Sg.Sg r p -> r }) t\nsnd (Sg.Sg r p) = p\n\n";
    let run = |rest: &str| program(&format!("{uses}{rest}"), &[&util], &[("Util", &util)]);
    let out = run("int : Nat -> Int\nint Z = 0\nint (S n) = 1 + int n\n\nmain () = printInt (case k (S (S Z)) (S Z) of { Sg.Sg r p -> int r })\n");
    assert_eq!((diags(&out), &*out.printed), (Vec::new(), "2\n"));
    let out = run("trans : {x y z : [] Nat} -> Eq x y -> Eq x z -> Eq y z\ntrans Refl Refl = Refl\n\nclash : Eq Z (S Z)\nclash = trans (snd (k Z Z)) (snd (k (S Z) Z))\n");
    assert!(diags(&out).len() == 1 && diags(&out)[0].starts_with("type mismatch: "), "{:#?}", diags(&out));
}

/// What a package's function gives to a recursion inside it is seen to get
/// there in a program that uses it: one given the definition it is used in,
/// which is not looked into there, may call it with anything.
#[test]
fn another_package_hides_no_call_in_a_recursion_of_its_own() {
    let source = "@pub\ndata Void\n\n@pub\ndata Nat = Z | S Nat\n\nuse Nat.*\n\n\
                  @pub\ncall : {a : Type} -> (Nat -> a) -> Nat -> a\ncall k n = go n\n  where\n    go : Nat -> a\n    go Z = k n\n    go (S m) = go m\n\n\
                  @pub\neach : (Nat -> Nat) -> Nat -> Nat\neach k Z = Z\neach k (S n) = k n\n";
    let util = library("Util", source, &[], &[], 1);
    let run = |rest: &str| program(&format!("use Util (Nat, Void, call, each)\nuse Util.Nat.*\n\n{rest}"), &[&util], &[("Util", &util)]);
    let out = run("f : Nat -> Void\nf n = call f n\n\nbad : Void\nbad = f Z\n");
    assert_eq!(diags(&out), ["f may not terminate: no argument gets smaller on every round of its recursion, so it has the effect Div"]);
    let out = run("f : Nat -> Nat\nf n = each f n\n\ng : Nat -> Nat\ng n = call (\\x -> x) n\n\nint : Nat -> Int\nint Z = 0\nint (S n) = 1 + int n\n\nmain () = printInt (int (g (S (S (f Z)))))\n");
    assert_eq!((diags(&out), &*out.printed), (Vec::new(), "2\n"));
}
