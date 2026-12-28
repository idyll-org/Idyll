//! The **build driver**: filesystem package discovery, compiling the package
//! graph in order with [`idyllic::pipeline::check_package_with`] -- reading
//! back from the cache each package that has not changed -- and linking what
//! a program needs.
//!
//! Every package is checked against the *compiled* packages it depends on,
//! never their source (see `idyllic_typecheck::packages`), so each is compiled
//! once however many packages depend on it, and only when something it was
//! compiled from changed.

use crate::incremental::{self, Cache};
use crate::package::{Diagnostic, FeatureAsk, PackageGraph};
use crate::profile::{Profile, Resolved};
use crate::status;
use crate::workspace::Workspace;
use idyllic::pipeline::{self, CompiledPackage, Deps, Options};
use std::path::{Path, PathBuf};

/// A package's compile errors, with the files they are about.
pub struct Reported {
    pub package: String,
    pub diagnostics: Vec<idyllic_diagnostics::Diagnostic>,
    pub sources: idyllic_span::SourceMap,
}

impl Reported {
    pub fn errors(&self) -> usize {
        self.diagnostics.iter().filter(|d| d.is_error()).count()
    }

    /// Each diagnostic's message, as a test reads them.
    pub fn messages(&self) -> Vec<String> {
        self.diagnostics.iter().map(|d| d.message.clone()).collect()
    }
}

pub struct BuildOutput {
    /// The program: every package it uses, compiled, dependencies first and
    /// the package itself last. Empty when it could not be compiled.
    pub program: Vec<CompiledPackage>,
    /// Why the packages could not be found, when they could not.
    pub problem: Option<Diagnostic>,
    /// What compiling said, package by package.
    pub reported: Vec<Reported>,
    /// The package that was built: the directory [`crate::artifacts`] puts
    /// its `target` under -- its own, or its workspace's root -- and its name.
    pub package: Option<(PathBuf, String)>,
    /// The packages that were compiled, in the order they were: every other
    /// package the build needed was the same as last time, and read back
    /// instead -- see [`crate::incremental`].
    pub compiled: Vec<String>,
    /// The built package's fingerprint, which is of everything it was compiled
    /// from -- its dependencies' and the compiler's included: what an
    /// executable made of it is known by.
    pub fingerprint: Option<u64>,
}

impl BuildOutput {
    fn failed(d: Diagnostic) -> BuildOutput {
        BuildOutput {
            program: Vec::new(),
            problem: Some(d),
            reported: Vec::new(),
            package: None,
            compiled: Vec::new(),
            fingerprint: None,
        }
    }

    /// How many errors stopped it: none for a build that can be run.
    pub fn errors(&self) -> usize {
        usize::from(self.problem.is_some()) + self.reported.iter().map(Reported::errors).sum::<usize>()
    }

    /// The program's packages, as linking takes them.
    pub fn packages(&self) -> Vec<&CompiledPackage> {
        self.program.iter().collect()
    }

    /// Whether the package has an expression, or a `main`, to run.
    pub fn runnable(&self) -> bool {
        self.program.last().is_some_and(|p| p.body.is_some())
    }
}

/// How a build is set up, beyond which packages it builds: its profile and
/// backend, and what its packages' `@cfg(..)` conditions are tested against
/// -- the flags it turns on (`--cfg`, and a profile's `cfg = ".."` in the
/// manifest), the features asked for of the packages built (`--features`,
/// `--no-default-features`, `--all-features`), and the system it is for
/// (`--target`). A `Profile` or a `Resolved` alone is a build with no flags,
/// the default features and this system.
#[derive(Debug, Clone, Default)]
pub struct BuildConfig {
    pub profile: Resolved,
    /// `--cfg fast`, `--cfg feature=gpu`: on in every package but Std
    pub cfg: Vec<String>,
    /// `--features a,b`: features of the packages asked for
    pub features: Vec<String>,
    /// `--no-default-features`
    pub no_default_features: bool,
    /// `--all-features`
    pub all_features: bool,
    /// `--target`: the triple of the system built for, if not this one
    pub target: Option<String>,
    /// `-j`, `--parallel-parts`, `--timings`: how much of the build runs at
    /// once, over the manifest's `[build]` (see [`crate::jobs`])
    pub jobs: crate::jobs::JobsFlags,
}

impl From<Profile> for BuildConfig {
    fn from(profile: Profile) -> BuildConfig {
        BuildConfig { profile: Resolved::new(profile), ..BuildConfig::default() }
    }
}

impl From<Resolved> for BuildConfig {
    fn from(profile: Resolved) -> BuildConfig {
        BuildConfig { profile, ..BuildConfig::default() }
    }
}

