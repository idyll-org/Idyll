//! What an instance with no name is called where a name is needed, the
//! symbols a back end is given: `#instance@Trait-Type`, each with its
//! package and its path there. It is the same wherever in its file the
//! instance is, and no two instances a program may have are called the same.

use idyllic::pipeline::{self, CompiledPackage, Deps, ModuleFile, Options, PackageSource};
use idyllic_diagnostics::{Diagnostic, OutputStyle};

const OPTIONS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

const CHUNK: usize = 1 << 16;

/// The modules `files`, each its path (`""` for the root) and its text, as
/// the package `name`, compiled against `deps`: what was said, and the
/// package if it checked.
fn compile(name: &str, version: Option<&str>, files: &[(&str, &str)], deps: &[(&str, &CompiledPackage)]) -> (Vec<Diagnostic>, Option<CompiledPackage>) {
    let modules = files
        .iter()
        .map(|(path, text)| ModuleFile {
            path: path.split('.').filter(|p| !p.is_empty()).map(String::from).collect(),
            file: format!("{name}/src/{}.idl", if path.is_empty() { "Lib" } else { path }),
            text: text.to_string(),
        })
        .collect();
    let package = PackageSource { name: name.into(), version: version.map(String::from), linear: false, modules, cfg: Default::default(), root: None };
    let all: Vec<&CompiledPackage> = deps.iter().map(|(_, p)| *p).collect();
    let first_unique = (idyllic::stdlib::compiled().uniques.end.div_ceil(CHUNK) + deps.len()) * CHUNK;
    let deps = Deps { all: &all, direct: deps, first_unique, parts: None, tests: None, extracting: false, debug_info: None, parallel_parts: false };
    let out = pipeline::check_package_with(&package, deps, &OPTIONS, true);
    (out.diagnostics, out.checked.and_then(|c| c.compiled))
}

fn compiled(name: &str, version: Option<&str>, files: &[(&str, &str)], deps: &[(&str, &CompiledPackage)]) -> CompiledPackage {
    let (said, package) = compile(name, version, files, deps);
    assert!(said.is_empty(), "{said:#?}");
    package.expect("a package that checks is compiled")
}

/// What the package's unnamed instances are called, in order.
fn names(p: &CompiledPackage) -> Vec<&str> {
    let mut names: Vec<&str> = p.symbols.iter().map(|(_, _, path)| path.as_str()).filter(|path| path.contains("#instance")).collect();
    names.sort_unstable();
    names
}

const SIZE: &str = "@pub\ntrait Size a where\n  size : a -> Int\n\n";

#[test]
fn an_instance_is_called_after_its_trait_and_its_type() {
    let src = format!("{SIZE}data Light = Red | Green\n\ninstance Size Light where\n  size x = 2\n\ninstance Size Int where\n  size x = x\n");
    let app = compiled("App", Some("0.1.0"), &[("", &src)], &[]);
    assert_eq!(names(&app), ["#instance@App@0.1.0/Size-App@0.1.0/Light", "#instance@App@0.1.0/Size-Int"]);
}

#[test]
fn where_an_instance_is_in_its_file_is_not_in_its_name() {
    let src = format!("{SIZE}instance Size Int where\n  size x = x\n");
    let below = format!("-- a note\n\n{src}");
    assert_eq!(names(&compiled("App", None, &[("", &src)], &[])), names(&compiled("App", None, &[("", &below)], &[])));
}

#[test]
fn instances_for_types_of_one_name_are_told_apart_by_module() {
    let unit = "@pub\ndata T = T\n";
    let main = format!("use A\nuse B\n\n{SIZE}instance Size A.T where\n  size x = 1\n\ninstance Size B.T where\n  size x = 2\n");
    let app = compiled("App", None, &[("", &main), ("A", unit), ("B", unit)], &[]);
    assert_eq!(names(&app), ["#instance@App/Size-App/A.T", "#instance@App/Size-App/B.T"]);
}

#[test]
fn instances_of_traits_of_one_name_are_told_apart_by_module() {
    let main = "use A\nuse B\n\ndata T = T\n\ninstance A.Size T where\n  size x = 1\n\ninstance B.Size T where\n  size x = 2\n";
    let app = compiled("App", None, &[("", main), ("A", SIZE), ("B", SIZE)], &[]);
    assert_eq!(names(&app), ["#instance@App/A.Size-App/T", "#instance@App/B.Size-App/T"]);
}

