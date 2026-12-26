//! What holds of the driver's tools, whatever the program or the file:
//!
//! | module | what is held |
//! |---|---|
//! | [`builds`] | a build that reuses what it can is the build that reuses nothing |
//! | [`colours`] | every token has its colour, in order, and none is in two |
//! | [`server`] | an edited file is answered about as one just opened |
//! | [`snapshots`] | what the driver writes, and its machine-readable answers, whole |
//! | [`written`] | versions, the lock and the manifest are read as they were written |

mod builds;
mod colours;
mod server;
mod snapshots;
mod written;

use std::path::{Path, PathBuf};

/// A directory of this test's own, empty, by its real path.
fn scratch(who: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("idyll-props-{}-{who}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a directory");
    dir.canonicalize().expect("its path")
}

/// Write `text` to `path`, making the directories it needs.
fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().expect("a directory")).expect("a directory");
    std::fs::write(path, text).expect("written");
}
