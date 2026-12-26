//! The corpus check: a fix is labelled safe only if it gives the same
//! program. Every safe fix the rules find in the compiler's corpora (about
//! 1,400 programs) is made, and each program it changed is lowered before and
//! after: the Cut has to be the same, definition by definition, once local
//! names and generated names are numbered afresh (as the guards sweep's
//! `cutcmp.py` did).

mod support;

use idyllic::pipeline::{self, Options};
use idyllic_diagnostics::{Applicability, OutputStyle};
use idyllic_lint::{fix, lint, Config};
use std::collections::BTreeMap;
use support::Checked;

/// The rules whose safe fixes have to give the same Cut. `compare-plus-one`
/// is not one: its fix changes the arithmetic on purpose (`a < 9 + 1` to
/// `a <= 9`), and it is safe because a literal below the largest `Int` does
/// not wrap, which its golden files show.
const SAME_CUT: &[&str] = &["guards", "let-chain", "pipe", "unused-binder", "default-grade"];

/// Whether this compiler lowers `x |> f` as the call `f x`
/// (idyll-org/idyll#219). Before it does, a pipe is a call of the
/// prelude's `|>` given `f` as a closure, so `pipe`'s fixes can't give the
/// same Cut, and they are not compared: once #219 is in, they are.
fn pipes_lowered_as_calls() -> bool {
    let program = |main: &str| format!("inc : Int -> Int\ninc n = n + 1\n\n{main}\n");
    let (piped, called) = (cut(&program("1 |> inc")), cut(&program("inc 1")));
    piped.is_some() && piped == called
}

const CORPORA: &[&str] = &[
    include_str!("../../idyllic/tests/corpus/exhaustive.txt"),
    include_str!("../../idyllic/tests/corpus/families.txt"),
    include_str!("../../idyllic/tests/corpus/handwritten.txt"),
    include_str!("../../idyllic/tests/corpus/idioms.txt"),
    include_str!("../../idyllic/tests/corpus/tutorial.txt"),
];

/// The program's Cut, each definition with its names numbered afresh, by
/// the definition's name; `None` if it does not check or lower.
fn cut(src: &str) -> Option<BTreeMap<String, Vec<String>>> {
    let out = pipeline::compile(src, &Options { debug: false, style: OutputStyle::PLAIN, live: false });
    if out.has_errors() {
        return None;
    }
    let mut checked = out.checked?;
    checked.program.as_ref()?;
    let text = idyllic_cut::lower::lower(&mut checked, "Main").ok()?.to_string();
    let mut defs: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for block in text.split("\ndef ").skip(1) {
        let block = renumbered(block);
        let name = block.split([' ', '(', '<']).next().unwrap_or("").to_string();
        defs.entry(name).or_default().push(block.trim().to_string());
    }
    for v in defs.values_mut() {
        v.sort();
    }
    Some(defs)
}