#[test]
fn instances_for_types_of_one_name_are_told_apart_by_package_and_version() {
    // (a version may have a `-` in it, and what follows it is no type)
    let unit = [("", "@pub\ndata T = T\n")];
    let old = compiled("Util", Some("0.1.0"), &unit, &[]);
    let new = compiled("Util", Some("0.2.0-rc.1"), &unit, &[("Old", &old)]);
    let main = format!("use Old\nuse New\n\n{SIZE}instance Size Old.T where\n  size x = 1\n\ninstance Size New.T where\n  size x = 2\n");
    let app = compiled("App", None, &[("", &main)], &[("Old", &old), ("New", &new)]);
    assert_eq!(names(&app), ["#instance@App/Size-Util@0.1.0/T", "#instance@App/Size-Util@0.2.0-rc.1/T"]);
}

#[test]
fn the_whole_type_is_in_the_name() {
    let src = format!(
        "{SIZE}instance Size (List Int) where\n  size x = 1\n\n\
         instance Size (List Bool) where\n  size x = 2\n\n\
         instance Size (Maybe (List Int)) where\n  size x = 3\n\n\
         instance Size (Int -> Int) where\n  size x = 4\n"
    );
    assert_eq!(
        names(&compiled("App", None, &[("", &src)], &[])),
        [
            "#instance@App/Size-(Int -> Int)",
            "#instance@App/Size-Prelude/List Bool",
            "#instance@App/Size-Prelude/List Int",
            "#instance@App/Size-Prelude/Maybe (Prelude/List Int)",
        ]
    );
}

#[test]
fn every_argument_of_the_trait_is_in_the_name() {
    let src = "trait Into a b where\n  into : a -> b\n\n\
               instance Into Int Bool where\n  into x = True\n\n\
               instance Into Int String where\n  into x = \"\"\n\n\
               instance Into (List Int) Int where\n  into x = 0\n";
    assert_eq!(
        names(&compiled("App", None, &[("", src)], &[])),
        ["#instance@App/Into-Int-Bool", "#instance@App/Into-Int-String", "#instance@App/Into-Prelude/List Int-Int"]
    );
}

#[test]
fn what_a_types_variables_are_called_is_not_in_the_name() {
    let of = |a: &str, b: &str| {
        let src = format!("{SIZE}instance Size {b} => Size {a} => Size ({a}, {b}) where\n  size x = 0\n");
        names(&compiled("App", None, &[("", &src)], &[])).into_iter().map(String::from).collect::<Vec<_>>()
    };
    assert_eq!(of("a", "b"), ["#instance@App/Size-Prelude/Pair _0 _1"]);
    assert_eq!(of("left", "a"), of("a", "b"));
}

#[test]
fn a_named_instance_keeps_its_name() {
    let src = format!("{SIZE}instance sizeOfInt : Size Int where\n  size x = x\n");
    let app = compiled("App", None, &[("", &src)], &[]);
    assert!(names(&app).is_empty());
    assert!(app.symbols.iter().any(|(_, _, path)| path == "sizeOfInt"));
}

/// Where the one error a program has points, as the text there.
fn points_at(src: &str) -> (String, Vec<String>) {
    let (said, _) = compile("App", None, &[("", src)], &[]);
    let [error] = &said[..] else { panic!("{said:#?}") };
    let sources: Vec<String> = error.labels.iter().map(|l| l.message.clone()).collect();
    (error.message.clone(), sources)
}

#[test]
fn two_instances_of_a_trait_for_a_type_are_both_pointed_at() {
    let one = "instance Size Int where\n  size x = x\n\n";
    let (message, labels) = points_at(&format!("{SIZE}{one}{one}"));
    assert_eq!(message, "this instance Size Int overlaps another");
    assert_eq!(labels, ["the instance Size Int is for the same types", "the other is here"]);
}

#[test]
fn what_two_derives_wrote_for_a_type_is_both_pointed_at() {
    let (message, labels) = points_at("use Std.Macro (Reflect)\n\n@derive(Reflect, Reflect)\ndata T = T\n");
    assert_eq!(message, "this instance Reflect T overlaps another");
    assert_eq!(labels[1..], ["the other is here"]);
}

#[test]
fn an_operator_with_a_dash_in_it_ends_no_type() {
    // (a type's name is never an operator, but a constructor in it may be)
    let src = format!(
        "{SIZE}data Op = (:-) Int Int | Neg\n\nuse Op.*\n\ndata At (o : Op) = At\n\n\
         instance Size (At (1 :- 2)) where\n  size x = 1\n\n\
         instance Size (At Neg) where\n  size x = 2\n"
    );
    assert_eq!(
        names(&compiled("App", None, &[("", &src)], &[])),
        ["#instance@App/Size-App/At ((App/Op.:-) 1 2)", "#instance@App/Size-App/At App/Op.Neg"]
    );
}