/// Work out what each package of `graph` is built with, under `config`,
/// for a build started at `entry` (whose manifest's profile may turn flags
/// on); with `testing`, the root package is built for `idyll test`. Which
/// features of a package are on is the union of what everything in the
/// build asks of it -- the command line of the packages built, a dependent
/// of what it depends on -- and of what those turn on in turn. A feature
/// the package does not have is an error, which lists those it has.
pub fn configure(graph: &mut PackageGraph, config: &BuildConfig, entry: &Path, testing: bool) -> Result<(), Diagnostic> {
    let mut base = idyllic_parser::Cfg {
        profile: config.profile.profile.name().to_string(),
        backend: config.profile.backend.name().to_string(),
        ..idyllic_parser::Cfg::host()
    };
    if let Some(triple) = &config.target {
        base = base.for_triple(triple);
    }
    graph.jobs = crate::jobs::Jobs::for_path(entry, config.jobs);
    let from_manifest = crate::profile::from_manifest(config.profile.profile, entry);
    for flag in from_manifest.cfg.iter().chain(&config.cfg) {
        base.flags.extend(idyllic_parser::cfg::flags(flag));
    }
    // what is asked of each package, and by whom
    let n = graph.packages.len();
    let mut asks: Vec<Vec<(FeatureAsk, String)>> = vec![Vec::new(); n];
    let command_line = FeatureAsk { features: config.features.clone(), default_features: !config.no_default_features, all: config.all_features };
    for &root in graph.roots() {
        asks[root].push((command_line.clone(), "the command line (`--features`)".to_string()));
    }
    for p in &graph.packages {
        for (&d, ask) in p.deps.iter().zip(&p.dep_features) {
            asks[d].push((ask.clone(), format!("`{}`, in its `[dependencies]`", p.name)));
        }
    }
    let root = graph.root();
    for (id, pkg) in graph.packages.iter_mut().enumerate() {
        let manifest = crate::workspace::shown(&pkg.root.join("Idyll.toml"));
        let unknown = |feature: &str, by: &str| {
            let has: Vec<String> = pkg.features.keys().filter(|f| *f != "default").map(|f| format!("`{f}`")).collect();
            let has = if has.is_empty() { "it has none".to_string() } else { format!("it has {}", has.join(", ")) };
            Diagnostic {
                msg: format!("`{}` has no feature `{feature}`, which {by} asks for: {has}", pkg.name),
                filename: manifest.clone(),
                label: "here".to_string(),
            }
        };
        let mut on: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut todo: Vec<String> = Vec::new();
        for (ask, by) in &asks[id] {
            for f in &ask.features {
                if !pkg.features.contains_key(f) || f == "default" {
                    return Err(unknown(f, by));
                }
                todo.push(f.clone());
            }
            if ask.default_features {
                todo.extend(pkg.features.get("default").into_iter().flatten().cloned());
            }
            if ask.all {
                todo.extend(pkg.features.keys().filter(|f| *f != "default").cloned());
            }
        }
        while let Some(f) = todo.pop() {
            let Some(more) = pkg.features.get(&f).filter(|_| f != "default") else {
                return Err(unknown(&f, &format!("a feature of `{}` in its `[features]`", pkg.name)));
            };
            if on.insert(f.clone()) {
                todo.extend(more.iter().cloned());
            }
        }
        let mut cfg = base.clone();
        cfg.flags.extend(on.into_iter().map(|f| format!("feature={f}")));
        cfg.test = testing && id == root;
        pkg.cfg = cfg;
    }
    Ok(())
}

/// Discover, compile and link the package rooted at `entry`.
pub fn build(entry: &Path, config: impl Into<BuildConfig>, opts: &Options) -> BuildOutput {
    let lock_dir = crate::lock::dir_for(entry);
    let mut resolver = crate::package::Resolver::for_entry(&lock_dir);
    build_resolved(entry, config, opts, &mut resolver)
}

/// [`build`], to be debugged (`idyll build --debug-info`, and what `idyll
/// dap` runs): every package of it from its files, which its Cut then says
/// where each step was written in, and what the source calls its names
/// (`docs/DEBUGGER.md`). Nothing is read from or kept in the incremental
/// cache, which holds what a build not to be debugged compiled.
pub fn build_debuggable(entry: &Path, config: impl Into<BuildConfig>, opts: &Options) -> BuildOutput {
    let config = config.into();
    let lock_dir = crate::lock::dir_for(entry);
    let mut resolver = crate::package::Resolver::for_entry(&lock_dir);
    let mut graph = match discover_with(&[entry], &mut resolver) {
        Ok(g) => g,
        Err(d) => return BuildOutput::failed(d),
    };
    if let Err(d) = configure(&mut graph, &config, entry, false) {
        return BuildOutput::failed(d);
    }
    let package = target_of(&graph, graph.root());
    let compiled = compile_graph_debugged(&graph, opts, None, None, None, true);
    let root = graph.root();
    BuildOutput {
        program: program_of(&graph, &compiled, root),
        problem: None,
        reported: compiled.reported,
        package,
        compiled: compiled.compiled,
        // None: its Cut has positions and names a plain build's has not, so
        // the Cut cache, keyed by this, must neither give it a plain build's
        // Cut nor keep its own for a plain build to take.
        fingerprint: None,
    }
}

