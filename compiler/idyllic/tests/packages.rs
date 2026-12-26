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
    PackageSource { name: name.into(), version: None, linear: false, modules: vec![ModuleFile { path: Vec::new(), file, text: root.into() }], cfg: Default::default(), root: None }
}

/// Compile a library against what it depends on.
/// The first unique of package slot `slot`: above Std's, which every
/// package depends on, as the build tool places packages after it.
fn slot_start(slot: usize) -> usize {
    idyllic::stdlib::compiled().uniques.end.div_ceil(CHUNK) * CHUNK + slot * CHUNK
}

fn library(name: &str, root: &str, all: &[&CompiledPackage], direct: &[(&str, &CompiledPackage)], slot: usize) -> CompiledPackage {
    let out = pipeline::compile_package_with(&package(name, root), Deps { all, direct, first_unique: slot_start(slot), parts: None, tests: None, extracting: false, debug_info: None, parallel_parts: false }, &OPTIONS);
    assert!(out.diagnostics.is_empty(), "{name}: {:#?}", diags(&out));
    out.checked.and_then(|c| c.compiled).expect("a package that checks is compiled")
}

fn program(root: &str, all: &[&CompiledPackage], direct: &[(&str, &CompiledPackage)]) -> pipeline::Output {
    let deps = Deps { all, direct, first_unique: slot_start(9), parts: None, tests: None, extracting: false, debug_info: None, parallel_parts: false };
    pipeline::run_package_with(&package("App", root), deps, &OPTIONS, Vec::new())
}

const UTIL: &str = "@pub\ndouble : Int -> Int\ndouble n = n * 2\n\n\
                    @pub\ndata Nat = Z | S Nat\n\nuse Nat.*\n\n\
                    @pub\nplus : Nat -> Nat -> Nat\nplus Z m = m\nplus (S n) m = S (plus n m)\n\n\
                    @pub\ngreeting : String\ngreeting = \"hello\"\n\n\
                    secret : Int\nsecret = 7\n";

/// A trait's default is its library's code, and what an instance that takes
/// it as it is does. One that goes round is found, by whatever of the
/// prelude's it does so; or the instance would be a proof of anything.
#[test]
fn a_default_of_another_package_that_goes_round_is_refused() {
    let magic = |gives: &str, one: &str| {
        let lib = format!("use Std.Void (Void)\n\n@pub\ntrait Magic (a : Type) where\n  size : a -> Int\n  one : a -> Int -> {gives}\n  one x n{one}\n");
        library("Lib", &lib, &[], &[], 0)
    };
    let instance = "use Lib (Magic, one)\nuse Std.Void (Void)\n\ndata A = A\n\ninstance Magic A where\n  size x = 1\n\n";
    for one in [
        "\n    | size x < n = one x n\n    | otherwise = one x n",
        " = if size x < n then one x n else one x n",
        " = if n == size x then one x n else one x (n + 1)",
        " = n |> one x",
        " = one x (intMax n)\n\nintMax : Int -> Int\nintMax n = if n > 3 then n else 3",
    ] {
        let lib = magic("Void", one);
        let said = diags(&program(&format!("{instance}bad : Void\nbad = one A 1\n\n1\n"), &[&lib], &[("Lib", &lib)]));
        assert!(said.iter().any(|m| m.contains("instance Magic A may not terminate")), "{one}: {said:?}");
    }
    // and one that does not, by the same, is not
    for one in ["\n    | size x < n = n\n    | otherwise = size x", " = n |> (\\m -> if m == size x then 5 else m)"] {
        let lib = magic("Int", one);
        let out = program(&format!("{instance}one A 5\n"), &[&lib], &[("Lib", &lib)]);
        assert!(out.diagnostics.is_empty(), "{one}: {:?}", diags(&out));
        assert!(matches!(&out.evaluation, Some(Evaluation::Value(v)) if v == "5"), "{one}: {:?}", out.evaluation);
    }
}

