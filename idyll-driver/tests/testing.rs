//! `idyll test`: a package's `@test` definitions, run by `Std.Test`'s
//! runner, each in turn, one failing not stopping the rest.

mod common;

use common::said;
use idyll::{Profile, pipeline};
use idyllic::pipeline::{Evaluation, TestSelection};
use std::path::PathBuf;

/// A package of this test's own: a root module with two tests, one of which
/// fails, and a module with one of its own.
fn package(who: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("idyll-test-{}-{who}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    common::write(&dir.join("Idyll.toml"), "[package]\nname = \"Tested\"\nversion = \"0.1.0\"\n");
    common::write(
        &dir.join("src/Main.idl"),
        "use Std.Test (assertEq)\nuse Maths (double)\n\n\
         @test\naddsUp : () -> () ! Test\naddsUp u = assertEq (1 + 2) 3 \"sums\"\n\n\
         @test\nbreaks : () -> () ! Test\nbreaks u = assertEq (double 2) 5 \"doubling\"\n\n\
         main : () -> () ! Eff\nmain u = writeLine \"not a test\"\n",
    );
    common::write(
        &dir.join("src/Maths.idl"),
        "use Std.Test (assertEq)\n\n@pub\ndouble : (n : Int) -> Int\ndouble n = n * 2\n\n\
         @test\ndoubles : () -> () ! Test\ndoubles u = assertEq (double 21) 42 \"forty-two\"\n",
    );
    dir
}

/// What running the tests `selection` picks printed, and how it ended.
fn tested(dir: &PathBuf, selection: &TestSelection) -> (String, Option<Evaluation>) {
    common::on_big_stack(|| {
        let out = pipeline::build_tests(dir, Profile::Debug, &common::OPTS, selection);
        assert!(said(&out).is_empty(), "{:?}", said(&out));
        let ran = idyllic::pipeline::run_compiled(&out.packages(), &common::OPTS, Vec::new());
        (ran.printed.replace("\r\n", "\n"), ran.evaluation)
    })
}

#[test]
fn every_test_runs_and_a_failure_says_why() {
    let (printed, ended) = tested(&package("all"), &TestSelection::default());
    assert_eq!(
        printed,
        "running 3 tests\ntest addsUp ... ok\ntest breaks ... FAILED\n    doubling: expected 5, got 4\ntest Maths.doubles ... ok\n\n\
         test result: FAILED. 2 passed; 1 failed\n"
    );
    assert_eq!(ended, Some(Evaluation::Exited(1)));
}

#[test]
fn tests_are_picked_by_their_names() {
    let dir = package("filter");
    // a part of the name, `Module.test`
    let some = TestSelection { filter: Some("doubl".into()), exact: false };
    let (printed, ended) = tested(&dir, &some);
    assert_eq!(printed, "running 1 test\ntest Maths.doubles ... ok\n\ntest result: ok. 1 passed; 0 failed\n");
    assert_ne!(ended, Some(Evaluation::Exited(1)));
    // or the whole of it
    let exact = TestSelection { filter: Some("addsUp".into()), exact: true };
    assert!(tested(&dir, &exact).0.contains("running 1 test\ntest addsUp ... ok"));
    let none = TestSelection { filter: Some("adds".into()), exact: true };
    assert!(tested(&dir, &none).0.starts_with("running 0 tests"));
}

/// As `idyll test` runs them, each alone: a test stopped by an error of its
/// own fails and stops no other, and what a test printed is its own.
#[test]
fn a_test_that_stops_stops_no_other() {
    let dir = package("alone");
    common::write(
        &dir.join("src/Maths.idl"),
        "use Std.Test (assertEq)\n\n@pub\ndouble : (n : Int) -> Int\ndouble n = n * 2\n\n\
         @test\ndivides : () -> () ! Eff\ndivides u = println (10 / (double 0))\n\n\
         @test\nsays : () -> () ! Eff\nsays u = let p = writeLine \"before\" in assertEq 1 2 \"one\"\n",
    );
    let told = common::on_big_stack(|| {
        let out = pipeline::build_tests(&dir, Profile::Debug, &common::OPTS, &TestSelection::default());
        assert!(said(&out).is_empty(), "{:?}", said(&out));
        let linked = idyllic::pipeline::link_compiled(&out.packages(), &common::OPTS);
        idyll::testing::run_each(linked.cut.as_deref().expect("lowered"), 2).expect("run")
    });
    let names: Vec<(&str, bool)> = told.iter().map(|t| (t.name.as_str(), t.passed)).collect();
    assert_eq!(names, [("addsUp", true), ("breaks", false), ("Maths.divides", false), ("Maths.says", false)]);
    assert!(told[2].said.contains("zero"), "{:?}", told[2]);
    assert_eq!((told[3].printed.replace("\r\n", "\n").as_str(), told[3].said.as_str()), ("before\n", "one: expected 2, got 1"));
    let report = idyll::testing::report(&told);
    assert!(report.ends_with("test result: FAILED. 1 passed; 3 failed\n"), "{report}");
    assert!(report.contains("\n---- Maths.says ----\nbefore\none: expected 2, got 1\n"), "{report}");
}

#[test]
fn a_build_runs_main_and_not_the_tests() {
    let dir = package("main");
    let printed = common::on_big_stack(|| common::printed(&pipeline::build(&dir, Profile::Debug, &common::OPTS)));
    assert_eq!(printed, "not a test\n");
}

