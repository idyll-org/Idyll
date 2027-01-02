//! A build reads back each package nothing of which changed, and compiles
//! the rest: it says and makes what compiling everything would have.

use crate::{scratch, write};
use idyll::pipeline;
use idyll::Profile;
use idyll_props::check::holds;
use idyll_props::read::first_difference;
use idyllic::pipeline::{lower_compiled, CompiledPackage, Options};
use idyllic_diagnostics::OutputStyle;
use proptest::prelude::*;
use std::cell::Cell;
use std::path::Path;

const OPTIONS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

/// The files of a workspace -- `App`, which uses `Text`, which uses `Util`
/// -- each with what it may say: first what it says to begin with, and an
/// empty text for a file that is not there. Some of what they may say does
/// not check, or checks only with one text of another file.
const FILES: &[(&str, &[&str])] = &[
    ("App/src/Main.idl", &[
        "use Text (label)\nuse Util (Shape, area)\n\nmain : () -> () ! Eff\nmain () = writeLine (label (area (Shape.Square 4)))\n",
        // a comment: everything after it is elsewhere
        "-- é\nuse Text (label)\nuse Util (Shape, area)\n\nmain : () -> () ! Eff\nmain () = writeLine (label (area (Shape.Square 4)))\n",
        "use Text (label)\nuse Util (double)\n\nmain : () -> () ! Eff\nmain () = writeLine (label (double 21))\n",
        "use App.Extra (extra)\nuse Text (label)\n\nmain : () -> () ! Eff\nmain () = writeLine (label extra)\n",
        "use Text (label)\n\nmain : () -> () ! Eff\nmain () = writeLine (label \"five\")\n",
        "main : () -> () ! Eff\nmain () = writeLine (label 5\n",
    ]),
    ("App/src/Extra.idl", &["", "@pub(pkg)\nextra : Int\nextra = 7\n", "@pub(pkg)\nextra : Int\nextra = 1 + 1\n", "extra : Int\nextra = 7\n"]),
    ("Text/src/Lib.idl", &[
        "use Text.Words (word)\n\n@pub\nlabel : Int -> String\nlabel n = \"${word} ${n}\"\n",
        "use Util (Shape, area)\n\n@pub\nlabel : Int -> String\nlabel n = \"(${area (Shape.Circle n)})\"\n",
        // the type another package uses it at
        "@pub\nlabel : String -> String\nlabel s = s\n",
        // a warning, said again when the package is read back
        "@pub\nlabel : Int -> String\nlabel n = case n of\n  _ -> \"any\"\n  0 -> \"none\"\n",
        "use Util (Shape, area)\n\n@pub\nlabel : Int -> String\nlabel n = \"<${n + area (Shape.Circle n)}>\"\n",
        "@pub\nlabel : Int -> String\nlabel n = n\n",
    ]),
    // (a part of its package, kept by itself, and compiled again for a
    // change to another package it uses)
    ("Text/src/Words.idl", &[
        "use Util (double)\n\n@pub(pkg)\nword : String\nword = \"${double 1}\"\n",
        "@pub(pkg)\nword : String\nword = \"one\"\n",
        "use Util (area, Shape)\n\n@pub(pkg)\nword : String\nword = \"${area (Shape.Square 2)}\"\n",
        "",
    ]),
    ("Util/src/Lib.idl", &[
        "@pub\ndouble : Int -> Int\ndouble x = x * 2\n\n@pub\ndata Shape = Circle Int | Square Int\n\n@pub\narea : Shape -> Int\narea (Shape.Circle r) = r * 3\narea (Shape.Square n) = n * n\n",
        // the constructors the other way round, and a body
        "@pub\ndouble : Int -> Int\ndouble x = x + x\n\n@pub\ndata Shape = Square Int | Circle Int\n\n@pub\narea : Shape -> Int\narea (Shape.Circle r) = r * 3\narea (Shape.Square n) = n * n\n",
        // a definition more, before the rest
        "helper : Int -> Int\nhelper n = n + 1\n\n@pub\ndouble : Int -> Int\ndouble x = helper x + x\n\n@pub\ndata Shape = Circle Int | Square Int\n\n@pub\narea : Shape -> Int\narea s = 4\n",
        // `double` gone, and `Shape` there
        "@pub\ndata Shape = Circle Int | Square Int\n\n@pub\narea : Shape -> Int\narea s = 4\n",
        // `double` of another type, which what embeds it in a string takes too
        "@pub\ndouble : Int -> String\ndouble x = \"twice ${x}\"\n\n@pub\ndata Shape = Circle Int | Square Int\n\n@pub\narea : Shape -> Int\narea s = 4\n",
        "@pub\ndouble : Int -> Int\ndouble x = x *\n",
    ]),
    ("Util/Idyll.toml", &["[package]\nname = \"Util\"\n", "[package]\nname = \"Util\"\nversion = \"0.2.0\"\n", "[package]\nname = \"Utility\"\n"]),
];

