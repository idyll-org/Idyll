//! **Lowered programs, kept**: the Cut a build lowered a program to, read
//! back by the next build of the same program instead of linked and lowered
//! again.
//!
//! Linking a program's packages and lowering it to Cut is done afresh for
//! every run, and for a large program it takes most of the run's time and
//! memory, even when nothing changed and every package was read back from
//! [`crate::incremental`]'s cache. So the Cut is kept, in the package's
//! `target`, beside what `--emit cut` writes, one file per variant:
//!
//! ```text
//!   target/<profile>/cut/<name>.cut          plain: what Silo builds, `--emit cut`
//!   target/<profile>/cut/<name>.run.cut      marked: what a Glade run runs
//!   target/<profile>/cut/<name>.<..>.stamp   what each was made from, and of
//! ```
//!
//! The stamp holds the **key** -- the program's own package's fingerprint
//! (which covers the compiler, every module of every package the program
//! uses and how they depend on each other: see [`crate::incremental`]), the
//! variant and this file's format -- and what a run shows that the Cut does
//! not say: whether it runs `main`, and the type of its answer. It also holds
//! the Cut's length and hash, so that a file that is not the one the stamp
//! was written for -- cut short, or written over -- is lowered over rather
//! than run.
//!
//! A Glade run is given the kept file itself, and Glade keeps the bytecode
//! it compiles it to beside it (under `cut/target/cut/`, which Glade prunes
//! itself), so a run of an unchanged program compiles nothing either.
//!
//! Only a program that compiled without an error and lowered whole is kept.
//! A key that does not match is never served: the program is lowered again,
//! and what was kept written over. `IDYLL_INCREMENTAL=0` turns this off
//! along with the package cache.

use crate::profile::Profile;
use std::path::{Path, PathBuf};

/// Bumped whenever what a stamp says, or how, changes.
const VERSION: u32 = 1;

/// Which lowering of a program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    /// as Glade runs it, its answer marked
    /// (`idyllic::pipeline::lower_compiled`'s `marked`)
    Run,
    /// as Silo builds it, and `--emit cut` writes it
    Plain,
}

impl Variant {
    fn name(self) -> &'static str {
        match self {
            Variant::Run => "run",
            Variant::Plain => "plain",
        }
    }

    pub fn marked(self) -> bool {
        self == Variant::Run
    }
}

/// A program lowered, with what showing its run needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lowered {
    pub cut: String,
    /// whether what runs is `main ()`
    pub ran_main: bool,
    /// the type of the program's expression, as its answer is shown with
    pub body_type: Option<String>,
}

/// Where one program's lowering of one variant is kept.
pub struct CutCache {
    cut: PathBuf,
    stamp: PathBuf,
    key: u64,
}

impl CutCache {
    /// The place for the program `name`, whose `target` is under `root`,
    /// built from a package with `fingerprint`; none with
    /// `IDYLL_INCREMENTAL=0`.
    pub fn new(root: &Path, profile: Profile, name: &str, fingerprint: u64, variant: Variant) -> Option<CutCache> {
        if !crate::incremental::enabled() {
            return None;
        }
        let cut = path(root, profile, name, variant);
        let stamp = cut.with_extension("cut.stamp");
        Some(CutCache { cut, stamp, key: key(fingerprint, variant) })
    }

    /// Where the Cut is kept.
    pub fn path(&self) -> &Path {
        &self.cut
    }

    /// What was kept, if it was made from just this.
    pub fn load(&self) -> Option<Lowered> {
        let stamp = std::fs::read_to_string(&self.stamp).ok()?;
        let mut lines = stamp.splitn(5, '\n');
        fn field<'a>(lines: &mut impl Iterator<Item = &'a str>, name: &str) -> Option<&'a str> {
            lines.next()?.strip_prefix(name)?.strip_prefix(' ')
        }
        if field(&mut lines, "version")? != VERSION.to_string() || field(&mut lines, "key")? != format!("{:016x}", self.key) {
            return None;
        }
        let hash = field(&mut lines, "cut")?.to_string();
        let ran_main = match field(&mut lines, "main")? {
            "true" => true,
            "false" => false,
            _ => return None,
        };
        // (the rest, whatever it holds)
        let body_type = match lines.next()? {
            "-" => None,
            typed => Some(typed.strip_prefix("type ")?.to_string()),
        };
        let cut = std::fs::read_to_string(&self.cut).ok()?;
        if hash != describe(&cut) {
            return None;
        }
        Some(Lowered { cut, ran_main, body_type })
    }

    /// Keep `lowered`. Best effort: a build that cannot write it has still
    /// built. The Cut goes first and the stamp after it, each written aside
    /// and renamed into place, so that a build reading them at the same time
    /// sees either a whole stamp for a whole Cut or no match. Answers whether
    /// the Cut is in [`CutCache::path`] now.
    pub fn store(&self, lowered: &Lowered) -> bool {
        let typed = lowered.body_type.as_deref().map_or_else(|| "-".to_string(), |t| format!("type {t}"));
        let stamp = format!(
            "version {VERSION}\nkey {:016x}\ncut {}\nmain {}\n{typed}",
            self.key,
            describe(&lowered.cut),
            lowered.ran_main
        );
        // An unchanged Cut is left as it is, since Glade may have compiled
        // it already; otherwise there is no stamp while it is replaced.
        let same = std::fs::read_to_string(&self.cut).is_ok_and(|old| old == lowered.cut);
        if !same {
            let _ = std::fs::remove_file(&self.stamp);
        }
        let written = same || write(&self.cut, &lowered.cut);
        if written {
            write(&self.stamp, &stamp);
        }
        written
    }
}

/// Where the program `name`'s Cut of `variant` goes: the plain one is the
/// file `--emit cut` writes ([`crate::artifacts::cut_path`]).
pub fn path(root: &Path, profile: Profile, name: &str, variant: Variant) -> PathBuf {
    match variant {
        Variant::Plain => crate::artifacts::cut_path(root, profile, name),
        Variant::Run => crate::artifacts::cut_path(root, profile, &format!("{name}.run")),
    }
}

/// The key a program is kept under: see the module docs.
fn key(fingerprint: u64, variant: Variant) -> u64 {
    fnv(fingerprint.to_le_bytes().into_iter().chain(VERSION.to_le_bytes()).chain(variant.name().bytes()))
}

/// The Cut's length and hash, as a stamp says them.
fn describe(cut: &str) -> String {
    format!("{} {:016x}", cut.len(), fnv(cut.bytes()))
}

/// FNV-1a, as [`crate::native::keyed`] hashes.
fn fnv(bytes: impl IntoIterator<Item = u8>) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// `text` written to `path` aside and renamed into place; whether it was.
fn write(path: &Path, text: &str) -> bool {
    if let Some(dir) = path.parent()
        && std::fs::create_dir_all(dir).is_err()
    {
        return false;
    }
    let mut partial = path.as_os_str().to_owned();
    partial.push(format!(".{}", std::process::id()));
    let partial = PathBuf::from(partial);
    if std::fs::write(&partial, text).is_ok() && std::fs::rename(&partial, path).is_ok() {
        return true;
    }
    let _ = std::fs::remove_file(&partial);
    false
}
