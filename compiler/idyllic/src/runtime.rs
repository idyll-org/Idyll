//! Running a program. A program is lowered to Cut (`idyllic-cut`, and
//! `docs/CUT.md` in Glade's repository), and a runtime runs that, each an
//! executable of its own: Glade (`glade`, idyll-org/Glade), on its bytecode,
//! which is what the REPL and a debug build run on; or Silo (`silo`,
//! idyll-org/Silo), as native code, which is what a release build makes.
//!
//! Each is found as [`executable`] says: named by `IDYLL_GLADE` or
//! `IDYLL_SILO`; or by the file idyllup writes beside `idyll`,
//! `idyll.glade` or `idyll.silo`, whose first line is its path; or beside
//! `idyll` itself, where Idyll's install script puts it; or on the path.
//!
//! A runtime writes a program's answer right after what the program printed,
//! so the Cut that is run puts [`ANSWER_MARK`] in front of its answer (see
//! `idyllic_cut::lower::lower_marked`), and what comes after the last mark
//! is the answer.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use idyllic_cut::lower::EXIT_MARK;

/// What a program's answer is written after.
pub const ANSWER_MARK: char = '\u{1e}';

/// Which runtime runs a program.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Runtime {
    /// its bytecode, at once: the REPL's, and a debug build's
    #[default]
    Glade,
    /// native code, built first: a release build's
    Silo,
}

impl Runtime {
    pub fn name(self) -> &'static str {
        match self {
            Runtime::Glade => "glade",
            Runtime::Silo => "silo",
        }
    }
}

/// How a program is run. It runs in the directory `idyll` was started in,
/// as any program its user starts would, so that a path it opens is the
/// path its user named: its Cut is written elsewhere, and given to the
/// runtime whole.
#[derive(Clone, Debug, Default)]
pub struct Running {
    pub runtime: Runtime,
    /// what its `argv` answers
    pub args: Vec<String>,
    /// talking to the real standard streams, as the REPL's and `idyll run`'s
    /// do; otherwise with no input, and what it writes kept (tests)
    pub live: bool,
    /// how long it may run before it is stopped; `None`, as long as it likes
    pub timeout: Option<Duration>,
    /// what the runtime is told besides, before the program's file: Glade's
    /// `--profile-to FILE`, `--sample-every N`, `--sample-hz HZ`
    pub flags: Vec<String>,
}

/// What running a program came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It finished, with this answer written out, if it has one to show.
    Answered(Option<String>),
    /// It ended itself, `exit n`.
    Exited(i32),
    /// An error of its own stopped it (dividing by zero, an index outside
    /// an array), as the runtime said.
    Stopped(String),
    /// It was still running when its time was up.
    TimedOut(Duration),
    /// The runtime could not run it: not a fault of the program's.
    Failed(String),
}

/// A program run: what it came to, and what it wrote to standard output and
/// standard error, if that was kept.
#[derive(Clone, Debug)]
pub struct Ran {
    pub outcome: Outcome,
    pub printed: String,
    pub errors: String,
}

impl Runtime {
    /// What names this runtime's executable in the environment.
    pub fn variable(self) -> &'static str {
        match self {
            Runtime::Glade => "IDYLL_GLADE",
            Runtime::Silo => "IDYLL_SILO",
        }
    }
}

/// The executable that is `runtime`: the one its variable names
/// (`IDYLL_GLADE`, `IDYLL_SILO`); else the one the file beside this `idyll`
/// names, `idyll.glade` or `idyll.silo`, which idyllup writes, its first
/// line a path; else the one beside this `idyll`, where Idyll's install
/// script puts it; else the one on the path.
pub fn executable(runtime: Runtime) -> PathBuf {
    if let Some(named) = std::env::var_os(runtime.variable()).filter(|v| !v.is_empty()) {
        return PathBuf::from(named);
    }
    let name = runtime.name();
    let here = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf));
    if let Some(dir) = &here {
        let linked = std::fs::read_to_string(dir.join(format!("idyll.{name}")))
            .ok()
            .and_then(|text| text.lines().next().map(|l| PathBuf::from(l.trim())))
            .filter(|p| p.is_file());
        if let Some(path) = linked {
            return path;
        }
        let beside = dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        if beside.is_file() {
            return beside;
        }
    }
    PathBuf::from(name)
}