/// Each program of the corpora of type families and of idioms, and one in three
/// of those written by hand, compiled as a package and linked from what that gave
/// alone, as a build does with a directory, is what it is as a file: refused
/// for the same reason, or Cut that does the same, each value held as what
/// takes it says.
#[test]
fn a_program_is_the_same_as_a_package() {
    let read = |corpus: &str| corpus.replace("\r\n", "\n").split("\n%%%\n").map(String::from).collect::<Vec<_>>();
    let mut programs = read(include_str!("corpus/families.txt"));
    programs.extend(read(include_str!("corpus/idioms.txt")));
    programs.extend(read(include_str!("corpus/handwritten.txt")).into_iter().step_by(3));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let found = std::sync::Mutex::new((0, Vec::new()));
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(2, |n| n.get().min(4)) {
            // (checking recurses, so on a stack of the size the compiler has)
            let worker = std::thread::Builder::new().stack_size(64 << 20).spawn_scoped(s, || {
                while let Some(src) = programs.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    let Some(wrong) = differs_as_a_package(src) else { continue };
                    let mut found = found.lock().expect("no worker panicked");
                    found.0 += 1;
                    found.1.extend(wrong);
                }
            });
            worker.expect("a thread");
        }
    });
    let (ran, wrong) = found.into_inner().expect("no worker panicked");
    assert!(wrong.is_empty(), "{} of {ran}:\n{}", wrong.len(), wrong.join("\n\n"));
    assert!(ran > 300, "only {ran} programs");
}

