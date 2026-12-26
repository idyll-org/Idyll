//! What `idyll --help` says, and each command's: a command or an option
//! added, taken away or worded otherwise is seen in review.

use std::path::{Path, PathBuf};
use std::process::Command;

/// What `idyll` with `args` and `--help` says, with the version left out.
fn help(args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_idyll"))
        .args(args)
        .arg("--help")
        .env("NO_COLOR", "1")
        // (clap wraps to the terminal's width where it knows one)
        .env_remove("COLUMNS")
        .output()
        .expect("idyll runs");
    assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    let text = String::from_utf8(out.stdout).expect("UTF-8").replace("\r\n", "\n").replace("idyll.exe", "idyll");
    text.lines().map(|l| format!("{}\n", l.trim_end())).collect::<String>().replace(env!("CARGO_PKG_VERSION"), "<version>")
}

/// The commands a help lists.
fn commands(help: &str) -> Vec<String> {
    let listed = help.lines().skip_while(|l| *l != "Commands:").skip(1).take_while(|l| !l.is_empty());
    let named = listed.filter(|l| l.starts_with("  ") && !l.starts_with("   ")).filter_map(|l| l.split_whitespace().next());
    named.filter(|n| *n != "help").map(str::to_string).collect()
}

fn snapshots() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots")
}

#[test]
fn what_each_command_says_of_itself() {
    let whole = help(&[]);
    let commands = commands(&whole);
    assert!(commands.len() > 10, "{commands:?}");
    let mut said = format!("$ idyll --help\n{whole}");
    for c in &commands {
        said += &format!("\n$ idyll {c} --help\n{}", help(&[c]));
    }
    insta::with_settings!({
        snapshot_path => snapshots(),
        prepend_module_to_snapshot => false,
        omit_expression => true,
        description => "If the change is meant, in idyll-driver/: INSTA_UPDATE=always cargo test --test help",
    }, {
        insta::assert_snapshot!("help", said);
    });
}
