//! What the tests of `@extract` share (`tests/low.rs`, `tests/low_*.rs`):
//! the kernels and the program calling them, and the helpers that extract a
//! package, build its C and run it. A test file of a feature of its own,
//! `tests/low_<feature>.rs`, takes them with
//!
//! ```ignore
//! #[path = "low/common.rs"]
//! mod common;
//! use common::*;
//! ```
//!
//! Each test that builds C needs a C compiler (`cc`, or `$CC`); with none, it
//! says so and passes ([`have_cc`]).

#![allow(dead_code)]

use idyllic::pipeline::{self, Options, PackageSource};
use idyllic_diagnostics::OutputStyle;
use std::path::{Path, PathBuf};

pub const OPTS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

pub const KERNELS: &str = include_str!("Kernels.idl");
pub const HOST: &str = include_str!("Host.idl");

pub const LOW: &str = "use Std.Low (Mem, Buffer, index, update, read, write, malloc, alloca, free, pushFrame, popFrame, withFrame)\n\n";

/// Whether there is a C compiler to build the C with.
pub fn have_cc() -> bool {
    let cc = idyllic::extract::c_compiler();
    let there = std::process::Command::new(&cc).arg("--version").output().is_ok_and(|o| o.status.success());
    if !there {
        eprintln!("no C compiler ({cc}) to build extracted C with: skipped");
    }
    there
}

/// A directory of the test's own.
pub fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("idyll-low-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    dir
}

/// A package of one module.
pub fn single(name: &str, src: &str) -> PackageSource {
    PackageSource::single(name, &format!("{name}.idl"), src)
}

/// The C made of `package`, written into `dir` and built.
pub fn extracted(package: &PackageSource, dir: &Path) -> idyllic_extract::Extracted {
    let x = pipeline::extract_package(package, &OPTS).unwrap_or_else(|why| panic!("not extracted:\n{why}"));
    idyllic::extract::write(&package.name, &x, dir).unwrap_or_else(|why| panic!("not written: {why}"));
    x
}

/// Why `src` is not extracted.
pub fn refused(src: &str) -> String {
    match pipeline::extract_package(&single("Refused", src), &OPTS) {
        Ok(x) => panic!("{src}\nwas extracted:\n{}", x.c),
        Err(why) => why,
    }
}

/// A C program of `main`, with the extracted C included, built with
/// `flags` and run: its exit status and what it wrote to stderr.
pub fn run_c(dir: &Path, c_file: &str, main: &str, flags: &[&str]) -> (Option<i32>, String, String) {
    let driver = dir.join(format!("driver-{}.c", flags.len()));
    std::fs::write(&driver, format!("#include \"{c_file}\"\n#include <stdio.h>\nint main(void) {{\n{main}\n  return 0;\n}}\n")).expect("the driver");
    let exe = dir.join(format!("driver-{}", flags.len()));
    let cc = idyllic::extract::c_compiler();
    let built = std::process::Command::new(&cc).args(flags).arg("-o").arg(&exe).arg(&driver).current_dir(dir).output().expect("cc runs");
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let ran = std::process::Command::new(&exe).output().expect("the driver runs");
    (ran.status.code(), String::from_utf8_lossy(&ran.stdout).into_owned(), String::from_utf8_lossy(&ran.stderr).into_owned())
}
