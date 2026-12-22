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
    for entry in entries {
        if let Err(msg) = Workspace::find(entry) {
            return Err(Diagnostic { msg, filename: entry.display().to_string(), label: String::new() });
        }
    }
    // Dependencies are resolved against the lockfile, and what was resolved is
    // written back -- so a first build pins what it found, and every build
    // after it uses those commits until `idyll update` says otherwise.
    let lock_dir = crate::lock::dir_for(entries.first().copied().unwrap_or(Path::new(".")));
    let graph = PackageGraph::build_all_with(entries, resolver)?;
    // Said before anything is compiled, so that a manifest on its way out is
    // seen whether or not the build goes on to succeed.
    for w in graph.warnings() {
        status::warning(w);
    }
    if !resolver.seen.is_empty() {
        // What was not seen is only out of date if everything was looked at:
        // the members left out of a build share this lockfile.
        let whole = !matches!(entries.first().map(|e| Workspace::find(e)), Some(Ok(Some(ws))) if !ws.is_whole(entries));
        if whole {
            resolver.lock.retain(&resolver.seen);
        }
        if let Err(e) = resolver.lock.save(&lock_dir) {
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
    let mut floors = vec![0usize; n];
    let mut packages: Vec<Option<CompiledPackage>> = (0..n).map(|_| None).collect();
    let mut fingerprints = vec![0u64; n];
    let mut compiled = Vec::new();
    let mut reported = Vec::new();
    // Each package's uniques start above every package compiled before it,
    // not only above its own dependencies: two packages beside each other
    // would otherwise share them, and one program holding both -- a package
    // depending on each, or a workspace -- would have one stand for the
    // other. On a slot boundary, so that one package growing does not move
    // the uniques of every package after it, which would make each of them a
    // change.
    // The first slot is above the builtins' and the prelude's uniques, which
    // are the same in every package.
    let mut floor = incremental::ID_CHUNK;
    let idents = identities(graph);

    // The bar counts every package in the graph. One found up to date moves it
    // on without a line of its own, as cargo does with a crate that is fresh.
    let mut bar = status::Building::new(graph.order().len());
    for &pid in graph.order() {
        floors[pid] = floor;
        if Some(pid) == skip {
            bar.step();
            continue;
        }
        let pkg = &graph.packages[pid];
        let dep_prints: Vec<u64> = pkg.deps.iter().map(|&d| fingerprints[d]).collect();
        let fingerprint = incremental::fingerprint(pkg, &dep_prints, floor);
        fingerprints[pid] = fingerprint;
        bar.step();
        // what it depends on, directly or not, in the order they are linked
        let closure: Vec<usize> = graph.closure(pid).into_iter().filter(|&id| id != pid).collect();
        let Some(all) = closure.iter().map(|&id| packages[id].as_ref()).collect::<Option<Vec<&CompiledPackage>>>()
        else {
            // (what it depends on was not compiled, which has said why) It
            // keeps its slot all the same, so that the packages after it
            // start where they did and are not compiled again for it.
            floor = incremental::align(floor + 1);
            continue;
        };
        let testing = tests.filter(|_| pid == graph.root());
        let reused = cache.filter(|_| testing.is_none()).and_then(|c| c.load(&idents[pid], fingerprint));
        let cp = match reused {
            Some((cp, (warnings, sources))) => {
                // what compiling it said, said again
                if !warnings.is_empty() {
                    reported.push(Reported { package: pkg.name.clone(), diagnostics: warnings, sources });
                }
                cp
            }
            None => {
                let version = pkg.version.as_deref().map(|v| format!(" v{v}")).unwrap_or_default();
                status::status("Compiling", format!("{}{version} ({})", pkg.name, pkg.origin));
                bar.working_on(&pkg.name);
                // every dependency by the name *this* package calls it, which
                // is what its `use` lines say and need not be what it calls
                // itself
                let direct: Vec<(&str, &CompiledPackage)> = pkg
                    .deps
                    .iter()
                    .zip(&pkg.dep_names)
                    .map(|(&d, alias)| (alias.as_str(), packages[d].as_ref().expect("topological order")))
                    .collect();
                // its parts compiled before, whose inputs did not change
                let parts = cache.map(|cache| incremental::Parts {
                    cache,
                    ident: idents[pid].clone(),
                    salt: incremental::parts_salt(pkg, &dep_prints, floor),
                });
                let deps = Deps {
                    all: &all,
                    direct: &direct,
                    first_unique: floor,
                    parts: parts.as_ref().map(|p| p as &dyn pipeline::PartStore),
                    tests: testing,
                    extracting: false,
                    debug_info: debug_info.then_some(pkg.root.as_path()),
                };
                // Every package is compiled as a program, its `main` to be
                // run, whether or not it is the one asked for: what a
                // dependent links is only its definitions, and one compiled
                // package serves both.
                let out = pipeline::check_package_with(&pkg.source(), deps, opts, true);
                compiled.push(pkg.name.clone());
                let has_errors = out.has_errors();
                let cp = out.checked.and_then(|c| c.compiled);
                let said = (out.diagnostics, out.sources);
                let cp = match cp {
                    Some(cp) if !has_errors => cp,
                    // Its slot too: what it would have named its things with,
                    // as far as it got.
                    failed => {
                        let end = failed.map_or(0, |cp| cp.uniques.end);
                        floor = incremental::align(end.max(floor + 1));
                        if !said.0.is_empty() {
                            reported.push(Reported { package: pkg.name.clone(), diagnostics: said.0, sources: said.1 });
                        }
                        continue;
                    }
                };
                // Saved with no error, warnings and all: they are said again
                // when it is read back. (A dependency with an error is never
                // read back, nor is this compiled against it.)
                if testing.is_none()
                    && let Some(cache) = cache
                {
                    cache.store(&idents[pid], &cp, &said, fingerprint);
                }
                if !said.0.is_empty() {
                    reported.push(Reported { package: pkg.name.clone(), diagnostics: said.0, sources: said.1 });
                }
                cp
            }
        };
        floor = incremental::align(floor.max(cp.uniques.end));
        // what it embedded is part of it as its dependents and its
        // executable see it: a file edited makes them a change too
        fingerprints[pid] = incremental::with_embedded(fingerprint, &cp);
        packages[pid] = Some(cp);
    }
    drop(bar);
    Compiled { packages, reported, compiled, fingerprints, floors }
}

