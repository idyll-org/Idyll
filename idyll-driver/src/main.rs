//! The `idyll` command-line entry point: the build system (in this crate's
//! library, `lib.rs`) and the REPL. This file only parses arguments, wires
//! things together, and prints results.

mod repl;

use clap::{Parser, Subcommand};
use idyll::{
    Backend, Profile, Resolved, artifacts,
    cut_cache::{CutCache, Lowered, Variant},
    init, native,
    package::ProfileConfig,
    pipeline::{self, BuildOutput},
    status,
    workspace::{Selected, Selection},
};
use idyllic::pipeline::{Evaluation, Options};
use idyllic_diagnostics::OutputStyle;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// What `idyll --version` says: a release build is given its version, channel,
/// day and commit (`IDYLL_VERSION`, set by `.github/workflows/release.yml`
/// from this crate's version), as `0.1.0 (2026-12-21 1a2b3c4)` or
/// `0.1.0-nightly (2026-12-21 1a2b3c4)`; any other build is this crate's
/// version and `(dev)`.
const VERSION: &str = match option_env!("IDYLL_VERSION") {
    Some(v) => v,
    None => concat!(env!("CARGO_PKG_VERSION"), " (dev)"),
};

/// The Idyll tool: builds and runs packages. With no command, on a
/// terminal, opens the notebooks' start screen (`--plain`: the REPL).
#[derive(Parser)]
#[command(name = "idyll", version = VERSION, about)]
struct Cli {
    #[command(subcommand)]
    cmd: Option<Cmd>,
    /// Never fetch a dependency. What is already in the cache is used; anything
    /// else is an error saying what would have had to be fetched.
    #[arg(long, global = true)]
    offline: bool,
    /// Refuse anything that would change `Idyll.lock`. What CI wants: a build
    /// that quietly re-pins a dependency is a build of something nobody
    /// reviewed.
    #[arg(long, global = true)]
    locked: bool,
    /// Never colour output (the NO_COLOR environment variable also works).
    #[arg(long, global = true)]
    no_color: bool,
    /// Draw diagnostics with ASCII instead of box-drawing characters.
    #[arg(long, global = true)]
    ascii: bool,
    /// Print the Cut each program is lowered to before its result: what
    /// Idyll's runtimes are given.
    #[arg(long, global = true)]
    cut: bool,
    /// In the REPL: dump the HIR (after renaming and the SCC pass) for each
    /// entry.
    #[arg(long)]
    debug: bool,
    /// `idyll` alone and `idyll repl`: the line REPL, rather than the
    /// notebooks' start screen or the project's notebook. Without a
    /// terminal it is the line REPL anyway.
    #[arg(long, global = true)]
    plain: bool,
}