/// What each package of the build at `entry` expands its macros to
/// (`idyllic::macros::expanded`), in the order they are compiled, each
/// against what it depends on compiled: the package's name, and its
/// expansion if it has macros. A package any of whose dependencies did not
/// compile is passed over, and the first that does not compile is the last.
/// What the bootstrap compiler's expansion is held to (`tests/boot.rs`).
#[doc(hidden)]
pub fn expansions(entry: &Path, config: impl Into<BuildConfig>, opts: &Options) -> Result<Vec<(String, Option<idyllic::macros::Expanded>)>, Diagnostic> {
    let config = config.into();
    let lock_dir = crate::lock::dir_for(entry);
    let mut resolver = crate::package::Resolver::for_entry(&lock_dir);
    let mut graph = discover_with(&[entry], &mut resolver)?;
    configure(&mut graph, &config, entry, false)?;
    let n = graph.packages.len();
    let mut packages: Vec<Option<CompiledPackage>> = (0..n).map(|_| None).collect();
    let mut out = Vec::new();
    for (place, &pid) in graph.order().iter().enumerate() {
        let closure: Vec<usize> = graph.closure(pid).into_iter().filter(|&id| id != pid).collect();
        if !closure.iter().all(|&id| packages[id].is_some()) {
            continue;
        }
        let pkg = &graph.packages[pid];
        let all: Vec<&CompiledPackage> = closure.iter().map(|&id| packages[id].as_ref().expect("compiled")).collect();
        let direct: Vec<(&str, &CompiledPackage)> =
            pkg.deps.iter().zip(&pkg.dep_names).map(|(&d, alias)| (alias.as_str(), packages[d].as_ref().expect("compiled"))).collect();
        let deps = Deps {
            all: &all,
            direct: &direct,
            first_unique: incremental::slot(place),
            parts: None,
            tests: None,
            extracting: false,
            debug_info: None,
            parallel_parts: graph.jobs.parallel_parts,
        };
        let source = pkg.source();
        let expanded = idyllic::macros::expanded(&source, deps);
        let compiled = pipeline::check_package_with(&source, deps, opts, true);
        let failed = compiled.has_errors();
        out.push((pkg.name.clone(), expanded));
        if failed {
            break;
        }
        packages[pid] = compiled.checked.and_then(|c| c.compiled);
        if packages[pid].is_none() {
            break;
        }
    }
    Ok(out)
}

/// Each package of the build at `entry`, in the order it is compiled
/// against what it depends on compiled: the package's name, and what its
/// derives written in Idyll wrote and said if it has any. A package any of
/// whose dependencies did not compile is passed over, and the first that
/// does not compile is the last. What the bootstrap compiler's derives are
/// held to (`tests/boot.rs`).
#[doc(hidden)]
pub fn derivations(entry: &Path, config: impl Into<BuildConfig>, opts: &Options) -> Result<Vec<(String, Option<idyllic::derive::Derived>)>, Diagnostic> {
    let config = config.into();
    let lock_dir = crate::lock::dir_for(entry);
    let mut resolver = crate::package::Resolver::for_entry(&lock_dir);
    let mut graph = discover_with(&[entry], &mut resolver)?;
    configure(&mut graph, &config, entry, false)?;
    let n = graph.packages.len();
    let mut packages: Vec<Option<CompiledPackage>> = (0..n).map(|_| None).collect();
    let mut out = Vec::new();
    for (place, &pid) in graph.order().iter().enumerate() {
        let closure: Vec<usize> = graph.closure(pid).into_iter().filter(|&id| id != pid).collect();
        if !closure.iter().all(|&id| packages[id].is_some()) {
            continue;
        }
        let pkg = &graph.packages[pid];
        let all: Vec<&CompiledPackage> = closure.iter().map(|&id| packages[id].as_ref().expect("compiled")).collect();
        let direct: Vec<(&str, &CompiledPackage)> =
            pkg.deps.iter().zip(&pkg.dep_names).map(|(&d, alias)| (alias.as_str(), packages[d].as_ref().expect("compiled"))).collect();
        let deps = Deps {
            all: &all,
            direct: &direct,
            first_unique: incremental::slot(place),
            parts: None,
            tests: None,
            extracting: false,
            debug_info: None,
            parallel_parts: graph.jobs.parallel_parts,
        };
        let source = pkg.source();
        let (compiled, derived) = idyllic::derive::recording(|| pipeline::check_package_with(&source, deps, opts, true));
        let failed = compiled.has_errors();
        out.push((pkg.name.clone(), derived));
        if failed {
            break;
        }
        packages[pid] = compiled.checked.and_then(|c| c.compiled);
        if packages[pid].is_none() {
            break;
        }
    }
    Ok(out)
}

/// The package at `entry` built to run its tests, those `tests` selects
/// (`idyll test`): what runs is `Std.Test`'s runner over them, in order.
pub fn build_tests(entry: &Path, config: impl Into<BuildConfig>, opts: &Options, tests: &pipeline::TestSelection) -> BuildOutput {
    let config = config.into();
    let lock_dir = crate::lock::dir_for(entry);
    let mut resolver = crate::package::Resolver::for_entry(&lock_dir);
    let mut graph = match discover_with(&[entry], &mut resolver) {
        Ok(g) => g,
        Err(d) => return BuildOutput::failed(d),
    };
    if let Err(d) = configure(&mut graph, &config, entry, true) {
        return BuildOutput::failed(d);
    }
    let package = target_of(&graph, graph.root());
    let cache = cache_for(&package, config.profile.profile);
    let compiled = compile_graph_testing(&graph, opts, cache.as_ref(), Some(tests));
    let root = graph.root();
    BuildOutput {
        program: program_of(&graph, &compiled, root),
        problem: None,
        reported: compiled.reported,
        package,
        compiled: compiled.compiled,
        fingerprint: Some(compiled.fingerprints[root]),
    }
}