/// How a program differs as a package from what it is as a file, if it does;
/// nothing at all for one that does not check.
fn differs_as_a_package(src: &str) -> Option<Option<String>> {
    use idyllic_cut::{parse, run};
    let alone = pipeline::compile(src, &OPTIONS);
    if alone.has_errors() {
        return None;
    }
    let deps = Deps { all: &[], direct: &[], first_unique: slot_start(1), parts: None, tests: None, extracting: false, debug_info: None, parallel_parts: false };
    let out = pipeline::compile_package_with(&package("Main", src), deps, &OPTIONS);
    let Some(compiled) = out.checked.and_then(|c| c.compiled) else {
        return Some(Some(format!("does not check as a package:\n{src}")));
    };
    let linked = pipeline::link_compiled(&[&compiled], &OPTIONS);
    let does = |out: &pipeline::Output| match &out.cut {
        Some(cut) => format!("{:?}", run::run(&parse::program(cut).expect("Cut"), 300_000)),
        None => format!("{:?}", out.not_lowered),
    };
    let (as_file, as_package) = (does(&alone), does(&linked));
    Some((as_file != as_package).then(|| format!("{as_file}, and as a package {as_package}:\n{src}")))
}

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
    let deps = Deps { all: &[&util], direct: &[("Util", &util)], first_unique: slot_start(2), parts: None, tests: None, extracting: false, debug_info: None, parallel_parts: false };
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
fn what_c_may_call_is_kept_when_linked_from_compiled_packages() {
    // a library of bindings that exports, and a plugin over it that exports
    // too, read back compiled and linked, as a build links them: both are
    // what C may call, though nothing in the program calls either
    let bindings = library("Bindings", "@export\nversion : (u : ()) -> Int32\nversion u = 3\n", &[], &[], 1);
    let root = "@export\ntwice : (n : Int32) -> Int32\ntwice n = n * 2\n";
    let deps = Deps { all: &[&bindings], direct: &[("Bindings", &bindings)], first_unique: slot_start(2), parts: None, tests: None, extracting: false, debug_info: None, parallel_parts: false };
    let out = pipeline::check_package_with(&package("Plugin", root), deps, &OPTIONS, true);
    assert!(out.diagnostics.is_empty(), "{:#?}", diags(&out));
    let plugin = out.checked.and_then(|c| c.compiled).expect("compiled");
    let out = pipeline::link_compiled(&[&bindings, &plugin], &OPTIONS);
    assert!(out.not_lowered.is_empty(), "{:#?}", out.not_lowered);
    let cut = out.cut.expect("lowered");
    let exports: Vec<&str> = cut.lines().filter(|l| l.starts_with("export ")).collect();
    assert_eq!(exports.len(), 2, "{cut}");
    assert!(exports.iter().any(|l| l.starts_with("export \"twice\"")) && exports.iter().any(|l| l.starts_with("export \"version\"")), "{exports:?}");
    assert!(idyllic::runtime::is_library(&cut));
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

/// A codata type and its destructors cross a package as a data type and its
/// constructors do: observed by `.D` and by path, built by `cocase`, and
/// defined by copatterns, in the package that uses them (docs/CODATA.md).
#[test]
fn a_codata_type_is_observed_and_built_in_another_package() {
    let streams = library(
        "Streams",
        "@pub\ncodata Stream (a : Type) where\n  Head : Stream a -> a\n  Tail : Stream a -> Stream a\n\n\
         @pub\n@terminating\nfrom : Int -> Stream Int\n(from n).Head = n\n(from n).Tail = from (n + 1)\n",
        &[],
        &[],
        1,
    );
    let out = program(
        "use Streams (Stream, from)\nuse Streams.Stream.*\n\n\
         @terminating\nevens : Int -> Stream Int\nevens n = cocase\n  Head -> n\n  Tail -> evens (n + 2)\n\n\
         main () = printInt ((from 1).Tail.Head + Stream.Head (evens 4).Tail)\n",
        &[&streams],
        &[("Streams", &streams)],
    );
    assert!(out.diagnostics.is_empty(), "{:#?}", diags(&out));
    let cut = out.cut.as_deref().unwrap_or_default();
    assert!(cut.contains("cocase"), "{cut}");
    match out.evaluation.as_ref() {
        Some(Evaluation::Failed(why)) if why.contains("glade") => {}
        _ => assert_eq!(out.printed, "8\n"),
    }
}

/// A recursion inside another package's definition is another for each thing
/// that is given, hides nothing of it, and is of the universe it says.
#[test]
fn a_recursion_inside_another_packages_definition_is_known_by_what_is_around_it() {
    let within = |f: &str, params: &str, ty: &str, zero: &str| {
        format!("@pub\n{f} : {params} -> Nat -> {ty}\n{f} t n = g n\n  where\n    g : Nat -> {ty}\n    g Z = {zero}\n    g (S m) = g m\n\n")
    };
    let lib = format!(
        "@pub\ndata Nat = Z | S Nat\n\nuse Nat.*\n\n@pub\ndata Same : Nat -> Nat -> Type where\n  Refl : {{x : Nat}} -> Same x x\n\n{}{}{}",
        within("neg", "(t : Type)", "Type", "t -> ()"),
        within("big", "(t : Type)", "Type 1", "Type"),
        within("at", "(t : Nat)", "Nat", "t"),
    );
    let lib = library("Lib", &lib, &[], &[], 1);
    let says = |src: &str| diags(&program(&format!("use Lib (Nat, Same, neg, big, at)\n\nuse Nat.*\n\n{src}"), &[&lib], &[("Lib", &lib)]));
    assert_eq!(
        says("data D = MkD ((n : Nat) -> neg D n)\n"),
        ["D is not strictly positive: it appears under a type it is not known to be positive in, in this field of MkD"]
    );
    assert_eq!(
        says("data D : Type where\n  MkD : (n : Nat) -> big Nat n -> D\n"),
        ["field too large for its data type: this field's type lives in Type 1, but D lives in Type"]
    );
    assert_eq!(
        says("same : (n : Nat) -> Same (at Z n) (at (S Z) n)\nsame n = Same.Refl\n"),
        ["type mismatch: expected Same (g Z n) (g (S Z) n), but this has type Same (g Z n) (g Z n)"]
    );
    assert_eq!(says("same : (n : Nat) -> Same (at Z n) (at Z n)\nsame n = Same.Refl\n"), [""; 0]);
    assert_eq!(says("data D : Type where\n  MkD : (n : Nat) -> neg Nat n -> D\n"), [""; 0]);
}
