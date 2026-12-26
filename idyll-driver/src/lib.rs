//! The Idyll **build system**: filesystem package discovery
//! ([`package`], [`workspace`]), dependencies fetched from git and pinned in
//! `Idyll.lock` ([`git`], [`lock`], [`semver`]), the package graph compiled in
//! order with each unchanged package read back from the last build
//! ([`pipeline`], [`incremental`]), and programs lowered to Cut -- kept for
//! the next build of an unchanged program ([`cut_cache`]) -- and run on
//! Idyll's runtimes: Glade, or Silo for native code ([`native`]).
//!
//! The REPL's searching is here too: [`find`] (by name, or by type, as
//! Hoogle does), [`prove`] (a term of a type), and the pop-ups that show
//! them and the compiler's IRs ([`finder`], [`viewer`]).
//!
//! It sits on top of the compiler (compiler/, `idyllic`), which checks one
//! package at a time against the packages it depends on, compiled. The `idyll`
//! binary -- the CLI and the REPL -- is a thin shell over this crate.

pub mod add;
pub mod artifacts;
pub mod clean;
pub mod complete;
pub mod cut_cache;
pub mod dap;
pub mod editor;
pub mod find;
pub mod finder;
pub mod fmt;
pub mod framing;
pub mod git;
pub mod highlight;
pub mod incremental;
pub mod init;
pub mod jobs;
pub mod lint;
pub mod lock;
pub mod live;
pub mod lsp;
pub mod native;
pub mod notebook;
pub mod package;
pub mod pipeline;
pub mod profile;
pub mod prove;
pub mod semver;
pub mod status;
pub mod std_copy;
pub mod target;
pub mod testing;
pub mod toml_text;
pub mod tour;
pub mod update;
pub mod user_dirs;
pub mod viewer;
pub mod workspace;

pub use profile::{Backend, Profile, Resolved};
