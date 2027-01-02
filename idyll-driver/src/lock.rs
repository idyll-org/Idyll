//! `Idyll.lock` — exactly what a build used, beside `Idyll.toml`.
//!
//! A manifest says what is wanted: `{ git = "…", branch = "main" }`. That is not
//! enough to build the same program twice, because a branch moves and a tag can
//! be moved. The lockfile says what "main" *was*:
//!
//! ```toml
//! version = 1
//!
//! [[package]]
//! name = "json"
//! source = "git+https://github.com/someone/idyll-json?tag=v1.2.0"
//! version = "1.2.0"
//! rev = "a1b2c3d4e5f6…"
//! tree = "4842b356d40d…"
//! ```
//!
//! `rev` is the commit. `tree` is the hash of its source, which is what makes
//! this an integrity check rather than a note: two commits with the same
//! contents share a `tree`, and a commit whose contents changed cannot keep
//! one. Git computes both, so neither costs a dependency.
//!
//! **Commit it.** The lockfile is how a build on another machine, or in CI six
//! months from now, is the build you tested. `idyll update` is how it changes,
//! and that it changes is then a line in a diff rather than a surprise.

use crate::package::DepSource;
use std::path::{Path, PathBuf};

/// The file, as a name a manifest sits beside.
pub const FILE: &str = "Idyll.lock";

/// What the file was called before (2026-12-21): read where there is no
/// `Idyll.lock`, and renamed to it the next time the lock is written.
pub const OLD_FILE: &str = "idyll.lock";

/// The format's version, so a later one can be recognised rather than
/// misread. A lockfile from the future is regenerated, not guessed at.
const VERSION: u32 = 1;

/// One dependency, as it was resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Locked {
    pub name: String,
    /// What was asked for: `git+<url>?tag=v1`. Two dependencies with the same
    /// name and different sources are different entries.
    pub source: String,
    /// The commit.
    pub rev: String,
    /// The hash of the source tree at that commit.
    pub tree: String,
    /// The release this resolved to, when the manifest asked for a version
    /// rather than a reference. What moved is then a version in a diff, not a
    /// commit nobody can read.
    pub version: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Lock {
    pub packages: Vec<Locked>,
}

impl Lock {
    /// Read the lockfile beside `dir`, or an empty one when there is none --
    /// which is what a first build sees.
    pub fn load(dir: &Path) -> Lock {
        let text = crate::package::read_text(&dir.join(FILE)).or_else(|_| crate::package::read_text(&dir.join(OLD_FILE)));
        let Ok(text) = text else {
            return Lock::default();
        };
        Lock::parse(&text)
    }

    pub fn parse(text: &str) -> Lock {
        let mut packages: Vec<Locked> = Vec::new();
        let mut version_ok = true;
        let mut current: Option<Locked> = None;
        let finish = |current: &mut Option<Locked>, into: &mut Vec<Locked>| {
            if let Some(p) = current.take()
                && !p.name.is_empty()
                && !p.rev.is_empty()
            {
                into.push(p);
            }
        };
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if line == "[[package]]" {
                finish(&mut current, &mut packages);
                current = Some(Locked {
                    name: String::new(),
                    source: String::new(),
                    rev: String::new(),
                    tree: String::new(),
                    version: None,
                });
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let (key, value) = (key.trim(), unquote(value.trim()));
            match (&mut current, key) {
                (None, "version") => version_ok = value == VERSION.to_string(),
                (Some(p), "name") => p.name = value,
                (Some(p), "source") => p.source = value,
                (Some(p), "rev") => p.rev = value,
                (Some(p), "tree") => p.tree = value,
                (Some(p), "version") => p.version = Some(value),
                _ => {}
            }
        }
        finish(&mut current, &mut packages);
        // A version this does not know is not read at all: guessing at it could
        // pin the wrong commit, and resolving afresh is always safe.
        if !version_ok {
            return Lock::default();
        }
        Lock { packages }
    }