/// Why `runtime` could not be started, `e` having been why.
fn missing(runtime: Runtime, e: std::io::Error) -> String {
    let name = runtime.name();
    let what = match runtime {
        Runtime::Glade => "Idyll runs programs on Glade",
        Runtime::Silo => "Idyll builds release programs with Silo",
    };
    format!(
        "{what}, so it needs `{name}` (Idyll's install script and idyllup install it beside `idyll`; or name one with {}) ({e})",
        runtime.variable()
    )
}

/// A directory of its own for one program, from the root: a program does
/// not run in it, so it is named whole. A runtime keeps what it builds of the
/// Cut (Glade's image, Silo's objects) beside the file it was given, in
/// here, and never in the directory it runs in.
fn scratch() -> std::io::Result<PathBuf> {
    private_dir("idyll-cut")
}

/// A directory under the temporary one, made now for this process alone:
/// `<prefix>-<random>`, never one that was there already (whoever made it),
/// and on Unix open to this user only. The temporary directory is shared by
/// everyone on the machine, so a name anyone could work out, or a directory
/// someone else made first, would let them read or change what is put in it.
pub fn private_dir(prefix: &str) -> std::io::Result<PathBuf> {
    use std::hash::{BuildHasher, RandomState};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let base = absolute(std::env::temp_dir());
    for _ in 0..64 {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        // (`RandomState` is keyed from the system's random source)
        let suffix = RandomState::new().hash_one((std::process::id(), n, now));
        let dir = base.join(format!("{prefix}-{suffix:016x}"));
        let mut make = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut make, 0o700);
        match make.create(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "no new temporary directory could be made"))
}

/// Write `text` to `file`, a file that is not there yet.
fn write_new(file: &Path, text: &str) -> std::io::Result<()> {
    std::fs::OpenOptions::new().write(true).create_new(true).open(file)?.write_all(text.as_bytes())
}

/// `path` from the root, as the directory `idyll` runs in sees it.
fn absolute(path: PathBuf) -> PathBuf {
    std::path::absolute(&path).unwrap_or(path)
}

/// What `runtime` said of the Cut it was given, and, when it could not read
/// it, why that likely is: Cut grows with Idyll, and a runtime older than
/// this Idyll does not know what is new in it (as an effect row's `!` once
/// was).
fn refused(runtime: Runtime, why: &str) -> String {
    let unread = why.lines().any(|l| l.contains(".cut:") && (l.contains("expected ") || l.contains("unknown ")));
    if !unread {
        return why.to_string();
    }
    format!(
        "{why}\nnote: {} could not read the Cut this Idyll wrote, so `{}` is likely older than this Idyll; install it again with Idyll's install script or `idyllup update {}`, or name a newer one with {}",
        if runtime == Runtime::Glade { "Glade" } else { "Silo" },
        executable(runtime).display(),
        runtime.name(),
        runtime.variable()
    )
}

/// Whether a line a runtime writes to standard error is its own account of a
/// build (Silo's `Lowering ..`, `Linking ..`), not the program's.
fn build_line(line: &str) -> bool {
    let t = line.trim_start();
    line.starts_with(' ')
        && ["Lowering ", "Linking ", "Reusing ", "Compiling ", "Finished ", "Building "].iter().any(|w| t.starts_with(w))
}

/// Whether a line a runtime writes to standard error is its account of the
/// profile it sampled (Glade's `profile: 1204 samples of time`, `Profile
/// FILE`), not the program's: what `--profile-to` adds to a run.
fn profile_line(line: &str) -> bool {
    line.starts_with("profile: ") || (line.starts_with(' ') && line.trim_start().starts_with("Profile "))
}

