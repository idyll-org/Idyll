//! **Incremental compilation**: a package whose inputs have not changed is
//! read back from the last build instead of compiled again.
//!
//! The package is the compilation unit -- its modules are renamed and checked
//! together -- so it is also the unit of reuse. After a package
//! compiles cleanly its [`CompiledPackage`] is written under the `target`
//! directory, beside a **fingerprint** of everything that went into it:
//!
//! - the compiler itself (this binary, by version, size and modification time,
//!   which also covers the prelude embedded in it);
//! - the package's name and every module: its path, its file and its text;
//! - every file it embedded with `includeStr`, by a digest of what was
//!   read: checked when it is read back, rather than hashed in;
//! - what its `@cfg`s are tested against: the platform, profile, backend,
//!   flags and features (`idyllic_parser::Cfg`), so that a build with
//!   another flag compiles it again;
//! - the first unique it may name things with (see below);
//! - its dependencies: the names it calls them, and their fingerprints, in
//!   order.
//!
//! A dependency's fingerprint is part of its dependents', so a change reaches
//! exactly the packages downstream of it and no others: editing `app` in a
//! workspace recompiles `app`, and editing `util` recompiles `util` and what
//! uses it -- but not a member beside it that does not.
//!
//! **Uniques.** Every package in a build names its things with uniques of its
//! own, so that packages linked together never share one (see
//! `pipeline::compile_graph`): each from a slot of [`idyllic::pipeline::PACKAGE_SLOT`]
//! uniques, the slot of its place in the build's order (see [`slot`]). That
//! the slot depends on nothing but the place, and not on how big the packages
//! before it came out, is what lets packages compile at the same time and
//! still be named the same whichever finishes first, and means a package
//! growing moves nobody else.
//!
//! The prelude is not kept here: it is checked with every package, and named
//! the same in each.
//!
//! What is written is only ever a package that compiled without an error, so
//! that a build with errors reports them every time. Its warnings are written
//! with it, with the sources they point into, and a build that reads it back
//! reports them again, as compiling it would have. A file that cannot be
//! read, is from another compiler or does not match is simply compiled over.

use crate::package::Package;
use crate::profile::Profile;
use idyllic::pipeline::CompiledPackage;
use std::hash::Hasher;
use std::path::{Path, PathBuf};

/// The first unique the package at `place` in a build's order names its
/// things with -- see the module docs. The first slot is above the
/// builtins', the prelude's and the standard library's uniques, which are the
/// same in every package.
pub fn slot(place: usize) -> usize {
    (place + 1) * idyllic::pipeline::PACKAGE_SLOT
}

/// What a saved package starts with, so that some other file is not taken for
/// one: with its warnings since the second.
const MAGIC: &[u8; 8] = b"IDLPKG\x00\x02";

/// What a saved part of a package starts with: a part is only saved without
/// a diagnostic, so there are none to keep.
const PART_MAGIC: &[u8; 8] = b"IDLPKG\x00\x01";

/// A package's warnings, and the files they point into.
pub type Warnings = (Vec<idyllic_diagnostics::Diagnostic>, idyllic_span::SourceMap);

/// Where the compiled packages of one build configuration live:
/// `target/<profile>/incremental`.
pub struct Cache {
    /// whose `target` it is in
    root: PathBuf,
    dir: PathBuf,
}

impl Cache {
    /// The cache for builds in `profile` whose `target` is under `root`;
    /// none with `IDYLL_INCREMENTAL=0`, nor where a link on the way to it
    /// (`target` itself, say) leads somewhere else, which is not written in
    /// or cleared out (see [`crate::artifacts`]).
    pub fn new(root: &Path, profile: Profile) -> Option<Cache> {
        if !enabled() {
            return None;
        }
        let dir = crate::artifacts::incremental_dir(root, profile);
        if crate::artifacts::linked(root, &dir).is_some() {
            return None;
        }
        prune(&dir);
        Some(Cache { root: root.to_path_buf(), dir })
    }

    /// The package known as `ident` saved with `fingerprint`, if there is
    /// one, with the warnings compiling it gave.  (Known by who it is,
    /// `Json@1.2.0`, so that two versions of one package in a build keep a
    /// file each.)
    pub fn load(&self, ident: &str, fingerprint: u64) -> Option<(CompiledPackage, Warnings)> {
        let payload = read(&self.dir.join(format!("{}.ipk", file_stem(ident))), MAGIC, fingerprint)?;
        let (package, warnings): (CompiledPackage, Warnings) = postcard::from_bytes(&payload).ok()?;
        unchanged(&package).then_some((package, warnings))
    }

