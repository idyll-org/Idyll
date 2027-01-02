//! Conditional compilation in a build: `--cfg` flags, a profile's `cfg =
//! ".."`, a package's `[features]` and which a build turns on, `@cfg(test)`
//! under `idyll test`, and a cache that knows a build with other flags is
//! another build.

mod common;

use common::said;
use idyll::package::Manifest;
use idyll::pipeline::{self, BuildConfig};
use idyll::{Profile, Resolved};
use idyllic::pipeline::TestSelection;
use std::path::{Path, PathBuf};

/// A directory of this test's own, emptied first.
fn scratch(who: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("idyll-cfg-{}-{who}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// `Shapes`, a library with features: `round` on by default, `fancy`
/// turning `round` on too, and `loud`.
fn shapes(dir: &Path) {
    common::write(
        &dir.join("Shapes/Idyll.toml"),
        "[package]\nname = \"Shapes\"\nversion = \"0.1.0\"\n\n\
         [features]\ndefault = [\"round\"]\nround = []\nfancy = [\"round\"]   # fancy turns round on too\nloud = []\n",
    );
    common::write(
        &dir.join("Shapes/src/Lib.idl"),
        "@cfg(feature = \"round\")\n@pub\nshape : String\nshape = \"round\"\n\n\
         @cfg(not(feature = \"round\"))\n@pub\nshape : String\nshape = \"square\"\n\n\
         @cfg(feature = \"fancy\")\n@pub\nstyle : String\nstyle = \"fancy\"\n\n\
         @cfg(not(feature = \"fancy\"))\n@pub\nstyle : String\nstyle = \"plain\"\n\n\
         @cfg(feature = \"loud\")\n@pub\nvolume : String\nvolume = \"LOUD\"\n\n\
         @cfg(not(feature = \"loud\"))\n@pub\nvolume : String\nvolume = \"quiet\"\n",
    );
}

/// `App`, depending on `Shapes` as `dep` says, and printing what it is.
fn app(dir: &Path, dep: &str) -> PathBuf {
    let app = dir.join("App");
    common::write(
        &app.join("Idyll.toml"),
        &format!(
            "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n[dependencies]\nShapes = {dep}\n"
        ),
    );
    common::write(
        &app.join("src/Main.idl"),
        "use Shapes (shape, style, volume)\n\nmain : () -> () ! Console\nmain () = writeLine (shape ++ \" \" ++ style ++ \" \" ++ volume)\n",
    );
    app
}

fn printed(entry: &Path, config: impl Into<BuildConfig>) -> String {
    let out = pipeline::build(entry, config, &common::OPTS);
    assert!(said(&out).is_empty(), "{:?}", said(&out));
    common::printed(&out)
}

fn refused(entry: &Path, config: impl Into<BuildConfig>) -> Vec<String> {
    let out = pipeline::build(entry, config, &common::OPTS);
    assert!(out.errors() > 0, "built, and should not have");
    said(&out)
}

#[test]
fn a_manifest_says_its_features_and_what_it_wants_of_a_dependencys() {
    let dir = scratch("manifest");
    shapes(&dir);
    let app = app(
        &dir,
        "{ path = \"../Shapes\", features = [\"fancy\", \"loud\"], default-features = false }",
    );
    let m = Manifest::load(&dir.join("Shapes"))
        .unwrap()
        .expect("a manifest");
    assert_eq!(m.features.get("default"), Some(&vec!["round".to_string()]));
    assert_eq!(m.features.get("fancy"), Some(&vec!["round".to_string()]));
    assert_eq!(m.features.get("round"), Some(&Vec::new()));
    let m = Manifest::load(&app).unwrap().expect("a manifest");
    assert_eq!(m.deps[0].features, ["fancy", "loud"]);
    assert!(!m.deps[0].default_features);
    assert_eq!(
        m.deps[0].source,
        idyll::package::DepSource::Path("../Shapes".into())
    );
}

#[test]
fn a_dependency_is_built_with_the_features_asked_of_it() {
    let dir = scratch("dep-features");
    shapes(&dir);
    let app = app(&dir, "{ path = \"../Shapes\" }");
    assert_eq!(printed(&app, Profile::Debug), "round plain quiet\n");
    // `fancy` turns `round` on, even with the defaults off
    let app_ = self::app(
        &dir,
        "{ path = \"../Shapes\", features = [\"fancy\"], default-features = false }",
    );
    assert_eq!(printed(&app_, Profile::Debug), "round fancy quiet\n");
    let app_ = self::app(&dir, "{ path = \"../Shapes\", default-features = false }");
    assert_eq!(printed(&app_, Profile::Debug), "square plain quiet\n");
    let _ = app;
}

#[test]
fn a_feature_is_on_when_anything_in_the_build_asks_for_it() {
    let dir = scratch("union");
    shapes(&dir);
    // `Loud` wants Shapes loud; `App` wants it with no defaults: one Shapes,
    // built with both
    common::write(
        &dir.join("Loud/Idyll.toml"),
        "[package]\nname = \"Loud\"\nversion = \"0.1.0\"\n\n[dependencies]\nShapes = { path = \"../Shapes\", features = [\"loud\"] }\n",
    );
    common::write(
        &dir.join("Loud/src/Lib.idl"),
        "use Shapes (volume)\n\n@pub\nhow : String\nhow = volume\n",
    );
    let app = dir.join("App");
    common::write(
        &app.join("Idyll.toml"),
        "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n[dependencies]\n\
         Shapes = { path = \"../Shapes\", default-features = false }\nLoud = { path = \"../Loud\" }\n",
    );
    common::write(
        &app.join("src/Main.idl"),
        "use Shapes (shape, volume)\nuse Loud (how)\n\nmain : () -> () ! Console\nmain () = writeLine (shape ++ \" \" ++ volume ++ \" \" ++ how)\n",
    );
    // Loud asks for the defaults, so round is on for App's Shapes too
    assert_eq!(printed(&app, Profile::Debug), "round LOUD LOUD\n");
}

#[test]
fn the_command_line_turns_on_features_of_the_package_built() {
    let dir = scratch("command-line");
    let solo = dir.join("Solo");
    common::write(
        &solo.join("Idyll.toml"),
        "[package]\nname = \"Solo\"\n\n[features]\ndefault = [\"round\"]\nround = []\nfancy = [\"round\"]\nloud = []\n",
    );
    common::write(
        &solo.join("src/Main.idl"),
        "@cfg(feature = \"round\")\nshape : String\nshape = \"round\"\n\n@cfg(not(feature = \"round\"))\nshape : String\nshape = \"square\"\n\n\
         @cfg(feature = \"fancy\")\nstyle : String\nstyle = \"fancy\"\n\n@cfg(not(feature = \"fancy\"))\nstyle : String\nstyle = \"plain\"\n\n\
         @cfg(feature = \"loud\")\nvolume : String\nvolume = \"LOUD\"\n\n@cfg(not(feature = \"loud\"))\nvolume : String\nvolume = \"quiet\"\n\n\
         main : () -> () ! Console\nmain () = writeLine (shape ++ \" \" ++ style ++ \" \" ++ volume)\n",
    );
    let shapes = solo;
    let config = |features: &[&str], no_default: bool, all: bool| BuildConfig {
        features: features.iter().map(|f| f.to_string()).collect(),
        no_default_features: no_default,
        all_features: all,
        ..BuildConfig::from(Profile::Debug)
    };
    assert_eq!(
        printed(&shapes, config(&[], false, false)),
        "round plain quiet\n"
    );
    assert_eq!(
        printed(&shapes, config(&["loud"], false, false)),
        "round plain LOUD\n"
    );
    assert_eq!(
        printed(&shapes, config(&["loud"], true, false)),
        "square plain LOUD\n"
    );
    assert_eq!(
        printed(&shapes, config(&[], true, false)),
        "square plain quiet\n"
    );
    assert_eq!(
        printed(&shapes, config(&[], true, true)),
        "round fancy LOUD\n"
    );
}

#[test]
fn a_feature_a_package_does_not_have_is_an_error_naming_those_it_has() {
    let dir = scratch("unknown");
    shapes(&dir);
    let app = app(&dir, "{ path = \"../Shapes\", features = [\"fncy\"] }");
    assert_eq!(
        refused(&app, Profile::Debug),
        [
            "`Shapes` has no feature `fncy`, which `App`, in its `[dependencies]` asks for: it has `fancy`, `loud`, `round`"
        ]
    );
    let app = self::app(&dir, "{ path = \"../Shapes\" }");
    let config = BuildConfig {
        features: vec!["gpu".into()],
        ..BuildConfig::from(Profile::Debug)
    };
    assert_eq!(
        refused(&app, config),
        ["`App` has no feature `gpu`, which the command line (`--features`) asks for: it has none"]
    );
    // one a feature turns on, too
    common::write(
        &dir.join("Shapes/Idyll.toml"),
        "[package]\nname = \"Shapes\"\n\n[features]\ndefault = [\"rnd\"]\nround = []\n",
    );
    let said = refused(&app, Profile::Debug);
    assert!(said[0].contains("has no feature `rnd`"), "{said:?}");
}

#[test]
fn flags_come_from_the_command_line_and_the_profile() {
    let dir = scratch("flags");
    let app = dir.join("Flags");
    common::write(
        &app.join("Idyll.toml"),
        "[package]\nname = \"Flags\"\nversion = \"0.1.0\"\n\n[profile.release]\ncfg = \"fast, feature=gpu\"\nbackend = \"glade\"\n",
    );
    common::write(
        &app.join("src/Main.idl"),
        "@cfg(fast)\nspeed : String\nspeed = \"fast\"\n\n@cfg(not(fast))\nspeed : String\nspeed = \"slow\"\n\n\
         @cfg(feature = \"gpu\")\nunit : String\nunit = \"gpu\"\n\n@cfg(not(feature = \"gpu\"))\nunit : String\nunit = \"cpu\"\n\n\
         @cfg(release)\nwhich : String\nwhich = \"release\"\n\n@cfg(debug)\nwhich : String\nwhich = \"debug\"\n\n\
         main : () -> () ! Console\nmain () = writeLine (speed ++ \" \" ++ unit ++ \" \" ++ which)\n",
    );
    assert_eq!(printed(&app, Profile::Debug), "slow cpu debug\n");
    let flagged = BuildConfig {
        cfg: vec!["fast".into()],
        ..BuildConfig::from(Profile::Debug)
    };
    assert_eq!(printed(&app, flagged), "fast cpu debug\n");
    let gpu = BuildConfig {
        cfg: vec!["feature=gpu".into()],
        ..BuildConfig::from(Profile::Debug)
    };
    assert_eq!(printed(&app, gpu), "slow gpu debug\n");
    // the release profile's own flags (and its backend, Glade, to run here)
    let release = Resolved::resolve(Profile::Release, &app, Default::default());
    assert_eq!(printed(&app, release), "fast gpu release\n");
    // built again with no flags, the cache knows it for another build
    assert_eq!(printed(&app, Profile::Debug), "slow cpu debug\n");
    assert_eq!(
        printed(
            &app,
            BuildConfig {
                cfg: vec!["fast".into()],
                ..BuildConfig::from(Profile::Debug)
            }
        ),
        "fast cpu debug\n"
    );
}

#[test]
fn a_changed_flag_compiles_the_package_again() {
    let dir = scratch("cache");
    shapes(&dir);
    let app = app(&dir, "{ path = \"../Shapes\" }");
    let build = |config: BuildConfig| {
        let out = pipeline::build(&app, config, &common::OPTS);
        assert!(said(&out).is_empty(), "{:?}", said(&out));
        (out.compiled.clone(), common::printed(&out))
    };
    let plain = BuildConfig::from(Profile::Debug);
    let flagged = BuildConfig {
        cfg: vec!["feature=loud".into()],
        ..plain.clone()
    };
    assert_eq!(
        build(plain.clone()),
        (
            vec!["Shapes".to_string(), "App".to_string()],
            "round plain quiet\n".to_string()
        )
    );
    assert_eq!(
        build(plain.clone()),
        (Vec::new(), "round plain quiet\n".to_string())
    );
    assert_eq!(
        build(flagged.clone()),
        (
            vec!["Shapes".to_string(), "App".to_string()],
            "round plain LOUD\n".to_string()
        )
    );
    assert_eq!(build(flagged).0, Vec::<String>::new());
}

#[test]
fn test_holds_for_the_package_under_test_and_no_other() {
    let dir = scratch("test");
    common::write(
        &dir.join("Helper/Idyll.toml"),
        "[package]\nname = \"Helper\"\nversion = \"0.1.0\"\n",
    );
    common::write(
        &dir.join("Helper/src/Lib.idl"),
        "@cfg(test)\n@pub\nplace : String\nplace = \"helper under test\"\n\n@cfg(not(test))\n@pub\nplace : String\nplace = \"helper\"\n",
    );
    let app = dir.join("Tested");
    common::write(
        &app.join("Idyll.toml"),
        "[package]\nname = \"Tested\"\nversion = \"0.1.0\"\n\n[dependencies]\nHelper = { path = \"../Helper\" }\n",
    );
    common::write(
        &app.join("src/Main.idl"),
        "use Std.Test (assertEq)\nuse Helper (place)\n\n\
         @cfg(test)\nmodule Checks where\n  use Std.Test (assertEq)\n  use Helper (place)\n\n  @test\n  helperIsPlain : () -> () ! Test\n  helperIsPlain u = assertEq place \"helper\" \"helper\"\n\n\
         @cfg(test)\n@test\nonlyUnderTest : () -> () ! Test\nonlyUnderTest u = assertEq 1 1 \"one\"\n\n\
         main : () -> () ! Console\nmain () = writeLine place\n",
    );
    assert_eq!(printed(&app, Profile::Debug), "helper\n");
    let out = pipeline::build_tests(
        &app,
        Profile::Debug,
        &common::OPTS,
        &TestSelection::default(),
    );
    assert!(said(&out).is_empty(), "{:?}", said(&out));
    let ran = idyllic::pipeline::run_compiled(&out.packages(), &common::OPTS, Vec::new());
    assert_eq!(
        ran.printed.replace("\r\n", "\n"),
        "running 2 tests\ntest onlyUnderTest ... ok\ntest Checks.helperIsPlain ... ok\n\ntest result: ok. 2 passed; 0 failed\n"
    );
}
