//! What the compiler says, whole, kept as snapshots, so that a pull request
//! that changes it shows what changed (docs/TESTING.md):
//!
//! | snapshot | what is in it |
//! |---|---|
//! | `corpus-*` | every program of the corpora, and what is said of it ([`corpus`]) |
//! | `check-*` | a program for each error of the type checker's ([`check`]) |
//! | `read-*` | and for each of the lexer's, the layout's, the parser's and the renamer's ([`read`]) |
//! | `std` | the prelude's names and Std's public ones, each with its type ([`std_names`]) |

mod check;
mod corpus;
mod messages;
mod read;
mod std_names;

use idyllic::pipeline::{Options, Output};
use idyllic_diagnostics::OutputStyle;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

const OPTIONS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

/// Every snapshot there is a test for.
fn names() -> Vec<String> {
    let mut names = vec![std_names::SNAPSHOT.to_string()];
    names.extend(corpus::names());
    names.extend(check::names());
    names.extend(read::names());
    names
}

fn snapshots() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots")
}

/// Hold what is said to the snapshot `name`. `INSTA_UPDATE=always` writes it
/// instead; with `CI` set nothing is written unless that is.
fn snapshot(name: &str, said: &str) {
    assert!(names().iter().any(|n| n == name), "{name} is not among the snapshots `names` lists");
    insta::with_settings!({
        snapshot_path => snapshots(),
        prepend_module_to_snapshot => false,
        omit_expression => true,
        description => "If the change is meant, in idyll-props/: INSTA_UPDATE=always cargo test --release --test said",
    }, {
        insta::assert_snapshot!(name, said);
    });
}

/// A program as it stands in a snapshot, a `|` before each line. A character
/// that would not show, or would change how the rest does, is its escape.
fn quoted(program: &str) -> String {
    let shown = |c: char| match c {
        '\t' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}' => c.escape_unicode().to_string(),
        c if c.is_control() => c.escape_unicode().to_string(),
        c => c.to_string(),
    };
    let line = |l: &str| format!("| {}", l.chars().map(shown).collect::<String>()).trim_end().to_string() + "\n";
    program.trim_matches('\n').split('\n').map(line).collect()
}

/// What an error is said as, drawn as `idyllic` draws it: but no space ends
/// a line, which an editor may take out of a file, and the repository is at
/// `<repo>`.
fn drawn(out: &Output) -> String {
    let text = idyllic_diagnostics::render_map(&out.diagnostics, &out.sources, OutputStyle::PLAIN);
    let repo = idyll_props::seeds::repo();
    let real = repo.canonicalize().expect("the repository");
    let text = text.replace(&*real.to_string_lossy(), "<repo>").replace(&*repo.to_string_lossy(), "<repo>");
    text.lines().map(|l| format!("{}\n", l.trim_end())).collect()
}

/// `text`, what is named by its place, `#instance@117`, named without it.
fn unplaced(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(hash) = rest.find('#') {
        out.push_str(&rest[..=hash]);
        rest = &rest[hash + 1..];
        let name = rest.trim_start_matches(|c: char| c.is_ascii_alphabetic() || c == '_');
        let number = name.strip_prefix('@').filter(|n| n.starts_with(|c: char| c.is_ascii_digit()));
        if let Some(number) = number {
            out.push_str(&rest[..rest.len() - number.len()]);
            rest = number.trim_start_matches(|c: char| c.is_ascii_digit());
        }
    }
    out + rest
}

/// `f` of each item, in order, on as many threads as there are cores, each
/// taking the next item there is: one slow program holds up nothing else. An
/// item `f` panics on is said by its place, `families-0017`'s being 17.
fn in_parallel<T: Sync, U: Send>(items: &[T], f: impl Fn(&T) -> U + Sync) -> Vec<U> {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let next = AtomicUsize::new(0);
    let take = || {
        let i = next.fetch_add(1, Ordering::Relaxed);
        items.get(i).map(|item| (i, item))
    };
    let one = |i: usize, item: &T| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(item))).unwrap_or_else(|why| {
            let said = why.downcast_ref::<String>().cloned().or_else(|| why.downcast_ref::<&str>().map(|s| s.to_string()));
            panic!("program {i}, counting from 0, stops the compiler: {}", said.unwrap_or_default())
        })
    };
    let work = || std::iter::from_fn(take).map(|(i, item)| (i, one(i, item))).collect::<Vec<(usize, U)>>();
    let mut done: Vec<(usize, U)> = std::thread::scope(|s| {
        // (the stack the commands run on: see .cargo/config.toml)
        let start = |_| std::thread::Builder::new().stack_size(256 << 20).spawn_scoped(s, work).expect("a thread");
        let started: Vec<_> = (0..threads).map(start).collect();
        started.into_iter().flat_map(|t| t.join().unwrap_or_else(|why| std::panic::resume_unwind(why))).collect()
    });
    done.sort_by_key(|(i, _)| *i);
    done.into_iter().map(|(_, u)| u).collect()
}

/// A snapshot nothing holds anything to any more says nothing, and reads as
/// if it did.
#[test]
fn every_snapshot_is_some_tests() {
    let there: BTreeSet<String> = std::fs::read_dir(snapshots())
        .expect("the snapshots")
        .filter_map(|f| f.expect("a snapshot").file_name().into_string().ok()?.strip_suffix(".snap").map(str::to_string))
        .collect();
    let wanted: BTreeSet<String> = names().into_iter().collect();
    let left: Vec<String> = there.difference(&wanted).map(|n| format!("  git rm idyll-props/tests/snapshots/{n}.snap")).collect();
    assert!(left.is_empty(), "no test writes these any more:\n{}", left.join("\n"));
    // (one being written now may not be there yet)
    let missing: Vec<&String> = wanted.difference(&there).filter(|_| std::env::var_os("INSTA_UPDATE").is_none()).collect();
    assert!(missing.is_empty(), "not written yet: {missing:?}. In idyll-props/:\n  INSTA_UPDATE=always cargo test --release --test said");
}
