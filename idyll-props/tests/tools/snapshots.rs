//! What the driver writes, and what it answers a program that asks, whole
//! (docs/EDITOR.md documents the trees' and the names' formats). What
//! `idyll --help` says is in idyll-driver/tests/help.rs, beside the binary.

use crate::{scratch, write};
use idyll::editor::{names, tree};
use idyll::lock::Lock;
use idyll::lsp::text::uri_of;
use idyll::package::Resolver;
use idyll::{init, pipeline, Profile};
use idyllic::pipeline::Options;
use idyllic_diagnostics::OutputStyle;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Every snapshot there is a test for.
const NAMES: &[&str] = &["completion", "init-package", "init-workspace", "lock", "names-json", "names-text", "tree-json", "tree-text"];

/// A directory of the snapshots' own: tests/said holds those beside it.
fn snapshots() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots/tools")
}

/// Hold what is said to the snapshot `name`. `INSTA_UPDATE=always` writes it
/// instead; with `CI` set nothing is written unless that is.
fn snapshot(name: &str, said: &str) {
    assert!(NAMES.contains(&name), "{name} is not among the snapshots `NAMES` lists");
    insta::with_settings!({
        snapshot_path => snapshots(),
        prepend_module_to_snapshot => false,
        omit_expression => true,
        description => "If the change is meant, in idyll-props/: INSTA_UPDATE=always cargo test --release --test tools",
    }, {
        insta::assert_snapshot!(name, said);
    });
}

/// A snapshot nothing holds anything to any more says nothing, and reads as
/// if it did.
#[test]
fn every_snapshot_is_some_tests() {
    let there: BTreeSet<String> = std::fs::read_dir(snapshots())
        .expect("the snapshots")
        .filter_map(|f| f.expect("a snapshot").file_name().into_string().ok()?.strip_suffix(".snap").map(str::to_string))
        .collect();
    let left: Vec<&String> = there.iter().filter(|n| !NAMES.contains(&n.as_str())).collect();
    assert!(left.is_empty(), "no test writes these any more: {left:?}\n  git rm them, in idyll-props/tests/snapshots/tools/");
}

/// One small package: a declaration of each kind the outline has, a comment,
/// a name of another module's and one of Std's.
const SHAPES: &str = "\
use Shape.*

-- What there is to draw.
@pub
data Shape = Circle Int | Square Point

@pub
record Point = { x : Int, y : Int }

@pub
trait Sized a where
  size : a -> Int

@pub
instance Sized Shape where
  size (Circle r) = r * 3
  size (Square p) = p.x * p.y
";

const MAIN: &str = "\
use Shapes (Shape, Sized)
use Std.Collections.List as L

effect Draw where
  draw : Shape -> ()

-- Twice a number, λ.
double : Int -> Int
double n = let m = n in m * 2

all : List Int
all = L.map double #[1, -2]

main : () -> ()
main () = ()
";

fn package(dir: &Path) -> PathBuf {
    write(&dir.join("Idyll.toml"), "[package]\nname = \"Demo\"\nversion = \"0.1.0\"\n");
    write(&dir.join("src/Shapes.idl"), SHAPES);
    write(&dir.join("src/Main.idl"), MAIN);
    dir.join("src/Main.idl")
}

#[test]
fn the_tree_of_a_file() {
    for (name, json) in [("tree-text", false), ("tree-json", true)] {
        let tree = tree::read("src/Main.idl", MAIN);
        assert!(tree.errors.is_empty(), "{:?}", tree.errors);
        snapshot(name, &if json { tree.json() } else { tree.text() });
    }
}