/// What a run that never started came to.
fn failed(why: String) -> Ran {
    Ran { outcome: Outcome::Failed(why), printed: String::new(), errors: String::new() }
}

/// Run a program of Cut, in the directory `idyll` runs in.
pub fn run(cut: &str, how: &Running) -> Ran {
    let dir = match scratch() {
        Ok(dir) => dir,
        Err(e) => return failed(format!("could not make a directory for the program's Cut: {e}")),
    };
    let file = dir.join("program.cut");
    if let Err(e) = write_new(&file, cut) {
        let _ = std::fs::remove_dir_all(&dir);
        return failed(format!("could not write the program's Cut: {e}"));
    }
    let ran = run_file(&file, how);
    let _ = std::fs::remove_dir_all(&dir);
    ran
}

/// [`run`], of a program of Cut already written to `file`, which is left
/// where it is: a runtime keeps what it builds of it beside it (Glade's
/// image, under `target/cut/`), and a later run of the same file reuses that
/// instead of building it again. `file` is named whole, since the program
/// runs in the directory `idyll` runs in.
pub fn run_file(file: &Path, how: &Running) -> Ran {
    let mut cmd = Command::new(executable(how.runtime));
    cmd.arg("run").args(&how.flags).arg(absolute(file.to_path_buf()));
    if !how.args.is_empty() {
        cmd.arg("--").args(&how.args);
    }
    match spawned(cmd, how) {
        Ok(child) => watched(child, how),
        Err(e) => failed(missing(how.runtime, e)),
    }
}

/// Run an executable Silo built of a program of Cut (see [`build`]), as
/// [`run`] runs the program: with `how`'s arguments, in the directory
/// `idyll` runs in, and what it came to told as a runtime's runs are, since
/// an executable says an error of the program's own as `silo run` does.
/// `how.runtime` is not asked.
pub fn run_executable(exe: &Path, how: &Running) -> Ran {
    let mut cmd = Command::new(absolute(exe.to_path_buf()));
    cmd.args(&how.args);
    match spawned(cmd, how) {
        Ok(child) => watched(child, how),
        Err(e) => failed(format!("could not run {}: {e}", exe.display())),
    }
}

/// `cmd` started as `how` runs a program: its input the terminal's or
/// none, and what it writes read here.
fn spawned(mut cmd: Command, how: &Running) -> std::io::Result<std::process::Child> {
    cmd.stdin(if how.live { Stdio::inherit() } else { Stdio::null() });
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    cmd.spawn()
}

