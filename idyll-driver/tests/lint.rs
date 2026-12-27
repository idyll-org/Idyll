//! `idyll lint`: which files it reads, what turns lints on and off, and
//! what it fails on. What each rule finds is `idyllic-lint`'s to test.

use idyll::lint::{run, Options, Outcome};
use idyllic_diagnostics::OutputStyle;
use std::path::{Path, PathBuf};

fn scratch(who: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("idyll-lint-{}-{who}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    dir
}

fn lint(paths: &[&Path], deny: &[&str]) -> Outcome {
    let paths = paths.iter().map(|p| p.to_path_buf()).collect();
    let deny = deny.iter().map(|d| d.to_string()).collect();
    run(&Options { paths, fix: false, unsafe_fixes: false, deny, style: OutputStyle::PLAIN })
}

const CLEAN: &str = "f : Int -> Int\nf n = n\n";
const MISTYPED: &str = "@allow(\"gaurds\")\nf : Int -> Int\nf n = n\n";

#[test]
fn a_clean_package_passes() {
    let dir = scratch("clean");
    std::fs::write(dir.join("Idyll.toml"), "[package]\nname = \"Demo\"\n").unwrap();
    std::fs::write(dir.join("src/Main.idl"), CLEAN).unwrap();
    let out = lint(&[&dir], &["warnings"]);
    assert_eq!(out.files.len(), 1);
    assert!(out.ok(), "{out:?}");
    assert_eq!(out.counts(), (0, 0, 0));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_warning_fails_only_under_deny_warnings() {
    let dir = scratch("warn");
    let file = dir.join("src/Main.idl");
    std::fs::write(&file, MISTYPED).unwrap();
    let out = lint(&[&file], &[]);
    assert_eq!(out.counts(), (0, 1, 0));
    assert_eq!(out.files[0].diagnostics[0].code.as_deref(), Some("unknown-lint"));
    assert!(out.ok());
    assert!(!lint(&[&file], &["warnings"]).ok());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_table_or_deny_naming_no_lint_is_a_problem() {
    let dir = scratch("table");
    std::fs::write(dir.join("Idyll.toml"), "[package]\nname = \"Demo\"\n\n[lint]\nallow = [\"guards\", \"nope\"]\ndeny = [\"let-chain\"]\n").unwrap();
    std::fs::write(dir.join("src/Main.idl"), CLEAN).unwrap();
    let out = lint(&[&dir], &[]);
    assert_eq!(out.problems.len(), 1, "{:?}", out.problems);
    assert!(out.problems[0].contains("`nope`"), "{:?}", out.problems);
    assert!(!out.ok());
    let (config, _) = idyll::lint::config_for(&dir.join("src/Main.idl"));
    assert_eq!(config.level("guards"), idyllic_lint::Level::Allow);
    assert_eq!(config.level("let-chain"), idyllic_lint::Level::Deny);
    let denied = lint(&[&dir.join("src/Main.idl")], &["gaurds"]);
    assert!(denied.problems.iter().any(|p| p.contains("--deny gaurds")), "{:?}", denied.problems);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_workspaces_table_is_its_members() {
    let dir = scratch("workspace");
    std::fs::write(dir.join("Idyll.toml"), "[workspace]\nmembers = [\"app\"]\n\n[lint]\nallow = [\"guards\", \"ctor-prefix\"]\n").unwrap();
    std::fs::create_dir_all(dir.join("app/src")).unwrap();
    std::fs::write(dir.join("app/Idyll.toml"), "[package]\nname = \"App\"\n\n[lint]\ndeny = [\"ctor-prefix\"]\n").unwrap();
    std::fs::write(dir.join("app/src/Main.idl"), CLEAN).unwrap();
    let (config, unknown) = idyll::lint::config_for(&dir.join("app/src/Main.idl"));
    assert!(unknown.is_empty());
    assert_eq!(config.level("guards"), idyllic_lint::Level::Allow);
    assert_eq!(config.level("ctor-prefix"), idyllic_lint::Level::Deny);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_that_does_not_parse_is_skipped_and_said() {
    let dir = scratch("skipped");
    let file = dir.join("src/Main.idl");
    std::fs::write(&file, "f = = 1\n").unwrap();
    let out = lint(&[&file], &["warnings"]);
    assert_eq!(out.skipped.len(), 1);
    assert!(out.ok());
    assert_eq!(out.json()["skipped"][0]["file"], file.display().to_string());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn json_says_where_by_line_and_column() {
    let dir = scratch("json");
    let file = dir.join("src/Main.idl");
    std::fs::write(&file, MISTYPED).unwrap();
    let json = lint(&[&file], &[]).json();
    assert_eq!(json["format"], "idyll-lint/1");
    let d = &json["files"][0]["diagnostics"][0];
    assert_eq!(d["rule"], "unknown-lint");
    assert_eq!(d["severity"], "warning");
    assert_eq!(d["start"], serde_json::json!({ "offset": 7, "line": 1, "column": 8 }));
    assert_eq!(json["counts"]["warnings"], 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fix_makes_the_safe_fixes_and_says_what_is_left() {
    let dir = scratch("fix");
    std::fs::write(dir.join("Idyll.toml"), "[package]\nname = \"Demo\"\n").unwrap();
    let file = dir.join("src/Main.idl");
    let src = "clamp : Int -> Int\nclamp n = if n < 0 then 0 else if n > 9 then 9 else n\n\ntotal : Int -> Int\ntotal n =\n  let\n    a = n\n  in let\n    b = a\n  in a + b\n\nmain : () -> ()\nmain u = ()\n";
    std::fs::write(&file, src).unwrap();
    let before = lint(&[&dir], &["warnings"]);
    assert_eq!(before.counts(), (0, 2, 0));
    assert!(!before.ok());
    let out = run(&Options { paths: vec![dir.clone()], fix: true, unsafe_fixes: false, deny: vec!["warnings".into()], style: OutputStyle::PLAIN });
    assert_eq!(out.fixed, vec![(file.clone(), 2)], "{out:?}");
    assert!(out.ok(), "{out:?}");
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "clamp : Int -> Int\nclamp n\n  | n < 0 = 0\n  | n > 9 = 9\n  | otherwise = n\n\ntotal : Int -> Int\ntotal n =\n  let\n    a = n\n    b = a\n  in a + b\n\nmain : () -> ()\nmain u = ()\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_rule_that_asks_for_names_has_the_renamers() {
    let dir = scratch("names");
    std::fs::write(dir.join("Idyll.toml"), "[package]\nname = \"Demo\"\n").unwrap();
    let file = dir.join("src/Main.idl");
    let src = "allPositive : Array Int -> Bool\nallPositive xs = Std.Collections.Array.all (\\x -> x > 0) xs\n\nanyNegative : Array Int -> Bool\nanyNegative xs = Std.Collections.Array.any (\\x -> x < 0) xs\n\nmain : () -> ()\nmain u = ()\n";
    std::fs::write(&file, src).unwrap();
    let out = lint(&[&dir], &[]);
    assert_eq!(out.files[0].diagnostics.len(), 1, "{out:?}");
    assert_eq!(out.files[0].diagnostics[0].code.as_deref(), Some("repeated-path"));
    // the fix is unsafe: `--fix` alone leaves it, `--unsafe-fixes` makes it
    let safe = run(&Options { paths: vec![dir.clone()], fix: true, unsafe_fixes: false, deny: vec![], style: OutputStyle::PLAIN });
    assert!(safe.fixed.is_empty());
    let all = run(&Options { paths: vec![dir.clone()], fix: true, unsafe_fixes: true, deny: vec![], style: OutputStyle::PLAIN });
    assert_eq!(all.fixed.len(), 1, "{all:?}");
    assert!(std::fs::read_to_string(&file).unwrap().starts_with("use Std.Collections.Array (all, any)\n\nallPositive : Array Int -> Bool\nallPositive xs = all (\\x -> x > 0) xs\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A literate file's code is linted, at its place in the file.
#[test]
#[ignore = "known bug: a literate file is linted as if its prose were code, which does not parse"]
fn known_bug_a_literate_file_is_linted() {
    let dir = scratch("literate");
    let file = dir.join("src/Notes.lidl");
    std::fs::write(&file, format!("# Notes\n\n```idyll\n{MISTYPED}```\n")).unwrap();
    let out = lint(&[&file], &[]);
    assert_eq!((out.files.len(), out.skipped.len()), (1, 0), "{out:?}");
    assert_eq!(out.files[0].diagnostics[0].code.as_deref(), Some("unknown-lint"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_package_whose_dependencies_cannot_be_read_is_a_problem() {
    let dir = scratch("no-deps");
    std::fs::write(dir.join("Idyll.toml"), "[package]\nname = \"Demo\"\n\n[dependencies]\nGreet = { path = \"../idyll-lint-nowhere\" }\n").unwrap();
    // Read without `Greet`, `Reply` doesn't resolve, and `bye` checks
    // against what stands for it: its `[]` must not be said to be unneeded.
    std::fs::write(dir.join("src/Main.idl"), "use Greet (Reply)\n\nbye : () -> (rest : [] String) -> Reply\nbye u rest = Reply.Leave \"bye\"\n").unwrap();
    let out = lint(&[&dir], &["warnings"]);
    assert!(out.problems.iter().any(|p| p.contains("without what it depends on")), "{:?}", out.problems);
    assert!(!out.ok());
    let codes: Vec<_> = out.files.iter().flat_map(|f| &f.diagnostics).filter_map(|d| d.code.clone()).collect();
    assert!(!codes.iter().any(|c| c == "default-grade"), "{codes:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
