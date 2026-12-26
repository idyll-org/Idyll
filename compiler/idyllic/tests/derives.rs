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
@derive_macro(Names)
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
@derive_macro(Fields)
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
@derive_macro(Broken)
deriveBroken : Data -> List Decl ! Elab
deriveBroken d = Source ("broken : Int\nbroken = \"not a number\"") :: Nil

-- helpers named apart, with `fresh`
@pub
@derive_macro(Twice)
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

-- a derive and a type of one name, in namespaces of their own
@pub
data Tag = Tag Int

@pub
@derive_macro(Tag)
tagged : Data -> List Decl ! Elab
tagged d = Source ("@pub\ntagOf" ++ E.dataName d ++ " : Derives.Tag\ntagOf" ++ E.dataName d ++ " = Derives.Tag.Tag " ++ showInt (len (E.dataCtors d))) :: Nil

-- two that each write an instance, at the same place in their text
@pub
trait Size a where
  size : a -> Int

@pub
@derive_macro(Size)
deriveSize : Data -> List Decl ! Elab
deriveSize d = Source ("instance Derives.Size " ++ E.dataName d ++ " where\n  size x = " ++ showInt (len (E.dataCtors d))) :: Nil

@pub
trait Label a where
  labelled : a -> String

@pub
@derive_macro(Label)
deriveLabel : Data -> List Decl ! Elab
deriveLabel d = Source ("instance Derives.Label " ++ E.dataName d ++ " where\n  labelled x = " ++ E.renderLit (E.Lit.Str (E.dataName d))) :: Nil

-- one nobody else may have
@derive_macro(Hidden)
hidden : Data -> List Decl ! Elab
hidden d = Nil

-- a type anyone may have, whose derive nobody may
@pub
data Half = Half

@derive_macro(Half)
half : Data -> List Decl ! Elab
half d = Nil

-- not a derive at all
@pub
@derive_macro(Wrong)
deriveWrong : Int -> Int
deriveWrong n = n
"#;

#[test]
fn a_derive_writes_declarations_that_are_checked_and_run() {
    let src = "use Derives (Names)\n\n\
               @derive(Names, PartialEq)\n\
               data Shape a = @label(\"dot\") Dot | Circle Int | Box a a\n\n\
               (countShape, nameOfShape (Shape.Box 1 2), nameOfShape (Shape.Dot {Int}), Shape.Circle {Int} 1 == Shape.Circle 1)\n";
    assert_eq!(value(src), "(3, \"Box\", \"dot\", True)");
}

#[test]
fn a_derive_is_found_through_the_modules_uses() {
    // by a qualified `use`, and inside a module written in the file
    let src = "module Inner where\n  use Derives as D\n  use D (Names)\n\n  @derive(Names)\n  @pub data Light = Red | Green\n\n\
               Inner.countLight\n";
    assert_eq!(value(src), "2");
}

#[test]
fn a_derive_sees_grades_effects_and_attributes() {
    let src = "use Derives (Fields)\n\n\
               @derive(Fields)\n\
               data Op = Op ((x : [1] Int) -> Int ! {Div}) (List (Maybe String))\n\n\
               fieldsOp\n";
    assert_eq!(value(src), "\"(x : [1] Int) -> Int ! {Div} | (List (Maybe String))\"");
}

#[test]
fn fresh_names_and_global_names_do_not_clash_with_the_modules() {
    // the module's own `go` and `max` are not what the derive's mean
    let src = "use Derives (Twice)\n\n\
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
    let src = "use Derives (Names)\n\n@derive(Names)\ndata T = @label(1) A | B\n\n1\n";
    assert_eq!(errors(src), ["derive Names: @label takes one string: @label takes one string"]);
    let (out, _, _) = compile(src);
    let at = out.diagnostics[0].primary_span();
    assert_eq!(&src[at.range()], "A", "reported at the constructor");
}

/// The errors of `root`, each with its help.
fn helped(root: &str) -> Vec<(String, String)> {
    let (out, _, _) = compile(root);
    out.diagnostics.iter().filter(|d| d.is_error()).map(|d| (d.message.clone(), d.help.first().cloned().unwrap_or_default())).collect()
}

