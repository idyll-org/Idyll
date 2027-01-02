//! `idyll build --debug-info`: a package built to be debugged, whose Cut
//! says where each step was written and what the source calls its names
//! (docs/DEBUGGER.md); and a build not to be debugged, before and after,
//! that is the same build it was.

use std::path::{Path, PathBuf};
use std::process::Command;

fn idyll(dir: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_idyll"))
        .current_dir(dir)
        .args(args)
        .env("IDYLL_HOME", dir.join("home"))
        .env("NO_COLOR", "1")
        .output()
        .expect("the idyll binary runs")
}

/// A package of a function and a `main` that calls it, in a directory of
/// this test's own.
fn package() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("idyll-debug-info-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).expect("a scratch directory");
    std::fs::write(dir.join("Idyll.toml"), "[package]\nname = \"App\"\nversion = \"0.1.0\"\n").unwrap();
    std::fs::write(
        dir.join("src/Main.idl"),
        "double : Int -> Int\ndouble x = x + x\n\nmain : () -> () ! Console\nmain u = writeLine (showInt (double 21))\n",
    )
    .unwrap();
    dir
}

fn emitted(dir: &Path, args: &[&str]) -> String {
    let out = idyll(dir, args);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    std::fs::read_to_string(dir.join("target/debug/cut/App.cut")).expect("the Cut is written")
}

#[test]
fn a_build_to_be_debugged_says_where_each_step_was_written() {
    let dir = package();
    let plain = emitted(&dir, &["build", "--emit", "cut"]);
    assert!(!plain.contains("source ") && !plain.contains("@idyll:"), "{plain}");
    let debug = emitted(&dir, &["build", "--debug-info", "--emit", "cut"]);
    let path = dir.join("src/Main.idl").canonicalize().expect("the file is there");
    assert!(debug.contains(&format!("source idyll:App@0.1.0/\"src/Main.idl\" = \"{}\"", path.display())), "{debug}");
    // `double`'s body, `x + x`, at bytes 31 to 36 of the file
    assert!(debug.contains("@idyll:App@0.1.0/\"src/Main.idl\":31-36 prim add("), "{debug}");
    assert!(debug.contains("def idyll:App@0.1.0/double @\"double\" ("), "{debug}");
    // and a build not to be debugged after it is the build it was before
    assert_eq!(emitted(&dir, &["build", "--emit", "cut"]), plain);
    let _ = std::fs::remove_dir_all(&dir);
}
