//! **Native code**: a linked program, built by Silo, Idyll's native
//! runtime, into an executable. The program's Cut is handed to `silo build
//! --runtime silo --no-run`, in a directory beside the executable that
//! Silo keeps its objects in, so that a build after a small change reuses
//! most of them. An executable is known by the fingerprint of the package
//! it was made from, written beside it: a build of an unchanged package
//! keeps the one it has.

use crate::artifacts;
use idyllic::pipeline::Output;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Why there is no executable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// There is no `silo` to build it with: Glade can still run it, if
    /// `glade` is found then.
    Unavailable(String),
    /// Building it failed.
    Failed(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::Unavailable(why) | Failure::Failed(why) => f.write_str(why),
        }
    }
}

/// The Cut of a linked program.
pub fn cut(linked: &Output) -> Result<&str, Failure> {
    linked.cut.as_deref().ok_or_else(|| {
        let why = if linked.not_lowered.is_empty() { "the program only declares".to_string() } else { linked.not_lowered.join("; ") };
        Failure::Failed(format!("there is nothing to build: {why}"))
    })
}

/// Whether `exe` was made from the package with `fingerprint`.
pub fn fresh(exe: &Path, fingerprint: u64) -> bool {
    exe.is_file() && std::fs::read_to_string(stamp(exe)).is_ok_and(|s| s.trim() == format!("{fingerprint:016x}"))
}

fn stamp(exe: &Path) -> PathBuf {
    exe.with_extension("fingerprint")
}

/// The fingerprint of a build for `target` (one of
/// [`idyllic::runtime::TARGETS`]) of the package with `fingerprint`: the
/// same package built for another system is another executable, and one
/// built for this system is known by the package's alone.
pub fn keyed(fingerprint: u64, target: Option<&str>) -> u64 {
    let Some(triple) = target else { return fingerprint };
    // FNV-1a, over the package's and the triple's bytes
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in fingerprint.to_le_bytes().into_iter().chain(triple.bytes()) {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// Build `cut` into the executable `exe`, in `<root>/target`, and note that
/// it was made from the package with `fingerprint`.
pub fn compile(cut: &str, root: &Path, exe: &Path, fingerprint: Option<u64>) -> Result<(), Failure> {
    let stem = exe.file_stem().map_or("program".into(), |s| s.to_string_lossy().into_owned());
    compile_for(cut, root, exe, &stem, fingerprint, None)
}

/// [`compile`], for the system `target` names (one of
/// [`idyllic::runtime::TARGETS`]), or this one: `exe` is where what Silo
/// makes of the program `name` goes, an executable or a library of its
/// exports, and `fingerprint` is [`keyed`] by the target already.
pub fn compile_for(cut: &str, root: &Path, exe: &Path, name: &str, fingerprint: Option<u64>, target: Option<&str>) -> Result<(), Failure> {
    compile_guided(cut, root, exe, name, fingerprint, target, None)
}

/// [`compile_for`], guided by the training run's profile `guide`, where
/// there is one (see [`guide`]).
pub fn compile_guided(
    cut: &str,
    root: &Path,
    exe: &Path,
    name: &str,
    fingerprint: Option<u64>,
    target: Option<&str>,
    guide: Option<&Path>,
) -> Result<(), Failure> {
    let work = work_dir(root, exe).map_err(Failure::Failed)?;
    let _ = std::fs::remove_file(stamp(exe));
    let runtime = idyllic::runtime::Runtime::Silo;
    let made = idyllic::runtime::build_guided(cut, runtime, &work, name, target, guide).map_err(|why| {
        if why.contains("so it needs `silo`") { Failure::Unavailable(why) } else { Failure::Failed(why) }
    })?;
    artifacts::copy(root, &made, exe).map_err(Failure::Failed)?;
    if let Some(print) = fingerprint {
        let _ = artifacts::write(root, &stamp(exe), format!("{print:016x}\n"));
    }
    Ok(())
}

/// The directory Silo builds `exe` in, kept between builds: beside it, in
/// `<root>/target`, with no link in it that would lead Silo out of it (see
/// [`crate::artifacts`]).
fn work_dir(root: &Path, exe: &Path) -> Result<PathBuf, String> {
    let work = exe.with_file_name("silo");
    match artifacts::linked_within(root, &work) {
        Some(link) => Err(artifacts::refused(&link)),
        None => Ok(work),
    }
}

/// A training run of `cut`, the program `name` whose executable is `exe`,
/// with `args`: what it did is kept as the profile `to` ([`guide_path`]).
/// Answers the program's status.
pub fn train(cut: &str, root: &Path, exe: &Path, name: &str, to: &Path, args: &[String]) -> Result<i32, String> {
    let work = work_dir(root, exe)?;
    // (beside the profile, Silo says what it is of)
    for file in [to.to_path_buf(), to.with_added_extension("of")] {
        artifacts::clear(root, &file)?;
    }
    idyllic::runtime::train(cut, &work, name, to, args)
}

/// Where `idyll run --train` keeps what a training run of a package did:
/// `target/<profile>/pgo.profdata`, a profile of the LLVM Silo compiles
/// (Silo's `docs/SILO.md`, "Profile-guided builds").
pub fn guide_path(root: &Path, profile: crate::profile::Profile) -> PathBuf {
    artifacts::profile_dir(root, profile).join("pgo.profdata")
}

/// The profile a Silo build of the package at `root` is guided by: the
/// training run's, if there has been one.
pub fn guide(root: &Path, profile: crate::profile::Profile) -> Option<PathBuf> {
    Some(guide_path(root, profile)).filter(|p| p.is_file())
}

/// `fingerprint`, of a build guided by the profile at `guide`: one guided by
/// another profile, or by none, is another executable.
pub fn guided(fingerprint: u64, guide: &Path) -> u64 {
    let bytes = std::fs::read(guide).unwrap_or_default();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in fingerprint.to_le_bytes().into_iter().chain(b"guided".iter().copied()).chain(bytes) {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// Run the executable `exe` with `args`, in the directory `idyll` runs in,
/// answering its exit code.
pub fn run(exe: &Path, args: &[String]) -> Result<i32, String> {
    let whole = std::path::absolute(exe).unwrap_or_else(|_| exe.to_path_buf());
    let status = Command::new(whole).args(args).status().map_err(|e| format!("could not run {}: {e}", exe.display()))?;
    Ok(status.code().unwrap_or(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A build guided by a profile is another executable than one guided by
    /// none, or by another profile: retraining rebuilds it.
    #[test]
    fn a_guided_build_is_known_by_its_profile() {
        let dir = std::env::temp_dir().join(format!("idyll-guided-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.profdata"), dir.join("b.profdata"));
        std::fs::write(&a, b"one run").unwrap();
        std::fs::write(&b, b"another").unwrap();
        assert_ne!(guided(7, &a), 7);
        assert_ne!(guided(7, &a), guided(7, &b));
        assert_eq!(guided(7, &a), guided(7, &a));
        assert_eq!(guide(&dir, crate::profile::Profile::Release), None, "no training run, no guide");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
