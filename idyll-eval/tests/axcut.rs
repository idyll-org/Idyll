//! What Glade and Silo are handed, held to the specification's chapter 17
//! (`spec/17-axcut.md`), on every program the compiler lowers today.
//!
//! Glade and Silo read the same Cut and lower it with the same function of
//! the back end they share (`cut::lower::executable`, §17.8.1), so the AxCut
//! they compile is one program. Each program of the test corpora, each entry
//! of the tutorial's sessions and each conformance program of the
//! specification (`spec/conformance/`) that lowers is
//!
//! * lowered as both runtimes lower it, and held to §17.4's static rules
//!   (`support/axcut_rules.rs`, [`axcut_rules::well_formed`]): the
//!   environment at every point, every block's parameters, every name's
//!   representation and its descriptor;
//! * then linearized as Silo linearizes it before LLVM
//!   (`silo_llvm::linear::program`, §16.4, §17.7.5), and held to §17.7's
//!   ownership rules ([`axcut_rules::linear`]): every reference owned is
//!   given up once, and nothing borrowed is given up.
//!
//! What a lowered program computes, §17.6, is held by running the AxCut
//! machine on the same programs (`tests/machines.rs`, which also has the
//! conformance programs). Glade adds nothing to AxCut that this could see:
//! it compiles the program as it is to bytecode (§15.4).
//!
//! No program breaks a rule today, and any that does fails its test, naming
//! the rule (the chapter's divergences, `spec/divergences/17.md`, are where
//! the code and the chapter disagree in what these rules cannot see).
//! `AXCUT_DUMP=families-0012` prints that program's AxCut and its linear
//! form, to read beside what is said of it.
//!
//!   cd idyll-eval && cargo test --release --test axcut -- --nocapture

use corpora::{Program, OPTIONS};
use idyllic::pipeline::{self, Mode, Output, PackageSource};

#[path = "support/corpora.rs"]
#[allow(dead_code)]
mod corpora;

#[path = "../../compiler/idyllic/tests/support/tutorial_examples.rs"]
#[allow(dead_code)]
mod tutorial_examples;

#[path = "../../compiler/idyllic/tests/support/conformance.rs"]
#[allow(dead_code)]
mod conformance;

#[path = "support/axcut_rules.rs"]
mod axcut_rules;

/// What one program came to.
#[derive(Default)]
struct Tally {
    lowered: usize,
    linear: usize,
    broken: Vec<(String, String)>,
}

impl Tally {
    fn and(mut self, other: Tally) -> Tally {
        self.lowered += other.lowered;
        self.linear += other.linear;
        self.broken.extend(other.broken);
        self
    }
}

/// Lower `text`, a program of Cut, as the runtimes do, and hold it to the
/// rules. On a thread with a big stack, as the lowering recurses.
fn check_cut(name: &str, text: &str) -> Tally {
    let name = name.to_string();
    let text = text.to_string();
    std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(move || {
            let mut tally = Tally::default();
            let mut program = match cut::parse(&text) {
                Ok(p) => p,
                Err(e) => {
                    tally.broken.push((name, format!("its Cut does not read: {e}")));
                    return tally;
                }
            };
            cut::strip::program(&mut program);
            // A program the back end refuses (C-Read-Mu) is refused by both
            // runtimes alike: it has no AxCut to hold.
            let Ok(ax) = cut::lower::executable(&program) else { return tally };
            tally.lowered += 1;
            for b in axcut_rules::well_formed(&ax) {
                tally.broken.push((name.clone(), b));
            }
            let roots: Vec<axcut::Label> = ax.entry.into_iter().chain(ax.exports.iter().map(|x| x.label)).collect();
            match silo_llvm::linear::program(&ax, &roots) {
                Ok(blocks) => {
                    if std::env::var("AXCUT_DUMP").is_ok_and(|n| n == name) {
                        eprintln!("{}", ax.pretty());
                        for (i, l, b) in &blocks {
                            eprintln!("== {} {l:?}\n{b:#?}", ax.defs[*i].name);
                        }
                    }
                    tally.linear += 1;
                    for b in axcut_rules::linear(&ax, &blocks, &roots) {
                        tally.broken.push((name.clone(), b));
                    }
                }
                Err(e) => tally.broken.push((name.clone(), format!("AX-L: Silo's linearization refuses it: {}", e.msg))),
            }
            tally
        })
        .expect("a thread starts")
        .join()
        .unwrap_or_else(|_| {
            let mut t = Tally::default();
            t.broken.push(("?".into(), "the lowering or the rules panicked".into()));
            t
        })
}