#[derive(Subcommand)]
enum Cmd {
    /// Check a package and everything it depends on; for a native build,
    /// compile it into an executable.
    Build {
        /// Package directory (or a single `.idl` or `.lidl` file), or a workspace.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// What to write, in place of what a build writes by default -- an
        /// executable, for a release build: `cut` (the program as Cut, which
        /// Idyll's runtimes run) or `exe`. Comma-separated, or repeated.
        #[arg(long, value_name = "KIND", value_delimiter = ',', value_parser = ["cut", "exe"])]
        emit: Vec<String>,
        #[command(flatten)]
        packages: PackageArgs,
        #[command(flatten)]
        profile: ProfileArgs,
        #[command(flatten)]
        cfg: CfgArgs,
        /// Build for another system, by its triple: a phone's
        /// (`aarch64-linux-android`, `x86_64-linux-android`,
        /// `aarch64-apple-ios`, `aarch64-apple-ios-sim`, `x86_64-apple-ios`)
        /// or a desktop's (`x86_64-unknown-linux-gnu`, `aarch64-apple-darwin`,
        /// ...). Silo builds it, into `target/<profile>/<triple>/`: an
        /// executable, or the library of what the program exports
        /// (`libName.so` for Android, a static `libName.a` for iOS). Its path
        /// is printed on standard output.
        #[arg(long, value_name = "TRIPLE")]
        target: Option<String>,
        /// Build it to be debugged: its Cut (`--emit cut`) says where each
        /// step of it was written and what the source calls its names, for
        /// a debugger. It runs as it would without.
        #[arg(long)]
        debug_info: bool,
    },
    /// Build a package, then run it: its `main`, or its expression.
    Run {
        /// Package directory (or a single `.idl` or `.lidl` file), or a workspace.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// In a workspace: the member to run.
        #[arg(short = 'p', long = "package", value_name = "NAME")]
        package: Option<String>,
        #[command(flatten)]
        profile: ProfileArgs,
        #[command(flatten)]
        cfg: CfgArgs,
        /// This system's triple, which is all a program can run on here: a
        /// build for another is `idyll build --target`'s.
        #[arg(long, value_name = "TRIPLE")]
        target: Option<String>,
        #[command(flatten)]
        sampling: SamplingArgs,
        /// Run a release build counted, and keep what it did as a profile in
        /// `target/release/pgo.profdata`, which every later release build of
        /// the package is guided by: profile-guided optimisation.
        #[arg(long, conflicts_with_all = ["profile_to", "sample_every"])]
        train: bool,
        /// Arguments for the program, after `--`: what `args ()` gives it.
        /// `idyll run -- in.txt -o out` passes `in.txt -o out`.
        #[arg(last = true, value_name = "ARGS")]
        args: Vec<String>,
    },
    /// Build a package and run its `@test` definitions: each a `() -> ()`
    /// that fails by performing `Test`'s `fail` (`Std.Test`'s assertions
    /// do), one failing not stopping the rest. At the root of a workspace,
    /// its members' (as `idyll build` takes them).
    Test {
        /// Run only the tests whose name, `Module.test` (a bare `test` in the
        /// root module), contains this.
        #[arg(value_name = "FILTER")]
        filter: Option<String>,
        /// Run only the test whose whole name is the filter.
        #[arg(long, requires = "filter")]
        exact: bool,
        /// Package directory (or a single `.idl` or `.lidl` file), or a workspace.
        #[arg(long, default_value = ".")]
        path: PathBuf,
        #[command(flatten)]
        packages: PackageArgs,
        #[command(flatten)]
        profile: ProfileArgs,
        #[command(flatten)]
        cfg: CfgArgs,
    },
    /// The REPL, inside a package: its root module's definitions, its
    /// modules and what it depends on are in scope, and it is read again
    /// when one of its files changes (or on `:reload`), keeping what was
    /// defined at the prompt. `idyll --plain` is the REPL outside any package.
    ///
    /// On a terminal, without `--plain`, the package opens as a project: a
    /// notebook (the one named, or the first in `notebooks/`) with the file
    /// tree at the package's root beside it, or the start screen if it has
    /// none.
    Repl {
        /// The package, or a directory or file inside it.
        #[arg(default_value = ".")]
        path: PathBuf,
    },
    /// A notebook: a literate module (`.lidl`) opened full-screen, its prose
    /// as text and each cell in a box of its own, with the REPL's prompt at
    /// the bottom. `Space r` runs an `idyll eval` cell against the code
    /// cells and writes what it came to into the file; the file is read
    /// again when another editor changes it. A file that is not there is
    /// made.
    Notebook {
        /// The notebook's file.
        path: PathBuf,
    },
    /// Create a package: an `Idyll.toml` and a `src/Main.idl` that runs.
    /// `idyll new DIR` is the same, in a new directory.
    ///
    /// Inside a workspace, the new package is added to its `members`.
    #[command(alias = "new")]
    Init {
        /// Where to put it, created if it does not exist.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// The package's name. Defaults to the directory's.
        #[arg(long, value_name = "NAME")]
        name: Option<String>,
        /// Create a workspace instead: an `Idyll.toml` with an empty
        /// `[workspace]`, for packages made inside it to join.
        #[arg(long, conflicts_with = "name")]
        workspace: bool,
    },
    /// Add a dependency to a package's manifest.
    ///
    /// Takes a git URL, a GitHub `owner/name`, or a directory. There is no
    /// registry to look a name up in, so the repository is fetched and its own
    /// `Idyll.toml` says what the package is called.
    Add {
        /// `https://github.com/owner/name`, `owner/name`, or `../a/directory`.
        #[arg(value_name = "WHAT")]
        what: String,
        /// Take this branch. Without one, the repository's default branch.
        #[arg(long, value_name = "NAME", conflicts_with_all = ["tag", "rev"])]
        branch: Option<String>,
        /// Take this tag.
        #[arg(long, value_name = "NAME", conflicts_with_all = ["branch", "rev"])]
        tag: Option<String>,
        /// Take this commit, which cannot come to mean anything else.
        #[arg(long, value_name = "COMMIT", conflicts_with_all = ["branch", "tag"])]
        rev: Option<String>,
        /// Call it this, rather than what it calls itself.
        #[arg(long, value_name = "NAME")]
        rename: Option<String>,
        /// The package to add it to.
        #[arg(long, default_value = ".", value_name = "DIR")]
        path: PathBuf,
    },
    /// Remove what a build wrote: the package's `target` directory, with the
    /// executables and incremental cache in it.
    ///
    /// Sources, `Idyll.toml` and `Idyll.lock` are not touched, and neither is
    /// anything fetched into the dependency cache, which other packages share.
    Clean {
        /// The package, or a workspace, whose `target` to remove.
        #[arg(default_value = ".", value_name = "PATH")]
        path: PathBuf,
        /// Only this profile's, rather than all of them.
        #[arg(long, value_name = "NAME")]
        profile: Option<String>,
        /// Say what would be removed without removing it.
        #[arg(long)]
        dry_run: bool,
    },
    /// Set `.idl` files out, in place, and the code cells of literate
    /// `.lidl` files, leaving their prose alone.
    Fmt {
        /// Files or directories. A directory means every `.idl` and `.lidl`
        /// under it, but for what is built (`target`) and what is hidden.
        #[arg(default_value = ".", value_name = "PATHS")]
        paths: Vec<PathBuf>,
        /// Change nothing: say which files are not set out, and fail if any
        /// is not.
        #[arg(long, conflicts_with = "stdout")]
        check: bool,
        /// Write the result to standard output, not back to the file.
        #[arg(long)]
        stdout: bool,
    },
    /// Point out the shapes `idyll fmt` can't fix: an `if` chain that should
    /// be guards, a chained `let`, a full path written twice (docs/LINT.md).
    ///
    /// Each lint is a rule of docs/STYLE.md. A package's `[lint]` table turns
    /// lints off (`allow`) or makes them errors (`deny`), and `@allow("rule")`
    /// above a declaration turns one off there.
    Lint {
        /// Files or directories. A directory means every `.idl` under it, but
        /// for what is built (`target`) and what is hidden.
        #[arg(default_value = ".", value_name = "PATHS")]
        paths: Vec<PathBuf>,
        /// Make each finding's safe fix: one shown to give the same program.
        /// A fix is kept only if the package still checks with it.
        #[arg(long)]
        fix: bool,
        /// With `--fix`, make the unsafe fixes too: those that may change
        /// what a program does, or choose a name.
        #[arg(long, requires = "fix")]
        unsafe_fixes: bool,
        /// `warnings`, to fail on any warning (a hint never fails), or a lint
        /// whose warnings are to be errors. Repeated, or comma-separated.
        #[arg(long, value_name = "WHAT", value_delimiter = ',')]
        deny: Vec<String>,
        /// Write what was found as JSON (`idyll-lint/1`) on standard output.
        #[arg(long)]
        json: bool,
    },
    /// Bring a package's dependencies forward to what their branches and tags
    /// now name, rewriting `Idyll.lock`.
    ///
    /// The manifest is not touched: a dependency keeps the branch or tag it
    /// follows.
    Update {
        /// Only these, by name. Without any, every git dependency.
        #[arg(value_name = "NAME")]
        only: Vec<String>,
        /// The package, or a member of the workspace holding the lockfile.
        #[arg(long, default_value = ".", value_name = "DIR")]
        path: PathBuf,
        /// Say what would change without changing it.
        #[arg(long)]
        dry_run: bool,
    },
    /// The lossless tree of an `.idl` file, for an editor: its every token,
    /// space and comment, in the nodes of the grammar, after what is wrong
    /// with it. Only the file is read: nothing is built or checked. Of a
    /// literate `.lidl` file, the tree is of its code cells, at their places
    /// in it, its prose read as space.
    Tree {
        /// The `.idl` or `.lidl` file.
        #[arg(value_name = "FILE")]
        file: PathBuf,
        /// Write it as JSON (`idyll-tree/1`, docs/EDITOR.md), with the
        /// file's declarations.
        #[arg(long)]
        json: bool,
    },
    /// The language server: an editor's, on standard input and output
    /// (docs/EDITOR.md). Each file is read as a module of its package,
    /// offline.
    Lsp {
        /// What an editor's client adds for a server it talks to on its
        /// standard streams, which is the only way this one talks.
        #[arg(long)]
        stdio: bool,
    },
    /// The debugger: an editor's, over the Debug Adapter Protocol on
    /// standard input and output (docs/DEBUGGER.md). The launch names a
    /// package or a file, which is built to be debugged and handed to
    /// Glade's debugger (`glade dap`).
    Dap,
    /// Every name a file binds and uses, with each one's type: what an
    /// editor shows of a name, its definition and uses (see docs/EDITOR.md).
    /// The file is read as a module of its package, offline.
    Names {
        /// The `.idl` or `.lidl` file.
        file: PathBuf,
        /// Write JSON, for an editor to read.
        #[arg(long)]
        json: bool,
    },
    /// Rename the name written at a byte of a file, wherever it is meant: in
    /// the file, and for a `@pub` name in the rest of its package. Says the
    /// edits; `--write` makes them.
    Rename {
        /// The `.idl` or `.lidl` file.
        file: PathBuf,
        /// The byte, from 0, of the name in the file.
        #[arg(long, value_name = "BYTE")]
        at: usize,
        /// Its new name.
        #[arg(long, value_name = "NEW")]
        to: String,
        /// Write JSON, for an editor to read.
        #[arg(long)]
        json: bool,
        /// Make the edits, in place.
        #[arg(long)]
        write: bool,
    },
}

