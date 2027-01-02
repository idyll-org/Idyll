//! The engine with no rule built yet: `@allow`, the `[lint]` table, and
//! applying fixes.

use idyllic_lint::allow::Allowed;
use idyllic_lint::fix::{apply, chosen, fixed};
use idyllic_lint::{lint, Applicability, Config, Diagnostic, Edit, Fix, Level, NoFacts};
use idyllic_span::Span;

fn allowed(src: &str) -> Allowed {
    Allowed::of(src, &idyllic_format::tree_of(src).expect("the test's source reads"))
}

const FILE: &str = "\
@allow(\"repeated-path\")

-- a comment
@allow(\"guards\", \"let-chain\")
@pub
step : Int -> Int
step n = if n < 0 then 0 else n

other : Int -> Int
other n = n
";

#[test]
fn an_allow_with_a_blank_line_after_it_at_the_top_is_the_modules() {
    let a = allowed(FILE);
    assert!(a.allows("repeated-path", 0));
    assert!(a.allows("repeated-path", FILE.find("other n").unwrap()));
    assert!(!a.allows("ctor-prefix", 0));
}

#[test]
fn an_allow_above_a_signature_covers_its_equations() {
    let a = allowed(FILE);
    let body = FILE.find("if n < 0").unwrap();
    assert!(a.allows("guards", body));
    assert!(a.allows("let-chain", body));
    assert!(!a.allows("guards", FILE.find("other n").unwrap()));
    assert!(a.unknown.is_empty());
}

#[test]
fn an_allow_above_a_local_definition_covers_its_equations() {
    let src = "f : Int -> Int\nf n = g n + h n\n  where\n    @allow(\"guards\")\n    g : Int -> Int\n    g k = k\n    h : Int -> Int\n    h k = k\n";
    let a = allowed(src);
    assert!(a.allows("guards", src.find("g k").unwrap()));
    assert!(!a.allows("guards", src.find("h k").unwrap()));
    assert!(!a.allows("guards", src.find("f n").unwrap()));
    let src = "f n = let @allow(\"guards\") g k = k in g n\n";
    assert!(allowed(src).allows("guards", src.find("g k").unwrap()));
}

#[test]
fn an_allow_inside_a_module_is_its_declarations() {
    let src = "module M where\n  @allow(\"guards\")\n  f : Int -> Int\n  f n = n\n\n  g : Int -> Int\n  g n = n\n";
    let a = allowed(src);
    assert!(a.allows("guards", src.find("f n").unwrap()));
    assert!(!a.allows("guards", src.find("g n").unwrap()));
}

#[test]
fn an_allow_of_no_lint_is_reported() {
    let src = "@allow(\"gaurds\")\nf : Int -> Int\nf n = n\n";
    let out = lint(src, &NoFacts, &Config::default());
    assert_eq!(out.diagnostics.len(), 1);
    let d = &out.diagnostics[0];
    assert_eq!(d.code.as_deref(), Some("unknown-lint"));
    assert_eq!(d.message, "no lint is called `gaurds`");
    assert_eq!(&src[d.primary_span().range()], "\"gaurds\"");
}

#[test]
fn a_file_that_does_not_parse_is_skipped() {
    let out = lint("f = = 1\n", &NoFacts, &Config::default());
    assert!(out.skipped.is_some());
    assert!(out.diagnostics.is_empty());
}

#[test]
fn with_no_rule_built_a_clean_file_has_nothing() {
    let out = lint(FILE, &NoFacts, &Config::default());
    assert!(out.skipped.is_none());
    assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
}

#[test]
fn the_table_sets_levels_and_names_unknown_rules() {
    let (config, unknown) = Config::default().with(&["ctor-prefix".into(), "nope".into()], &["guards".into()]);
    assert_eq!(unknown, vec!["nope".to_string()]);
    assert_eq!(config.level("ctor-prefix"), Level::Allow);
    assert_eq!(config.level("guards"), Level::Deny);
    assert_eq!(config.level("let-chain"), Level::Warn);
    // a member's table on top of its workspace's
    let (member, _) = config.with(&[], &["ctor-prefix".into()]);
    assert_eq!(member.level("ctor-prefix"), Level::Deny);
    assert_eq!(member.level("guards"), Level::Deny);
}

fn edit(from: usize, to: usize, text: &str) -> Edit {
    Edit { span: Span::new(from, to), text: text.into() }
}

fn fix(applicability: Applicability, edits: Vec<Edit>) -> Fix {
    Fix { title: "fix".into(), applicability, edits }
}

#[test]
fn overlapping_fixes_are_left_for_the_next_run() {
    let a = fix(Applicability::Safe, vec![edit(0, 3, "xyz")]);
    let b = fix(Applicability::Safe, vec![edit(2, 4, "!")]);
    let c = fix(Applicability::Safe, vec![edit(5, 5, "+"), edit(6, 7, "Q")]);
    let (out, applied, overlapping) = apply("abcdefg", &[&a, &b, &c]);
    assert_eq!(out, "xyzde+fQ");
    assert_eq!((applied, overlapping), (2, 1));
}

#[test]
fn only_safe_fixes_are_chosen_unless_asked() {
    let d = Diagnostic::warning("w").fix(fix(Applicability::Unsafe, vec![edit(0, 1, "a")]));
    let e = Diagnostic::warning("w").fix(fix(Applicability::Safe, vec![edit(1, 2, "b")]));
    let all = [d, e];
    assert_eq!(chosen(&all, false).len(), 1);
    assert_eq!(chosen(&all, true).len(), 2);
}

#[test]
fn a_fixed_file_is_read_again_and_set_out() {
    let src = "f : Int -> Int\nf n = if n < 0 then 0 else n\n";
    let body = src.find(" = if").unwrap();
    // guards, a level too far in: `idyll fmt` brings them back
    let guards = fix(Applicability::Safe, vec![edit(body, src.len() - 1, "\n      | n < 0 = 0\n      | otherwise = n")]);
    assert_eq!(fixed(src, &[&guards]).unwrap().text, "f : Int -> Int\nf n\n  | n < 0 = 0\n  | otherwise = n\n");
    // and a fix that breaks the file is not kept
    let broken = fix(Applicability::Safe, vec![edit(body, body + 2, " = =")]);
    assert!(fixed(src, &[&broken]).is_err());
}
