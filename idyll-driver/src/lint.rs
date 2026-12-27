//! `idyll lint`: the shapes `idyll fmt` can't fix, in files or the
//! packages under a directory, and with `--fix` their safe fixes made
//! (`idyllic_lint`; docs/LINT.md).
//!
//! Which lints are on is each package's `[lint]` table, under its
//! workspace's if it has one, and `--deny` on top. A fix is kept only if the
//! file still reads and the package still checks with it: a fix that would
//! add an error is reported and left out.

use crate::editor::names;
use crate::package::Manifest;
use idyllic_diagnostics::{Diagnostic, OutputStyle, Severity};
use idyllic::pipeline::Analysis;
use idyllic_lint::{Config, Facts, Level};
use std::cell::OnceCell;
use std::path::{Path, PathBuf};

/// What the renamer and the checker know of module `module` of an
/// analysed package.
pub struct Checked<'a> {
    pub read: &'a names::Read,
    pub analysis: &'a Analysis,
    pub index: &'a names::Index,
    pub module: usize,
}

impl Facts for Checked<'_> {
    fn type_at(&self, span: idyllic_span::Span) -> Option<String> {
        type_at(self.analysis, self.module, span)
    }

    fn module_of(&self, span: idyllic_span::Span) -> Option<String> {
        module_of(self.read, self.index, self.module, span)
    }

    fn declared_type(&self, span: idyllic_span::Span) -> Option<String> {
        let occ = self.index.occs.iter().find(|o| o.module == self.module && o.span == (span.start, span.end) && !o.binds)?;
        names::type_of(self.read, self.analysis, self.index, occ.unique)
    }

    fn uses_in_file(&self, binder: idyllic_span::Span) -> Option<Vec<idyllic_span::Span>> {
        let occ = self.index.occs.iter().find(|o| o.module == self.module && o.binds && o.span == (binder.start, binder.end))?;
        let all: Vec<&names::Occ> = self.index.occs.iter().filter(|o| o.unique == occ.unique).collect();
        if all.iter().any(|o| o.module != self.module) {
            return None;
        }
        Some(all.iter().map(|o| idyllic_span::Span::new(o.span.0, o.span.1)).collect())
    }

    fn grade_unneeded(&self, span: idyllic_span::Span) -> Option<bool> {
        // (where the file has an error, a definition can check against what
        // the error stands for, and its grades say nothing)
        if errors_in_module(self.analysis, self.module) > 0 {
            return None;
        }
        let base = self.analysis.sources.file(self.module).base;
        self.analysis.grade_unneeded(idyllic_span::Span::new(base + span.start, base + span.end))
    }
}

/// The module the name written at `span` of module `module` is from, as a
/// `use` writes it.
pub fn module_of(read: &names::Read, index: &names::Index, module: usize, span: idyllic_span::Span) -> Option<String> {
    let occ = index.occs.iter().find(|o| o.module == module && o.span == (span.start, span.end) && !o.binds)?;
    if let Some((m, _, _)) = index.external.get(&occ.unique) {
        return Some(m.clone());
    }
    let (bound, _) = index.binder.get(&occ.unique)?;
    Some(read.modules[*bound].path.join("."))
}

/// The type the checker gave the term that covers exactly `span` of module
/// `module`.
pub fn type_at(analysis: &Analysis, module: usize, span: idyllic_span::Span) -> Option<String> {
    let checked = analysis.checked.as_ref()?;
    let base = analysis.sources.file(module).base;
    let (from, to) = (base + span.start, base + span.end);
    for id in 0..analysis.spans.len() {
        let Some(s) = analysis.spans.get(idyllic_hir::NodeId(id)) else { continue };
        if s.start != from || s.end != to {
            continue;
        }
        let Some(Some(ty)) = checked.node_types.get(id) else { continue };
        let ty = ty.clone().zonked(&checked.meta_solutions);
        if !ty.mentions_error() {
            return Some(ty.to_string());
        }
    }
    None
}

/// Packages analysed, each once, by the directory they are in (or the
/// file, for one read alone), shared by the files linted.
#[derive(Default)]
struct Analysed {
    by_root: std::cell::RefCell<std::collections::HashMap<PathBuf, Option<std::rc::Rc<Package>>>>,
}

