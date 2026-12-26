//! What a mistake in `Idyll.toml` is told: a line that cannot be read, and a
//! dependency that cannot be used, stop the build where they are written; a
//! section or a key nothing reads is a warning, since a manifest written for
//! a later idyll has some of its own.

mod common;

use common::write;
use idyll::package::{DepSource, GitRef, Manifest};
use std::path::{Path, PathBuf};

/// A directory of this test's own, emptied first.
fn scratch(what: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("idyll-toml-{}-{what}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    dir
}

/// `text` read as a package's manifest.
fn read(what: &str, text: &str) -> Manifest {
    let dir = scratch(what);
    write(&dir.join("Idyll.toml"), text);
    Manifest::load(&dir).unwrap().unwrap()
}

/// `idyll args`, run in `dir`: whether it succeeded, and what it said.
fn idyll(dir: &Path, args: &[&str]) -> (bool, String) {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_idyll"))
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .args(args)
        .output()
        .expect("the idyll binary runs");
    (out.status.success(), String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr))
}

const APP: &str = "[package]\nname = \"App\"\nversion = \"0.1.0\"\n";

/// The one problem of the manifest `text`, whose message holds each of `wants`.
fn problem(text: &str, wants: &[&str]) {
    let m = read("problem", text);
    assert_eq!(m.problems.len(), 1, "{text}\n{:?}", m.problems);
    for want in wants {
        assert!(m.problems[0].contains(want), "{text}\nno `{want}` in {:?}", m.problems);
    }
}

/// The one warning of the manifest `text`, which has no problem.
fn warning(text: &str) -> String {
    let m = read("warning", text);
    assert!(m.problems.is_empty(), "{text}\n{:?}", m.problems);
    assert_eq!(m.warnings.len(), 1, "{text}\n{:?}", m.warnings);
    m.warnings[0].clone()
}

// (one test, so that no two write one scratch directory at once; the same
// holds of `warnings` below)
#[test]
fn a_line_that_cannot_be_read_is_a_problem_where_it_is() {
    for (text, wants) in [
        ("[package\nname = \"App\"\n", &["line 1: ", "`[package`", "write `[package]`"][..]),
        ("[package] x\nname = \"App\"\n", &["line 1: ", "`[package] x`"]),
        ("[package]\nname = \"App\"\n\n# why\ngarbage\n", &["line 5: `garbage`", "`key = value`"]),
        ("[package]\nname =\n", &["line 2: `name` has no value"]),
        ("[package]\nname = \"App\n", &["line 2: ", "`\"App`", "one quoted string"]),
        ("[package]\nname = \"App\" oops\n", &["line 2: ", "one quoted string"]),
        ("[package]\nname = \"App\"\n= 1\n", &["line 3: `= 1`"]),
        ("[package]\nname = \"App\"\n[features]\nf = [\n  \"a\",\n\n[profile.debug]\ncfg = \"x\"\n", &["line 4: ", "`[`", "never closed"]),
        ("[package]\nname = \"App\"\n[dependencies]\nA = { path = \"../a\"\nB = { path = \"../b\" }\n", &["line 4: ", "`{`", "never closed"]),
        ("[package]\nname = \"App\"\n[features]\nf = ]\n", &["line 4: ", "`]`"]),
    ] {
        problem(text, wants);
    }
}

#[test]
fn what_toml_lets_run_over_lines_is_not_a_malformed_line() {
    let m = read(
        "lines",
        "\u{feff}[package]\r\nname = \"App\"\r\nabout = \"\"\"\r\nnot a key\r\n[not a section\r\n\"\"\"\r\nversion = \"0.1.0\"\r\n\r\n\
         [features]\nf = [\n  \"a\", # one\n\n  \"b\",\n]\n\n[dependencies]\nA = {\n  path = \"../a\", # here\n  features = [\"x\"],\n}\n",
    );
    assert!(m.problems.is_empty(), "{:?}", m.problems);
    assert_eq!(m.warnings.len(), 1, "{:?}", m.warnings);
    assert!(m.warnings[0].starts_with("line 3: ") && m.warnings[0].contains("`about`"), "{:?}", m.warnings);
    assert_eq!((m.name.as_str(), m.version.as_str()), ("App", "0.1.0"));
    assert_eq!(m.features["f"], ["a", "b"]);
    assert_eq!(m.deps[0].source, DepSource::Path("../a".into()));
    assert_eq!(m.deps[0].features, ["x"]);
}