/// [`build`], resolving dependencies with `resolver` rather than the one the
/// command line set up: how a test fetches into a cache of its own.
pub fn build_resolved(
    entry: &Path,
    config: impl Into<BuildConfig>,
    opts: &Options,
    resolver: &mut crate::package::Resolver,
) -> BuildOutput {
    let config = config.into();
    let mut graph = match discover_with(&[entry], resolver) {
        Ok(g) => g,
        Err(d) => return BuildOutput::failed(d),
    };
    if let Err(d) = configure(&mut graph, &config, entry, false) {
        return BuildOutput::failed(d);
    }
    let package = target_of(&graph, graph.root());
    let cache = cache_for(&package, config.profile.profile);
    let compiled = compile_graph(&graph, opts, cache.as_ref());
    let root = graph.root();
    BuildOutput {
        program: program_of(&graph, &compiled, root),
        problem: None,
        reported: compiled.reported,
        package,
        compiled: compiled.compiled,
        fingerprint: Some(compiled.fingerprints[root]),
    }
}

/// Several packages built at once -- a workspace's members -- sharing
/// everything they have in common: each package is compiled once however
/// many of them depend on it.
pub struct ManyOutput {
    /// Each package asked for, with what it depends on, in the order asked;
    /// empty when the packages could not be found.
    pub each: Vec<BuildOutput>,
    /// Why they could not be found, when they could not.
    pub problem: Option<Diagnostic>,
    /// What compiling said, for all of them.
    pub reported: Vec<Reported>,
    /// The packages compiled rather than reused, for all of them.
    pub compiled: Vec<String>,
}

impl ManyOutput {
    pub fn errors(&self) -> usize {
        usize::from(self.problem.is_some()) + self.reported.iter().map(Reported::errors).sum::<usize>()
    }
}

/// Build every package in `entries`, each a program of its own.
pub fn build_each(entries: &[&Path], config: impl Into<BuildConfig>, opts: &Options) -> ManyOutput {
    let config = config.into();
    let first = entries.first().copied().unwrap_or(Path::new("."));
    let lock_dir = crate::lock::dir_for(first);
    let mut resolver = crate::package::Resolver::for_entry(&lock_dir);
    let configured = discover_with(entries, &mut resolver).and_then(|mut g| configure(&mut g, &config, first, false).map(|()| g));
    let graph = match configured {
        Ok(g) => g,
        Err(d) => {
            return ManyOutput { each: Vec::new(), problem: Some(d), reported: Vec::new(), compiled: Vec::new() };
        }
    };
    let cache = cache_for(&target_of(&graph, graph.root()), config.profile.profile);
    let compiled = compile_graph(&graph, opts, cache.as_ref());
    let each = graph
        .roots()
        .iter()
        .map(|&root| BuildOutput {
            program: program_of(&graph, &compiled, root),
            problem: None,
            reported: Vec::new(),
            package: target_of(&graph, root),
            compiled: Vec::new(),
            fingerprint: Some(compiled.fingerprints[root]),
        })
        .collect();
    ManyOutput { each, problem: None, reported: compiled.reported, compiled: compiled.compiled }
}

/// `root` and everything it depends on, compiled, dependencies first: or
/// nothing, if any of them could not be.
fn program_of(graph: &PackageGraph, compiled: &Compiled, root: usize) -> Vec<CompiledPackage> {
    let ids = graph.closure(root);
    ids.iter().map(|&id| compiled.packages[id].clone()).collect::<Option<Vec<_>>>().unwrap_or_default()
}

/// Where a build whose `target` is `package`'s keeps compiled packages for
/// the next one: none for a lone file, which has no `target`.
fn cache_for(package: &Option<(PathBuf, String)>, profile: Profile) -> Option<Cache> {
    package.as_ref().and_then(|(root, _)| Cache::new(root, profile))
}

/// [`discover`], with a resolver of the caller's: how a test fetches into a
/// cache of its own, and how `idyll update` re-resolves.
pub fn discover_with(
    entries: &[&Path],
    resolver: &mut crate::package::Resolver,
) -> Result<PackageGraph, Diagnostic> {
    // A package inside a workspace it is not a member of would build with the
    // wrong profiles into the wrong `target`: say so instead.
    // What the workspace's own manifest has to say is said too, whether or not
    // its root is a package of this build.
    let mut warnings: Vec<String> = Vec::new();
    for entry in entries {
        match Workspace::find(entry) {
            Ok(None) => {}
            Ok(Some(ws)) => warnings.extend(ws.manifest.warnings_in(&ws.root)),
            Err(msg) => return Err(Diagnostic { msg, filename: entry.display().to_string(), label: String::new() }),
        }
    }
    // Dependencies are resolved against the lockfile, and what was resolved is
    // written back -- so a first build pins what it found, and every build
    // after it uses those commits until `idyll update` says otherwise.
    let lock_dir = crate::lock::dir_for(entries.first().copied().unwrap_or(Path::new(".")));
    let graph = PackageGraph::build_all_with(entries, resolver);
    // Said before anything is compiled, so that a manifest on its way out is
    // seen whether or not the build goes on to succeed.
    warnings.extend(graph.as_ref().map_or(&resolver.warnings[..], |g| g.warnings()).iter().cloned());
    let mut said: Vec<&String> = Vec::new();
    for w in &warnings {
        if !said.contains(&w) {
            status::warning(w);
            said.push(w);
        }
    }
    let graph = graph?;
    if !resolver.seen.is_empty() {
        // What was not seen is only out of date if everything was looked at:
        // the members left out of a build share this lockfile.
        let whole = !matches!(entries.first().map(|e| Workspace::find(e)), Some(Ok(Some(ws))) if !ws.is_whole(entries));
        if whole {
            resolver.lock.retain(&resolver.seen);
        }
        // `--locked` is a promise that the lockfile is left as it is: a build
        // that would rewrite it stops instead.
        if resolver.locked {
            if resolver.lock.would_change(&lock_dir) {
                return Err(Diagnostic {
                    msg: crate::lock::changed("what this build resolved"),
                    filename: lock_dir.join(crate::lock::FILE).display().to_string(),
                    label: String::new(),
                });
            }
        } else if let Err(e) = resolver.lock.save(&lock_dir) {
            status::warning(format!("could not write {}: {e}", crate::lock::FILE));
        }
    }
    Ok(graph)
}