    /// What was recorded for `name` from `source`.
    pub fn find(&self, name: &str, source: &str) -> Option<&Locked> {
        self.packages
            .iter()
            .find(|p| p.name == name && p.source == source)
    }

    /// Record a resolved dependency, replacing any earlier entry for it.
    pub fn insert(&mut self, entry: Locked) {
        match self
            .packages
            .iter_mut()
            .find(|p| p.name == entry.name && p.source == entry.source)
        {
            Some(slot) => *slot = entry,
            None => self.packages.push(entry),
        }
    }

    /// Drop everything not in `keep`: a dependency no longer written in any
    /// manifest should not be pinned for ever.
    pub fn retain(&mut self, keep: &[(String, String)]) {
        self.packages
            .retain(|p| keep.iter().any(|(n, s)| *n == p.name && *s == p.source));
    }

    pub fn render(&self) -> String {
        let mut sorted = self.packages.clone();
        // Sorted, so that two machines resolving the same graph write the same
        // file and a diff shows a change rather than a reordering.
        sorted.sort_by(|a, b| (&a.name, &a.source).cmp(&(&b.name, &b.source)));
        let mut out = String::from(
            "# Written by idyll. Commit this file: it is what makes a build on\n\
             # another machine the build you tested. Change it with `idyll update`.\n\n",
        );
        out.push_str(&format!("version = {VERSION}\n"));
        // Every value quoted and escaped, so that none can end its line early
        // and start another.
        let q = crate::toml_text::quote;
        for p in &sorted {
            out.push_str("\n[[package]]\n");
            out.push_str(&format!("name = {}\n", q(&p.name)));
            out.push_str(&format!("source = {}\n", q(&p.source)));
            if let Some(v) = &p.version {
                out.push_str(&format!("version = {}\n", q(v)));
            }
            out.push_str(&format!("rev = {}\n", q(&p.rev)));
            if !p.tree.is_empty() {
                out.push_str(&format!("tree = {}\n", q(&p.tree)));
            }
        }
        out
    }

    /// Whether writing this lockfile beside `dir` would change what is there:
    /// what `--locked` refuses.
    pub fn would_change(&self, dir: &Path) -> bool {
        let text = self.render();
        let had = crate::package::read_text(&dir.join(FILE)).or_else(|_| crate::package::read_text(&dir.join(OLD_FILE)));
        had.map_or(true, |had| had != text)
    }

    /// Write the lockfile beside `dir`, but only when it would change: an
    /// untouched file keeps its timestamp, and nothing rebuilds for nothing.
    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        let path: PathBuf = dir.join(FILE);
        // a lockfile by its old name takes the new one first: moved where the
        // two are two files, its case changed where they are one (macOS and
        // Windows)
        let old_there = std::fs::read_dir(dir)
            .map(|entries| entries.flatten().any(|e| e.file_name() == OLD_FILE))
            .unwrap_or(false);
        if old_there {
            // (a rename moves a link, never what it points at)
            std::fs::rename(dir.join(OLD_FILE), &path)?;
        }
        let text = self.render();
        let is_file = std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file());
        if is_file && std::fs::read_to_string(&path).is_ok_and(|had| had == text) {
            return Ok(());
        }
        write_replacing(&path, &text)
    }
}

/// Put `text` at `path` whole or not at all: written to a new file beside it
/// and renamed over it. An interrupted write leaves the old file, not half a
/// new one; and whatever was at `path` -- a link included -- is replaced,
/// never written through.
pub fn write_replacing(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    replace(path, |file| file.write_all(text.as_bytes()).and_then(|()| file.sync_all()))
}

/// [`write_replacing`], of what `fill` writes to the new file. What can be
/// made again is not worth waiting for the disk for, so that is `fill`'s to
/// do where it matters.
pub fn replace(path: &Path, fill: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>) -> std::io::Result<()> {
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut n = 0u32;
    let (tmp, mut file) = loop {
        let tmp = dir.join(format!(".{name}.{}.{n}.tmp", std::process::id()));
        // `create_new`: never a file, or a link, that is already there
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(f) => break (tmp, f),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 100 => n += 1,
            Err(e) => return Err(e),
        }
    };
    let written = fill(&mut file);
    drop(file);
    match written.and_then(|()| std::fs::rename(&tmp, path)) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}


