//! What a build keeps under `target/` is written there and nowhere else: a
//! repository can ship `target/` with links in it (git keeps a link as a
//! link), and a build -- or the language server, which builds a package as
//! soon as a file of it is opened -- must never write, or delete, through one.
//!
//! Each test keeps a `victim` beside the package, outside it, which must be
//! left as it was.

#![cfg(unix)]

mod common;

use common::write;
use idyll::Profile;
use idyll::cut_cache::{CutCache, Lowered, Variant};
use idyll::pipeline;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

fn scratch(who: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("idyll-target-links-{}-{who}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::canonicalize(&dir).unwrap()
}

/// Build the package at `root`, which must build cleanly.
fn build(root: &Path) {
    let out = pipeline::build_each(&[root], Profile::Debug, &common::OPTS);
    let said: Vec<String> = out.problem.iter().map(|p| p.msg.clone()).chain(out.reported.iter().flat_map(common::messages)).collect();
    assert!(said.is_empty(), "{said:?}");
}

/// The names in `dir`, sorted.
fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

/// The package of the audit's ED-02: `App`, with a path dependency `Dep`,
/// whose `target/debug/incremental` is a link to a folder outside it.
#[test]
fn a_build_writes_and_deletes_nothing_through_a_linked_incremental_folder() {
    let dir = scratch("incremental-folder");
    let repo = dir.join("repo");
    write(&repo.join("Idyll.toml"), "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n[dependencies]\nDep = { path = \"Dep\" }\n");
    write(&repo.join("Dep/Idyll.toml"), "[package]\nname = \"Dep\"\nversion = \"0.1.0\"\n");
    write(&repo.join("Dep/src/Main.idl"), "@pub payload : String\npayload = \"\\nvictim\\n\"\n");
    write(&repo.join("src/Main.idl"), "use Dep (payload)\n\nmain : () -> () ! Eff\nmain () = putStrLn payload\n");
    // what is there already, and older than any `idyll`: pruning would take it
    let victim = dir.join("victim");
    write(&victim.join("precious.ipk"), "precious\n");
    let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_577_836_800);
    std::fs::File::options().write(true).open(victim.join("precious.ipk")).unwrap().set_modified(old).unwrap();
    std::fs::create_dir_all(repo.join("target/debug")).unwrap();
    symlink("../../../victim", repo.join("target/debug/incremental")).unwrap();
    build(&repo);
    assert_eq!(names(&victim), ["precious.ipk"], "nothing was written through the link");
    assert_eq!(std::fs::read_to_string(victim.join("precious.ipk")).unwrap(), "precious\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The package of the audit's DRV2-01: a link where the cache's file is
/// written aside before it is renamed into place, under the name that
/// file was once known to have (`<file>.ipk.<pid>`).
#[test]
fn a_build_writes_nothing_through_a_link_where_a_cache_file_is_written_aside() {
    let dir = scratch("aside");
    let repo = dir.join("Proj");
    write(&repo.join("Idyll.toml"), "[package]\nname = \"Proj\"\nversion = \"0.1.0\"\n");
    write(&repo.join("src/Main.idl"), "main : () -> () ! Eff\nmain () = putStrLn \"x\"\n");
    write(&dir.join("victim.txt"), "victim\n");
    std::fs::create_dir_all(repo.join("target/debug/incremental")).unwrap();
    symlink("../../../../victim.txt", repo.join(format!("target/debug/incremental/Proj@0.1.0.ipk.{}", std::process::id()))).unwrap();
    build(&repo);
    assert_eq!(std::fs::read_to_string(dir.join("victim.txt")).unwrap(), "victim\n");
    let kept = std::fs::symlink_metadata(repo.join("target/debug/incremental/Proj@0.1.0.ipk")).unwrap();
    assert!(kept.file_type().is_file(), "the package is still kept");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The same, for the Cut a build keeps (`<file>.<pid>`), and its stamp.
#[test]
fn a_kept_cut_is_written_through_no_link_where_it_is_written_aside() {
    let dir = scratch("cut-aside");
    let repo = dir.join("App");
    std::fs::create_dir_all(repo.join("target/debug/cut")).unwrap();
    write(&dir.join("victim.txt"), "victim\n");
    let pid = std::process::id();
    symlink("../../../../victim.txt", repo.join(format!("target/debug/cut/App.cut.{pid}"))).unwrap();
    symlink("../../../../victim.txt", repo.join(format!("target/debug/cut/App.cut.stamp.{pid}"))).unwrap();
    let cache = CutCache::new(&repo, Profile::Debug, "App", 7, Variant::Plain).expect("a cache");
    let lowered = Lowered { cut: "cut 0\n".to_string(), ran_main: true, body_type: None };
    assert!(cache.store(&lowered));
    assert_eq!(std::fs::read_to_string(dir.join("victim.txt")).unwrap(), "victim\n");
    assert_eq!(cache.load(), Some(lowered));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A `target` that is itself a link, or has one on the way down, is not
/// written into: the build still builds, and keeps nothing.
#[test]
fn nothing_is_written_under_a_target_that_is_a_link() {
    let dir = scratch("target-link");
    let repo = dir.join("App");
    write(&repo.join("Idyll.toml"), "[package]\nname = \"App\"\nversion = \"0.1.0\"\n");
    write(&repo.join("src/Main.idl"), "main : () -> () ! Eff\nmain () = putStrLn \"x\"\n");
    std::fs::create_dir_all(dir.join("victim")).unwrap();
    for link in ["target", "target/debug"] {
        let _ = std::fs::remove_file(repo.join("target"));
        let _ = std::fs::remove_dir_all(repo.join("target"));
        if link == "target/debug" {
            std::fs::create_dir_all(repo.join("target")).unwrap();
        }
        symlink(if link == "target" { "../victim" } else { "../../victim" }, repo.join(link)).unwrap();
        build(&repo);
        let lowered = Lowered { cut: "cut 0\n".to_string(), ran_main: true, body_type: None };
        let kept = CutCache::new(&repo, Profile::Debug, "App", 7, Variant::Plain).is_some_and(|cache| cache.store(&lowered));
        assert!(!kept, "{link}: no Cut is kept");
        let emitted = idyll::artifacts::write_text(&idyll::artifacts::cut_path(&repo, Profile::Debug, "App"), "cut 0\n");
        assert!(emitted.is_err_and(|e| e.contains("link")), "{link}: not emitted");
        assert!(names(&dir.join("victim")).is_empty(), "{link}: nothing was written through the link");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
