//! Where notebooks are kept: the folder new ones go to (see
//! [`crate::user_dirs::notebooks_dir`]), the ones opened lately, and the
//! name a new notebook is given once it has a heading.

use super::doc::taken;
use crate::user_dirs;
use std::path::{Path, PathBuf};

/// How many notebooks the start screen remembers.
const RECENT: usize = 10;

/// The file the notebooks opened lately are kept in.
pub fn recent_file() -> Option<PathBuf> {
    user_dirs::data_dir().map(|d| d.join("recent-notebooks"))
}

/// The notebooks opened lately, the latest first, those still there.
pub fn recent() -> Vec<PathBuf> {
    let Some(text) = recent_file().and_then(|f| std::fs::read_to_string(f).ok()) else { return Vec::new() };
    text.lines().map(PathBuf::from).filter(|p| p.is_file()).collect()
}

/// Remember `path` as the latest notebook opened (and `instead` of it, if
/// it was a notebook moved or renamed, forgotten).
pub fn remember(path: &Path, instead: Option<&Path>) {
    let Some(file) = recent_file() else { return };
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let mut list: Vec<PathBuf> = recent().into_iter().filter(|p| *p != path && Some(p.as_path()) != instead).collect();
    list.insert(0, path);
    list.truncate(RECENT);
    if let Some(dir) = file.parent()
        && user_dirs::ensure(dir).is_ok()
    {
        let text: String = list.iter().map(|p| format!("{}\n", p.display())).collect();
        let _ = std::fs::write(file, text);
    }
}

/// Where a discarded notebook went.
#[derive(Debug, PartialEq, Eq)]
pub enum Gone {
    /// the system's trash
    Trash,
    /// this folder, there being no system trash to put it in
    Folder(PathBuf),
}

/// The folder a notebook is discarded to when the system has no trash:
/// `.trash` in the notebooks folder, `library`, or else beside `path`.
pub fn trash_folder(library: Option<&Path>, path: &Path) -> PathBuf {
    library.or_else(|| path.parent()).unwrap_or(Path::new(".")).join(".trash")
}

/// Move the notebook at `path` out of the way, so that it can be brought
/// back: into the system's trash, or, where there is none, into the trash
/// folder of the notebooks folder `library` (see [`trash_folder`]).
pub fn discard(path: &Path, library: Option<&Path>) -> std::io::Result<Gone> {
    discard_with(path, library, system_trash)
}

/// [`discard`], with `system` for the system's trash: it says whether the
/// system's trash took the file.
pub fn discard_with(path: &Path, library: Option<&Path>, system: impl FnOnce(&Path) -> bool) -> std::io::Result<Gone> {
    if system(path) {
        return Ok(Gone::Trash);
    }
    let dir = trash_folder(library, path);
    std::fs::create_dir_all(&dir)?;
    let name = path.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    let extension = path.extension().map_or_else(String::new, |e| format!(".{}", e.to_string_lossy()));
    let mut to = dir.join(format!("{name}{extension}"));
    let mut n = 2;
    while taken(&to) {
        to = dir.join(format!("{name} {n}{extension}"));
        n += 1;
    }
    // a rename cannot cross from one file system to another
    if std::fs::rename(path, &to).is_err() {
        copy_over(path, &to, |p| std::fs::remove_file(p))?;
    }
    Ok(Gone::Folder(dir))
}

/// How a notebook is deleted from the start screen and the file tree: into
/// the trash, and off the notebooks opened lately.
pub struct Bin {
    /// [`discard`], and in tests the same with no system trash, so that a
    /// test never fills the real one
    pub discard: fn(&Path, Option<&Path>) -> std::io::Result<Gone>,
    /// the file of the notebooks opened lately, which a deleted notebook
    /// leaves: none in tests, so that a test never changes the real one
    pub recent: Option<PathBuf>,
}

impl Default for Bin {
    fn default() -> Bin {
        if cfg!(test) {
            Bin { discard: |path, library| discard_with(path, library, |_| false), recent: None }
        } else {
            Bin { discard, recent: recent_file() }
        }
    }
}

impl Bin {
    /// Delete the notebook at `path` (see [`discard`] for `library`):
    /// where it went, or why it could not be deleted, to say to the user.
    pub fn delete(&self, path: &Path, library: Option<&Path>) -> Result<String, String> {
        let name = file_name(path);
        let key = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        let gone = (self.discard)(path, library).map_err(|e| format!("could not delete {name}: {e}"))?;
        if let Some(file) = &self.recent {
            forget_in(file, &key);
        }
        Ok(match gone {
            Gone::Trash => format!("moved {name} to the trash"),
            Gone::Folder(dir) => format!("moved {name} to {}", shown(&dir)),
        })
    }
}

