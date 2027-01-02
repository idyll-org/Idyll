//! Literate Idyll: a package whose modules are `.lidl` files, Markdown with
//! Idyll in fenced cells, built, checked, set out and read as a tree as a
//! `.idl` package is, with what is said about them where it is in the file.

mod common;

use common::said;
use idyll::{Profile, pipeline};
use idyllic_diagnostics::OutputStyle;
use std::path::PathBuf;

fn scratch(who: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("idyll-literate-{}-{who}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

const MANIFEST: &str = "[package]\nname = \"Notes\"\nversion = \"0.1.0\"\n";

const MAIN: &str = "\
+++
title = \"Collatz\"
+++
# Collatz

How many steps it takes to reach 1, from `n`:

```idyll
use Notes.Halve (halve)

steps : Int -> Int ! Div
steps n
  | n == 1 = 0
  | n % 2 == 0 = 1 + steps (halve n)
  | otherwise = 1 + steps (3 * n + 1)
```

27 is the famous slow one.

```idyll eval id=slow
steps 27
```

```output 9c1e
111 : Int
```

An idea that is not total yet:

```idyll skip
forever n = forever n
```

```idyll
main : () -> () ! {Console, Div}
main u = writeLine \"${steps 27}\"
```
";

const HALVE: &str = "\
Halving, in a module of its own.

```idyll
@pub
halve : Int -> Int
halve n = n / 2
```
";

/// Everything a build said, as a person reads it, with where.
fn rendered(out: &pipeline::BuildOutput) -> String {
    let mut text: String = out.problem.iter().map(|p| format!("{}\n", p.msg)).collect();
    for r in &out.reported {
        text.push_str(&idyllic_diagnostics::render_map(&r.diagnostics, &r.sources, OutputStyle::PLAIN));
    }
    text
}

fn package(who: &str, main: &str) -> PathBuf {
    let dir = scratch(who);
    common::write(&dir.join("Idyll.toml"), MANIFEST);
    common::write(&dir.join("src/Main.lidl"), main);
    common::write(&dir.join("src/Halve.lidl"), HALVE);
    dir
}

#[test]
fn a_literate_package_builds_and_runs() {
    let dir = package("runs", MAIN);
    let out = pipeline::build(&dir, Profile::Debug, &common::OPTS);
    assert!(said(&out).is_empty(), "{}", rendered(&out));
    assert_eq!(common::printed(&out), "111\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_mistake_is_said_where_it_is_in_the_file() {
    let dir = package("mistake", &MAIN.replace("1 + steps (halve n)", "1 + steps (halve nope)"));
    let out = pipeline::build(&dir, Profile::Debug, &common::OPTS);
    let shown = rendered(&out);
    // line 14 of the file, `nope` at column 35
    assert!(shown.contains("name not in scope: nope"), "{shown}");
    assert!(shown.contains("src/Main.lidl:14:35"), "{shown}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn what_is_wrong_with_the_markdown_is_said_too() {
    let main = MAIN.replace("```idyll eval id=slow", "```idyll run id=slow").replace("title = \"Collatz\"", "title = \"Collatz\"\n[dependencies]\nFoo = \"1\"");
    let dir = package("markdown", &main);
    let out = pipeline::build(&dir, Profile::Debug, &common::OPTS);
    let got = said(&out);
    assert!(got.iter().any(|m| m.contains("`run` is not a kind of cell")), "{got:?}");
    assert!(got.iter().any(|m| m.contains("takes its dependencies from the package's Idyll.toml")), "{got:?}");
    assert!(rendered(&out).contains("src/Main.lidl:22:10"), "{}", rendered(&out));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_module_is_one_file_or_the_other() {
    let dir = package("twice", MAIN);
    common::write(&dir.join("src/Halve.idl"), "@pub\nhalve : Int -> Int\nhalve n = n / 2\n");
    let out = pipeline::build(&dir, Profile::Debug, &common::OPTS);
    let got = said(&out);
    assert!(got.len() == 1 && got[0].contains("would both be the module `Halve`"), "{got:?}");
    // and the compiler's own loader says so too
    let loaded = idyllic::pipeline::load_package(&dir);
    assert!(loaded.as_ref().is_err_and(|e| e.contains("would both be the module Halve")), "{:?}", loaded.err());
    std::fs::remove_file(dir.join("src/Halve.idl")).unwrap();
    let loaded = idyllic::pipeline::load_package(&dir).expect("one file each");
    let files: Vec<&str> = loaded.modules.iter().map(|m| m.file.as_str()).collect();
    assert_eq!(files, ["src/Main.lidl", "src/Halve.lidl"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_literate_file_alone_is_a_package_of_one() {
    let dir = scratch("alone");
    let file = dir.join("hello.lidl");
    common::write(&file, "Say hello.\n\n```idyll\nmain : () -> () ! Console\nmain u = writeLine \"hello\"\n```\n");
    let out = pipeline::build(&file, Profile::Debug, &common::OPTS);
    assert!(said(&out).is_empty(), "{}", rendered(&out));
    assert_eq!(common::printed(&out), "hello\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fmt_sets_out_the_code_and_leaves_the_prose() {
    let dir = scratch("fmt");
    let file = dir.join("Notes.lidl");
    let loose = "Some   prose,   kept.\n\n```idyll\nx   =   1\n```\n\n```idyll eval\nx   +   1\n```\n";
    std::fs::write(&file, loose).unwrap();
    let opts = |check| idyll::fmt::Options { paths: vec![dir.clone()], check, stdout: false, style: OutputStyle::PLAIN };
    let outcome = idyll::fmt::run(&opts(true));
    assert_eq!(outcome.unformatted, vec![file.clone()]);
    let outcome = idyll::fmt::run(&opts(false));
    assert_eq!(outcome.changed, vec![file.clone()]);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "Some   prose,   kept.\n\n```idyll\nx = 1\n```\n\n```idyll eval\nx   +   1\n```\n"
    );
    assert!(idyll::fmt::run(&opts(true)).ok(), "set out now");
    // a cell that does not parse is said, where it is in the file
    std::fs::write(&file, "Prose.\n\n```idyll\nx = (\n```\n").unwrap();
    let outcome = idyll::fmt::run(&opts(false));
    assert_eq!(outcome.failed.len(), 1);
    assert!(outcome.failed[0].1.contains("Notes.lidl:4:"), "{}", outcome.failed[0].1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_tree_of_a_literate_file_is_of_its_code_where_it_is() {
    let dir = scratch("tree");
    let file = dir.join("Halve.lidl");
    std::fs::write(&file, HALVE).unwrap();
    let shown = idyll::editor::tree::show(&file, true).unwrap();
    let json: serde_json::Value = serde_json::from_str(&shown).unwrap();
    let declarations = json["declarations"].as_array().unwrap();
    assert_eq!(declarations.len(), 2, "{json}");
    assert_eq!(declarations[0]["name"], "halve");
    let start = declarations[0]["span"][0].as_u64().unwrap() as usize;
    assert!(HALVE[start..].starts_with("@pub\nhalve :"), "{}", &HALVE[start..]);
    let _ = std::fs::remove_dir_all(&dir);
}