/// A program started by [`spawned`], watched to its end: what it printed
/// shown as it comes, when `how` is live, and what it came to.
fn watched(mut child: std::process::Child, how: &Running) -> Ran {
    // what it prints goes on as it comes, live, up to the answer's mark
    let mut stdout = child.stdout.take().expect("piped");
    let live = how.live;
    let out_reader = std::thread::spawn(move || {
        let mut kept = Vec::new();
        let mut buf = [0u8; 4096];
        let mut answering = false;
        let mut held = false;
        let mark = ANSWER_MARK.to_string();
        loop {
            let n = match stdout.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            let chunk = &buf[..n];
            if live && !answering {
                let start = kept.len();
                kept.extend_from_slice(chunk);
                let text = &kept[start..];
                let shown = match text.windows(mark.len()).position(|w| w == mark.as_bytes()) {
                    Some(at) => {
                        answering = true;
                        &text[..at]
                    }
                    None => text,
                };
                // The exit's mark is the runner's, not the program's, and is
                // the last thing written: a U+001F that ends what has come so
                // far is held back until more comes after it.
                let mut shown = shown.to_vec();
                if std::mem::take(&mut held) {
                    shown.insert(0, EXIT_MARK as u8);
                }
                if !answering && shown.last() == Some(&(EXIT_MARK as u8)) {
                    shown.pop();
                    held = true;
                }
                let mut o = std::io::stdout();
                let _ = o.write_all(&shown);
                let _ = o.flush();
            } else {
                kept.extend_from_slice(chunk);
            }
        }
        String::from_utf8_lossy(&kept).into_owned()
    });
    let mut stderr = child.stderr.take().expect("piped");
    let err_reader = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stderr.read_to_string(&mut text);
        text
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {}
            Err(_) => break None,
        }
        if how.timeout.is_some_and(|t| started.elapsed() >= t) {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    let out = out_reader.join().unwrap_or_default();
    let err = err_reader.join().unwrap_or_default();
    // what it wrote, and its answer after the last mark
    let (printed, answer) = match out.rfind(ANSWER_MARK) {
        Some(at) => (out[..at].to_string(), Some(out[at + ANSWER_MARK.len_utf8()..].to_string())),
        None => (out, None),
    };
    // whether the program exited of its own accord, which it marks as the
    // last thing it writes (a U+001F of the program's own, before, is kept)
    let exited = printed.ends_with(EXIT_MARK);
    let printed = match printed.strip_suffix(EXIT_MARK) {
        Some(before) => before.to_string(),
        None => printed,
    };
    // standard error without the runtime's account of a build, or of a
    // profile it sampled, which is said after the program's own
    let sampled: Vec<&str> = err.lines().filter(|l| profile_line(l)).collect();
    let mut lines: Vec<&str> = err.lines().filter(|l| !build_line(l) && !profile_line(l)).collect();
    let outcome = match status {
        None if how.timeout.is_some_and(|t| started.elapsed() >= t) => Outcome::TimedOut(how.timeout.expect("checked")),
        None => Outcome::Failed(format!("{} did not finish", how.runtime.name())),
        Some(s) if s.success() => Outcome::Answered(answer),
        Some(s) if exited => Outcome::Exited(s.code().unwrap_or(-1)),
        Some(s) => {
            let code = s.code().unwrap_or(-1);
            // The runtime's own account of an error is its last line. It
            // says one about the Cut as `error: ` and naming the file; a
            // program's own failure (an abort, a division by zero) it says
            // bare with status 1, as Silo's executables do. A program that
            // exits itself, after saying why or not, marked its
            // exit, and is not here.
            // (the last line that says anything: blank ones after it are
            // the runtime's too, and go with it)
            let at = lines.iter().rposition(|l| !l.trim().is_empty());
            let last = at.map_or("", |i| lines[i]);
            match last.strip_prefix("error: ") {
                Some(why) if why.contains("program.cut") => Outcome::Failed(refused(how.runtime, why)),
                Some(why) if code == 1 => {
                    let why = why.to_string();
                    lines.truncate(at.unwrap_or(0));
                    Outcome::Stopped(why)
                }
                None if code == 1 && at.is_some() => {
                    let why = last.to_string();
                    lines.truncate(at.unwrap_or(0));
                    Outcome::Stopped(why)
                }
                _ => Outcome::Exited(code),
            }
        }
    };
    lines.extend(sampled);
    let mut errors = lines.join("\n");
    if !errors.is_empty() {
        errors.push('\n');
    }
    if live {
        eprint!("{errors}");
        return Ran { outcome, printed: String::new(), errors: String::new() };
    }
    Ran { outcome, printed, errors }
}

/// Build a program of Cut for `runtime` without running it, in `dir`, as
/// `name`: the executable Silo makes, or Glade's bytecode image; or, for a
/// program that exports functions to C (`@export`), the library of them,
/// named as this system names one. What a front end's `build` asks for.
pub fn build(cut: &str, runtime: Runtime, dir: &Path, name: &str) -> Result<PathBuf, String> {
    build_for(cut, runtime, dir, name, None)
}