/// Where package `id` of `graph` keeps its `target` directory, and its name:
/// its own directory, or its workspace's root. A lone `.idl` file is compiled
/// as a package of one, but has no directory of its own to keep one in.
fn target_of(graph: &PackageGraph, id: usize) -> Option<(PathBuf, String)> {
    let pkg = &graph.packages[id];
    if !pkg.root.is_dir() {
        return None;
    }
    let dir = match Workspace::find(&pkg.root) {
        Ok(Some(ws)) => ws.root,
        _ => pkg.root.clone(),
    };
    Some((dir, pkg.name.clone()))
}

/// A package's dependencies, compiled -- read back from the cache where
/// they are unchanged -- and the package itself left for its caller to read
/// some other way: what the editor's commands check a file against
/// ([`crate::editor`]). Nothing is fetched: a dependency that is not on disk
/// already is a problem, reported as a build's would be.
pub struct Dependencies {
    /// the package, as the graph found it
    pub package: crate::package::Package,
    /// everything it depends on, directly or not, compiled, each after
    /// those it depends on
    pub all: Vec<CompiledPackage>,
    /// what it depends on directly, by the name it calls each, with where
    /// that is in `all`
    pub direct: Vec<(String, usize)>,
    /// the first unique the package may name its own things with
    pub first_unique: usize,
    /// what compiling the dependencies said
    pub reported: Vec<Reported>,
}

/// Fetch what the package at `entry` depends on into the cache, as a build
/// would, so that [`dependencies`], which never fetches, finds it there.
/// `--offline` and `--locked` hold as for a build; the lockfile is read, not
/// written.
pub fn fetch_dependencies(entry: &Path) -> Result<(), Diagnostic> {
    let lock_dir = crate::lock::dir_for(entry);
    let mut resolver = crate::package::Resolver::for_entry(&lock_dir);
    PackageGraph::build_all_with(&[entry], &mut resolver).map(|_| ())
}

/// The package at `entry` with its dependencies compiled, offline: see
/// [`Dependencies`].
pub fn dependencies(entry: &Path, profile: Profile) -> Result<Dependencies, Diagnostic> {
    let lock_dir = crate::lock::dir_for(entry);
    let mut resolver = crate::package::Resolver::for_entry(&lock_dir).offline();
    let mut graph = PackageGraph::build_all_with(&[entry], &mut resolver)?;
    configure(&mut graph, &BuildConfig::from(profile), entry, false)?;
    let root = graph.root();
    let cache = cache_for(&target_of(&graph, root), profile);
    let compiled = compile_graph_with(&graph, &Options { debug: false, style: idyllic_diagnostics::OutputStyle::PLAIN, live: false }, cache.as_ref(), None, Some(root));
    let closure: Vec<usize> = graph.closure(root).into_iter().filter(|&id| id != root).collect();
    let mut all = Vec::new();
    for &id in &closure {
        match &compiled.packages[id] {
            Some(cp) => all.push(cp.clone()),
            None => {
                let pkg = &graph.packages[id];
                return Err(Diagnostic {
                    msg: format!("{} does not compile", pkg.name),
                    filename: pkg.origin.clone(),
                    label: String::new(),
                });
            }
        }
    }
    let package = graph.packages[root].clone();
    let direct = package
        .deps
        .iter()
        .zip(&package.dep_names)
        .map(|(d, alias)| (alias.clone(), closure.iter().position(|id| id == d).expect("a dependency is in the closure")))
        .collect();
    Ok(Dependencies { package, all, direct, first_unique: compiled.floors[root], reported: compiled.reported })
}

/// Every package of a graph, compiled.
struct Compiled {
    /// Indexed by package id; `None` for one that could not be compiled, or
    /// depends on one that could not.
    packages: Vec<Option<CompiledPackage>>,
    reported: Vec<Reported>,
    /// Which were compiled rather than read back from the cache.
    compiled: Vec<String>,
    /// Each package's fingerprint, by id: see [`incremental::fingerprint`].
    fingerprints: Vec<u64>,
    /// The first unique each package names its own things with, by id.
    floors: Vec<usize>,
}