#[test]
fn a_dependency_that_cannot_be_used_is_a_problem() {
    let dir = scratch("unusable");
    for (value, wants) in [
        // no registry to look a version up in
        ("{ version = \"0.2.0\" }", &["`git = \"https://…\"`", "`path = \"…\"`"][..]),
        ("\"0.2\"", &["`Dep = { git = \"https://…\", version = \"0.2\" }`"]),
        ("{ features = [\"x\"] }", &["`git = \"https://…\"`"]),
        ("{}", &["`git = \"https://…\"`"]),
        ("{ versoin = \"1\" }", &["`git = \"https://…\"`"]),
        // what is not a version
        ("{ git = \"https://e.com/x\", version = \">=1.2\" }", &["`>=1.2`", "like `1.2.0`"]),
        ("{ git = \"https://e.com/x\", version = \"*\" }", &["`*`", "like `1.2.0`"]),
        ("{ git = \"https://e.com/x\", version = \"0\" }", &["`0`", "`0.1`"]),
        ("{ git = \"https://e.com/x\", branch = \"a\", tag = \"b\" }", &["`branch` and `tag`", "only one of"]),
    ] {
        write(&dir.join("Idyll.toml"), &format!("{APP}\n[dependencies]\nDep = {value}\n"));
        let m = Manifest::load(&dir).unwrap().unwrap();
        assert!(m.deps.is_empty(), "{value}: {:?}", m.deps);
        assert_eq!(m.problems.len(), 1, "{value}: {:?}", m.problems);
        for want in ["line 6: ", "`Dep`"].iter().chain(wants) {
            assert!(m.problems[0].contains(want), "{value}: no `{want}` in {:?}", m.problems);
        }
    }
    // TOML's other way of writing one, which would be dropped as a section
    // nothing reads
    write(&dir.join("Idyll.toml"), &format!("{APP}\n[dependencies.Dep]\npath = \"../dep\"\n"));
    let m = Manifest::load(&dir).unwrap().unwrap();
    assert_eq!(m.problems.len(), 1, "{:?}", m.problems);
    assert!(m.problems[0].contains("line 5: `[dependencies.Dep]`"), "{:?}", m.problems);
    assert!(m.problems[0].contains("`Dep = { … }` under `[dependencies]`"), "{:?}", m.problems);
}

#[test]
fn a_shorter_version_means_what_cargos_does() {
    let req = |text: &str| idyll::semver::Req::parse(text).map(|r| r.to_string());
    for (text, least) in [("1", "1.0.0"), ("1.2", "1.2.0"), ("^1.2", "1.2.0"), ("0.2", "0.2.0"), ("0.0", "0.0.0"), (" v1.2 ", "1.2.0")] {
        assert_eq!(req(text).as_deref(), Some(least), "{text}");
    }
    // `0` is every release below 1.0, which break each other at each minor
    for text in ["0", "", "1.", "1.x", "1.2-rc1", "01", "1.2.3.4"] {
        assert_eq!(req(text), None, "{text}");
    }
    let takes = |text: &str, v: &str| idyll::semver::Req::parse(text).unwrap().allows(&idyll::semver::Version::parse(v).unwrap());
    assert!(takes("1", "1.9.3") && !takes("1", "2.0.0") && !takes("1", "0.9.0"));
    assert!(takes("0.2", "0.2.7") && !takes("0.2", "0.3.0"));

    let m = read("short", &format!("{APP}[dependencies]\nA = {{ git = \"https://e.com/a\", version = \"0.2\" }}\n"));
    assert!(m.problems.is_empty() && m.warnings.is_empty(), "{:?} {:?}", m.problems, m.warnings);
    let DepSource::Git { reference: GitRef::Version(req), .. } = &m.deps[0].source else { panic!("{:?}", m.deps) };
    assert_eq!(req.to_string(), "0.2.0");
}