/// `-p`, `--workspace` and `--exclude` -- which members of a workspace a
/// command means.
#[derive(clap::Args)]
struct PackageArgs {
    /// In a workspace: the member to use, by name. Repeat it for more.
    #[arg(short = 'p', long = "package", value_name = "NAME")]
    package: Vec<String>,
    /// Every member of the workspace.
    #[arg(long, visible_alias = "all", conflicts_with = "package")]
    workspace: bool,
    /// With `--workspace`: leave this member out. Repeat it for more.
    #[arg(long, value_name = "NAME", requires = "workspace")]
    exclude: Vec<String>,
}

impl PackageArgs {
    fn selection(&self) -> Selection {
        Selection { packages: self.package.clone(), workspace: self.workspace, exclude: self.exclude.clone() }
    }
}

/// What `selection` means at `path`, exiting with the reason when it means
/// nothing, or when nothing is there -- after warning about any member profile the workspace ignores.
fn select(selection: &Selection, path: &Path) -> Selected {
    let selected = exit_on_error(selection.select(path));
    if let Some(why) = selected.paths.iter().find_map(|p| idyll::package::missing(p)) {
        exit_on_error(Err(why))
    }
    if let Some(ws) = &selected.workspace {
        for m in ws.ignored_profiles(&selected.paths) {
            status::warning(format!(
                "the `[profile]` sections of `{}` are ignored: a workspace member \
                 builds with the profiles in {}",
                m.name,
                idyll::workspace::shown(&ws.root.join("Idyll.toml"))
            ));
        }
    }
    selected
}

/// `--release` / `--debug` — the build profile — plus the backend, which
/// overrides whatever the profile chose.
///
/// Debug is the default: the program runs on Glade, Idyll's bytecode VM.
/// Release builds it into native code with Silo. Either can be overridden,
/// here or in the package's `Idyll.toml`.
#[derive(clap::Args)]
struct ProfileArgs {
    /// Build with the release profile: native code.
    #[arg(long, conflicts_with = "debug")]
    release: bool,
    /// Build with the debug profile (the default).
    #[arg(long)]
    debug: bool,
    /// Which of Idyll's runtimes runs the program: `glade` (its bytecode)
    /// or `silo` (native code, an executable built first). Debug builds
    /// default to `glade` and release builds to `silo`; `backend = "..."` in
    /// a `[profile.<name>]` of `Idyll.toml` overrides that, and this
    /// overrides both.
    #[arg(long, value_name = "BACKEND", value_parser = ["glade", "silo"], conflicts_with_all = ["silo", "glade"])]
    backend: Option<String>,
    /// `--backend silo`.
    #[arg(long, conflicts_with = "glade")]
    silo: bool,
    /// `--backend glade`.
    #[arg(long)]
    glade: bool,
}

/// `idyll run --profile-to`: where the program spends itself, sampled on
/// Glade, as folded stacks.
#[derive(clap::Args, Clone, Debug, Default)]
struct SamplingArgs {
    /// Sample where the program spends itself, on Glade, and write folded
    /// stacks to this file -- one line a stack, outermost frame first, then
    /// how often it was seen -- for `flamegraph.pl` or speedscope.
    /// `profile = true` in `[profile.<name>]` of `Idyll.toml` samples every
    /// run into `target/<profile>/profile.folded`.
    #[arg(long, value_name = "FILE")]
    profile_to: Option<PathBuf>,
    /// Block entries between samples, with `--profile-to`: a profile of work
    /// rather than of time, the same from run to run.
    #[arg(long, value_name = "N")]
    sample_every: Option<u64>,
    /// Samples a second, for the profile of time.
    #[arg(long, value_name = "HZ")]
    sample_hz: Option<u64>,
}

/// How `idyll run` runs a program, past its profile.
struct Ways {
    sampling: SamplingArgs,
    /// `--train`: a release build run counted, for a profile-guided build.
    train: bool,
}

impl ProfileArgs {
    fn profile(&self) -> Profile {
        if self.release { Profile::Release } else { Profile::Debug }
    }

    /// The switches named on the command line, which win over everything.
    fn overrides(&self) -> ProfileConfig {
        ProfileConfig {
            sample: None,
            cfg: Vec::new(),
            backend: self
                .backend
                .as_deref()
                .and_then(Backend::parse)
                .or(self.silo.then_some(Backend::Silo))
                .or(self.glade.then_some(Backend::Glade)),
        }
    }

    /// The profile, the package's `Idyll.toml`, and these flags, in that order
    /// of increasing authority.
    fn resolve(&self, path: &Path) -> Resolved {
        Resolved::resolve(self.profile(), path, self.overrides())
    }
}

/// `--cfg`, `--features`, `--no-default-features` and `--all-features`:
/// what the packages' `@cfg(..)` conditions are tested against.
#[derive(clap::Args)]
struct CfgArgs {
    /// Turn a `@cfg` flag on, in every package built: `--cfg fast`, `--cfg
    /// feature=gpu`. Repeat it for more.
    #[arg(long = "cfg", value_name = "FLAG")]
    cfg: Vec<String>,
    /// Turn these features of the package on, beside its default ones.
    /// Comma-separated, or repeated.
    #[arg(long, value_name = "FEATURES", value_delimiter = ',')]
    features: Vec<String>,
    /// Leave the package's default features off.
    #[arg(long)]
    no_default_features: bool,
    /// Turn every feature of the package on.
    #[arg(long)]
    all_features: bool,
    #[command(flatten)]
    jobs: JobsArgs,
}

/// `-j`, `--parallel-parts` and `--timings`: how much of the build runs at
/// once, over `[build]` in `Idyll.toml` and the `IDYLL_JOBS`,
/// `IDYLL_PARALLEL_PARTS` and `IDYLL_TIMINGS` variables.
#[derive(clap::Args)]
struct JobsArgs {
    /// How many packages are compiled at once: by default one per core
    /// (`0` too). `-j 1` compiles one at a time.
    #[arg(short = 'j', long, value_name = "N")]
    jobs: Option<usize>,
    /// Check each part of a package (the modules that import each other in
    /// a circle, together) on a thread of its own, once the parts it imports
    /// are checked, rather than one after another.
    #[arg(long)]
    parallel_parts: bool,
    /// Say, once the build is done, how long each package it compiled took
    /// and how long the whole build did.
    #[arg(long)]
    timings: bool,
}

