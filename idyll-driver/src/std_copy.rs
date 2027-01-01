//! Std's sources as files, in a directory of the user's cache made for
//! them: where going to a definition that Std gives lands.
//!
//! A file there is a module of Std, as the one in the repository it was
//! made from is, and is read as one ([`modules`]): on its own it would be an
//! ordinary program's, which may not declare a `@native`, nor see the
//! modules of Std beside it.

use crate::editor::names::Module;
use std::path::{Path, PathBuf};

/// What each such directory's name starts with; a digest of the sources in
/// it follows.
const NAMED: &str = "std-";

/// The file that `module` of Std (`Std.Num.Int`) is written out to, with its
/// text.
pub fn file(module: &str) -> Option<(PathBuf, String)> {
    let path = module.strip_prefix(idyllic::stdlib::NAME)?;
    let path = if path.is_empty() { path } else { path.strip_prefix('.')? };
    let (_, text) = idyllic::stdlib::MODULES.iter().find(|(p, _)| *p == path)?;
    Some((written(&dir()?, path, text)?, text.to_string()))
}

/// Every module of Std as written out, the root first, if `disk` is the
/// file of one of them.
pub fn modules(disk: &Path) -> Option<Vec<Module>> {
    let dir = dir()?.canonicalize().ok()?;
    let own = disk.strip_prefix(&dir).ok()?;
    if !idyllic::stdlib::MODULES.iter().any(|(path, _)| Path::new(&relative(path)) == own) {
        return None;
    }
    idyllic::stdlib::MODULES
        .iter()
        .map(|(path, text)| {
            let segments = if path.is_empty() { Vec::new() } else { path.split('.').map(String::from).collect() };
            Some(Module { path: segments, disk: written(&dir, path, text)?, text: text.to_string() })
        })
        .collect()
}

/// The directory Std's sources are written out to, if `disk` is in it:
/// the root of the file tree beside one of them.
pub fn root(disk: &Path) -> Option<PathBuf> {
    let dir = dir()?;
    let canonical = dir.canonicalize().ok()?;
    let disk = disk.canonicalize().ok()?;
    disk.starts_with(&canonical).then_some(canonical)
}

/// Whether `disk` is a module of the Std of another `idyll`, written out by
/// it: an editor may still have it open once `idyll` is updated. This one
/// cannot say what is wrong with it.
pub fn of_another(disk: &Path) -> bool {
    let within = || {
        let cache = crate::user_dirs::cache_dir()?.canonicalize().ok()?;
        let first = disk.strip_prefix(cache).ok()?.components().next()?;
        first.as_os_str().to_str()?.starts_with(NAMED).then_some(())
    };
    within().is_some() && modules(disk).is_none()
}

/// The file of the module `path` of Std, under `src/`: `Num/Int.idl`.
fn relative(path: &str) -> String {
    if path.is_empty() { "Lib.idl".to_string() } else { format!("{}.idl", path.replace('.', "/")) }
}

/// The file in `dir` of the module `path`, made to hold `text`.
fn written(dir: &Path, path: &str, text: &str) -> Option<PathBuf> {
    let file = dir.join(relative(path));
    let is_file = std::fs::symlink_metadata(&file).is_ok_and(|m| m.is_file());
    if !is_file || std::fs::read_to_string(&file).ok().as_deref() != Some(text) {
        crate::user_dirs::ensure(file.parent()?).ok()?;
        replace(&file, text).ok()?;
    }
    Some(file)
}

/// Put `text` at `file` by writing it beside it and renaming it over: what
/// was there, a link included, is replaced rather than written through.
fn replace(file: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .and_then(|mut f| f.write_all(text.as_bytes()))
        .and_then(|()| std::fs::rename(&tmp, file));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

/// The directory Std's sources are written out to: one for each set of
/// them, so that a server of another `idyll` never reads this one's.
fn dir() -> Option<PathBuf> {
    let mut hash: u64 = 0xcbf29ce484222325;
    let mut eat = |s: &str| {
        for b in s.bytes() {
            hash ^= b as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
    };
    for (p, t) in idyllic::stdlib::MODULES {
        eat(p);
        eat(t);
    }
    Some(crate::user_dirs::cache_dir()?.join(format!("{NAMED}{hash:016x}")))
}
