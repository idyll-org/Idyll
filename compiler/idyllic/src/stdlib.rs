//! The embedded **`Std`** package: Idyll's standard library.
//!
//! `lib/Std/` on disk is the source of truth; its modules are
//! `include_str!`d here, so the compiler always has them, with no file to
//! find. [`compiled`] checks them once, as a package called `Std`, and
//! [`crate::pipeline`] gives it to every package it compiles as an implicit
//! dependency: `use Std.Collections.List (map)` works with no `[dependencies]` line, in
//! a package, a lone file and the REPL alike. What is in scope with no `use`
//! is what its module `Prelude` gives on, and what a program declares shadows
//! that; nothing else of it is until a `use` brings it, so a program's own
//! `Nat` or `map` never clashes with Std's.
//!
//! It is compiled once a process, and kept as bytes (a compiled package is
//! made of `Rc`s, which cannot be shared between threads); each thread
//! reads its own copy back the first time it wants one.

use crate::pipeline::{self, CompiledPackage, Deps, ModuleFile, Options, PackageSource};
use std::cell::OnceCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::OnceLock;

/// What a package calls it, and what it calls itself.
pub const NAME: &str = idyllic_rename::STD;

/// Its modules, by their paths in it (`Collections.List` is the file
/// `src/Collections/List.idl`), the root first.
pub const MODULES: &[(&str, &str)] = &[
    ("", include_str!("../../../lib/Std/src/Lib.idl")),
    ("Bench", include_str!("../../../lib/Std/src/Bench.idl")),
    ("Bool", include_str!("../../../lib/Std/src/Bool.idl")),
    ("Bytes", include_str!("../../../lib/Std/src/Bytes.idl")),
    ("Char", include_str!("../../../lib/Std/src/Char.idl")),
    ("Cmp", include_str!("../../../lib/Std/src/Cmp.idl")),
    ("Collections.Array", include_str!("../../../lib/Std/src/Collections/Array.idl")),
    ("Collections.HashMap", include_str!("../../../lib/Std/src/Collections/HashMap.idl")),
    ("Collections.HashTable", include_str!("../../../lib/Std/src/Collections/HashTable.idl")),
    ("Collections.List", include_str!("../../../lib/Std/src/Collections/List.idl")),
    ("Collections.Map", include_str!("../../../lib/Std/src/Collections/Map.idl")),
    ("Collections.MArray", include_str!("../../../lib/Std/src/Collections/MArray.idl")),
    ("Collections.Sequence", include_str!("../../../lib/Std/src/Collections/Sequence.idl")),
    ("Collections.Set", include_str!("../../../lib/Std/src/Collections/Set.idl")),
    ("Collections.Tree", include_str!("../../../lib/Std/src/Collections/Tree.idl")),
    ("Collections.UnionFind", include_str!("../../../lib/Std/src/Collections/UnionFind.idl")),
    ("Collections.Vec", include_str!("../../../lib/Std/src/Collections/Vec.idl")),
    ("Collections.Vector", include_str!("../../../lib/Std/src/Collections/Vector.idl")),
    ("Compact", include_str!("../../../lib/Std/src/Compact.idl")),
    ("Console", include_str!("../../../lib/Std/src/Console.idl")),
    ("Debug", include_str!("../../../lib/Std/src/Debug.idl")),
    ("Dec", include_str!("../../../lib/Std/src/Dec.idl")),
    ("Display", include_str!("../../../lib/Std/src/Display.idl")),
    ("Eff", include_str!("../../../lib/Std/src/Eff.idl")),
    ("Either", include_str!("../../../lib/Std/src/Either.idl")),
    ("Elab", include_str!("../../../lib/Std/src/Elab.idl")),
    ("Eq", include_str!("../../../lib/Std/src/Eq.idl")),
    ("Exn", include_str!("../../../lib/Std/src/Exn.idl")),
    ("Fs", include_str!("../../../lib/Std/src/Fs.idl")),
    ("Function", include_str!("../../../lib/Std/src/Function.idl")),
    ("Hash", include_str!("../../../lib/Std/src/Hash.idl")),
    ("Http", include_str!("../../../lib/Std/src/Http.idl")),
    ("Json", include_str!("../../../lib/Std/src/Json.idl")),
    ("Log", include_str!("../../../lib/Std/src/Log.idl")),
    ("Macro", include_str!("../../../lib/Std/src/Macro.idl")),
    ("Low", include_str!("../../../lib/Std/src/Low.idl")),
    ("Low.Host", include_str!("../../../lib/Std/src/Low/Host.idl")),
    ("Ffi", include_str!("../../../lib/Std/src/Ffi.idl")),
    ("Maybe", include_str!("../../../lib/Std/src/Maybe.idl")),
    ("Num", include_str!("../../../lib/Std/src/Num.idl")),
    ("Num.BigInt", include_str!("../../../lib/Std/src/Num/BigInt.idl")),
    ("Net", include_str!("../../../lib/Std/src/Net.idl")),
    ("Num.Bits", include_str!("../../../lib/Std/src/Num/Bits.idl")),
    ("Num.Fin", include_str!("../../../lib/Std/src/Num/Fin.idl")),
    ("Num.Float", include_str!("../../../lib/Std/src/Num/Float.idl")),
    ("Num.Int", include_str!("../../../lib/Std/src/Num/Int.idl")),
    ("Num.Nat", include_str!("../../../lib/Std/src/Num/Nat.idl")),
    ("Num.Sized", include_str!("../../../lib/Std/src/Num/Sized.idl")),
    ("Ops", include_str!("../../../lib/Std/src/Ops.idl")),
    ("Ordering", include_str!("../../../lib/Std/src/Ordering.idl")),
    ("Path", include_str!("../../../lib/Std/src/Path.idl")),
    ("Prelude", include_str!("../../../lib/Std/src/Prelude.idl")),
    ("Process", include_str!("../../../lib/Std/src/Process.idl")),
    ("Random", include_str!("../../../lib/Std/src/Random.idl")),
    ("Ref", include_str!("../../../lib/Std/src/Ref.idl")),
    ("Result", include_str!("../../../lib/Std/src/Result.idl")),
    ("Sigma", include_str!("../../../lib/Std/src/Sigma.idl")),
    ("Sort", include_str!("../../../lib/Std/src/Sort.idl")),
    ("St", include_str!("../../../lib/Std/src/St.idl")),
    ("State", include_str!("../../../lib/Std/src/State.idl")),
    ("Stm", include_str!("../../../lib/Std/src/Stm.idl")),
    ("Stream", include_str!("../../../lib/Std/src/Stream.idl")),
    ("String", include_str!("../../../lib/Std/src/String.idl")),
    ("String.Parse", include_str!("../../../lib/Std/src/String/Parse.idl")),
    ("String.Parse.Char", include_str!("../../../lib/Std/src/String/Parse/Char.idl")),
    ("String.Parse.Lexer", include_str!("../../../lib/Std/src/String/Parse/Lexer.idl")),
    ("Test", include_str!("../../../lib/Std/src/Test.idl")),
    ("Test.Fuzz", include_str!("../../../lib/Std/src/Test/Fuzz.idl")),
    ("Test.Property", include_str!("../../../lib/Std/src/Test/Property.idl")),
    ("Terminal", include_str!("../../../lib/Std/src/Terminal.idl")),
    ("Thread", include_str!("../../../lib/Std/src/Thread.idl")),
    ("Time", include_str!("../../../lib/Std/src/Time.idl")),
    ("Tls", include_str!("../../../lib/Std/src/Tls.idl")),
    ("Tuple", include_str!("../../../lib/Std/src/Tuple.idl")),
    ("Void", include_str!("../../../lib/Std/src/Void.idl")),
    ("Yield", include_str!("../../../lib/Std/src/Yield.idl")),
];

