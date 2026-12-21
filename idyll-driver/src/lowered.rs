//! **Lowered programs, kept**: a program's Cut is kept in its `target`,
//! and a build of the same program reads it back instead of lowering it
//! again.
//!
//! Every package of a program is compiled once and read back after (see
//! [`crate::incremental`]), but a program is still linked from them and
//! lowered to Cut whole, and for a big program that took most of the time a
//! run did: lowering `boot/` took far longer than checking any one of its
//! modules again. So the Cut is kept too, beside a **key**: the fingerprint
//! of the package the program is of -- which is of everything it was
//! compiled from, its dependencies and the compiler included -- and what it
//! was lowered for. A build whose key is the same as the kept one's reads
//! the Cut back; any other lowers it, and keeps that.
//!
//! What a program is lowered for:
//!
//! - **to be run** on Glade: its answer marked (see
//!   `idyllic::pipeline::prepare_compiled`), with the type of its expression
//!   and whether what runs is its `main`, which is what the run's output
//!   needs besides. It is kept at `target/<profile>/lowered/<name>.cut`, one
//!   file that each run of it gives Glade, so that Glade also keeps the
//!   bytecode it compiles it to, beside it (under `target/cut/` there),
//!   and a run of an unchanged program builds nothing at all;
//! - **to be built**, by Silo or for `--emit cut`: as it is, kept at
//!   `target/<profile>/lowered/<name>.build.cut`.
//!
//! The key is written after the Cut, with a hash of the Cut's text, which a
//! read checks: two builds at once never leave a key with another build's
//! Cut. A file that cannot be read, or does not match, is lowered over. With
//! `IDYLL_INCREMENTAL=0` nothing is kept or read, and every build lowers.

use crate::artifacts;
use crate::pipeline::BuildOutput;
use crate::profile::Profile;
use idyllic::pipeline::{Options, Output};
use std::hash::Hasher;
use std::path::{Path, PathBuf};

/// What a program is lowered for: see the module docs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Run,
    Build,
}

impl Purpose {
    fn tag(self) -> &'static str {
        match self {
            Purpose::Run => "run",
            Purpose::Build => "build",
        }
    }
}

/// A program's Cut, in a file of its `target`.
#[derive(Clone, Debug)]
pub struct Lowered {
    pub file: PathBuf,
    /// the type of its expression, as a run shows it, if it has one
    pub body_type: Option<String>,
    /// whether what runs is its `main`
    pub ran_main: bool,
    /// whether it was read back from an earlier build rather than lowered
    /// by this one
    pub reused: bool,
}

impl Lowered {
    /// Its Cut.
    pub fn cut(&self) -> Result<String, String> {
        std::fs::read_to_string(&self.file).map_err(|e| format!("could not read {}: {e}", self.file.display()))
    }
}

/// A program lowered for a purpose: see [`kept`].
pub enum Program {
    /// kept in its `target`, by an earlier build or this one
    Kept(Lowered),
    /// lowered now and not kept, since there was nowhere to keep it; or not
    /// lowered, its `cut` `None`: the linked program, as
    /// `idyllic::pipeline::prepare_compiled` or `link_compiled` answered it,
    /// for the caller to run, or to say why not
    Linked(Output),
}

/// The program `out` built, lowered for `purpose`: read back from its
/// `target` if a build of the same program kept it there, or lowered now
/// and kept. `None` where nothing is kept -- a lone file, which has no
/// `target`, or with `IDYLL_INCREMENTAL=0` -- and the caller lowers it as it
/// always did.
pub fn kept(out: &BuildOutput, purpose: Purpose, profile: Profile, opts: &Options) -> Option<Program> {
    let (root, name) = out.package.as_ref()?;
    let fingerprint = out.fingerprint?;
    if !crate::incremental::enabled() {
        return None;
    }
    let file = path(root, profile, name, purpose);
    let key = key(fingerprint, purpose);
    if let Some(found) = read(&file, key) {
        return Some(Program::Kept(found));
    }
    let packages = out.packages();
    let linked = match purpose {
        Purpose::Run => idyllic::pipeline::prepare_compiled(&packages, opts),
        Purpose::Build => idyllic::pipeline::link_compiled(&packages, opts),
    };
    let Some(cut) = linked.cut.as_deref() else { return Some(Program::Linked(linked)) };
    let lowered = Lowered { file, body_type: linked.body_type.clone(), ran_main: linked.ran_main, reused: false };
    if !write(&lowered, cut, key) {
        return Some(Program::Linked(linked));
    }
    Some(Program::Kept(lowered))
}

/// Where the program `name`, in the `target` under `root`, is kept lowered
/// for `purpose`.
pub fn path(root: &Path, profile: Profile, name: &str, purpose: Purpose) -> PathBuf {
    let dir = artifacts::lowered_dir(root, profile);
    match purpose {
        Purpose::Run => dir.join(format!("{name}.cut")),
        Purpose::Build => dir.join(format!("{name}.build.cut")),
    }
}

