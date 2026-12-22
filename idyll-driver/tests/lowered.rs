//! A program's Cut, kept (`idyll::cut_cache`): `idyll run` of a program
//! nothing of which changed runs the Cut the last run lowered it to, rather
//! than link and lower it again, and shows what it came to as that run did;
//! a change anywhere in what it was compiled from lowers it again.
//!
//! These run `idyll` itself, on Glade.

mod common;

use common::write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, SystemTime};

/// A directory of this test's own, empty.
fn scratch(who: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("idyll-lowered-{}-{who}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

/// The package `App` in `dir`, whose `src/Main.idl` is `main`, using the
/// package `Util` beside it, whose `src/Lib.idl` is `util`.
fn package(dir: &Path, main: &str, util: &str) -> PathBuf {
    let root = dir.join("app");
    write(&root.join("Idyll.toml"), "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n[dependencies]\nUtil = { path = \"../util\" }\n");
    write(&root.join("src/Main.idl"), main);
    write(&dir.join("util/Idyll.toml"), "[package]\nname = \"Util\"\nversion = \"0.1.0\"\n");
    write(&dir.join("util/src/Lib.idl"), util);
    root
}

const UTIL: &str = "@pub double : Int -> Int\ndouble x = x * 2\n";

/// `idyll run` in `root`, its stdout, and whether it lowered the program.
fn run(root: &Path, env: &[(&str, &str)]) -> (String, bool) {
    let out = idyll(root, &["run"], env);
    let stderr = text(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    (text(&out.stdout), lowered(&stderr))
}

fn idyll(root: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_idyll"));
    cmd.current_dir(root).args(args).env("NO_COLOR", "1").env_remove("IDYLL_INCREMENTAL");
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.output().expect("the idyll binary runs")
}

fn text(stream: &[u8]) -> String {
    String::from_utf8_lossy(stream).replace("\r\n", "\n")
}

/// Whether `idyll` said it lowered the program (`    Lowering App to Cut`).
fn lowered(stderr: &str) -> bool {
    stderr.lines().any(|l| l.trim_start().starts_with("Lowering App to Cut"))
}

/// What a Glade run keeps of the program.
fn kept(root: &Path) -> PathBuf {
    root.join("target/debug/cut/App.run.cut")
}

/// When `path` was last written, after setting it an hour back: a write
/// since is then told from none by the clock, however coarse it is.
fn backdate(path: &Path) -> SystemTime {
    let then = SystemTime::now() - Duration::from_secs(3600);
    std::fs::File::options().write(true).open(path).unwrap().set_modified(then).unwrap();
    std::fs::metadata(path).unwrap().modified().unwrap()
}

fn modified(path: &Path) -> SystemTime {
    std::fs::metadata(path).unwrap().modified().unwrap()
}

#[test]
fn an_unchanged_program_runs_the_cut_it_was_lowered_to_before() {
    let dir = scratch("same");
    // an expression, shown with its type
    let root = package(&dir, "use Util (double)\n\ndouble 21\n", UTIL);
    let (first, lowered) = run(&root, &[]);
    assert!(lowered, "the first run lowers");
    assert_eq!(first, "42 : Int\n");
    let at = backdate(&kept(&root));
    let (second, lowered) = run(&root, &[]);
    assert!(!lowered, "the second does not");
    assert_eq!(second, first, "and shows the same");
    assert_eq!(modified(&kept(&root)), at, "the Cut it ran was not written again");
    // Glade was given that file, and keeps what it compiled it to beside it
    let images = root.join("target/debug/cut/target/cut");
    let compiled = std::fs::read_dir(&images).map(|d| d.flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".image")).count());
    assert_eq!(compiled.ok(), Some(1), "{}", images.display());
    // a `main`, whose `()` is not shown
    write(&root.join("src/Main.idl"), "use Util (double)\n\nmain : () -> () ! Eff\nmain u = printInt (double 4)\n");
    let (first, lowered) = run(&root, &[]);
    assert!(lowered, "a change lowers again");
    let (second, lowered) = run(&root, &[]);
    assert!(!lowered);
    assert_eq!((first.as_str(), second.as_str()), ("8\n", "8\n"));
}

#[test]
fn a_change_to_a_dependency_lowers_the_program_again() {
    let dir = scratch("dependency");
    let root = package(&dir, "use Util (double)\n\ndouble 21\n", UTIL);
    assert_eq!(run(&root, &[]), ("42 : Int\n".to_string(), true));
    write(&dir.join("util/src/Lib.idl"), "@pub double : Int -> Int\ndouble x = x * 3\n");
    assert_eq!(run(&root, &[]), ("63 : Int\n".to_string(), true));
    assert_eq!(run(&root, &[]), ("63 : Int\n".to_string(), false));
}

#[test]
fn a_damaged_cut_is_lowered_over() {
    let dir = scratch("damaged");
    let root = package(&dir, "use Util (double)\n\ndouble 21\n", UTIL);
    assert_eq!(run(&root, &[]), ("42 : Int\n".to_string(), true));
    let cut = std::fs::read_to_string(kept(&root)).unwrap();
    std::fs::write(kept(&root), &cut[..cut.len() / 2]).unwrap();
    assert_eq!(run(&root, &[]), ("42 : Int\n".to_string(), true));
    assert_eq!(std::fs::read_to_string(kept(&root)).unwrap(), cut, "and kept whole again");
    assert_eq!(run(&root, &[]), ("42 : Int\n".to_string(), false));
}

#[test]
fn the_cut_is_not_kept_with_the_cache_turned_off() {
    let dir = scratch("off");
    let root = package(&dir, "use Util (double)\n\ndouble 21\n", UTIL);
    let off = [("IDYLL_INCREMENTAL", "0")];
    assert_eq!(run(&root, &off), ("42 : Int\n".to_string(), true));
    assert!(!kept(&root).exists());
    assert_eq!(run(&root, &off), ("42 : Int\n".to_string(), true));
    // and on again, it is
    assert_eq!(run(&root, &[]), ("42 : Int\n".to_string(), true));
    assert_eq!(run(&root, &[]), ("42 : Int\n".to_string(), false));
}

#[test]
fn emitted_cut_is_what_is_kept_for_native_code() {
    let dir = scratch("emit");
    let root = package(&dir, "use Util (double)\n\nmain : () -> () ! Eff\nmain u = printInt (double 4)\n", UTIL);
    let emit = |expect_lowered: bool| {
        let out = idyll(&root, &["build", "--emit", "cut"], &[]);
        let stderr = text(&out.stderr);
        assert!(out.status.success(), "{stderr}");
        assert_eq!(lowered(&stderr), expect_lowered, "{stderr}");
        assert!(stderr.contains("Emitted"), "{stderr}");
    };
    emit(true);
    let file = root.join("target/debug/cut/App.cut");
    let cut = std::fs::read_to_string(&file).unwrap();
    assert!(cut.starts_with("cut "), "{cut}");
    let at = backdate(&file);
    emit(false);
    assert_eq!(modified(&file), at);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), cut);
}