/// Whether a package read from `dir` may be called `name`, or why not: only
/// Std is called Std, whose word the checker takes for what a native is.
/// The Std every program has is [`source`]; one read from a directory is
/// not it, whatever it says, but for the one a compiler is made from, in
/// its own repository, built or tested there as the `root` of a build
/// (never what something depends on, which nobody asked for by name).
pub fn named(name: &str, dir: &std::path::Path, root: bool) -> Result<(), String> {
    let ours = || root && dir.join("../../compiler/idyllic/src/stdlib.rs").is_file();
    if name != NAME || ours() {
        return Ok(());
    }
    Err(format!("only the standard library is called `{NAME}`, and every package has it: call this package something else"))
}

/// What Std says of `name`, as the prelude gives it (`showInt`,
/// `Maybe.Just`): the comment above where it is declared.
pub fn doc(name: &str) -> Option<String> {
    static DOCS: OnceLock<HashMap<&str, String>> = OnceLock::new();
    let docs = DOCS.get_or_init(|| {
        let given = MODULES.iter().find(|(m, _)| *m == idyllic_rename::PRELUDE).map_or("", |(_, text)| *text);
        // `@pub use Std.Maybe (Maybe)`: the module, and what is taken from it
        let mut docs = HashMap::new();
        for line in given.split("@pub use ").skip(1) {
            let module = line.split([' ', '\n']).next().unwrap_or("").trim_start_matches("Std.");
            let Some((_, text)) = MODULES.iter().find(|(m, _)| *m == module) else { continue };
            for (declared, doc) in declared(text) {
                docs.entry(declared).or_insert(doc);
            }
        }
        docs
    });
    docs.get(name).cloned()
}

