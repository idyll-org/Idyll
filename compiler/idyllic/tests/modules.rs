//! Modules (phase 3 of the roadmap): constructors living under their types,
//! `use`, packages of several modules that may mention each other, and who
//! may see what.

use idyllic::pipeline::{self, Evaluation, ModuleFile, Options, PackageSource};
use idyllic_diagnostics::OutputStyle;

const OPTIONS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

fn diags(out: &pipeline::Output) -> Vec<String> {
    out.diagnostics
        .iter()
        .map(|d| match d.labels.first() {
            Some(l) => format!("{}: {}", d.message, l.message),
            None => d.message.clone(),
        })
        .collect()
}

/// A package called `App`: the root's text, then each other module's path
/// (`"Geometry.Shapes"`) and text.
fn package(root: &str, others: &[(&str, &str)]) -> PackageSource {
    let mut modules = vec![ModuleFile { path: Vec::new(), file: "src/Main.idl".into(), text: root.into() }];
    for (path, text) in others {
        let path: Vec<String> = path.split('.').map(String::from).collect();
        let file = format!("src/{}.idl", path.join("/"));
        modules.push(ModuleFile { path, file, text: (*text).into() });
    }
    PackageSource { name: "App".into(), version: None, linear: false, modules, cfg: Default::default(), root: None }
}

fn run(root: &str, others: &[(&str, &str)]) -> pipeline::Output {
    pipeline::run_package(&package(root, others), &OPTIONS, Vec::new())
}

/// What running the package printed, which must check.
fn printed(root: &str, others: &[(&str, &str)]) -> String {
    let out = run(root, others);
    assert!(out.diagnostics.is_empty(), "{root}\n{:#?}", diags(&out));
    out.printed
}

fn value(src: &str) -> String {
    let out = pipeline::run(src, &OPTIONS);
    assert!(out.diagnostics.is_empty(), "{src}\n{:#?}", diags(&out));
    match out.evaluation {
        Some(Evaluation::Value(v)) => v,
        other => panic!("{src}\n{other:?}"),
    }
}

fn rejects(src: &str, expected: &[&str]) {
    assert_eq!(diags(&pipeline::run(src, &OPTIONS)), expected, "{src}");
}

// ---------------------------------------------------------------------------
// Constructors live under their types
// ---------------------------------------------------------------------------

#[test]
fn a_constructor_lives_under_its_type() {
    let nat = "data Nat = Z | S Nat\n\n";
    assert_eq!(value(&format!("{nat}Nat.S (Nat.S Nat.Z)\n")), "S (S Z)");
    rejects(
        &format!("{nat}S Z\n"),
        &["name not in scope: S: a constructor lives under its type: Nat.S", "name not in scope: Z: a constructor lives under its type: Nat.Z"],
    );
    // `use T.*` brings them all, `use T (C)` the ones named
    assert_eq!(value(&format!("{nat}use Nat.*\n\nS (S Z)\n")), "S (S Z)");
    assert_eq!(value(&format!("{nat}use Nat (S)\n\nS (S Nat.Z)\n")), "S (S Z)");
    rejects(&format!("{nat}use Nat (Q)\n\nNat.Z\n"), &["Nat has no constructor Q: used here"]);
}

#[test]
fn two_types_may_share_a_constructor_name() {
    let src = "data Shape = Circle Int | Square Int\n\ndata Tile = Square Int | Hex Int\n\n\
               side : Tile -> Int\nside t = case t of\n  Tile.Square n -> n\n  Tile.Hex n -> n\n\n\
               side (Tile.Square 3)\n";
    assert_eq!(value(src), "3");
    // and a type may have one of its own name
    assert_eq!(value("data Box a = Box a\n\nBox.Box 1\n"), "Box 1");
}

#[test]
fn the_preludes_constructors_are_in_scope() {
    assert_eq!(value("Just (1 :: Nil)\n"), "Just (1 :: Nil)");
    assert_eq!(value("List.Nil : List Int\n").as_str(), "Nil");
    // and a program's own `use` puts its constructors ahead of them
    let maybe = "data Maybe a = Nothing | Just a\n\nuse Maybe.*\n\n";
    let out = pipeline::run(&format!("{maybe}Just 3\n"), &OPTIONS);
    assert_eq!(out.body_type.as_deref(), Some("Maybe Int"));
}