impl JobsArgs {
    fn flags(&self) -> idyll::jobs::JobsFlags {
        idyll::jobs::JobsFlags { jobs: self.jobs, parallel_parts: self.parallel_parts.then_some(true), timings: self.timings.then_some(true) }
    }
}

impl CfgArgs {
    /// The build these say, with `profile`, for `target` or this system.
    fn config(&self, profile: Resolved, target: Option<&str>) -> pipeline::BuildConfig {
        pipeline::BuildConfig {
            profile,
            cfg: self.cfg.clone(),
            features: self.features.iter().map(|f| f.trim().to_string()).filter(|f| !f.is_empty()).collect(),
            no_default_features: self.no_default_features,
            all_features: self.all_features,
            target: target.map(str::to_string),
            jobs: self.jobs.flags(),
        }
    }
}

/// The command line, as `idyll` reads it. Started as `idyll-fmt` (a copy of
/// this executable under that name, which a release ships as a tool of its
/// own), it is `idyll fmt`: `idyll-fmt FILES... [--check]`.
fn arguments() -> Vec<std::ffi::OsString> {
    let mut args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    let started_as = args.first().and_then(|a| std::path::Path::new(a).file_stem()).map(|s| s.to_string_lossy().into_owned());
    if started_as.as_deref() == Some("idyll-fmt") {
        args.insert(1, "fmt".into());
    }
    args
}

/// The stack the whole command runs on: the compiler walks a program's
/// structure recursively, and a main thread's stack is 1 MB on Windows.
const STACK: usize = 256 << 20;

fn main() -> ExitCode {
    let run = std::thread::Builder::new().name("idyll".into()).stack_size(STACK).spawn(command).expect("the main thread starts");
    // A panic has said what it was already; the exit status is Rust's own.
    run.join().unwrap_or(ExitCode::from(101))
}

fn command() -> ExitCode {
    let cli = Cli::parse_from(arguments());
    if let Some(home) = idyll::git::home() {
        idyllic::stdlib::keep_in(&home.join("cache"));
    }
    let mut style = OutputStyle::detect();
    style.color &= !cli.no_color;
    style.unicode &= !cli.ascii;
    if cli.no_color {
        // (what the status lines go by, and the runtimes this starts, which
        // inherit it)
        // Safety: `set_var` is sound while no other thread reads or writes
        // the environment. This runs on the thread `main` spawned, `idyll`,
        // not on the main thread; but `main` does nothing but wait for it in
        // `join`, and nothing before this line starts a thread, so no other
        // thread is running. Anything that starts one must come after this.
        unsafe { std::env::set_var("NO_COLOR", "1") };
    }
    let opts = Options { debug: cli.debug, style, live: true };
    // Said once, before anything resolves a dependency.
    idyll::package::set_policy(idyll::package::Policy {
        net: if cli.offline { idyll::git::Net::Offline } else { idyll::git::Net::Allowed },
        locked: cli.locked,
        update: false,
    });
    // Say what is being done -- `Compiling`, `Finished` -- except in the
    // REPL, whose terminal is not ours to write to.
    if cli.cmd.as_ref().is_some_and(|c| !matches!(c, Cmd::Repl { .. } | Cmd::Notebook { .. })) {
        status::enable();
    }
    match cli.cmd {
        // No subcommand → the start screen, or the REPL.
        None if cli.plain || !idyll::notebook::has_terminal() => repl::run(&opts, cli.cut, None),
        // on a terminal, the notebooks' start screen, from which the line
        // REPL is one choice
        None => match idyll::notebook::start(&opts) {
            idyll::notebook::Left::Done(code) => code,
            idyll::notebook::Left::LineRepl => repl::run_starting(&opts, cli.cut, None, None),
        },
        // on a terminal, the package as a project in the notebook
        Some(Cmd::Repl { path }) if !cli.plain && idyll::notebook::has_terminal() => match idyll::notebook::project(&opts, &path) {
            Some(idyll::notebook::Left::Done(code)) => code,
            Some(idyll::notebook::Left::LineRepl) => repl::run_starting(&opts, cli.cut, Some(&path), None),
            // in no package: the line REPL says so, as it always has
            None => repl::run(&opts, cli.cut, Some(&path)),
        },
        Some(Cmd::Repl { path }) => repl::run(&opts, cli.cut, Some(&path)),
        Some(Cmd::Notebook { path }) => idyll::notebook::run(&opts, &path),
        Some(Cmd::Build { path, emit, packages, profile, cfg, target, debug_info }) => {
            let selected = select(&packages.selection(), &path);
            let mut profile = profile.resolve(&path);
            if let Some(triple) = &target {
                profile = exit_on_error(idyll::target::for_build(profile, triple));
            }
            let config = cfg.config(profile, target.as_deref());
            match &selected.paths[..] {
                [one] => build(one, &emit, &config, &opts, debug_info),
                // (each to be debugged on its own)
                many if debug_info => many.iter().map(|one| build(one, &emit, &config, &opts, true)).find(|code| *code != ExitCode::SUCCESS).unwrap_or(ExitCode::SUCCESS),
                many => build_many(many, &emit, &config, &opts),
            }
        }
        Some(Cmd::Run { path, package, profile, cfg, target, sampling, train, args }) => {
            if let Some(triple) = &target {
                exit_on_error(idyll::target::for_run(triple));
            }
            let resolved = profile.resolve(&path);
            let selection = Selection { packages: package.into_iter().collect(), ..Selection::default() };
            let selected = select(&selection, &path);
            let one = exit_on_error(selected.one("run"));
            let how = Ways { sampling, train };
            run(one, &cfg.config(resolved, None), &opts, cli.cut, &how, &args)
        }
        Some(Cmd::Test { filter, exact, path, packages, profile, cfg }) => {
            let selected = select(&packages.selection(), &path);
            let resolved = profile.resolve(&path);
            let selection = idyllic::pipeline::TestSelection { filter, exact };
            test(&selected.paths, &cfg.config(resolved, None), &opts, &selection)
        }
        Some(Cmd::Add { what, branch, tag, rev, rename, path }) => {
            let reference = match (branch, tag, rev) {
                (Some(b), _, _) => idyll::package::GitRef::Branch(b),
                (_, Some(t), _) => idyll::package::GitRef::Tag(t),
                (_, _, Some(r)) => idyll::package::GitRef::Rev(r),
                _ => idyll::package::GitRef::Default,
            };
            match idyll::add::run(&idyll::add::Options { what, reference, rename, dir: path }) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    status::error(e);
                    ExitCode::FAILURE
                }
            }
        }
        Some(Cmd::Init { path, name, workspace }) => match init::run(&init::Options { path, name, workspace }) {
            Ok(made) => {
                if workspace {
                    println!("created a workspace at {}", made.root.display());
                } else {
                    println!("created package `{}` at {}", made.name, made.root.display());
                }
                for f in &made.files {
                    println!("  {}", nearby(f).display());
                }
                if let Some(ws) = &made.joined {
                    println!("added `{}` to the members of {}", made.name, nearby(ws).display());
                }
                ExitCode::SUCCESS
            }
            Err(e) => {
                status::error(e);
                ExitCode::FAILURE
            }
        },
        Some(Cmd::Clean { path, profile, dry_run }) => match idyll::clean::run(&path, profile.as_deref(), dry_run) {
            Ok(out) if out.removed.is_empty() => {
                status::status("Clean", "nothing to remove");
                ExitCode::SUCCESS
            }
            Ok(out) => {
                let what = if dry_run { "Would remove" } else { "Removed" };
                for dir in &out.removed {
                    status::status(what, format!("{} ({})", dir.display(), idyll::clean::bytes(out.bytes)));
                }
                ExitCode::SUCCESS
            }
            Err(e) => {
                status::error(e);
                ExitCode::FAILURE
            }
        },
        Some(Cmd::Fmt { paths, check, stdout }) => {
            let out = idyll::fmt::run(&idyll::fmt::Options { paths, check, stdout, style: opts.style });
            for (_, said) in &out.failed {
                eprint!("{said}");
            }
            for file in &out.unformatted {
                eprintln!("{}: not set out", file.display());
            }
            for file in &out.changed {
                status::status("Formatted", file.display().to_string());
            }
            if out.ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
        }
        Some(Cmd::Lint { paths, fix, unsafe_fixes, deny, json }) => {
            let out = idyll::lint::run(&idyll::lint::Options { paths, fix, unsafe_fixes, deny, style: opts.style });
            if json {
                println!("{}", out.json());
            } else {
                for problem in &out.problems {
                    status::error(problem);
                }
                for (file, why) in &out.failed {
                    status::error(format!("{}: {why}", file.display()));
                }
                for f in &out.files {
                    if !f.diagnostics.is_empty() {
                        eprint!("{}", idyllic_diagnostics::render(&f.diagnostics, &f.file.display().to_string(), &f.text, opts.style));
                    }
                }
                for (file, why) in &out.skipped {
                    status::warning(format!("{}: not linted: {why}", file.display()));
                }
                for (file, why) in &out.unfixed {
                    status::warning(format!("{}: not fixed: {why}", file.display()));
                }
                for (file, n) in &out.fixed {
                    status::status("Fixed", format!("{} ({n} fix{})", file.display(), if *n == 1 { "" } else { "es" }));
                }
                let (errors, warnings, hints) = out.counts();
                let plural = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
                status::status(
                    "Linted",
                    format!(
                        "{}: {}, {}, {}",
                        plural(out.files.len(), "file", "files"),
                        plural(errors, "error", "errors"),
                        plural(warnings, "warning", "warnings"),
                        plural(hints, "hint", "hints")
                    ),
                );
            }
            if out.ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
        }
        Some(Cmd::Tree { file, json }) => match idyll::editor::tree::show(&file, json) {
            Ok(out) => {
                use std::io::Write;
                // (a reader that has gone, as `| head` goes, wants no more)
                let _ = std::io::stdout().lock().write_all(out.as_bytes());
                ExitCode::SUCCESS
            }
            Err(e) => {
                status::error(e);
                ExitCode::FAILURE
            }
        },
        Some(Cmd::Update { only, path, dry_run }) => {
            match idyll::update::run(&idyll::update::Options { dir: path, only, dry_run }) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    status::error(e);
                    ExitCode::FAILURE
                }
            }
        }
        Some(Cmd::Names { file, json }) => names(&file, json),
        Some(Cmd::Lsp { stdio: _ }) => {
            status::disable();
            match idyll::lsp::serve() {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("error: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        Some(Cmd::Rename { file, at, to, json, write }) => rename(&file, at, &to, json, write),
        Some(Cmd::Dap) => {
            // (standard output is the protocol's)
            status::disable();
            match idyll::dap::serve() {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("error: {e}");
                    ExitCode::FAILURE
                }
            }
        }
    }
}

