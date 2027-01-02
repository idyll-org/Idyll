//! `idyllic --extract`: the C made of a package's `@extract` functions
//! ([`idyllic_extract`]), written out and built into a library, with the
//! Idyll binding a program calls it through.

use idyllic_extract::Extracted;
use std::path::{Path, PathBuf};

/// The C compiler: `$CC`, or `cc`.
pub fn c_compiler() -> String {
    std::env::var("CC").ok().filter(|c| !c.is_empty()).unwrap_or_else(|| "cc".into())
}

/// What a library called `name` is called on this system.
pub fn library_file(name: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("lib{name}.dylib")
    } else if cfg!(windows) {
        format!("{name}.dll")
    } else {
        format!("lib{name}.so")
    }
}

/// A library the C is built into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Library {
    /// a shared library, which the binding loads: [`library_file`]
    Shared,
    /// a static archive of the compiled C, to be linked into another
    /// program: [`static_file`]
    Static,
    /// a static archive of LLVM bitcode (ThinLTO's), built by clang, for a
    /// link with `-flto` to optimise with the program it is linked into:
    /// [`lto_file`]
    Lto,
}

/// What the static archive of a library called `name` is called on this
/// system.
pub fn static_file(name: &str) -> String {
    if cfg!(windows) { format!("{name}.lib") } else { format!("lib{name}.a") }
}

/// What the archive of its LLVM bitcode is called.
pub fn lto_file(name: &str) -> String {
    if cfg!(windows) { format!("{name}-lto.lib") } else { format!("lib{name}-lto.a") }
}

/// Write what was extracted of `package` into `dir`: the C, its header, the
/// shared library built of it, and the binding. The files written, or why not.
pub fn write(package: &str, x: &Extracted, dir: &Path) -> Result<Vec<PathBuf>, String> {
    write_as(package, x, dir, &[Library::Shared])
}

/// [`write`], with the C built into each of `libraries` (none but the C,
/// the header and the binding, if there are none).
pub fn write_as(package: &str, x: &Extracted, dir: &Path, libraries: &[Library]) -> Result<Vec<PathBuf>, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
    let name = idyllic_extract::library_name(package);
    let c = dir.join(format!("{name}.c"));
    let h = dir.join(format!("{name}.h"));
    let binding = dir.join(format!("{}.idl", binding_module(package)));
    let put = |p: &Path, text: &str| std::fs::write(p, text).map_err(|e| format!("cannot write {}: {e}", p.display()));
    put(&c, &x.c)?;
    put(&h, &x.header)?;
    put(&binding, &idyllic_extract::binding(package, &x.functions))?;
    let mut files = vec![c.clone(), h];
    for library in [Library::Shared, Library::Static, Library::Lto] {
        if !libraries.contains(&library) {
            continue;
        }
        let made = match library {
            Library::Shared => dir.join(library_file(&name)),
            Library::Static => dir.join(static_file(&name)),
            Library::Lto => dir.join(lto_file(&name)),
        };
        match library {
            Library::Shared => build(&c, &made, &["-O2"])?,
            Library::Static => build_archive(&c, &made, &["-O2"])?,
            Library::Lto => build_lto_archive(&c, &made, &["-O2"])?,
        }
        files.push(made);
    }
    files.push(binding);
    Ok(files)
}

/// The module the binding of `package`'s C is: `BuffersC` for `Buffers`
/// (or `buffers`).
pub fn binding_module(package: &str) -> String {
    let name: String = package.split('@').next().unwrap_or(package).chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let mut cs = name.chars();
    let name = match cs.next() {
        Some(c) if c.is_ascii_alphabetic() => c.to_ascii_uppercase().to_string() + cs.as_str(),
        _ => format!("C{name}"),
    };
    format!("{name}C")
}

/// Build the C at `c` into a shared library at `lib`.
pub fn build(c: &Path, lib: &Path, flags: &[&str]) -> Result<(), String> {
    let cc = c_compiler();
    let out = std::process::Command::new(&cc)
        .args(flags)
        .args(["-std=c11", "-shared", "-fPIC", "-o"])
        .arg(lib)
        .arg(c)
        .output()
        .map_err(|e| format!("cannot run {cc}, to build the C: {e}"))?;
    if !out.status.success() {
        return Err(format!("{cc} did not build {}:\n{}", c.display(), String::from_utf8_lossy(&out.stderr)));
    }
    Ok(())
}

/// Whether there is a program `tool` to run (run with nothing, which an
/// archiver answers with its usage, whatever its status).
fn there(tool: &str) -> bool {
    std::process::Command::new(tool).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok()
}