/// Each name `text` declares at its top level, with the comment above it (or
/// above the attributes it has).
fn declared(text: &str) -> Vec<(&str, String)> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let mut words = line.split(' ').map(|w| w.trim_start_matches('(').trim_end_matches(')'));
        let name = match words.next() {
            Some("data" | "record" | "effect") => words.next(),
            Some("trait") => line.split(" (").next().and_then(|head| head.rsplit(' ').next()),
            Some(first) if words.next() == Some(":") => Some(first),
            _ => None,
        };
        let above = (0..i).rev().find(|&k| !lines[k].starts_with('@')).map_or(0, |k| k + 1);
        if let (Some(name), Some(doc)) = (name, pipeline::doc_above(&lines, above)) {
            out.push((name, doc));
        }
    }
    out
}

/// The package to compile: its modules, as files of `lib/Std/src/`.
pub fn source() -> PackageSource {
    let modules = MODULES
        .iter()
        .map(|(path, text)| {
            let file = if path.is_empty() { "Lib".to_string() } else { path.replace('.', "/") };
            ModuleFile {
                path: if path.is_empty() { Vec::new() } else { path.split('.').map(String::from).collect() },
                file: format!("<std>/{file}.idl"),
                text: text.to_string(),
            }
        })
        .collect();
    // (only the platform: it is compiled once for every profile and flag)
    PackageSource { name: NAME.to_string(), version: None, linear: false, modules, cfg: idyllic_parser::Cfg::host().platform(), root: None }
}

/// Std, compiled: once a process, and read back once a thread; or, where
/// [`keep_in`] has said, read from what an earlier run of this binary kept.
///
/// It must compile; one that does not is a bug in the library, and every
/// diagnostic is in the panic.
pub fn compiled() -> Rc<CompiledPackage> {
    static BYTES: OnceLock<Vec<u8>> = OnceLock::new();
    thread_local! {
        static COPY: OnceCell<Rc<CompiledPackage>> = const { OnceCell::new() };
    }
    COPY.with(|copy| {
        copy.get_or_init(|| {
            let bytes = BYTES.get_or_init(|| {
                let kept = KEPT.get();
                if let Some(bytes) = kept.and_then(|file| read(file, binary())) {
                    return bytes;
                }
                let package = compile().unwrap_or_else(|errors| panic!("Std does not compile:\n{errors}"));
                let bytes = postcard::to_allocvec(&package).expect("a compiled package serializes");
                if let Some(file) = kept {
                    write(file, binary(), &bytes);
                }
                bytes
            });
            Rc::new(postcard::from_bytes(bytes).expect("Std reads back as it was written"))
        })
        .clone()
    })
}

/// Where compiled Std is kept between runs, if anywhere: see [`keep_in`].
static KEPT: OnceLock<PathBuf> = OnceLock::new();