fn check(name: &str, out: &Output) -> Tally {
    if out.has_errors() {
        return Tally::default();
    }
    match out.cut.as_deref() {
        Some(text) => check_cut(name, text),
        None => Tally::default(),
    }
}

/// Hold the tallies to no rule being broken, and at least so many programs
/// having been lowered.
fn hold(tallies: Vec<Tally>, at_least: usize) {
    let tally = tallies.into_iter().fold(Tally::default(), Tally::and);
    let mut failures = Vec::new();
    let mut by_rule: std::collections::BTreeMap<String, usize> = Default::default();
    for (name, why) in &tally.broken {
        let rule = why.split(':').next().unwrap_or("").to_string();
        *by_rule.entry(rule).or_default() += 1;
        failures.push(format!("{name}: {why}"));
    }
    eprintln!(
        "{} programs lowered and held to §17.4, {} linearized and held to §17.7; broken, by rule: {by_rule:?}",
        tally.lowered, tally.linear
    );
    failures.sort();
    failures.dedup();
    corpora::none_disagree(&failures, tally.lowered);
    assert!(tally.lowered >= at_least, "only {} programs were lowered; is the corpus being read?", tally.lowered);
}

fn hold_corpus(name: &str, at_least: usize) {
    let tallies = corpora::each(corpora::corpus(name), |p: &Program| check(&p.name, &pipeline::compile(&p.source, &OPTIONS)));
    hold(tallies, at_least);
}

#[test]
fn the_handwritten_programs() {
    hold_corpus("handwritten", 140);
}

#[test]
fn the_tutorials_older_programs() {
    hold_corpus("tutorial", 35);
}

#[test]
fn the_programs_of_type_families() {
    hold_corpus("families", 320);
}

#[test]
fn the_idioms_of_dependent_types() {
    hold_corpus("idioms", 95);
}

#[test]
fn every_tutorial_session() {
    let entered = corpora::each(corpora::sessions(), |entries: &Vec<Program>| {
        corpora::in_session(entries, |session, entry| {
            let entered = session.enter_in(&entry.source, &OPTIONS, Mode::Lower);
            check(&entry.name, &entered.output)
        })
    });
    hold(entered.into_iter().flatten().collect(), 150);
}

/// Each conformance program of the specification that runs, compiled as `idyll
/// run` compiles a file: a package of one module, with Std.
#[test]
fn the_specifications_conformance_programs() {
    let programs: Vec<conformance::Program> = conformance::programs()
        .into_iter()
        .filter(|p| {
            matches!(
                p.header,
                Ok(conformance::Header {
                    expect: conformance::Expect::Value(_)
                        | conformance::Expect::Output(_)
                        | conformance::Expect::Stop(_)
                        | conformance::Expect::Exit(..),
                    ..
                })
            )
        })
        .collect();
    let tallies = corpora::each(programs, |p: &conformance::Program| {
        let package = PackageSource::single("Main", &p.path.to_string_lossy(), &p.source);
        check(&p.name, &pipeline::compile_package(&package, &OPTIONS))
    });
    hold(tallies, 250);
}