#[test]
fn constructors_are_reported_under_their_types() {
    let out = pipeline::run("data Nat = Z | S Nat\n", &OPTIONS);
    let decls: Vec<String> = out.decls.iter().map(|(x, t)| format!("{x} : {t}")).collect();
    assert_eq!(decls, ["Nat : Type", "Nat.Z : Nat", "Nat.S : (_ : [1] Nat) -> Nat"]);
}

// ---------------------------------------------------------------------------
// Packages
// ---------------------------------------------------------------------------

const SYNTAX: &str = "@pub(pkg)\ndata Expr = Lit Int | Add Expr Expr\n";
const EVAL: &str = "use App.Syntax (Expr)\n\n\
                    @pub(pkg)\neval : Expr -> Int\n\
                    eval (Expr.Lit n) = n\n\
                    eval (Expr.Add a b) = eval a + eval b\n";

#[test]
fn modules_use_each_other() {
    let root = "use App.Syntax (Expr)\nuse Eval (eval)\n\n\
                main () = printInt (eval (Expr.Add (Expr.Lit 40) (Expr.Lit 2)))\n";
    assert_eq!(printed(root, &[("Syntax", SYNTAX), ("Eval", EVAL)]), "42\n");
}

#[test]
fn a_module_may_be_written_inside_a_file() {
    // `module M where`, indented: the module `M` under the file's, a
    // namespace of its own as a file's is, and it may have its own inside
    let src = "module Shapes where\n  use Shape.*\n\n  data Shape = Circle Int | Square Int\n\n  \
               area : Shape -> Int\n  area (Circle r) = 3 * r * r\n  area (Square w) = w * w\n\n  \
               module Units where\n    unit : Int\n    unit = 1\n\n\
               use Shapes (Shape, area)\nuse Shapes.Shape.*\nuse Shapes.Units (unit)\n\n\
               (area (Circle 2), area (Square 3), unit, Shapes.Units.unit)\n";
    assert_eq!(value(src), "(12, 9, 1, 1)");
    // in braces too
    assert_eq!(value("module M where { two : Int; two = 2 }\n\nM.two + 1\n"), "3");
    // what it defines is its own: not in scope outside it unless used
    rejects("module M where\n  two : Int\n  two = 2\n\ntwo\n", &["name not in scope: two: used here"]);
}

#[test]
fn a_module_inside_a_file_is_one_of_the_packages() {
    // in another file of the package it is the module under that file's
    let shapes = "module Units where\n  unit : Int\n  unit = 7\n";
    assert_eq!(printed("use Shapes.Units (unit)\n\nmain () = printInt unit\n", &[("Shapes", shapes)]), "7\n");
    // and it may not be one the package has already
    let out = run("use Shapes (unit)\n\n1\n", &[("Shapes", "module Units where\n  unit : Int\n  unit = 1\n"), ("Shapes.Units", "unit : Int\nunit = 2\n")]);
    assert!(diags(&out).iter().any(|d| d.starts_with("the package has a module Shapes.Units already")), "{:?}", diags(&out));
    // nor end in an expression, which only the root's last line may be
    let out = pipeline::run("module M where\n  two : Int\n  two = 2\n  two + 1\n\n1\n", &OPTIONS);
    assert!(out.diagnostics.iter().any(|d| d.labels.iter().any(|l| l.message.contains("has no expression of its own"))), "{:?}", diags(&out));
}

#[test]
fn every_form_of_use() {
    let shapes = "@pub\ndata Shape = Square Int | Rect Int Int\n\nuse Shape.*\n\n\
                  @pub\narea : (s : [] Shape) -> Int\n\
                  area (Square n) = n * n\n\
                  area (Rect w h) = w * h\n";
    let others = [("Geometry.Shapes", shapes)];
    // everything it gives, unqualified; constructors stay under their type
    assert_eq!(printed("use Geometry.Shapes\n\nmain () = printInt (area (Shape.Square 3))\n", &others), "9\n");
    // behind a qualifier, and nothing unqualified
    assert_eq!(printed("use Geometry.Shapes as S\n\nmain () = printInt (S.area (S.Shape.Rect 2 5))\n", &others), "10\n");
    // a type's constructors from another module, bare
    assert_eq!(
        printed("use App.Geometry.Shapes (area)\nuse Geometry.Shapes.Shape.*\n\nmain () = printInt (area (Square 4))\n", &others),
        "16\n"
    );
    // written in full, with no use at all
    assert_eq!(printed("main () = printInt (App.Geometry.Shapes.area (Geometry.Shapes.Shape.Square 5))\n", &others), "25\n");
    let out = run("use Geometry.Shapes as S\n\nmain () = printInt (area (S.Shape.Square 3))\n", &others);
    assert_eq!(diags(&out), ["name not in scope: area: used here"]);
}