    /// Save `package` under `fingerprint`, with the warnings compiling it
    /// gave (none but warnings: a package with an error is not saved). Best
    /// effort: a build that cannot write its cache has still built.
    pub fn store(&self, ident: &str, package: &CompiledPackage, warnings: &Warnings, fingerprint: u64) {
        debug_assert!(!warnings.0.iter().any(idyllic_diagnostics::Diagnostic::is_error));
        // (the sources only for what points into them)
        let empty = idyllic_span::SourceMap::default();
        let sources = if warnings.0.is_empty() { &empty } else { &warnings.1 };
        let Ok(payload) = postcard::to_stdvec(&(package, &warnings.0, sources)) else {
            return;
        };
        self.write(&self.dir.join(format!("{}.ipk", file_stem(ident))), MAGIC, &payload, fingerprint);
    }

    /// Save `payload` at `path`, a file of this cache, as [`read`] reads it.
    /// It is renamed into place whole, so that two builds at once never read
    /// half a file.
    fn write(&self, path: &Path, magic: &[u8; 8], payload: &[u8], fingerprint: u64) {
        let bytes = [magic.as_slice(), &fingerprint.to_le_bytes(), payload].concat();
        let _ = crate::artifacts::write(&self.root, path, bytes);
    }
}

/// The parts of one package (see `idyllic::parts`) kept beside it, a file
/// each, `<package>.part-<which>.ipk`: what lets a build of a package whose
/// sources changed check only the parts the change reaches.
pub struct Parts<'a> {
    pub cache: &'a Cache,
    /// the package, as [`Cache::load`] knows it
    pub ident: String,
    /// see [`parts_salt`]
    pub salt: u64,
}

impl idyllic::pipeline::PartStore for Parts<'_> {
    fn salt(&self) -> u64 {
        self.salt
    }

    fn load(&self, id: &str, key: u64) -> Option<CompiledPackage> {
        let part: CompiledPackage = postcard::from_bytes(&read(&self.part_file(id), PART_MAGIC, key)?).ok()?;
        unchanged(&part).then_some(part)
    }

    fn store(&self, id: &str, key: u64, part: &CompiledPackage) {
        if let Ok(payload) = postcard::to_stdvec(part) {
            self.cache.write(&self.part_file(id), PART_MAGIC, &payload, key);
        }
    }
}

impl Parts<'_> {
    fn part_file(&self, id: &str) -> PathBuf {
        let mut h = hasher();
        text(&mut h, id);
        self.cache.dir.join(format!("{}.part-{:016x}.ipk", file_stem(&self.ident), h.finish()))
    }
}

/// `ident` as the start of a file name in the cache: as it is, but for
/// anything a name and a version never hold -- a separator above all --
/// so that a file is only ever written in the cache's own directory.
fn file_stem(ident: &str) -> String {
    let safe = ident
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || "@.+-_".contains(c) { c } else { '_' })
        .collect::<String>();
    if safe.starts_with('.') { format!("_{safe}") } else { safe }
}

/// What a package's parts are compiled from besides their own modules: the
/// compiler, where the package starts naming things, its name, and its
/// dependencies' fingerprints.
pub fn parts_salt(package: &Package, deps: &[u64], floor: usize) -> u64 {
    let mut h = hasher();
    h.write_u64(compiler());
    h.write_usize(floor);
    text(&mut h, &package.name);
    // what its `@cfg`s were tested against: other flags, another build
    text(&mut h, &package.cfg.key());
    for (d, name) in deps.iter().zip(&package.dep_names) {
        h.write_u64(*d);
        text(&mut h, name);
    }
    h.finish()
}