/// [`build`], for the system `target` names, one of [`TARGETS`]: Silo's
/// executable or library for it, as that system names one ([`built_name`]),
/// where Silo puts a build for another system, under its triple. Only
/// Silo builds for another system. With no target, or this system's, it is
/// [`build`].
pub fn build_for(cut: &str, runtime: Runtime, dir: &Path, name: &str, target: Option<&str>) -> Result<PathBuf, String> {
    build_guided(cut, runtime, dir, name, target, None)
}

/// [`build_for`], guided by the profile `guide` names, where it names one:
/// what Silo's `--profile-use` makes of a training run's profile (see
/// [`train`]). Only Silo is guided by one.
pub fn build_guided(cut: &str, runtime: Runtime, dir: &Path, name: &str, target: Option<&str>, guide: Option<&Path>) -> Result<PathBuf, String> {
    let dir = absolute(dir.to_path_buf());
    let target = target.filter(|t| Some(*t) != host_target());
    if let Some(t) = target {
        if !TARGETS.contains(&t) {
            return Err(unknown_target(t));
        }
        if runtime == Runtime::Glade {
            return Err(format!("Glade runs on this system only: a build for `{t}` is Silo's"));
        }
    }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join(format!("{name}.cut"));
    std::fs::write(&file, cut).map_err(|e| e.to_string())?;
    let mut cmd = Command::new(executable(runtime));
    cmd.arg("build");
    if let Some(t) = target {
        cmd.args(["--target", t]);
    }
    if let Some(profile) = guide.filter(|_| runtime == Runtime::Silo) {
        cmd.arg("--profile-use").arg(absolute(profile.to_path_buf()));
    }
    let out = cmd.arg(&file).current_dir(&dir).output().map_err(|e| missing(runtime, e))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let why: Vec<&str> = err.lines().filter(|l| !build_line(l)).collect();
        return Err(refused(runtime, &why.join("\n")));
    }
    if let Some(t) = target {
        // Silo's own place for a build for another system, as
        // `silo build --target` names it: under the triple, then the runtime
        return Ok(dir.join("target/release/native").join(t).join("silo").join(built_name(t, name, is_library(cut))));
    }
    let library = format!("{}{name}{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX);
    let made = match runtime {
        Runtime::Silo if is_library(cut) => dir.join("target/release/native/silo").join(library),
        Runtime::Glade if is_library(cut) => dir.join("target/release/native").join(library),
        Runtime::Silo => dir.join("target/release/native/silo").join(format!("{name}{}", std::env::consts::EXE_SUFFIX)),
        Runtime::Glade => dir.join(format!("{name}.cut")),
    };
    Ok(made)
}

/// A training run: the program `cut`, as `name`, built by Silo counted (in
/// `dir`, as [`build`] builds it), run with `args` -- in the directory
/// `idyll` runs in, talking to the real standard streams -- and what it did
/// merged into the profile `to`, which a later build is guided by
/// ([`build_guided`]). Answers the program's exit status. What Silo says of
/// the build, on standard error, is said too.
pub fn train(cut: &str, dir: &Path, name: &str, to: &Path, args: &[String]) -> Result<i32, String> {
    let dir = absolute(dir.to_path_buf());
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join(format!("{name}.cut"));
    std::fs::write(&file, cut).map_err(|e| e.to_string())?;
    let runtime = Runtime::Silo;
    let mut cmd = Command::new(executable(runtime));
    cmd.arg("run").arg("--train").arg(absolute(to.to_path_buf())).arg(&file);
    if !args.is_empty() {
        cmd.arg("--").args(args);
    }
    let status = cmd.status().map_err(|e| missing(runtime, e))?;
    Ok(status.code().unwrap_or(1))
}

/// The systems Silo builds for, by their triples (Rust's, which `silo
/// build --target` takes): phones, Android's and iOS's (its simulator's too), as
/// an app carries a program or a library of its exports, and desktops.
pub const TARGETS: &[&str] = &[
    "aarch64-linux-android",
    "x86_64-linux-android",
    "aarch64-apple-ios",
    "aarch64-apple-ios-sim",
    "x86_64-apple-ios",
    "aarch64-unknown-linux-gnu",
    "x86_64-unknown-linux-gnu",
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "aarch64-pc-windows-msvc",
    "x86_64-pc-windows-msvc",
];