impl Analysed {
    /// The package `file` is in, analysed with `file` as `text` says.
    fn of(&self, file: &Path, text: &str) -> Option<std::rc::Rc<Package>> {
        let disk = file.canonicalize().unwrap_or_else(|_| file.to_path_buf());
        let root = crate::package::enclosing_root(&disk).unwrap_or_else(|| disk.clone());
        if let Some(found) = self.by_root.borrow().get(&root) {
            // (one analysed with this file as it is now)
            if found.as_ref().is_none_or(|f| f.read.modules.iter().any(|m| m.disk == disk && m.text == text)) {
                return found.clone();
            }
        }
        let read = names::read_as(file, Some(text.to_string())).ok();
        let analysed = read.map(|read| {
            let analysis = read.analyse(None, true);
            let index = names::Index::new(&read, &analysis);
            std::rc::Rc::new(Package { read, analysis, index })
        });
        self.by_root.borrow_mut().insert(root, analysed.clone());
        analysed
    }
}

/// A package read, analysed and indexed.
struct Package {
    read: names::Read,
    analysis: Analysis,
    index: names::Index,
}

/// The facts about a file, its package analysed only once a rule asks.
struct Lazily<'a> {
    file: &'a Path,
    text: &'a str,
    packages: &'a Analysed,
    analysed: OnceCell<Option<std::rc::Rc<Package>>>,
}

impl Lazily<'_> {
    fn with<T>(&self, f: impl FnOnce(&Checked<'_>) -> Option<T>) -> Option<T> {
        let p = self.analysed.get_or_init(|| self.packages.of(self.file, self.text)).as_ref()?;
        let disk = self.file.canonicalize().unwrap_or_else(|_| self.file.to_path_buf());
        let module = p.read.modules.iter().position(|m| m.disk == disk).unwrap_or(p.read.this);
        f(&Checked { read: &p.read, analysis: &p.analysis, index: &p.index, module })
    }
}

impl Facts for Lazily<'_> {
    fn type_at(&self, span: idyllic_span::Span) -> Option<String> {
        self.with(|c| c.type_at(span))
    }

    fn module_of(&self, span: idyllic_span::Span) -> Option<String> {
        self.with(|c| c.module_of(span))
    }

    fn declared_type(&self, span: idyllic_span::Span) -> Option<String> {
        self.with(|c| c.declared_type(span))
    }

    fn uses_in_file(&self, binder: idyllic_span::Span) -> Option<Vec<idyllic_span::Span>> {
        self.with(|c| c.uses_in_file(binder))
    }

    fn grade_unneeded(&self, span: idyllic_span::Span) -> Option<bool> {
        self.with(|c| c.grade_unneeded(span))
    }
}

pub struct Options {
    /// Files or directories; a directory means every `.idl` under it, as
    /// for `idyll fmt`.
    pub paths: Vec<PathBuf>,
    /// Make each finding's safe fix.
    pub fix: bool,
    /// With `fix`: its unsafe fixes too.
    pub unsafe_fixes: bool,
    /// `warnings`, to fail on any warning, or rules to make errors of.
    pub deny: Vec<String>,
    pub style: OutputStyle,
}

/// One file, linted.
#[derive(Debug)]
pub struct Linted {
    pub file: PathBuf,
    /// Its text, as the diagnostics' spans are in: after any fixes.
    pub text: String,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Default)]
pub struct Outcome {
    /// Each file linted, with what is left to say about it.
    pub files: Vec<Linted>,
    /// Those not linted, and why: they don't parse, or the formatter's
    /// grammar can't read them.
    pub skipped: Vec<(PathBuf, String)>,
    /// With `fix`: the files changed, and how many fixes each.
    pub fixed: Vec<(PathBuf, usize)>,
    /// With `fix`: the files whose fixes were left out, and why.
    pub unfixed: Vec<(PathBuf, String)>,
    /// Those that could not be read or written, and why.
    pub failed: Vec<(PathBuf, String)>,
    /// What is wrong with what turned lints on or off: a `[lint]` table or
    /// `--deny` naming no lint.
    pub problems: Vec<String>,
    /// `--deny warnings`.
    pub deny_warnings: bool,
}

impl Outcome {
    /// Whether the command succeeds: nothing failed, no error found, and
    /// with `--deny warnings` no warning either. A hint never fails it.
    pub fn ok(&self) -> bool {
        let fails = |d: &Diagnostic| d.severity == Severity::Error || (self.deny_warnings && d.severity == Severity::Warning);
        self.failed.is_empty() && self.problems.is_empty() && !self.files.iter().flat_map(|f| &f.diagnostics).any(fails)
    }