const REST: &[(&str, &str)] = &[
    ("Idyll.toml", "[workspace]\nmembers = [\"App\", \"Text\", \"Util\"]\n"),
    ("App/Idyll.toml", "[package]\nname = \"App\"\n\n[dependencies]\nText = { path = \"../Text\" }\nUtil = { path = \"../Util\" }\n"),
    ("Text/Idyll.toml", "[package]\nname = \"Text\"\n\n[dependencies]\nUtil = { path = \"../Util\" }\n"),
];

/// A change: a file, and a number for which of its other texts it has next
/// ([`next`]). The libraries more often than the rest, as what they say is
/// what another package has to be compiled again for.
fn change() -> impl Strategy<Value = (usize, usize)> {
    let file = prop_oneof![2 => Just(0usize), 1 => Just(1), 4 => Just(2), 2 => Just(3), 6 => Just(4), 1 => Just(5)];
    (file, 0..60usize)
}

/// Which text file `f` has after the one numbered `now`: every other time
/// the first, if it has another, so that what one change broke another
/// mends.
fn next(f: usize, now: usize, n: usize) -> usize {
    if now != 0 && n % 2 == 0 {
        return 0;
    }
    let others: Vec<usize> = (1..FILES[f].1.len()).filter(|i| *i != now).collect();
    others[n / 2 % others.len()]
}

/// The file `f` of the workspace at `root`, saying its text `n`.
fn put(root: &Path, f: usize, n: usize) {
    let (path, texts) = FILES[f];
    if texts[n].is_empty() {
        let _ = std::fs::remove_file(root.join(path));
    } else {
        write(&root.join(path), texts[n]);
    }
}

fn workspace(root: &Path, state: &[usize]) {
    for (path, text) in REST {
        write(&root.join(path), text);
    }
    for (f, &n) in state.iter().enumerate() {
        put(root, f, n);
    }
}

/// `package` with its tables each in the order of its uniques: they are
/// listed in none that anything reads them by (see
/// idyll-driver/tests/incremental.rs, `as_tables`).
fn as_tables(package: &CompiledPackage) -> CompiledPackage {
    let mut p = package.clone();
    p.names.exports.sort_by(|a, b| (&a.0, &a.1, a.2).cmp(&(&b.0, &b.1, b.2)));
    p.ctors.sort_by_key(|(u, _)| *u);
    p.datas.sort_by_key(|(u, _)| *u);
    p.positive_params.sort_by_key(|(u, _)| *u);
    p.seqs.sort_by_key(|(u, _)| *u);
    p.effects.sort_by_key(|(u, _)| *u);
    p.ops.sort_by_key(|(u, _)| *u);
    p
}

/// A build, as text that can be compared: its directory named `<root>`.
struct Built {
    said: String,
    errors: usize,
    /// the packages compiled, rather than read back
    compiled: Vec<String>,
    /// every package of it, whole
    packages: String,
    /// what it is linked and lowered to, if it is a program
    cut: Option<String>,
}

/// The workspace at `root` built; and lowered, if `lowered`, which takes as
/// long as compiling it.
fn build(root: &Path, lowered: bool) -> Built {
    let out = pipeline::build(&root.join("App"), Profile::Debug, &OPTIONS);
    let unnamed = |text: String| text.replace(&*root.to_string_lossy(), "<root>");
    let problem = out.problem.iter().map(|p| format!("{}: {}\n", p.filename, p.msg));
    let said = problem.chain(out.reported.iter().map(|r| idyllic_diagnostics::render_map(&r.diagnostics, &r.sources, OutputStyle::PLAIN))).collect();
    let program = lowered && out.errors() == 0 && out.runnable();
    Built {
        said: unnamed(said),
        errors: out.errors(),
        compiled: out.compiled.clone(),
        packages: unnamed(out.program.iter().map(|p| format!("{:#?}\n", as_tables(p))).collect()),
        cut: program.then(|| lower_compiled(&out.packages(), &OPTIONS, false).cut.expect("a program has its Cut")),
    }
}

