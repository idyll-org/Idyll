//! Where notebooks are kept: the folder new ones go to (see
//! [`crate::user_dirs::notebooks_dir`]), the ones opened lately, and the
//! name a new notebook is given once it has a heading.

use crate::user_dirs;
use std::path::{Path, PathBuf};

/// How many notebooks the start screen remembers.
const RECENT: usize = 10;

fn recent_file() -> Option<PathBuf> {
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
/// back: into `folder` where one is given, and otherwise into the system's
/// trash, or, where there is none, into the trash folder of the notebooks
/// folder `library` (see [`trash_folder`]).
pub fn discard(path: &Path, folder: Option<&Path>, library: Option<&Path>) -> std::io::Result<Gone> {
    if folder.is_none() && system_trash(path).is_ok() {
        return Ok(Gone::Trash);
    }
    let dir = folder.map_or_else(|| trash_folder(library, path), Path::to_path_buf);
    std::fs::create_dir_all(&dir)?;
    let name = path.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    let extension = path.extension().map_or_else(String::new, |e| format!(".{}", e.to_string_lossy()));
    let mut to = dir.join(format!("{name}{extension}"));
    let mut n = 2;
    while to.exists() {
        to = dir.join(format!("{name} {n}{extension}"));
        n += 1;
    }
    // a rename cannot cross from one file system to another
    if std::fs::rename(path, &to).is_err() {
        std::fs::copy(path, &to)?;
        std::fs::remove_file(path)?;
    }
    Ok(Gone::Folder(dir))
}

/// Move `path` to the system's trash. On macOS that is asked of the file
/// manager itself rather than of the Finder, which would first ask the user
/// to let the terminal control it.
fn system_trash(path: &Path) -> Result<(), trash::Error> {
    #[cfg(target_os = "macos")]
    {
        use trash::macos::{DeleteMethod, TrashContextExtMacos};
        let mut context = trash::TrashContext::default();
        context.set_delete_method(DeleteMethod::NsFileManager);
        context.delete(path)
    }
    #[cfg(not(target_os = "macos"))]
    trash::delete(path)
}

/// Forget `path` (as [`remember`] wrote it) from the notebooks opened
/// lately.
pub fn forget(path: &Path) {
    if let Some(file) = recent_file() {
        forget_in(&file, path);
    }
}

/// Take `path` out of the list in `file`, which is written again only if
/// it was there.
fn forget_in(file: &Path, path: &Path) {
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
        if !path.exists() {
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
    (!to.exists()).then_some(to)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notebook_discarded_into_a_folder_keeps_its_name_or_takes_the_next() {
        let dir = std::env::temp_dir().join(format!("idyll-discard-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a scratch directory");
        let trash = dir.join(".trash");
        for text in ["first", "second"] {
            std::fs::write(dir.join("notes.lidl"), text).expect("written");
            assert!(matches!(discard(&dir.join("notes.lidl"), Some(&trash), None), Ok(Gone::Folder(d)) if d == trash));
            assert!(!dir.join("notes.lidl").exists());
        }
        assert_eq!(std::fs::read_to_string(trash.join("notes.lidl")).ok().as_deref(), Some("first"));
        assert_eq!(std::fs::read_to_string(trash.join("notes 2.lidl")).ok().as_deref(), Some("second"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn without_a_system_trash_a_notebook_goes_to_the_librarys_trash_folder() {
        assert_eq!(trash_folder(Some(Path::new("/lib")), Path::new("/else/a.lidl")), Path::new("/lib/.trash"));
        assert_eq!(trash_folder(None, Path::new("/else/a.lidl")), Path::new("/else/.trash"));
    }

    #[test]
    fn a_forgotten_notebook_leaves_the_recent_list() {
        let file = std::env::temp_dir().join(format!("idyll-recent-{}", std::process::id()));
        std::fs::write(&file, "/a/one.lidl\n/a/two.lidl\n").expect("written");
        forget_in(&file, Path::new("/a/one.lidl"));
        assert_eq!(std::fs::read_to_string(&file).ok().as_deref(), Some("/a/two.lidl\n"));
        let _ = std::fs::remove_file(&file);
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