/// Whether deleting `path` is offered: only a literate notebook, as one is
/// opened, so that no other kind of file is ever deleted here.
pub fn deletable(path: &Path) -> bool {
    idyllic::literate::is_literate(path)
}

/// A notebook's file name, as the question about deleting it says it.
pub fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// How a path is shown: from `~`, where it is under the home folder.
pub fn shown(path: &Path) -> String {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    match home.as_deref().and_then(|h| path.strip_prefix(h).ok()) {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// Copy `from` to `to`, then remove `from` with `remove`. Where either
/// fails, the copy is removed again, so that the file is left in one place
/// only.
fn copy_over(from: &Path, to: &Path, remove: impl FnOnce(&Path) -> std::io::Result<()>) -> std::io::Result<()> {
    let moved = std::fs::copy(from, to).and_then(|_| remove(from));
    if moved.is_err() {
        let _ = std::fs::remove_file(to);
    }
    moved
}

/// Move `path` to the system's trash: whether that took it. On macOS that is
/// asked of the file manager itself rather than of the Finder, which would
/// first ask the user to let the terminal control it.
#[cfg(target_os = "macos")]
fn system_trash(path: &Path) -> bool {
    use trash::macos::{DeleteMethod, TrashContextExtMacos};
    let mut context = trash::TrashContext::default();
    context.set_delete_method(DeleteMethod::NsFileManager);
    context.delete(path).is_ok()
}

#[cfg(not(any(target_os = "macos", target_os = "android")))]
fn system_trash(path: &Path) -> bool {
    trash::delete(path).is_ok()
}

/// Android has no trash that a program in a terminal can use.
#[cfg(target_os = "android")]
fn system_trash(_path: &Path) -> bool {
    false
}

/// Take `path` (as [`remember`] wrote it) out of the notebooks opened
/// lately, kept in `file` (see [`recent_file`]), which is written again
/// only if it was there.
pub fn forget_in(file: &Path, path: &Path) {
    let Ok(text) = std::fs::read_to_string(file) else { return };
    if !text.lines().any(|l| Path::new(l) == path) {
        return;
    }
    let kept: String = text.lines().filter(|l| Path::new(l) != path).map(|l| format!("{l}\n")).collect();
    let _ = std::fs::write(file, kept);
}

/// The notebooks in `dir`, the one last changed first.
pub fn in_folder(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| idyllic::literate::is_literate(p) && p.is_file())
        .map(|p| (std::fs::metadata(&p).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH), p))
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0));
    found.into_iter().map(|(_, p)| p).collect()
}

/// A new notebook's file in `dir`, which is made if it is not there:
/// `Untitled1.lidl`, or the first number not taken.
pub fn untitled(dir: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let mut n = 1;
    loop {
        let path = dir.join(format!("Untitled{n}.lidl"));
        if !taken(&path) {
            return Ok(path);
        }
        n += 1;
    }
}

/// A title in module form: each word capitalised and run together, what
/// is not a letter or a digit left out (`Collatz steps` is
/// `CollatzSteps`). It starts with a letter, or there is none.
pub fn module_form(title: &str) -> Option<String> {
    let name: String = title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut cs = w.chars();
            cs.next().map_or_else(String::new, |f| f.to_uppercase().chain(cs).collect())
        })
        .collect();
    name.starts_with(char::is_alphabetic).then_some(name)
}