/// Who each package of `graph` is, for keeping its compiled self under:
/// `name@version`, which tells two copies of one package apart. Two copies
/// of the *same* version -- the same package from two places -- take where
/// they came from as well, since nothing else distinguishes them.
fn identities(graph: &PackageGraph) -> Vec<String> {
    let plain: Vec<String> = graph.packages.iter().map(|p| p.ident()).collect();
    graph
        .packages
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let shared = plain.iter().enumerate().any(|(j, other)| j != i && *other == plain[i]);
            if shared {
                let mut h: u64 = 0xcbf2_9ce4_8422_2325;
                for b in p.origin.bytes() {
                    h ^= u64::from(b);
                    h = h.wrapping_mul(0x0100_0000_01b3);
                }
                format!("{}#{:08x}", plain[i], h as u32)
            } else {
                plain[i].clone()
            }
        })
        .collect()
}

/// Compile every package of `graph`, dependencies first -- reading back from
/// `cache` each one whose inputs are what they were when it was saved.
fn compile_graph(graph: &PackageGraph, opts: &Options, cache: Option<&Cache>) -> Compiled {
    compile_graph_testing(graph, opts, cache, None)
}

/// [`compile_graph`]; with `tests`, the root package's program is its tests
/// (`idyll test`), compiled afresh and not kept, since it is no build of the
/// package another could reuse.
fn compile_graph_testing(graph: &PackageGraph, opts: &Options, cache: Option<&Cache>, tests: Option<&pipeline::TestSelection>) -> Compiled {
    compile_graph_with(graph, opts, cache, tests, None)
}

/// [`compile_graph_testing`], leaving out the package `skip`: it is given
/// the first unique it would have had, and nothing else.
fn compile_graph_with(
    graph: &PackageGraph,
    opts: &Options,
    cache: Option<&Cache>,
    tests: Option<&pipeline::TestSelection>,
    skip: Option<usize>,
) -> Compiled {
    compile_graph_debugged(graph, opts, cache, tests, skip, false)
}

/// [`compile_graph_with`]; with `debug_info`, every package built to be
/// debugged (see [`build_debuggable`]).
fn compile_graph_debugged(
    graph: &PackageGraph,
    opts: &Options,
    cache: Option<&Cache>,
    tests: Option<&pipeline::TestSelection>,
    skip: Option<usize>,
    debug_info: bool,
) -> Compiled {
    let n = graph.packages.len();
    // Each package's uniques are its own, not only apart from its own
    // dependencies': two packages beside each other would otherwise share
    // them, and one program holding both -- a package depending on each, or a
    // workspace -- would have one stand for the other. Each has the slot of its
    // place in the order, whatever the packages before it came to, so that it
    // is named the same whichever of them finishes first (see
    // `incremental::slot`).
    let mut floors = vec![0usize; n];
    for (place, &pid) in graph.order().iter().enumerate() {
        floors[pid] = incremental::slot(place);
    }
    let idents = identities(graph);
    let job = GraphJob { graph, opts, cache, tests, debug_info, idents: &idents, floors: &floors, parallel_parts: graph.jobs.parallel_parts };
    let mut packages: Vec<Option<CompiledPackage>> = (0..n).map(|_| None).collect();
    let mut fingerprints = vec![0u64; n];
    // what each package said and whether it was compiled, by id: put in the
    // build's order once they are all done, whichever finished first
    let mut said: Vec<Option<Reported>> = (0..n).map(|_| None).collect();
    let mut was_compiled = vec![false; n];
    let mut took: Vec<Option<std::time::Duration>> = vec![None; n];
    let started = std::time::Instant::now();

    // The bar counts every package in the graph. One found up to date moves it
    // on without a line of its own, as cargo does with a crate that is fresh.
    let mut bar = status::Building::new(graph.order().len());
    // (a package is compiled only once what it depends on is: those that
    // depend on one that did not compile are not)
    let ready = |pid: usize, packages: &[Option<CompiledPackage>]| -> bool {
        graph.closure(pid).into_iter().filter(|&id| id != pid).all(|id| packages[id].is_some())
    };
    if graph.jobs.jobs <= 1 || graph.order().len() <= 1 {
        // one at a time, here
        for &pid in graph.order() {
            bar.step();
            if Some(pid) == skip {
                continue;
            }
            let dep_prints: Vec<u64> = graph.packages[pid].deps.iter().map(|&d| fingerprints[d]).collect();
            fingerprints[pid] = incremental::fingerprint(&graph.packages[pid], &dep_prints, floors[pid]);
            if !ready(pid, &packages) {
                continue;
            }
            let closure: Vec<usize> = graph.closure(pid).into_iter().filter(|&id| id != pid).collect();
            let all: Vec<&CompiledPackage> = closure.iter().map(|&id| packages[id].as_ref().expect("ready")).collect();
            let by_id = |d: usize| packages[d].as_ref().expect("topological order");
            let built = job.build(pid, &all, by_id, fingerprints[pid], &dep_prints, &mut |name| bar.working_on(name));
            fingerprints[pid] = built.fingerprint;
            said[pid] = built.said;
            was_compiled[pid] = built.compiled;
            took[pid] = built.took;
            packages[pid] = built.package;
        }
    } else {
        compile_at_once(&job, skip, &mut packages, &mut fingerprints, &mut said, &mut was_compiled, &mut took, &mut bar);
    }
    drop(bar);
    if graph.jobs.timings {
        // (one at a time, or as many at once as there were threads)
        let jobs = if graph.jobs.jobs <= 1 || graph.order().len() <= 1 { 1 } else { graph.jobs.jobs.min(graph.order().len()) };
        let each: Vec<(String, std::time::Duration)> = graph
            .order()
            .iter()
            .filter_map(|&pid| {
                let pkg = &graph.packages[pid];
                let version = pkg.version.as_deref().map(|v| format!(" v{v}")).unwrap_or_default();
                took[pid].map(|d| (format!("{}{version}", pkg.name), d))
            })
            .collect();
        status::timings(&each, started.elapsed(), jobs);
    }
    let mut reported = Vec::new();
    let mut compiled = Vec::new();
    for &pid in graph.order() {
        if was_compiled[pid] {
            compiled.push(graph.packages[pid].name.clone());
        }
        if let Some(r) = said[pid].take() {
            reported.push(r);
        }
    }
    Compiled { packages, reported, compiled, fingerprints, floors }
}