/// Where the lockfile for a build rooted at `entry` belongs.
///
/// A workspace has one lockfile at its root, not one per member: its members
/// are resolved together, and pinning them apart would let two of them build
/// against different commits of one dependency.
pub fn dir_for(entry: &Path) -> PathBuf {
    let start = if entry.is_dir() {
        entry.to_path_buf()
    } else {
        entry.parent().unwrap_or(entry).to_path_buf()
    };
    for dir in start.ancestors() {
        if crate::workspace::declares_workspace(dir) {
            return dir.to_path_buf();
        }
    }
    start
        .ancestors()
        .find(|d| crate::workspace::has_manifest(d))
        .map(Path::to_path_buf)
        .unwrap_or(start)
}

/// How a dependency's source is written in the lockfile.
///
/// A path dependency has none: it is whatever is in that directory, which the
/// lockfile has no way to pin and no business trying to.
pub fn source_id(source: &DepSource) -> Option<String> {
    match source {
        DepSource::Path(_) => None,
        DepSource::Git { url, reference } => Some(match reference.written() {
            Some(r) => format!("git+{url}?{r}"),
            None => format!("git+{url}"),
        }),
    }
}

/// The reference part of a source id, for a message.
pub fn describes(source: &str) -> String {
    match source.split_once('?') {
        Some((url, r)) => format!("{} ({r})", url.trim_start_matches("git+")),
        None => source.trim_start_matches("git+").to_string(),
    }
}

fn unquote(s: &str) -> String {
    crate::toml_text::string(s).unwrap_or_else(|| s.trim().trim_matches('"').to_string())
}