/// Where a notebook still called `UntitledN.lidl` goes once it has a
/// heading, `title`: beside it, in module form, if nothing is there.
pub fn named_for(path: &Path, title: &str) -> Option<PathBuf> {
    let stem = path.file_stem()?.to_str()?;
    let untitled = stem.strip_prefix("Untitled").is_some_and(|n| n.chars().all(|c| c.is_ascii_digit()));
    if !untitled {
        return None;
    }
    let name = module_form(title)?;
    if name.starts_with("Untitled") {
        return None;
    }
    let to = path.with_file_name(format!("{name}.{}", idyllic::literate::EXTENSION));
    (!taken(&to)).then_some(to)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A new, empty scratch folder for `name`.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("idyll-library-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a scratch directory");
        dir
    }

    #[test]
    fn without_a_system_trash_a_notebook_keeps_its_name_in_the_trash_folder_or_takes_the_next() {
        let dir = scratch("discard");
        let trash = dir.join(".trash");
        for text in ["first", "second"] {
            std::fs::write(dir.join("notes.lidl"), text).expect("written");
            assert!(matches!(discard_with(&dir.join("notes.lidl"), Some(&dir), |_| false), Ok(Gone::Folder(d)) if d == trash));
            assert!(!dir.join("notes.lidl").exists());
        }
        assert_eq!(std::fs::read_to_string(trash.join("notes.lidl")).ok().as_deref(), Some("first"));
        assert_eq!(std::fs::read_to_string(trash.join("notes 2.lidl")).ok().as_deref(), Some("second"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A link to nothing takes its name as a file does: nothing is put in
    /// its place, or through it.
    #[cfg(unix)]
    #[test]
    fn a_name_a_link_to_nothing_has_is_taken() {
        let dir = scratch("taken");
        std::fs::create_dir_all(dir.join(".trash")).expect("made");
        for link in [".trash/notes.lidl", "Untitled1.lidl", "CollatzSteps.lidl"] {
            std::os::unix::fs::symlink("/nowhere/victim.txt", dir.join(link)).expect("linked");
        }
        std::fs::write(dir.join("notes.lidl"), "notes").expect("written");
        assert!(discard_with(&dir.join("notes.lidl"), Some(&dir), |_| false).is_ok());
        assert_eq!(std::fs::read_to_string(dir.join(".trash/notes 2.lidl")).ok().as_deref(), Some("notes"));
        assert_eq!(untitled(&dir).expect("a name"), dir.join("Untitled2.lidl"));
        assert_eq!(named_for(&dir.join("Untitled2.lidl"), "Collatz steps"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_notebook_the_system_trash_takes_goes_nowhere_else() {
        let dir = scratch("system");
        std::fs::write(dir.join("notes.lidl"), "notes").expect("written");
        let mut asked = None;
        assert!(matches!(discard_with(&dir.join("notes.lidl"), Some(&dir), |p| { asked = Some(p.to_path_buf()); true }), Ok(Gone::Trash)));
        assert_eq!(asked, Some(dir.join("notes.lidl")));
        assert!(!dir.join(".trash").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_copy_whose_original_cannot_be_removed_is_removed_again() {
        let dir = scratch("copy");
        std::fs::write(dir.join("notes.lidl"), "notes").expect("written");
        let to = dir.join("copy.lidl");
        assert!(copy_over(&dir.join("notes.lidl"), &to, |_| Err(std::io::Error::other("read-only"))).is_err());
        assert!(dir.join("notes.lidl").is_file(), "the original stays");
        assert!(!to.exists(), "and no copy is left");
        assert!(copy_over(&dir.join("notes.lidl"), &to, |p| std::fs::remove_file(p)).is_ok());
        assert!(!dir.join("notes.lidl").exists() && to.is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn without_a_system_trash_a_notebook_goes_to_the_librarys_trash_folder() {
        assert_eq!(trash_folder(Some(Path::new("/lib")), Path::new("/else/a.lidl")), Path::new("/lib/.trash"));
        assert_eq!(trash_folder(None, Path::new("/else/a.lidl")), Path::new("/else/.trash"));
    }

    #[test]
    fn a_forgotten_notebook_leaves_the_recent_list() {
        let dir = scratch("recent");
        let file = dir.join("recent-notebooks");
        std::fs::write(&file, "/a/one.lidl\n/a/two.lidl\n").expect("written");
        forget_in(&file, Path::new("/a/one.lidl"));
        assert_eq!(std::fs::read_to_string(&file).ok().as_deref(), Some("/a/two.lidl\n"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_title_in_module_form() {
        assert_eq!(module_form("Collatz steps").as_deref(), Some("CollatzSteps"));
        assert_eq!(module_form("  the 3n+1 problem!").as_deref(), Some("The3n1Problem"));
        assert_eq!(module_form("42 things"), None);
    }

    #[test]
    fn only_an_untitled_notebook_is_named_from_its_heading() {
        let dir = std::env::temp_dir().join(format!("idyll-library-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a scratch directory");
        let first = untitled(&dir).expect("a name");
        assert_eq!(first.file_name().and_then(|n| n.to_str()), Some("Untitled1.lidl"));
        std::fs::write(&first, "").expect("written");
        assert_eq!(untitled(&dir).expect("a name").file_name().and_then(|n| n.to_str()), Some("Untitled2.lidl"));
        assert_eq!(named_for(&first, "Collatz steps"), Some(dir.join("CollatzSteps.lidl")));
        assert_eq!(named_for(&dir.join("Mine.lidl"), "Collatz steps"), None);
        assert_eq!(named_for(&first, "Untitled"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
