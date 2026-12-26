//! `idyll add` — write a dependency into the manifest.
//!
//! ```text
//! idyll add https://github.com/someone/idyll-json
//! idyll add someone/idyll-json --tag v1.2.0
//! idyll add ../json
//! ```
//!
//! There is no registry to look a name up in, but there does not need to be
//! one: the repository is fetched, and its own `Idyll.toml` says what the
//! package is called. That is the name written into `[dependencies]`, so it is
//! the name the dependency actually has rather than one guessed from a URL.
//!
//! The manifest is edited a line at a time rather than parsed and written back,
//! so comments, ordering and spacing survive. A generated manifest that has
//! lost its comments is a bad trade for a tidier writer.

use crate::git;
use crate::lock::{self, Lock};
use crate::package::{DepSource, GitRef, Manifest};
use crate::status;
use std::path::{Path, PathBuf};

pub struct Options {
    /// A URL, a GitHub `owner/name`, or a directory.
    pub what: String,
    pub reference: GitRef,
    /// Use this name instead of the one the dependency calls itself.
    pub rename: Option<String>,
    /// The package to add to. Its directory, holding `Idyll.toml`.
    pub dir: PathBuf,
}

pub fn run(opts: &Options) -> Result<(), String> {
    let manifest_path = crate::package::manifest_path(&opts.dir)
        .ok_or_else(|| format!("{} has no Idyll.toml", crate::workspace::shown(&opts.dir)))?;

    let source = source_of(&opts.what, &opts.reference, &opts.dir)?;

    // What the dependency calls itself, unless told otherwise. Fetching to find
    // out is the point: the manifest is what knows, not the URL.
    let (name, version, pinned) = match &source {
        DepSource::Path(rel) => {
            let at = opts.dir.join(rel);
            let m = Manifest::load(&at)
                .map_err(|e| format!("could not read {}: {e}", crate::workspace::shown(&at)))?
                .ok_or_else(|| format!("{} has no Idyll.toml", crate::workspace::shown(&at)))?;
            refuse_problems(&m, &crate::workspace::shown(&at))?;
            (m.name, m.version, None)
        }
        DepSource::Git { url, reference } => {
            let cache = git::default_cache()?;
            let got = git::ensure(&cache, url, reference, None, crate::package::policy().net)?;
            let m = Manifest::load(&got.path)
                .map_err(|e| format!("could not read the dependency's manifest: {e}"))?
                .ok_or_else(|| {
                    format!("{url} has no Idyll.toml, so it is not an Idyll package")
                })?;
            refuse_problems(&m, url)?;
            (m.name, m.version, Some(got))
        }
    };
    let name = opts.rename.clone().unwrap_or(name);
    // What goes before the `=`: a name a `use` can write, and nothing that
    // could make the line say something else.
    if !crate::package::is_dependency_name(&name) {
        return Err(format!(
            "`{}` cannot name a dependency: a dependency is named as a `use` names it, \
             with letters, digits and `_`{}",
            name.escape_debug(),
            if opts.rename.is_some() { "" } else { "; give it a name with `--rename`" }
        ));
    }

    // Adding what is already there, differently, is a mistake worth stopping
    // for: which one was meant cannot be guessed.
    let existing = Manifest::load(&opts.dir)
        .map_err(|e| format!("could not read the manifest: {e}"))?
        .map(|m| m.deps)
        .unwrap_or_default();
    if let Some(had) = existing.iter().find(|d| d.name == name) {
        if had.source == source {
            status::note("Unchanged", format!("{name} is already a dependency"));
            return Ok(());
        }
        return Err(format!(
            "`{name}` is already a dependency, of something else:\n  \
             it is {}\n  you asked for {}\n\
             Remove it first, or use `--rename` to have both.",
            describe(&had.source),
            describe(&source)
        ));
    }

    let text = std::fs::read_to_string(&manifest_path).map_err(|e| {
        format!(
            "could not read {}: {e}",
            crate::workspace::shown(&manifest_path)
        )
    })?;
    let written = insert(&text, &name, &source);
    lock::write_replacing(&manifest_path, &written).map_err(|e| {
        format!(
            "could not write {}: {e}",
            crate::workspace::shown(&manifest_path)
        )
    })?;

    // Pin it now, so the build that follows uses the commit that was just
    // looked at rather than resolving again and perhaps finding another.
    if let (Some(got), Some(id)) = (&pinned, lock::source_id(&source)) {
        let dir = lock::dir_for(&opts.dir);
        let mut lock = Lock::load(&dir);
        lock.insert(lock::Locked {
            name: name.clone(),
            source: id,
            rev: got.rev.clone(),
            tree: got.tree.clone(),
            version: None,
        });
        if let Err(e) = lock.save(&dir) {
            status::warning(format!("could not write {}: {e}", lock::FILE));
        }
    }

    // As cargo says it: what went into the manifest, then what was pinned.
    status::status("Adding", format!("{name} v{version} to dependencies"));
    if let (Some(got), DepSource::Git { url, reference }) = (&pinned, &source) {
        status::status("Locking", "1 package");
        status::status(
            "Adding",
            format!(
                "{name} v{version} ({url}{}#{})",
                reference
                    .written()
                    .map(|r| format!("?{r}"))
                    .unwrap_or_default(),
                git::short(&got.rev)
            ),
        );
    }
    Ok(())
}

