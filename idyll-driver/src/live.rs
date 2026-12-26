//! The package a REPL is started inside (`idyll repl`): found from a
//! directory, read with its dependencies compiled, as a build would compile
//! them, and watched, so that the REPL can read it again when one of its
//! files changes and carry on with what was typed into it.
//!
//! What an entry means inside a package -- compiled against it, every name
//! of it in scope as in its root module -- is the compiler's
//! ([`idyllic::pipeline::Session::in_package`]).

use crate::Profile;
use idyllic::pipeline::{Loaded, Options, Output};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

/// A package read for the REPL, and what its files were when it was read.
pub struct Live {
    /// the package's directory, where its `Idyll.toml` is
    pub dir: PathBuf,
    pub loaded: Rc<Loaded>,
    /// its files as they were when read
    stamp: Stamp,
}

/// What a package's files are on disk -- each `.idl` (or `.lidl`) under `src/`, and its
/// manifest and lockfile -- with when each last changed and how long it is:
/// enough to tell that one was edited, added or removed.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Stamp(Vec<(PathBuf, Option<SystemTime>, u64)>);

impl Stamp {
    /// The files of the package in `dir`, as they are now.
    pub fn of(dir: &Path) -> Stamp {
        let mut files = Vec::new();
        for name in ["Idyll.toml", "Idyll.pkg", "Idyll.lock"] {
            files.push(dir.join(name));
        }
        idl_files(&dir.join("src"), &mut files);
        let mut stamped: Vec<(PathBuf, Option<SystemTime>, u64)> = files
            .into_iter()
            .filter_map(|f| {
                let meta = std::fs::metadata(&f).ok()?;
                Some((f, meta.modified().ok(), meta.len()))
            })
            .collect();
        stamped.sort();
        Stamp(stamped)
    }

    /// The files that differ between two stamps: changed, added or removed.
    pub fn changes(&self, now: &Stamp) -> Vec<PathBuf> {
        let mut changed: Vec<PathBuf> = Vec::new();
        for (f, when, len) in &now.0 {
            if !self.0.iter().any(|(g, w, l)| g == f && w == when && l == len) {
                changed.push(f.clone());
            }
        }
        for (f, ..) in &self.0 {
            if !now.0.iter().any(|(g, ..)| g == f) {
                changed.push(f.clone());
            }
        }
        changed
    }
}

/// Every module file (`.idl` or `.lidl`) under `dir`, but in hidden
/// directories and `target`.
fn idl_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name == "target" {
            continue;
        }
        if path.is_dir() {
            idl_files(&path, out);
        } else if idyllic::literate::is_module_file(&path) {
            out.push(path);
        }
    }
}

/// The package `path` is in: `path` itself if it holds a manifest or a
/// `src/`, else the nearest directory above it that does (see
/// [`crate::package::enclosing_root`]). `None` outside any package.
pub fn find_root(path: &Path) -> Option<PathBuf> {
    let path = path.canonicalize().ok()?;
    let is_root = |dir: &Path| crate::package::manifest_path(dir).is_some() || dir.join("src").is_dir();
    if path.is_dir() && is_root(&path) {
        return Some(path);
    }
    // (a directory is looked for as a file in it would be)
    let probe = if path.is_dir() { path.join("_") } else { path };
    crate::package::enclosing_root(&probe)
}

/// Why a package could not be read for the REPL.
#[derive(Debug)]
pub enum Unread {
    /// there is no package there
    NoPackage(PathBuf),
    /// it is a workspace, whose members are packages of their own
    Workspace(PathBuf),
    /// it, or what it depends on, could not be read or compiled
    Failed(String),
}

impl std::fmt::Display for Unread {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Unread::NoPackage(p) => write!(f, "{} is in no package (no Idyll.toml or src/ above it)", crate::workspace::shown(p)),
            Unread::Workspace(p) => write!(
                f,
                "{} is a workspace: start the REPL in one of its members, `idyll repl <member>`",
                crate::workspace::shown(p)
            ),
            Unread::Failed(why) => f.write_str(why),
        }
    }
}

/// Read the package `path` is in, with its dependencies compiled -- those a
/// build compiled before are read back from its cache -- and check it.
/// Nothing is fetched: a dependency not on disk yet is reported, and an
/// `idyll build` fetches it. The check says what is wrong with the package,
/// if anything; a package with errors is still returned, for the caller to
/// decide what to do with.
pub fn load(path: &Path, opts: &Options) -> Result<(Live, Output), Unread> {
    let dir = find_root(path).ok_or_else(|| Unread::NoPackage(path.to_path_buf()))?;
    if crate::package::manifest_path(&dir).is_some() && !dir.join("src").is_dir() {
        let manifest = std::fs::read_to_string(crate::package::manifest_path(&dir).expect("just found")).unwrap_or_default();
        if manifest.lines().any(|l| l.trim() == "[workspace]") {
            return Err(Unread::Workspace(dir));
        }
    }
    let stamp = Stamp::of(&dir);
    let deps = crate::pipeline::dependencies(&dir, Profile::Debug).map_err(|d| {
        let mut why = d.msg.clone();
        if !d.filename.is_empty() {
            why = format!("{}: {why}", d.filename);
        }
        if !d.label.is_empty() {
            why.push_str(&format!(" ({})", d.label));
        }
        Unread::Failed(why)
    })?;
    // what compiling a dependency said is a build's to show; one that did not
    // compile has failed `dependencies` already
    let (loaded, checked) = Loaded::new(deps.package.source(), deps.all, deps.direct, deps.first_unique, &Options { live: false, ..*opts });
    Ok((Live { dir, loaded: Rc::new(loaded), stamp }, checked))
}

impl Live {
    /// The package's files that changed since it was read, if any did.
    pub fn changed(&self) -> Vec<PathBuf> {
        self.stamp.changes(&Stamp::of(&self.dir))
    }

    /// Take the files as they are now as what was read: so that a package
    /// that would not read is not tried again until it changes again.
    pub fn seen(&mut self) {
        self.stamp = Stamp::of(&self.dir);
    }

    /// The package's name.
    pub fn name(&self) -> &str {
        &self.loaded.package.name
    }

    /// Its modules' paths, as an entry names them (`Syntax`,
    /// `Geometry.Shapes`), with each one's file: the root's path is empty.
    pub fn modules(&self) -> Vec<(String, String)> {
        self.loaded.package.modules.iter().map(|m| (m.path.join("."), m.file.clone())).collect()
    }

    /// A file of the package, shown from the package's directory.
    pub fn shown(&self, file: &Path) -> String {
        crate::workspace::shown(file.strip_prefix(&self.dir).unwrap_or(file))
    }
}