/// This system's triple, as [`TARGETS`] names it, if it is one of them.
pub fn host_target() -> Option<&'static str> {
    let triple = match (std::env::consts::ARCH, std::env::consts::OS) {
        ("aarch64", "android") => "aarch64-linux-android",
        ("x86_64", "android") => "x86_64-linux-android",
        ("aarch64", "linux") => "aarch64-unknown-linux-gnu",
        ("x86_64", "linux") => "x86_64-unknown-linux-gnu",
        ("aarch64", "macos") => "aarch64-apple-darwin",
        ("x86_64", "macos") => "x86_64-apple-darwin",
        ("aarch64", "windows") => "aarch64-pc-windows-msvc",
        ("x86_64", "windows") => "x86_64-pc-windows-msvc",
        _ => return None,
    };
    Some(triple)
}

/// Why `target` is not built for: it is not one of [`TARGETS`].
pub fn unknown_target(target: &str) -> String {
    format!("no target `{target}`: Silo builds for {}", TARGETS.iter().map(|t| format!("`{t}`")).collect::<Vec<_>>().join(", "))
}

/// What `target` (one of [`TARGETS`]) calls what Silo builds of a program
/// named `name`: an executable, `.exe` on Windows only; or, for a library of
/// what it exports, a static `lib<name>.a` on iOS, which loads no code from
/// outside an app, and the system's shared library elsewhere -- `.so` on
/// Android and Linux, `.dylib` on macOS, `.dll` on Windows.
pub fn built_name(target: &str, name: &str, library: bool) -> String {
    let windows = target.contains("-windows-");
    match library {
        false if windows => format!("{name}.exe"),
        false => name.to_string(),
        true if windows => format!("{name}.dll"),
        true if target.contains("-apple-ios") => format!("lib{name}.a"),
        true if target.contains("-apple-darwin") => format!("lib{name}.dylib"),
        true => format!("lib{name}.so"),
    }
}

/// Whether a program of Cut exports functions to C, and so is built as a
/// library of them rather than run: as the runtimes tell, by a line of it
/// that starts `export`.
pub fn is_library(cut: &str) -> bool {
    cut.lines().any(|l| l.starts_with("export "))
}

/// What `glade emit what` -- or for `llvm`, `silo emit llvm` -- prints of a
/// program of Cut: a form of it to read, which nothing here parses
/// (`docs/CUT.md`: the printed form is not a contract).
fn emitted(cut: &str, what: &str) -> Result<String, String> {
    let runtime = if what == "llvm" { Runtime::Silo } else { Runtime::Glade };
    let dir = scratch().map_err(|e| e.to_string())?;
    let file = dir.join("program.cut");
    if let Err(e) = write_new(&file, cut) {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(e.to_string());
    }
    let out = Command::new(executable(runtime))
        .args(["emit", what])
        .arg(&file)
        .output()
        .map_err(|e| missing(runtime, e));
    let _ = std::fs::remove_dir_all(&dir);
    let out = out?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        Err(refused(runtime, &err.lines().filter(|l| !build_line(l)).collect::<Vec<_>>().join("\n")))
    }
}

#[cfg(test)]
mod tests {
    use super::{Runtime, TARGETS, build_line, built_name, host_target, private_dir, profile_line, refused, unknown_target};