#[test]
fn modules_may_be_mutually_recursive() {
    let even = "use Odd (isOdd)\n\n@pub\nisEven : (n : [] Int) -> Bool ! Div\nisEven n = if n == 0 then True else isOdd (n - 1)\n";
    let odd = "use Even (isEven)\n\n@pub\nisOdd : (n : [] Int) -> Bool ! Div\nisOdd n = if n == 0 then False else isEven (n - 1)\n";
    let root = "use Even (isEven)\n\nmain () = if isEven 7 then putStrLn \"even\" else putStrLn \"odd\"\n";
    assert_eq!(printed(root, &[("Even", even), ("Odd", odd)]), "odd\n");
}

#[test]
fn a_modules_names_are_reported_under_it() {
    let out = pipeline::compile_package(&package("x : Int\nx = 1\n", &[("Syntax", SYNTAX), ("Eval", EVAL)]), &OPTIONS);
    let names: Vec<&str> = out.decls.iter().map(|(x, _)| x.as_str()).collect();
    assert_eq!(names, ["x", "Syntax.Expr", "Syntax.Expr.Lit", "Syntax.Expr.Add", "Eval.eval"]);
}

#[test]
fn a_diagnostic_says_which_file() {
    let out = run("use Eval (eval)\n\nmain () = printInt (eval 3)\n", &[("Syntax", SYNTAX), ("Eval", EVAL)]);
    let shown = out.display("src/Main.idl", "", OutputStyle::PLAIN);
    assert!(shown.contains("src/Main.idl:3:"), "{shown}");
    let out = run("main () = ()\n", &[("Broken", "f : Int\nf = True\n")]);
    let shown = out.display("src/Main.idl", "", OutputStyle::PLAIN);
    assert!(shown.contains("src/Broken.idl:2:"), "{shown}");
}

// ---------------------------------------------------------------------------
// Visibility
// ---------------------------------------------------------------------------

#[test]
fn a_name_is_private_unless_it_says_otherwise() {
    let math = "@pub(pkg)\ndouble : Int -> Int\ndouble n = n * 2\n\nfudge : Int -> Int\nfudge n = n + 1\n";
    assert_eq!(printed("use Math (double)\n\nmain () = printInt (double 21)\n", &[("Math", math)]), "42\n");
    let out = run("use Math as M\n\nmain () = printInt (M.fudge 1)\n", &[("Math", math)]);
    assert_eq!(diags(&out), ["fudge is private to Math: used here"]);
}

#[test]
fn a_package_that_never_mentions_visibility_has_none() {
    let math = "double : Int -> Int\ndouble n = n * 2\n";
    assert_eq!(printed("use Math (double)\n\nmain () = printInt (double 4)\n", &[("Math", math)]), "8\n");
}

#[test]
fn pub_super_is_for_the_parent_and_its_subtree() {
    let inner = "@pub(super)\nsecret : Int\nsecret = 7\n";
    let outer = "use App.Outer.Inner (secret)\n\n@pub(pkg)\nreveal : Int\nreveal = secret\n";
    assert_eq!(printed("use Outer (reveal)\n\nmain () = printInt reveal\n", &[("Outer", outer), ("Outer.Inner", inner)]), "7\n");
    let out = run("use Outer.Inner (secret)\n\nmain () = printInt secret\n", &[("Outer", outer), ("Outer.Inner", inner)]);
    assert_eq!(diags(&out), ["secret is private to Outer.Inner: used here"]);
}

#[test]
fn pub_use_gives_names_on() {
    // a library's surface, gathered from its modules
    let lib = "@pub\nuse App.Syntax (Expr)\n@pub\nuse Syntax.Expr.*\n@pub\nuse Eval (eval)\n";
    let root = "use Lib\n\nmain () = printInt (eval (Add (Lit 1) (Lit 2)))\n";
    assert_eq!(printed(root, &[("Syntax", SYNTAX), ("Eval", EVAL), ("Lib", lib)]), "3\n");
    // and only `@pub use` gives on: a plain one keeps its names
    let quiet = "use App.Syntax (Expr)\n";
    let out = run("use Quiet\n\nmain () = printInt (eval (Expr.Lit 1))\n", &[("Syntax", SYNTAX), ("Eval", EVAL), ("Quiet", quiet)]);
    assert!(diags(&out).contains(&"name not in scope: eval: used here".to_string()), "{:#?}", diags(&out));
}

