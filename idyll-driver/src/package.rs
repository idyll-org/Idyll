//! The unit of compilation is a **package**: a directory of modules plus a list of
//! dependency packages. Modules inside one package may refer to each other freely
//! (mutual recursion is fine); packages form a DAG and may not — a dependency cycle
//! is a hard error, exactly like cargo crates.
//!
//! Discovery is filesystem-based. A package root optionally carries a
//! `Idyll.toml` manifest, in a Cargo-like format:
//!
//! ```toml
//! [package]
//! name = "demo"
//! version = "0.1.0"
//!
//! [dependencies]
//! util = "../util"                 # bare string = path
//! shared = { path = "../shared" }  # inline table with `path`
//! ```
//!
//! `[package]` name/version may also be given at the top level, and the legacy
//! file name `Idyll.pkg` is still accepted. Without a manifest the directory (or
//! single `.idl` file) is a standalone package named after its stem. The
//! prelude is in every package and never needs to be listed.
//!
//! A manifest may also configure the build profiles, which is how a package
//! changes what `--debug` and `--release` mean for it:
//!
//! ```toml
//! [profile.debug]
//! backend = "machine"      # "machine" | "native"
//!
//! [profile.release]
//! backend = "glade"
//! ```
//!
//! `backend` says which of Idyll's runtimes runs the program: Glade, its
//! bytecode (`"glade"`, debug's), or Silo, which builds an executable
//! (`"silo"`, release's).
//!
//! Only the keys that are present are overridden; the rest keep the profile's
//! built-in meaning (see [`crate::Profile`]). A command-line flag wins over
//! both. A profile's `cfg = "fast, feature=gpu"` turns those `@cfg` flags on
//! in every package it builds, as `--cfg` does.
//!
//! **Features** are the `@cfg` flags a package offers those that build it,
//! as Cargo's are: `[features]` names each, with the other features of the
//! package it turns on, and `default` the ones on unless a build says not.
//! A dependency says which of another's it wants:
//!
//! ```toml
//! [features]
//! default = ["round"]
//! round = []
//! fancy = ["round"]
//!
//! [dependencies]
//! shapes = { path = "../shapes", features = ["fancy"], default-features = false }
//! ```
//!
//! Which are on is worked out over the whole build (see
//! [`crate::pipeline::configure`]): a feature is on for a package when
//! anything in the build asks for it.
//!
//! Several packages can share one root manifest as a **workspace** -- one
//! `target`, one set of profiles, versions and dependencies written once. A
//! member takes those with `version.workspace = true` and
//! `util = { workspace = true }`; see [`crate::workspace`].

use idyllic::naming;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub type PackageId = usize;

/// What stopped a build before anything was compiled: a manifest, a
/// dependency, a module that could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub msg: String,
    /// the file it is about
    pub filename: String,
    /// what about it
    pub label: String,
}

#[derive(Debug, Clone)]
pub struct ModuleSource {
    /// Dotted path from the package's source root; empty for the root module.
    pub path: Vec<String>,
    pub name: String,
    /// The file it was read from, and what it says.
    pub file: String,
    pub text: String,
}

/// Which commit of a git dependency to build.
///
/// Only [`GitRef::Rev`] names one outright. A branch moves, and a tag *can* be
/// moved, which is why what was resolved is written to the lockfile rather than
/// worked out afresh on every build.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum GitRef {
    /// Whatever the remote's `HEAD` points at -- its default branch.
    #[default]
    Default,
    Branch(String),
    Tag(String),
    /// A commit, which cannot mean anything else later.
    Rev(String),
    /// `version = "1.2.0"`: the newest release the repository has tagged that
    /// does not break that one. Which release that is depends on what else the
    /// build wants, so it is decided while resolving rather than here.
    Version(crate::semver::Req),
}

impl GitRef {
    /// How this reads in a manifest and a lock entry: `branch=main`, `tag=v1`.
    pub fn written(&self) -> Option<String> {
        match self {
            GitRef::Default => None,
            GitRef::Branch(b) => Some(format!("branch={b}")),
            GitRef::Tag(t) => Some(format!("tag={t}")),
            GitRef::Rev(r) => Some(format!("rev={r}")),
            // The requirement, not the release it resolved to: this is how a
            // lock entry is found again, and a resolution that moved within
            // the requirement must still find the entry it is replacing.
            GitRef::Version(req) => Some(format!("version={req}")),
        }
    }

    /// What to ask `git` to fetch.
    pub fn refspec(&self) -> &str {
        match self {
            GitRef::Default => "HEAD",
            GitRef::Branch(b) => b,
            GitRef::Tag(t) => t,
            GitRef::Rev(r) => r,
            // A requirement is resolved to a tag before anything is fetched
            // for it; `refspec` is never reached with one.
            GitRef::Version(_) => "HEAD",
        }
    }
}

/// Where a dependency's source is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DepSource {
    /// `util = { path = "../util" }` -- a directory, relative to the manifest,
    /// or absolute for one inherited from a workspace.
    Path(PathBuf),
    /// `json = { git = "https://github.com/…", tag = "v1.2.0" }`
    Git { url: String, reference: GitRef },
}

/// One entry of `[dependencies]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dependency {
    pub name: String,
    pub source: DepSource,
    /// `features = ["fancy"]`: the dependency's features this package wants
    pub features: Vec<String>,
    /// `default-features = false` says no to its `default` ones
    pub default_features: bool,
}

/// Which of a package's features something in the build asks for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FeatureAsk {
    pub features: Vec<String>,
    pub default_features: bool,
    /// every feature the package has: `--all-features`
    pub all: bool,
}

#[derive(Debug, Clone)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    /// Each dependency, in the order it was written.
    pub deps: Vec<Dependency>,
    /// What is wrong with the manifest but not wrong enough to stop the build:
    /// a spelling on its way out, say. Printed once, by whoever built it.
    pub warnings: Vec<String>,
    /// `[profile.<name>]` sections, keyed by profile name.
    pub profiles: HashMap<String, ProfileConfig>,
    /// `[features]`: each feature, with the other features it turns on;
    /// `default` among them, if the manifest says which are on by default.
    pub features: std::collections::BTreeMap<String, Vec<String>>,
    /// Whether the manifest describes a package. Only a workspace's root
    /// manifest can say no: one with a `[workspace]` and no `[package]` is
    /// *virtual*, the members' and nobody else's.
    pub is_package: bool,
    /// The `[workspace]` sections, when this is a workspace's root.
    pub workspace: Option<WorkspaceManifest>,
    /// What is wrong with it, beyond what a line-based reader skips: something
    /// inherited from a workspace that does not have it.
    pub problems: Vec<String>,
    /// `[build]`: how much of a build runs at once (see [`crate::jobs`]).
    pub build: crate::jobs::BuildSection,
    /// `[lint]`: the lints `idyll lint` leaves out, and those it fails on
    /// (see [`crate::lint`]).
    pub lint: LintSection,
}

/// What a manifest's `[lint]` says: `allow = ["ctor-prefix"]`,
/// `deny = ["guards"]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LintSection {
    pub allow: Vec<String>,
    pub deny: Vec<String>,
}

/// What a workspace's root manifest says about the workspace -- see
/// [`crate::workspace`].
#[derive(Debug, Clone, Default)]
pub struct WorkspaceManifest {
    /// `members = ["app", "libs/*"]`: directories, relative to the root, where
    /// `*` and `?` match within one path segment.
    pub members: Vec<String>,
    /// Directories under the root that are not members, even when a pattern
    /// or a path dependency would make them one.
    pub exclude: Vec<String>,
    /// What a command run at the root means when no package is named.
    pub default_members: Vec<String>,
    /// `[workspace.package]` `version`, for `version.workspace = true`.
    pub version: Option<String>,
    /// `[workspace.dependencies]`, for `name = { workspace = true }`. A path
    /// in one is relative to the workspace root, not to the member.
    pub deps: Vec<Dependency>,
}

/// What one `[profile.<name>]` section says.
///
/// Every field is optional, and absent means "whatever that profile already
/// meant" — a manifest that only wants a different backend in release builds
/// says exactly that and inherits the rest.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProfileConfig {
    /// How the program runs -- see [`crate::profile::Backend`].
    pub backend: Option<crate::profile::Backend>,
    /// `profile = true`: sample every `idyll run` on Glade, and write folded
    /// stacks to `target/<profile>/profile.folded` -- what `--profile-to`
    /// asks of one run.
    pub sample: Option<bool>,
    /// `cfg = "fast, feature=gpu"`: the `@cfg` flags it turns on, in every
    /// package of the build but the standard library
    pub cfg: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Package {
    pub id: PackageId,
    pub name: String,
    /// The manifest's `version`. A lone file has no manifest, and so no
    /// version to report.
    pub version: Option<String>,
    /// Where the package came from, as a build reports it: its directory, or
    /// for a git dependency the repository and commit.
    pub origin: String,
    pub root: PathBuf,
    pub modules: Vec<ModuleSource>,
    pub deps: Vec<PackageId>,
    /// What this package calls each of its dependencies -- the key in its
    /// `[dependencies]`, which is not always what the dependency calls itself.
    /// Parallel to `deps`.
    pub dep_names: Vec<String>,
    /// Which of each dependency's features this package wants. Parallel to
    /// `deps`.
    pub dep_features: Vec<FeatureAsk>,
    /// Its `[features]`, as its manifest has them.
    pub features: std::collections::BTreeMap<String, Vec<String>>,
    /// What its `@cfg`s are tested against, once the build has worked out
    /// its flags and features (see [`crate::pipeline::configure`]): until
    /// then, this system's debug build, with no flags.
    pub cfg: idyllic_parser::Cfg,
}

impl Package {
    /// Who the package is, for naming the types and effects it declares.
    ///
    /// Two copies of one package at different versions are different packages,
    /// and their types are different types, so the version is part of who it
    /// is. A package with no manifest has only its name.
    pub fn ident(&self) -> String {
        match &self.version {
            Some(v) => format!("{}@{v}", self.name),
            None => self.name.to_string(),
        }
    }