/// Stop at a dependency whose manifest is wrong: its name is what is about
/// to be written into this one, and a name that is not a package's is not
/// one to copy.
fn refuse_problems(m: &Manifest, what: &str) -> Result<(), String> {
    if m.problems.is_empty() && crate::package::is_package_name(&m.name) {
        return Ok(());
    }
    let mut said = m.problems.clone();
    if said.is_empty() {
        said.push(format!("`{}` is not a package name", m.name.escape_debug()));
    }
    Err(format!("{what} is not a package that can be added: {}", said.join("; ")))
}

/// What `what` names: a directory, or a repository.
fn source_of(what: &str, reference: &GitRef, from: &Path) -> Result<DepSource, String> {
    // A directory that is there is a path dependency, whatever it looks like.
    let as_path = from.join(what);
    if as_path.is_dir() || Path::new(what).is_dir() {
        if *reference != GitRef::Default {
            return Err(format!(
                "`{what}` is a directory, so there is no branch, tag or revision \
                 to take.\n\
                 To use it as a repository rather than as a directory, give it \
                 as a URL: `file://{}`",
                std::fs::canonicalize(&as_path)
                    .unwrap_or_else(|_| as_path.clone())
                    .display()
            ));
        }
        let rel = if as_path.is_dir() {
            PathBuf::from(what)
        } else {
            Path::new(what).to_path_buf()
        };
        return Ok(DepSource::Path(rel));
    }
    if is_path(what) {
        return Err(format!("there is no directory `{what}`, seen from {}", crate::workspace::shown(&crate::package::canonical(from))));
    }
    let url = url_of(what)?;
    // Nothing was asked for by name, so the dependency takes the release the
    // repository is at -- and, from then on, whatever later release does not
    // break it. A repository with no releases has only its default branch.
    let reference = match reference {
        GitRef::Default => match release_now(&url)? {
            Some(req) => GitRef::Version(req),
            None => GitRef::Default,
        },
        chosen => chosen.clone(),
    };
    Ok(DepSource::Git { url, reference })
}

/// The newest release the repository has tagged, as a requirement to write
/// into the manifest -- or `None` when it has tagged none.
fn release_now(url: &str) -> Result<Option<crate::semver::Req>, String> {
    let cache = git::default_cache()?;
    let have = git::releases(&cache, url, crate::package::policy().net)?;
    let newest = have
        .iter()
        .map(|(v, _)| v)
        .filter(|v| !v.is_prerelease())
        .max()
        .or_else(|| have.iter().map(|(v, _)| v).max());
    match newest {
        Some(v) => Ok(Some(crate::semver::Req { least: v.clone() })),
        None => {
            status::note(
                "Note",
                format!("{url} has tagged no releases, so this follows its default branch"),
            );
            Ok(None)
        }
    }
}

/// Whether `what` is written as a path, and so is no GitHub `owner/name`,
/// whatever it is that is not there.
fn is_path(what: &str) -> bool {
    what.starts_with(['.', '/', '~']) || (what.contains('\\') && !what.contains("://")) || Path::new(what).is_absolute()
}

