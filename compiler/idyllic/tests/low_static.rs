//! `idyllic --extract DIR --library static,lto`: the C made of a package's
//! `@extract` functions (docs/LOW.md, step 4) as a static archive, to be
//! linked into another program, and as LLVM bitcode, for that program's
//! link-time optimisation.
//!
//! `tests/low/Kernels.idl`'s C is archived; `nm` must show the marked
//! functions, and nothing else, as the archive's own global names; a C
//! program linked against it, and a Rust one, call them; with
//! `--symbol-prefix`, the names begin with it. The LTO archive is linked by
//! clang with `-flto=thin`. Each test needs a C compiler (`cc`, or `$CC`),
//! an archiver and `nm`; the LTO ones need clang, `llvm-ar` and `llvm-nm`
//! (and lld, but on macOS); with any missing, a test says so and passes.

use idyllic::extract::Library;
use idyllic::pipeline::{self, Options, PackageSource};
use idyllic_diagnostics::OutputStyle;
use idyllic_extract::{Config, Extracted};
use std::path::{Path, PathBuf};
use std::process::Command;

const OPTS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

const KERNELS: &str = include_str!("low/Kernels.idl");

/// The functions `Kernels` marks, by their C names.
const EXPORTED: [&str; 14] = [
    "adler32",
    "adlerOf",
    "afterFree",
    "divided",
    "fnv1a",
    "fnvOf",
    "pastTheEnd",
    "reverse",
    "reversedOf",
    "schedule",
    "scheduleOf",
    "squaresOf",
    "sum",
    "tooBig",
];

/// Whether `tool` runs (with `--version`); if not, the test says so.
fn have(tool: &str) -> bool {
    let there = Command::new(tool).arg("--version").output().is_ok_and(|o| o.status.success());
    if !there {
        eprintln!("no {tool}: skipped");
    }
    there
}

/// A directory of the test's own.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("idyll-low-static-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    dir
}

fn kernels() -> PackageSource {
    PackageSource::single("Kernels", "Kernels.idl", KERNELS)
}

/// The C made of `package`, with `config`, written into `dir` as
/// `libraries`: what was made, and the files written.
fn extracted(package: &PackageSource, config: &Config, dir: &Path, libraries: &[Library]) -> (Extracted, Vec<PathBuf>) {
    let x = pipeline::extract_package_with(package, &OPTS, config).unwrap_or_else(|why| panic!("not extracted:\n{why}"));
    let files = idyllic::extract::write_as(&package.name, &x, dir, libraries).unwrap_or_else(|why| panic!("not written: {why}"));
    (x, files)
}