/// `idyll names`: what the editor reads is all that is written.
fn names(file: &Path, json: bool) -> ExitCode {
    use idyll::editor::names;
    status::disable();
    match names::read(file) {
        Ok(read) => {
            let found = names::names(&read);
            if json {
                print!("{}", found.json());
            } else {
                print!("{}", found.text(&read.modules[read.this].text));
            }
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("error: {why}");
            ExitCode::from(2)
        }
    }
}

/// `idyll rename`: the edits, or why there are none.
fn rename(file: &Path, at: usize, to: &str, json: bool, write: bool) -> ExitCode {
    use idyll::editor::{names, rename};
    status::disable();
    let refused = |why: String| {
        if json {
            print!("{}", rename::json_error(&why));
        }
        eprintln!("error: {why}");
        ExitCode::FAILURE
    };
    let read = match names::read(file) {
        Ok(read) => read,
        Err(why) => return refused(why),
    };
    let edits = match rename::rename(&read, at, to) {
        Ok(edits) => edits,
        Err(why) => return refused(why),
    };
    if write && let Err(why) = rename::write(&edits) {
        return refused(why);
    }
    print!("{}", if json { rename::json(&edits) } else { rename::text(&edits) });
    ExitCode::SUCCESS
}

/// `result`'s value, or its error said and the process ended.
fn exit_on_error<T>(result: Result<T, String>) -> T {
    result.unwrap_or_else(|e| {
        status::error(e);
        std::process::exit(1);
    })
}

/// `path` as seen from the current directory, when it is inside it: `init`
/// finds a workspace by its full path, and says so more briefly.
fn nearby(path: &Path) -> PathBuf {
    let here = std::env::current_dir().ok().and_then(|d| std::fs::canonicalize(d).ok());
    let full = std::fs::canonicalize(path).ok();
    match (here, full) {
        (Some(here), Some(full)) => match full.strip_prefix(&here) {
            Ok(rest) if rest.as_os_str().is_empty() => PathBuf::from("."),
            Ok(rest) => rest.to_path_buf(),
            Err(_) => path.to_path_buf(),
        },
        _ => path.to_path_buf(),
    }
}

/// Say what compiling said.
fn report(problem: &Option<idyll::package::Diagnostic>, reported: &[pipeline::Reported]) {
    if let Some(p) = problem {
        status::problem(p);
    }
    for r in reported {
        status::diagnostics(&r.diagnostics, &r.sources);
    }
}

/// Say that a build under `root` keeps nothing for the next one, where
/// `target` is a link, or what it keeps them in is (see [`artifacts`]).
fn report_linked(package: &Option<(PathBuf, String)>, profile: Profile) {
    if let Some(link) = package.as_ref().and_then(|(root, _)| artifacts::linked(root, &artifacts::incremental_dir(root, profile))) {
        status::warning(format!(
            "{} is a link: what is built is not kept there, so the next build starts from nothing (remove the link)",
            idyll::workspace::shown(&link)
        ));
    }
}

