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

/// The user's `config.toml`, in [`config_dir`].
pub fn config_file() -> Option<PathBuf> {
    config_dir().map(|d| d.join("config.toml"))
}

/// A top-level `key = "value"` of the user's `config.toml`, if it is set.
pub fn config_setting(key: &str) -> Option<String> {
    config_file().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| setting(&t, key))
}

/// What a new `config.toml` says: each setting there is, explained.
const NEW_CONFIG: &str = "# Idyll's settings: each is `name = \"value\"`, above any [table].

# The keys the notebook's editor uses: \"vim\" (the default) or \"helix\".
# The line REPL (`idyll repl`) uses vim's keys too, or with \"helix\" its own.
keys = \"vim\"

# Where new notebooks go (otherwise Idyll in the documents folder).
# notebooks = \"~/Idyll\"
";

/// The lines a `config.toml` with no `keys` setting gets at its top.
const KEYS_SETTING: &str = "# The keys the notebook's editor uses: \"vim\" (the default) or \"helix\".
# The line REPL (`idyll repl`) uses vim's keys too, or with \"helix\" its own.
keys = \"vim\"

";

/// The user's `config.toml`, for them to edit (`:config` in a notebook):
/// made, saying what each setting is, if it is not there, and with a
/// `keys` line put at its top if it has none.
pub fn config_to_edit() -> Result<PathBuf, String> {
    let file = config_file().ok_or("there is no config folder: neither HOME nor APPDATA is set")?;
    ready_to_edit(&file)?;
    Ok(file)
}

/// `file`, a `config.toml`, made or given its `keys` line as
/// [`config_to_edit`] says.
fn ready_to_edit(file: &Path) -> Result<(), String> {
    let shown = file.display();
    match std::fs::read_to_string(file) {
        Ok(text) if setting(&text, "keys").is_some() => {}
        Ok(text) => std::fs::write(file, format!("{KEYS_SETTING}{text}")).map_err(|e| format!("could not write {shown}: {e}"))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            ensure(file.parent().expect("a file in a folder")).map_err(|e| format!("could not make the folder for {shown}: {e}"))?;
            std::fs::write(file, NEW_CONFIG).map_err(|e| format!("could not write {shown}: {e}"))?;
        }
        Err(e) => return Err(format!("could not read {shown}: {e}")),
    }
    Ok(())
}

/// A file watched for changes by when it last changed and how long it is,
/// as the notebook watches its own file: `config.toml`, whose settings
/// apply as soon as it is saved, from the notebook or from anywhere else.
pub struct Watch {
    path: Option<PathBuf>,
    seen: Option<(std::time::SystemTime, u64)>,
}

impl Watch {
    /// A watch on the user's `config.toml`.
    pub fn config() -> Watch {
        Watch::at(config_file())
    }

    /// A watch on `path`, as it is now.
    pub fn at(path: Option<PathBuf>) -> Watch {
        let seen = path.as_deref().and_then(Watch::stamp);
        Watch { path, seen }
    }

    fn stamp(path: &Path) -> Option<(std::time::SystemTime, u64)> {
        let meta = std::fs::metadata(path).ok()?;
        Some((meta.modified().ok()?, meta.len()))
    }

    /// Whether the file changed (or was made, or went) since it was last
    /// looked at.
    pub fn changed(&mut self) -> bool {
        let now = self.path.as_deref().and_then(Watch::stamp);
        let changed = now != self.seen;
        self.seen = now;
        changed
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
    fn a_watch_sees_a_file_change_come_and_go() {
        let dir = std::env::temp_dir().join(format!("IdyllWatch{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("made");
        let file = dir.join("config.toml");
        let mut watch = Watch::at(Some(file.clone()));
        assert!(!watch.changed(), "nothing there, nothing changed");
        std::fs::write(&file, "keys = \"vim\"\n").expect("write");
        assert!(watch.changed(), "made");
        assert!(!watch.changed(), "once");
        std::fs::write(&file, "keys = \"helix\"\n").expect("write");
        assert!(watch.changed(), "saved again");
        std::fs::remove_file(&file).expect("gone");
        assert!(watch.changed(), "gone");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_config_to_edit_is_made_or_given_a_keys_line_and_otherwise_left_alone() {
        let dir = std::env::temp_dir().join(format!("IdyllConfig{}", std::process::id()));
        let file = dir.join("idyll").join("config.toml");
        ready_to_edit(&file).expect("made");
        let made = std::fs::read_to_string(&file).expect("there");
        assert_eq!(setting(&made, "keys").as_deref(), Some("vim"), "{made}");
        std::fs::write(&file, "notebooks = \"~/n\"\n").expect("write");
        ready_to_edit(&file).expect("keys added");
        let added = std::fs::read_to_string(&file).expect("there");
        assert_eq!(setting(&added, "keys").as_deref(), Some("vim"), "{added}");
        assert_eq!(setting(&added, "notebooks").as_deref(), Some("~/n"), "what was there stays: {added}");
        std::fs::write(&file, "keys = \"helix\"\n").expect("write");
        ready_to_edit(&file).expect("left");
        assert_eq!(std::fs::read_to_string(&file).expect("there"), "keys = \"helix\"\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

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
