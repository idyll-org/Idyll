//! A build reads back each package nothing of which changed, and compiles
//! the rest: it says and makes what compiling everything would have.

use crate::{scratch, write};
use idyll::pipeline::{self, BuildOutput};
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
        "use Text (label)\nuse Util (double)\n\nmain : () -> () ! Eff\nmain () = putStrLn (label (double 21))\n",
        // a comment: everything after it is elsewhere
        "-- é\nuse Text (label)\nuse Util (double)\n\nmain : () -> () ! Eff\nmain () = putStrLn (label (double 21))\n",
        "use Text (label)\n\nmain : () -> () ! Eff\nmain () = putStrLn (label 5)\n",
        "use App.Extra (extra)\nuse Text (label)\n\nmain : () -> () ! Eff\nmain () = putStrLn (label extra)\n",
        "use Text (label)\n\nmain : () -> () ! Eff\nmain () = putStrLn (label \"five\")\n",
        "main : () -> () ! Eff\nmain () = putStrLn (label 5\n",
    ]),
    ("App/src/Extra.idl", &["", "@pub(pkg)\nextra : Int\nextra = 7\n", "@pub(pkg)\nextra : Int\nextra = 1 + 1\n", "extra : Int\nextra = 7\n"]),
    ("Text/src/Lib.idl", &[
        "use Util (Shape, area)\n\n@pub\nlabel : Int -> String\nlabel n = \"<${n + area (Shape.Circle n)}>\"\n",
        "use Util (Shape, area)\n\n@pub\nlabel : Int -> String\nlabel n = \"(${area (Shape.Circle n)})\"\n",
        // the type another package uses it at
        "@pub\nlabel : String -> String\nlabel s = s\n",
        // a warning, said again when the package is read back
        "@pub\nlabel : Int -> String\nlabel n = case n of\n  _ -> \"any\"\n  0 -> \"none\"\n",
        "use Text.Words (word)\n\n@pub\nlabel : Int -> String\nlabel n = \"${word} ${n}\"\n",
        "@pub\nlabel : Int -> String\nlabel n = n\n",
    ]),
    ("Text/src/Words.idl", &["", "@pub(pkg)\nword : String\nword = \"one\"\n", "@pub(pkg)\nword : String\nword = \"two\"\n"]),
    ("Util/src/Lib.idl", &[
        "@pub\ndouble : Int -> Int\ndouble x = x * 2\n\n@pub\ndata Shape = Circle Int | Square Int\n\n@pub\narea : Shape -> Int\narea (Shape.Circle r) = r * 3\narea (Shape.Square n) = n * n\n",
        // the constructors the other way round, and a body
        "@pub\ndouble : Int -> Int\ndouble x = x + x\n\n@pub\ndata Shape = Square Int | Circle Int\n\n@pub\narea : Shape -> Int\narea (Shape.Circle r) = r * 3\narea (Shape.Square n) = n * n\n",
        // a definition more, before the rest
        "helper : Int -> Int\nhelper n = n + 1\n\n@pub\ndouble : Int -> Int\ndouble x = helper x + x\n\n@pub\ndata Shape = Circle Int | Square Int\n\n@pub\narea : Shape -> Int\narea s = 4\n",
        // `double` gone, and `Shape` there
        "@pub\ndata Shape = Circle Int | Square Int\n\n@pub\narea : Shape -> Int\narea s = 4\n",
        "@pub\ndouble : Int -> Int\ndouble x = x *\n",
    ]),
    ("Util/Idyll.toml", &["[package]\nname = \"Util\"\n", "[package]\nname = \"Util\"\nversion = \"0.2.0\"\n", "[package]\nname = \"Utility\"\n"]),
];

const REST: &[(&str, &str)] = &[
    ("Idyll.toml", "[workspace]\nmembers = [\"App\", \"Text\", \"Util\"]\n"),
    ("App/Idyll.toml", "[package]\nname = \"App\"\n\n[dependencies]\nText = { path = \"../Text\" }\nUtil = { path = \"../Util\" }\n"),
    ("Text/Idyll.toml", "[package]\nname = \"Text\"\n\n[dependencies]\nUtil = { path = \"../Util\" }\n"),
];

