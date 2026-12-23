//! The REPL's history is the user's: kept in their own data directory,
//! never in whatever directory the REPL is started in.

use std::io::Write;
use std::process::{Command, Stdio};

#[test]
fn the_history_is_kept_in_the_users_data_directory() {
    let dir = std::env::temp_dir().join(format!("idyll-repl-history-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (home, project) = (dir.join("home"), dir.join("project"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&project).unwrap();
    // a directory that brings a history of its own, as a link elsewhere
    let victim = dir.join("victim.txt");
    std::fs::write(&victim, "untouched\n").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&victim, project.join(".repl_history")).unwrap();

    let mut child = Command::new(env!("CARGO_BIN_EXE_idyll"))
        .current_dir(&project)
        .env("HOME", &home)
        .env("XDG_DATA_HOME", home.join("data"))
        .env("APPDATA", home.join("data"))
        .env("IDYLL_HOME", home.join("idyll"))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("idyll starts");
    child.stdin.take().unwrap().write_all(b"\"remembered\"\n:quit\n").unwrap();
    let _ = child.wait();

    assert_eq!(std::fs::read_to_string(&victim).unwrap(), "untouched\n");
    let names: Vec<String> = std::fs::read_dir(&project).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert!(names.iter().all(|n| n == ".repl_history"), "{names:?}");
    let kept = if cfg!(target_os = "macos") {
        home.join("Library/Application Support/idyll/repl_history")
    } else {
        home.join("data/idyll/repl_history")
    };
    let history = std::fs::read_to_string(&kept).unwrap_or_default();
    assert!(history.contains("\"remembered\""), "{}: {history:?}", kept.display());
    let _ = std::fs::remove_dir_all(&dir);
}