    /// The package as the compiler takes it: its name, and its modules, the
    /// root first.
    pub fn source(&self) -> idyllic::pipeline::PackageSource {
        let mut modules: Vec<&ModuleSource> = self.modules.iter().collect();
        modules.sort_by_key(|m| !m.path.is_empty());
        idyllic::pipeline::PackageSource {
            name: self.name.clone(),
            version: self.version.clone(),
            linear: false,
            modules: modules
                .into_iter()
                .map(|m| idyllic::pipeline::ModuleFile {
                    path: m.path.clone(),
                    file: m.file.clone(),
                    text: m.text.clone(),
                })
                .collect(),
            cfg: self.cfg.clone(),
            root: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PackageGraph {
    pub packages: Vec<Package>,
    /// Topological order: every package appears after all of its dependencies.
    order: Vec<PackageId>,
    /// The packages asked for, in the order they were asked for.
    roots: Vec<PackageId>,
    /// What the manifests read along the way had to say that did not stop the
    /// build. Each is reported once, however many packages share a manifest.
    warnings: Vec<String>,
    /// How much of the build runs at once: by default a package per core, a
    /// package's parts one after another (see [`crate::jobs`]); what the
    /// manifest at the root says once the build is configured.
    pub jobs: crate::jobs::Jobs,
}

impl PackageGraph {
    pub fn order(&self) -> &[PackageId] {
        &self.order
    }

    /// What reading the manifests had to say: a spelling on its way out, say.
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// The package asked for -- the first, if several were.
    pub fn root(&self) -> PackageId {
        self.roots[0]
    }

    /// Every package asked for, in the order they were asked for.
    pub fn roots(&self) -> &[PackageId] {
        &self.roots
    }

    /// `root` and everything it depends on, dependencies first.
    pub fn closure(&self, root: PackageId) -> Vec<PackageId> {
        let mut wanted = vec![false; self.packages.len()];
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            if !std::mem::replace(&mut wanted[id], true) {
                stack.extend(&self.packages[id].deps);
            }
        }
        self.order
            .iter()
            .copied()
            .filter(|&id| wanted[id])
            .collect()
    }

    /// Discover the package rooted at `entry` and everything it depends on.
    pub fn build(entry: &Path) -> Result<PackageGraph, Diagnostic> {
        PackageGraph::build_all(&[entry])
    }

    /// Discover several packages and everything they depend on, each package
    /// once however many of them depend on it -- a workspace's members.
    pub fn build_all(entries: &[&Path]) -> Result<PackageGraph, Diagnostic> {
        let mut resolver = Resolver::for_entry(entries.first().copied().unwrap_or(Path::new(".")));
        PackageGraph::build_all_with(entries, &mut resolver)
    }

    /// The same, with control over how dependencies are fetched and what is
    /// pinned. Whoever passes the resolver owns writing the lockfile back.
    pub fn build_all_with(
        entries: &[&Path],
        resolver: &mut Resolver,
    ) -> Result<PackageGraph, Diagnostic> {
        // Resolving a version requirement can change a release something
        // earlier in the walk already resolved against. When it does, the walk
        // is made again from the start, now that the decision is known -- so
        // that one copy of the package serves everything that can share it,
        // and what only a release passed over asked for counts for nothing:
        // not in the lockfile, and not as a reason to stop.
        let locked = resolver.lock.clone();
        let mut tried = Vec::new();
        loop {
            tried.push(resolver.releases.clone());
            resolver.reresolve = false;
            resolver.asks.clear();
            resolver.seen.clear();
            resolver.lock = locked.clone();
            let walked = PackageGraph::walk(entries, resolver);
            if !resolver.reresolve {
                return walked;
            }
            // (there are only so many releases, so either the decisions
            // settle or they come round again)
            if tried.contains(&resolver.releases) {
                return walked.and_then(|_| {
                    Err(Diagnostic {
                        msg: "the releases this build's dependencies ask for do not settle: \
                              each choice of them changes what is asked for"
                            .to_string(),
                        filename: entries.first().map(|e| crate::workspace::shown(e)).unwrap_or_default(),
                        label: String::new(),
                    })
                });
            }
        }
    }

    fn walk(entries: &[&Path], resolver: &mut Resolver) -> Result<PackageGraph, Diagnostic> {
        let mut builder = Builder {
            resolver,
            packages: Vec::new(),
            by_root: HashMap::new(),
            order: Vec::new(),
            stack: Vec::new(),
            warnings: Vec::new(),
            unmet: None,
        };
        let mut roots = Vec::new();
        let mut failed = None;
        for entry in entries {
            match builder.visit(entry) {
                Ok(id) if roots.contains(&id) => {}
                Ok(id) => roots.push(id),
                Err(d) => {
                    failed = Some(d);
                    break;
                }
            }
        }
        if let Some(d) = builder.unmet.take().or(failed) {
            builder.resolver.warnings = builder.warnings;
            return Err(d);
        }
        assert!(!roots.is_empty(), "a package graph needs a package");
        Ok(PackageGraph {
            packages: builder.packages,
            order: builder.order,
            roots,
            warnings: builder.warnings,
            jobs: crate::jobs::Jobs::default(),
        })
    }
}

/// How a dependency becomes a directory.
///
/// A path dependency already is one. A git dependency is fetched, at the commit
/// [`crate::lock`] pinned when there is one -- which is what makes a second
/// build of an unchanged project touch the network not at all.
pub struct Resolver {
    pub lock: crate::lock::Lock,
    pub net: crate::git::Net,
    /// Refuse anything that would change the lockfile. What CI wants: a build
    /// that quietly re-pins is a build of something nobody reviewed.
    pub locked: bool,
    /// Ignore what is pinned and take what the manifest's reference names now.
    /// `idyll update`.
    pub update: bool,
    /// With `update`, only these dependencies by name. Empty means all of them,
    /// which is what `idyll update` with no names does.
    pub only: Vec<String>,
    /// What was resolved, so that entries nothing wants any more can be
    /// dropped when the lockfile is written.
    pub seen: Vec<(String, String)>,
    /// Where fetched repositories are kept. Held here rather than looked up,
    /// so a test can point it somewhere of its own.
    pub cache: PathBuf,
    /// For each checkout a git dependency resolved to, how a build should name
    /// where it came from: `https://…#a1b2c3d4`.
    pub origins: HashMap<PathBuf, String>,
    /// Which release each `version = "…"` dependency resolved to, by
    /// repository and the digit that breaks compatibility.
    ///
    /// Everything in a build that can share one copy of a package does: two
    /// packages wanting `1.2` and `1.4` get `1.4`, and only a requirement that
    /// *cannot* be met alongside another -- `2.0` beside `1.4` -- becomes a
    /// second copy.
    pub releases: HashMap<(String, (u64, u64)), crate::semver::Version>,
    /// Every requirement this walk of the graph has come to, with the package
    /// it is written in: a release is built with only if it meets them all.
    pub asks: HashMap<(String, (u64, u64)), Vec<(String, crate::semver::Req)>>,
    /// Why no one release meets everything asked of a package, when that was
    /// found resolving the last dependency. The walk goes on, since a release
    /// that asks for it may yet be passed over.
    pub unmet: Option<String>,
    /// Set when a decision already made had to be changed, so that whatever
    /// the earlier requirement resolved to is resolved again.
    pub reresolve: bool,
    /// What the manifests had to say, when the graph could not be built:
    /// [`PackageGraph::warnings`] otherwise. A misspelt key is often why.
    pub warnings: Vec<String>,
}

/// How a run resolves dependencies: `--offline`, `--locked`, and whether this
/// is an update.
///
/// A property of the invocation rather than of any one package, so it is set
/// once from the command line before anything is built, and read wherever a
/// dependency is resolved. Threading it through every build entry point would
/// say the same thing in more places.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Policy {
    pub net: crate::git::Net,
    pub locked: bool,
    pub update: bool,
}

static POLICY: std::sync::OnceLock<Policy> = std::sync::OnceLock::new();

/// Say how this run resolves. Only the first call counts, which is the one the
/// command line makes before any work starts.
pub fn set_policy(p: Policy) {
    let _ = POLICY.set(p);
}

pub fn policy() -> Policy {
    POLICY.get().copied().unwrap_or_default()
}

impl Resolver {
    /// A resolver that reads the lockfile for a build rooted at `entry` and may
    /// fetch. It does not write: saving is the caller's, once the whole graph
    /// has resolved.
    pub fn for_entry(entry: &Path) -> Resolver {
        let p = policy();
        Resolver {
            lock: crate::lock::Lock::load(&crate::lock::dir_for(entry)),
            net: p.net,
            locked: p.locked,
            update: p.update,
            only: Vec::new(),
            seen: Vec::new(),
            cache: crate::git::default_cache().unwrap_or_default(),
            origins: HashMap::new(),
            releases: HashMap::new(),
            asks: HashMap::new(),
            unmet: None,
            reresolve: false,
            warnings: Vec::new(),
        }
    }

    /// This resolver, never fetching whatever this run's policy says -- for
    /// the editor, which reads a package because a file in it was opened, not
    /// because anyone asked for a build. What is already cached is used.
    pub fn offline(mut self) -> Resolver {
        self.net = crate::git::Net::Offline;
        self
    }

    /// Which release of `url` meets `req`, which package `by` asks for, given
    /// what the rest of the build asks for and already settled on.
    ///
    /// What the lockfile says stays, for as long as it meets the requirement:
    /// a release made since is for `idyll update` to take. `refresh` is that
    /// update, which reads past the lockfile.
    ///
    /// Otherwise the newest release that meets every requirement in its
    /// compatibility group wins. Changing a group's release after something
    /// resolved against the old one asks for the graph to be built again, so
    /// that everything ends up on the one copy.
    fn release_for(
        &mut self,
        name: &str,
        url: &str,
        req: &crate::semver::Req,
        by: &str,
        refresh: bool,
    ) -> Result<(String, crate::semver::Version), String> {
        let group = (url.to_string(), req.least.breaking());
        let asks = self.asks.entry(group.clone()).or_default();
        let ask = (by.to_string(), req.clone());
        if !asks.contains(&ask) {
            asks.push(ask);
        }
        let asks = asks.clone();
        if let Some(chosen) = self.releases.get(&group)
            && req.allows(chosen)
        {
            let chosen = chosen.clone();
            return Ok((self.tag_of(url, &chosen), chosen));
        }
        // A group's requirements are met together or not at all.
        let meets = |v: &crate::semver::Version| asks.iter().all(|(_, r)| r.allows(v));
        if !refresh && let Some(locked) = self.locked_release(url, meets) {
            return Ok(self.settle(group, url, locked));
        }
        let have = crate::git::releases(&self.cache, url, self.net)?;
        let Some(best) = have.iter().map(|(v, _)| v).filter(|v| meets(v)).max() else {
            let listed: Vec<String> = have
                .iter()
                .rev()
                .take(5)
                .map(|(v, _)| v.to_string())
                .collect();
            if listed.is_empty() {
                return Err(format!(
                    "`{name}` at {url} has no releases: nothing there is tagged `v1.2.3`.\n\
                     Depend on a branch instead -- `{{ git = \"{url}\" }}` -- or tag a release."
                ));
            }
            let Some(alone) = have.iter().map(|(v, _)| v).filter(|v| req.allows(v)).max() else {
                return Err(format!("no release of `{name}` at {url} is {req}; it has {}", listed.join(", ")));
            };
            // Each can be met, and the newest release meets them all unless one
            // of them is for a pre-release. This goes on with one for itself,
            // to see what else is asked.
            let asked: Vec<String> = asks.iter().map(|(by, r)| format!("`{by}` asks for {r}")).collect();
            self.unmet = Some(format!(
                "no release of `{name}` at {url} is what everything here asks for: {}; it has {}.\n\
                 A pre-release is taken only by what asks for one of the same version.",
                asked.join(", "),
                listed.join(", ")
            ));
            return Ok((self.tag_of(url, alone), alone.clone()));
        };
        Ok(self.settle(group, url, best.clone()))
    }