/// One change: a file, and which of its texts it has now. More often than
/// not it is the first, so that what one change broke another mends.
fn change() -> impl Strategy<Value = (usize, usize)> {
    (0..FILES.len()).prop_flat_map(|f| (Just(f), prop_oneof![1 => Just(0), 1 => 1..FILES[f].1.len()]))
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

/// What a build says, whole, its directory named `<root>`; and the Cut it
/// comes to, if it is a program.
fn said_and_made(root: &Path, out: &BuildOutput) -> (String, Option<String>) {
    let mut said: String = out.problem.iter().map(|p| format!("{}: {}\n", p.filename, p.msg)).collect();
    for r in &out.reported {
        said += &idyllic_diagnostics::render_map(&r.diagnostics, &r.sources, OutputStyle::PLAIN);
    }
    let made = (out.errors() == 0 && out.runnable()).then(|| lower_compiled(&out.packages(), &OPTIONS, false).cut.expect("a program has its Cut"));
    (said.replace(&*root.to_string_lossy(), "<root>"), made)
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
    let build = |root: &Path| pipeline::build(&root.join("App"), Profile::Debug, &OPTIONS);
    let show = |changes: &Vec<(usize, usize)>| {
        let one = |&(f, n): &(usize, usize)| match FILES[f].1[n] {
            "" => format!("{} is deleted", FILES[f].0),
            text => format!("{} says\n{}", FILES[f].0, text.lines().map(|l| format!("    {l}\n")).collect::<String>()),
        };
        let first: String = FILES.iter().enumerate().filter(|(_, (_, texts))| !texts[0].is_empty()).map(|(f, _)| one(&(f, 0))).collect::<Vec<_>>().join("\n");
        format!("first:\n{first}\nthen, a build after each:\n{}", changes.iter().map(one).collect::<Vec<_>>().join("\n"))
    };
    let (builds, reused, programs, wrong) = (Cell::new(0), Cell::new(0), Cell::new(0), Cell::new(0));
    holds(test, 12, prop::collection::vec(change(), 1..5), show, |changes| {
        let _ = std::fs::remove_dir_all(&kept);
        let mut state = vec![0; FILES.len()];
        workspace(&kept, &state);
        let first = said_and_made(&kept, &build(&kept));
        if !first.0.is_empty() || first.1.is_none() {
            return Err(format!("the workspace is not a program to begin with\n{}", first.0));
        }
        for &(f, n) in changes {
            // (nothing changes: nothing to say of it that the build before did not)
            if state[f] == n {
                continue;
            }
            state[f] = n;
            put(&kept, f, n);
            let after = build(&kept);
            let _ = std::fs::remove_dir_all(&clean);
            workspace(&clean, &state);
            let fresh = build(&clean);
            let ((said, made), (want_said, want_made)) = (said_and_made(&kept, &after), said_and_made(&clean, &fresh));
            builds.set(builds.get() + 1);
            reused.set(reused.get() + usize::from(after.compiled.len() < fresh.compiled.len()));
            programs.set(programs.get() + usize::from(made.is_some()));
            wrong.set(wrong.get() + usize::from(!want_said.is_empty()));
            if said != want_said {
                return Err(format!("the build that reuses says something else\nit says:\n{said}\nand a clean one:\n{want_said}"));
            }
            let table = |out: &BuildOutput| out.program.iter().map(|p| format!("{:#?}\n", as_tables(p))).collect::<String>();
            let (a, b) = (table(&after), table(&fresh));
            let root = |t: &str, r: &Path| t.replace(&*r.to_string_lossy(), "<root>");
            let (a, b) = (root(&a, &kept), root(&b, &clean));
            if a != b {
                return Err(format!("the build that reuses keeps other packages\n{}", first_difference(&a, &b)));
            }
            if made != want_made {
                return Err(format!("the build that reuses comes to other Cut\n{}", first_difference(&made.unwrap_or_default(), &want_made.unwrap_or_default())));
            }
            let again = build(&kept);
            if fresh.errors() == 0 && !again.compiled.is_empty() {
                return Err(format!("built again, nothing changed, it compiles {:?}", again.compiled));
            }
            if said_and_made(&kept, &again).0 != want_said {
                return Err(format!("built again, nothing changed, it says something else\n{}", said_and_made(&kept, &again).0));
            }
        }
        Ok(())
    });
    let (builds, reused, programs, wrong) = (builds.get(), reused.get(), programs.get(), wrong.get());
    assert!(builds >= 12 && reused * 5 >= builds && programs * 5 >= builds && wrong * 5 >= builds, "{test}: of {builds} builds, {reused} reused a package, {programs} made a program, {wrong} had something to say");
    let _ = std::fs::remove_dir_all(&dir);
}
