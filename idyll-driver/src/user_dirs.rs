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

/// The user's config directory for Idyll, where `config.toml` is:
/// `$XDG_CONFIG_HOME/idyll` (or `~/.config/idyll`), `~/Library/Application
/// Support/idyll` on macOS, and `%APPDATA%\idyll` on Windows.
pub fn config_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        return absolute_var("APPDATA").map(|d| d.join("idyll"));
    }
    if cfg!(target_os = "macos") {
        return home().map(|h| h.join("Library/Application Support/idyll"));
    }
    absolute_var("XDG_CONFIG_HOME").or_else(|| home().map(|h| h.join(".config"))).map(|d| d.join("idyll"))
}

/// The user's documents folder: `~/Documents` on macOS and Windows, and on
/// Linux the XDG documents folder (`XDG_DOCUMENTS_DIR`, or what
/// `user-dirs.dirs` names), or `~/Documents`.
pub fn documents_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        return absolute_var("USERPROFILE").map(|d| d.join("Documents"));
    }
    let home = home()?;
    if cfg!(target_os = "macos") {
        return Some(home.join("Documents"));
    }
    if let Some(dir) = absolute_var("XDG_DOCUMENTS_DIR") {
        return Some(dir);
    }
    let dirs = absolute_var("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config")).join("user-dirs.dirs");
    if let Ok(text) = std::fs::read_to_string(dirs) {
        for line in text.lines() {
            if let Some(v) = line.trim().strip_prefix("XDG_DOCUMENTS_DIR=") {
                let v = v.trim().trim_matches('"');
                let path = match v.strip_prefix("$HOME") {
                    Some(rest) => home.join(rest.trim_start_matches('/')),
                    None => PathBuf::from(v),
                };
                if path.is_absolute() && path != home {
                    return Some(path);
                }
            }
        }
    }
    Some(home.join("Documents"))
}

/// Where new notebooks go: `notebooks = "..."` in `config.toml` in the
/// config directory, and otherwise `Idyll` in the documents folder.
pub fn notebooks_dir() -> Option<PathBuf> {
    let set = config_dir().and_then(|d| std::fs::read_to_string(d.join("config.toml")).ok()).and_then(|t| setting(&t, "notebooks"));
    match set {
        Some(dir) => {
            let dir = match dir.strip_prefix("~/") {
                Some(rest) => home()?.join(rest),
                None => PathBuf::from(dir),
            };
            Some(dir)
        }
        None => documents_dir().map(|d| d.join("Idyll")),
    }
}

/// A top-level `key = "value"` of a TOML file, before its first table.
fn setting(toml: &str, key: &str) -> Option<String> {
    for line in toml.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            break;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        if k.trim() == key {
            let v = v.trim();
            let v = v.split_once(" #").map_or(v, |(v, _)| v).trim();
            return v.strip_prefix('"').and_then(|v| v.strip_suffix('"')).map(str::to_string);
        }
    }
    None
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
    absolute_var("HOME").or_else(|| if cfg!(windows) { absolute_var("USERPROFILE") } else { None })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setting_is_read_before_the_first_table() {
        let toml = "# mine\nnotebooks = \"~/notes\" # where\n[keys]\nnotebooks = \"no\"\n";
        assert_eq!(setting(toml, "notebooks").as_deref(), Some("~/notes"));
        assert_eq!(setting("[keys]\nnotebooks = \"no\"\n", "notebooks"), None);
    }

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