    /// A program's directory is made for it: a new one each time, never
    /// one that was there, and on Unix this user's alone.
    #[test]
    fn a_programs_directory_is_new_and_its_own() {
        let one = private_dir("idyll-test").unwrap();
        let two = private_dir("idyll-test").unwrap();
        assert_ne!(one, two);
        assert!(one.starts_with(super::absolute(std::env::temp_dir())));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&one).unwrap().permissions().mode() & 0o777, 0o700);
        }
        // named by sixteen random hex digits, not by anything another user
        // could work out beforehand
        let name = one.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.len() == "idyll-test-".len() + 16, "{name}");
        for dir in [one, two] {
            std::fs::remove_dir(dir).unwrap();
        }
    }

    /// What Glade says of a profile it sampled is told from the program's
    /// own errors, whose last line says why a run failed.
    #[test]
    fn a_runtime_account_of_its_profile_is_not_the_program_s() {
        assert!(profile_line("profile: 283 samples of time"));
        assert!(profile_line("     Profile /tmp/app/out.folded"));
        assert!(!profile_line("Profile of a user, printed by the program"));
        assert!(!profile_line("error: index out of bounds"));
        assert!(!build_line("     Profile /tmp/app/out.folded"));
    }

    #[test]
    fn what_is_built_is_named_as_its_system_names_it() {
        assert_eq!(built_name("aarch64-linux-android", "Dunk", true), "libDunk.so");
        assert_eq!(built_name("aarch64-apple-ios", "Dunk", true), "libDunk.a");
        assert_eq!(built_name("aarch64-apple-ios-sim", "Dunk", true), "libDunk.a");
        assert_eq!(built_name("x86_64-apple-ios", "Dunk", true), "libDunk.a");
        assert_eq!(built_name("x86_64-unknown-linux-gnu", "Dunk", true), "libDunk.so");
        assert_eq!(built_name("aarch64-apple-darwin", "Dunk", true), "libDunk.dylib");
        assert_eq!(built_name("x86_64-pc-windows-msvc", "Dunk", true), "Dunk.dll");
        assert_eq!(built_name("x86_64-pc-windows-msvc", "Dunk", false), "Dunk.exe");
        assert_eq!(built_name("aarch64-linux-android", "Dunk", false), "Dunk");
        assert_eq!(built_name("aarch64-apple-ios", "Dunk", false), "Dunk");
    }

    #[test]
    fn this_system_is_one_of_the_targets() {
        if let Some(here) = host_target() {
            assert!(TARGETS.contains(&here), "{here}");
        }
        let said = unknown_target("riscv64-linux-android");
        assert!(said.starts_with("no target `riscv64-linux-android`: Silo builds for `aarch64-linux-android`, "), "{said}");
        assert!(TARGETS.iter().all(|t| said.contains(&format!("`{t}`"))), "{said}");
    }

    #[test]
    fn cut_a_runtime_cannot_read_says_it_may_be_old() {
        let said = refused(Runtime::Glade, "C:\\t\\program.cut:67:77: expected `=`, found `!`");
        assert!(said.starts_with("C:\\t\\program.cut:67:77: expected `=`, found `!`\nnote: Glade "), "{said}");
        assert!(said.contains("idyllup update glade"), "{said}");
    }

    #[test]
    fn any_other_refusal_is_as_the_runtime_said() {
        assert_eq!(refused(Runtime::Silo, "program.cut: `main` is not defined"), "program.cut: `main` is not defined");
        assert_eq!(refused(Runtime::Silo, "linking failed"), "linking failed");
    }
}

/// A program of Cut after the back end's inliner, which runs before it is lowered:
/// small definitions inlined at known calls, a constructor matched where it
/// is made never built, a cocase called where it is made never made.
pub fn inlined(cut: &str) -> Result<String, String> {
    emitted(cut, "inlined")
}

/// The AxCut the back end lowers a program of Cut to, inlined: what Glade's
/// bytecode and Silo's native code are made from, each definition under its
/// name.
pub fn axcut(cut: &str) -> Result<String, String> {
    emitted(cut, "axcut")
}

/// The LLVM IR a Silo build of a program of Cut compiles, for this machine.
pub fn llvm(cut: &str) -> Result<String, String> {
    emitted(cut, "llvm")
}
