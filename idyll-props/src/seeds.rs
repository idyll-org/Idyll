//! The programs a property starts from: those of the compiler's corpora and
//! the repository's own `.idl` files.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// A program, and a name to find it by.
#[derive(Debug, Clone)]
pub struct Seed {
    pub name: String,
    pub text: String,
}

/// The compiler's corpora, `compiler/idyllic/tests/corpus/<name>.txt`.
pub const CORPORA: [&str; 5] = ["handwritten", "families", "idioms", "exhaustive", "tutorial"];

/// The repository.
pub fn repo() -> PathBuf {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    here.parent().expect("the repository").to_path_buf()
}

/// Every program of one corpus, in order.
pub fn corpus(name: &str) -> Vec<Seed> {
    let path = repo().join("compiler/idyllic/tests/corpus").join(format!("{name}.txt"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let text = text.replace("\r\n", "\n");
    text.split("\n%%%\n").enumerate().map(|(i, src)| Seed { name: format!("{name}-{i:04}"), text: src.to_string() }).collect()
}

/// Every program of every corpus.
pub fn corpora() -> Vec<Seed> {
    CORPORA.iter().flat_map(|name| corpus(name)).collect()
}

/// Every `.idl` file of the repository's own Idyll code, named by its path.
pub fn files() -> Vec<Seed> {
    let mut found = Vec::new();
    for dir in ["lib", "examples", "bench"] {
        idl_files(&repo().join(dir), &mut found);
    }
    found.sort();
    let named = |f: &PathBuf| f.strip_prefix(repo()).unwrap_or(f).to_string_lossy().replace('\\', "/");
    let read = |f: &PathBuf| std::fs::read_to_string(f).expect("a source file").replace("\r\n", "\n");
    found.iter().map(|f| Seed { name: named(f), text: read(f) }).collect()
}

fn idl_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n != "target" && n != "build") {
                idl_files(&path, out);
            }
        } else if path.extension().is_some_and(|x| x == "idl") {
            out.push(path);
        }
    }
}

/// Every program there is, the corpora's and the files.
pub fn all() -> &'static [Seed] {
    static ALL: OnceLock<Vec<Seed>> = OnceLock::new();
    ALL.get_or_init(|| corpora().into_iter().chain(files()).collect())
}

/// Those short enough to change and read again many times.
pub fn short() -> &'static [Seed] {
    static SHORT: OnceLock<Vec<Seed>> = OnceLock::new();
    SHORT.get_or_init(|| all().iter().filter(|s| s.text.len() < 3_000).cloned().collect())
}