#[test]
fn a_derive_that_is_not_in_scope_or_not_a_derive_is_reported() {
    let missing = helped("@derive(Names)\ndata T = A\n\n1\n");
    assert_eq!(missing, [("no derive Names in scope".to_string(), "bring it in by its name: use Derives (Names)".to_string())]);
    let nowhere = helped("@derive(Nmaes)\ndata T = A\n\n1\n");
    assert_eq!(nowhere.len(), 1, "{nowhere:#?}");
    assert_eq!(nowhere[0].0, "no derive Nmaes in scope");
    assert!(nowhere[0].1.contains("@derive_macro(Nmaes)"), "{nowhere:#?}");
    let wrong = errors("use Derives (Wrong)\n\n@derive(Wrong)\ndata T = A\n\n1\n");
    assert_eq!(wrong.len(), 1, "{wrong:#?}");
    assert!(wrong[0].starts_with("@derive(Wrong) could not run deriveWrong"), "{wrong:#?}");
}

#[test]
fn a_derives_function_is_a_function_and_no_derive() {
    // importing the function a derive runs is importing a function
    let old = helped("use Derives (deriveNames)\n\n@derive(Names)\ndata T = A\n\n1\n");
    assert_eq!(old, [("no derive Names in scope".to_string(), "bring it in by its name: use Derives (Names)".to_string())]);
    // and importing the derive is not importing its function
    let function = errors("use Derives (Names)\n\nf = deriveNames\n\n1\n");
    assert_eq!(function, ["name not in scope: deriveNames: used here"]);
    // nor does a derive's name name a value
    let value = errors("use Derives (Names)\n\nf = Names\n\n1\n");
    assert_eq!(value, ["name not in scope: Names: used here"]);
}

#[test]
fn a_derive_comes_with_every_kind_of_use() {
    for (uses, derive) in [
        ("use Derives", "Names"),
        ("use Derives.*", "Names"),
        ("use Derives as D (Names)", "Names"),
        ("use Derives.Names", "Names"),
        ("use Derives as D", "D.Names"),
        ("", "Derives.Names"),
    ] {
        let src = format!("{uses}\n\n@derive({derive}, PartialEq)\ndata T = A | B\n\n(countT, T.A == T.B)\n");
        assert_eq!(value(&src), "(2, False)", "{src}");
    }
}

#[test]
fn a_derive_and_a_type_of_one_name_are_two_things() {
    // one `use` brings both
    let src = "use Derives (Tag)\n\n@derive(Tag)\ndata T = A | B\n\nn : Tag -> Int\nn (Tag.Tag k) = k\n\nn tagOfT\n";
    assert_eq!(value(src), "2");
    // a type of the module's own hides the type, not the derive
    let own = "use Derives (Names)\n\ndata Names = None\n\n@derive(Names)\ndata T = A | B\n\ncountT\n";
    assert_eq!(value(own), "2");
    // of the two, a `use` brings what it may
    let half = "use Derives (Half)\n\nh : Half\nh = Half.Half\n\n1\n";
    assert_eq!(value(half), "1");
    let private = errors("use Derives (Half)\n\n@derive(Half)\ndata T = A\n\n1\n");
    assert_eq!(private, ["no derive Half in scope: used here"]);
}

#[test]
fn a_private_derive_is_private() {
    let listed = errors("use Derives (Hidden)\n\n1\n");
    assert_eq!(listed, ["Hidden is private to Derives: used here"]);
    let path = errors("@derive(Derives.Hidden)\ndata T = A\n\n1\n");
    assert_eq!(path, ["Hidden is private to Derives: used here"]);
}

/// A package that gives on the derives of another, and one of its own of a
/// name the other has.
const GIVEN_ON: &str = "@pub\nuse Derives (Names, Tag)\n@pub\nuse Kit.Inner (Both)\nuse Std.Elab (Data, Decl, Elab)\n\n\
                        @pub\n@derive_macro(Fields)\nnone : Data -> List Decl ! Elab\nnone d = Nil\n\n\
                        module Inner where\n  use Std.Elab (Data, Decl, Elab)\n\n  @pub\n  data Both = Both\n\n  \
                        @pub(pkg)\n  @derive_macro(Both)\n  both : Data -> List Decl ! Elab\n  both d = Nil\n";