/// The package a build was of, by name.
fn name_of(out: &BuildOutput, path: &Path) -> String {
    out.package.as_ref().map_or_else(|| idyll::workspace::shown(path), |(_, n)| n.clone())
}

/// `    Finished `debug` profile [machine] in 0.42s`
fn finished(profile: &Resolved, started: std::time::Instant) {
    status::status(
        "Finished",
        format!("`{}` profile [{}] in {}", profile.profile.name(), profile.how(), status::elapsed(started.elapsed())),
    );
}

/// `error: could not compile `app` due to 2 previous errors`
fn could_not_compile(name: &str, errors: usize) -> ExitCode {
    status::error(format!("could not compile `{name}` due to {errors} previous error{}", if errors == 1 { "" } else { "s" }));
    ExitCode::FAILURE
}

/// Discover and compile the package at `path`, and write what its profile
/// (or `emit`) asks for.
fn build(path: &Path, emit: &[String], config: &pipeline::BuildConfig, opts: &Options, debug_info: bool) -> ExitCode {
    let (profile, target) = (config.profile, config.target.as_deref());
    let started = std::time::Instant::now();
    let out = match debug_info {
        true => pipeline::build_debuggable(path, config.clone(), opts),
        false => pipeline::build(path, config.clone(), opts),
    };
    report(&out.problem, &out.reported);
    report_linked(&out.package, profile.profile);
    let name = name_of(&out, path);
    if out.errors() > 0 {
        return could_not_compile(&name, out.errors());
    }
    match write_artifacts(&out, &name, emit, profile, target, opts) {
        Ok(profile) => {
            finished(&profile, started);
            ExitCode::SUCCESS
        }
        Err(e) => {
            status::error(e);
            ExitCode::FAILURE
        }
    }
}

/// [`build`] for several packages of a workspace, sharing what they have in
/// common. Nothing runs: `run` takes one package.
fn build_many(paths: &[PathBuf], emit: &[String], config: &pipeline::BuildConfig, opts: &Options) -> ExitCode {
    let (profile, target) = (config.profile, config.target.as_deref());
    let started = std::time::Instant::now();
    let paths: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
    let out = pipeline::build_each(&paths, config.clone(), opts);
    report(&out.problem, &out.reported);
    if let Some(first) = out.each.first() {
        report_linked(&first.package, profile.profile);
    }
    if out.errors() > 0 {
        return could_not_compile("the workspace", out.errors());
    }
    let mut used = profile;
    for (built, path) in out.each.iter().zip(&paths) {
        match write_artifacts(built, &name_of(built, path), emit, profile, target, opts) {
            Ok(p) => used = p,
            Err(e) => {
                status::error(e);
                return ExitCode::FAILURE;
            }
        }
    }
    finished(&used, started);
    ExitCode::SUCCESS
}

/// Write what a build of a program makes: an executable, for a Silo build
/// -- or what `emit` asks for instead. A package with nothing to run is
/// only checked. Answers the profile as it turned out: a Silo build nobody
/// asked for gives way to Glade when it cannot be had. For a `target`, the
/// executable (or library) is built for that system, and where it went is
/// printed on standard output, for a script to take.
fn write_artifacts(
    out: &BuildOutput,
    name: &str,
    emit: &[String],
    profile: Resolved,
    target: Option<&str>,
    opts: &Options,
) -> Result<Resolved, String> {
    if !out.runnable() {
        if !emit.is_empty() {
            status::warning(format!("`{name}` has nothing to run, so nothing to emit: give it a `main`, or an expression"));
        }
        return Ok(profile);
    }
    let wants = |kind: &str| emit.iter().any(|e| e == kind);
    let exe = wants("exe") || (emit.is_empty() && profile.backend == Backend::Silo);
    if emit.is_empty() && !exe {
        return Ok(profile);
    }
    let Some((root, _)) = &out.package else {
        let why = "a file of its own has no `target` to write to: make it a package with `idyll init`";
        return match profile.fallback() {
            Some(glade) if emit.is_empty() => {
                status::warning(format!("`{name}` was not built into native code: {why}; it runs on Glade"));
                Ok(glade)
            }
            _ => Err(format!("`{name}`: {why}")),
        };
    };
    let lowering = Lowering::new(out, name, profile.profile, opts, Variant::Plain);
    if wants("cut") {
        let program = lowering.get()?;
        let file = artifacts::cut_path(root, profile.profile, name);
        // (what is kept is that very file)
        if !lowering.kept() {
            artifacts::write(root, &file, &program.cut)?;
        }
        status::status("Emitted", idyll::workspace::shown(&file));
    }
    if !exe {
        return Ok(profile);
    }
    match executable_for(out, &lowering, root, name, profile, target) {
        Ok(made) => {
            if target.is_some() {
                println!("{}", idyll::workspace::shown(&made));
            }
            Ok(profile)
        }
        Err(native::Failure::Unavailable(why)) if !wants("exe") && profile.fallback().is_some() => {
            status::warning(format!("`{name}` was not built into native code: {why}; it runs on Glade"));
            Ok(profile.fallback().expect("checked"))
        }
        Err(e) => Err(e.to_string()),
    }
}

/// `idyll run --release --train`: the package built by Silo counted, run
/// with `args`, and what it did kept as `target/<profile>/pgo.profdata`,
/// which every later Silo build of the package is guided by (see
/// [`native::guide`]). Answers the program's status.
fn train(out: &BuildOutput, name: &str, profile: Resolved, opts: &Options, started: std::time::Instant, args: &[String]) -> ExitCode {
    if profile.backend != Backend::Silo {
        status::error(format!(
            "a training run is for a build Silo makes, which `{}` is not: `idyll run --release --train` trains a release build",
            profile.profile.name()
        ));
        return ExitCode::FAILURE;
    }
    let Some((root, _)) = &out.package else {
        status::error("a file of its own has no `target` to keep a profile in: make it a package with `idyll init`");
        return ExitCode::FAILURE;
    };
    let linked = idyllic::pipeline::link_compiled(&out.packages(), opts);
    let cut = match native::cut(&linked) {
        Ok(cut) => cut,
        Err(e) => {
            status::error(e.to_string());
            return ExitCode::FAILURE;
        }
    };
    let exe = artifacts::exe_path(root, profile.profile, name);
    let to = native::guide_path(root, profile.profile);
    finished(&profile, started);
    status::status("Training", format!("`{name}`, into {}", idyll::workspace::shown(&to)));
    match native::train(cut, root, &exe, name, &to, args) {
        Ok(code) => ExitCode::from(code as u8),
        Err(e) => {
            status::error(e);
            ExitCode::FAILURE
        }
    }
}

/// The executable of a program, compiled unless the one there was made
/// from this very package.
fn executable(out: &BuildOutput, lowering: &Lowering, root: &Path, name: &str, profile: Resolved) -> Result<PathBuf, native::Failure> {
    executable_for(out, lowering, root, name, profile, None)
}

