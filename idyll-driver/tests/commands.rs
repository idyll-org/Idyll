//! What the command line says to a mistake made on it: a name nothing has,
//! a file that is not there, a repository that cannot be read.

mod common;

use common::write;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// A directory of this test's own, emptied first.
fn scratch(what: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("idyll-cmd-{}-{what}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    std::fs::canonicalize(&dir).unwrap()
}

/// `idyll args`, run in `dir`: whether it succeeded, and what it said.
fn idyll(dir: &Path, args: &[&str]) -> (bool, String) {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_idyll"))
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .args(args)
        .output()
        .expect("the idyll binary runs");
    (out.status.success(), String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr))
}

/// A package called `name` at `dir`, with one test, `adds`.
fn package(dir: &Path, name: &str) {
    write(&dir.join("Idyll.toml"), &format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n"));
    write(&dir.join("src/Main.idl"), "main : () -> () ! Eff\nmain () = writeLine \"ran\"\n\n@test\nadds : () -> ()\nadds () = ()\n");
}

#[test]
fn a_filter_no_test_matches_is_an_error() {
    let app = scratch("filter").join("App");
    package(&app, "App");
    let (ok, said) = idyll(&app, &["test", "nosuch"]);
    assert!(!ok, "{said}");
    assert!(said.contains("error: no test of `App` has `nosuch` in its name"), "{said}");
    assert!(!said.contains("test result: ok"), "{said}");
    let (ok, said) = idyll(&app, &["test", "add", "--exact"]);
    assert!(!ok, "{said}");
    assert!(said.contains("error: no test of `App` is called `add`"), "{said}");
    let (ok, said) = idyll(&app, &["test", "add"]);
    assert!(ok && said.contains("running 1 test\n"), "{said}");

    // having no tests, and asking for none by name, is not a mistake
    write(&app.join("src/Main.idl"), "x : Int\nx = 1\n");
    let (ok, said) = idyll(&app, &["test"]);
    assert!(ok && said.contains("running 0 tests\n"), "{said}");
}

#[test]
fn a_file_or_package_that_is_not_there_is_said_to_be_missing() {
    let dir = scratch("missing");
    for command in [&["run", "nofile.idl"][..], &["build", "nofile.idl"], &["test", "--path", "nofile.idl"]] {
        let (ok, said) = idyll(&dir, command);
        assert!(!ok, "{said}");
        assert_eq!(said, "error: there is no file or directory `nofile.idl`\n", "{command:?}");
    }
    for command in ["run", "build", "test"] {
        let (ok, said) = idyll(&dir, &[command]);
        assert!(!ok, "{said}");
        assert!(said.contains("no Idyll.toml in ") && said.contains("`idyll new NAME` makes a package"), "{said}");
    }
    // under a package, the package is the likelier thing to be after
    let app = dir.join("App");
    package(&app, "App");
    std::fs::create_dir_all(app.join("notes")).unwrap();
    let (ok, said) = idyll(&app.join("notes"), &["run"]);
    assert!(!ok, "{said}");
    assert!(said.contains(&format!("the package around it is {}", app.display())), "{said}");
    // a directory of modules needs no manifest, as ever
    write(&dir.join("loose/Main.idl"), "42\n");
    let (ok, said) = idyll(&dir.join("loose"), &["run"]);
    assert!(ok && said.contains("42"), "{said}");
}

#[test]
fn test_takes_a_workspaces_members_as_build_does() {
    let root = scratch("members").join("shop");
    write(&root.join("Idyll.toml"), "[workspace]\nmembers = [\"a\", \"b\"]\n");
    package(&root.join("a"), "A");
    package(&root.join("b"), "B");
    write(&root.join("b/src/Main.idl"), "@test\nsubtracts : () -> ()\nsubtracts () = ()\n");
    for args in [&["test"][..], &["test", "--workspace"]] {
        let (ok, said) = idyll(&root, args);
        assert!(ok, "{said}");
        assert!(said.contains("test adds ... ok") && said.contains("test subtracts ... ok"), "{args:?}\n{said}");
    }
    let (ok, said) = idyll(&root, &["test", "-p", "B"]);
    assert!(ok && said.contains("test subtracts") && !said.contains("test adds"), "{said}");
    let (ok, said) = idyll(&root, &["test", "--workspace", "--exclude", "B"]);
    assert!(ok && said.contains("test adds") && !said.contains("test subtracts"), "{said}");
    // a filter is met by any of them
    let (ok, said) = idyll(&root, &["test", "subt"]);
    assert!(ok && said.contains("test subtracts") && !said.contains("running 0 tests"), "{said}");
    let (ok, said) = idyll(&root, &["test", "nosuch"]);
    assert!(!ok && said.contains("error: no test of `A`, `B` has `nosuch` in its name"), "{said}");
    // and one failing is the whole failing, the rest run all the same
    write(&root.join("a/src/Main.idl"), "@test\nadds : () -> ()\nadds () = let x = 1 / 0 in ()\n");
    let (ok, said) = idyll(&root, &["test"]);
    assert!(!ok && said.contains("test subtracts ... ok"), "{said}");
}

#[test]
fn a_name_no_package_can_have_is_refused_before_anything_is_made() {
    let dir = scratch("names");
    for args in [&["new", "Std"][..], &["new", "std"], &["new", "App", "--name", "Std"]] {
        let (ok, said) = idyll(&dir, args);
        assert!(!ok, "{said}");
        assert!(said.contains("`Std` is the standard library"), "{args:?}\n{said}");
    }
    let (ok, said) = idyll(&dir, &["new", "9lives"]);
    assert!(!ok, "{said}");
    assert!(said.contains("`9lives` is not a usable package name") && said.contains("`--name`"), "{said}");
    assert!(!said.contains("— `9lives`"), "suggested what was refused: {said}");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "something was made");
    // a manifest that says so is not told to say it again
    let app = dir.join("nine");
    package(&app, "9lives");
    let (ok, said) = idyll(&app, &["build"]);
    assert!(!ok && said.contains("`9lives` is not a package name"), "{said}");
    assert!(!said.contains("it is `9lives`"), "{said}");
    // one that does start as a name does is still put right
    let (_, said) = idyll(&dir, &["new", "App", "--name", "my-app"]);
    assert!(said.contains("`MyApp`"), "{said}");
}