    /// How many of each: errors, warnings, hints.
    pub fn counts(&self) -> (usize, usize, usize) {
        let all = || self.files.iter().flat_map(|f| &f.diagnostics);
        let count = |s: Severity| all().filter(|d| d.severity == s).count();
        (count(Severity::Error), count(Severity::Warning), count(Severity::Hint))
    }

    /// The outcome as `--json` writes it, `idyll-lint/1`: each file with its
    /// findings, a place as bytes and as a line and column (both from 1),
    /// and each fix's edits; the files skipped and fixed. Paths are as they
    /// were given, and everything is in the order of the files and of each
    /// file, so the same tree always writes the same text.
    pub fn json(&self) -> serde_json::Value {
        use serde_json::json;
        let at = |text: &str, offset: usize| {
            let before = &text[..offset.min(text.len())];
            let line = before.matches('\n').count() + 1;
            let column = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
            json!({ "offset": offset, "line": line, "column": column })
        };
        let files: Vec<_> = self
            .files
            .iter()
            .filter(|f| !f.diagnostics.is_empty())
            .map(|f| {
                let found: Vec<_> = f
                    .diagnostics
                    .iter()
                    .map(|d| {
                        let span = d.primary_span();
                        json!({
                            "rule": d.code,
                            "severity": severity_name(d.severity),
                            "message": d.message,
                            "start": at(&f.text, span.start),
                            "end": at(&f.text, span.end),
                            "help": d.help,
                            "fixes": d.fixes.iter().map(|x| json!({
                                "title": x.title,
                                "applicability": x.applicability.as_str(),
                                "edits": x.edits.iter().map(|e| json!({ "start": e.span.start, "end": e.span.end, "text": e.text })).collect::<Vec<_>>(),
                            })).collect::<Vec<_>>(),
                        })
                    })
                    .collect();
                json!({ "file": f.file.display().to_string(), "diagnostics": found })
            })
            .collect();
        let (errors, warnings, hints) = self.counts();
        json!({
            "format": "idyll-lint/1",
            "files": files,
            "skipped": self.skipped.iter().map(|(f, why)| json!({ "file": f.display().to_string(), "why": why })).collect::<Vec<_>>(),
            "fixed": self.fixed.iter().map(|(f, n)| json!({ "file": f.display().to_string(), "fixes": n })).collect::<Vec<_>>(),
            "unfixed": self.unfixed.iter().map(|(f, why)| json!({ "file": f.display().to_string(), "why": why })).collect::<Vec<_>>(),
            "failed": self.failed.iter().map(|(f, why)| json!({ "file": f.display().to_string(), "why": why })).collect::<Vec<_>>(),
            "problems": self.problems,
            "counts": { "errors": errors, "warnings": warnings, "hints": hints },
        })
    }
}

pub fn severity_name(s: Severity) -> &'static str {
    match s {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Hint => "hint",
    }
}

/// The lints on for `file`: its package's `[lint]` table, on top of its
/// workspace's; and each name in them that no lint has.
pub fn config_for(file: &Path) -> (Config, Vec<String>) {
    let mut config = Config::default();
    let mut unknown = Vec::new();
    let file = file.canonicalize().unwrap_or_else(|_| file.to_path_buf());
    let Some(root) = crate::package::enclosing_root(&file) else { return (config, unknown) };
    let load = |dir: &Path| Manifest::load(dir).ok().flatten();
    let mut tables = Vec::new();
    let workspace = root.ancestors().skip(1).find_map(|a| load(a).filter(|m| m.workspace.is_some()).map(|m| (a.to_path_buf(), m)));
    if let Some((dir, ws)) = workspace {
        tables.push((dir, ws.lint));
    }
    if let Some(own) = load(&root) {
        tables.push((root.clone(), own.lint));
    }
    for (dir, table) in tables {
        let (next, wrong) = config.with(&table.allow, &table.deny);
        config = next;
        let at = crate::workspace::shown(&dir.join("Idyll.toml"));
        unknown.extend(wrong.into_iter().map(|w| format!("{at}: `[lint]` names `{w}`, which is no lint; the lints are {}", rule_names())));
    }
    (config, unknown)
}