/// The URL `what` means.
///
/// `owner/name` is GitHub, which is where Idyll packages are until there is a
/// registry. It is a convenience of the command line only: the manifest always
/// holds the URL in full, so nothing has to know what the shorthand meant.
fn url_of(what: &str) -> Result<String, String> {
    if what.contains("://") || what.starts_with("git@") {
        return Ok(what.to_string());
    }
    let looks_like_a_repo = |s: &str| {
        let mut parts = s.split('/');
        let (Some(owner), Some(name), None) = (parts.next(), parts.next(), parts.next()) else {
            return false;
        };
        let ok = |p: &str| {
            !p.is_empty()
                && p.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
        };
        ok(owner) && ok(name)
    };
    if looks_like_a_repo(what) {
        return Ok(format!("https://github.com/{what}"));
    }
    Err(format!(
        "`{what}` is not a directory, a URL, or a GitHub `owner/name`"
    ))
}

fn describe(source: &DepSource) -> String {
    match source {
        DepSource::Path(p) => format!("the directory {}", p.display()),
        DepSource::Git { url, reference } => match reference.written() {
            Some(r) => format!("{url} ({r})"),
            None => url.clone(),
        },
    }
}

/// How the dependency is written in a manifest.
fn written(source: &DepSource) -> String {
    // each value quoted and escaped, as the manifest's reader reads it back
    let q = crate::toml_text::quote;
    match source {
        DepSource::Path(p) => format!("{{ path = {} }}", q(&p.display().to_string())),
        DepSource::Git { url, reference } => match reference {
            GitRef::Default => format!("{{ git = {} }}", q(url)),
            GitRef::Branch(b) => format!("{{ git = {}, branch = {} }}", q(url), q(b)),
            GitRef::Tag(t) => format!("{{ git = {}, tag = {} }}", q(url), q(t)),
            GitRef::Rev(r) => format!("{{ git = {}, rev = {} }}", q(url), q(r)),
            GitRef::Version(req) => format!("{{ git = {}, version = {} }}", q(url), q(&req.to_string())),
        },
    }
}

/// `text` with the dependency added.
///
/// Into the existing `[dependencies]` if there is one, at its end; otherwise a
/// new section after everything else. Nothing already written is touched.
fn insert(text: &str, name: &str, source: &DepSource) -> String {
    let line = format!("{name} = {}", written(source));
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();

    let is_section = |l: &str| l.trim_start().starts_with('[');
    let start = lines.iter().position(|l| l.trim() == "[dependencies]");

    let Some(start) = start else {
        // No section yet. A blank line before it, unless the file already ends
        // with one.
        while lines.last().is_some_and(|l| l.trim().is_empty()) {
            lines.pop();
        }
        if !lines.is_empty() {
            lines.push(String::new());
        }
        lines.push("[dependencies]".to_string());
        lines.push(line);
        return finish(lines);
    };

    // The end of the section: the line before the next one begins.
    let mut end = lines.len();
    for (i, l) in lines.iter().enumerate().skip(start + 1) {
        if is_section(l) {
            end = i;
            break;
        }
    }
    // Back over blank lines, so the entry joins the list rather than following
    // a gap.
    while end > start + 1 && lines[end - 1].trim().is_empty() {
        end -= 1;
    }
    lines.insert(end, line);
    finish(lines)
}