/// What `f` and `g` come to, each on a thread with the stack the compiler
/// runs on.
fn at_once<A: Send, B: Send>(f: impl FnOnce() -> A + Send, g: impl FnOnce() -> B + Send) -> (A, B) {
    let on = || std::thread::Builder::new().stack_size(256 << 20);
    std::thread::scope(|s| {
        let (f, g) = (on().spawn_scoped(s, f).expect("a thread"), on().spawn_scoped(s, g).expect("a thread"));
        (f.join().unwrap_or_else(|e| std::panic::resume_unwind(e)), g.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
    })
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("a directory");
    for f in std::fs::read_dir(from).expect("a directory").map(|f| f.expect("a file").path()) {
        let to = to.join(f.file_name().expect("a name"));
        if f.is_dir() {
            copy(&f, &to);
        } else {
            std::fs::copy(&f, &to).expect("copied");
        }
    }
}

/// `changes` as the texts the files have, in turn. A file's last text, which
/// is a mistake in most, is mended before anything else is done: nothing
/// that depends on it is compiled until it is.
fn turns(changes: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut state = vec![0; FILES.len()];
    let one = |&(f, n): &(usize, usize)| {
        let mistake = (0..FILES.len()).find(|&f| state[f] + 1 == FILES[f].1.len());
        let (f, to) = mistake.map_or_else(|| (f, next(f, state[f], n)), |f| (f, 0));
        state[f] = to;
        (f, to)
    };
    changes.iter().map(one).collect()
}

/// The same workspace, built after each change on top of what the build
/// before left, and built where nothing ever was: they say the same, keep
/// the same packages, and come to the same Cut. Built again at once, it
/// compiles nothing that checks, and still says the same.
#[test]
fn a_build_that_reuses_is_the_build_that_does_not() {
    let test = "a_build_that_reuses_is_the_build_that_does_not";
    let dir = scratch("builds");
    let (kept, clean) = (dir.join("kept/ws"), dir.join("clean/ws"));
    let show = |changes: &Vec<(usize, usize)>| {
        let one = |&(f, n): &(usize, usize)| match FILES[f].1[n] {
            "" => format!("{} is deleted", FILES[f].0),
            text => format!("{} says\n{}", FILES[f].0, text.lines().map(|l| format!("    {l}\n")).collect::<String>()),
        };
        let first: String = FILES.iter().enumerate().filter(|(_, (_, texts))| !texts[0].is_empty()).map(|(f, _)| one(&(f, 0))).collect::<Vec<_>>().join("\n");
        format!("first:\n{first}\nthen, a build after each:\n{}", turns(changes).iter().map(one).collect::<Vec<_>>().join("\n"))
    };
    // the workspace as it is to begin with, built: where each case starts
    workspace(&kept, &[0; FILES.len()]);
    let first = build(&kept, true);
    assert!(first.said.is_empty() && first.cut.is_some(), "the workspace is no program to begin with:\n{}", first.said);
    copy(&kept, &dir.join("first"));
    let (builds, reused, wrong) = (Cell::new(0), Cell::new(0), Cell::new(0));
    holds(test, 11, prop::collection::vec(change(), 3..7), show, |changes| {
        let _ = std::fs::remove_dir_all(&kept);
        copy(&dir.join("first"), &kept);
        let mut state = [0; FILES.len()];
        let turns = turns(changes);
        for (i, &(f, n)) in turns.iter().enumerate() {
            state[f] = n;
            put(&kept, f, n);
            let _ = std::fs::remove_dir_all(&clean);
            workspace(&clean, &state);
            let last = i + 1 == turns.len();
            let (after, fresh) = at_once(|| build(&kept, last), || build(&clean, last));
            builds.set(builds.get() + 1);
            reused.set(reused.get() + usize::from(after.compiled.len() < fresh.compiled.len()));
            wrong.set(wrong.get() + usize::from(!fresh.said.is_empty()));
            if after.said != fresh.said {
                return Err(format!("the build that reuses says something else\nit says:\n{}\nand a clean one:\n{}", after.said, fresh.said));
            }
            if after.packages != fresh.packages {
                return Err(format!("the build that reuses keeps other packages\n{}", first_difference(&after.packages, &fresh.packages)));
            }
            if after.cut != fresh.cut {
                return Err(format!("the build that reuses comes to other Cut\n{}", first_difference(&after.cut.unwrap_or_default(), &fresh.cut.unwrap_or_default())));
            }
            let again = build(&kept, false);
            if fresh.errors == 0 && !again.compiled.is_empty() {
                return Err(format!("built again, nothing changed, it compiles {:?}", again.compiled));
            }
            if again.said != fresh.said {
                return Err(format!("built again, nothing changed, it says something else\n{}", again.said));
            }
        }
        Ok(())
    });
    let (builds, reused, wrong) = (builds.get(), reused.get(), wrong.get());
    assert!(builds >= 33 && reused * 4 >= builds && wrong * 4 >= builds && wrong * 4 <= builds * 3, "{test}: of {builds} builds, {reused} reused a package, {wrong} had something to say");
    let _ = std::fs::remove_dir_all(&dir);
}