    /// Build with `version` whatever in the build can share it, and the tag it
    /// was written as.
    fn settle(
        &mut self,
        group: (String, (u64, u64)),
        url: &str,
        version: crate::semver::Version,
    ) -> (String, crate::semver::Version) {
        if self.releases.insert(group, version.clone()).is_some() {
            self.reresolve = true;
        }
        (self.tag_of(url, &version), version)
    }

    /// The newest release of `url` in the lockfile that `meets` what is asked.
    fn locked_release(&self, url: &str, meets: impl Fn(&crate::semver::Version) -> bool) -> Option<crate::semver::Version> {
        let source = format!("git+{url}?version=");
        self.lock
            .packages
            .iter()
            .filter(|p| p.source.starts_with(&source))
            .filter_map(|p| crate::semver::Version::parse(p.version.as_deref()?))
            .filter(meets)
            .max()
    }

    /// The tag a release was written as: `v1.2.0` or `1.2.0`, as the
    /// repository spells it.
    fn tag_of(&self, url: &str, version: &crate::semver::Version) -> String {
        crate::git::releases(&self.cache, url, crate::git::Net::Offline)
            .ok()
            .and_then(|have| {
                have.into_iter()
                    .find(|(v, _)| v == version)
                    .map(|(_, tag)| tag)
            })
            .unwrap_or_else(|| format!("v{version}"))
    }

    /// Where `dep` can be read, written in the manifest in `from`, package
    /// `by`'s.
    fn resolve(&mut self, dep: &Dependency, from: &Path, by: &str) -> Result<PathBuf, String> {
        let DepSource::Git { url, reference } = &dep.source else {
            let DepSource::Path(rel) = &dep.source else {
                unreachable!("a dependency is a path or a git repository")
            };
            let at = from.join(rel);
            // A git dependency's path dependencies are part of its repository,
            // and so of the commit the lockfile pins. One anywhere else would
            // be whatever that directory on this machine holds today.
            if let Some(checkout) = crate::git::checkout_root(from)
                && at.exists()
                && !canonical(&at).starts_with(&checkout)
            {
                let repo = self.origins.get(&checkout).map_or_else(|| "its repository".to_string(), |o| o.to_string());
                return Err(format!(
                    "it is the directory {}, outside the git dependency it is written in ({repo}); \
                     a git dependency's path dependencies must be inside its own repository",
                    rel.display()
                ));
            }
            return Ok(at);
        };
        // Updating means ignoring what was pinned, so that the reference is
        // looked at afresh. Naming dependencies narrows that to those: the
        // rest keep the commits they had, which is the point of updating one
        // thing rather than everything.
        let refresh = self.update && (self.only.is_empty() || self.only.contains(&dep.name));
        // A requirement is not a reference until it is decided which release
        // meets it -- here, and once for everything in the build that can
        // share the release.
        let resolved;
        let mut resolved_version = None;
        let reference = match reference {
            GitRef::Version(req) => {
                let (tag, version) = self.release_for(&dep.name, url, req, by, refresh)?;
                resolved_version = Some(version.to_string());
                resolved = GitRef::Tag(tag);
                &resolved
            }
            other => other,
        };
        let source = crate::lock::source_id(&dep.source).expect("a git source has an id");
        // A pin is of the release it was made for: where another was decided on,
        // its commit is not this one's.
        let (pinned, pinned_tree) = if refresh {
            (None, None)
        } else {
            self.lock
                .find(&dep.name, &source)
                .filter(|l| resolved_version.is_none() || l.version == resolved_version)
                .map(|l| (l.rev.clone(), l.tree.clone()))
                .unzip()
        };
        if self.locked && pinned.is_none() {
            return Err(crate::lock::changed(&format!(
                "`{}` from {}",
                dep.name,
                crate::lock::describes(&source)
            )));
        }
        let got = crate::git::ensure(&self.cache, url, reference, pinned.as_deref(), self.net)?;
        // The tree is what the lockfile checks the source against: a commit
        // whose source is not the tree recorded for it is not what was built
        // before, whatever its name.
        if let Some(want) = pinned_tree.filter(|t| !t.is_empty())
            && !got.tree.is_empty()
            && got.tree != want
        {
            return Err(format!(
                "the source of commit {} is tree {}, but Idyll.lock says {}.\n\
                 Run `idyll update {}` to take it deliberately.",
                crate::git::short(&got.rev),
                crate::git::short(&got.tree),
                crate::git::short(&want),
                dep.name
            ));
        }
        self.origins.insert(
            canonical(&got.path),
            format!("{url}#{}", &got.rev[..8.min(got.rev.len())]),
        );
        self.seen.push((dep.name.clone(), source.clone()));
        self.lock.insert(crate::lock::Locked {
            name: dep.name.clone(),
            source,
            rev: got.rev,
            tree: got.tree,
            version: resolved_version,
        });
        Ok(got.path)
    }
}

struct Builder<'r> {
    resolver: &'r mut Resolver,
    packages: Vec<Package>,
    by_root: HashMap<PathBuf, PackageId>,
    order: Vec<PackageId>,
    /// Roots currently being visited, for cycle reporting.
    stack: Vec<(PathBuf, String)>,
    warnings: Vec<String>,
    /// The first dependency no one release will do for ([`Resolver::unmet`]):
    /// why there is no build, unless the walk is made again.
    unmet: Option<Diagnostic>,
}

impl Builder<'_> {
    fn visit(&mut self, path: &Path) -> Result<PackageId, Diagnostic> {
        let canon = canonical(path);
        if let Some(id) = self.by_root.get(&canon) {
            return Ok(*id);
        }
        if let Some(pos) = self.stack.iter().position(|(p, _)| *p == canon) {
            let chain = self
                .stack
                .iter()
                .skip(pos)
                .map(|(_, n)| n.to_string())
                .chain(std::iter::once(package_name(&canon).to_string()))
                .collect::<Vec<_>>()
                .join(" -> ");
            return Err(Diagnostic {
                msg: format!("packages cannot be mutually recursive: {chain}"),
                filename: canon.display().to_string(),
                label: "dependency cycle starts here".to_string(),
            });
        }

        let manifest = Manifest::load(&canon).map_err(|e| io_diag(&canon, e))?;
        if let Some(m) = &manifest {
            for said in m.warnings_in(&canon) {
                if !self.warnings.contains(&said) {
                    self.warnings.push(said);
                }
            }
            let problem = if !m.is_package {
                Some(format!(
                    "{} is a workspace with no package of its own: build its members \
                     with `--workspace`, or one of them with `-p NAME`",
                    crate::workspace::shown(&canon)
                ))
            } else {
                (!m.problems.is_empty()).then(|| m.problems.join("; "))
            };
            if let Some(msg) = problem {
                return Err(Diagnostic {
                    msg,
                    filename: crate::workspace::shown(&canon.join("Idyll.toml")),
                    label: "here".to_string(),
                });
            }
        }
        let name = manifest
            .as_ref()
            .map(|m| m.name.clone())
            .unwrap_or_else(|| package_name(&canon));
        if let Err(msg) = idyllic::stdlib::named(&name.to_string(), &canon, self.stack.is_empty()) {
            return Err(Diagnostic {
                msg,
                filename: crate::workspace::shown(&canon.join("Idyll.toml")),
                label: "here".to_string(),
            });
        }

        let building = self.stack.first().map(|(p, _)| p.as_path());
        check_directory_name(&canon, &name.to_string(), self.resolver, building)?;

        self.stack.push((canon.clone(), name.clone()));

        // resolve dependencies first so `order` ends up topologically sorted
        let mut dep_ids = Vec::new();
        let mut dep_names: Vec<String> = Vec::new();
        let mut dep_features: Vec<FeatureAsk> = Vec::new();
        if let Some(m) = &manifest {
            for dep in &m.deps {
                // (nor is a dependency given its name)
                if dep.name == idyllic::stdlib::NAME {
                    self.stack.pop();
                    return Err(Diagnostic {
                        msg: format!(
                            "`{}` is the standard library, which every package has: \
                             call this dependency of `{name}` something else",
                            dep.name
                        ),
                        filename: crate::workspace::shown(&canon.join("Idyll.toml")),
                        label: "declared here".to_string(),
                    });
                }
                let refused = |msg: String| Diagnostic {
                    msg: format!("dependency `{}` of `{name}`: {msg}", dep.name),
                    filename: crate::workspace::shown(&canon.join("Idyll.toml")),
                    label: "declared here".to_string(),
                };
                let resolved = self.resolver.resolve(dep, &canon, &name);
                if let Some(msg) = self.resolver.unmet.take() {
                    self.unmet.get_or_insert_with(|| refused(msg));
                }
                let dep_path = match resolved {
                    Ok(p) => p,
                    Err(msg) => {
                        self.stack.pop();
                        return Err(refused(msg));
                    }
                };
                if !dep_path.exists() {
                    self.stack.pop();
                    return Err(Diagnostic {
                        msg: format!(
                            "dependency `{}` of `{name}` not found at {}",
                            dep.name,
                            dep_path.display()
                        ),
                        filename: canon.display().to_string(),
                        label: "declared here".to_string(),
                    });
                }
                dep_ids.push(self.visit(&dep_path)?);
                dep_names.push(dep.name.clone());
                dep_features.push(FeatureAsk { features: dep.features.clone(), default_features: dep.default_features, all: false });
            }
        }

        self.stack.pop();

        let modules = discover_modules(&canon, &name)?;
        let id = self.packages.len();
        let version = manifest.as_ref().map(|m| m.version.clone());
        let origin = self
            .resolver
            .origins
            .get(&canon)
            .cloned()
            .unwrap_or_else(|| crate::workspace::shown(&canon));
        self.packages.push(Package {
            id,
            name,
            version,
            origin,
            root: canon.clone(),
            modules,
            deps: dep_ids,
            dep_names,
            dep_features,
            features: manifest.as_ref().map(|m| m.features.clone()).unwrap_or_default(),
            cfg: idyllic_parser::Cfg::default(),
        });
        self.by_root.insert(canon, id);
        self.order.push(id);
        Ok(id)
    }
}

/// Manifest file names, in precedence order.
const MANIFEST_NAMES: &[&str] = &["Idyll.toml", "Idyll.pkg"];

/// The manifest file in `dir`, whichever name it goes by.
pub fn manifest_path(dir: &Path) -> Option<PathBuf> {
    named(dir).exact
}

/// A manifest in `dir` whose name is spelled differently -- `Idyll.toml` for
/// `Idyll.toml`. Worth finding, because a file system that does not tell the
/// two apart will hand one over for the other, and one that does will say the
/// package is not a package at all.
pub fn misnamed_manifest(dir: &Path) -> Option<PathBuf> {
    named(dir).misspelled
}