/// What compiling every package of a graph needs, whichever package and
/// wherever it is compiled.
struct GraphJob<'a> {
    graph: &'a PackageGraph,
    opts: &'a Options,
    cache: Option<&'a Cache>,
    tests: Option<&'a pipeline::TestSelection>,
    debug_info: bool,
    idents: &'a [String],
    floors: &'a [usize],
    parallel_parts: bool,
}

/// One package, compiled or read back.
struct Built<P> {
    /// it, if it compiled with no error
    package: Option<P>,
    /// its fingerprint, with what it embedded
    fingerprint: u64,
    /// what compiling it said, if anything
    said: Option<Reported>,
    /// whether it was compiled rather than read back
    compiled: bool,
    /// how long compiling it took, if it was compiled
    took: Option<std::time::Duration>,
}

impl GraphJob<'_> {
    /// The package `pid`, read back from the cache if its `fingerprint` is
    /// there, or else compiled against `all`, everything it depends on in the
    /// order they are linked, and `by_id`, each package by its id.
    fn build<'p>(
        &self,
        pid: usize,
        all: &[&'p CompiledPackage],
        by_id: impl Fn(usize) -> &'p CompiledPackage,
        fingerprint: u64,
        dep_prints: &[u64],
        starting: &mut dyn FnMut(&str),
    ) -> Built<CompiledPackage> {
        let pkg = &self.graph.packages[pid];
        let floor = self.floors[pid];
        let testing = self.tests.filter(|_| pid == self.graph.root());
        let reused = self.cache.filter(|_| testing.is_none()).and_then(|c| c.load(&self.idents[pid], fingerprint));
        let mut took = None;
        let (cp, said, compiled) = match reused {
            // what compiling it said, said again
            Some((cp, (warnings, sources))) => {
                let said = (!warnings.is_empty()).then(|| Reported { package: pkg.name.clone(), diagnostics: warnings, sources });
                (Some(cp), said, false)
            }
            None => {
                let version = pkg.version.as_deref().map(|v| format!(" v{v}")).unwrap_or_default();
                status::status("Compiling", format!("{}{version} ({})", pkg.name, pkg.origin));
                starting(&pkg.name);
                // every dependency by the name *this* package calls it, which
                // is what its `use` lines say and need not be what it calls
                // itself
                let direct: Vec<(&str, &CompiledPackage)> = pkg.deps.iter().zip(&pkg.dep_names).map(|(&d, alias)| (alias.as_str(), by_id(d))).collect();
                // its parts compiled before, whose inputs did not change
                let parts = self.cache.map(|cache| incremental::Parts { cache, ident: self.idents[pid].clone(), salt: incremental::parts_salt(pkg, dep_prints, floor) });
                let deps = Deps {
                    all,
                    direct: &direct,
                    first_unique: floor,
                    parts: parts.as_ref().map(|p| p as &dyn pipeline::PartStore),
                    tests: testing,
                    extracting: false,
                    debug_info: self.debug_info.then_some(pkg.root.as_path()),
                    parallel_parts: self.parallel_parts,
                };
                // Every package is compiled as a program, its `main` to be
                // run, whether or not it is the one asked for: what a
                // dependent links is only its definitions, and one compiled
                // package serves both.
                let started = std::time::Instant::now();
                let out = pipeline::check_package_with(&pkg.source(), deps, self.opts, true);
                took = Some(started.elapsed());
                let has_errors = out.has_errors();
                let cp = out.checked.and_then(|c| c.compiled).filter(|_| !has_errors);
                let said = (out.diagnostics, out.sources);
                // Saved with no error, warnings and all: they are said again
                // when it is read back. (A dependency with an error is never
                // read back, nor is this compiled against it.)
                if let (Some(cp), None, Some(cache)) = (&cp, testing, self.cache) {
                    cache.store(&self.idents[pid], cp, &said, fingerprint);
                }
                let said = (!said.0.is_empty()).then(|| Reported { package: pkg.name.clone(), diagnostics: said.0, sources: said.1 });
                (cp, said, true)
            }
        };
        // what it embedded is part of it as its dependents and its
        // executable see it: a file edited makes them a change too
        let fingerprint = cp.as_ref().map_or(fingerprint, |cp| incremental::with_embedded(fingerprint, cp));
        Built { package: cp, fingerprint, said, compiled, took }
    }
}