// ---------------------------------------------------------------------------
// Reading a package from disk
// ---------------------------------------------------------------------------

#[test]
fn a_package_is_read_from_its_directory() {
    let dir = std::env::temp_dir().join(format!("idyllic-package-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src/Geometry")).unwrap();
    std::fs::write(dir.join("Idyll.toml"), "[package]\nname = \"Demo\"\nversion = \"0.1.0\"\n").unwrap();
    std::fs::write(dir.join("src/Main.idl"), "use Demo.Geometry.Shapes (side)\n\nmain () = printInt side\n").unwrap();
    std::fs::write(dir.join("src/Geometry/Shapes.idl"), "side : Int\nside = 6\n").unwrap();
    let package = pipeline::load_package(&dir).unwrap();
    assert_eq!(package.name, "Demo");
    let paths: Vec<String> = package.modules.iter().map(|m| m.path.join(".")).collect();
    assert_eq!(paths, ["", "Geometry.Shapes"]);
    assert_eq!(pipeline::run_package(&package, &OPTIONS, Vec::new()).printed, "6\n");
    // a module file is PascalCase, since it is a name in a use path
    std::fs::write(dir.join("src/helpers.idl"), "x : Int\nx = 1\n").unwrap();
    let err = pipeline::load_package(&dir).unwrap_err();
    assert!(err.contains("rename it to Helpers"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn only_std_is_called_std() {
    // the checker takes Std's word for what a native is, so a package that
    // calls itself Std, by its manifest or by its directory's name, is
    // turned away
    let top = std::env::temp_dir().join(format!("idyllic-std-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&top);
    for (dir, manifest) in [("rogue", Some("[package]\nname = \"Std\"\nversion = \"0.1.0\"\n")), ("Std", None)] {
        let dir = top.join(dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/Lib.idl"), "data Void\n\n@native\narrayLen : {a : Type} -> (xs : [0..1] Array a) -> Void\n").unwrap();
        if let Some(manifest) = manifest {
            std::fs::write(dir.join("Idyll.toml"), manifest).unwrap();
        }
        let err = pipeline::load_package(&dir).unwrap_err();
        assert!(err.contains("only the standard library is called `Std`"), "{err}");
    }
    // the repository's own is read, and checks
    let ours = pipeline::load_package(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../lib/Std")).unwrap();
    assert_eq!(ours.name, "Std");
    let out = pipeline::check_package_with(&ours, pipeline::Deps::default(), &OPTIONS, false);
    assert!(out.diagnostics.is_empty(), "{:?}", diags(&out));
    let _ = std::fs::remove_dir_all(&top);
}

#[test]
fn an_instance_is_found_whatever_order_the_modules_come_in() {
    // modules that use each other, checked as one, whose instances want
    // each other's, either way round
    let shapes = "use Shown (Wrap)\nuse Shown.Wrap.*\n\n@pub data Shape = Dot | Around Wrap\n\nuse Shape.*\n\n\
                  instance Display Shape where\n  display Dot = \"dot\"\n  display (Around w) = \"around \" ++ display w\n";
    let shown = "use Shapes (Shape)\nuse Shapes.Shape.*\n\n@pub data Wrap = Wrap Int | Inside Shape\n\nuse Wrap.*\n\n\
                 instance Display Wrap where\n  display (Wrap n) = display n\n  display (Inside s) = \"(\" ++ display s ++ \")\"\n";
    let root = "use Shapes (Shape)\nuse Shapes.Shape.*\nuse Shown.Wrap.*\n\nmain () = putStrLn (display (Around (Inside (Around (Wrap 3)))))\n";
    assert_eq!(printed(root, &[("Shapes", shapes), ("Shown", shown)]), "around (around 3)\n");
    assert_eq!(printed(root, &[("Shown", shown), ("Shapes", shapes)]), "around (around 3)\n");
}

// ---------------------------------------------------------------------------
// A module named as the type it gives
// ---------------------------------------------------------------------------

/// A module `Options` that gives a record `Options`, and one `Shape` that
/// gives a data type `Shape`: each is named as its type.
const NAMESAKES: &[(&str, &str)] = &[
    ("Options", "@pub\nrecord Options = { width : Int, height : Int }\n\n@pub\ndefault : Options\ndefault = Options { width = 80, height = 24 }\n"),
    ("Shape", "@pub\ndata Shape = Circle Int | Square Int\n"),
];

#[test]
fn a_path_through_a_module_finds_the_fields_and_constructors_of_its_namesake() {
    // `Options.width`: the module has no `width`, its type has
    for using in ["use Options\nuse Shape\n\n", "use Options (Options)\nuse Shape (Shape)\n\n", ""] {
        let root = format!(
            "{using}wide : (o : Options.Options) -> Options.Options\nwide o = {{ o | width = Options.width o * 2 }}\n\n\
             side : (s : Shape.Shape) -> Int\nside (Shape.Circle r) = r\nside (Shape.Square n) = n\n\n\
             main () = printInt (Options.height Options.default + Options.width (wide Options.default) + side (Shape.Square 3))\n"
        );
        assert_eq!(printed(&root, NAMESAKES), "187\n", "{using}");
    }
    // in another package's module, named in full or brought in
    let lib = PackageSource {
        name: "Baler".into(),
        version: None,
        linear: false,
        modules: NAMESAKES
            .iter()
            .map(|(path, text)| ModuleFile { path: vec![path.to_string()], file: format!("Baler/src/{path}.idl"), text: (*text).into() })
            .chain(std::iter::once(ModuleFile { path: Vec::new(), file: "Baler/src/Lib.idl".into(), text: "@pub\nanswer : Int\nanswer = 42\n".into() }))
            .collect(),
        cfg: Default::default(),
        root: None,
    };
    let deps = pipeline::Deps { all: &[], direct: &[], first_unique: 1 << 20, parts: None, tests: None, extracting: false, debug_info: None, parallel_parts: false };
    let compiled = pipeline::compile_package_with(&lib, deps, &OPTIONS);
    assert!(compiled.diagnostics.is_empty(), "{:#?}", diags(&compiled));
    let baler = compiled.checked.and_then(|c| c.compiled).expect("compiled");
    for root in [
        "use Baler.Options\nuse Baler.Shape (Shape)\n\nmain () = printInt (Options.width default + (case Shape.Circle 2 of\n  Shape.Circle r -> r\n  Shape.Square n -> n))\n",
        "main () = printInt (Baler.Options.width Baler.Options.default + (case Baler.Shape.Circle 2 of\n  Baler.Shape.Circle r -> r\n  Baler.Shape.Square n -> n))\n",
    ] {
        let app = PackageSource {
            name: "App".into(),
            version: None,
            linear: false,
            modules: vec![ModuleFile { path: Vec::new(), file: "App/src/Main.idl".into(), text: root.into() }],
            cfg: Default::default(),
            root: None,
        };
        let deps = pipeline::Deps { all: &[&baler], direct: &[("Baler", &baler)], first_unique: 2 << 20, parts: None, tests: None, extracting: false, debug_info: None, parallel_parts: false };
        let out = pipeline::run_package_with(&app, deps, &OPTIONS, Vec::new());
        assert!(out.diagnostics.is_empty(), "{root}\n{:#?}", diags(&out));
        assert_eq!(out.printed, "82\n", "{root}");
    }
}

#[test]
fn what_a_module_gives_comes_before_its_namesakes_members() {
    // the module's own `width`, not the field
    let options = "@pub\nrecord Options = { width : Int }\n\n@pub\nwidth : Int\nwidth = 7\n";
    assert_eq!(printed("use Options (Options)\n\nmain () = printInt Options.width\n", &[("Options", options)]), "7\n");
    // and a type the module keeps to itself lends it nothing
    let hidden = "record Options = { width : Int }\n\n@pub\nmake : Int -> Int\nmake n = n\n";
    let out = run("use Options (make)\n\nmain () = printInt (Options.width 1)\n", &[("Options", hidden)]);
    assert_eq!(diags(&out), ["Options has no width: used here"]);
}

#[test]
fn a_file_alone_is_named_as_a_module_too() {
    let dir = std::env::temp_dir().join(format!("idyllic-lone-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let run = |file: &str| {
        std::fs::write(dir.join(file), "x : Int\nx = 1 + 1\n").unwrap();
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_idyllic")).arg("--no-color").arg(file).current_dir(&dir).output().unwrap();
        (out.status.success(), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
    };
    for (file, fixed) in [("hello.idl", "Hello.idl"), ("my-tool.idl", "MyTool.idl"), ("x_y.idl", "XY.idl"), ("9lives.idl", "a name such as Main.idl")] {
        let (ok, said) = run(file);
        assert!(!ok && said.contains(&format!("{file}: a file of Idyll is a module, and a module's name is PascalCase: rename it to {fixed}")), "{said}");
    }
    let (ok, said) = run("Sum.idl");
    assert!(ok, "{said}");
    let _ = std::fs::remove_dir_all(&dir);
}