struct Named {
    exact: Option<PathBuf>,
    misspelled: Option<PathBuf>,
}

/// What `dir` holds that could be a manifest, by how it is spelled.
///
/// The directory is read rather than a path asked about: `Path::is_file` goes
/// through the file system, and most of them answer `Idyll.toml` for a file
/// called `Idyll.toml`.
fn named(dir: &Path) -> Named {
    let mut out = Named {
        exact: None,
        misspelled: None,
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        for want in MANIFEST_NAMES {
            if name == *want {
                out.exact.get_or_insert_with(|| entry.path());
            } else if name.eq_ignore_ascii_case(want) {
                out.misspelled.get_or_insert_with(|| entry.path());
            }
        }
    }
    out
}

/// Whether `name` is a package name.
///
/// PascalCase, because a package is named where modules are: the first segment
/// of a `use` path is the package and every segment after it is a module, and
/// one rule for both is easier to hold than two.
pub fn is_package_name(name: &str) -> bool {
    let mut cs = name.chars();
    cs.next().is_some_and(|c| c.is_ascii_uppercase()) && cs.all(|c| c.is_ascii_alphanumeric())
}

/// A package name to suggest for `name`: [`as_package_name`], if that is one
/// a package can have.
pub fn suggested_name(name: &str) -> Option<String> {
    Some(as_package_name(name)).filter(|n| is_package_name(n) && n != idyllic::stdlib::NAME)
}

/// `name` as a package name, for suggesting one: each run of letters and
/// digits capitalised, and everything else dropped. An initialism comes out as
/// a word -- `mini-ml` as `MiniMl` -- which a person may want to write
/// `MiniML` instead.
pub fn as_package_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut starting = true;
    for c in name.chars() {
        if !c.is_ascii_alphanumeric() {
            starting = true;
            continue;
        }
        if starting {
            out.extend(c.to_uppercase());
            starting = false;
        } else {
            out.push(c);
        }
    }
    out
}

impl Manifest {
    pub fn load(dir: &Path) -> std::io::Result<Option<Manifest>> {
        let found = named(dir);
        let Some(file) = found.exact.clone().or_else(|| found.misspelled.clone()) else {
            return Ok(None);
        };
        let text = read_text(&file)?;
        let (mut manifest, inherits) = parse_manifest(&text, dir);
        let read = !inherits.malformed;
        if found.exact.is_none()
            && let Some(name) = file.file_name().and_then(|n| n.to_str())
        {
            manifest.problems.push(format!(
                "a package's manifest is `Idyll.toml`; this one is `{name}`"
            ));
        }
        // (a virtual workspace has no name to be one, and what a line that
        // could not be read would have said is not known)
        if manifest.is_package && read && !is_package_name(&manifest.name.to_string()) {
            manifest.problems.push(format!(
                "`{}` is not a package name: a package is written where a module is, \
                 so it {}",
                manifest.name,
                match suggested_name(&manifest.name) {
                    Some(better) => format!("is `{better}` rather than `{}`", manifest.name),
                    None => "starts with a capital letter, and has only letters and digits after it".to_string(),
                }
            ));
        }
        if inherits.version || !inherits.deps.is_empty() {
            manifest.inherit(dir, inherits);
        }
        // The version names the package's cache files and its symbols, so it
        // is a release, `1.2.0` or `1.2.0-rc.1`, and nothing else.
        if manifest.is_package && read && !crate::semver::is_package_version(&manifest.version) {
            manifest.problems.push(format!(
                "`{}` is not a version: a package's version is a release, like `0.1.0`",
                manifest.version.escape_debug()
            ));
        }
        Ok(Some(manifest))
    }

    /// Fill in what `inherits` says comes from the workspace `dir` is in.
    fn inherit(&mut self, dir: &Path, inherits: Inherits) {
        // A git dependency's workspace is in its own repository: whatever is
        // above the checkout is this machine's, not the dependency's.
        let dir = canonical(dir);
        let within = crate::git::checkout_root(&dir)
            .and_then(|top| dir.ancestors().position(|a| a == top))
            .map_or(usize::MAX, |i| i + 1);
        let found = dir.ancestors().take(within).find_map(|a| {
            let (m, _) = parse_manifest(&read_manifest(a)?, a);
            m.workspace.map(|w| (a.to_path_buf(), w))
        });
        let dir = dir.as_path();
        let Some((root, ws)) = found else {
            self.problems.push(format!(
                "`{}` inherits from a workspace, but is not in one: no `Idyll.toml` \
                 with a `[workspace]` above {}",
                self.name,
                crate::workspace::shown(dir)
            ));
            return;
        };
        let root_manifest = root.join("Idyll.toml");
        if inherits.version {
            match ws.version {
                Some(v) => self.version = v,
                None => self.problems.push(format!(
                    "`{}` says `version.workspace = true`, but {} has no `version` \
                     under `[workspace.package]`",
                    self.name,
                    crate::workspace::shown(&root_manifest)
                )),
            }
        }
        for (name, more) in inherits.deps {
            match ws.deps.iter().find(|d| d.name == name) {
                // A path is the root's to resolve; a git source means the same
                // thing wherever it is read from. Its features are the
                // workspace's, and any more the member asks for.
                Some(dep) => self.deps.push(Dependency {
                    name,
                    source: match &dep.source {
                        DepSource::Path(p) => DepSource::Path(root.join(p)),
                        git => git.clone(),
                    },
                    features: dep.features.iter().chain(&more).cloned().collect(),
                    default_features: dep.default_features,
                }),
                None => self.problems.push(format!(
                    "`{}` depends on `{name}` from the workspace, but {} has no \
                     `{name}` under `[workspace.dependencies]`",
                    self.name,
                    crate::workspace::shown(&root_manifest)
                )),
            }
        }
    }

    /// The manifest governing `path`, which may be a package directory or a
    /// single `.idl` file inside one.
    ///
    /// Unreadable or missing is not an error here: a package need not have a
    /// manifest at all, and a build should not be stopped by one it could not
    /// read when everything it says is optional anyway.
    pub fn find(path: &Path) -> Option<Manifest> {
        let dir = if path.is_dir() {
            path.to_path_buf()
        } else {
            path.parent()?.to_path_buf()
        };
        Manifest::load(&dir).ok().flatten()
    }

    /// Its warnings, each with the file: this is the manifest in `dir`.
    pub fn warnings_in(&self, dir: &Path) -> Vec<String> {
        let file = crate::workspace::shown(&dir.join("Idyll.toml"));
        self.warnings.iter().map(|w| format!("{file}: {w}")).collect()
    }

    /// The `[profile.<name>]` section, or an empty one.
    pub fn profile(&self, name: &str) -> ProfileConfig {
        self.profiles.get(name).cloned().unwrap_or_default()
    }
}

/// Why there is no package at `path` to build: it is not there, or it is a
/// directory with neither a manifest nor a module in it. `None` when there
/// is something to build, right or wrong.
pub fn missing(path: &Path) -> Option<String> {
    if !path.exists() {
        return Some(format!("there is no file or directory `{}`", path.display()));
    }
    if !path.is_dir() || manifest_path(path).is_some() || misnamed_manifest(path).is_some() || path.join("src").is_dir() {
        return None;
    }
    let mut files = Vec::new();
    if collect_idl(path, path, &mut files).is_err() || !files.is_empty() {
        return None;
    }
    let dir = canonical(path);
    let shown = crate::workspace::shown;
    Some(match enclosing_root(&dir.join("Main.idl")) {
        Some(around) => format!("there is no Idyll.toml in {}: the package around it is {}", shown(&dir), shown(&around)),
        None => format!("there is no Idyll.toml in {}: `idyll new NAME` makes a package", shown(&dir)),
    })
}

/// The package directory a file belongs to: the nearest ancestor holding a
/// `Idyll.toml`, or — for a package that has no manifest — the parent of the
/// `src` directory it sits under.
///
/// `None` when the file is not in a package at all, which is an ordinary thing
/// for an editor to be shown: a scratch file, or a `.idl` opened on its own.
pub fn enclosing_root(file: &Path) -> Option<PathBuf> {
    let mut dir = file.parent()?;
    loop {
        if manifest_path(dir).is_some() {
            return Some(dir.to_path_buf());
        }
        // No manifest anywhere above: `src/` is the other thing that marks a
        // package root, and it is what `discover_modules` looks for.
        if dir.file_name().and_then(|n| n.to_str()) == Some("src")
            && dir.parent().is_some_and(|p| p.join("src").is_dir())
        {
            return dir.parent().map(Path::to_path_buf);
        }
        dir = dir.parent()?;
    }
}

/// The text of the manifest in `dir`, if it has one that can be read.
fn read_manifest(dir: &Path) -> Option<String> {
    MANIFEST_NAMES
        .iter()
        .map(|n| dir.join(n))
        .find(|p| p.is_file())
        .and_then(|p| read_text(&p).ok())
}

/// What a manifest takes from its workspace, still to be looked up, and
/// whether all of it could be read.
#[derive(Default)]
struct Inherits {
    /// `version.workspace = true`.
    version: bool,
    /// `name = { workspace = true }` or `name.workspace = true`, with the
    /// features the member asks for beyond the workspace's.
    deps: Vec<(String, Vec<String>)>,
    /// A line of it is not one a manifest can have.
    malformed: bool,
}

/// What is wrong with a manifest, each thing with the line it is on.
#[derive(Default)]
struct Said {
    line: usize,
    problems: Vec<String>,
    warnings: Vec<String>,
}

impl Said {
    /// Something that stops the build.
    fn problem(&mut self, why: impl std::fmt::Display) {
        self.problems.push(format!("line {}: {why}", self.line));
    }

    /// Something that does not.
    fn warning(&mut self, why: impl std::fmt::Display) {
        self.warnings.push(format!("line {}: {why}", self.line));
    }

    /// A key nothing reads: a warning rather than a problem, since a manifest
    /// written for a later version of the compiler should still build. `known`
    /// are the section's.
    fn unknown_key(&mut self, key: &str, section: &str, known: &[&str]) {
        let place = if section.is_empty() { "before any `[section]`".to_string() } else { format!("in `[{section}]`") };
        self.warning(format!("unknown key `{key}` {place} is ignored{}", meant(key, known, |k| k.to_string())));
    }
}

/// `: did you mean `version`?`, when one of `known` is close to `word`;
/// `shown` is how it is written.
fn meant(word: &str, known: &[&str], shown: impl Fn(&str) -> String) -> String {
    closest(word, known).map(|k| format!(": did you mean `{}`?", shown(k))).unwrap_or_default()
}