#[test]
fn adding_a_directory_that_is_not_there_says_so() {
    let app = scratch("nodir").join("App");
    package(&app, "App");
    for what in ["../nope", "./nope", "/nowhere/at/all", "~/nope"] {
        let (ok, said) = idyll(&app, &["add", what]);
        assert!(!ok, "{said}");
        assert!(said.contains(&format!("error: there is no directory `{what}`")), "{said}");
        assert!(!said.contains("github"), "{said}");
    }
}

/// A server that answers every request as a git host does one for a
/// repository that is not there, or is not the asker's to see: with
/// `status`, and `headers`. Its address.
fn host(status: &'static str, headers: &'static str) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let _ = stream.read(&mut [0; 4096]);
            let _ = write!(stream, "HTTP/1.1 {status}\r\n{headers}Content-Length: 0\r\nConnection: close\r\n\r\n");
        }
    });
    format!("http://{at}/someone/nope")
}

#[test]
fn a_repository_that_cannot_be_read_is_missing_or_private() {
    let dir = scratch("norepo");
    let app = dir.join("App");
    package(&app, "App");
    for url in [
        // GitHub asks for a password rather than say there is nothing there
        host("401 Unauthorized", "WWW-Authenticate: Basic realm=\"git\"\r\n"),
        host("404 Not Found", ""),
    ] {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_idyll"))
            .current_dir(&app)
            .env("NO_COLOR", "1")
            .env("IDYLL_HOME", dir.join("home"))
            // the server is on this machine, and no helper of the machine's
            // is to answer for it
            .env("no_proxy", "127.0.0.1")
            .env("GIT_CONFIG_GLOBAL", dir.join("none"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(["add", &url])
            .output()
            .expect("the idyll binary runs");
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "{said}");
        assert!(said.contains(&format!("error: the repository {url} does not exist, or is private")), "{said}");
        assert!(!said.contains("Username"), "{said}");
    }
}