/// `text` with each `name_12` as `x0`, `x1`, ... in the order it first appears, and
/// each generated `#lambda12` as `#lambdaN`.
fn renumbered(text: &str) -> String {
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '\'';
    while i < chars.len() {
        if word(chars[i]) && (i == 0 || !word(chars[i - 1])) {
            let mut j = i;
            while j < chars.len() && word(chars[j]) {
                j += 1;
            }
            let w: String = chars[i..j].iter().collect();
            let numbered = w.rfind('_').filter(|&u| u > 0 && u + 1 < w.len() && w[u + 1..].chars().all(|c| c.is_ascii_digit()));
            let generated = i > 0 && (chars[i - 1] == '#' || chars[i - 1] == '@');
            match numbered {
                // (by its number alone: an `if`'s test is `v__12`, a guard's `v_12`)
                Some(_) => {
                    let n = seen.len();
                    let n = *seen.entry(w.clone()).or_insert(n);
                    out.push_str(&format!("x{n}"));
                }
                None if generated => out.push_str(w.trim_end_matches(|c: char| c.is_ascii_digit())),
                None => out.push_str(&w),
            }
            i = j;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// `f` of every program of the corpora, some at a time.
fn each_program<R: Send>(f: impl Fn(&str) -> R + Sync) -> Vec<R> {
    let texts: Vec<String> = CORPORA.iter().map(|c| c.replace("\r\n", "\n")).collect();
    let programs: Vec<&str> = texts.iter().flat_map(|t| t.split("\n%%%\n")).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    std::thread::scope(|s| {
        let work = || {
            let mut out = Vec::new();
            while let Some(src) = programs.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                out.push(f(src));
            }
            out
        };
        let running: Vec<_> = (0..threads).map(|_| std::thread::Builder::new().stack_size(64 << 20).spawn_scoped(s, work).unwrap()).collect();
        running.into_iter().flat_map(|t| t.join().unwrap()).collect()
    })
}

#[test]
fn every_safe_fix_in_the_corpora_gives_the_same_cut() {
    let same_cut: Vec<&str> = if pipes_lowered_as_calls() {
        SAME_CUT.to_vec()
    } else {
        eprintln!("pipes are not lowered as calls yet (idyll-org/idyll#219): `pipe` is not compared");
        SAME_CUT.iter().copied().filter(|r| *r != "pipe").collect()
    };
    // the rules that fixed it, whether it could be compared, and what is wrong
    let outcomes: Vec<(Vec<String>, bool, Option<String>)> = each_program(|src| {
        let mut found = lint(src, &Checked::new(src), &Config::default());
        found.diagnostics.retain(|d| d.code.as_deref().is_some_and(|c| same_cut.contains(&c)));
        let safe = found.diagnostics.iter().filter(|d| d.fixes.iter().any(|f| f.applicability == Applicability::Safe));
        let rules: Vec<String> = safe.map(|d| d.code.clone().unwrap_or_default()).collect();
        if rules.is_empty() {
            return (rules, false, None);
        }
        let fixes = fix::chosen(&found.diagnostics, false);
        let fixed = match idyllic_lint::fixed(src, &fixes) {
            Ok(f) => f.text,
            Err(why) => return (rules, false, Some(format!("{why}\n{src}"))),
        };
        let Some(before) = cut(src) else { return (rules, false, None) };
        let wrong = match cut(&fixed) {
            None => Some(format!("the fixed program does not check or lower:\n{fixed}\n-- was:\n{src}")),
            Some(after) if after != before => {
                let names: Vec<&String> = before.keys().filter(|k| before.get(*k) != after.get(*k)).collect();
                let first = names.first().map(|k| format!("\n-- before:\n{:?}\n-- after:\n{:?}", before.get(*k), after.get(*k))).unwrap_or_default();
                Some(format!("its Cut differs in {names:?}:\n{fixed}\n-- was:\n{src}{first}"))
            }
            Some(_) => None,
        };
        (rules, true, wrong)
    });
    let changed = outcomes.iter().filter(|(rules, _, _)| !rules.is_empty()).count();
    let compared = outcomes.iter().filter(|(_, compared, _)| *compared).count();
    let mut by_rule: BTreeMap<&str, usize> = BTreeMap::new();
    for rule in outcomes.iter().flat_map(|(rules, _, _)| rules) {
        *by_rule.entry(rule).or_default() += 1;
    }
    eprintln!("{changed} programs fixed, {compared} lowered and compared; fixes by rule: {by_rule:?}");
    let wrong: Vec<&str> = outcomes.iter().filter_map(|(_, _, w)| w.as_deref()).collect();
    assert!(wrong.is_empty(), "{} of {changed}:\n\n{}", wrong.len(), wrong.join("\n\n"));
    assert!(compared > 20, "only {compared} programs compared");
}

/// The type of each of the program's own definitions, as it is written;
/// `None` if it does not check.
fn types(src: &str) -> Option<Vec<String>> {
    let out = pipeline::check(src, &Options { debug: false, style: OutputStyle::PLAIN, live: false });
    if out.has_errors() {
        return None;
    }
    let checked = out.checked?;
    let shown = |t: &std::rc::Rc<idyllic_typecheck::core::Core>| t.clone().zonked(&checked.meta_solutions).to_string();
    // (an instance with no name is called by its place in the file)
    let name = |n: &str| n.split_once("#instance@").map_or(n.to_string(), |(path, _)| format!("{path}#instance"));
    Some(checked.catalog.iter().filter(|d| !d.prelude).map(|d| format!("{} : {}", name(&d.name), shown(&d.ty))).collect())
}

/// `default-grade`'s fix is safe because no type changes, which the Cut,
/// having no grades, does not show.
#[test]
fn leaving_out_a_default_grade_changes_no_type() {
    let outcomes = each_program(|src| {
        if !src.contains(": []") {
            return (0, None);
        }
        let mut found = lint(src, &Checked::new(src), &Config::default());
        found.diagnostics.retain(|d| d.code.as_deref() == Some("default-grade"));
        let fixes = fix::chosen(&found.diagnostics, false);
        let Some(before) = types(src).filter(|_| !fixes.is_empty()) else { return (0, None) };
        let text = idyllic_lint::fixed(src, &fixes).unwrap_or_else(|why| panic!("{why}\n{src}")).text;
        let after = types(&text).unwrap_or_default();
        let changed: Vec<_> = before.iter().zip(after.iter().map(Some).chain(std::iter::repeat(None))).filter(|(b, a)| Some(*b) != *a).collect();
        (fixes.len(), (!changed.is_empty()).then(|| format!("{changed:#?}\n-- fixed:\n{text}\n-- was:\n{src}")))
    });
    let fixed: usize = outcomes.iter().map(|(n, _)| n).sum();
    let wrong: Vec<String> = outcomes.into_iter().filter_map(|(_, w)| w).collect();
    eprintln!("{fixed} grades left out");
    assert!(wrong.is_empty(), "{}:\n\n{}", wrong.len(), wrong.join("\n\n"));
    assert!(fixed > 20, "only {fixed} grades left out");
}