#[test]
fn the_names_of_a_file() {
    let dir = scratch("names");
    let main = package(&dir);
    let read = names::read(&main).expect("the package is read");
    let names = names::names(&read);
    let unnamed = |t: String| t.replace(&*dir.to_string_lossy(), "<package>");
    assert!(names.errors.is_empty(), "the package checks");
    snapshot("names-json", &unnamed(names.json()));
    snapshot("names-text", &unnamed(names.text(MAIN)));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every file under `root`, by its path, and what it says.
fn files(root: &Path) -> String {
    let mut paths = Vec::new();
    let mut left = vec![root.to_path_buf()];
    while let Some(dir) = left.pop() {
        for f in std::fs::read_dir(&dir).expect("a directory").map(|f| f.expect("a file").path()) {
            if f.file_name().is_some_and(|n| n == ".git") {
                continue;
            }
            if f.is_dir() { left.push(f) } else { paths.push(f) }
        }
    }
    paths.sort();
    let one = |p: &PathBuf| {
        let text = std::fs::read_to_string(p).expect("a text");
        format!("{}\n{}\n", p.strip_prefix(root).expect("under it").display(), text.lines().map(|l| format!("| {l}").trim_end().to_string() + "\n").collect::<String>())
    };
    paths.iter().map(one).collect()
}

#[test]
fn what_init_writes() {
    for (name, workspace) in [("init-package", false), ("init-workspace", true)] {
        let dir = scratch(name);
        let path = dir.join("tidal-pool");
        init::run(&init::Options { path: path.clone(), name: None, workspace }).expect("made");
        snapshot(name, &files(&path));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

fn git(dir: &Path, args: &[&str]) {
    // (a commit's name is made from who and when, which are always these)
    let mut git = Command::new("git");
    git.arg("-C").arg(dir).args(args);
    for who in ["AUTHOR", "COMMITTER"] {
        git.env(format!("GIT_{who}_NAME"), "nobody").env(format!("GIT_{who}_EMAIL"), "nobody@example.com").env(format!("GIT_{who}_DATE"), "2026-01-01T00:00:00Z");
    }
    let out = git.env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1").output().expect("git runs");
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

/// The lock of a build with a dependency by a branch, one by a version, and
/// one that is a directory.
#[test]
fn the_lock_of_a_build() {
    let dir = scratch("lock");
    for (name, tag) in [("Near", None), ("Far", Some("v1.2.0"))] {
        let repo = dir.join(name);
        write(&repo.join("Idyll.toml"), &format!("[package]\nname = \"{name}\"\nversion = \"1.2.0\"\n"));
        write(&repo.join("src/Lib.idl"), "@pub\none : Int\none = 1\n");
        git(&repo, &["init", "-q", "-b", "main"]);
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "--no-gpg-sign", "-m", "first"]);
        if let Some(tag) = tag {
            git(&repo, &["tag", tag]);
        }
    }
    write(&dir.join("Here/Idyll.toml"), "[package]\nname = \"Here\"\n");
    write(&dir.join("Here/src/Lib.idl"), "@pub\ntwo : Int\ntwo = 2\n");
    let url = |name: &str| dir.join(name).display().to_string();
    let deps = format!("Near = {{ git = \"{}\", branch = \"main\" }}\nHere = {{ path = \"../Here\" }}\nFar = {{ git = \"{}\", version = \"1.0.0\" }}\n", url("Near"), url("Far"));
    let app = dir.join("App");
    write(&app.join("Idyll.toml"), &format!("[package]\nname = \"App\"\n\n[dependencies]\n{deps}"));
    write(&app.join("src/Lib.idl"), "use Near (one)\nuse Here (two)\n\n@pub\nthree : Int\nthree = one + two\n");
    let mut resolver = Resolver::for_entry(&app);
    resolver.cache = dir.join("cache");
    let options = Options { debug: false, style: OutputStyle::PLAIN, live: false };
    let out = pipeline::build_resolved(&app, Profile::Debug, &options, &mut resolver);
    assert!(out.errors() == 0, "{:?} {:?}", out.problem.map(|p| p.msg), out.reported.iter().flat_map(|r| &r.diagnostics).collect::<Vec<_>>());
    let lock = std::fs::read_to_string(app.join("Idyll.lock")).expect("a lock");
    assert_eq!(Lock::parse(&lock).packages.len(), 2, "{lock}");
    snapshot("lock", &lock.replace(&*dir.to_string_lossy(), "<repositories>"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// What is offered first at five places, in order, each `$` being where the
/// cursor is.
#[test]
fn what_is_offered_first() {
    let dir = scratch("completion");
    package(&dir);
    let mut editor = crate::server::Editor::take();
    let mut said = String::new();
    let at = |line: &str| format!("{MAIN}\nmine : List Int\nmine = {line}\n");
    let places = [
        ("a name begun", at("dou$")),
        ("after a module's dot", at("L.fil$")),
        ("after a pipe", at("all |> $")),
        ("a type begun", at("[]\n\nother : Sh$")),
        ("in a use", MAIN.replace("use Shapes (Shape, Sized)", "use Shapes (S$)")),
    ];
    let uri = uri_of(&dir.join("src/Main.idl"));
    editor.open(&uri, MAIN);
    for (what, text) in places {
        let labels = editor.completions(&uri, &text);
        // (the first few: a new name in the prelude is not to move them all)
        let shown: Vec<&String> = labels.iter().take(6).collect();
        let line = text.lines().find(|l| l.contains('$')).expect("a cursor");
        said += &format!("{what}: {line}\n");
        for l in shown {
            said += &format!("  {l}\n");
        }
        said.push('\n');
    }
    editor.close(&uri);
    editor.give_back();
    snapshot("completion", &said);
    let _ = std::fs::remove_dir_all(&dir);
}