/// The rules find what is wrong: a program of the corpus that holds to them,
/// broken by hand -- a selection too many for its block, an erase left out,
/// a share left out -- breaks the rule it should. (Without this, rules that
/// let everything through would pass every test above.)
#[test]
fn the_rules_find_what_is_wrong() {
    use silo_llvm::linear::L;

    /// `l` without its first `Erase` (or `Share`, by `share`): whether there
    /// was one.
    fn without(l: &mut L, share: bool) -> bool {
        match l {
            L::Erase(_, rest) if !share => {
                *l = (**rest).clone();
                true
            }
            L::Share(_, rest) if share => {
                *l = (**rest).clone();
                true
            }
            L::Share(_, r) | L::Erase(_, r) | L::Rename(_, r) | L::Clean(_, r) => without(r, share),
            L::Let { rest, .. } | L::DropReuse { rest, .. } => without(rest, share),
            L::New { methods, rest, .. } => methods.iter_mut().any(|m| without(&mut m.body, share)) || without(rest, share),
            L::Switch { arms, default, .. } => arms.iter_mut().any(|a| without(&mut a.body, share)) || without(default, share),
            L::Extern { blocks, .. } => blocks.iter_mut().any(|(_, b)| without(b, share)),
            L::Jump { .. } | L::Invoke { .. } | L::Error(_) => false,
        }
    }

    /// The first `substitute` in `s`, given one name more than its block takes.
    fn one_too_many(s: &mut axcut::Statement) -> bool {
        use axcut::Statement as S;
        match s {
            S::Substitute(sel, _) if !sel.is_empty() => {
                sel.push(sel[0]);
                true
            }
            S::Substitute(_, b) => one_too_many(&mut b.body),
            S::Let { rest, .. } => one_too_many(rest),
            S::New { methods, rest, .. } => methods.iter_mut().any(|m| one_too_many(&mut m.body)) || one_too_many(rest),
            S::Switch { arms, default, .. } => arms.iter_mut().any(|(_, b)| one_too_many(&mut b.body)) || one_too_many(&mut default.body),
            S::Extern { blocks, .. } => blocks.iter_mut().any(|b| one_too_many(&mut b.body)),
            S::Mark(_, inner) => one_too_many(inner),
            S::Jump(_) | S::Invoke(..) | S::Error(_) => false,
        }
    }

    let found = std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(|| {
            for p in corpora::corpus("handwritten") {
                let out = pipeline::compile(&p.source, &OPTIONS);
                let Some(text) = out.cut.as_deref().filter(|_| !out.has_errors()) else { continue };
                let Ok(mut program) = cut::parse(text) else { continue };
                cut::strip::program(&mut program);
                let Ok(ax) = cut::lower::executable(&program) else { continue };
                let roots: Vec<axcut::Label> = ax.entry.into_iter().collect();
                let Ok(blocks) = silo_llvm::linear::program(&ax, &roots) else { continue };
                if !axcut_rules::well_formed(&ax).is_empty() || !axcut_rules::linear(&ax, &blocks, &roots).is_empty() {
                    continue;
                }
                // An erase and a share in a block that runs, each left out.
                let mut broke = [false, false];
                for (k, share) in [(0, false), (1, true)] {
                    for i in 0..blocks.len() {
                        let mut mutated = blocks.clone();
                        if !without(&mut mutated[i].2.body, share) {
                            continue;
                        }
                        let found = axcut_rules::linear(&ax, &mutated, &roots);
                        if !found.is_empty() {
                            broke[k] = true;
                            break;
                        }
                    }
                }
                if broke != [true, true] {
                    continue;
                }
                // A selection one too many.
                let mut bad = ax.clone();
                assert!(bad.defs.iter_mut().any(|d| one_too_many(&mut d.block.body)), "{}: no substitute to break", p.name);
                let found = axcut_rules::well_formed(&bad);
                assert!(found.iter().any(|b| b.starts_with("AX-WF-Subst")), "{}: a substitute one name too many is not found: {found:?}", p.name);
                return Some(p.name);
            }
            None
        })
        .expect("a thread starts")
        .join()
        .expect("no panic");
    assert!(found.is_some(), "no program of the corpus holds to the rules and has an erase and a share whose leaving out the rules find");
}

