//! `idyll names` and `idyll rename`: what a file's names are, as its package
//! reads them, and a name renamed everywhere it is meant -- or refused, and
//! why.

mod common;

use common::{on_big_stack, write};
use idyll::editor::names::{self, Kind, Names, Target};
use idyll::editor::rename::{self, Edit};
use std::path::{Path, PathBuf};
use std::process::Command;

fn scratch(who: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("idyll-names-{}-{who}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

const MANIFEST: &str = "[package]\nname = \"Shapes\"\nversion = \"0.1.0\"\n";

/// A module with one of every kind of name: a data type, a record, an
/// effect, a trait and an instance of it, functions with signatures, and
/// locals of each kind.
const GEOMETRY: &str = "\
-- Shapes, and what can be said of them.

use Shape.*

@pub
data Shape = Circle Float | Rect Float Float

@pub
record Point = { x : Float, y : Float }

@pub
effect Log where
  say : (line : String) -> ()

@pub
trait Describe (a : Type) where
  describe : (v : a) -> String

@pub
instance Describe Shape where
  describe (Circle r) = \"a circle\"
  describe (Rect w h) = \"a rectangle\"

@pub
area : (s : Shape) -> Float
area (Circle r) = 3.0 * r * r
area (Rect w h) = w * h

helper : (n : Int) -> Int
helper n = n + 1

@pub
origin : Point
origin = Point { x = 0.0, y = 0.0 }

@pub
shifted : (p : Point) -> Float
shifted p = let d = p.x in d + p.y

count : Int
count = helper 1
";

/// A module that uses the other's names: imported, and with their path.
const MAIN: &str = "\
use Std.Collections.List (map)
use Geometry (Shape, area, Log, say, Describe, describe)
use Shape.*

total : (shapes : List Shape) -> Float
total shapes = case shapes of
  Nil -> 0.0
  s :: rest -> area s + total rest

loud : () -> () ! Log
loud u = say (describe (Circle 1.0))

main : () -> () ! Eff
main u = let n = map (\\sh -> Geometry.area sh) #[Shape.Circle 2.0] in ()
";

/// The package, in a directory of its own.
fn package(who: &str) -> PathBuf {
    let dir = scratch(who);
    write(&dir.join("Idyll.toml"), MANIFEST);
    write(&dir.join("src/Geometry.idl"), GEOMETRY);
    write(&dir.join("src/Main.idl"), MAIN);
    dir
}

/// Where the `n`th (from 0) `what` is in `text`, plus `plus`.
fn at(text: &str, what: &str, n: usize, plus: usize) -> usize {
    text.match_indices(what).nth(n).unwrap_or_else(|| panic!("no {what} #{n}")).0 + plus
}

fn names_of(file: &Path) -> Names {
    let file = file.to_path_buf();
    on_big_stack(move || names::names(&names::read(&file).expect("it reads")))
}

fn renamed(file: &Path, byte: usize, to: &str) -> Result<Vec<Edit>, String> {
    let (file, to) = (file.to_path_buf(), to.to_string());
    on_big_stack(move || rename::rename(&names::read(&file).expect("it reads"), byte, &to))
}

/// Each edit as `file:offset`, the file by its name.
fn places(edits: &[Edit]) -> Vec<String> {
    edits.iter().map(|e| format!("{}:{}", e.disk.file_name().unwrap().to_string_lossy(), e.span.0)).collect()
}

/// The package, edited, compiles with nothing to say.
fn compiles(dir: &Path) {
    let dir = dir.to_path_buf();
    let (errors, said) = on_big_stack(move || {
        let out = idyll::pipeline::build(&dir, idyll::Profile::Debug, &common::OPTS);
        (out.errors(), common::said(&out))
    });
    assert_eq!(errors, 0, "{said:?}");
}

#[test]
fn every_name_a_module_binds_is_a_definition_with_its_type() {
    let dir = package("definitions");
    let found = names_of(&dir.join("src/Geometry.idl"));
    assert!(found.errors.is_empty(), "{:?}", found.errors);
    let def = |declaration: &str| {
        found
            .definitions
            .iter()
            .find(|d| d.declaration.as_deref() == Some(declaration))
            .unwrap_or_else(|| panic!("no {declaration}"))
    };
    let expect = [
        ("type:Shape", "Shape", Kind::Type, Some("Type")),
        ("type:Shape/Circle", "Circle", Kind::Constructor, Some("(_ : [1] Float) -> Shape")),
        ("type:Shape/Rect", "Rect", Kind::Constructor, Some("(_ : [1] Float) -> (_ : [1] Float) -> Shape")),
        ("type:Point", "Point", Kind::Type, Some("Type")),
        ("type:Point/x", "x", Kind::Field, Some("(self : [0..1] Point) -> Float")),
        ("effect:Log", "Log", Kind::Effect, Some("Effect")),
        ("effect:Log/say", "say", Kind::Operation, Some("(line : String) -> () ! Log")),
        ("trait:Describe", "Describe", Kind::Trait, Some("(a : Type) -> Type")),
        ("trait:Describe/describe", "describe", Kind::Method, Some("{a : Type} -> {auto self : Describe a} -> (v : a) -> String")),
        ("instance:Describe Shape", "Describe Shape", Kind::Instance, Some("Describe Shape")),
        ("value:area", "area", Kind::Value, Some("(s : Shape) -> Float")),
        ("value:helper", "helper", Kind::Value, Some("(n : [1] Int) -> Int")),
        ("value:origin", "origin", Kind::Value, Some("Point")),
    ];
    for (declaration, name, kind, ty) in expect {
        let d = def(declaration);
        assert_eq!((d.name.as_str(), d.kind, d.ty.as_deref()), (name, kind, ty), "{declaration}");
        assert_eq!(&GEOMETRY[d.span.0..d.span.1], name, "{declaration} is where it is written");
    }
    // the definition is where the name is bound: the first equation
    assert_eq!(def("value:area").span.0, at(GEOMETRY, "area (Circle", 0, 0));
    // locals: a lambda's parameter, a `let`, a pattern's variables
    let local = |name: &str, n: usize| {
        found.definitions.iter().filter(|d| d.name == name && d.kind.local()).nth(n).unwrap_or_else(|| panic!("no local {name}"))
    };
    assert_eq!((local("d", 0).kind, local("d", 0).ty.as_deref()), (Kind::Let, Some("Float")));
    assert_eq!(local("d", 0).declaration, None);
    assert_eq!((local("r", 0).kind, local("r", 0).ty.as_deref()), (Kind::Pattern, Some("Float")));
    // (`shifted p`: the equation's `p`; the signature's is the one before)
    let p = found.definitions.iter().filter(|d| d.name == "p").last().unwrap();
    assert_eq!((p.kind, p.ty.as_deref()), (Kind::Parameter, Some("Point")));

    // what a field, a use of a local, and of a definition here, refer to
    let index_of = |declaration: &str| found.definitions.iter().position(|d| d.declaration.as_deref() == Some(declaration)).unwrap();
    let refers = |byte: usize| -> Vec<&Target> { found.references.iter().filter(|r| r.span.0 == byte).map(|r| &r.target).collect() };
    let here = |byte: usize, declaration: &str| {
        assert!(
            refers(byte).iter().any(|t| matches!(t, Target::Here(d) if *d == index_of(declaration))),
            "the use at {byte} is of {declaration}"
        )
    };
    here(at(GEOMETRY, "x = 0.0", 0, 0), "type:Point/x");
    here(at(GEOMETRY, "p.x", 0, 2), "type:Point/x");
    here(at(GEOMETRY, "helper 1", 0, 0), "value:helper");
    here(at(GEOMETRY, "Circle r) = 3", 0, 0), "type:Shape/Circle");
    here(at(GEOMETRY, "Point { x", 0, 0), "type:Point");
    // the signature, and the second equation, are uses of the definition
    here(at(GEOMETRY, "area :", 0, 0), "value:area");
    here(at(GEOMETRY, "area (Rect", 0, 0), "value:area");
    // the instance's methods are the trait's
    here(at(GEOMETRY, "describe (Circle", 0, 0), "trait:Describe/describe");
    let d = refers(at(GEOMETRY, "d + p.y", 0, 0));
    assert!(matches!(d[..], [Target::Here(i)] if found.definitions[*i].name == "d"));
    // Std's and the prelude's
    let float = refers(at(GEOMETRY, "Float", 0, 0));
    assert!(matches!(float[..], [Target::External { module, name, kind: Kind::Type, ty: Some(ty) }] if module == "Prelude" && name == "Float" && ty == "Type"));
}

#[test]
fn a_use_of_another_module_says_where_and_what_it_is() {
    let dir = package("references");
    let found = names_of(&dir.join("src/Main.idl"));
    assert!(found.errors.is_empty(), "{:?}", found.errors);
    let external = |byte: usize| -> (String, String, Kind, Option<String>) {
        let r = found.references.iter().find(|r| r.span.0 == byte).unwrap_or_else(|| panic!("nothing at {byte}"));
        match &r.target {
            Target::External { module, name, kind, ty } => (module.clone(), name.clone(), *kind, ty.clone()),
            Target::Here(_) => panic!("the use at {byte} is of a definition here"),
        }
    };
    // in a `use`'s list, imported, and with its path
    let area = ("Geometry".to_string(), "area".to_string(), Kind::Value, Some("(s : Shape) -> Float".to_string()));
    assert_eq!(external(at(MAIN, "area", 0, 0)), area);
    assert_eq!(external(at(MAIN, "area s", 0, 0)), area);
    let qualified = found.references.iter().find(|r| r.span.0 == at(MAIN, "Geometry.area", 0, 9)).expect("the path's name");
    assert_eq!(qualified.span.1 - qualified.span.0, 4, "only the name, not its path");
    assert_eq!(external(at(MAIN, "Shape.Circle", 0, 6)).1, "Circle");
    assert_eq!(external(at(MAIN, "say (", 0, 0)).2, Kind::Operation);
    assert_eq!(external(at(MAIN, "describe (", 0, 0)).2, Kind::Method);
    // Std's
    let (module, name, kind, ty) = external(at(MAIN, "map", 0, 0));
    assert_eq!((module.as_str(), name.as_str(), kind), ("Std.Collections.List", "map", Kind::Value));
    assert!(ty.is_some_and(|t| t.contains("List a")));
    // locals here
    let rest = found.references.iter().find(|r| r.span.0 == at(MAIN, "rest\n", 0, 0)).unwrap();
    assert!(matches!(rest.target, Target::Here(d) if found.definitions[d].name == "rest" && found.definitions[d].ty.as_deref() == Some("List Shape")));
    let total = found.definitions.iter().find(|d| d.declaration.as_deref() == Some("value:total")).unwrap();
    assert_eq!(total.ty.as_deref(), Some("(shapes : List Shape) -> Float"));

    // as JSON
    let json = found.json();
    assert!(json.starts_with("{\"format\": \"idyll-names/1\", \"file\": "), "{json}");
    assert!(json.contains("\"declaration\": \"value:total\", \"type\": \"(shapes : List Shape) -> Float\", \"local\": false}"), "{json}");
    assert!(json.contains("\"external\": {\"module\": \"Geometry\", \"name\": \"area\", \"kind\": \"value\", \"type\": \"(s : Shape) -> Float\"}"), "{json}");
}

#[test]
fn a_file_with_errors_says_what_resolved() {
    let dir = scratch("errors");
    let file = dir.join("Broken.idl");
    let text = "f : Int -> Int\nf x = x + 1\n\ng : Int\ng = f \"no\"\n\nh = nowhere 3\n";
    write(&file, text);
    let found = names_of(&file);
    let messages: Vec<&str> = found.errors.iter().map(|(_, m)| m.as_str()).collect();
    assert!(messages.contains(&"name not in scope: nowhere"), "{messages:?}");
    assert!(messages.iter().any(|m| m.starts_with("type mismatch")), "{messages:?}");
    let nowhere = found.errors.iter().find(|(_, m)| m.contains("nowhere")).unwrap().0;
    assert_eq!(&text[nowhere.0..nowhere.1], "nowhere");
    // what the checker could not type is null, the rest is there
    let ty = |name: &str| found.definitions.iter().find(|d| d.name == name).unwrap().ty.clone();
    assert_eq!(ty("f").as_deref(), Some("(_ : [1] Int) -> Int"));
    assert_eq!(ty("h"), None);
    assert!(found.references.iter().any(|r| r.span.0 == at(text, "f \"no", 0, 0)));

    // and a file that does not parse, its error alone
    write(&file, "f x = x +\n");
    let found = names_of(&file);
    assert_eq!(found.errors.len(), 1);
    assert!(found.errors[0].1.starts_with("parse error"), "{:?}", found.errors);
}

#[test]
fn a_local_is_renamed_where_it_is_in_scope() {
    let dir = package("local");
    let main = dir.join("src/Main.idl");
    let edits = renamed(&main, at(MAIN, "rest", 0, 1), "others").unwrap();
    assert_eq!(places(&edits), [format!("Main.idl:{}", at(MAIN, "rest", 0, 0)), format!("Main.idl:{}", at(MAIN, "rest", 1, 0))]);
    assert!(edits.iter().all(|e| e.text == "others" && e.span.1 - e.span.0 == 4));
    // a pattern's variable in another equation is another name
    let geometry = dir.join("src/Geometry.idl");
    let edits = renamed(&geometry, at(GEOMETRY, "r) = 3", 0, 0), "radius").unwrap();
    assert_eq!(places(&edits), [at(GEOMETRY, "r) = 3", 0, 0), at(GEOMETRY, "r * r", 0, 0), at(GEOMETRY, "r * r", 0, 4)].map(|b| format!("Geometry.idl:{b}")));
}

#[test]
fn a_private_definition_is_renamed_in_its_module() {
    let dir = package("private");
    let geometry = dir.join("src/Geometry.idl");
    let edits = renamed(&geometry, at(GEOMETRY, "helper n", 0, 2), "bump").unwrap();
    let expected: Vec<String> = [at(GEOMETRY, "helper :", 0, 0), at(GEOMETRY, "helper n", 0, 0), at(GEOMETRY, "helper 1", 0, 0)]
        .iter()
        .map(|b| format!("Geometry.idl:{b}"))
        .collect();
    assert_eq!(places(&edits), expected);
    let main = dir.join("src/Main.idl");
    let ran = Command::new(env!("CARGO_BIN_EXE_idyll"))
        .args(["rename", "src/Geometry.idl", "--at", &at(GEOMETRY, "helper n", 0, 0).to_string(), "--to", "bump", "--write", "--json"])
        .current_dir(&dir)
        .env("IDYLL_HOME", home())
        .output()
        .unwrap();
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
    let said = String::from_utf8(ran.stdout).unwrap();
    assert!(said.starts_with("{\"format\": \"idyll-rename/1\", \"edits\": [\n  {\"file\": \"src/Geometry.idl\", \"span\": ["), "{said}");
    let text = std::fs::read_to_string(&geometry).unwrap();
    assert_eq!(text.matches("bump").count(), 3);
    assert!(!text.contains("helper"));
    assert_eq!(std::fs::read_to_string(&main).unwrap(), MAIN);
    compiles(&dir);
}

#[test]
fn a_pub_definition_is_renamed_in_every_module_that_uses_it() {
    let dir = package("public");
    let main = dir.join("src/Main.idl");
    let edits = renamed(&main, at(MAIN, "area s", 0, 1), "size").unwrap();
    let mut expected: Vec<String> = [at(GEOMETRY, "area :", 0, 0), at(GEOMETRY, "area (Circle", 0, 0), at(GEOMETRY, "area (Rect", 0, 0)]
        .iter()
        .map(|b| format!("Geometry.idl:{b}"))
        .collect();
    // the `use`'s list, a use, and a use with its path
    expected.extend([at(MAIN, "area", 0, 0), at(MAIN, "area s", 0, 0), at(MAIN, "Geometry.area", 0, 9)].iter().map(|b| format!("Main.idl:{b}")));
    assert_eq!(places(&edits), expected);
    rename::write(&edits).unwrap();
    assert!(std::fs::read_to_string(&main).unwrap().contains("use Geometry (Shape, size, Log"));
    assert!(std::fs::read_to_string(&main).unwrap().contains("Geometry.size sh"));
    compiles(&dir);
}

#[test]
fn a_constructor_a_field_and_a_method_are_renamed_with_what_is_made_of_them() {
    let dir = package("members");
    let geometry = dir.join("src/Geometry.idl");
    // a constructor: in patterns, in terms, with its type's path
    let edits = renamed(&geometry, at(GEOMETRY, "Circle Float", 0, 0), "Round").unwrap();
    let main: Vec<usize> = edits.iter().filter(|e| e.disk.ends_with("Main.idl")).map(|e| e.span.0).collect();
    assert_eq!(main, [at(MAIN, "Circle 1.0", 0, 0), at(MAIN, "Shape.Circle", 0, 6)]);
    assert_eq!(edits.iter().filter(|e| e.disk.ends_with("Geometry.idl")).count(), GEOMETRY.matches("Circle").count());
    // a field: where the record is built, and read
    let edits = renamed(&geometry, at(GEOMETRY, "x :", 0, 0), "px").unwrap();
    assert_eq!(places(&edits), [at(GEOMETRY, "x :", 0, 0), at(GEOMETRY, "x = 0.0", 0, 0), at(GEOMETRY, "p.x", 0, 2)].map(|b| format!("Geometry.idl:{b}")));
    // a method: the trait's, each equation of the instance's, and its uses
    let edits = renamed(&dir.join("src/Main.idl"), at(MAIN, "describe (", 0, 0), "explain").unwrap();
    assert_eq!(edits.len(), 5, "{:?}", places(&edits));
    rename::write(&edits).unwrap();
    compiles(&dir);
    let renamed_type = renamed(&geometry, at(GEOMETRY, "Point =", 0, 0), "Pt").unwrap();
    // the record's type and its constructor, which share the name
    assert_eq!(renamed_type.len(), 4, "{:?}", places(&renamed_type));
    rename::write(&renamed_type).unwrap();
    compiles(&dir);
}

/// Two records with fields of the same names: which is meant where is the
/// checker's to say, by the type of what is read or updated.
const SHARED: &str = "\
record Point = { x : Float, y : Float }

record Point3 = { x : Float, y : Float, z : Float }

flat : (p : Point) -> Float
flat p = p.x

deep : (q : Point3) -> Float
deep q = q.x + q.z

moved : (p : Point) -> Point
moved p = { p | x = 1.0 }

raised : (q : Point3) -> Point3
raised q = { q | x = 2.0 }

main : () -> () ! Eff
main u = ()
";

#[test]
fn a_field_two_records_have_is_the_one_of_the_record_meant() {
    let dir = scratch("shared");
    write(&dir.join("Idyll.toml"), MANIFEST);
    let main = dir.join("src/Main.idl");
    write(&main, SHARED);
    let found = names_of(&main);
    assert!(found.errors.is_empty(), "{:?}", found.errors);
    let index_of = |declaration: &str| found.definitions.iter().position(|d| d.declaration.as_deref() == Some(declaration)).unwrap();
    let refers = |byte: usize| -> Vec<usize> {
        found
            .references
            .iter()
            .filter(|r| r.span.0 == byte)
            .filter_map(|r| match r.target {
                Target::Here(d) => Some(d),
                Target::External { .. } => None,
            })
            .collect()
    };
    let (point, point3) = (index_of("type:Point/x"), index_of("type:Point3/x"));
    assert_eq!(refers(at(SHARED, "p.x", 0, 2)), [point]);
    assert_eq!(refers(at(SHARED, "q.x", 0, 2)), [point3]);
    assert_eq!(refers(at(SHARED, "x = 1.0", 0, 0)), [point]);
    assert_eq!(refers(at(SHARED, "x = 2.0", 0, 0)), [point3]);

    // renamed in one record, read and updated as that record, and only there
    let edits = renamed(&main, at(SHARED, "x :", 0, 0), "px").unwrap();
    assert_eq!(places(&edits), [at(SHARED, "x :", 0, 0), at(SHARED, "p.x", 0, 2), at(SHARED, "x = 1.0", 0, 0)].map(|b| format!("Main.idl:{b}")));
    rename::write(&edits).unwrap();
    compiles(&dir);
}

#[test]
fn a_rename_that_would_change_the_program_is_refused() {
    let dir = package("refused");
    let (geometry, main) = (dir.join("src/Geometry.idl"), dir.join("src/Main.idl"));
    let refused = |file: &Path, byte: usize, to: &str| renamed(file, byte, to).expect_err("refused");
    let why = refused(&main, 0, "x");
    assert!(why.contains("no name at byte 0"), "{why}");
    let why = refused(&main, at(MAIN, "total :", 0, 0), "Total");
    assert!(why.contains("not a lower-case name"), "{why}");
    let why = refused(&geometry, at(GEOMETRY, "Circle Float", 0, 0), "circle");
    assert!(why.contains("not an upper-case name"), "{why}");
    let why = refused(&main, at(MAIN, "total :", 0, 0), "where");
    assert!(why.contains("keyword"), "{why}");
    let why = refused(&main, at(MAIN, "total :", 0, 0), "instance");
    assert!(why.contains("keyword"), "{why}");
    let why = refused(&main, at(MAIN, "map (", 0, 0), "fmap");
    assert!(why.contains("outside the package, in Std.Collections.List"), "{why}");
    let why = refused(&main, at(MAIN, "Nil", 0, 0), "Empty");
    assert!(why.contains("outside the package"), "{why}");
    // two definitions of one name
    let why = refused(&geometry, at(GEOMETRY, "helper n", 0, 0), "area");
    assert!(why.contains("would clash: duplicate binding of area"), "{why}");
    // a use the new name would take: `total rest` would be `total total`
    let why = refused(&main, at(MAIN, "rest", 0, 0), "total");
    assert!(why.contains("would capture the use of `total`"), "{why}");
    // the new name shadowing what a use under it means: `let p = p.x`
    let why = refused(&geometry, at(GEOMETRY, "d = p", 0, 0), "p");
    assert!(why.contains("would capture the use of `p`"), "{why}");
    // the new name shadowed where the name is used: `s :: rest -> area s`
    // with `area` renamed `s`
    let why = refused(&main, at(MAIN, "area s", 0, 0), "s");
    assert!(why.contains("would change what `s` means"), "{why}");
    // and nothing was written
    assert_eq!(std::fs::read_to_string(&main).unwrap(), MAIN);
    assert_eq!(std::fs::read_to_string(&geometry).unwrap(), GEOMETRY);
}

/// Where the commands keep Std compiled, for all of this binary's runs of
/// them: shared, so that only the first compiles it.
fn home() -> PathBuf {
    let home = std::env::temp_dir().join(format!("idyll-names-home-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    home
}

#[test]
fn the_commands_say_json_and_fail_only_on_what_they_cannot_read() {
    let dir = package("cli");
    let idyll = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_idyll")).args(args).current_dir(&dir).env("IDYLL_HOME", home()).output().unwrap();
        (out.status.code(), String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap())
    };
    let (code, json, _) = idyll(&["names", "src/Main.idl", "--json"]);
    assert_eq!(code, Some(0));
    assert!(json.starts_with("{\"format\": \"idyll-names/1\", \"file\": \"src/Main.idl\",\n \"errors\": [],\n \"definitions\": ["), "{json}");
    let (code, text, _) = idyll(&["names", "src/Main.idl"]);
    assert_eq!(code, Some(0));
    assert!(text.contains("value total : (shapes : List Shape) -> Float"), "{text}");
    let (code, json, stderr) = idyll(&["rename", "src/Main.idl", "--at", "0", "--to", "x", "--json"]);
    assert_eq!(code, Some(1));
    assert_eq!(json, "{\"format\": \"idyll-rename/1\", \"error\": \"there is no name at byte 0 of src/Main.idl\"}\n");
    assert!(stderr.contains("no name at byte 0"));
    let (code, _, stderr) = idyll(&["names", "src/Nowhere.idl"]);
    assert_eq!(code, Some(2));
    assert!(stderr.contains("cannot read"), "{stderr}");
    // a file in no package is read on its own, with Std
    let alone = scratch("alone").join("Alone.idl");
    write(&alone, "use Std.Collections.List (map)\n\nxs : List Int\nxs = map (\\n -> n + 1) #[1, 2]\n");
    let (code, json, _) = idyll(&["names", alone.to_str().unwrap(), "--json"]);
    assert_eq!(code, Some(0));
    assert!(json.contains("\"declaration\": \"value:xs\", \"type\": \"List Int\""), "{json}");
    assert!(json.contains("\"module\": \"Std.Collections.List\", \"name\": \"map\""), "{json}");
}

/// A package of derives (docs/ELAB.md), and one whose module uses one: what
/// the derive wrote is bound, in a file of its own, and nothing it wrote is
/// placed in the module's text.
#[test]
fn what_a_derive_writes_is_bound_and_never_in_the_file() {
    let root = scratch("derived");
    let derives = root.join("Derives");
    write(&derives.join("Idyll.toml"), "[package]\nname = \"Derives\"\nversion = \"0.1.0\"\n");
    write(
        &derives.join("src/Lib.idl"),
        "use Std.Elab (Data, Decl, Elab)\nuse Std.Elab.Decl.*\nuse Std.Elab as E\n\n\
         @pub\n@derive_macro(Count)\nderiveCount : Data -> List Decl ! Elab\n\
         deriveCount d = Source (\"@pub\\ncount\" ++ E.dataName d ++ \" : Int\\ncount\" ++ E.dataName d ++ \" = 2\") :: Nil\n",
    );
    let app = root.join("App");
    write(&app.join("Idyll.toml"), "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n[dependencies]\nDerives = { path = \"../Derives\" }\n");
    let main = "use Derives (Count)\n\n@derive(Count)\ndata Light = Red | Green\n\ntwice : Int\ntwice = countLight * 2\n";
    write(&app.join("src/Main.idl"), main);
    let found = names_of(&app.join("src/Main.idl"));
    assert!(found.errors.is_empty(), "{:?}", found.errors);
    for d in &found.definitions {
        assert!(d.span.1 <= main.len() && main[d.span.0..d.span.1] == d.name, "{} at {:?} is not written there", d.name, d.span);
    }
    for r in &found.references {
        assert!(r.span.1 <= main.len(), "a reference at {:?} is outside the file", r.span);
    }
    assert!(found.definitions.iter().all(|d| d.name != "countLight"), "the derived definition is not the file's");
}

/// A derive is a name of its own kind: what its attribute, a `use` and a
/// `@derive` say, whatever its function is called.
#[test]
fn a_derive_is_named_by_its_attribute() {
    let root = scratch("derive-names");
    let derives = root.join("Derives");
    write(&derives.join("Idyll.toml"), "[package]\nname = \"Derives\"\nversion = \"0.1.0\"\n");
    let count = "use Std.Elab (Data, Decl, Elab)\n\n@pub\ndata Count = Of Int\n\n-- counts constructors\n@pub\n@derive_macro(Count)\nderiveCount : Data -> List Decl ! Elab\nderiveCount d = Nil\n";
    let lib = "@pub\nuse Derives.Derive (Count)\n\nk : Count -> Int\nk c = 1\n";
    write(&derives.join("src/Derive.idl"), count);
    write(&derives.join("src/Lib.idl"), lib);
    let app = root.join("App");
    write(&app.join("Idyll.toml"), "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n[dependencies]\nDerives = { path = \"../Derives\" }\n");
    let main = "use Derives (Count)\nuse Derives as D\n\n@derive(Count)\ndata Light = Red | Green\n\n@derive(D.Count)\ndata Lamp = Lamp Count\n";
    write(&app.join("src/Main.idl"), main);

    let found = names_of(&derives.join("src/Derive.idl"));
    assert!(found.errors.is_empty(), "{:?}", found.errors);
    let d = found.definitions.iter().find(|d| d.kind.as_str() == "derive").expect("the derive");
    assert_eq!((d.name.as_str(), d.declaration.as_deref()), ("Count", Some("derive:Count")));
    assert_eq!(d.ty.as_deref(), Some("(_ : [0..1] Data) -> List Decl ! Elab"));
    let at = count.find("macro(Count").unwrap() + 6;
    assert_eq!(d.span, (at, at + 5));

    // the `use` names the type and the derive; each `@derive` the derive
    let found = names_of(&app.join("src/Main.idl"));
    assert!(found.errors.is_empty(), "{:?}", found.errors);
    let uses: Vec<(usize, &str)> = found
        .references
        .iter()
        .filter_map(|r| match &r.target {
            Target::External { name, kind, .. } if name == "Count" => Some((r.span.0, kind.as_str())),
            _ => None,
        })
        .collect();
    let at: Vec<usize> = main.match_indices("Count").map(|(i, _)| i).collect();
    let mut expected = vec![(at[0], "derive"), (at[0], "type"), (at[1], "derive"), (at[2], "derive"), (at[3], "type")];
    let mut uses = uses;
    uses.sort();
    expected.sort();
    assert_eq!(uses, expected);

    // renamed, with the type that the package's own `use` brings with it
    let edits = renamed(&derives.join("src/Derive.idl"), count.find("macro(Count").unwrap() + 6, "Tally").expect("renamed");
    let mut places: Vec<(bool, usize)> = edits.iter().map(|e| (e.file.ends_with("Lib.idl"), e.span.0)).collect();
    places.sort();
    let c: Vec<usize> = count.match_indices("Count").map(|(i, _)| i).collect();
    // (not the function's name, `deriveCount`)
    let own = [c[0], c[1]].map(|i| (false, i));
    let given = lib.match_indices("Count").map(|(i, _)| (true, i));
    assert_eq!(places, own.into_iter().chain(given).collect::<Vec<_>>());
}
