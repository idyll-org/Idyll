//! **Where a build puts what it makes.**
//!
//! Everything a build writes goes under the package's own `target` directory,
//! beside its `Idyll.toml` (or its workspace's), one directory per profile:
//!
//! ```text
//!   <package>/target/release/native/<name>(.exe)   the executable
//!   <package>/target/release/native/<name>-tests   its tests, as Silo runs them
//!   <package>/target/release/<triple>/<file>       a build for another system
//!   <package>/target/debug/cut/<name>.cut          the Cut (`--emit cut`), kept
//!   <package>/target/debug/cut/<name>.run.cut      the Cut a run runs, kept
//!   <package>/target/debug/cut/target/cut/         what Glade compiled that to
//!   <package>/target/debug/incremental/            compiled packages, to reuse
//!   <package>/target/release/...
//! ```
//!
//! One place, so that cleaning is deleting it and ignoring it is one line --
//! which `idyll init` writes (see [`crate::init`]). Nothing in it is a source
//! of truth: every file can be made again from the package.
//!
//! What a build writes, it writes there and nowhere else. A repository can
//! hold a `target` of its own, with links in it, and a build (or the language
//! server, which builds a package as soon as a file of it is opened) must not
//! be a way to write, or delete, what they lead to. So a `target` that is a
//! link, or a directory in it that is, is not written in ([`make_dir`]), and
//! a file is put in place of a link at its path, never through it ([`write`]).

use crate::profile::Profile;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The directory's name, under a package root.
pub const TARGET: &str = "target";

/// `<root>/target/<profile>`.
pub fn profile_dir(root: &Path, profile: Profile) -> PathBuf {
    root.join(TARGET).join(profile.name())
}

/// Where native code and executables go.
pub fn native_dir(root: &Path, profile: Profile) -> PathBuf {
    profile_dir(root, profile).join("native")
}

/// Where package `name`'s executable goes.
pub fn exe_path(root: &Path, profile: Profile, name: &str) -> PathBuf {
    native_dir(root, profile).join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
}

/// Where the executable of package `name`'s tests goes, when Silo runs
/// them -- see [`crate::testing`].
pub fn tests_exe_path(root: &Path, profile: Profile, name: &str) -> PathBuf {
    exe_path(root, profile, &format!("{name}-tests"))
}

/// Where a build for another system, `triple` (one of
/// [`idyllic::runtime::TARGETS`]), goes: `<root>/target/<profile>/<triple>`.
pub fn target_dir(root: &Path, profile: Profile, triple: &str) -> PathBuf {
    profile_dir(root, profile).join(triple)
}

/// Where package `name`'s build for `triple` goes: its executable, or the
/// library of what it exports (`library`), named as that system names one
/// (see [`idyllic::runtime::built_name`]) -- `libName.so` for Android,
/// `libName.a` for iOS.
pub fn built_for_path(root: &Path, profile: Profile, triple: &str, name: &str, library: bool) -> PathBuf {
    target_dir(root, profile, triple).join(idyllic::runtime::built_name(triple, name, library))
}

/// Where package `name`'s Cut goes as text -- `--emit cut`.
pub fn cut_path(root: &Path, profile: Profile, name: &str) -> PathBuf {
    profile_dir(root, profile).join("cut").join(format!("{name}.cut"))
}

/// Where compiled packages are kept for the next build to reuse -- see
/// [`crate::incremental`].
pub fn incremental_dir(root: &Path, profile: Profile) -> PathBuf {
    profile_dir(root, profile).join("incremental")
}

/// The directories from `<root>/target` down to `dir`, which is in it (or is
/// it), the outermost first: none where `dir` is somewhere else.
fn parts(root: &Path, dir: &Path) -> Vec<PathBuf> {
    let target = root.join(TARGET);
    let mut parts: Vec<PathBuf> = dir.ancestors().take_while(|d| d.starts_with(&target)).map(Path::to_path_buf).collect();
    parts.reverse();
    parts
}

fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_symlink())
}

/// The link on the way from `<root>/target` down to `dir`, if there is one:
/// what is under it is not this package's to write or delete.
pub fn linked(root: &Path, dir: &Path) -> Option<PathBuf> {
    parts(root, dir).into_iter().find(|d| is_link(d))
}

/// [`linked`], or a link anywhere under `dir`: what a runtime given `dir` to
/// keep files of its own in could be led out of `target` by.
pub fn linked_within(root: &Path, dir: &Path) -> Option<PathBuf> {
    linked(root, dir).or_else(|| link_under(dir))
}

fn link_under(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir).ok()?.flatten().find_map(|entry| match entry.file_type().ok()? {
        t if t.is_symlink() => Some(entry.path()),
        t if t.is_dir() => link_under(&entry.path()),
        _ => None,
    })
}

/// Why nothing is written through `link`.
pub fn refused(link: &Path) -> String {
    format!("{} is a link, and a build writes only in a `{TARGET}` directory of its own: remove the link", link.display())
}

/// Make the directory `dir`, in `<root>/target`, and those above it up to
/// `target`: each a directory of its own, and never a link to one.
pub fn make_dir(root: &Path, dir: &Path) -> Result<(), String> {
    let parts = parts(root, dir);
    if parts.is_empty() {
        return Err(format!("{} is not in {}", dir.display(), root.join(TARGET).display()));
    }
    for part in parts {
        // (one that is there may be a link, and is looked at either way)
        match std::fs::create_dir(&part) {
            Err(_) if is_link(&part) => return Err(refused(&part)),
            Err(e) if !part.is_dir() => return Err(format!("could not create {}: {e}", part.display())),
            _ => {}
        }
    }
    Ok(())
}

/// Write `contents` to `path`, a file in `<root>/target`, making the
/// directories it needs: whole, and never through a link, neither at `path`
/// nor on the way to it.
pub fn write(root: &Path, path: &Path, contents: impl AsRef<[u8]>) -> Result<(), String> {
    make_dir(root, path.parent().unwrap_or(path))?;
    crate::lock::replace(path, |file| file.write_all(contents.as_ref())).map_err(|e| format!("could not write {}: {e}", path.display()))
}

/// Make way for `path`, a file in `<root>/target` that a runtime is to write:
/// the directories it needs made, and a link at `path` removed.
pub fn clear(root: &Path, path: &Path) -> Result<(), String> {
    make_dir(root, path.parent().unwrap_or(path))?;
    if is_link(path) {
        std::fs::remove_file(path).map_err(|e| format!("could not remove the link {}: {e}", path.display()))?;
    }
    Ok(())
}

/// Copy the executable (or library) `made` to `path`, as [`write`] writes.
pub fn copy(root: &Path, made: &Path, path: &Path) -> Result<(), String> {
    make_dir(root, path.parent().unwrap_or(path))?;
    let copied = |file: &mut std::fs::File| {
        let mut from = std::fs::File::open(made)?;
        std::io::copy(&mut from, file)?;
        file.set_permissions(from.metadata()?.permissions())
    };
    crate::lock::replace(path, copied).map_err(|e| format!("could not write {}: {e}", path.display()))
}