/// Run `tool` with `args`, which must succeed, to make `what`.
fn run(tool: &str, args: &[&std::ffi::OsStr], what: &Path) -> Result<(), String> {
    let out = std::process::Command::new(tool).args(args).output().map_err(|e| format!("cannot run {tool}, to make {}: {e}", what.display()))?;
    if !out.status.success() {
        return Err(format!("{tool} did not make {}:\n{}{}", what.display(), String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)));
    }
    Ok(())
}

/// `$AR`, if it is set.
fn ar_variable() -> Option<String> {
    std::env::var("AR").ok().filter(|a| !a.is_empty())
}

/// The archiver a static archive is made with: `$AR`, or `ar`, or
/// `llvm-ar`.
pub fn archiver() -> Option<String> {
    ar_variable().or_else(|| ["ar", "llvm-ar"].into_iter().find(|a| there(a)).map(String::from))
}

/// The clang LLVM bitcode is made with: `$CC`, if it is clang, or `clang`.
pub fn lto_compiler() -> Option<String> {
    let is_clang = |c: &str| {
        std::process::Command::new(c).arg("--version").output().is_ok_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).contains("clang"))
    };
    [c_compiler().as_str(), "clang"].into_iter().find(|c| is_clang(c)).map(String::from)
}

/// The archiver an archive of LLVM bitcode is made with, which must index
/// the bitcode's names for the linker: `$AR`, or the `llvm-ar` beside the
/// clang, or one on the path, or on macOS `ar`, which reads bitcode through
/// the system's LLVM. (GNU `ar` does not, without LLVM's plugin.)
pub fn lto_archiver() -> Option<String> {
    if let Some(ar) = ar_variable() {
        return Some(ar);
    }
    let beside = lto_compiler().and_then(|clang| {
        let out = std::process::Command::new(clang).arg("-print-prog-name=llvm-ar").output().ok()?;
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    });
    let mac = if cfg!(target_os = "macos") { Some("ar".to_string()) } else { None };
    beside.into_iter().chain([String::from("llvm-ar")]).chain(mac).find(|t| !t.is_empty() && there(t))
}

/// What an object file is called beside the archive it is put into.
fn object_beside(archive: &Path, suffix: &str) -> PathBuf {
    let stem = archive.file_stem().map_or("extracted".into(), |s| s.to_string_lossy().into_owned());
    archive.with_file_name(format!("{stem}{suffix}{}", if cfg!(windows) { ".obj" } else { ".o" }))
}

/// Build the C at `c` into a static archive at `archive`: compiled to an
/// object (position-independent, for a program that is), then archived.
/// Only the functions marked `@extract` are global in it.
pub fn build_archive(c: &Path, archive: &Path, flags: &[&str]) -> Result<(), String> {
    let cc = c_compiler();
    let ar = archiver().ok_or("there is no archiver (`ar`, `llvm-ar`, or `$AR`) to make a static library with")?;
    let object = object_beside(archive, "");
    let pic: &[&str] = if cfg!(windows) { &[] } else { &["-fPIC"] };
    archived(&cc, &ar, c, &object, archive, &[flags, pic].concat())
}

/// Build the C at `c` into an archive of LLVM bitcode at `archive`, with
/// clang's `-flto=thin`: a program linked with it by clang (with `-flto`,
/// and lld or another linker that reads bitcode) optimises the two
/// together, inlining across them.
pub fn build_lto_archive(c: &Path, archive: &Path, flags: &[&str]) -> Result<(), String> {
    let clang = lto_compiler().ok_or("there is no clang (`$CC`, or `clang`) to make LLVM bitcode with")?;
    let ar = lto_archiver().ok_or("there is no `llvm-ar` (or `$AR`) to archive LLVM bitcode with")?;
    let object = object_beside(archive, "");
    let pic: &[&str] = if cfg!(windows) { &[] } else { &["-fPIC"] };
    archived(&clang, &ar, c, &object, archive, &[flags, pic, &["-flto=thin"]].concat())
}

/// `c` compiled by `cc` with `flags` into `object`, and that archived by
/// `ar` alone at `archive`; the object then removed.
fn archived(cc: &str, ar: &str, c: &Path, object: &Path, archive: &Path, flags: &[&str]) -> Result<(), String> {
    let os = |s: &'static str| std::ffi::OsStr::new(s);
    let mut args: Vec<&std::ffi::OsStr> = flags.iter().map(std::ffi::OsStr::new).collect();
    args.extend([os("-std=c11"), os("-c"), os("-o"), object.as_os_str(), c.as_os_str()]);
    run(cc, &args, object)?;
    // (an archive left from before would keep what it had)
    let _ = std::fs::remove_file(archive);
    let made = run(ar, &[os("rcs"), archive.as_os_str(), object.as_os_str()], archive);
    let _ = std::fs::remove_file(object);
    made
}