/// Which of `known` a misspelt `word` was meant to be: the nearest, if no
/// more than a third of it (and never more than three letters) is wrong.
fn closest<'k>(word: &str, known: &[&'k str]) -> Option<&'k str> {
    let word: Vec<char> = word.to_lowercase().chars().collect();
    let allowed = (word.len() / 3).clamp(1, 3);
    known
        .iter()
        .map(|k| (mistakes(&word, &k.chars().collect::<Vec<_>>()), *k))
        .filter(|(n, _)| *n <= allowed)
        .min_by_key(|(n, _)| *n)
        .map(|(_, k)| k)
}

/// How many letters have to be added, left out, changed or swapped with the
/// next to make `a` into `b`.
fn mistakes(a: &[char], b: &[char]) -> usize {
    let mut rows: Vec<Vec<usize>> = vec![(0..=b.len()).collect()];
    for i in 1..=a.len() {
        let mut row = vec![i];
        for j in 1..=b.len() {
            let changed = rows[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1]);
            let mut least = changed.min(rows[i - 1][j] + 1).min(row[j - 1] + 1);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                least = least.min(rows[i - 2][j - 2] + 1);
            }
            row.push(least);
        }
        rows.push(row);
    }
    rows[a.len()][b.len()]
}

/// The sections a manifest has, as they are written.
const SECTIONS: &[&str] = &[
    "package", "dependencies", "features", "build", "lint", "workspace", "workspace.package", "workspace.dependencies",
    "profile.debug", "profile.release",
];

/// Say so if `section` is not one of them.
fn check_section(section: &str, said: &mut Said) {
    if SECTIONS.contains(&section) {
        return;
    }
    // TOML's other spelling of a dependency. Passed over, it would be a
    // dependency the package goes without.
    for table in ["dependencies", "workspace.dependencies"] {
        if let Some(name) = section.strip_prefix(table).and_then(|s| s.strip_prefix('.')) {
            said.problem(format!(
                "`[{section}]` is not how a dependency is written here: write `{name} = {{ … }}` under `[{table}]`"
            ));
            return;
        }
    }
    said.warning(format!("unknown section `[{section}]` is ignored{}", meant(section, SECTIONS, |s| format!("[{s}]"))));
}

/// A deliberately small line-based TOML reader — enough for `[package]` /
/// `[dependencies]` with string or `{ path = "…" }` values, the `[profile.*]`
/// and `[workspace*]` sections, and arrays of strings, which may run over
/// several lines.
fn parse_manifest(text: &str, dir: &Path) -> (Manifest, Inherits) {
    let mut name = package_name(dir).to_string();
    let mut version = "0.0.0".to_string();
    let mut deps: Vec<Dependency> = Vec::new();
    let mut said = Said::default();
    let mut profiles: HashMap<String, ProfileConfig> = HashMap::new();
    let mut section = String::new();
    let mut says_package = false;
    let mut workspace: Option<WorkspaceManifest> = None;
    let mut inherits = Inherits::default();
    let mut features: std::collections::BTreeMap<String, Vec<String>> = std::collections::BTreeMap::new();
    let mut build = crate::jobs::BuildSection::default();
    let mut lint = LintSection::default();

    for statement in statements(text) {
        said.line = statement.line;
        let line = statement.text.as_str();
        let wrong = statement.fault.or_else(|| malformed(line));
        if let Some(why) = &wrong {
            said.problem(why);
            inherits.malformed = true;
        }
        // (one that is not closed is still taken for the section it names, so
        // that what is under it is not told off for being somewhere else)
        if line.starts_with('[') {
            section = header(line).to_string();
            check_section(&section, &mut said);
            match section.as_str() {
                "package" => says_package = true,
                "workspace" | "workspace.package" | "workspace.dependencies" => {
                    workspace.get_or_insert_default();
                }
                _ => {}
            }
            continue;
        }
        let Some((key, value)) = line.split_once('=').filter(|_| wrong.is_none()) else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        // `key.workspace = true`, TOML's dotted spelling of
        // `key = { workspace = true }`.
        let from_workspace = |key: &str| {
            key.strip_suffix(".workspace")
                .map(str::trim)
                .filter(|_| unquote(value) == "true")
                .map(str::to_string)
        };

        match section.as_str() {
            "dependencies" => {
                let (key, workspace_dep) = match from_workspace(key) {
                    Some(dep) => (dep, true),
                    None => (key.to_string(), false),
                };
                let name = match dep_key(&key) {
                    Ok(name) => name,
                    Err(why) => {
                        said.problem(why);
                        continue;
                    }
                };
                if workspace_dep {
                    inherits.deps.push((name, Vec::new()));
                } else if inline_flag(value, "workspace") {
                    match checked_fields(value, &name, &mut said) {
                        Ok(_) => inherits.deps.push((name, dep_features(value).0)),
                        Err(why) => said.problem(why),
                    }
                } else {
                    match dep_source(value, &name, &mut said) {
                        Ok(source) => {
                            let (features, default_features) = dep_features(value);
                            deps.push(Dependency { name, source, features, default_features });
                        }
                        Err(why) => said.problem(why),
                    }
                }
            }
            "features" => {
                features.insert(unquote(key).to_string(), string_array(value));
            }
            "package" | "" => {
                if section.is_empty() && matches!(key, "name" | "version") {
                    says_package = true;
                }
                match key {
                    "name" => name = text_value(value),
                    "version" if inline_flag(value, "workspace") => inherits.version = true,
                    "version" => version = text_value(value),
                    _ if from_workspace(key).as_deref() == Some("version") => {
                        inherits.version = true
                    }
                    _ => said.unknown_key(key, &section, &["name", "version"]),
                }
            }
            "workspace" => {
                let ws = workspace.get_or_insert_default();
                let list = string_array(value);
                match key {
                    "members" => ws.members = list,
                    "exclude" => ws.exclude = list,
                    "default-members" | "default_members" => ws.default_members = list,
                    _ => said.unknown_key(key, "workspace", &["members", "exclude", "default-members"]),
                }
            }
            "workspace.package" => {
                if key == "version" {
                    workspace.get_or_insert_default().version = Some(text_value(value));
                } else {
                    said.unknown_key(key, "workspace.package", &["version"]);
                }
            }
            "workspace.dependencies" => {
                let parsed = dep_key(key).and_then(|name| Ok((dep_source(value, &name, &mut said)?, name)));
                match parsed {
                    Ok((source, name)) => {
                        let (features, default_features) = dep_features(value);
                        workspace.get_or_insert_default().deps.push(Dependency { name, source, features, default_features });
                    }
                    Err(why) => said.problem(why),
                }
            }
            // which lints are off, and which fail
            "lint" => match key {
                "allow" => lint.allow = string_array(value),
                "deny" => lint.deny = string_array(value),
                _ => said.unknown_key(key, "lint", &["allow", "deny"]),
            },
            // how much of a build runs at once
            "build" => match key {
                "jobs" => build.jobs = crate::jobs::parse_jobs(unquote(value)),
                "parallel-parts" | "parallel_parts" => build.parallel_parts = crate::jobs::parse_bool(value),
                "timings" => build.timings = crate::jobs::parse_bool(value),
                _ => said.unknown_key(key, "build", &["jobs", "parallel-parts", "timings"]),
            },
            // `[profile.release]`, `[profile.debug]`, or any other name a
            // driver might come to know (`check_section` warns of those). An
            // unknown key is a warning, not a problem: a manifest written for a
            // later version of the compiler should still build.
            _ if section.starts_with("profile.") => {
                let p = profiles
                    .entry(section["profile.".len()..].to_string())
                    .or_default();
                match key {
                    "backend" => p.backend = crate::profile::Backend::parse(unquote(value)),
                    "profile" => {
                        p.sample = match unquote(value) {
                            "true" => Some(true),
                            "false" => Some(false),
                            _ => None,
                        }
                    }
                    // `cfg = "fast, feature=gpu"`, or a list of them
                    "cfg" if value.trim_start().starts_with('[') => p.cfg.extend(string_array(value)),
                    "cfg" => p.cfg.extend(idyllic_parser::cfg::flags(&unescape(value.trim()))),
                    // `--native`, as a switch
                    "native" => {
                        p.backend = match unquote(value) {
                            "true" => Some(crate::profile::Backend::Silo),
                            "false" => Some(crate::profile::Backend::Glade),
                            _ => None,
                        }
                    }
                    _ => said.unknown_key(key, &section, &["backend", "profile", "cfg", "native"]),
                }
            }
            // (a section nothing reads, which has been said)
            _ => {}
        }
    }

    let Said { problems, warnings, .. } = said;
    let manifest = Manifest {
        warnings,
        name,
        version,
        deps,
        profiles,
        features,
        // A manifest with no `[workspace]` is a package's whatever it says,
        // as it always was: the name comes from the directory otherwise.
        is_package: says_package || workspace.is_none(),
        workspace,
        problems,
        build,
        lint,
    };
    (manifest, inherits)
}

/// One thing a manifest says, comments gone: a header, or a `key = value`,
/// on one line however many it ran over.
struct Statement {
    /// The line it starts on, from 1.
    line: usize,
    text: String,
    /// What is wrong with how it is bracketed.
    fault: Option<String>,
}

/// `text` as whole statements. A value runs on over the lines after it until
/// its brackets are closed, or its `"""`.
fn statements(text: &str) -> Vec<Statement> {
    let mut out: Vec<Statement> = Vec::new();
    // the brackets still open, and the quotes of a text still open
    let mut open: Vec<char> = Vec::new();
    let mut quotes: Option<&str> = None;
    for (i, raw) in text.strip_prefix('\u{feff}').unwrap_or(text).lines().enumerate() {
        if let (Some(q), Some(last)) = (quotes, out.last_mut()) {
            last.text.push('\n');
            last.text.push_str(raw);
            if raw.contains(q) {
                quotes = None;
            }
            continue;
        }
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        match out.last_mut() {
            Some(last) if !open.is_empty() => {
                last.text.push(' ');
                last.text.push_str(line);
            }
            _ => out.push(Statement { line: i + 1, text: line.to_string(), fault: None }),
        }
        // Brackets count only in a value: a `[section]` header has its own.
        let counted = match (open.is_empty(), line.split_once('=')) {
            (false, _) => line,
            (true, Some((_, value))) if !line.starts_with('[') => value,
            _ => continue,
        };
        quotes = ["\"\"\"", "'''"].into_iter().find(|q| counted.matches(q).count() % 2 == 1);
        let bytes = counted.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            match bytes[i] {
                b'"' | b'\'' => {
                    i = crate::toml_text::string_end(counted, i);
                    continue;
                }
                b'[' => open.push('['),
                b'{' => open.push('{'),
                b @ (b']' | b'}') => {
                    let opens = if b == b']' { '[' } else { '{' };
                    if open.pop() != Some(opens)
                        && let Some(last) = out.last_mut()
                    {
                        last.fault.get_or_insert(format!("the `{}` in `{}` closes nothing", b as char, last.text));
                        open.clear();
                        break;
                    }
                }
                _ => {}
            }
            i += 1;
        }
    }
    let left = quotes.map(str::to_string).or_else(|| open.first().map(char::to_string));
    if let (Some(left), Some(last)) = (left, out.last_mut()) {
        let key = last.text.split('=').next().unwrap_or("").trim();
        last.fault.get_or_insert(format!("the `{left}` that the value of `{key}` opens is never closed"));
    }
    out
}

