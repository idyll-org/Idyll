//! **How much of a build runs at once.**
//!
//! A build is two systems, each with its own setting:
//!
//! - **The build system** compiles every package on a thread of its own as
//!   soon as the packages it depends on are compiled, as many at a time as
//!   the computer has cores (see `pipeline::compile_graph`). Packages that do
//!   not depend on each other -- a package's dependencies, a workspace's
//!   members -- compile side by side.
//! - **The compiler of one package** checks its parts, the strongly connected
//!   components of its modules' imports (see `idyllic::parts`), one after
//!   another; with `parallel-parts`, each part on a thread of its own once the
//!   parts it imports are checked (see `idyllic::pipeline::Deps`).
//!
//! The threads are a pool of workers, one per core, that the packages (or
//! parts) waiting to be compiled are handed to as they become ready: what
//! Idyll's own green threads are, tasks run on as many system threads as
//! there are cores. The Rust compiler's values are not shared between
//! threads, so a worker is given what it compiles against as bytes, and reads
//! them back once.
//!
//! Both are set in the manifest at the root of the build (the workspace's, in
//! a workspace), and an environment variable wins over it:
//!
//! ```toml
//! [build]
//! jobs = 4                  # packages compiled at once; default: one per core
//! parallel-parts = true     # each part of a package on a thread of its own
//! ```
//!
//! `IDYLL_JOBS=1` compiles one package at a time, on the thread the command
//! runs on, as before; `IDYLL_PARALLEL_PARTS=1` (or `0`) turns parallel parts
//! on (or off).
//!
//! **What is built does not depend on either.** A package names its things
//! with uniques from a slot of its own, given by where it is in the build's
//! order and not by how big the packages before it came out, so it is the
//! same package whichever finishes first. With `parallel-parts` each part
//! likewise names its things in a window of its own: the program is the same
//! whichever part finishes first, but its uniques are not those the parts
//! checked one after another would have had, so a build with it and one
//! without do not share what they keep in the incremental cache.

use std::path::Path;

/// How big a stack a thread that compiles a package has: what the commands
/// run on (see `STACK` in `main.rs`), as the compiler walks a program's
/// structure recursively.
pub const WORKER_STACK: usize = 256 << 20;

/// What a `[build]` section says. Absent means the default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BuildSection {
    /// `jobs = N`: how many packages are compiled at once.
    pub jobs: Option<usize>,
    /// `parallel-parts = true`: each part of a package on a thread of its own.
    pub parallel_parts: Option<bool>,
}

/// How much of a build runs at once, worked out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Jobs {
    /// How many packages are compiled at once: at least one.
    pub jobs: usize,
    /// Whether a package's parts are checked at once.
    pub parallel_parts: bool,
}

impl Default for Jobs {
    /// One package per core, its parts one after another.
    fn default() -> Jobs {
        Jobs { jobs: cores(), parallel_parts: false }
    }
}

impl Jobs {
    /// What a build at `path` runs at once: its manifest's `[build]` (its
    /// workspace root's, if it is in one), under the environment's.
    pub fn for_path(path: &Path) -> Jobs {
        let config = crate::workspace::Workspace::find(path)
            .ok()
            .flatten()
            .map(|ws| ws.manifest)
            .or_else(|| crate::package::Manifest::find(path))
            .map(|m| m.build)
            .unwrap_or_default();
        Jobs::from_config(config, |name| std::env::var(name).ok())
    }

    /// `config`, under the variables `env` reads.
    pub fn from_config(config: BuildSection, env: impl Fn(&str) -> Option<String>) -> Jobs {
        let jobs = env("IDYLL_JOBS").and_then(|v| parse_jobs(&v)).or(config.jobs).unwrap_or_else(cores);
        let parallel_parts = env("IDYLL_PARALLEL_PARTS").and_then(|v| parse_bool(&v)).or(config.parallel_parts).unwrap_or(false);
        Jobs { jobs: jobs.max(1), parallel_parts }
    }
}

/// How many cores the computer has, for as many threads.
pub fn cores() -> usize {
    std::thread::available_parallelism().map_or(1, |c| c.get())
}

/// `4`; `0` means the default, one per core.
pub fn parse_jobs(value: &str) -> Option<usize> {
    match value.trim().parse::<usize>() {
        Ok(0) => Some(cores()),
        Ok(n) => Some(n),
        Err(_) => None,
    }
}

/// `true`, `1`, `yes`, `on`; `false`, `0`, `no`, `off`.
pub fn parse_bool(value: &str) -> Option<bool> {
    match value.trim().trim_matches('"').to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_environment_wins_over_the_manifest() {
        let config = BuildSection { jobs: Some(3), parallel_parts: Some(true) };
        let none = |_: &str| None;
        assert_eq!(Jobs::from_config(config, none), Jobs { jobs: 3, parallel_parts: true });
        let env = |name: &str| match name {
            "IDYLL_JOBS" => Some("1".to_string()),
            "IDYLL_PARALLEL_PARTS" => Some("0".to_string()),
            _ => None,
        };
        assert_eq!(Jobs::from_config(config, env), Jobs { jobs: 1, parallel_parts: false });
    }

    #[test]
    fn by_default_a_package_per_core_and_its_parts_in_order() {
        let jobs = Jobs::from_config(BuildSection::default(), |_| None);
        assert_eq!(jobs, Jobs { jobs: cores(), parallel_parts: false });
        assert_eq!(parse_jobs("0"), Some(cores()));
        assert_eq!(parse_jobs("x"), None);
    }
}