/// The commits of Glade's and Silo's repositories whose back end and
/// linearization these tests hold (the `rev`s of `Cargo.toml`), as each
/// runtime's `--version` names its commit.
const PINNED: [(idyllic::runtime::Runtime, &str); 2] =
    [(idyllic::runtime::Runtime::Glade, "2b51d74"), (idyllic::runtime::Runtime::Silo, "4121e10")];

/// What the runtimes themselves lower a program to is what the back end the
/// tests above hold lowers it to: `glade emit axcut` and `silo emit axcut`
/// (§15.3.3, §16.3.3) print, for each conformance program of chapters 14 and
/// 17 that runs, exactly the definitions `cut::lower::executable` makes of its
/// Cut (§17.10's printed form). The printed form is not a contract between
/// versions, so a runtime built from another commit than the one pinned is
/// left out, saying so; one that is not installed is too, but on CI, where
/// the runtimes are there.
#[test]
fn the_runtimes_lower_as_the_back_end_does() {
    use idyllic::runtime;
    let mut runtimes = Vec::new();
    for (rt, commit) in PINNED {
        let exe = runtime::executable(rt);
        match std::process::Command::new(&exe).arg("--version").output() {
            Ok(o) if String::from_utf8_lossy(&o.stdout).contains(commit) => runtimes.push((rt, exe)),
            Ok(o) => eprintln!("{} is {}, not of commit {commit}: left out", exe.display(), String::from_utf8_lossy(&o.stdout).trim()),
            Err(_) => {
                assert!(std::env::var_os("CI").is_none(), "no {} to compare with, and on CI there has to be", exe.display());
                eprintln!("no {}: left out", exe.display());
            }
        }
    }
    if runtimes.is_empty() {
        return;
    }
    let programs: Vec<conformance::Program> = conformance::programs()
        .into_iter()
        .filter(|p| p.name.starts_with("14-cut/") || p.name.starts_with("17-axcut/"))
        .filter(|p| {
            matches!(
                p.header,
                Ok(conformance::Header {
                    expect: conformance::Expect::Value(_)
                        | conformance::Expect::Output(_)
                        | conformance::Expect::Stop(_)
                        | conformance::Expect::Exit(..),
                    ..
                })
            )
        })
        .collect();
    let dir = std::env::temp_dir().join(format!("idyll-axcut-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a directory for the Cut");
    let mut compared = 0;
    let mut failures = Vec::new();
    for (i, p) in programs.iter().enumerate() {
        let package = PackageSource::single("Main", &p.path.to_string_lossy(), &p.source);
        let out = pipeline::compile_package(&package, &OPTIONS);
        let Some(text) = out.cut.as_deref().filter(|_| !out.has_errors()) else { continue };
        let text = text.to_string();
        // the back end's own, on a thread with a big stack
        let want = std::thread::Builder::new()
            .stack_size(256 << 20)
            .spawn({
                let text = text.clone();
                move || {
                    let mut program = cut::parse(&text).ok()?;
                    cut::strip::program(&mut program);
                    let lowered = cut::lower::executable(&program).ok()?;
                    Some(lowered.defs.iter().map(|d| format!("-- {} (L{})\n{}\n", d.name, d.label.0, d.block)).collect::<String>())
                }
            })
            .expect("a thread starts")
            .join()
            .expect("no panic");
        let Some(want) = want else { continue };
        let file = dir.join(format!("{i}.cut"));
        std::fs::write(&file, &text).expect("the Cut is written");
        compared += 1;
        for (rt, exe) in &runtimes {
            let got = std::process::Command::new(exe).arg("emit").arg("axcut").arg(&file).output().expect("the runtime runs");
            let got = String::from_utf8_lossy(&got.stdout);
            if got != want {
                failures.push(format!("{}: `{} emit axcut` prints other than the back end lowers it to", p.name, rt.name()));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    eprintln!("{compared} programs' AxCut compared with {} runtimes' own", runtimes.len());
    corpora::none_disagree(&failures, compared);
    assert!(compared >= 30, "only {compared} programs were compared");
}