/// The section a header names, whether or not the header is closed.
fn header(line: &str) -> &str {
    let inner = line.strip_prefix('[').unwrap_or(line);
    match inner.strip_suffix(']') {
        Some(name) => name.trim(),
        None => inner.split(']').next().unwrap_or(inner).trim(),
    }
}

/// Why `line` is not a statement a manifest can have, and what to write.
fn malformed(line: &str) -> Option<String> {
    if line.starts_with('[') {
        let name = header(line);
        return match name {
            "" => Some(format!("`{line}` names no section: write one, like `[package]`")),
            _ if line.ends_with(']') => None,
            _ => Some(format!("`{line}` is not a section's header: write `[{name}]`")),
        };
    }
    let Some((key, value)) = line.split_once('=') else {
        return Some(format!("`{line}` is neither a `[section]` nor a `key = value` (a comment starts with `#`)"));
    };
    let (key, value) = (key.trim(), value.trim());
    if key.is_empty() {
        return Some(format!("`{line}` has no key: write `key = value`"));
    }
    if value.is_empty() {
        return Some(format!("`{key}` has no value: write `{key} = \"…\"`"));
    }
    let quote = value.chars().next().filter(|q| matches!(q, '"' | '\''))?;
    let long = value.starts_with("\"\"\"") || value.starts_with("'''");
    if long || crate::toml_text::string(value).is_some() {
        return None;
    }
    let inner = value[1..].split(quote).next().unwrap_or("");
    Some(format!("`{key}` is `{value}`, which is not one quoted string: write `{key} = {quote}{inner}{quote}`"))
}

/// `["a", "b"]` as its strings. Anything else is an empty list.
fn string_array(value: &str) -> Vec<String> {
    let Some(inner) = value
        .trim()
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
    else {
        return Vec::new();
    };
    top_level_commas(inner)
        .into_iter()
        .map(text_value)
        .filter(|s| !s.is_empty())
        .collect()
}

/// Whether `value` is an inline table saying `key = true`.
fn inline_flag(value: &str, key: &str) -> bool {
    value
        .trim()
        .strip_prefix('{')
        .and_then(|s| s.strip_suffix('}'))
        .is_some_and(|inner| {
            top_level_commas(inner)
                .into_iter()
                .filter_map(|kv| kv.split_once('='))
                .any(|(k, v)| k.trim() == key && unquote(v) == "true")
        })
}

fn strip_comment(line: &str) -> &str {
    // `#` outside of a quoted string starts a comment.
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' | b'\'' => {
                i = crate::toml_text::string_end(line, i);
                continue;
            }
            b'#' => return &line[..i],
            _ => {}
        }
        i += 1;
    }
    line
}

/// A plain value -- `true`, `glade`, `4` -- with any quotes around it gone:
/// for values that are words, never ones that may hold an escape.
fn unquote(v: &str) -> &str {
    v.trim().trim_matches('"')
}

/// A value that is text -- a name, a version, a path -- as TOML reads a
/// quoted string (see [`crate::toml_text`]); anything not quoted as it is
/// written, as it always was.
fn text_value(v: &str) -> String {
    crate::toml_text::string(v).unwrap_or_else(|| unquote(v).to_string())
}

/// Whether `key` can name a dependency: an identifier, as the language
/// writes one, since it is the name a `use` reaches the dependency by.
pub fn is_dependency_name(key: &str) -> bool {
    let mut cs = key.chars();
    cs.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && cs.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// A `[dependencies]` key as the name it gives: quoted or not, and refused
/// when it is not an identifier.
fn dep_key(key: &str) -> Result<String, String> {
    let name = crate::toml_text::string(key).unwrap_or_else(|| key.trim().to_string());
    if is_dependency_name(&name) {
        Ok(name)
    } else {
        Err(format!(
            "`{}` cannot name a dependency: a dependency is named as a `use` names it, \
             with letters, digits and `_`",
            name.escape_debug()
        ))
    }
}

/// A dependency value is either `"path"` or `{ path = "path" }`.
/// The fields of an inline table, `{ git = "…", tag = "v1" }`.
///
/// Values are quoted, so a `,` inside one would confuse this split. No key a
/// manifest has takes a value with a comma in it -- a URL may, in a query
/// string, but not one that names a repository.
fn inline_fields(value: &str) -> Option<Vec<(&str, &str)>> {
    let v = value.trim();
    let inner = v.strip_prefix('{').and_then(|s| s.strip_suffix('}'))?;
    Some(
        top_level_commas(inner)
            .into_iter()
            .filter(|kv| !kv.trim().is_empty())
            .map(|kv| match kv.split_once('=') {
                Some((k, v)) => (k.trim(), v.trim()),
                // a field with no value, which `checked_fields` refuses
                None => (kv.trim(), ""),
            })
            .collect(),
    )
}

/// The keys a dependency's inline table may have.
const DEP_KEYS: &[&str] = &["path", "git", "branch", "tag", "rev", "version", "features", "default-features", "workspace"];

/// Whether `v` could be a value of some kind: a string, a list, a table, or
/// a word or number.
fn is_value(v: &str) -> bool {
    let within = |a, b| v.starts_with(a) && v.ends_with(b);
    crate::toml_text::string(v).is_some()
        || within('[', ']')
        || within('{', '}')
        || (!v.is_empty() && v.bytes().all(|b| b.is_ascii_alphanumeric() || b"+-._:".contains(&b)))
}

/// A dependency's inline table, every text in it a quoted string. A key
/// nothing reads -- `tga` for `tag` -- leaves a dependency meaning something
/// other than what was written, so it is warned of; it is not refused, since
/// it may be one a later version of the compiler knows.
fn checked_fields<'v>(value: &'v str, key: &str, said: &mut Said) -> Result<Option<Vec<(&'v str, &'v str)>>, String> {
    let Some(fields) = inline_fields(value) else {
        return Ok(None);
    };
    for (k, v) in &fields {
        let known = DEP_KEYS.contains(k) || *k == "default_features";
        if !known && is_value(v) {
            said.warning(format!(
                "dependency `{key}` has `{k}`, which nothing reads, so it is ignored{}",
                meant(k, DEP_KEYS, |k| k.to_string())
            ));
            continue;
        }
        let ok = match *k {
            "features" => v.starts_with('[') && v.ends_with(']'),
            "default-features" | "default_features" | "workspace" => matches!(*v, "true" | "false"),
            _ if !known => false,
            _ => crate::toml_text::string(v).is_some(),
        };
        if !ok {
            return Err(format!(
                "dependency `{key}` gives `{k}` as `{}`, which is not {}",
                v.escape_debug(),
                match *k {
                    "features" => "a list of features",
                    "default-features" | "default_features" | "workspace" => "`true` or `false`",
                    _ if !known => "a value",
                    _ => "a quoted string",
                }
            ));
        }
    }
    Ok(Some(fields))
}

/// `text` cut at each comma that is neither in a string nor in brackets:
/// the fields of an inline table, one of which may be an array.
fn top_level_commas(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut start) = (0i32, 0);
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' | b'\'' => {
                i = crate::toml_text::string_end(text, i);
                continue;
            }
            b'[' | b'{' => depth += 1,
            b']' | b'}' => depth -= 1,
            b',' if depth == 0 => {
                out.push(&text[start..i]);
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    out.push(&text[start..]);
    out
}

/// What a dependency's inline table says of its features:
/// `features = ["a", "b"]`, and whether `default-features = false` turns
/// its defaults off.
fn dep_features(value: &str) -> (Vec<String>, bool) {
    let fields = inline_fields(value).unwrap_or_default();
    let features = fields.iter().find(|(k, _)| *k == "features").map(|(_, v)| string_array(v)).unwrap_or_default();
    let defaults = !fields.iter().any(|(k, v)| matches!(*k, "default-features" | "default_features") && unquote(v) == "false");
    (features, defaults)
}

/// A quoted TOML string's text: `"fast, feature=\"gpu\""` as
/// `fast, feature="gpu"`.
fn unescape(value: &str) -> String {
    let inner = value.strip_prefix('"').and_then(|v| v.strip_suffix('"')).unwrap_or(value);
    inner.replace("\\\"", "\"")
}

/// Read one `[dependencies]` value.
///
/// `said` is told about a spelling that still works but should not be used,
/// so that the manifest can be corrected before it means something else. What
/// cannot be used as a dependency is the error.
fn dep_source(value: &str, key: &str, said: &mut Said) -> Result<DepSource, String> {
    let Some(fields) = checked_fields(value, key, said)? else {
        // A bare string is a path today. Cargo reads one as a *version*, and
        // Idyll will too once packages can be named rather than located -- so
        // say now, while the two cannot be confused, rather than changing what
        // this manifest means later.
        let Some(path) = crate::toml_text::string(value) else {
            return Err(format!(
                "dependency `{key}` is `{}`, which is neither a quoted path nor a table like \
                 `{{ path = \"…\" }}`",
                value.escape_debug()
            ));
        };
        // One that is plainly a version is not a directory anyone has.
        if crate::semver::Req::parse(&path).is_some() {
            return Err(format!(
                "dependency `{key}` gives a version but not where to find it, and there is no registry \
                 to look one up in: write `{key} = {{ git = \"https://…\", version = \"{path}\" }}`"
            ));
        }
        said.warning(format!(
            "`{key} = \"{path}\"` will mean a version once packages can be \
             named; write `{key} = {{ path = \"{path}\" }}` for a directory"
        ));
        return Ok(DepSource::Path(PathBuf::from(path)));
    };
    let field = |want: &str| {
        fields
            .iter()
            .find(|(k, _)| *k == want)
            .and_then(|(_, v)| crate::toml_text::string(v))
    };
    if let Some(url) = field("git") {
        // At most one of these; naming two is a contradiction rather than a
        // precedence question, so it is refused.
        let named: Vec<(&str, String)> =
            ["branch", "tag", "rev", "version"].iter().filter_map(|k| field(k).map(|v| (*k, v))).collect();
        let reference = match named.as_slice() {
            [] => GitRef::Default,
            [("version", v)] => match crate::semver::Req::parse(v) {
                Some(req) => GitRef::Version(req),
                None if v.trim() == "0" => {
                    return Err(format!(
                        "dependency `{key}` wants version `0`, but below 1.0 each minor release breaks \
                         the one before: say which, like `0.1`"
                    ));
                }
                None => {
                    return Err(format!(
                        "dependency `{key}` wants version `{v}`, which is not a release like `1.2.0`, or \
                         the start of one like `1.2`: write the oldest that will do, which takes \
                         every later one that does not break it"
                    ));
                }
            },
            [("branch", b)] => GitRef::Branch(b.clone()),
            [("tag", t)] => GitRef::Tag(t.clone()),
            [("rev", r)] => GitRef::Rev(r.clone()),
            many => {
                let which: Vec<&str> = many.iter().map(|(k, _)| *k).collect();
                return Err(format!(
                    "dependency `{key}` names both `{}` -- only one of `branch`, `tag`, `rev` and \
                     `version` can be meant: keep one",
                    which.join("` and `")
                ));
            }
        };
        return Ok(DepSource::Git { url, reference });
    }
    match (field("path"), field("version")) {
        (Some(path), _) => Ok(DepSource::Path(PathBuf::from(path))),
        (None, version) => Err(format!(
            "dependency `{key}` {}: add `git = \"https://…\"`, or `path = \"…\"` for a directory",
            match version {
                Some(_) => "gives a version but not where to find it, and there is no registry to look one up in",
                None => "does not say where it comes from",
            }
        )),
    }
}

