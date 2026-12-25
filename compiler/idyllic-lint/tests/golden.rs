//! The rules, held to golden files: each `tests/golden/<rule>/<case>.idl`
//! beside what `idyll lint` says of it (`.diagnostics`) and, where it
//! offers fixes, the file with them all made (`.fixed`). Each file is
//! checked, so a rule that asks for types has them. IdyllBoot/'s port of the
//! linter is to be held to the same files.
//!
//! `IDYLL_BLESS=1 cargo test -p idyllic-lint --test golden` writes them
//! afresh, to be read before they are kept.

mod support;

use idyllic_lint::{fix, lint, Config, Severity};
use std::path::Path;
use support::Checked;

/// Each finding as a line: where, how loud, the rule, what it says, and
/// the label of each fix.
fn said(src: &str, found: &[idyllic_lint::Diagnostic]) -> String {
    let mut out = String::new();
    for d in found {
        let at = d.primary_span().start;
        let line = src[..at].matches('\n').count() + 1;
        let column = src[..at].rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
        let level = match d.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Hint => "hint",
        };
        let fixes: Vec<&str> = d.fixes.iter().map(|f| f.applicability.as_str()).collect();
        let fixes = if fixes.is_empty() { "no fix".to_string() } else { format!("fix: {}", fixes.join(", ")) };
        out.push_str(&format!("{line}:{column} {level} [{}] {} ({fixes})\n", d.code.as_deref().unwrap_or(""), d.message));
    }
    out
}

fn compare(path: &Path, got: &str, bless: bool, wrong: &mut Vec<String>) {
    if bless {
        if got.is_empty() {
            let _ = std::fs::remove_file(path);
        } else {
            std::fs::write(path, got).unwrap();
        }
        return;
    }
    let want = std::fs::read_to_string(path).unwrap_or_default();
    if want != got {
        wrong.push(format!("{}:\n-- want:\n{want}-- got:\n{got}", path.display()));
    }
}

#[test]
fn each_rule_says_and_fixes_what_its_golden_files_say() {
    let bless = std::env::var_os("IDYLL_BLESS").is_some();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let mut wrong = Vec::new();
    let mut cases = 0;
    let mut rules: Vec<_> = std::fs::read_dir(&root).unwrap().map(|e| e.unwrap().path()).collect();
    rules.sort();
    for dir in rules {
        let rule = dir.file_name().unwrap().to_string_lossy().into_owned();
        assert!(idyllic_lint::rules::rule(&rule).is_some(), "{rule} is no rule");
        let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "idl")).collect();
        files.sort();
        for file in files {
            cases += 1;
            let src = std::fs::read_to_string(&file).unwrap();
            let found = lint(&src, &Checked::new(&src), &Config::default());
            assert!(found.skipped.is_none(), "{}: {:?}", file.display(), found.skipped);
            compare(&file.with_extension("diagnostics"), &said(&src, &found.diagnostics), bless, &mut wrong);
            let fixes = fix::chosen(&found.diagnostics, true);
            let fixed = if fixes.is_empty() {
                String::new()
            } else {
                let text = idyllic_lint::fixed(&src, &fixes).unwrap_or_else(|why| panic!("{}: {why}", file.display())).text;
                // and fixed, the rule has nothing more to say
                let again = lint(&text, &Checked::new(&text), &Config::default());
                let left: Vec<_> = again.diagnostics.iter().filter(|d| d.code.as_deref() == Some(&rule) && !d.fixes.is_empty()).collect();
                assert!(left.is_empty(), "{}: fixed, it still says {left:?}\n{text}", file.display());
                text
            };
            compare(&file.with_extension("fixed"), &fixed, bless, &mut wrong);
        }
    }
    assert!(cases > 10, "only {cases} cases");
    assert!(wrong.is_empty(), "{}\n\n(IDYLL_BLESS=1 writes them afresh)", wrong.join("\n\n"));
}