#[test]
fn a_derive_is_given_on_with_pub_use() {
    let lib = derives();
    let deps = Deps { all: &[&lib], direct: &[("Derives", &lib)], first_unique: slot_start(1), parts: None, tests: None, extracting: false, debug_info: None, parallel_parts: false };
    let out = pipeline::compile_package_with(&package("Kit", GIVEN_ON), deps, &OPTIONS);
    assert!(out.diagnostics.is_empty(), "{:#?}", diags(&out));
    let kit = out.checked.and_then(|c| c.compiled).expect("compiled");
    let check = |direct: &[(&str, &CompiledPackage)], src: &str| -> Vec<String> {
        let deps = Deps { all: &[&lib, &kit], direct, first_unique: slot_start(2), parts: None, tests: None, extracting: false, debug_info: None, parallel_parts: false };
        diags(&pipeline::check_package_with(&package("App", src), deps, &OPTIONS, true))
    };
    // though the package using it does not depend on the one that has it
    let through = check(&[("Kit", &kit)], "use Kit (Names)\n\n@derive(Names)\ndata T = A | B\n\ncountT\n");
    assert!(through.is_empty(), "{through:#?}");
    // a type given on does not give on the derive its package keeps
    let kept = check(&[("Kit", &kit)], "use Kit (Both)\n\n@derive(Both)\ndata T = A Both\n\n1\n");
    assert_eq!(kept, ["no derive Both in scope: used here"]);
    // the same derive by two ways is one derive
    let both = [("Derives", &lib), ("Kit", &kit)];
    let twice = check(&both, "use Kit (Names)\nuse Derives (Names)\n\n@derive(Names)\ndata T = A | B\n\ncountT\n");
    assert!(twice.is_empty(), "{twice:#?}");
    // two of one name are not
    let two = check(&both, "use Kit (Fields)\nuse Derives (Fields)\n\n@derive(Fields)\ndata T = A Int\n\n1\n");
    assert_eq!(two, ["two derives named Fields are in scope: Kit.Fields or Derives.Fields"]);
    let told = check(&both, "use Kit (Fields)\nuse Derives (Fields)\n\n@derive(Derives.Fields)\ndata T = A Int\n\nfieldsT\n");
    assert!(told.is_empty(), "{told:#?}");
}

/// IdyllBoot binds no derives, and what is numbered after one has to be
/// numbered the same in both.
#[test]
fn a_derive_takes_none_of_the_packages_numbers() {
    let numbers = |src: &str| {
        let deps = Deps { all: &[], direct: &[], first_unique: slot_start(0), parts: None, tests: None, extracting: false, debug_info: None, parallel_parts: false };
        let out = pipeline::compile_package_with(&package("Kit", src), deps, &OPTIONS);
        assert!(out.diagnostics.is_empty(), "{:#?}", diags(&out));
        out.checked.and_then(|c| c.compiled).expect("compiled").uniques
    };
    let with = "use Std.Elab (Data, Decl, Elab)\n\n@pub\n@derive_macro(None)\nnone : Data -> List Decl ! Elab\nnone d = Nil\n";
    assert_eq!(numbers(with), numbers(&with.replace("@derive_macro(None)\n", "")));
}

#[test]
fn a_derive_is_not_used_in_the_package_that_has_it() {
    let own = "use Std.Elab (Data, Decl, Elab)\n\n@derive_macro(None)\nnone : Data -> List Decl ! Elab\nnone d = Nil\n\n@derive(None)\ndata T = A\n\n1\n";
    assert_eq!(errors(own), ["the derive None is defined in this package: a derive is run while the package using it is compiled, so it comes from another"]);
}

#[test]
fn a_public_derive_of_the_packages_own_is_said_to_be_its_own() {
    let own = "module Kit where\n  use Std.Elab (Data, Decl, Elab)\n\n  @pub\n  @derive_macro(Mine)\n  mine : Data -> List Decl ! Elab\n  mine d = Nil\n\nuse Main.Kit (Mine)\n\n@derive(Mine)\n@pub\ndata T = A\n\n1\n".replace("Main.Kit", "App.Kit");
    let said = "the derive Mine is defined in this package: a derive is run while the package using it is compiled, so it comes from another";
    assert_eq!(errors(&own), [said]);
    assert_eq!(errors(&own.replace("@derive(Mine)", "@derive(Kit.Mine)")), [said]);
    // one of the package's own is not what is meant where another is there
    let both = "use Derives (Names)\nuse Std.Elab (Data, Decl, Elab)\n\n@derive_macro(Names)\nmine : Data -> List Decl ! Elab\nmine d = Nil\n\n@derive(Names)\ndata T = A | B\n\ncountT\n";
    assert_eq!(value(both), "2");
}

#[test]
fn a_derive_is_found_from_the_module_it_is_written_in() {
    // one token a macro writes in two modules, in scope in one of them
    let src = "use Derives (Names)\n\nmacro both where\n  ($d:ident) => @derive($d) data Q = Yy; module In where { @derive($d) @pub data Z = Zz }\n\nboth!(Names)\n\ncountQ\n";
    let said = errors(src);
    assert_eq!(said, ["no derive Names in scope: used here"], "{said:#?}");
}