/// Keep compiled Std in `dir` between runs, and read it from there: a file
/// for each binary that keeps one, stamped with that binary, so that a
/// rebuilt compiler never reads what another wrote. Checking Std takes
/// seconds, which every run of `idyll` and `idyllic` paid before it did
/// anything else; they say where (`$IDYLL_HOME/cache`). The tests do not,
/// and check it once a process. A file that cannot be read or written is
/// simply compiled over.
pub fn keep_in(dir: &Path) {
    let mut h = std::hash::DefaultHasher::new();
    std::env::current_exe().unwrap_or_default().hash(&mut h);
    let _ = KEPT.set(dir.join(format!("std-{:016x}.ipk", h.finish())));
}

/// Where Idyll keeps what runs and projects share: `$IDYLL_HOME`, or
/// `~/.idyll`.
pub fn home() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var("IDYLL_HOME") {
        return Some(PathBuf::from(dir));
    }
    let base = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).ok()?;
    Some(PathBuf::from(base).join(".idyll"))
}

/// What a kept Std starts with, so that some other file is not taken for one.
const MAGIC: &[u8; 8] = b"IDLSTD\x00\x01";

/// This binary, by version, size and when it was built: what a kept Std was
/// compiled by, Std's sources being in it.
fn binary() -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    env!("CARGO_PKG_VERSION").hash(&mut h);
    if let Ok(meta) = std::env::current_exe().and_then(std::fs::metadata) {
        meta.len().hash(&mut h);
        if let Ok(built) = meta.modified() {
            built.duration_since(std::time::UNIX_EPOCH).unwrap_or_default().hash(&mut h);
        }
    }
    h.finish()
}

/// The compiled Std kept at `file`, if `stamp` kept it and it reads back.
fn read(file: &Path, stamp: u64) -> Option<Vec<u8>> {
    let bytes = std::fs::read(file).ok()?;
    let rest = bytes.strip_prefix(MAGIC)?;
    let (kept, payload) = rest.split_first_chunk::<8>()?;
    if u64::from_le_bytes(*kept) != stamp {
        return None;
    }
    postcard::from_bytes::<CompiledPackage>(payload).ok()?;
    Some(payload.to_vec())
}

fn write(file: &Path, stamp: u64, payload: &[u8]) {
    let mut bytes = Vec::with_capacity(MAGIC.len() + 8 + payload.len());
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&stamp.to_le_bytes());
    bytes.extend_from_slice(payload);
    if file.parent().is_some_and(|dir| std::fs::create_dir_all(dir).is_err()) {
        return;
    }
    // (written aside and renamed into place, so that two runs at once never
    // read half a file)
    let partial = file.with_extension(format!("ipk.{}", std::process::id()));
    if std::fs::write(&partial, &bytes).is_err() || std::fs::rename(&partial, file).is_err() {
        let _ = std::fs::remove_file(&partial);
    }
}

/// Check Std, as a package depending on nothing: what it compiled to, or
/// its diagnostics, rendered.
pub fn compile() -> Result<CompiledPackage, String> {
    let opts = Options { debug: false, style: idyllic_diagnostics::OutputStyle::PLAIN, live: false };
    let out = pipeline::check_package_with(&source(), Deps::default(), &opts, false);
    let has_errors = out.has_errors();
    match out.checked.and_then(|c| c.compiled) {
        Some(package) if !has_errors => Ok(package),
        _ => Err(idyllic_diagnostics::render_map(&out.diagnostics, &out.sources, opts.style)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kept_std_is_read_back_only_by_the_binary_that_kept_it() {
        let dir = std::env::temp_dir().join(format!("idyll-kept-std-{}", std::process::id()));
        let file = dir.join("std.ipk");
        let payload = postcard::to_allocvec(&*compiled()).expect("Std serializes");
        write(&file, 7, &payload);
        assert_eq!(read(&file, 7).as_deref(), Some(&payload[..]), "what was kept is what is read");
        // another binary's, or a rebuilt one's
        assert_eq!(read(&file, 8), None);
        // and a file that is not one, or is cut short, is compiled over
        std::fs::write(&file, b"not Std").expect("writes");
        assert_eq!(read(&file, 7), None);
        write(&file, 7, &payload[..payload.len() / 2]);
        assert_eq!(read(&file, 7), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