/// What `tool args..` wrote, which must succeed.
fn output(tool: &str, args: &[&str], dir: &Path) -> String {
    let out = Command::new(tool).args(args).current_dir(dir).output().unwrap_or_else(|e| panic!("{tool} runs: {e}"));
    assert!(out.status.success(), "{tool} {args:?}:\n{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// The names `nm` lists of `archive` (BSD or GNU format lines), as
/// `(kind, name)`, defined ones only, a Mach-O name's `_` taken off.
fn symbols(nm: &str, archive: &Path) -> Vec<(char, String)> {
    let listed = output(nm, &[archive.to_str().expect("a path")], archive.parent().expect("its directory"));
    let mut out = Vec::new();
    for line in listed.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        // `0000000000000000 T sum`, or `         U malloc`
        let [_, kind, name] = words[..] else { continue };
        let kind = kind.chars().next().expect("a kind");
        if kind == 'U' || kind == 'w' || kind == 'v' {
            continue;
        }
        let name = if cfg!(target_os = "macos") { name.strip_prefix('_').unwrap_or(name) } else { name };
        out.push((kind, name.to_string()));
    }
    out
}

/// The archive's global names, sorted.
fn globals(nm: &str, archive: &Path) -> Vec<String> {
    let mut out: Vec<String> = symbols(nm, archive).into_iter().filter(|(k, _)| k.is_ascii_uppercase()).map(|(_, n)| n).collect();
    out.sort();
    out
}

/// A C program of `main`, including `kernels.h`, built by `cc` with `args`
/// after it (the archive, among them), and run: what it printed.
fn run_c(dir: &Path, cc: &str, name: &str, main: &str, args: &[&str]) -> String {
    let driver = dir.join(format!("{name}.c"));
    std::fs::write(&driver, format!("#include \"kernels.h\"\n#include <stdio.h>\n{main}\n")).expect("the driver");
    let exe = dir.join(name);
    let mut all = vec!["-std=c11", "-Wall", "-Werror", "-O2", "-o", exe.to_str().expect("a path"), driver.to_str().expect("a path")];
    all.extend_from_slice(args);
    output(cc, &all, dir);
    output(exe.to_str().expect("a path"), &[], dir)
}

/// A driver calling four of the kernels, named `p` and what each is
/// called, printing what each gives.
fn driver(p: &str) -> String {
    format!(
        "int main(void) {{\n\
           uint32_t words[4] = {{1, 2, 3, 4000000000u}};\n\
           uint8_t bytes[5] = {{97, 98, 99, 100, 101}};\n\
           printf(\"%u %08x %08x \", {p}sum(4, words), {p}fnv1a(3, bytes), {p}adler32(3, bytes));\n\
           {p}reverse(5, bytes);\n\
           printf(\"%.5s %u\\n\", (char *)bytes, {p}divided(7, 2));\n\
           return 0;\n\
         }}"
    )
}

/// What [`driver`] prints: FNV-1a and Adler-32 of "abc" as published.
const DRIVEN: &str = "4000000006 1a47e90b 024d0127 edcba 3\n";

/// The static archive: the marked functions are its only global names,
/// everything they call is local to it; a C program linked against it
/// calls them, and may itself have a function called as the C's own
/// helpers are (`idyll_sumFrom`), which does not clash.
#[test]
fn the_archive_has_only_the_marked_functions() {
    let cc = idyllic::extract::c_compiler();
    if !have(&cc) || !have("nm") {
        return;
    }
    let dir = scratch("static");
    let (x, files) = extracted(&kernels(), &Config::default(), &dir, &[Library::Static]);
    let archive = dir.join(idyllic::extract::static_file("kernels"));
    let names: Vec<&Path> = files.iter().map(|f| f.strip_prefix(&dir).expect("in the directory")).collect();
    assert_eq!(names, [Path::new("kernels.c"), Path::new("kernels.h"), Path::new(&idyllic::extract::static_file("kernels")), Path::new("KernelsC.idl")]);
    // only what was asked for: no shared library, and no object left over
    assert!(!dir.join(idyllic::extract::library_file("kernels")).exists());
    assert!(!dir.join("kernels.o").exists());
    let mut marked: Vec<&str> = x.functions.iter().map(|f| f.c_name.as_str()).collect();
    marked.sort();
    assert_eq!(marked, EXPORTED);
    assert_eq!(globals("nm", &archive), EXPORTED);
    // the helpers are there, but local
    let all = symbols("nm", &archive);
    assert!(all.iter().any(|(k, n)| *k == 't' && n.starts_with("idyll_")), "{all:?}");
    let main = format!("uint32_t idyll_sumFrom(uint32_t x);\nuint32_t idyll_sumFrom(uint32_t x) {{ return x; }}\n{}", driver(""));
    assert_eq!(run_c(&dir, &cc, "driver", &main, &[archive.to_str().expect("a path")]), DRIVEN);
}

/// `--symbol-prefix`: every marked function's C name begins with it, in the
/// C, the header, the archive and the binding, so that a program with a
/// `sum` of its own links the kernels' too.
#[test]
fn a_prefix_begins_every_exported_name() {
    let cc = idyllic::extract::c_compiler();
    if !have(&cc) || !have("nm") {
        return;
    }
    let dir = scratch("prefixed");
    let config = Config { prefix: "kernels_".into() };
    let (x, _) = extracted(&kernels(), &config, &dir, &[Library::Shared, Library::Static]);
    let prefixed: Vec<String> = EXPORTED.iter().map(|n| format!("kernels_{n}")).collect();
    let archive = dir.join(idyllic::extract::static_file("kernels"));
    assert_eq!(globals("nm", &archive), prefixed);
    assert!(x.header.contains("uint32_t kernels_sum(uint32_t len, uint32_t *b);"), "{}", x.header);
    assert!(!x.header.contains(" sum("), "{}", x.header);
    // what the C calls of its own is called as it is in C
    assert!(x.c.contains("kernels_sum("), "{}", x.c);
    let binding = std::fs::read_to_string(dir.join("KernelsC.idl")).expect("the binding");
    assert!(binding.contains("Ffi.function lib \"kernels_sum\""), "{binding}");
    assert!(binding.contains("\nsum : "), "the Idyll names stay: {binding}");
    assert!(dir.join(idyllic::extract::library_file("kernels")).exists());
    let main = format!("uint32_t sum(uint32_t x);\nuint32_t sum(uint32_t x) {{ return x; }}\n{}", driver("kernels_"));
    assert_eq!(run_c(&dir, &cc, "driver", &main, &[archive.to_str().expect("a path")]), DRIVEN);
}

/// A name C cannot link by is refused, saying which: a prefix that is not
/// the start of a C identifier, an exported name the C's own helpers might
/// have (`idyll_..`), a C keyword, and two functions with one C name.
#[test]
fn names_c_cannot_link_by_are_refused() {
    let with = |prefix: &str| Config { prefix: prefix.into() };
    let refused = |package: &PackageSource, config: &Config| match pipeline::extract_package_with(package, &OPTS, config) {
        Ok(x) => panic!("extracted:\n{}", x.header),
        Err(why) => why,
    };
    for bad in ["9k_", "k-", "k.", "é"] {
        let why = refused(&kernels(), &with(bad));
        assert!(why.contains(&format!("the symbol prefix `{bad}` is not the start of a C identifier")), "{why}");
    }
    let why = refused(&kernels(), &with("idyll_"));
    assert!(why.contains("`idyll_sum`, the C name of sum, begins with `idyll_`, which the extracted C keeps for its own names"), "{why}");
    let one = |src: &str| PackageSource::single("Names", "Names.idl", src);
    let why = refused(&one("@extract(idyll_twice)\ntwice : (x : UInt32) -> UInt32\ntwice x = x + x\n"), &Config::default());
    assert!(why.contains("`idyll_twice`, the C name of twice, begins with `idyll_`"), "{why}");
    let why = refused(&one("@extract(int)\ntwice : (x : UInt32) -> UInt32\ntwice x = x + x\n"), &Config::default());
    assert!(why.contains("`int`, the C name of twice, is a keyword of C's"), "{why}");
    let why = refused(
        &one("@extract(twice)\ntwice : (x : UInt32) -> UInt32\ntwice x = x + x\n\n@extract(twice)\ndouble : (x : UInt32) -> UInt32\ndouble x = x * 2\n"),
        &Config::default(),
    );
    assert!(why.contains("twice and double are both `twice` in C"), "{why}");
}

/// The LTO archive: LLVM bitcode (ThinLTO's), whose global names are the
/// marked functions', linked by clang with `-flto=thin` into a C program
/// that calls them.
#[test]
fn the_lto_archive_links_with_clang() {
    let Some(clang) = idyllic::extract::lto_compiler() else {
        eprintln!("no clang: skipped");
        return;
    };
    if !have("llvm-nm") || idyllic::extract::lto_archiver().is_none() {
        eprintln!("no llvm-ar: skipped");
        return;
    }
    // GNU ld cannot read bitcode without LLVM's plugin; lld can
    let lld = if cfg!(target_os = "macos") {
        None
    } else if have("ld.lld") {
        Some("-fuse-ld=lld")
    } else {
        return;
    };
    let dir = scratch("lto");
    let (_, files) = extracted(&kernels(), &Config::default(), &dir, &[Library::Lto]);
    let archive = dir.join(idyllic::extract::lto_file("kernels"));
    assert!(files.contains(&archive), "{files:?}");
    let bytes = std::fs::read(&archive).expect("the archive");
    assert!(bytes.windows(4).any(|w| w == b"BC\xc0\xde"), "the archive holds no LLVM bitcode");
    assert_eq!(globals("llvm-nm", &archive), EXPORTED);
    let mut args = vec!["-flto=thin", archive.to_str().expect("a path")];
    args.extend(lld);
    assert_eq!(run_c(&dir, &clang, "driver", &driver(""), &args), DRIVEN);
}

/// A Rust program links the archive, as a Rust runtime (Silo's) would:
/// `-l static=kernels`, and the kernels declared `extern "C"`.
#[test]
fn a_rust_program_links_the_archive() {
    let cc = idyllic::extract::c_compiler();
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    if !have(&cc) || !have(&rustc) {
        return;
    }
    let dir = scratch("rust");
    extracted(&kernels(), &Config { prefix: "k_".into() }, &dir, &[Library::Static]);
    let main = dir.join("main.rs");
    std::fs::write(
        &main,
        "unsafe extern \"C\" {\n\
           fn k_fnv1a(len: u32, b: *const u8) -> u32;\n\
           fn k_sum(len: u32, b: *const u32) -> u32;\n\
         }\n\
         fn main() {\n\
           let bytes = *b\"abc\";\n\
           let words = [1u32, 2, 3, 4000000000];\n\
           let (f, s) = unsafe { (k_fnv1a(3, bytes.as_ptr()), k_sum(4, words.as_ptr())) };\n\
           println!(\"{f:08x} {s}\");\n\
         }\n",
    )
    .expect("main.rs");
    let exe = dir.join("main");
    let lib_dir = format!("native={}", dir.display());
    output(&rustc, &["--edition", "2024", "-O", "-L", &lib_dir, "-l", "static=kernels", "-o", exe.to_str().expect("a path"), main.to_str().expect("a path")], &dir);
    assert_eq!(output(exe.to_str().expect("a path"), &[], &dir), "1a47e90b 4000000006\n");
}

/// The command: `--library` and `--symbol-prefix`, as the tests above have
/// them through the library.
#[test]
fn the_command_makes_archives() {
    let cc = idyllic::extract::c_compiler();
    if !have(&cc) || !have("nm") {
        return;
    }
    let dir = scratch("command");
    let source = dir.join("Kernels.idl");
    std::fs::write(&source, KERNELS).expect("the source");
    let out = dir.join("out");
    let made = output(
        env!("CARGO_BIN_EXE_idyllic"),
        &["--extract", out.to_str().expect("a path"), "--library", "shared,static", "--symbol-prefix", "k_", source.to_str().expect("a path")],
        &dir,
    );
    let listed: Vec<&str> = made.lines().collect();
    assert_eq!(listed.len(), 5, "{made}");
    let archive = out.join(idyllic::extract::static_file("kernels"));
    assert!(out.join(idyllic::extract::library_file("kernels")).exists(), "{made}");
    assert_eq!(globals("nm", &archive), EXPORTED.iter().map(|n| format!("k_{n}")).collect::<Vec<_>>());
    // `--library` needs `--extract`
    let wrong = Command::new(env!("CARGO_BIN_EXE_idyllic")).args(["--library", "static", source.to_str().expect("a path")]).output().expect("it runs");
    assert!(!wrong.status.success());
}