/// A dependency that the lockfile pinned but the manifest no longer matches.
pub fn changed(what: &str) -> String {
    format!(
        "{what} is not what Idyll.lock pins, and `--locked` was given.\n\
         Run `idyll update` to change the lockfile deliberately."
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::GitRef;

    fn entry(name: &str, rev: &str) -> Locked {
        Locked {
            name: name.to_string(),
            source: format!("git+https://example.com/{name}?tag=v1"),
            rev: rev.to_string(),
            tree: "tree0".to_string(),
            version: None,
        }
    }

    #[test]
    fn what_is_written_is_what_is_read_back() {
        let mut lock = Lock::default();
        lock.insert(entry("json", "aaa"));
        lock.insert(entry("text", "bbb"));
        assert_eq!(Lock::parse(&lock.render()), lock_of(&lock));
    }

    /// `render` sorts, so compare against the sorted form.
    fn lock_of(lock: &Lock) -> Lock {
        let mut sorted = lock.packages.clone();
        sorted.sort_by(|a, b| (&a.name, &a.source).cmp(&(&b.name, &b.source)));
        Lock { packages: sorted }
    }

    #[test]
    fn writing_is_stable_whatever_order_things_were_resolved_in() {
        let mut one = Lock::default();
        one.insert(entry("text", "bbb"));
        one.insert(entry("json", "aaa"));
        let mut other = Lock::default();
        other.insert(entry("json", "aaa"));
        other.insert(entry("text", "bbb"));
        assert_eq!(one.render(), other.render());
    }

    #[test]
    fn resolving_again_replaces_rather_than_repeats() {
        let mut lock = Lock::default();
        lock.insert(entry("json", "aaa"));
        lock.insert(entry("json", "ccc"));
        assert_eq!(lock.packages.len(), 1);
        assert_eq!(lock.packages[0].rev, "ccc");
    }

    #[test]
    fn two_sources_of_one_name_are_two_entries() {
        let mut lock = Lock::default();
        lock.insert(entry("json", "aaa"));
        lock.insert(Locked {
            source: "git+https://elsewhere.example/json?tag=v2".to_string(),
            ..entry("json", "bbb")
        });
        assert_eq!(lock.packages.len(), 2);
    }

    #[test]
    fn a_lockfile_from_a_later_idyll_is_not_guessed_at() {
        // Reading it wrongly could pin the wrong commit. Resolving afresh
        // cannot be wrong, only slower.
        let text = "version = 99\n\n[[package]]\nname = \"json\"\nsource = \"s\"\nrev = \"r\"\n";
        assert!(Lock::parse(text).packages.is_empty());
    }

    #[test]
    fn a_dependency_nobody_wants_any_more_is_dropped() {
        let mut lock = Lock::default();
        lock.insert(entry("json", "aaa"));
        lock.insert(entry("text", "bbb"));
        let keep = vec![("json".to_string(), entry("json", "").source)];
        lock.retain(&keep);
        assert_eq!(lock.packages.len(), 1);
        assert_eq!(lock.packages[0].name, "json");
    }

    /// Whatever a name or a source holds, it is one value on one line, and
    /// read back as it was.
    #[test]
    fn every_value_is_written_so_it_reads_back_as_itself() {
        let mut lock = Lock::default();
        lock.insert(Locked {
            name: "X$(touch${IFS}/tmp/x)".to_string(),
            source: "git+https://e.com/a\"b\\c\n[[package]]\nname = \"Evil\"?tag=v1".to_string(),
            rev: "aaa".to_string(),
            tree: "t\"t".to_string(),
            version: Some("1.0.0\"".to_string()),
        });
        let text = lock.render();
        assert_eq!(text.lines().filter(|l| l.trim() == "[[package]]").count(), 1, "{text}");
        assert_eq!(Lock::parse(&text), lock);
    }

    /// The lockfile is replaced, never written through: a link in its place
    /// is replaced by the file, and what it pointed at is left as it was.
    #[cfg(unix)]
    #[test]
    fn saving_replaces_a_link_rather_than_writing_through_it() {
        let dir = std::env::temp_dir().join(format!("idyll-lock-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("pkg")).unwrap();
        std::fs::write(dir.join("precious"), "precious\n").unwrap();
        std::os::unix::fs::symlink("../precious", dir.join("pkg").join(FILE)).unwrap();
        let mut lock = Lock::default();
        lock.insert(entry("json", "aaa"));
        lock.save(&dir.join("pkg")).expect("saved");
        assert_eq!(std::fs::read_to_string(dir.join("precious")).unwrap(), "precious\n");
        let meta = std::fs::symlink_metadata(dir.join("pkg").join(FILE)).unwrap();
        assert!(meta.file_type().is_file(), "the link was replaced by the lockfile");
        assert_eq!(Lock::load(&dir.join("pkg")), lock);
        // and by its old name too
        std::fs::remove_file(dir.join("pkg").join(FILE)).unwrap();
        std::os::unix::fs::symlink("../precious", dir.join("pkg").join(OLD_FILE)).unwrap();
        lock.save(&dir.join("pkg")).expect("saved");
        assert_eq!(std::fs::read_to_string(dir.join("precious")).unwrap(), "precious\n");
        assert!(std::fs::symlink_metadata(dir.join("pkg").join(FILE)).unwrap().file_type().is_file());
        // nothing left behind beside it
        let names: Vec<_> = std::fs::read_dir(dir.join("pkg")).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(names, [FILE]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_path_dependency_has_nothing_to_pin() {
        assert_eq!(
            source_id(&DepSource::Path(std::path::PathBuf::from("../util"))),
            None
        );
    }

    #[test]
    fn a_source_id_says_which_reference_was_asked_for() {
        let with = source_id(&DepSource::Git {
            url: "https://example.com/j".to_string(),
            reference: GitRef::Tag("v1".to_string()),
        });
        assert_eq!(with.as_deref(), Some("git+https://example.com/j?tag=v1"));
        let plain = source_id(&DepSource::Git {
            url: "https://example.com/j".to_string(),
            reference: GitRef::Default,
        });
        assert_eq!(plain.as_deref(), Some("git+https://example.com/j"));
    }
}
