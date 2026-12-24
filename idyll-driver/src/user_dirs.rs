//! Where `idyll` keeps what is this user's: a cache that can be made again
//! (the standard library's sources, for an editor to open), and data that
//! cannot (the REPL's history).
//!
//! Each is in the user's own directories, as the system names them, rather
//! than in the shared temporary directory, which anyone on the machine can
//! write to, or the directory `idyll` happens to be run in, which may be a
//! repository someone else wrote.

use std::path::{Path, PathBuf};

/// The user's cache directory for Idyll: `$XDG_CACHE_HOME/idyll` (or
/// `~/.cache/idyll`), `~/Library/Caches/idyll` on macOS, and
/// `%LOCALAPPDATA%\idyll` on Windows.
pub fn cache_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        return absolute_var("LOCALAPPDATA").map(|d| d.join("idyll"));
    }
    if cfg!(target_os = "macos") {
        return home().map(|h| h.join("Library/Caches/idyll"));
    }
    absolute_var("XDG_CACHE_HOME").or_else(|| home().map(|h| h.join(".cache"))).map(|d| d.join("idyll"))
}

/// The user's data directory for Idyll: `$XDG_DATA_HOME/idyll` (or
/// `~/.local/share/idyll`), `~/Library/Application Support/idyll` on macOS,
/// and `%APPDATA%\idyll` on Windows.
pub fn data_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        return absolute_var("APPDATA").map(|d| d.join("idyll"));
    }
    if cfg!(target_os = "macos") {
        return home().map(|h| h.join("Library/Application Support/idyll"));
    }
    absolute_var("XDG_DATA_HOME").or_else(|| home().map(|h| h.join(".local/share"))).map(|d| d.join("idyll"))
}

/// `dir`, made if it is not there: on Unix, a directory made here is this
/// user's alone.
pub fn ensure(dir: &Path) -> std::io::Result<()> {
    let mut make = std::fs::DirBuilder::new();
    make.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut make, 0o700);
    make.create(dir)
}

/// The variable `name`, when it is set to an absolute path (the XDG rule:
/// a relative one is ignored).
fn absolute_var(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute())
}

fn home() -> Option<PathBuf> {
    absolute_var("HOME")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn the_users_own_directories_are_where_the_system_says() {
        // (read, not set: other tests run beside this one)
        if let Some(cache) = cache_dir() {
            assert!(cache.is_absolute() && cache.ends_with("idyll"), "{}", cache.display());
            assert!(!cache.starts_with(std::env::temp_dir()) || std::env::var_os("XDG_CACHE_HOME").is_some());
        }
        if let Some(data) = data_dir() {
            assert!(data.is_absolute() && data.ends_with("idyll"), "{}", data.display());
        }
    }
}