/// Every package of `job`'s graph compiled on a pool of `jobs` threads,
/// each package handed to one once the packages it depends on are compiled:
/// what [`compile_graph`] does with more than one job. A package is given to
/// a thread as bytes, and comes back as bytes (see [`crate::jobs`]).
#[allow(clippy::too_many_arguments)]
fn compile_at_once(
    job: &GraphJob<'_>,
    skip: Option<usize>,
    packages: &mut [Option<CompiledPackage>],
    fingerprints: &mut [u64],
    said: &mut [Option<Reported>],
    was_compiled: &mut [bool],
    took: &mut [Option<std::time::Duration>],
    bar: &mut status::Building,
) {
    use std::sync::{mpsc, Arc, Mutex};
    let graph = job.graph;
    let n = graph.packages.len();
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum State {
        Waiting,
        Running,
        Done,
    }
    struct Job {
        pid: usize,
        fingerprint: u64,
        dep_prints: Vec<u64>,
        /// everything it depends on, in the order they are linked
        deps: Vec<(usize, Arc<Vec<u8>>)>,
    }
    let mut state = vec![State::Waiting; n];
    let mut bytes: Vec<Option<Arc<Vec<u8>>>> = vec![None; n];
    let workers = graph.jobs.jobs.min(graph.order().len()).max(1);
    std::thread::scope(|s| {
        let (jobs, taken) = mpsc::channel::<Job>();
        let taken = Arc::new(Mutex::new(taken));
        let (finished, results) = mpsc::channel::<(usize, std::thread::Result<Built<Vec<u8>>>)>();
        for _ in 0..workers {
            let taken = Arc::clone(&taken);
            let finished = finished.clone();
            std::thread::Builder::new()
                .name("idyll-build".into())
                .stack_size(crate::jobs::WORKER_STACK)
                .spawn_scoped(s, move || {
                    // each package it has been given, read back once
                    let mut have: std::collections::HashMap<usize, CompiledPackage> = std::collections::HashMap::new();
                    loop {
                        let next = taken.lock().unwrap_or_else(|e| e.into_inner()).recv();
                        let Ok(Job { pid, fingerprint, dep_prints, deps }) = next else { break };
                        let built = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            for (id, b) in &deps {
                                have.entry(*id).or_insert_with(|| postcard::from_bytes(b).expect("a compiled package reads back"));
                            }
                            let all: Vec<&CompiledPackage> = deps.iter().map(|(id, _)| &have[id]).collect();
                            let built = job.build(pid, &all, |d| &have[&d], fingerprint, &dep_prints, &mut |_| ());
                            let package = built.package.map(|cp| postcard::to_allocvec(&cp).expect("a compiled package serializes"));
                            Built { package, fingerprint: built.fingerprint, said: built.said, compiled: built.compiled, took: built.took }
                        }));
                        if finished.send((pid, built)).is_err() {
                            break;
                        }
                    }
                })
                .expect("a thread starts");
        }
        drop(finished);
        let mut running = 0;
        loop {
            // every package whose dependencies are done: passed over if it is
            // the one to leave out or one of them did not compile, or else
            // handed to a thread
            let mut moved = true;
            while moved {
                moved = false;
                for &pid in graph.order() {
                    let pkg = &graph.packages[pid];
                    if state[pid] != State::Waiting || pkg.deps.iter().any(|&d| state[d] != State::Done) {
                        continue;
                    }
                    moved = true;
                    state[pid] = State::Done;
                    if Some(pid) == skip {
                        bar.step();
                        continue;
                    }
                    let dep_prints: Vec<u64> = pkg.deps.iter().map(|&d| fingerprints[d]).collect();
                    let fingerprint = incremental::fingerprint(pkg, &dep_prints, job.floors[pid]);
                    fingerprints[pid] = fingerprint;
                    let closure: Vec<usize> = graph.closure(pid).into_iter().filter(|&id| id != pid).collect();
                    let deps: Option<Vec<(usize, Arc<Vec<u8>>)>> = closure.iter().map(|&id| bytes[id].clone().map(|b| (id, b))).collect();
                    let Some(deps) = deps else {
                        // (what it depends on was not compiled, which has
                        // said why)
                        bar.step();
                        continue;
                    };
                    state[pid] = State::Running;
                    bar.working_on(&pkg.name);
                    jobs.send(Job { pid, fingerprint, dep_prints, deps }).expect("the threads wait for packages");
                    running += 1;
                }
            }
            if running == 0 {
                break;
            }
            let (pid, built) = results.recv().expect("a thread answers");
            let built = built.unwrap_or_else(|panicked| std::panic::resume_unwind(panicked));
            running -= 1;
            state[pid] = State::Done;
            bar.step();
            fingerprints[pid] = built.fingerprint;
            said[pid] = built.said;
            was_compiled[pid] = built.compiled;
            took[pid] = built.took;
            if let Some(b) = built.package {
                packages[pid] = Some(postcard::from_bytes(&b).expect("a compiled package reads back"));
                bytes[pid] = Some(Arc::new(b));
            }
        }
        drop(jobs);
    });
}

