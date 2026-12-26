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
const SAME_CUT: &[&str] = &["guards", "let-chain", "pipe", "unused-binder"];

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

#[test]
fn every_safe_fix_in_the_corpora_gives_the_same_cut() {
    let (mut changed, mut compared) = (0, 0);
    let mut by_rule: BTreeMap<String, usize> = BTreeMap::new();
    let mut wrong = Vec::new();
    let same_cut: Vec<&str> = if pipes_lowered_as_calls() {
        SAME_CUT.to_vec()
    } else {
        eprintln!("pipes are not lowered as calls yet (idyll-org/idyll#219): `pipe` is not compared");
        SAME_CUT.iter().copied().filter(|r| *r != "pipe").collect()
    };
    for corpus in CORPORA {
        for src in corpus.replace("\r\n", "\n").split("\n%%%\n") {
            let mut found = lint(src, &Checked::new(src), &Config::default());
            found.diagnostics.retain(|d| d.code.as_deref().is_some_and(|c| same_cut.contains(&c)));
            let safe: Vec<_> = found.diagnostics.iter().filter(|d| d.fixes.iter().any(|f| f.applicability == Applicability::Safe)).collect();
            if safe.is_empty() {
                continue;
            }
            for d in &safe {
                *by_rule.entry(d.code.clone().unwrap_or_default()).or_default() += 1;
            }
            let fixes = fix::chosen(&found.diagnostics, false);
            let fixed = match idyllic_lint::fixed(src, &fixes) {
                Ok(f) => f.text,
                Err(why) => {
                    wrong.push(format!("{why}\n{src}"));
                    continue;
                }
            };
            changed += 1;
            let Some(before) = cut(src) else { continue };
            compared += 1;
            match cut(&fixed) {
                None => wrong.push(format!("the fixed program does not check or lower:\n{fixed}\n-- was:\n{src}")),
                Some(after) if after != before => {
                    let names: Vec<&String> = before.keys().filter(|k| before.get(*k) != after.get(*k)).collect();
                    let first = names.first().map(|k| format!("\n-- before:\n{:?}\n-- after:\n{:?}", before.get(*k), after.get(*k))).unwrap_or_default();
                    wrong.push(format!("its Cut differs in {names:?}:\n{fixed}\n-- was:\n{src}{first}"));
                }
                Some(_) => {}
            }
        }
    }
    eprintln!("{changed} programs fixed, {compared} lowered and compared; fixes by rule: {by_rule:?}");
    assert!(wrong.is_empty(), "{} of {changed}:\n\n{}", wrong.len(), wrong.join("\n\n"));
    assert!(compared > 20, "only {compared} programs compared");
}
