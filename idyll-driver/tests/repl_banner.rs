//! `idyll`, and `idyll repl`, start with the banner: the logo, the name and
//! version, and the commands to start with.

use std::io::Write;
use std::process::{Command, Stdio};

/// What `idyll` with `args` prints before it reads `:q` and leaves.
fn started(args: &[&str]) -> String {
    // a home of its own, so that the `:q` typed is not in the user's history
    let home = std::env::temp_dir().join(format!("idyll-repl-banner-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).expect("a scratch home");
    let mut child = Command::new(env!("CARGO_BIN_EXE_idyll"))
        .args(args)
        .env("NO_COLOR", "1")
        .env("HOME", &home)
        .env("XDG_DATA_HOME", home.join("data"))
        .env("APPDATA", home.join("data"))
        .env("IDYLL_HOME", home.join("idyll"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("idyll starts");
    child.stdin.take().expect("its stdin").write_all(b":q\n").expect("`:q` is written");
    let out = child.wait_with_output().expect("idyll ends");
    let _ = std::fs::remove_dir_all(&home);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).expect("UTF-8")
}

#[test]
fn bare_idyll_starts_with_the_banner() {
    let shown = started(&[]);
    assert!(shown.contains("Welcome to the Idyll interactive environment!"), "{shown}");
    assert!(shown.contains(env!("CARGO_PKG_VERSION")), "{shown}");
    assert!(shown.contains(":help"), "{shown}");
    assert!(!shown.to_lowercase().contains("meadow"), "{shown}");
}