/// Remove from `dir` what an earlier build of the compiler wrote: a package
/// from before this binary existed was written by another one, and is never
/// read again -- its fingerprint names that compiler (see [`compiler`]).
/// Without this, the file of a package no build has any more would stay for
/// good. Only files of their own are removed, and `dir` is no link (see
/// [`Cache::new`]). Once per directory per process.
fn prune(dir: &Path) {
    static DONE: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());
    {
        let mut done = DONE.lock().unwrap_or_else(|p| p.into_inner());
        if done.iter().any(|d| d == dir) {
            return;
        }
        done.push(dir.to_path_buf());
    }
    let Some(built) = std::env::current_exe()
        .and_then(std::fs::metadata)
        .and_then(|m| m.modified())
        .ok()
    else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let ours = path.extension().is_some_and(|e| e == "ipk") && entry.file_type().is_ok_and(|t| t.is_file());
        let older = entry
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| t < built);
        if ours && older {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// Whether the files `package` embedded with `includeStr` still read as they
/// did. They are inputs the fingerprint could not have known about: which
/// files a module embeds is only clear once it has been renamed. They are
/// checked here instead, so that editing one is a rebuild, as editing the
/// module itself is.
fn unchanged(package: &CompiledPackage) -> bool {
    idyllic::pipeline::embedded_unchanged(package)
}

/// What was saved at `path`, if it was saved as `magic` says with
/// `fingerprint`.
fn read(path: &Path, magic: &[u8; 8], fingerprint: u64) -> Option<Vec<u8>> {
    let bytes = std::fs::read(path).ok()?;
    let rest = bytes.strip_prefix(magic)?;
    let (saved, payload) = rest.split_first_chunk::<8>()?;
    if u64::from_le_bytes(*saved) != fingerprint {
        return None;
    }
    Some(payload.to_vec())
}

/// Everything compiling `package` depends on -- see the module docs.
pub fn fingerprint(package: &Package, deps: &[u64], floor: usize) -> u64 {
    let mut h = hasher();
    h.write_u64(compiler());
    h.write_usize(floor);
    text(&mut h, &package.name);
    // what its `@cfg`s were tested against: other flags, another build
    text(&mut h, &package.cfg.key());
    h.write_usize(package.modules.len());
    for m in &package.modules {
        h.write_usize(m.path.len());
        for seg in &m.path {
            text(&mut h, seg);
        }
        text(&mut h, &m.name);
        text(&mut h, &m.file);
        text(&mut h, &m.text);
    }
    h.write_usize(deps.len());
    for (d, name) in deps.iter().zip(&package.dep_names) {
        h.write_u64(*d);
        text(&mut h, name);
    }
    h.finish()
}

/// `fingerprint`, a package's, with the files it embedded with `includeStr`
/// and what each read: what its dependents and its executable are keyed by,
/// so that editing such a file is a change to them as it is to the package
/// (whose own cache [`read`] checks the files of). The same `fingerprint`
/// for a package that embeds nothing.
pub fn with_embedded(fingerprint: u64, package: &CompiledPackage) -> u64 {
    if package.embedded.is_empty() {
        return fingerprint;
    }
    let mut h = hasher();
    h.write_u64(fingerprint);
    for (file, digest) in &package.embedded {
        text(&mut h, file);
        h.write_u64(*digest);
    }
    h.finish()
}

/// Whether builds reuse what earlier ones compiled: unless
/// `IDYLL_INCREMENTAL=0`, which is for ruling the cache out when something
/// looks wrong.
pub fn enabled() -> bool {
    std::env::var("IDYLL_INCREMENTAL").map_or(true, |v| v != "0")
}

/// A hasher that answers the same in every process of one binary. Nothing
/// promises that across Rust releases, but the binary is in every
/// fingerprint anyway.
fn hasher() -> std::hash::DefaultHasher {
    std::hash::DefaultHasher::new()
}

/// `s`, with its length, so that two strings cannot run together into one.
fn text(h: &mut impl Hasher, s: &str) {
    h.write_usize(s.len());
    h.write(s.as_bytes());
}

/// This compiler: a rebuilt `idyll` never reads what an older one wrote.
fn compiler() -> u64 {
    static ID: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *ID.get_or_init(|| {
        let mut h = hasher();
        text(&mut h, env!("CARGO_PKG_VERSION"));
        let exe = std::env::current_exe().and_then(std::fs::metadata);
        match exe {
            Ok(meta) => {
                h.write_u64(meta.len());
                let modified = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
                h.write_u128(modified.map_or(0, |d| d.as_nanos()));
            }
            // Nothing to tell one build of the compiler from another: a
            // fingerprint no file will ever match.
            Err(_) => h.write_u128(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_nanos()),
            ),
        }
        h.finish()
    })
}

#[cfg(test)]
mod file_name_tests {
    use super::file_stem;

    #[test]
    fn a_cache_file_is_named_inside_the_cache() {
        assert_eq!(file_stem("Json@1.2.0-rc.1"), "Json@1.2.0-rc.1");
        assert_eq!(file_stem("Main"), "Main");
        for ident in ["App@0.1.0/../../../x", "..", "A@1\\..\\x", "/abs"] {
            let stem = file_stem(ident);
            assert!(!stem.contains(['/', '\\']) && !stem.starts_with('.'), "{ident} -> {stem}");
        }
    }
}