#[test]
fn a_use_of_one_derive_says_what_is_wrong() {
    assert_eq!(errors("use Derives.Hidden\n\n1\n"), ["Hidden is private to Derives: used here"]);
    assert_eq!(errors("use Derives.Names as N\n\n1\n"), ["Derives.Names is a derive, and only a module takes an alias: bring it by its own name"]);
}

#[test]
fn derive_macro_goes_on_a_functions_signature() {
    let twice = "use Std.Elab (Data, Decl, Elab)\n\n@derive_macro(None)\nf : Data -> List Decl ! Elab\nf d = Nil\n\n@derive_macro(None)\ng : Data -> List Decl ! Elab\ng d = Nil\n\n1\n";
    assert_eq!(errors(twice), ["duplicate binding of the derive None: bound again here"]);
    let data = errors("@derive_macro(None)\ndata T = A\n\n1\n");
    assert!(data[0].contains("@derive_macro goes on a function's signature"), "{data:#?}");
    let builtin = errors("@derive_macro(Debug)\nf : Int -> Int\nf n = n\n\n1\n");
    assert!(builtin[0].contains("Debug is a derive of the compiler's own"), "{builtin:#?}");
}

#[test]
fn what_a_derive_writes_is_checked_in_a_file_of_its_own() {
    let src = "use Derives (Broken)\n\n@derive(Broken)\ndata T = A\n\n1\n";
    let (out, _, _) = compile(src);
    let error = out.diagnostics.iter().find(|d| d.is_error()).expect("an error");
    let (file, _) = out.sources.locate(error.primary_span().start).expect("located");
    assert_eq!(out.sources.file(file).name, "<derived Broken for T>");
}

#[test]
fn a_constructors_cfg_and_its_attributes_for_a_derive_go_together() {
    // `@cfg` before or after the attributes a derive reads; a constructor
    // `@cfg` leaves out takes its attributes with it (`fast` is not on)
    let src = "use Derives (Names)\n\n\
               @derive(Names)\n\
               data T = @label(\"a\") A | @cfg(fast) @label(\"t\") Turbo | @label(\"b\") @cfg(not(fast)) B\n\n\
               (countT, nameOfT T.A, nameOfT T.B)\n";
    assert_eq!(value(src), "(2, \"a\", \"b\")");
    let sigs = "use Derives (Names)\n\n\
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
fn types_of_one_module_share_a_derive_that_writes_an_instance() {
    let src = "use Derives (Size, size)\n\n\
               @derive(Size)\n\
               data Light = Red | Green\n\n\
               @derive(Size)\n\
               data Coin = Heads | Tails | Edge\n\n\
               (size Light.Red, size Coin.Edge)\n";
    assert_eq!(value(src), "(2, 3)");
}

#[test]
fn derives_of_one_type_each_write_an_instance() {
    let src = "use Derives (Size, size, Label, labelled)\n\n\
               @derive(Size, Label)\n\
               data Light = Red | Green\n\n\
               (size Light.Red, labelled Light.Red)\n";
    assert_eq!(value(src), "(2, \"Light\")");
}

#[test]
fn a_derives_instance_stands_beside_one_the_module_writes() {
    // whose text starts where the derive's does: at the first byte
    let src = "instance Derives.Label Light where\n  labelled x = \"mine\"\n\n\
               @derive(Derives.Size)\n\
               data Light = Red | Green\n\n\
               (Derives.labelled Light.Red, Derives.size Light.Red)\n";
    assert_eq!(value(src), "(\"mine\", 2)");
}

#[test]
fn reflect_is_a_derive_of_the_standard_library() {
    let src = "use Std.Macro (Reflect)\nuse Std.Macro as M\n\n\
               @derive(Reflect, PartialEq)\n\
               data Shape a = Dot | Circle Int | Box a (List a)\n\n\
               (M.readDatum (M.datumOf (Shape.Box \"lid\" (\"a\" :: Nil))) == Ok (Shape.Box \"lid\" (\"a\" :: Nil)), case (M.readDatum (M.Datum.Tag \"Circle\" Nil) : Result String (Shape Int)) of { Ok s -> \"read\"; Err e -> e })\n";
    assert_eq!(value(src), "(True, \"expected a Shape, not Circle\")");
}