/// What a program is kept by: its package's fingerprint, and what it was
/// lowered for.
fn key(fingerprint: u64, purpose: Purpose) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    h.write_u64(fingerprint);
    h.write(purpose.tag().as_bytes());
    h.finish()
}

/// The hash of a Cut's text that its key is written with.
fn hash(cut: &str) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    h.write(cut.as_bytes());
    h.finish()
}

/// Where the key of the Cut kept at `file` is written.
fn key_path(file: &Path) -> PathBuf {
    let mut name = file.file_name().unwrap_or_default().to_os_string();
    name.push(".key");
    file.with_file_name(name)
}

/// The key file: the key and the Cut's hash, each in hexadecimal on a line
/// of its own; `main` or `expression`; then `none`, or `type` and on the
/// lines after it the type of the program's expression.
fn key_text(key: u64, hash: u64, lowered: &Lowered) -> String {
    let runs = if lowered.ran_main { "main" } else { "expression" };
    let ty = match &lowered.body_type {
        Some(ty) => format!("type\n{ty}"),
        None => "none".to_string(),
    };
    format!("{key:016x}\n{hash:016x}\n{runs}\n{ty}")
}

/// The program kept at `file` with `key`, if it is there and whole.
fn read(file: &Path, key: u64) -> Option<Lowered> {
    let text = std::fs::read_to_string(key_path(file)).ok()?;
    let mut lines = text.splitn(5, '\n');
    let kept = u64::from_str_radix(lines.next()?, 16).ok()?;
    if kept != key {
        return None;
    }
    let hashed = u64::from_str_radix(lines.next()?, 16).ok()?;
    let ran_main = match lines.next()? {
        "main" => true,
        "expression" => false,
        _ => return None,
    };
    let body_type = match lines.next()? {
        "none" => None,
        "type" => Some(lines.next().unwrap_or("").to_string()),
        _ => return None,
    };
    // (the Cut written with it, and no other build's)
    let cut = std::fs::read_to_string(file).ok()?;
    if hash(&cut) != hashed {
        return None;
    }
    Some(Lowered { file: file.to_path_buf(), body_type, ran_main, reused: true })
}

/// Keep `cut` at `lowered.file`, with `key`: the Cut first, then its key.
/// Best effort, as a build that cannot write its cache has still built:
/// whether the Cut is there to be given to a runtime.
fn write(lowered: &Lowered, cut: &str, key: u64) -> bool {
    let file = &lowered.file;
    if let Some(dir) = file.parent()
        && std::fs::create_dir_all(dir).is_err()
    {
        return false;
    }
    let keys = key_path(file);
    // An unchanged Cut is left as it is, since a runtime may know it already.
    let same = std::fs::read_to_string(file).is_ok_and(|old| old == cut);
    if !same {
        let _ = std::fs::remove_file(&keys);
        if !aside(file, cut) {
            return false;
        }
    }
    aside(&keys, &key_text(key, hash(cut), lowered));
    true
}

/// Write `text` to `path` aside and rename it into place, so that two
/// builds at once never read half a file.
fn aside(path: &Path, text: &str) -> bool {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}", std::process::id()));
    let partial = path.with_file_name(name);
    if std::fs::write(&partial, text).is_err() || std::fs::rename(&partial, path).is_err() {
        let _ = std::fs::remove_file(&partial);
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(who: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("idyll-lowered-{}-{who}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn lowered(file: &Path, body_type: Option<&str>, ran_main: bool) -> Lowered {
        Lowered { file: file.to_path_buf(), body_type: body_type.map(String::from), ran_main, reused: false }
    }

    #[test]
    fn what_is_kept_is_read_back_by_its_key_alone() {
        let dir = scratch("key");
        let file = dir.join("App.cut");
        assert!(write(&lowered(&file, Some("List (Int, String)"), false), "def main() = 1", 7));
        let back = read(&file, 7).expect("read back");
        assert_eq!((back.body_type.as_deref(), back.ran_main, back.reused), (Some("List (Int, String)"), false, true));
        assert!(read(&file, 8).is_none(), "another program's");
        assert!(write(&lowered(&file, None, true), "def main() = 2", 9));
        let back = read(&file, 9).expect("read back");
        assert_eq!((back.body_type, back.ran_main), (None, true));
        assert!(read(&file, 7).is_none(), "the program it replaced");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_key_with_another_cut_is_not_read() {
        let dir = scratch("torn");
        let file = dir.join("App.cut");
        assert!(write(&lowered(&file, None, true), "def main() = 1", 7));
        // as if another build had written its Cut and not yet its key
        std::fs::write(&file, "def main() = 2").unwrap();
        assert!(read(&file, 7).is_none());
        // or a key cut short
        assert!(write(&lowered(&file, None, true), "def main() = 1", 7));
        std::fs::write(key_path(&file), "0000000000000007\n").unwrap();
        assert!(read(&file, 7).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