#[test]
fn what_nothing_reads_is_a_warning_naming_what_was_meant() {
    for (text, line, wants) in [
        (format!("{APP}[dependancies]\nA = {{ path = \"../a\" }}\n"), 4, &["`[dependancies]`", "did you mean `[dependencies]`?"][..]),
        (format!("{APP}[Features]\n"), 4, &["did you mean `[features]`?"]),
        (format!("{APP}[profile.relase]\nbackend = \"silo\"\n"), 4, &["`[profile.relase]`", "did you mean `[profile.release]`?"]),
        (format!("{APP}versoin = \"1\"\n"), 4, &["`versoin` in `[package]`", "did you mean `version`?"]),
        (format!("{APP}[dependencies]\nA = {{ path = \"../a\", versoin = \"1\" }}\n"), 5, &["`versoin`", "`A`", "did you mean `version`?"]),
        (format!("{APP}[dependencies]\nA = {{ git = \"https://e.com/a\", tga = \"v1\" }}\n"), 5, &["did you mean `tag`?"]),
        (format!("{APP}[profile.release]\nbakend = \"glade\"\n"), 5, &["`bakend` in `[profile.release]`", "did you mean `backend`?"]),
        (format!("{APP}[build]\njosb = 1\n"), 5, &["`josb` in `[build]`", "did you mean `jobs`?"]),
        (format!("{APP}[workspace]\nmember = []\n"), 5, &["`member` in `[workspace]`", "did you mean `members`?"]),
        (format!("{APP}[workspace.package]\nname = \"x\"\n"), 5, &["`name` in `[workspace.package]`"]),
    ] {
        let said = warning(&text);
        assert!(said.starts_with(&format!("line {line}: ")), "{text}\n{said}");
        for want in wants {
            assert!(said.contains(want), "{text}\nno `{want}` in {said}");
        }
    }
    // nothing close is nothing suggested
    for text in [format!("{APP}[metadata]\nanything = 1\n"), format!("{APP}licence = \"MIT\"\n"), format!("{APP}[[bin]]\nname = \"x\"\n")] {
        let said = warning(&text);
        assert!(!said.contains("did you mean"), "{said}");
    }
}

#[test]
fn a_build_stops_at_a_mistake_and_says_the_file_and_line() {
    let app = scratch("stops").join("App");
    write(&app.join("src/Main.idl"), "1\n");
    write(&app.join("Idyll.toml"), "[package\nname = \"App\"\nversion = \"0.1.0\"\n\n[dependencies]\nWidget = { version = \"0.2.0\" }\n");
    let (ok, said) = idyll(&app, &["build"]);
    assert!(!ok, "{said}");
    assert!(said.contains("App/Idyll.toml: line 1: ") || said.contains("App\\Idyll.toml: line 1: "), "{said}");
    assert!(said.contains("line 6: dependency `Widget`"), "{said}");
}

#[test]
fn a_build_goes_on_past_what_it_does_not_know() {
    let app = scratch("goes-on").join("App");
    write(&app.join("src/Main.idl"), "1\n");
    write(&app.join("Idyll.toml"), "[package]\nname = \"App\"\nversion = \"0.1.0\"\nlicence = \"MIT\"\n\n[lints]\nall = \"deny\"\n");
    let (ok, said) = idyll(&app, &["build"]);
    assert!(ok, "{said}");
    assert!(said.contains("Idyll.toml: line 4: unknown key `licence` in `[package]`"), "{said}");
    assert!(said.contains("Idyll.toml: line 6: unknown section `[lints]`"), "{said}");
}

/// A workspace's root is no package of the build when it has none of its
/// own, and what is wrong with it is said all the same, and once.
#[test]
fn a_workspaces_root_manifest_is_held_to_the_same() {
    let root = scratch("root").join("shop");
    write(&root.join("app/Idyll.toml"), APP);
    write(&root.join("app/src/Main.idl"), "1\n");
    write(&root.join("Idyll.toml"), "[workspace]\nmembers = [\"app\"]\nexclud = []\n");
    for dir in [root.clone(), root.join("app")] {
        let (ok, said) = idyll(&dir, &["build"]);
        assert!(ok, "{said}");
        assert_eq!(said.matches("line 3: unknown key `exclud` in `[workspace]`").count(), 1, "{said}");
    }
    write(&root.join("Idyll.toml"), "[workspace]\nmembers = [\"app\"]\n[workspace.dependencies]\nU = { version = \"1\" }\n");
    for dir in [root.clone(), root.join("app")] {
        let (ok, said) = idyll(&dir, &["build"]);
        assert!(!ok, "{said}");
        assert!(said.contains("Idyll.toml: line 4: dependency `U`"), "{said}");
    }
}