fn finish(lines: Vec<String>) -> String {
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git(url: &str, r: GitRef) -> DepSource {
        DepSource::Git {
            url: url.to_string(),
            reference: r,
        }
    }

    #[test]
    fn a_dependency_joins_the_section_that_is_there() {
        let had = "[package]\nname = \"app\"\n\n[dependencies]\nutil = { path = \"../util\" }\n";
        let got = insert(
            had,
            "json",
            &git("https://e.com/j", GitRef::Tag("v1".into())),
        );
        // Directly after the entry already there: one list, no gap in it.
        let want = [
            "[package]",
            "name = \"app\"",
            "",
            "[dependencies]",
            "util = { path = \"../util\" }",
            "json = { git = \"https://e.com/j\", tag = \"v1\" }",
            "",
        ]
        .join("\n");
        assert_eq!(got, want);
    }

    #[test]
    fn a_section_is_made_when_there_is_none() {
        let had = "[package]\nname = \"app\"\nversion = \"0.1.0\"\n";
        let got = insert(had, "json", &git("https://e.com/j", GitRef::Default));
        assert_eq!(
            got,
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\n\
             json = { git = \"https://e.com/j\" }\n"
        );
    }

    #[test]
    fn what_comes_after_the_section_stays_after_it() {
        let had =
            "[dependencies]\nutil = { path = \"../util\" }\n\n[profile.release]\nopt-level = 2\n";
        let got = insert(had, "json", &git("https://e.com/j", GitRef::Default));
        assert!(
            got.contains("json = { git = \"https://e.com/j\" }\n\n[profile.release]"),
            "{got}"
        );
        assert!(got.trim_end().ends_with("opt-level = 2"), "{got}");
    }

    #[test]
    fn comments_and_spacing_are_left_alone() {
        let had = "# what this package is\n[package]\nname = \"app\"\n\n\
                   [dependencies]\n# the one we already had\nutil = { path = \"../util\" }\n";
        let got = insert(had, "json", &git("https://e.com/j", GitRef::Default));
        assert!(got.starts_with("# what this package is\n"), "{got}");
        assert!(got.contains("# the one we already had\n"), "{got}");
    }

    /// The name written into the manifest is a dependency's name and
    /// nothing more: one that would say something else on that line is
    /// refused, and the manifest is left as it was.
    #[test]
    fn a_name_that_is_not_a_packages_is_not_written() {
        let dir = std::env::temp_dir().join(format!("idyll-add-name-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (app, dep) = (dir.join("App"), dir.join("Dep"));
        std::fs::create_dir_all(app.join("src")).unwrap();
        std::fs::create_dir_all(dep.join("src")).unwrap();
        let manifest = "[package]\nname = \"App\"\nversion = \"0.1.0\"\n";
        std::fs::write(app.join("Idyll.toml"), manifest).unwrap();
        std::fs::write(
            dep.join("Idyll.toml"),
            "[package]\nname = Evil = { path = \"/abs/dir\", junk =\nversion = \"1.0.1\"\n",
        )
        .unwrap();
        let add = |rename: Option<&str>| {
            run(&Options { what: dep.display().to_string(), reference: GitRef::Default, rename: rename.map(str::to_string), dir: app.clone() })
        };
        assert!(add(None).is_err());
        assert!(add(Some("A = { path = \"/x\" }")).is_err());
        assert_eq!(std::fs::read_to_string(app.join("Idyll.toml")).unwrap(), manifest);
        // a dependency with a name of its own is added under it
        std::fs::write(dep.join("Idyll.toml"), "[package]\nname = \"Dep\"\nversion = \"1.0.1\"\n").unwrap();
        add(None).expect("added");
        let m = Manifest::load(&app).unwrap().unwrap();
        assert!(m.problems.is_empty(), "{:?}", m.problems);
        assert_eq!(m.deps.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["Dep"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_github_shorthand_is_a_github_url() {
        assert_eq!(
            url_of("someone/idyll-json").unwrap(),
            "https://github.com/someone/idyll-json"
        );
    }

    #[test]
    fn a_url_is_taken_as_it_is() {
        for url in [
            "https://gitlab.com/someone/thing",
            "git@github.com:someone/thing.git",
            "ssh://git@example.com/thing",
        ] {
            assert_eq!(url_of(url).unwrap(), url);
        }
    }

    #[test]
    fn something_that_is_neither_is_refused_rather_than_guessed_at() {
        assert!(url_of("just-a-word").is_err());
        assert!(url_of("a/b/c").is_err());
    }

    #[test]
    fn each_reference_is_written_the_way_a_manifest_reads_it() {
        assert_eq!(
            written(&git("u", GitRef::Branch("dev".into()))),
            "{ git = \"u\", branch = \"dev\" }"
        );
        assert_eq!(
            written(&git("u", GitRef::Rev("abc".into()))),
            "{ git = \"u\", rev = \"abc\" }"
        );
        assert_eq!(
            written(&DepSource::Path(PathBuf::from("../util"))),
            "{ path = \"../util\" }"
        );
    }
}