/// A built program's Cut, of one [`Variant`]: read back from
/// [`idyll::cut_cache`] when an earlier build of the very same program kept
/// it, or else linked and lowered -- which for a large program takes a
/// while, and is said -- and kept for the next build. Worked out the first
/// time it is asked for, and only then: an executable that is up to date
/// needs no Cut at all.
struct Lowering<'a> {
    out: &'a BuildOutput,
    name: &'a str,
    opts: &'a Options,
    variant: Variant,
    cache: Option<CutCache>,
    made: std::cell::OnceCell<Result<Lowered, String>>,
    kept: std::cell::Cell<bool>,
}

impl<'a> Lowering<'a> {
    fn new(out: &'a BuildOutput, name: &'a str, profile: Profile, opts: &'a Options, variant: Variant) -> Lowering<'a> {
        let cache = match (&out.package, out.fingerprint) {
            (Some((root, _)), Some(fingerprint)) => CutCache::new(root, profile, name, fingerprint, variant),
            _ => None,
        };
        Lowering { out, name, opts, variant, cache, made: std::cell::OnceCell::new(), kept: std::cell::Cell::new(false) }
    }

    fn get(&self) -> Result<&Lowered, String> {
        self.made.get_or_init(|| self.make()).as_ref().map_err(String::clone)
    }

    /// Whether what [`Lowering::get`] gave is in the cache's file.
    fn kept(&self) -> bool {
        self.kept.get()
    }

    /// The cache's file, if what [`Lowering::get`] gave is in it.
    fn kept_at(&self) -> Option<&Path> {
        self.cache.as_ref().filter(|_| self.kept()).map(CutCache::path)
    }

    fn make(&self) -> Result<Lowered, String> {
        if let Some(kept) = self.cache.as_ref().and_then(CutCache::load) {
            self.kept.set(true);
            return Ok(kept);
        }
        status::status("Lowering", format!("{} to Cut", self.name));
        let linked = idyllic::pipeline::lower_compiled(&self.out.packages(), self.opts, self.variant.marked());
        if !linked.not_lowered.is_empty() {
            return Err(format!("`{}` could not be lowered to Cut -- this is a bug in idyll: {}", self.name, linked.not_lowered.join("; ")));
        }
        let cut = native::cut(&linked).map_err(|e| e.to_string())?.to_string();
        let lowered = Lowered { cut, ran_main: linked.ran_main, body_type: linked.body_type.clone() };
        // (only a program that compiled without an error is lowered at all)
        if let Some(cache) = &self.cache
            && !linked.has_errors()
        {
            self.kept.set(cache.store(&lowered));
        }
        Ok(lowered)
    }
}

/// [`executable`], for the system `target` names, or this one: for another,
/// what Silo builds for it, under its triple, and known by the package and
/// the triple together.
fn executable_for(
    out: &BuildOutput,
    lowering: &Lowering,
    root: &Path,
    name: &str,
    profile: Resolved,
    target: Option<&str>,
) -> Result<PathBuf, native::Failure> {
    let cut = || lowering.get().map(|l| l.cut.as_str()).map_err(native::Failure::Failed);
    let exe = match target {
        Some(triple) => {
            let library = idyllic::runtime::is_library(cut()?);
            artifacts::built_for_path(root, profile.profile, triple, name, library)
        }
        None => artifacts::exe_path(root, profile.profile, name),
    };
    // A training run's profile, for this system's build: a new one is a new
    // executable.
    let guide = target.is_none().then(|| native::guide(root, profile.profile)).flatten();
    let fingerprint = out.fingerprint.map(|f| native::keyed(f, target)).map(|f| match &guide {
        Some(g) => native::guided(f, g),
        None => f,
    });
    if fingerprint.is_some_and(|f| native::fresh(&exe, f)) {
        return Ok(exe);
    }
    let cut = cut()?;
    let to = idyll::workspace::shown(&exe);
    match target {
        Some(triple) => status::status("Building", format!("{name} with Silo for {triple} ({to})")),
        None => status::status("Building", format!("{name} with Silo ({to})")),
    }
    if let Some(g) = &guide {
        status::status("Guided", format!("by {}", idyll::workspace::shown(g)));
    }
    native::compile_guided(cut, root, &exe, name, fingerprint, target, guide.as_deref())?;
    Ok(exe)
}

/// `idyll test`: each package's tests, one package after another, the rest
/// going on when one's fail. It fails if any did, or if a filter was given
/// and no test of any of them met it.
fn test(paths: &[PathBuf], config: &pipeline::BuildConfig, opts: &Options, selection: &idyllic::pipeline::TestSelection) -> ExitCode {
    let mut names = Vec::new();
    let (mut ran, mut failed) = (0, false);
    for path in paths {
        let (name, tests) = test_one(path, config, opts, selection);
        names.push(format!("`{name}`"));
        match tests {
            Some(n) => ran += n,
            None => failed = true,
        }
    }
    if failed {
        return ExitCode::FAILURE;
    }
    if let Some(filter) = selection.filter.as_ref().filter(|_| ran == 0) {
        status::error(format!(
            "no test of {} {}",
            names.join(", "),
            if selection.exact {
                format!("is called `{filter}`: `--exact` takes a test's whole name, `Module.test`")
            } else {
                format!("has `{filter}` in its name")
            }
        ));
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

/// The package at `path` built with its tests for its program, and each test
/// run in a process of its own (`idyll::testing`), on the profile's runtime:
/// Glade, or an executable Silo builds of the tests. Its name, and how many
/// tests ran, if all of them passed.
fn test_one(path: &Path, config: &pipeline::BuildConfig, opts: &Options, selection: &idyllic::pipeline::TestSelection) -> (String, Option<usize>) {
    let profile = config.profile;
    let started = std::time::Instant::now();
    let out = pipeline::build_tests(path, config.clone(), opts, selection);
    report(&out.problem, &out.reported);
    report_linked(&out.package, profile.profile);
    let name = name_of(&out, path);
    if out.errors() > 0 {
        let _ = could_not_compile(&name, out.errors());
        return (name, None);
    }
    let linked = idyllic::pipeline::link_compiled(&out.packages(), opts);
    let Some(cut) = linked.cut.as_deref() else {
        status::error(format!("`{name}`'s tests were not lowered to Cut: {}", linked.not_lowered.join("; ")));
        return (name, None);
    };
    let mut profile = profile;
    let mut exe = None;
    if profile.backend == Backend::Silo {
        match tests_executable(&out, cut, &name, profile) {
            Ok(made) => exe = Some(made),
            Err(native::Failure::Unavailable(why)) if profile.fallback().is_some() => {
                status::warning(format!("`{name}`'s tests were not built into native code: {why}; running them on Glade"));
                profile = profile.fallback().expect("checked");
            }
            Err(e) => {
                status::error(e.to_string());
                return (name, None);
            }
        }
    }
    let runner = match &exe {
        Some(exe) => idyll::testing::Runner::Silo(exe),
        None => idyll::testing::Runner::Glade(cut),
    };
    finished(&profile, started);
    status::status("Running", format!("`{name}`'s tests"));
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    match idyll::testing::run_each_on(runner, threads) {
        // (none, of those asked for by name, is for `test` to say)
        Ok(told) if told.is_empty() && selection.filter.is_some() => (name, Some(0)),
        Ok(told) => {
            print!("{}", idyll::testing::report(&told));
            (name, told.iter().all(|t| t.passed).then_some(told.len()))
        }
        Err(why) => {
            status::error(why);
            (name, None)
        }
    }
}

/// The executable Silo builds of a package's tests, `cut`, in its `target`
/// for the profile: what `idyll test` runs each test with on Silo.
fn tests_executable(out: &BuildOutput, cut: &str, name: &str, profile: Resolved) -> Result<PathBuf, native::Failure> {
    let Some((root, _)) = &out.package else {
        return Err(native::Failure::Unavailable("a file of its own has no `target` to put an executable in".into()));
    };
    let exe = artifacts::tests_exe_path(root, profile.profile, name);
    let shown = idyll::workspace::shown(&exe);
    if idyllic::runtime::is_library(cut) {
        return Err(native::Failure::Failed(format!("`{name}`'s tests export functions to C, so Silo builds them into a library, not a program to run ({shown})")));
    }
    idyll::testing::executable(cut, root, &exe, || status::status("Building", format!("{name}'s tests with Silo ({shown})")))?;
    Ok(exe)
}

/// Build the package at `path` and run it, as `how` says: sampled, or
/// counted for a profile-guided build.
fn run(path: &Path, config: &pipeline::BuildConfig, opts: &Options, cut: bool, how: &Ways, args: &[String]) -> ExitCode {
    let profile = config.profile;
    let started = std::time::Instant::now();
    let out = pipeline::build(path, config.clone(), opts);
    report(&out.problem, &out.reported);
    report_linked(&out.package, profile.profile);
    let name = name_of(&out, path);
    if out.errors() > 0 {
        return could_not_compile(&name, out.errors());
    }
    if !out.runnable() {
        status::error(format!("`{name}` has nothing to run: give it a `main`, or an expression"));
        return ExitCode::FAILURE;
    }
    if how.train {
        return train(&out, &name, profile, opts, started, args);
    }
    let root = out.package.as_ref().map(|(root, _)| root.clone());
    // Where a sampled run writes its stacks: where `--profile-to` says, or
    // for `profile = true`, beside the build.
    let sampled_to = how.sampling.profile_to.clone().or_else(|| {
        profile.sample.then(|| match &root {
            Some(root) => artifacts::profile_dir(root, profile.profile).join("profile.folded"),
            None => PathBuf::from("profile.folded"),
        })
    });
    let mut profile = profile;
    let flags = match &sampled_to {
        None => {
            if how.sampling.sample_every.is_some() || how.sampling.sample_hz.is_some() {
                status::warning("`--sample-every` and `--sample-hz` say how a profile is sampled, and there is none without `--profile-to`");
            }
            Vec::new()
        }
        Some(to) => {
            // Glade samples a run; a native executable has no sampler.
            if profile.backend == Backend::Silo {
                status::note("Profiling", format!("`{name}` on Glade, which samples it: Silo's executable has no sampler"));
                profile = Resolved { backend: Backend::Glade, ..profile };
            }
            let made = match (&root, &how.sampling.profile_to, to.parent()) {
                // (in `target`, as a build's files are written)
                (Some(root), None, _) => artifacts::clear(root, to),
                (_, _, Some(dir)) if !dir.as_os_str().is_empty() => std::fs::create_dir_all(dir).map_err(|e| format!("could not create {}: {e}", dir.display())),
                _ => Ok(()),
            };
            if let Err(e) = made {
                status::error(e);
                return ExitCode::FAILURE;
            }
            let to = std::path::absolute(to).unwrap_or_else(|_| to.clone());
            let mut flags = vec!["--profile-to".to_string(), to.to_string_lossy().into_owned()];
            if let Some(n) = how.sampling.sample_every {
                flags.extend(["--sample-every".to_string(), n.to_string()]);
            }
            if let Some(hz) = how.sampling.sample_hz {
                flags.extend(["--sample-hz".to_string(), hz.to_string()]);
            }
            flags
        }
    };
    if profile.backend == Backend::Silo {
        let made = match &out.package {
            Some((root, _)) => {
                let lowering = Lowering::new(&out, &name, profile.profile, opts, Variant::Plain);
                executable(&out, &lowering, root, &name, profile)
            }
            None => Err(native::Failure::Unavailable("a file of its own has no `target` to put an executable in".into())),
        };
        match made {
            Ok(exe) => {
                finished(&profile, started);
                status::status("Running", format!("`{}`", idyll::workspace::shown(&exe)));
                return match native::run(&exe, args) {
                    Ok(code) => ExitCode::from(code as u8),
                    Err(e) => {
                        status::error(e);
                        ExitCode::FAILURE
                    }
                };
            }
            Err(native::Failure::Unavailable(why)) if profile.fallback().is_some() => {
                status::warning(format!("`{name}` was not built into native code: {why}; running it on Glade"));
                profile = profile.fallback().expect("checked");
            }
            Err(e) => {
                status::error(e.to_string());
                return ExitCode::FAILURE;
            }
        }
    }
    let lowering = Lowering::new(&out, &name, profile.profile, opts, Variant::Run);
    let lowered = match lowering.get() {
        Ok(lowered) => lowered,
        Err(why) => {
            status::error(why);
            return ExitCode::FAILURE;
        }
    };
    finished(&profile, started);
    status::status("Running", format!("`{name}`"));
    // (the kept file itself, when there is one, so that Glade reuses what it
    // compiled it to)
    let ran = match lowering.kept_at() {
        Some(file) => idyllic::pipeline::run_cut_file(file, &lowered.cut, opts, args.to_vec(), flags, lowered.ran_main, lowered.body_type.clone()),
        None => idyllic::pipeline::run_cut_with(&lowered.cut, opts, args.to_vec(), flags, lowered.ran_main, lowered.body_type.clone()),
    };
    if let Some(report) = ran.cut_report().filter(|_| cut) {
        print!("{report}");
    }
    let shown = ran.display("", "", opts.style);
    if !shown.is_empty() {
        println!("{shown}");
    }
    match &ran.evaluation {
        _ if ran.has_errors() => ExitCode::FAILURE,
        // what the program asked for
        Some(Evaluation::Exited(code)) => ExitCode::from(*code as u8),
        Some(Evaluation::Stopped(_) | Evaluation::Failed(_)) => ExitCode::FAILURE,
        _ => ExitCode::SUCCESS,
    }
}
