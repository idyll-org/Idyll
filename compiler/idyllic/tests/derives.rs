//! Derives written in Idyll (docs/ELAB.md): `@derive(Names)` runs
//! `deriveNames`, a function of a package the program depends on, while the
//! program is compiled, and what it writes is checked like the rest.
//!
//! What the programs compute is found with the reference interpreter, which
//! needs no runtime.

use idyllic::pipeline::{self, CompiledPackage, Deps, ModuleFile, Options, PackageSource};
use idyllic_diagnostics::OutputStyle;

const OPTIONS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

const CHUNK: usize = 1 << 16;

fn slot_start(slot: usize) -> usize {
    idyllic::stdlib::compiled().uniques.end.div_ceil(CHUNK) * CHUNK + slot * CHUNK
}

fn package(name: &str, root: &str) -> PackageSource {
    let file = format!("{name}/src/Lib.idl");
    PackageSource { name: name.into(), version: None, linear: false, modules: vec![ModuleFile { path: Vec::new(), file, text: root.into() }], cfg: Default::default(), root: None }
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

/// The package of derives these programs use.
fn derives() -> CompiledPackage {
    let deps = Deps { all: &[], direct: &[], first_unique: slot_start(0), parts: None, tests: None, extracting: false, debug_info: None, parallel_parts: false };
    let out = pipeline::compile_package_with(&package("Derives", DERIVES), deps, &OPTIONS);
    assert!(out.diagnostics.is_empty(), "{:#?}", diags(&out));
    out.checked.and_then(|c| c.compiled).expect("a package that checks is compiled")
}

/// `root`, compiled against the derives: what was said, and the package if it
/// checked.
fn compile(root: &str) -> (pipeline::Output, Option<CompiledPackage>, CompiledPackage) {
    let lib = derives();
    let deps = Deps { all: &[&lib], direct: &[("Derives", &lib)], first_unique: slot_start(1), parts: None, tests: None, extracting: false, debug_info: None, parallel_parts: false };
    let mut out = pipeline::check_package_with(&package("App", root), deps, &OPTIONS, true);
    let compiled = out.checked.take().and_then(|c| c.compiled);
    (out, compiled, lib)
}

/// What `root`'s expression computes, as the REPL shows it.
fn value(root: &str) -> String {
    let (out, app, lib) = compile(root);
    assert!(!out.diagnostics.iter().any(|d| d.is_error()), "{:#?}", diags(&out));
    let app = app.expect("compiled");
    let linked = pipeline::link_compiled(&[&lib, &app], &OPTIONS);
    let checked = linked.checked.expect("linked");
    let outcome = idyll_eval::evaluate(&checked, 100_000_000).expect("an expression").expect("it runs");
    outcome.answer.expect("plain data")
}

fn errors(root: &str) -> Vec<String> {
    let (out, _, _) = compile(root);
    out.diagnostics.iter().filter(|d| d.is_error()).map(|d| d.labels.first().map_or(d.message.clone(), |l| format!("{}: {}", d.message, l.message))).collect()
}

const DERIVES: &str = r#"
use Std.Elab (Data, Decl, Elab, Ctor, Clause, Pat, Term, Lit)
use Std.Elab.Term.*
use Std.Elab.Name.*
use Std.Elab.Clause.*
use Std.Elab.Decl.*
use Std.Elab as E

-- `countT`, how many constructors `T` has, and `nameOfT`, each one's name,
-- or what its `@label(..)` says
@pub
deriveNames : Data -> List Decl ! Elab
deriveNames d =
  let
    t = E.dataName d
    pub = E.visibilityAttrs (E.dataVisibility d)
  in Sig pub ("count" ++ t) (local "Int")
    :: Def ("count" ++ t) (Clause Nil (E.int (len (E.dataCtors d))) :: Nil)
    :: E.fun pub ("nameOf" ++ t) (E.arrow (E.dataType d) (local "String")) (clauses t (E.dataCtors d))

local : String -> Term
local x = Var (Local x)

len : List Ctor -> Int
len Nil = 0
len (c :: rest) = 1 + len rest

clauses : String -> List Ctor -> List Clause ! Elab
clauses t Nil = Nil
clauses t (c :: rest) = Clause (Pat.Con (Local (t ++ "." ++ E.ctorName c)) (wilds (E.ctorFields c)) :: Nil) (E.str (label c)) :: clauses t rest

wilds : List Term -> List Pat
wilds Nil = Nil
wilds (f :: rest) = Pat.Wild :: wilds rest

label : Ctor -> String ! Elab
label c = case E.attrsNamed "label" (E.ctorAttrs c) of
  Nil -> E.ctorName c
  (E.Lit.Str s :: Nil) :: more -> s
  _ -> E.failAt (E.ctorName c) "@label takes one string"

-- `fieldsT : String`, the first constructor's fields as reflected and
-- rendered again: what a derive is given of a type
@pub
deriveFields : Data -> List Decl ! Elab
deriveFields d = case E.dataCtors d of
  Nil -> E.fail "no constructors"
  c :: rest -> Source ("fields" ++ E.dataName d ++ " : String\nfields" ++ E.dataName d ++ " = " ++ E.renderLit (E.Lit.Str (joined (E.ctorFields c)))) :: Nil

joined : List Term -> String
joined Nil = ""
joined (t :: Nil) = E.renderTerm t
joined (t :: rest) = E.renderTerm t ++ " | " ++ joined rest

-- what a derive with a bug writes
@pub
deriveBroken : Data -> List Decl ! Elab
deriveBroken d = Source ("broken : Int\nbroken = \"not a number\"") :: Nil

-- helpers named apart, with `fresh`
@pub
deriveTwice : Data -> List Decl ! Elab
deriveTwice d =
  let
    go = E.fresh "go"
    t = E.dataName d
    w = E.warn ("twice is a toy")
  in Sig Nil go (E.arrow (local "Int") (local "Int"))
    :: Def go (Clause (Pat.Var "n" :: Nil) (App (App (E.global "Std.Num.Int.max") (local "n")) (E.int 2)) :: Nil)
    :: Sig Nil ("twice" ++ t) (local "Int")
    :: Def ("twice" ++ t) (Clause Nil (App (local go) (E.int 1)) :: Nil)
    :: Nil

-- not a derive at all
@pub
deriveWrong : Int -> Int
deriveWrong n = n
"#;

#[test]
fn a_derive_writes_declarations_that_are_checked_and_run() {
    let src = "use Derives (deriveNames)\n\n\
               @derive(Names, PartialEq)\n\
               data Shape a = @label(\"dot\") Dot | Circle Int | Box a a\n\n\
               (countShape, nameOfShape (Shape.Box 1 2), nameOfShape (Shape.Dot {Int}), Shape.Circle {Int} 1 == Shape.Circle 1)\n";
    assert_eq!(value(src), "(3, \"Box\", \"dot\", True)");
}

#[test]
fn a_derive_is_found_through_the_modules_uses() {
    // by a qualified `use`, and inside a module written in the file
    let src = "use Derives as D\nuse D (deriveNames)\n\n\
               module Inner where\n  @derive(Names)\n  @pub data Light = Red | Green\n\n\
               Inner.countLight\n";
    assert_eq!(value(src), "2");
}

#[test]
fn a_derive_sees_grades_effects_and_attributes() {
    let src = "use Derives (deriveFields)\n\n\
               @derive(Fields)\n\
               data Op = Op ((x : [1] Int) -> Int ! {Div}) (List (Maybe String))\n\n\
               fieldsOp\n";
    assert_eq!(value(src), "\"(x : [1] Int) -> Int ! {Div} | (List (Maybe String))\"");
}

#[test]
fn fresh_names_and_global_names_do_not_clash_with_the_modules() {
    // the module's own `go` and `max` are not what the derive's mean
    let src = "use Derives (deriveTwice)\n\n\
               go : Int -> Int\ngo n = 100\n\n\
               max : Int -> Int -> Int\nmax a b = 0 - 1\n\n\
               @derive(Twice)\ndata T = A\n\n\
               (twiceT, go 1)\n";
    assert_eq!(value(src), "(2, 100)");
    let (out, _, _) = compile(src);
    assert!(diags(&out).iter().any(|d| d.contains("derive Twice: twice is a toy")), "{:#?}", diags(&out));
}

#[test]
fn a_derive_that_gives_up_says_where() {
    let src = "use Derives (deriveNames)\n\n@derive(Names)\ndata T = @label(1) A | B\n\n1\n";
    assert_eq!(errors(src), ["derive Names: @label takes one string: @label takes one string"]);
    let (out, _, _) = compile(src);
    let at = out.diagnostics[0].primary_span();
    assert_eq!(&src[at.range()], "A", "reported at the constructor");
}

#[test]
fn a_derive_that_is_not_in_scope_or_not_a_derive_is_reported() {
    let missing = errors("@derive(Names)\ndata T = A\n\n1\n");
    assert_eq!(missing, ["no derive deriveNames in scope for @derive(Names): this runs deriveNames, which is not in scope here"]);
    let wrong = errors("use Derives (deriveWrong)\n\n@derive(Wrong)\ndata T = A\n\n1\n");
    assert_eq!(wrong.len(), 1, "{wrong:#?}");
    assert!(wrong[0].starts_with("@derive(Wrong) could not run deriveWrong"), "{wrong:#?}");
}

#[test]
fn what_a_derive_writes_is_checked_in_a_file_of_its_own() {
    let src = "use Derives (deriveBroken)\n\n@derive(Broken)\ndata T = A\n\n1\n";
    let (out, _, _) = compile(src);
    let error = out.diagnostics.iter().find(|d| d.is_error()).expect("an error");
    let (file, _) = out.sources.locate(error.primary_span().start).expect("located");
    assert_eq!(out.sources.file(file).name, "<derived Broken for T>");
}

#[test]
fn a_constructors_cfg_and_its_attributes_for_a_derive_go_together() {
    // `@cfg` before or after the attributes a derive reads; a constructor
    // `@cfg` leaves out takes its attributes with it (`fast` is not on)
    let src = "use Derives (deriveNames)\n\n\
               @derive(Names)\n\
               data T = @label(\"a\") A | @cfg(fast) @label(\"t\") Turbo | @label(\"b\") @cfg(not(fast)) B\n\n\
               (countT, nameOfT T.A, nameOfT T.B)\n";
    assert_eq!(value(src), "(2, \"a\", \"b\")");
    let sigs = "use Derives (deriveNames)\n\n\
                @derive(Names)\n\
                data T : Type where\n  @label(\"a\") A : T\n  @cfg(fast)\n  @label(\"t\") Turbo : T\n  @label(\"b\") @cfg(any(not(fast), test)) B : T\n\n\
                (countT, nameOfT T.B)\n";
    assert_eq!(value(sigs), "(2, \"b\")");
    // nor is `@cfg` ever an attribute only a derive reads
    let plain = errors("data T = A | @cfg(fast) B\n\n@cfg(fast)\nf : Int\nf = 1\n\n1\n");
    assert!(plain.is_empty(), "{plain:#?}");
    // and what a constructor left out had is not reported
    let gone = errors("data T = A | @cfg(fast) @label(\"x\") B\n\n1\n");
    assert!(gone.is_empty(), "{gone:#?}");
}

#[test]
fn attributes_are_kept_only_for_a_derive() {
    let ctor = errors("data T = @label(\"a\") A\n\n1\n");
    assert_eq!(ctor.len(), 1);
    assert!(ctor[0].contains("@label is not an attribute Idyll reads"), "{ctor:#?}");
    let item = errors("@label(\"a\")\nf : Int\nf = 1\n\n1\n");
    assert!(item[0].contains("@label is not an attribute Idyll knows"), "{item:#?}");
    // the compiler's own derives read no attributes
    let builtin = errors("@derive(PartialEq)\ndata T = @label(\"a\") A\n\n1\n");
    assert!(builtin[0].contains("@label is not an attribute Idyll reads"), "{builtin:#?}");
}

#[test]
fn allow_is_the_linters_and_the_compiler_passes_it_over() {
    let allowed = errors("@allow(\"guards\", \"let-chain\")\nf : Int -> Int\nf n = if n < 0 then 0 else n\n\nf 1\n");
    assert!(allowed.is_empty(), "{allowed:#?}");
    // on a data type with a derive it is not the derive's
    let data = errors("@allow(\"ctor-prefix\")\n@derive(PartialEq)\ndata T = TA | TB\n\n1\n");
    assert!(data.is_empty(), "{data:#?}");
    let number = errors("@allow(1)\nf : Int\nf = 1\n\n1\n");
    assert!(number[0].contains("@allow takes the names of lints"), "{number:#?}");
    let bare = errors("@allow\nf : Int\nf = 1\n\n1\n");
    assert!(bare[0].contains("@allow takes the names of lints"), "{bare:#?}");
}

#[test]
fn reflect_is_a_derive_of_the_standard_library() {
    let src = "use Std.Macro (deriveReflect)\nuse Std.Macro as M\n\n\
               @derive(Reflect, PartialEq)\n\
               data Shape a = Dot | Circle Int | Box a (List a)\n\n\
               (M.readDatum (M.datumOf (Shape.Box \"lid\" (\"a\" :: Nil))) == Ok (Shape.Box \"lid\" (\"a\" :: Nil)), case (M.readDatum (M.Datum.Tag \"Circle\" Nil) : Result String (Shape Int)) of { Ok s -> \"read\"; Err e -> e })\n";
    assert_eq!(value(src), "(True, \"expected a Shape, not Circle\")");
}