fn discover_modules(
    root: &Path,
    pkg_name: &str,
) -> Result<Vec<ModuleSource>, Diagnostic> {
    discover_modules_io(root, pkg_name).map_err(|e| match e {
        Discovery::Io(e) => io_diag(root, e),
        Discovery::Misnamed(d) => d,
    })
}

enum Discovery {
    Io(std::io::Error),
    Misnamed(Diagnostic),
}

impl From<std::io::Error> for Discovery {
    fn from(e: std::io::Error) -> Self {
        Discovery::Io(e)
    }
}

fn discover_modules_io(
    root: &Path,
    pkg_name: &str,
) -> Result<Vec<ModuleSource>, Discovery> {
    // a single `.idl` file is a package of that one module
    if root.is_file() {
        if let Some(msg) = naming::refused(root) {
            let (filename, label) = (root.display().to_string(), "not PascalCase".to_string());
            return Err(Discovery::Misnamed(Diagnostic { msg, filename, label }));
        }
        return Ok(vec![module_from_file(root, &[], pkg_name)?]);
    }
    let src_root = {
        let s = root.join("src");
        if s.is_dir() { s } else { root.to_path_buf() }
    };
    let mut files = Vec::new();
    collect_idl(&src_root, root, &mut files)?;
    files.sort();
    check_module_names(&src_root, &files).map_err(Discovery::Misnamed)?;

    let mut modules = Vec::new();
    // which file each module path came from, so that two files that would
    // be one module (`Main.idl` and `Lib.idl`, both the root) are refused
    // rather than both taken
    let mut seen: std::collections::HashMap<Vec<String>, PathBuf> = std::collections::HashMap::new();
    for file in files {
        let rel = file.strip_prefix(&src_root).unwrap_or(&file);
        let mut segs: Vec<String> = rel
            .parent()
            .map(|p| {
                p.components()
                    .filter_map(|c| c.as_os_str().to_str())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("Mod");
        if !ROOT_STEMS.contains(&stem) {
            segs.push(stem.to_string());
        }
        if let Some(other) = seen.get(&segs) {
            return Err(Discovery::Misnamed(one_module_twice(&src_root, pkg_name, &segs, other, &file)));
        }
        seen.insert(segs.clone(), file.clone());
        let name = segs.last().cloned().unwrap_or_else(|| pkg_name.to_string());
        modules.push(module_from_file(&file, &segs, &name)?);
    }

    if modules.is_empty() {
        return Err(Discovery::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            // (IdyllBoot/'s Graph.idl says the same, word for word, which
            // tests/boot.rs holds it to: to say `.lidl` here, say it there)
            format!("no .idl modules under {}", src_root.display()),
        )));
    }
    Ok(modules)
}

/// Two files that would be the same module: `src/Main.idl` and
/// `src/Lib.idl` (or `src/Mod.idl`), each of which is the package's root, or
/// `src/Shapes.idl` beside `src/Shapes/Mod.idl`.  A package has one root, as
/// the compiler's own loader also says: `Main.idl` for a program, `Lib.idl`
/// for a library, which a program's `main` may sit in too.
fn one_module_twice(src_root: &Path, pkg_name: &str, path: &[String], first: &Path, second: &Path) -> Diagnostic {
    let shown = |f: &Path| f.strip_prefix(src_root).unwrap_or(f).display().to_string();
    let (a, b) = (shown(first), shown(second));
    let msg = if path.is_empty() {
        format!(
            "`{pkg_name}` has both src/{a} and src/{b}, and each would be the package's root; \
             a package has one root, `Main.idl` for a program or `Lib.idl` for a library \
             (whose `main` `idyll run` runs too), so put one's declarations in the other \
             or in a module of its own"
        )
    } else {
        format!("src/{a} and src/{b} would both be the module `{}`; keep one", path.join("."))
    };
    let label = if path.is_empty() { "a second root" } else { "a second file for the module" };
    Diagnostic { msg, filename: second.display().to_string(), label: label.to_string() }
}

fn module_from_file(file: &Path, segs: &[String], name: &str) -> std::io::Result<ModuleSource> {
    let text = read_text(file)?;
    Ok(ModuleSource {
        path: segs.to_vec(),
        name: name.to_string(),
        file: crate::workspace::shown(file),
        text,
    })
}

/// Every module file (`.idl`, `.lidl`) under `dir`.
///
/// A link is followed only to somewhere inside the package (`root`): a
/// module is the package's own source, not a file elsewhere on the machine
/// that a link in a cloned repository happens to name. A directory already
/// walked -- a link back up the tree -- is not walked again.
fn collect_idl(dir: &Path, root: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    if !dir.is_dir() {
        return Ok(());
    }
    let mut seen = std::collections::HashSet::from([canonical(dir)]);
    collect_idl_in(dir, &canonical(root), &mut seen, out)
}

fn collect_idl_in(
    dir: &Path,
    root: &Path,
    seen: &mut std::collections::HashSet<PathBuf>,
    out: &mut Vec<PathBuf>,
) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let linked = entry.file_type()?.is_symlink();
        let is_idl = idyllic::literate::is_module_file(&path);
        if linked {
            let to = canonical(&path);
            if !to.starts_with(root) {
                // (a link that leads nowhere, or out of the package)
                if is_idl || to.is_dir() {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        format!("{} is a link to {}, outside the package's sources", path.display(), to.display()),
                    ));
                }
                continue;
            }
            if to.is_dir() {
                if seen.insert(to) {
                    collect_idl_in(&path, root, seen, out)?;
                }
                continue;
            }
        } else if path.is_dir() {
            if seen.insert(canonical(&path)) {
                collect_idl_in(&path, root, seen, out)?;
            }
            continue;
        }
        if is_idl {
            out.push(path);
        }
    }
    Ok(())
}

/// The most a module, a manifest or a lockfile may hold. Far more than any
/// is; a limit, so that a file is never read without one.
pub const MOST_TEXT: u64 = 64 * 1024 * 1024;

/// The text of the file at `path` -- a file, not a device, a pipe or a
/// directory, which can be read for ever or not at all -- of at most
/// [`MOST_TEXT`] bytes.
pub fn read_text(path: &Path) -> std::io::Result<String> {
    use std::io::Read;
    let meta = std::fs::metadata(path)?;
    let refuse = |why: String| Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, why));
    // (a directory says so as the system says it, as it always has)
    if meta.is_dir() {
        return std::fs::read_to_string(path);
    }
    if !meta.is_file() {
        return refuse(format!("{} is not a file", path.display()));
    }
    if meta.len() > MOST_TEXT {
        return refuse(format!("{} is larger than {} MiB", path.display(), MOST_TEXT >> 20));
    }
    let mut text = String::new();
    std::fs::File::open(path)?.take(MOST_TEXT + 1).read_to_string(&mut text)?;
    if text.len() as u64 > MOST_TEXT {
        return refuse(format!("{} is larger than {} MiB", path.display(), MOST_TEXT >> 20));
    }
    Ok(text)
}

/// A path as the filesystem itself would name it — symlinks and `..` resolved —
/// so that two ways of naming one file compare equal. An editor's URI and a
/// discovered module have to meet somewhere, and this is where.
pub(crate) fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn package_name(root: &Path) -> String {
    let stem = root
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("package");
    as_package_name(stem)
}

/// A package's directory is PascalCase, as the package's name is, wherever the
/// directory's name was chosen in a repository.
///
/// The directory is what people see of a package before its manifest: a
/// `miniml/` holding `MiniML` reads as two names for one thing. So inside a git
/// repository, below its top, a package's directory has to be PascalCase, and
/// the message suggests the package's own name, which is what the sweep of
/// idyll-org named them.
///
/// Four kinds of directory are not held to it, because nobody in the
/// repository chose their names: the top of a checkout (git, or whoever ran
/// `git clone`, named it), a directory outside any repository (a scratch
/// directory, a home directory), anything fetched as a git dependency (its
/// revision is pinned, and an older one may predate this rule), and a path
/// dependency in another repository than the package `building`'s (its name
/// was chosen there, where this build can't rename it, as a game's scripts
/// depend on Mira's `bindings/idyll`). A single-file package is named after
/// its file, which `discover_modules_io` already lets be lower-case.
fn check_directory_name(
    canon: &Path,
    name: &str,
    resolver: &Resolver,
    building: Option<&Path>,
) -> Result<(), Diagnostic> {
    let fetched = canon.starts_with(canonical(&resolver.cache))
        || resolver.origins.keys().any(|checkout| canon.starts_with(checkout));
    let elsewhere = building.is_some_and(|root| repository_of(root) != repository_of(canon));
    if !canon.is_dir() || fetched || elsewhere {
        return Ok(());
    }
    match misnamed_directory(canon, name) {
        None => Ok(()),
        Some(msg) => Err(Diagnostic {
            msg,
            filename: crate::workspace::shown(&canon.join("Idyll.toml")),
            label: "directory not PascalCase".to_string(),
        }),
    }
}

/// The repository `dir` is in: the nearest directory, `dir` or above it, with
/// a `.git` in it (a directory, or a file in a worktree).
fn repository_of(dir: &Path) -> Option<&Path> {
    dir.ancestors().find(|a| a.join(".git").exists())
}

/// What is wrong with `dir` as the directory of the package `name`, if
/// anything: see [`check_directory_name`]. `dir` need not exist yet, so that
/// `idyll init` can ask before it makes one.
pub(crate) fn misnamed_directory(dir: &Path, name: &str) -> Option<String> {
    let base = dir.file_name().and_then(|n| n.to_str())?;
    if is_package_name(base) {
        return None;
    }
    // The repository's top: the nearest directory above the package with a
    // `.git` in it (a directory, or a file in a worktree). The package's own
    // `.git` makes it a checkout's top, which is exempt.
    if dir.join(".git").exists() {
        return None;
    }
    let top = dir.ancestors().skip(1).find(|a| a.join(".git").exists())?;
    let shown = dir.strip_prefix(top).unwrap_or(dir);
    let wanted = if is_package_name(name) { name.to_string() } else { as_package_name(base) };
    let fixed = shown.with_file_name(&wanted);
    Some(format!(
        "`{}` holds the package `{name}`, and a package's directory is PascalCase, \
         as its name is: rename it to `{}`",
        shown.display(),
        fixed.display()
    ))
}