pub fn run(opts: &Options) -> Outcome {
    let mut outcome = Outcome { deny_warnings: opts.deny.iter().any(|d| d == "warnings"), ..Outcome::default() };
    let denied: Vec<&str> = opts.deny.iter().map(String::as_str).filter(|d| *d != "warnings").collect();
    for d in &denied {
        if idyllic_lint::rules::rule(d).is_none() {
            outcome.problems.push(format!("`--deny {d}`: there is no lint called `{d}`; the lints are {}", rule_names()));
        }
    }
    let mut files = Vec::new();
    for path in &opts.paths {
        if let Err(e) = crate::fmt::sources(path, &mut files) {
            outcome.failed.push((path.clone(), format!("could not read it: {e}")));
        }
    }
    // What each package depends on, fetched first: a package read without
    // it is read alone, with Std, and the lints that ask the checker would
    // go by a file whose names don't resolve.
    let mut roots: Vec<PathBuf> = Vec::new();
    for file in &files {
        let disk = file.canonicalize().unwrap_or_else(|_| file.clone());
        if let Some(root) = crate::package::enclosing_root(&disk).filter(|r| crate::package::manifest_path(r).is_some()) {
            if !roots.contains(&root) {
                roots.push(root);
            }
        }
    }
    for root in &roots {
        if let Err(d) = crate::pipeline::fetch_dependencies(root) {
            outcome.problems.push(format!("{}: {}; it was linted without what it depends on", crate::workspace::shown(&root.join("Idyll.toml")), d.msg));
        }
    }
    let packages = Analysed::default();
    for file in files {
        let text = match std::fs::read_to_string(&file) {
            Ok(text) => text,
            Err(e) => {
                outcome.failed.push((file, format!("could not read it: {e}")));
                continue;
            }
        };
        let (mut config, wrong) = config_for(&file);
        for w in wrong {
            if !outcome.problems.contains(&w) {
                outcome.problems.push(w);
            }
        }
        config.set(denied.iter().copied(), Level::Deny);
        let found = idyllic_lint::lint(&text, &Lazily { file: &file, text: &text, packages: &packages, analysed: OnceCell::new() }, &config);
        if let Some(why) = found.skipped {
            outcome.skipped.push((file, why));
            continue;
        }
        let mut linted = Linted { file, text, diagnostics: found.diagnostics };
        if opts.fix {
            fix(&mut linted, &config, opts.unsafe_fixes, &packages, &mut outcome);
        }
        outcome.files.push(linted);
    }
    outcome
}

/// Make `linted`'s fixes, if the file still reads and its package still
/// checks with them, and lint it again.
fn fix(linted: &mut Linted, config: &Config, unsafe_too: bool, packages: &Analysed, outcome: &mut Outcome) {
    let fixes = idyllic_lint::fix::chosen(&linted.diagnostics, unsafe_too);
    if fixes.is_empty() {
        return;
    }
    let fixed = match idyllic_lint::fixed(&linted.text, &fixes) {
        Ok(fixed) if fixed.text != linted.text => fixed,
        Ok(_) => return,
        Err(why) => {
            outcome.unfixed.push((linted.file.clone(), why));
            return;
        }
    };
    let before = errors_in(&linted.file, None);
    let after = errors_in(&linted.file, Some(fixed.text.clone()));
    if after > before {
        let why = format!("the fixes would add {} error{} to the package, so none were made", after - before, if after - before == 1 { "" } else { "s" });
        outcome.unfixed.push((linted.file.clone(), why));
        return;
    }
    if let Err(e) = std::fs::write(&linted.file, &fixed.text) {
        outcome.failed.push((linted.file.clone(), format!("could not write it: {e}")));
        return;
    }
    outcome.fixed.push((linted.file.clone(), fixed.applied));
    let again = idyllic_lint::lint(&fixed.text, &Lazily { file: &linted.file, text: &fixed.text, packages, analysed: OnceCell::new() }, config);
    linted.text = fixed.text;
    linted.diagnostics = again.diagnostics;
}

/// How many errors the package `file` is in has in `file`, with `file` as
/// `text` says, where given.
fn errors_in(file: &Path, text: Option<String>) -> usize {
    let Ok(read) = names::read_as(file, text) else { return usize::MAX };
    let analysis = read.analyse(None, true);
    errors_in_module(&analysis, read.this)
}

/// How many errors `analysis` has in its module `module` (counting one
/// that says nowhere as anywhere).
fn errors_in_module(analysis: &Analysis, module: usize) -> usize {
    analysis
        .diagnostics
        .iter()
        .filter(|d| d.is_error())
        .filter(|d| d.labels.first().and_then(|l| analysis.sources.locate(l.span.start)).is_none_or(|(m, _)| m == module))
        .count()
}

fn rule_names() -> String {
    idyllic_lint::RULES.iter().map(|r| r.name).collect::<Vec<_>>().join(", ")
}