#[test]
fn a_test_is_a_unit_function_as_main_is() {
    let dir = package("type");
    common::write(&dir.join("src/Maths.idl"), "@test\nwrong : (n : Int) -> Int\nwrong n = n\n");
    let said = common::on_big_stack(|| said(&pipeline::build_tests(&dir, Profile::Debug, &common::OPTS, &TestSelection::default())));
    assert!(said.iter().any(|m| m.contains("a test has the wrong type")), "{said:?}");
}

/// A package whose modules use each other's instances: `Alpha`'s wants
/// `Zeta`'s, a module after it by name, and `Omega`'s wants `Alpha`'s, one
/// before it, each through a `use` of the module.
fn instances(who: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("idyll-test-{}-{who}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    common::write(&dir.join("Idyll.toml"), "[package]\nname = \"Shown\"\nversion = \"0.1.0\"\n");
    common::write(
        &dir.join("src/Main.idl"),
        "use Omega (O, omega)\n\nmain : () -> () ! Eff\nmain u = writeLine (display (omega 3))\n",
    );
    common::write(
        &dir.join("src/Alpha.idl"),
        "use Std.Test (assertEq)\nuse Zeta (Z)\nuse Zeta.Z.*\n\n@pub data A = A Z\n\n\
         instance Display A where\n  display (A z) = \"A(\" ++ display z ++ \")\"\n\n\
         @test\nshowsA : () -> () ! Test\nshowsA u = assertEq (display (A (Z 1))) \"A(Z1)\" \"alpha\"\n",
    );
    common::write(
        &dir.join("src/Omega.idl"),
        "use Std.Test (assertEq)\nuse Alpha (A)\nuse Alpha.A.*\nuse Zeta.Z.*\n\n@pub data O = O A\n\n\
         instance Display O where\n  display (O a) = \"O(\" ++ display a ++ \")\"\n\n\
         @pub\nomega : Int -> O\nomega n = O (A (Z n))\n\n\
         @test\nshowsO : () -> () ! Test\nshowsO u = assertEq (display (omega 2)) \"O(A(Z2))\" \"omega\"\n",
    );
    common::write(
        &dir.join("src/Zeta.idl"),
        "use Std.Test (assertEq)\n\n@pub data Z = Z Int\n\n\
         instance Display Z where\n  display (Z n) = \"Z\" ++ display n\n\n\
         @test\nshowsZ : () -> () ! Test\nshowsZ u = assertEq (display (Z 0)) \"Z0\" \"zeta\"\n",
    );
    dir
}

/// An instance of another module is found by what uses that module, whatever
/// the modules are called: by the tests, and by a build, which agree.
#[test]
fn an_instance_of_another_module_is_found_whatever_their_names() {
    let dir = instances("instances");
    let (printed, ended) = tested(&dir, &TestSelection::default());
    assert_eq!(
        printed,
        "running 3 tests\ntest Alpha.showsA ... ok\ntest Omega.showsO ... ok\ntest Zeta.showsZ ... ok\n\n\
         test result: ok. 3 passed; 0 failed\n"
    );
    assert_ne!(ended, Some(Evaluation::Exited(1)));
    let printed = common::on_big_stack(|| common::printed(&pipeline::build(&dir, Profile::Debug, &common::OPTS)));
    assert_eq!(printed, "O(A(Z3))\n");
}

/// A package that depends, by path, on one that exports functions to C
/// (`@export`), as a game's scripts depend on Mira's bindings, and exports
/// its own: its tests are a program to run, not a library of those exports,
/// and all of them run. They once ran none, as the program carried the
/// exports, and so was built as a library.
#[test]
fn the_tests_of_a_package_whose_dependency_exports_all_run() {
    let root = std::env::temp_dir().join(format!("idyll-test-{}-exports", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    common::write(&root.join("Bindings/Idyll.toml"), "[package]\nname = \"Bindings\"\nversion = \"0.1.0\"\n");
    common::write(
        &root.join("Bindings/src/Lib.idl"),
        "@pub\ndouble : Int -> Int\ndouble n = n * 2\n\n@export\nabi_version : (u : ()) -> Int\nabi_version u = 1\n",
    );
    common::write(
        &root.join("Game/Idyll.toml"),
        "[package]\nname = \"Game\"\nversion = \"0.1.0\"\n\n[dependencies]\nBindings = { path = \"../Bindings\" }\n",
    );
    common::write(
        &root.join("Game/src/Main.idl"),
        "use Std.Test (assertEq)\nuse Bindings (double)\n\n\
         @test\ndoubles : () -> () ! Test\ndoubles u = assertEq (double 2) 4 \"doubling\"\n\n\
         @test\naddsUp : () -> () ! Test\naddsUp u = assertEq (1 + 2) 3 \"sums\"\n\n\
         @export\nload : (u : ()) -> Int\nload u = 0\n",
    );
    let dir = root.join("Game");
    let told = common::on_big_stack(|| {
        let out = pipeline::build_tests(&dir, Profile::Debug, &common::OPTS, &TestSelection::default());
        assert!(said(&out).is_empty(), "{:?}", said(&out));
        let linked = idyllic::pipeline::link_compiled(&out.packages(), &common::OPTS);
        let cut = linked.cut.expect("lowered");
        assert!(!idyllic::runtime::is_library(&cut), "the tests were built as a library");
        idyll::testing::run_each(&cut, 2).expect("run")
    });
    let names: Vec<(&str, bool)> = told.iter().map(|t| (t.name.as_str(), t.passed)).collect();
    assert_eq!(names, [("doubles", true), ("addsUp", true)]);
}