fn io_diag(root: &Path, e: std::io::Error) -> Diagnostic {
    Diagnostic {
        msg: format!("could not read package at {}: {e}", root.display()),
        filename: root.display().to_string(),
        label: "here".to_string(),
    }
}

/// File stems that make a module the package's *root* rather than a module of
/// its own name.
const ROOT_STEMS: &[&str] = &["Main", "Lib", "Mod"];

/// Every module file, and every directory between it and the source root, has to
/// be PascalCase.
///
/// Both are the same thing to the language: `src/Collections/Vector.idl` is the
/// module `Collections.Vector`, and each segment is a name someone writes in a
/// `use`. A lower-case file used to be accepted and even meant something —
/// `main.idl` was the root — so the message names every offender and what to
/// call it, rather than the first one found.
fn check_module_names(src_root: &Path, files: &[PathBuf]) -> Result<(), Diagnostic> {
    let mut renames: Vec<(PathBuf, Option<PathBuf>)> = Vec::new();
    for file in files {
        let rel = file.strip_prefix(src_root).unwrap_or(file);
        let mut fixed = Some(PathBuf::new());
        let mut bad = false;
        let parts: Vec<_> = rel
            .components()
            .filter_map(|c| c.as_os_str().to_str())
            .collect();
        for (i, part) in parts.iter().enumerate() {
            let last = i + 1 == parts.len();
            let (name, extension) = match part.rsplit_once('.') {
                Some((stem, ext)) if last => (stem, ext),
                _ => (*part, ""),
            };
            let good = if naming::is_module_name(name) {
                Some(name.to_string())
            } else {
                bad = true;
                naming::pascal_case(name)
            };
            let good = good.map(|good| if last { format!("{good}.{extension}") } else { good });
            fixed = fixed.zip(good).map(|(path, good)| path.join(good));
        }
        if bad {
            renames.push((rel.to_path_buf(), fixed));
        }
    }
    if renames.is_empty() {
        return Ok(());
    }

    // A directory shared by several files would otherwise be reported once per
    // file; the files are what get renamed, so that is fine, but say it once.
    renames.dedup();
    let list = renames
        .iter()
        .map(|(from, to)| match to {
            Some(to) => format!("`{}` to `{}`", from.display(), to.display()),
            None => format!("`{}` to a name such as `Main.idl`", from.display()),
        })
        .collect::<Vec<_>>()
        .join(", ");
    let (first, _) = &renames[0];
    Err(Diagnostic {
        msg: format!(
            "module files and directories must be PascalCase, since each is a \
             name in a `use` path — rename {list}"
        ),
        filename: src_root.join(first).display().to_string(),
        label: "not PascalCase".to_string(),
    })
}

#[cfg(test)]
mod naming_tests {
    use super::*;

    /// A scratch repository: a directory with a `.git` in it, emptied first.
    fn repo(who: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("idyll-dirname-{}-{who}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        dir
    }

    #[test]
    fn a_package_directory_in_a_repository_is_pascal_case() {
        let top = repo("inside");
        let bad = top.join("examples").join("miniml");
        let msg = misnamed_directory(&bad, "MiniML").expect("`miniml` is refused");
        assert!(msg.contains("`examples/miniml`"), "{msg}");
        assert!(msg.contains("rename it to `examples/MiniML`"), "{msg}");
        // the package's own name is suggested, not a respelling of the directory
        let msg = misnamed_directory(&top.join("rps"), "RockPaperScissors").unwrap();
        assert!(msg.contains("`RockPaperScissors`"), "{msg}");
        // PascalCase is enough: the directory need not spell the package's name
        assert_eq!(misnamed_directory(&top.join("examples").join("Calc"), "Calculator"), None);
        assert_eq!(misnamed_directory(&top.join("MiniML"), "MiniML"), None);
        let _ = std::fs::remove_dir_all(&top);
    }

    #[test]
    fn a_checkout_top_or_a_directory_outside_any_repository_is_not_held_to_it() {
        // the top of a checkout: git, or whoever cloned it, chose the name
        let top = repo("top");
        let checkout = top.join("csv");
        std::fs::create_dir_all(checkout.join(".git")).unwrap();
        assert_eq!(misnamed_directory(&checkout, "Csv"), None);
        let _ = std::fs::remove_dir_all(&top);
        // nowhere near a repository (a scratch directory, a home directory)
        let loose = std::env::temp_dir().join(format!("idyll-dirname-{}-loose", std::process::id()));
        if !loose.ancestors().any(|a| a.join(".git").exists()) {
            assert_eq!(misnamed_directory(&loose.join("my-app"), "MyApp"), None);
        }
    }
}

#[cfg(test)]
mod manifest_tests {
    use super::*;

    fn parsed(text: &str) -> Manifest {
        parse_manifest(text, Path::new("/nowhere/App")).0
    }

    #[test]
    fn a_dependency_is_named_as_a_use_names_it() {
        let m = parsed("[package]\nname = \"App\"\n\n[dependencies]\nGood_1 = { path = \"../g\" }\n\"Quoted\" = { path = \"../q\" }\n");
        assert!(m.problems.is_empty(), "{:?}", m.problems);
        assert_eq!(m.deps.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["Good_1", "Quoted"]);
        for key in ["X$(touch${IFS}x)", "\"A\\\"B\"", "has space", "a-b", "\"\"", "1st"] {
            let m = parsed(&format!("[dependencies]\n{key} = {{ path = \"../x\" }}\n"));
            assert!(m.deps.is_empty(), "{key}: {:?}", m.deps);
            assert_eq!(m.problems.len(), 1, "{key}: {:?}", m.problems);
        }
    }

    #[test]
    fn a_dependency_table_with_a_value_that_is_not_one_is_refused() {
        for value in [
            "{ path = \"/abs/dir\", junk = = { git = \"https://e.com/x\", version = \"1.0.1\" }",
            "{ path }",
            "{ path = ../x }",
            "{ git = \"https://e.com/x\", tag = v1 }",
            "{ path = \"../x\", features = \"a\" }",
            "{ path = \"../x\", default-features = no }",
            "../bare",
        ] {
            let m = parsed(&format!("[dependencies]\nDep = {value}\n"));
            assert!(m.deps.is_empty(), "{value}: {:?}", m.deps);
            assert_eq!(m.problems.len(), 1, "{value}: {:?}", m.problems);
        }
        let m = parsed("[dependencies]\nDep = { git = \"https://e.com/x\", tag = \"v1\", features = [\"a\", \"b\"], default-features = false }\n");
        assert!(m.problems.is_empty(), "{:?}", m.problems);
        assert_eq!(m.deps[0].features, ["a", "b"]);
        assert!(!m.deps[0].default_features);
    }

    #[test]
    fn a_quoted_value_is_read_with_its_escapes() {
        let m = parsed("[dependencies]\nDep = { path = \"a \\\"b\\\" # c, d\" } # a comment\n");
        assert!(m.problems.is_empty(), "{:?}", m.problems);
        assert_eq!(m.deps[0].source, DepSource::Path(PathBuf::from("a \"b\" # c, d")));
        let m = parsed("[dependencies]\nDep = { path = '..\\util' }\nWin = { path = \"..\\tools\" }\n");
        assert_eq!(m.deps[0].source, DepSource::Path(PathBuf::from("..\\util")));
        assert_eq!(m.deps[1].source, DepSource::Path(PathBuf::from("..\\tools")));
    }

    fn loaded(version: &str) -> Manifest {
        let dir = std::env::temp_dir().join(format!("idyll-manifest-{}-{}", std::process::id(), version.len()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Idyll.toml"), format!("[package]\nname = \"App\"\nversion = {}\n", crate::toml_text::quote(version))).unwrap();
        let m = Manifest::load(&dir).unwrap().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        m
    }

    #[test]
    fn a_version_is_a_release() {
        for good in ["0.1.0", "1.2.3-rc.1", "0.1.0-alpha", "1.0.0+build.5"] {
            assert!(loaded(good).problems.is_empty(), "{good}");
        }
        for bad in ["0.1.0/../../../escaped", "1.0.0+/../x", "v1.0.0", "1.0", "", "1.0.0-a..b", "1.0.0 x"] {
            assert_eq!(loaded(bad).problems.len(), 1, "{bad}");
        }
    }

    /// A module is the package's own source: a link out of the package is
    /// refused, and a link back up the tree is not walked round for ever.
    #[cfg(unix)]
    #[test]
    fn sources_are_the_packages_own() {
        let dir = std::env::temp_dir().join(format!("idyll-links-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let pkg = dir.join("Pkg");
        std::fs::create_dir_all(pkg.join("src/Inner")).unwrap();
        std::fs::write(pkg.join("Idyll.toml"), "[package]\nname = \"Pkg\"\nversion = \"0.1.0\"\n").unwrap();
        std::fs::write(pkg.join("src/Main.idl"), "1\n").unwrap();
        std::fs::write(pkg.join("src/Inner/Deep.idl"), "@pub x : Int\nx = 1\n").unwrap();
        for (link, to) in [("src/A", "."), ("src/B", "."), ("src/Inner/Up", "..")] {
            std::os::unix::fs::symlink(to, pkg.join(link)).unwrap();
        }
        let started = std::time::Instant::now();
        let modules = discover_modules(&pkg, "Pkg").expect("the package's modules");
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
        let mut paths: Vec<String> = modules.iter().map(|m| m.path.join(".")).collect();
        paths.sort();
        assert_eq!(paths, ["", "Inner.Deep"]);

        std::fs::write(dir.join("Outside.idl"), "secret\n").unwrap();
        std::os::unix::fs::symlink(dir.join("Outside.idl"), pkg.join("src/Leak.idl")).unwrap();
        let refused = discover_modules(&pkg, "Pkg").expect_err("a link out of the package");
        assert!(refused.msg.contains("outside the package"), "{}", refused.msg);
        std::fs::remove_file(pkg.join("src/Leak.idl")).unwrap();

        // nor is anything that is not a file read as one
        std::os::unix::fs::symlink("/dev/zero", pkg.join("src/Zero.idl")).unwrap();
        assert!(discover_modules(&pkg, "Pkg").is_err());
        std::fs::remove_file(pkg.join("src/Zero.idl")).unwrap();
        std::fs::rename(pkg.join("Idyll.toml"), pkg.join("Old.toml")).unwrap();
        std::os::unix::fs::symlink("/dev/zero", pkg.join("Idyll.toml")).unwrap();
        assert!(Manifest::load(&pkg).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
