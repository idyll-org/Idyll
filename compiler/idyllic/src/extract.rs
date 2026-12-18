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

/// Write what was extracted of `package` into `dir`: the C, its header, the
/// library built of it, and the binding. The files written, or why not.
pub fn write(package: &str, x: &Extracted, dir: &Path) -> Result<Vec<PathBuf>, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
    let name = idyllic_extract::library_name(package);
    let c = dir.join(format!("{name}.c"));
    let h = dir.join(format!("{name}.h"));
    let binding = dir.join(format!("{}.idl", binding_module(package)));
    let put = |p: &Path, text: &str| std::fs::write(p, text).map_err(|e| format!("cannot write {}: {e}", p.display()));
    put(&c, &x.c)?;
    put(&h, &x.header)?;
    put(&binding, &idyllic_extract::binding(package, &x.functions))?;
    let lib = dir.join(library_file(&name));
    build(&c, &lib, &["-O2"])?;
    Ok(vec![c, h, lib, binding])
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
