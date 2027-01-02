//! How `idyll` hands a program to its runtimes, Glade and Silo: the
//! directory a program runs in, `idyll test` on Silo, and `idyll build
//! --target`.
//!
//! Most of these run `idyll` with fake runtimes (`IDYLL_GLADE`,
//! `IDYLL_SILO`): a shell script that writes down how it was started -- its
//! name and arguments, and the directory it was started in -- and makes what
//! a build would, so that what is checked is what `idyll` asked of each
//! runtime, with neither installed. The one test that needs the real
//! runtimes says so in its name.

#![cfg(unix)]

mod common;

use common::write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// A directory of this test's own, empty.
fn scratch(who: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("idyll-runtime-{}-{who}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

/// A package named `name` in `dir`, whose `src/Main.idl` is `main`.
fn package(dir: &Path, name: &str, main: &str) -> PathBuf {
    let root = dir.join(name.to_lowercase());
    write(&root.join("Idyll.toml"), &format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n"));
    write(&root.join("src/Main.idl"), main);
    root
}

/// The fake runtimes, `glade` and `silo`, in `dir`: one script by two
/// names. Each start of either adds a line to `argv` (its name, then its
/// arguments) and to `cwd` (where it was started), beside it. A `run` of a
/// program of Cut prints `ran`. A `build` makes, where Silo would, under
/// `--target`'s triple if it was given one, an executable that is a
/// program of two tests -- or, for a program that exports functions, a
/// library named as the triple names one -- and the executable writes down
/// how it was started too, to `exe-argv` and `exe-cwd`.
fn fake_runtimes(dir: &Path) -> (PathBuf, PathBuf) {
    let log = dir.display();
    let script = format!(
        r#"#!/bin/sh
echo "$(basename "$0") $*" >> "{log}/argv"
pwd >> "{log}/cwd"
what="$1"
shift
target=""
file=""
while [ $# -gt 0 ]; do
    case "$1" in
        --target) shift; target="$1" ;;
        --) break ;;
        *) file="$1" ;;
    esac
    shift
done
if [ "$what" = run ]; then
    echo ran
    exit 0
fi
case "$file" in
    /*) ;;
    *) echo "error: $file is not named whole" >&2; exit 2 ;;
esac
name=$(basename "$file" .cut)
out="$(dirname "$file")/target/release/native"
[ -n "$target" ] && out="$out/$target"
out="$out/silo"
mkdir -p "$out"
if grep -q '^export ' "$file"; then
    case "$target" in
        *-apple-ios*) made="lib$name.a" ;;
        *-apple-darwin) made="lib$name.dylib" ;;
        *-windows-*) made="$name.dll" ;;
        *) made="lib$name.so" ;;
    esac
    echo "a library for $target" > "$out/$made"
    exit 0
fi
case "$target" in
    *-windows-*) made="$name.exe" ;;
    *) made="$name" ;;
esac
cat > "$out/$made" <<'PROGRAM'
#!/bin/sh
echo "$*" >> "{log}/exe-argv"
pwd >> "{log}/exe-cwd"
case "$1" in
    names) printf 'adds\nbreaks\n' ;;
    0) echo fine ;;
    1) echo 'said this'; echo 'expected 5, got 4' >&2; exit 1 ;;
esac
PROGRAM
chmod +x "$out/$made"
"#
    );
    use std::os::unix::fs::PermissionsExt;
    let made = |name: &str| {
        let path = dir.join(name);
        std::fs::write(&path, &script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    };
    (made("glade"), made("silo"))
}

/// `idyll args`, started in `cwd`, with the fake runtimes in `fake`.
fn idyll(cwd: &Path, fake: &Path, args: &[&str]) -> Output {
    let (glade, silo) = fake_runtimes(fake);
    Command::new(env!("CARGO_BIN_EXE_idyll"))
        .current_dir(cwd)
        .args(args)
        .env("IDYLL_GLADE", glade)
        .env("IDYLL_SILO", silo)
        .env("NO_COLOR", "1")
        .output()
        .expect("the idyll binary runs")
}

/// The lines `idyll` wrote to `stream`, as text.
fn text(stream: &[u8]) -> String {
    String::from_utf8_lossy(stream).replace("\r\n", "\n")
}

/// The lines of the file `name` the fake runtimes (or what they built) wrote
/// in `dir`.
fn logged(dir: &Path, name: &str) -> Vec<String> {
    std::fs::read_to_string(dir.join(name)).unwrap_or_default().lines().map(str::to_string).collect()
}

const HELLO: &str = "main : () -> () ! Eff\nmain u = writeLine \"hello\"\n";

/// A package's tests: two of them, as the fake executable lists them.
const TESTED: &str = "use Std.Test (assertEq)\n\n\
                      @test\nadds : () -> () ! Test\nadds u = assertEq (1 + 2) 3 \"sums\"\n\n\
                      @test\nbreaks : () -> () ! Test\nbreaks u = assertEq (2 * 2) 5 \"doubling\"\n\n\
                      main : () -> () ! Eff\nmain u = writeLine \"not a test\"\n";

/// A program that exports a function to C, as a game's script for Mira does.
const EXPORTS: &str = "@export\ntwice : (n : Int32) -> Int32\ntwice n = n * 2\n\n\
                       main : () -> () ! Eff\nmain u = writeLine \"a library\"\n";

#[test]
fn a_program_runs_where_idyll_was_started() {
    let dir = scratch("cwd");
    let root = package(&dir, "Hello", HELLO);
    let caller = dir.join("elsewhere");
    std::fs::create_dir_all(&caller).unwrap();
    let out = idyll(&caller, &dir, &["run", root.to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(logged(&dir, "cwd"), [caller.display().to_string()]);
    // the Cut, named whole, kept in the package's `target` (where Glade
    // keeps what it compiles it to) and not where it runs
    let argv = logged(&dir, "argv");
    assert_eq!(argv.len(), 1, "{argv:?}");
    let file = PathBuf::from(argv[0].split(' ').next_back().unwrap());
    assert!(file.is_absolute() && file.ends_with("Hello.run.cut"), "{argv:?}");
    assert!(file.starts_with(root.join("target/debug/cut")), "{argv:?}");
    // and nothing a run of the program keeps is left where it ran
    assert_eq!(std::fs::read_dir(&caller).unwrap().count(), 0);
}

#[test]
fn a_program_run_again_unchanged_gives_glade_the_cut_it_kept() {
    let dir = scratch("again");
    let root = package(&dir, "Hello", HELLO);
    let run = || {
        let out = idyll(&root, &dir, &["run"]);
        assert!(out.status.success(), "{}", text(&out.stderr));
        assert_eq!(text(&out.stdout), "ran\n");
    };
    run();
    let argv = logged(&dir, "argv");
    let file = PathBuf::from(argv[0].split(' ').next_back().unwrap());
    let written = std::fs::metadata(&file).unwrap().modified().unwrap();
    run();
    let argv = logged(&dir, "argv");
    assert_eq!(argv.len(), 2, "{argv:?}");
    assert_eq!(argv[0], argv[1], "the same file");
    assert_eq!(std::fs::metadata(&file).unwrap().modified().unwrap(), written, "not written again");
    // a change is lowered again, into the same file
    write(&root.join("src/Main.idl"), &HELLO.replace("main u =", "main v ="));
    run();
    let argv = logged(&dir, "argv");
    assert_eq!(argv[2], argv[0]);
}

#[test]
fn tests_run_where_idyll_was_started() {
    let dir = scratch("test-cwd");
    let root = package(&dir, "Tested", TESTED);
    let out = idyll(&root, &dir, &["test"]);
    // (`ran`, the one test the fake lists, passes)
    assert!(out.status.success(), "{}", text(&out.stderr));
    let cwd = logged(&dir, "cwd");
    assert!(!cwd.is_empty() && cwd.iter().all(|c| *c == root.display().to_string()), "{cwd:?}");
    assert!(logged(&dir, "argv").iter().all(|a| a.starts_with("glade run /")), "Glade");
}

#[test]
fn a_release_test_builds_once_with_silo_and_runs_the_executable() {
    let dir = scratch("test-silo");
    let root = package(&dir, "Tested", TESTED);
    let out = idyll(&root, &dir, &["test", "--release"]);
    assert_eq!(
        text(&out.stdout),
        "running 2 tests\ntest adds ... ok\ntest breaks ... FAILED\n\nfailures:\n\n---- breaks ----\nsaid this\nexpected 5, got 4\n\n\
         test result: FAILED. 1 passed; 1 failed\n",
        "{}",
        text(&out.stderr)
    );
    assert!(!out.status.success());
    // built once, by Silo, and never run by a runtime
    let argv = logged(&dir, "argv");
    assert_eq!(argv.len(), 1, "{argv:?}");
    assert!(argv[0].starts_with("silo build /"), "{argv:?}");
    let exe = root.join("target/release/native/Tested-tests");
    assert!(exe.is_file());
    // the executable, asked for the names, then each test by its number,
    // where `idyll` was started
    let mut ran = logged(&dir, "exe-argv");
    ran.sort();
    assert_eq!(ran, ["0", "1", "names"]);
    assert!(logged(&dir, "exe-cwd").iter().all(|c| *c == root.display().to_string()));
    // and the same tests again are not built again
    let again = idyll(&root, &dir, &["test", "--release"]);
    assert_eq!(text(&again.stdout), text(&out.stdout));
    assert_eq!(logged(&dir, "argv").len(), 1, "built again");
}

#[test]
fn a_release_test_with_no_silo_runs_on_glade_unless_silo_was_asked_for() {
    let dir = scratch("test-fallback");
    let root = package(&dir, "Tested", TESTED);
    let nowhere = Command::new(env!("CARGO_BIN_EXE_idyll"))
        .current_dir(&root)
        .args(["test", "--release"])
        .env("IDYLL_GLADE", fake_runtimes(&dir).0)
        .env("IDYLL_SILO", dir.join("no-silo-here"))
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    let said = text(&nowhere.stderr);
    assert!(said.contains("were not built into native code") && said.contains("running them on Glade"), "{said}");
    let asked = Command::new(env!("CARGO_BIN_EXE_idyll"))
        .current_dir(&root)
        .args(["test", "--release", "--silo"])
        .env("IDYLL_GLADE", fake_runtimes(&dir).0)
        .env("IDYLL_SILO", dir.join("no-silo-here"))
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    let said = text(&asked.stderr);
    assert!(!asked.status.success());
    assert!(!said.contains("running them on Glade") && said.contains("needs `silo`"), "{said}");
}

#[test]
fn a_build_for_a_phone_passes_the_target_and_puts_the_library_under_it() {
    let dir = scratch("android");
    let root = package(&dir, "Dunk", EXPORTS);
    let out = idyll(&root, &dir, &["build", "--release", "--target", "aarch64-linux-android"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let argv = logged(&dir, "argv");
    assert_eq!(argv.len(), 1, "{argv:?}");
    assert!(argv[0].starts_with("silo build --target aarch64-linux-android /"), "{argv:?}");
    let lib = root.join("target/release/aarch64-linux-android/libDunk.so");
    assert_eq!(std::fs::read_to_string(&lib).unwrap(), "a library for aarch64-linux-android\n");
    // where it went, alone on standard output, for a script to take
    assert_eq!(text(&out.stdout), format!("{}\n", lib.display()));
    // unchanged, it is not built again
    let again = idyll(&root, &dir, &["build", "--release", "--target", "aarch64-linux-android"]);
    assert_eq!(text(&again.stdout), text(&out.stdout));
    assert_eq!(logged(&dir, "argv").len(), 1, "built again");
    // for another system, it is
    let ios = idyll(&root, &dir, &["build", "--release", "--target", "aarch64-apple-ios"]);
    assert!(ios.status.success(), "{}", text(&ios.stderr));
    let lib = root.join("target/release/aarch64-apple-ios/libDunk.a");
    assert_eq!(text(&ios.stdout), format!("{}\n", lib.display()));
    assert_eq!(std::fs::read_to_string(&lib).unwrap(), "a library for aarch64-apple-ios\n");
}

#[test]
fn a_build_for_another_system_names_its_executable_as_that_system_does() {
    let dir = scratch("windows");
    let root = package(&dir, "Hello", HELLO);
    let out = idyll(&root, &dir, &["build", "--target", "x86_64-pc-windows-msvc"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    // a target is Silo's, whatever the profile
    let argv = logged(&dir, "argv");
    assert!(argv[0].starts_with("silo build --target x86_64-pc-windows-msvc /"), "{argv:?}");
    let exe = root.join("target/debug/x86_64-pc-windows-msvc/Hello.exe");
    assert!(exe.is_file());
    assert_eq!(text(&out.stdout), format!("{}\n", exe.display()));
}

#[test]
fn a_target_is_refused_where_it_cannot_be_had() {
    let dir = scratch("refused");
    let root = package(&dir, "Hello", HELLO);
    let unknown = idyll(&root, &dir, &["build", "--release", "--target", "armv7-linux-androideabi"]);
    let said = text(&unknown.stderr);
    assert!(!unknown.status.success());
    assert!(said.contains("no target `armv7-linux-androideabi`") && said.contains("`aarch64-apple-ios-sim`"), "{said}");
    let glade = idyll(&root, &dir, &["build", "--glade", "--target", "aarch64-linux-android"]);
    let said = text(&glade.stderr);
    assert!(!glade.status.success());
    assert!(said.contains("Glade runs on this system only"), "{said}");
    let run = idyll(&root, &dir, &["run", "--target", "aarch64-apple-ios"]);
    let said = text(&run.stderr);
    assert!(!run.status.success());
    assert!(said.contains("cannot run on this system"), "{said}");
    // none of which asked anything of a runtime
    assert!(logged(&dir, "argv").is_empty());
}

#[test]
fn a_run_for_this_system_is_a_run() {
    let Some(here) = idyllic::runtime::host_target() else { return };
    let dir = scratch("run-here");
    let root = package(&dir, "Hello", HELLO);
    let out = idyll(&root, &dir, &["run", "--target", here]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(text(&out.stdout).contains("ran"));
}

/// The real runtimes (CI installs them): a program opens a file by a path
/// relative to where `idyll` was started, not to where its Cut was written.
#[test]
fn needs_runtimes_a_program_opens_a_relative_path_where_it_was_started() {
    let dir = scratch("relative");
    let root = package(
        &dir,
        "Reader",
        "main : () -> () ! Eff\nmain u = case readToString \"data/x.txt\" of\n  Ok s -> writeOutput s\n  Err e -> fail e\n",
    );
    write(&root.join("data/x.txt"), "read from here\n");
    for release in [false, true] {
        let mut idyll = Command::new(env!("CARGO_BIN_EXE_idyll"));
        idyll.current_dir(&root).arg("run");
        if release {
            idyll.arg("--release");
        }
        let out = idyll.output().unwrap();
        assert!(out.status.success(), "release {release}: {}", text(&out.stderr));
        assert!(text(&out.stdout).contains("read from here\n"), "release {release}: {}", text(&out.stdout));
    }
}

#[test]
fn an_unchanged_release_run_neither_lowers_nor_builds_again() {
    let dir = scratch("release-again");
    let root = package(&dir, "Hello", HELLO);
    let run = || {
        let out = idyll(&root, &dir, &["run", "--release"]);
        let stderr = text(&out.stderr);
        assert!(out.status.success(), "{stderr}");
        stderr.lines().any(|l| l.trim_start().starts_with("Lowering Hello to Cut"))
    };
    assert!(run(), "lowered");
    assert_eq!(logged(&dir, "argv").len(), 1, "and built");
    // the executable is up to date: no Cut is wanted for it
    std::fs::remove_file(root.join("target/release/cut/Hello.cut")).unwrap();
    assert!(!run(), "not lowered again");
    assert_eq!(logged(&dir, "argv").len(), 1, "nor built");
    assert_eq!(logged(&dir, "exe-argv").len(), 2, "but run");
    // and it is built again from the Cut kept, when the executable goes
    std::fs::remove_file(root.join("target/release/native/Hello")).unwrap();
    assert!(run(), "lowered: the Cut was removed above");
    std::fs::remove_file(root.join("target/release/native/Hello")).unwrap();
    assert!(!run(), "not lowered: it was kept");
    assert_eq!(logged(&dir, "argv").len(), 3, "built twice more");
}

/// A release build of a program that exports to C is a library, and named as
/// the system names one: what links to it looks for that name. (One for
/// another system, `--target`, is: see above.)
#[test]
#[ignore = "known bug: a library built for this system is named as a program, `native/Dunk`"]
fn known_bug_a_release_library_is_named_as_one() {
    let dir = scratch("library");
    let root = package(&dir, "Dunk", EXPORTS);
    let out = idyll(&root, &dir, &["build", "--release"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let lib = root.join("target/release/native").join(format!("{}Dunk{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX));
    assert!(lib.is_file(), "no {}: it says {:?}", lib.display(), text(&out.stdout));
}
