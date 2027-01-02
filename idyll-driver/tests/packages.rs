//! Multi-package builds: `Idyll.toml` manifests, a local path dependency, and
//! `@pub` gating between packages.

mod common;

use common::said;
use idyll::package::{DepSource, Manifest};
use idyll::{Profile, pipeline};
use std::path::{Path, PathBuf};

/// A directory of this test's own, holding the fixtures, emptied first.
fn scratch(who: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("idyll-pkg-{}-{who}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    common::fixtures(&dir);
    dir
}

#[test]
fn manifest_parses_cargo_style() {
    let dir = scratch("manifest");
    let m = Manifest::load(&common::fixture(&dir, "App")).unwrap().expect("app has a manifest");
    assert_eq!(m.name, "App");
    assert_eq!(m.version, "0.1.0");
    assert_eq!(m.deps.len(), 1);
    assert_eq!(m.deps[0].name, "Util");
    assert_eq!(m.deps[0].source, DepSource::Path(PathBuf::from("../Util")));
}

#[test]
fn builds_app_against_a_path_dependency() {
    let dir = scratch("path-dep");
    let out = pipeline::build(&common::fixture(&dir, "App"), Profile::Debug, &common::OPTS);
    assert!(said(&out).is_empty(), "unexpected diagnostics: {:?}", said(&out));
    // [1..5] -> double -> *3 -> sum  ==  (2+4+6+8+10)*3 == 90
    assert_eq!(common::value(&out), "90");
}

/// Functions with local recursive functions, in a package and in what it
/// depends on, with types that compute across the two: what a package keeps
/// says the local functions' types, which nothing else does. Built again,
/// the dependency is read back from what the first build kept.
#[test]
fn the_local_functions_of_packages_are_linked_with_their_types() {
    let dir = scratch("locals");
    let (util, app) = (dir.join("Two/Util"), dir.join("Two/App"));
    common::write(&util.join("Idyll.toml"), "[package]\nname = \"Util\"\nversion = \"0.1.0\"\n");
    common::write(&util.join("src/Lib.idl"), include_str!("../../compiler/idyllic/tests/support/TwoPackagesUtil.idl"));
    common::write(&app.join("Idyll.toml"), "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n[dependencies]\nUtil = { path = \"../Util\" }\n");
    common::write(&app.join("src/Main.idl"), include_str!("../../compiler/idyllic/tests/support/TwoPackagesApp.idl"));
    for _ in 0..2 {
        let out = pipeline::build(&app, Profile::Debug, &common::OPTS);
        assert!(said(&out).is_empty(), "{:?}", said(&out));
        assert_eq!(common::printed(&out), "<xxx> 4 10 noyesyes 1 2\n");
    }
}

/// A goal (`?name`) is an error in the package it is in, in any profile, and
/// one in a dependency stops what depends on it: standing for an erased
/// proof it is never reached, so the program would run on a false proof
/// (TC2-02).
#[test]
fn a_goal_is_not_built_in_a_package_or_a_dependency() {
    let dir = scratch("goals");
    let (proofs, app) = (dir.join("Goals/Proofs"), dir.join("Goals/App"));
    let lemma = |is: &str| {
        let text = format!("@pub\nlemma : (n : Int) -> Int\nlemma n = {is}\n\n@pub\nonly : (p : [0] Int) -> Int -> Int\nonly p n = n\n");
        common::write(&proofs.join("src/Lib.idl"), &text);
    };
    common::write(&proofs.join("Idyll.toml"), "[package]\nname = \"Proofs\"\nversion = \"0.1.0\"\n");
    common::write(&app.join("Idyll.toml"), "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n[dependencies]\nProofs = { path = \"../Proofs\" }\n");
    common::write(&app.join("src/Main.idl"), "use Proofs (lemma, only)\n\nonly (lemma 1) 3\n");
    lemma("?later");
    for profile in [Profile::Debug, Profile::Release] {
        for package in [&proofs, &app] {
            let out = pipeline::build(package, profile, &common::OPTS);
            assert!(out.errors() > 0 && !out.runnable(), "{profile:?} {}", package.display());
            assert!(said(&out).iter().any(|d| d == "goal ?later: ?later : Int"), "{:?}", said(&out));
        }
    }
    // filled, it builds
    lemma("n");
    for profile in [Profile::Debug, Profile::Release] {
        let out = pipeline::build(&app, profile, &common::OPTS);
        assert!(said(&out).is_empty(), "{:?}", said(&out));
        assert_eq!(common::value(&out), "3");
    }
}

/// A package has one root, as the compiler's own loader says: `Main.idl`
/// and `Lib.idl` side by side are refused, where both used to be taken as
/// the root and one of them lost (`run` found no `main`, `use P.Main` no
/// module). `Lib.idl` alone may have the `main` that `run` runs.
#[test]
fn a_package_has_one_root() {
    let dir = scratch("roots");
    let two = dir.join("TwoRoots");
    common::write(&two.join("Idyll.toml"), "[package]\nname = \"TwoRoots\"\nversion = \"0.1.0\"\n");
    common::write(&two.join("src/Lib.idl"), "@pub\nuse TwoRoots.Parts\n");
    common::write(&two.join("src/Main.idl"), "use TwoRoots.Parts (answer)\n\nmain : () -> () ! Console\nmain u = writeLine \"answer ${answer}\"\n");
    common::write(&two.join("src/Parts.idl"), "@pub\nanswer : Int\nanswer = 42\n");
    let out = pipeline::build(&two, Profile::Debug, &common::OPTS);
    let got = said(&out);
    assert!(
        got.len() == 1 && got[0].contains("`TwoRoots` has both src/Lib.idl and src/Main.idl") && got[0].contains("a package has one root"),
        "{got:?}"
    );
    // a module and a directory's `Mod.idl` of the same name, likewise
    let twice = dir.join("Twice");
    common::write(&twice.join("src/Main.idl"), "use Twice.Shapes (n)\n\nn\n");
    common::write(&twice.join("src/Shapes.idl"), "@pub\nn : Int\nn = 1\n");
    common::write(&twice.join("src/Shapes/Mod.idl"), "@pub\nn : Int\nn = 2\n");
    let out = pipeline::build(&twice, Profile::Debug, &common::OPTS);
    let got = said(&out);
    assert!(got.len() == 1 && got[0].contains("would both be the module `Shapes`"), "{got:?}");
    // with the command line in `Lib.idl`, it builds and runs
    std::fs::remove_file(two.join("src/Main.idl")).unwrap();
    common::write(
        &two.join("src/Lib.idl"),
        "@pub\nuse TwoRoots.Parts\n\nmain : () -> () ! Console\nmain u = writeLine \"answer ${answer}\"\n",
    );
    let out = pipeline::build(&two, Profile::Debug, &common::OPTS);
    assert!(said(&out).is_empty(), "{:?}", said(&out));
    assert_eq!(common::printed(&out), "answer 42\n");
}

#[test]
fn every_package_has_std_without_asking_for_it() {
    // no `[dependencies]` line names it, and the package builds and runs
    // against it, on the machine as compiled from what the build kept
    let dir = scratch("std");
    let app = common::fixture(&dir, "App");
    common::write(&app.join("src/Main.idl"), "use Std.Collections.List (sum, reverse)
use Std.Num.Nat (fromInt)

sum (reverse (Std.Collections.List.range 1 (fromInt 4)))
");
    let out = pipeline::build(&app, Profile::Debug, &common::OPTS);
    assert!(said(&out).is_empty(), "{:?}", said(&out));
    assert_eq!(common::value(&out), "10");
}

#[test]
fn a_native_type_crosses_package_boundaries() {
    // `MArray` is declared `@native` in Std, and a signature here names it:
    // Std's compiled package has to give it, as it gives its data types
    let dir = scratch("native");
    let app = common::fixture(&dir, "App");
    common::write(&app.join("src/Main.idl"), "use Std.Collections.Mut.Array (MArray, new, write, freeze)

filled : (n : Int) -> MArray Int
filled n = write (new n 1) 0 7

Std.Collections.Array.getOrAbort (freeze (filled 3)) 0 + Std.Collections.Array.length (freeze (filled 3))
");
    let out = pipeline::build(&app, Profile::Debug, &common::OPTS);
    assert!(said(&out).is_empty(), "{:?}", said(&out));
    assert_eq!(common::value(&out), "10");
}

#[test]
fn a_module_and_the_type_it_is_named_for_are_used_together() {
    // `use Shape (Shape, ..)` brings the type from the module of its name;
    // the second pass over the `use`s found the type it had brought, and
    // took the path for it
    let dir = scratch("module-type");
    let app = common::fixture(&dir, "App");
    common::write(&app.join("src/Shape.idl"), "data Shape = Circle Int | Square Int\nuse Shape.*\n\narea : Shape -> Int\narea (Circle r) = 3 * r * r\narea (Square s) = s * s\n");
    common::write(&app.join("src/Main.idl"), "use Shape (Shape, area)\nuse Shape.Shape.*\n\nbig : Shape\nbig = Square 5\n\narea big + area (Circle 1)\n");
    let out = pipeline::build(&app, Profile::Debug, &common::OPTS);
    assert!(said(&out).is_empty(), "{:?}", said(&out));
    assert_eq!(common::value(&out), "28");
}

#[test]
fn private_names_do_not_cross_package_boundaries() {
    // `Util` exports `double`, `map`, `scale` and `sum` (all `@pub`) but not
    // `secret`.
    let dir = scratch("private");
    let out = pipeline::build(&common::fixture(&dir, "Util"), Profile::Debug, &common::OPTS);
    assert!(said(&out).is_empty(), "{:?}", said(&out));
    let util = out.program.last().unwrap();
    let mut names: Vec<_> = util
        .names
        .exports
        .iter()
        .filter(|(_, _, _, vis)| format!("{vis:?}") == "Public")
        .map(|(_, name, _, _)| name.clone())
        .collect();
    names.sort();
    assert_eq!(names, vec!["double", "map", "scale", "sum"]);

    // And a dependent that asks for it anyway is told why not.
    let app = common::fixture(&dir, "App");
    common::write(&app.join("src/Main.idl"), "use Util (secret)\n\nsecret 1\n");
    let out = pipeline::build(&app, Profile::Debug, &common::OPTS);
    assert_eq!(said(&out), ["secret is private to Util: used here"]);
}

/// A package that never mentions visibility has none: every module sees all
/// of every other. That is as far as it goes: another package sees only
/// what is `@pub`.
#[test]
fn without_pub_everything_is_visible_inside_the_package() {
    let dir = scratch("no-pub");
    let plain = dir.join("Plain");
    common::write(&plain.join("Idyll.toml"), "[package]\nname = \"Plain\"\n");
    common::write(
        &plain.join("src/Helpers.idl"),
        "a : Int -> Int\na x = x\n\nb : Int -> Int\nb y = y\n\nc : Int\nc = 1\n",
    );
    common::write(&plain.join("src/Lib.idl"), "use Helpers (a, b, c)\n\nd : Int\nd = a (b c)\n\nd\n");
    let out = pipeline::build(&plain, Profile::Debug, &common::OPTS);
    assert!(said(&out).is_empty(), "{:?}", said(&out));
    assert_eq!(common::value(&out), "1");

    let app = dir.join("User");
    common::write(
        &app.join("Idyll.toml"),
        "[package]\nname = \"User\"\n\n[dependencies]\nPlain = { path = \"../Plain\" }\n",
    );
    common::write(&app.join("src/Main.idl"), "use Plain (d)\n\nd\n");
    let out = pipeline::build(&app, Profile::Debug, &common::OPTS);
    assert_eq!(said(&out), ["d is private to Plain: used here"]);
}

// --- module ordering within a package ----------------------------------------

#[test]
fn modules_are_compiled_in_dependency_order() {
    // `Layers` has `Alpha.idl` (needs `Zeta`), `Zeta.idl` and `Main.idl`.
    // Modules are discovered in filename order, so `Alpha` comes first and
    // everything it uses comes later -- checking and running both have to
    // sort that out.
    let dir = scratch("layers");
    let out = pipeline::build(&common::fixture(&dir, "Layers"), Profile::Debug, &common::OPTS);
    assert!(said(&out).is_empty(), "unexpected diagnostics: {:?}", said(&out));
    // describe 20 == (20 / 2) + 1 == 11; twentyOne == 42 / 2 == 21
    assert_eq!(common::value(&out), "32");
}

#[test]
fn a_recursive_definition_of_another_module_is_lowered_by_its_type() {
    // A program run from what its build kept is linked from its compiled
    // package alone. Its recursive definitions are constants there, and the
    // lowering has to know their types: once it did not, and what `count`
    // answers was given to `+` as an `any`, which no runtime has.
    let dir = scratch("recursive");
    let app = common::fixture(&dir, "App");
    common::write(&app.join("src/Count.idl"), "count : (n : Int) -> Int ! Div
count n = if n == 0 then 0 else 1 + count (n - 1)

answer : Int ! Div
answer = count 5
");
    common::write(&app.join("src/Main.idl"), "Count.answer + 1\n");
    let out = pipeline::build(&app, Profile::Debug, &common::OPTS);
    assert!(said(&out).is_empty(), "{:?}", said(&out));
    assert_eq!(common::value(&out), "6");
}

/// Debug runs on Glade and release as an executable Silo builds, unless
/// `Idyll.toml` or a flag says otherwise -- and a release backend nobody named
/// gives way to Glade when there is no executable to be had.
#[test]
fn a_manifest_chooses_the_backend() {
    use idyll::package::ProfileConfig;
    use idyll::{Backend, Resolved};

    let bare = Path::new("no/such/place");
    let debug = Resolved::resolve(Profile::Debug, bare, ProfileConfig::default());
    assert_eq!(debug.backend, Backend::Glade);
    assert_eq!(debug.fallback(), None);
    let release = Resolved::resolve(Profile::Release, bare, ProfileConfig::default());
    assert_eq!(release.backend, Backend::Silo);
    assert_eq!(release.fallback().map(|r| r.backend), Some(Backend::Glade));

    let dir = std::env::temp_dir().join(format!("idyll-backend-manifest-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/Main.idl"), "1\n").unwrap();
    std::fs::write(
        dir.join("Idyll.toml"),
        "[package]\n\
         name = \"Chosen\"\n\
         \n\
         [profile.debug]\n\
         backend = \"glade\"   # what it would be anyway\n\
         \n\
         [profile.release]\n\
         native = true\n",
    )
    .unwrap();

    let m = Manifest::load(&dir).unwrap().expect("a manifest");
    assert_eq!(m.profile("debug").backend, Some(Backend::Glade));
    assert_eq!(m.profile("release").backend, Some(Backend::Silo));
    // A profile the manifest says nothing about keeps its built-in meaning.
    assert_eq!(m.profile("bench"), ProfileConfig::default());

    let debug = Resolved::resolve(Profile::Debug, &dir, ProfileConfig::default());
    assert_eq!(debug.backend, Backend::Glade);
    // Named in the manifest, so it is what the package gets or an error.
    let release = Resolved::resolve(Profile::Release, &dir, ProfileConfig::default());
    assert_eq!(release.backend, Backend::Silo);
    assert_eq!(release.fallback(), None);

    // A flag beats the manifest.
    let flagged = Resolved::resolve(Profile::Release, &dir, ProfileConfig { backend: Some(Backend::Glade), ..ProfileConfig::default() });
    assert_eq!(flagged.backend, Backend::Glade);

    std::fs::remove_dir_all(&dir).ok();
}

// --- constructors a package re-exports -----------------------------------------

/// A library whose root re-exports a sibling module's type and constructors,
/// and an app using it as `main` says.
fn reexporting_pair(what: &str, main: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("idyll-reexport-{}-{what}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let lib = dir.join("shapes");
    let app = dir.join("app");
    for (path, text) in [
        (lib.join("Idyll.toml"), "[package]\nname = \"Shapes\"\nversion = \"0.1.0\"\n"),
        (lib.join("src/Lib.idl"), "@pub use Shapes.Kinds (Shape, area)\n@pub use Shapes.Kinds.Shape.*\n"),
        (
            lib.join("src/Kinds.idl"),
            "@pub data Shape = Square Int | Rect Int Int\n\n\
             @pub area : (s : [] Shape) -> Int\narea s = case s of\n  Shape.Square n -> n * n\n  Shape.Rect w h -> w * h\n",
        ),
        (
            app.join("Idyll.toml"),
            "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n\
             [dependencies]\nShapes = { path = \"../shapes\" }\n",
        ),
        (app.join("src/Main.idl"), main),
    ] {
        common::write(&path, text);
    }
    app
}

/// What the app comes to: its value, or what was said instead.
fn run_app(app: &Path) -> String {
    let out = pipeline::build(app, Profile::Debug, &common::OPTS);
    if !said(&out).is_empty() {
        return said(&out).join("\n");
    }
    let ran = common::run(&out);
    match ran.evaluation {
        Some(idyllic::pipeline::Evaluation::Value(v)) if !ran.ran_main => v,
        _ => ran.printed,
    }
}

#[test]
fn a_package_root_can_re_export_constructors_flat() {
    // Named in the `use`, as `use Shapes::Square` would be in Rust.
    let named = reexporting_pair("named", "use Shapes (area, Square)\n\narea (Square 4)\n");
    assert_eq!(run_app(&named), "16");
    // A bare `use` brings every one.
    let all = reexporting_pair("all", "use Shapes\n\narea (Rect 2 3)\n");
    assert_eq!(run_app(&all), "6");
    // Without either, they stay under their type.
    let qualified = reexporting_pair("qualified", "use Shapes (area, Shape)\n\narea (Shape.Square 3)\n");
    assert_eq!(run_app(&qualified), "9");
    let unnamed = reexporting_pair("unnamed", "use Shapes (area)\n\narea (Square 4)\n");
    assert!(run_app(&unnamed).contains("not in scope: Square"), "{}", run_app(&unnamed));
}

/// Two libraries, `shapes` and `figures`, each with its own `Shape`, and an
/// app using both.
fn two_shapes(what: &str, main: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("idyll-two-shapes-{}-{what}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let app = dir.join("app");
    let mut files = vec![
        (
            app.join("Idyll.toml"),
            "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n\
             [dependencies]\nShapes = { path = \"../shapes\" }\nFigures = { path = \"../figures\" }\n"
                .to_string(),
        ),
        (app.join("src/Main.idl"), main.to_string()),
    ];
    for (lib, ctor, area) in [("shapes", "Square", "n * n"), ("figures", "Circle", "3 * n * n")] {
        let name = idyll::package::as_package_name(lib);
        let root = dir.join(lib);
        files.push((root.join("Idyll.toml"), format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n")));
        files.push((
            root.join("src/Lib.idl"),
            format!(
                "@pub data Shape = {ctor} Int\n\n\
                 @pub {lib}Area : (s : [] Shape) -> Int\n{lib}Area s = case s of\n  Shape.{ctor} n -> {area}\n\n\
                 @pub {lib}Unit : Shape\n{lib}Unit = Shape.{ctor} 1\n"
            ),
        ));
    }
    for (path, text) in files {
        common::write(&path, &text);
    }
    app
}

#[test]
fn only_std_is_called_std() {
    // the checker takes Std's word for what a native is, so no package is
    // Std but the one the compiler carries: not the one built, not what it
    // depends on at any remove, and not by the name a dependency is given
    let dir = scratch("std-name");
    let manifest = |name: &str, deps: &str| format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n\n[dependencies]\n{deps}");
    let native = "data Void\n\n@native\narrayLen : {a : Type} -> (xs : [0..1] Array a) -> Void\n";
    for (path, text) in [
        ("rogue/Idyll.toml", manifest("Std", "")),
        ("rogue/src/Lib.idl", native.to_string()),
        ("mid/Idyll.toml", manifest("Mid", "Rogue = { path = \"../rogue\" }\n")),
        ("mid/src/Lib.idl", "@pub\none : Int\none = 1\n".to_string()),
        ("app/Idyll.toml", manifest("App", "Mid = { path = \"../mid\" }\n")),
        ("app/src/Main.idl", "main : () -> () ! Eff\nmain () = writeLine \"ran\"\n".to_string()),
        ("other/Idyll.toml", manifest("Other", "")),
        ("other/src/Lib.idl", native.to_string()),
        ("alias/Idyll.toml", manifest("Alias", "Std = { path = \"../other\" }\n")),
        ("alias/src/Main.idl", "main : () -> () ! Eff\nmain () = writeLine \"ran\"\n".to_string()),
    ] {
        common::write(&dir.join(path), &text);
    }
    for (package, why) in [
        ("rogue", "only the standard library is called `Std`"),
        ("mid", "only the standard library is called `Std`"),
        ("app", "only the standard library is called `Std`"),
        ("alias", "`Std` is the standard library, which every package has"),
    ] {
        let out = pipeline::build(&dir.join(package), Profile::Debug, &common::OPTS);
        let said = said(&out);
        assert!(said.iter().any(|m| m.contains(why)), "{package}: {said:?}");
    }
}

#[test]
fn two_packages_may_each_declare_a_type_of_one_name() {
    // Each package's `Shape` is its own: both work side by side.
    let both = two_shapes(
        "both",
        "use Shapes (shapesArea, shapesUnit)\nuse Figures (figuresArea, figuresUnit)\n\n\
         main : () -> () ! Eff\nmain () = let u = println (shapesArea shapesUnit) in println (figuresArea figuresUnit)\n",
    );
    assert_eq!(run_app(&both), "1\n3\n");
    // One package's value is no value of the other's type.
    let crossed =
        two_shapes("crossed", "use Shapes (shapesArea)\nuse Figures (figuresUnit)\n\nshapesArea figuresUnit\n");
    // Both are printed `Shape`, and the message says which is from where,
    // by package and version.
    let got = run_app(&crossed);
    assert!(got.contains("type mismatch: expected Shape, but this has type Shape"), "{got}");
    let out = pipeline::build(&crossed, Profile::Debug, &common::OPTS);
    let help: Vec<&String> = out.reported.iter().flat_map(|r| &r.diagnostics).flat_map(|d| &d.help).collect();
    assert!(
        help.iter().any(|h| *h == "`Shape` is two types here: the one expected is from `Shapes@0.1.0`, this one from `Figures@0.1.0`"),
        "{help:?}"
    );
    // Named bare, `Shape` is neither's: a dependency's type is in scope only
    // where a `use` brings it.
    let unnamed = two_shapes("unnamed", "f : Shape -> Shape\nf s = s\n\n1\n");
    assert!(run_app(&unnamed).contains("not in scope: Shape"), "{}", run_app(&unnamed));
    let chosen = two_shapes(
        "chosen",
        "use Shapes (Shape, shapesArea)\n\nf : (s : [] Shape) -> Int\nf s = shapesArea s\n\nf (Shape.Square 5)\n",
    );
    assert_eq!(run_app(&chosen), "25");
}

#[test]
fn a_type_of_the_package_itself_shadows_one_of_the_same_name_elsewhere() {
    // `Shape` here is the app's, whatever its dependencies declare -- and so
    // is `Maybe`, which the prelude declares too.
    let local = two_shapes(
        "local",
        "data Shape = Dot\n\ndata Maybe = Maybe Int\n\n\
         f : Shape -> Int\nf s = case s of\n  Shape.Dot -> 7\n\n\
         g : Maybe -> Int\ng m = case m of\n  Maybe.Maybe n -> n\n\n\
         main : () -> () ! Eff\nmain () = let u = println (f Shape.Dot) in println (g (Maybe.Maybe 2))\n",
    );
    assert_eq!(run_app(&local), "7\n2\n");
}

#[test]
fn a_file_alone_is_named_as_a_module_too() {
    let dir = std::env::temp_dir().join(format!("idyll-lone-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    common::write(&dir.join("hello.idl"), "1 + 1\n");
    common::write(&dir.join("Sum.idl"), "1 + 1\n");
    let refused = pipeline::build(&dir.join("hello.idl"), Profile::Debug, &common::OPTS);
    let got = common::said(&refused);
    assert!(got.len() == 1 && got[0].contains("is a module, and a module's name is PascalCase: rename it to Hello.idl"), "{got:?}");
    let out = pipeline::build(&dir.join("Sum.idl"), Profile::Debug, &common::OPTS);
    assert_eq!(common::value(&out), "2");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A package that depends, by path, on `Bindings`, whose directory is
/// `bindings/idyll` in a git repository: `Game`'s own, or another (as a
/// game's scripts depend on Mira's bindings, in Mira's repository).
fn bindings_beside(who: &str, game_in_its_repo: bool) -> (PathBuf, PathBuf) {
    let root = std::env::temp_dir().join(format!("idyll-dirdep-{}-{who}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (engine, game) = match game_in_its_repo {
        true => (root.join("Engine"), root.join("Engine").join("games").join("Game")),
        false => (root.join("Engine"), root.join("Game")),
    };
    std::fs::create_dir_all(engine.join(".git")).unwrap();
    common::write(&engine.join("bindings/idyll/Idyll.toml"), "[package]\nname = \"Bindings\"\nversion = \"0.1.0\"\n");
    common::write(&engine.join("bindings/idyll/src/Lib.idl"), "@pub\ndouble : Int -> Int\ndouble n = n * 2\n");
    let to = if game_in_its_repo { "../../bindings/idyll" } else { "../Engine/bindings/idyll" };
    common::write(
        &game.join("Idyll.toml"),
        &format!("[package]\nname = \"Game\"\nversion = \"0.1.0\"\n\n[dependencies]\nBindings = {{ path = \"{to}\" }}\n"),
    );
    common::write(&game.join("src/Main.idl"), "use Bindings (double)\n\ndouble 21\n");
    (root, game)
}

/// Its directory's name was chosen in that other repository, where the
/// package building can't rename it: it is not held to PascalCase.
#[test]
fn a_path_dependency_in_another_repository_is_not_held_to_pascal_case() {
    let (root, game) = bindings_beside("other", false);
    let out = pipeline::build(&game, Profile::Debug, &common::OPTS);
    assert!(said(&out).is_empty(), "unexpected diagnostics: {:?}", said(&out));
    assert_eq!(common::value(&out), "42");
    let _ = std::fs::remove_dir_all(&root);
}

/// In the repository of the package building, it is.
#[test]
fn a_path_dependency_in_the_same_repository_is_held_to_pascal_case() {
    let (root, game) = bindings_beside("same", true);
    let got = said(&pipeline::build(&game, Profile::Debug, &common::OPTS));
    assert!(got.iter().any(|d| d.contains("rename it to `bindings/Bindings`")), "{got:?}");
    let _ = std::fs::remove_dir_all(&root);
}
