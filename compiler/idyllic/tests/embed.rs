//! `includeStr "path"`: a file read while the program is compiled and left
//! in it as a string literal, the path taken beside the file that wrote it.

use idyllic::pipeline::{self, Evaluation, Options, PackageSource};
use idyllic_diagnostics::OutputStyle;
use std::path::{Path, PathBuf};

const OPTS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

/// A directory of this test's own, empty.
fn scratch(who: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("idyll-embed-{}-{who}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::canonicalize(&dir).unwrap()
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// What the lone file `dir/src/Main.idl`, saying `src`, comes to.
fn file_value(dir: &Path, src: &str) -> Result<String, Vec<String>> {
    let main = dir.join("src").join("Main.idl");
    write(&main, src);
    let out = pipeline::run_package(&PackageSource::single("Main", &main.display().to_string(), src), &OPTS, Vec::new());
    if out.has_errors() {
        return Err(out.diagnostics.iter().map(|d| format!("{} | {}", d.message, d.labels.iter().map(|l| l.message.clone()).collect::<Vec<_>>().join(" | "))).collect());
    }
    match out.evaluation {
        Some(Evaluation::Value(v)) => Ok(v),
        other => panic!("{src}\nran to {other:?}"),
    }
}

#[test]
fn a_file_beside_the_one_that_says_it_is_its_text() {
    let dir = scratch("beside");
    write(&dir.join("src/note.txt"), "hello \"there\"\n\tü\n");
    assert_eq!(file_value(&dir, "includeStr \"note.txt\"\n"), Ok("\"hello \\\"there\\\"\\n\\tü\\n\"".into()));
    // a path that goes up, within the package, and one in parentheses,
    // read the same way
    write(&dir.join("Idyll.toml"), "[package]\nname = \"Main\"\n");
    write(&dir.join("notes/far.txt"), "far");
    assert_eq!(file_value(&dir, "(includeStr \"../notes/far.txt\", includeStr (\"note.txt\") == \"hello \\\"there\\\"\\n\\tü\\n\")\n"), Ok("(\"far\", True)".into()));
}

#[test]
fn an_absolute_path_is_taken_as_it_is() {
    let dir = scratch("absolute");
    write(&dir.join("Idyll.toml"), "[package]\nname = \"Main\"\n");
    let near = dir.join("notes/near.txt");
    write(&near, "from near");
    let src = format!("Std.String.byteLength (includeStr {:?})\n", near.display().to_string());
    assert_eq!(file_value(&dir, &src), Ok("9".into()));
}

/// What a module embeds is a file of its own package, or, for a file of no
/// package, of its own folder: not any file on the machine, wherever the
/// path, or a link, leads.
#[test]
fn only_a_file_of_the_modules_own_package_is_embedded() {
    let dir = scratch("confined");
    let far = scratch("confined-far").join("far.txt");
    write(&far, "from afar");
    write(&dir.join("src/inside.txt"), "inside");
    let outside = |src: &str| {
        let said = file_value(&dir, src).unwrap_err();
        assert!(said.iter().any(|d| d.contains("is outside")), "{src}\n{said:?}");
    };
    outside(&format!("includeStr {:?}\n", far.display().to_string()));
    let ups = "../".repeat(dir.components().count());
    outside(&format!("includeStr {:?}\n", format!("{ups}{}", far.display())));
    let sibling = far.parent().and_then(|d| d.file_name()).unwrap().to_string_lossy().into_owned();
    outside(&format!("includeStr \"../../{sibling}/far.txt\"\n"));
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&far, dir.join("src/link.txt")).unwrap();
        outside("includeStr \"link.txt\"\n");
        std::os::unix::fs::symlink("/etc/hostname", dir.join("src/host.txt")).unwrap();
        outside("includeStr \"host.txt\"\n");
        // a link that stays inside is the file it names
        std::os::unix::fs::symlink(dir.join("src/inside.txt"), dir.join("src/same.txt")).unwrap();
        assert_eq!(file_value(&dir, "includeStr \"same.txt\"\n"), Ok("\"inside\"".into()));
    }
}

/// A repository around a package (a home folder kept in git, a monorepo it
/// was copied into) is not the package's: a file of it outside the package
/// is refused, and one inside the package is read as ever.
#[test]
fn a_repository_above_the_package_is_not_its_to_read() {
    let dir = scratch("repository");
    std::fs::create_dir_all(dir.join("Repo/.git")).unwrap();
    write(&dir.join("Repo/victim.txt"), "not the package's");
    let pkg = dir.join("Repo/Pkg");
    write(&pkg.join("Idyll.toml"), "[package]\nname = \"Pkg\"\n");
    write(&pkg.join("own.txt"), "the package's");
    let said = file_value(&pkg, "includeStr \"../../victim.txt\"\n").unwrap_err();
    let root = pkg.display().to_string();
    assert!(said.iter().any(|d| d.contains(&format!("is outside {root}")) && d.contains("outside the package")), "{said:?}");
    assert_eq!(file_value(&pkg, "includeStr \"../own.txt\"\n"), Ok("\"the package's\"".into()));
    // nor is the folder above a lone file's, though it holds its `src`
    let lone = dir.join("Repo/Lone");
    write(&lone.join("victim.txt"), "not the file's");
    let said = file_value(&lone, "includeStr \"../victim.txt\"\n").unwrap_err();
    assert!(said.iter().any(|d| d.contains("is outside")), "{said:?}");
}

/// Std's own sources, which every build has anyway, may be embedded from
/// anywhere: the bootstrap (IdyllBoot/) reads them from beside it.
#[test]
fn the_sources_of_std_may_be_embedded_from_beside_it() {
    let dir = scratch("std-sources");
    std::fs::create_dir_all(dir.join("Repo/.git")).unwrap();
    write(&dir.join("Repo/lib/Std/Idyll.toml"), "[package]\nname = \"Std\"\nversion = \"0.1.0\"\n");
    write(&dir.join("Repo/lib/Std/src/Lib.idl"), "-- Std\n");
    write(&dir.join("Repo/lib/Std/secret.txt"), "not a source");
    let boot = dir.join("Repo/Boot");
    write(&boot.join("Idyll.toml"), "[package]\nname = \"Boot\"\n");
    assert_eq!(file_value(&boot, "includeStr \"../../lib/Std/src/Lib.idl\"\n"), Ok("\"-- Std\\n\"".into()));
    // (its sources: not whatever else is in its folder)
    let said = file_value(&boot, "includeStr \"../../lib/Std/secret.txt\"\n").unwrap_err();
    assert!(said.iter().any(|d| d.contains("is outside")), "{said:?}");
    // and a package of another name is not Std
    write(&dir.join("Repo/lib/Other/Idyll.toml"), "[package]\nname = \"Other\"\n");
    write(&dir.join("Repo/lib/Other/src/Lib.idl"), "-- Other\n");
    let said = file_value(&boot, "includeStr \"../../lib/Other/src/Lib.idl\"\n").unwrap_err();
    assert!(said.iter().any(|d| d.contains("is outside")), "{said:?}");
}

/// Only a file is read, and only so much of one: a device or a pipe would
/// never end, or never start.
#[cfg(unix)]
#[test]
fn what_is_not_a_file_is_not_read() {
    let dir = scratch("devices");
    for (name, to) in [("zero.txt", "/dev/zero"), ("stdin.txt", "/dev/stdin")] {
        // (inside the package, as far as the link goes)
        let _ = std::fs::create_dir_all(dir.join("src"));
        std::os::unix::fs::symlink(to, dir.join("src").join(name)).unwrap();
    }
    let started = std::time::Instant::now();
    for src in ["includeStr \"zero.txt\"\n", "includeStr \"stdin.txt\"\n", "includeStr \"/dev/zero\"\n", "includeStr \".\"\n"] {
        assert!(file_value(&dir, src).is_err(), "{src}");
    }
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
    let fifo = dir.join("src/fifo.txt");
    if std::process::Command::new("mkfifo").arg(&fifo).status().is_ok_and(|s| s.success()) {
        let said = file_value(&dir, "includeStr \"fifo.txt\"\n").unwrap_err();
        assert!(said.iter().any(|d| d.contains("not a file")), "{said:?}");
    }
    let big = dir.join("src/big.txt");
    std::fs::File::create(&big).unwrap().set_len(idyllic_rename::MOST_EMBEDDED + 1).unwrap();
    let said = file_value(&dir, "includeStr \"big.txt\"\n").unwrap_err();
    assert!(said.iter().any(|d| d.contains("larger than")), "{said:?}");
}

#[test]
fn it_is_a_string_like_any_other() {
    let dir = scratch("string");
    write(&dir.join("src/n.txt"), "abc");
    let src = "note : String\nnote = includeStr \"n.txt\"\n\nshout : String -> String\nshout s = s ++ \"!\"\n\n(shout note, note ++ includeStr \"n.txt\")\n";
    assert_eq!(file_value(&dir, src), Ok("(\"abc!\", \"abcabc\")".into()));
}

#[test]
fn a_definition_of_ones_own_by_that_name_wins() {
    let dir = scratch("shadow");
    write(&dir.join("src/note.txt"), "embedded");
    let top = "includeStr : String -> String\nincludeStr s = \"mine: \" ++ s\n\nincludeStr \"note.txt\"\n";
    assert_eq!(file_value(&dir, top), Ok("\"mine: note.txt\"".into()));
    let local = "let includeStr = \\(s : String) -> \"local: \" ++ s in includeStr \"note.txt\"\n";
    assert_eq!(file_value(&dir, local), Ok("\"local: note.txt\"".into()));
    let param = "f : (includeStr : String -> String) -> String\nf includeStr = includeStr \"note.txt\"\n\nf (\\s -> \"given: \" ++ s)\n";
    assert_eq!(file_value(&dir, param), Ok("\"given: note.txt\"".into()));
}

#[test]
fn a_file_that_is_not_there_is_an_error_naming_the_path_looked_for() {
    let dir = scratch("missing");
    let said = file_value(&dir, "includeStr \"nope.txt\"\n").unwrap_err();
    let looked = dir.join("src").join("nope.txt").display().to_string();
    assert!(said.len() == 1 && said[0].starts_with(&format!("cannot embed {looked}: ")) && said[0].ends_with("| no such file"), "{said:?}");
}

#[test]
fn the_path_has_to_be_written_out() {
    let dir = scratch("written");
    write(&dir.join("src/note.txt"), "x");
    for src in [
        "place : String\nplace = \"note.txt\"\n\nincludeStr place\n",
        "includeStr (\"note\" ++ \".txt\")\n",
        "includeStr\n",
        "(\\x -> x) includeStr\n",
    ] {
        let said = file_value(&dir, src).unwrap_err();
        assert!(said.iter().any(|d| d.starts_with("includeStr takes a path written out in full")), "{src}\n{said:?}");
    }
}

/// In a package, each module's paths are its own file's directory's, whatever
/// directory the compiler was started in.
#[test]
fn each_module_reads_beside_its_own_file() {
    let dir = scratch("package");
    write(&dir.join("Idyll.toml"), "[package]\nname = \"App\"\n");
    write(&dir.join("src/note.txt"), "root's");
    write(&dir.join("src/Deep/note.txt"), "deep's");
    write(&dir.join("src/Deep/Inner.idl"), "@pub\ninner : String\ninner = includeStr \"note.txt\"\n");
    let main = "use Deep.Inner (inner)\n\n(inner, includeStr \"note.txt\", includeStr \"Deep/note.txt\")\n";
    write(&dir.join("src/Main.idl"), main);
    let package = pipeline::load_package(&dir).unwrap();
    let out = pipeline::run_package(&package, &OPTS, Vec::new());
    assert!(out.diagnostics.is_empty(), "{:#?}", out.diagnostics);
    assert_eq!(out.evaluation, Some(Evaluation::Value("(\"deep's\", \"root's\", \"deep's\")".into())));
    // and compiled, it records what it embedded, for a cache to check
    let compiled = pipeline::compile_package(&package, &OPTS).checked.and_then(|c| c.compiled).expect("compiled");
    let mut files: Vec<String> = compiled.embedded.iter().map(|(f, _)| f.clone()).collect();
    files.sort();
    files.dedup();
    let expected: Vec<String> = ["src/Deep/note.txt", "src/note.txt"].iter().map(|f| dir.join(f).display().to_string()).collect();
    assert_eq!(files, expected);
    assert!(pipeline::embedded_unchanged(&compiled));
    write(&dir.join("src/note.txt"), "edited");
    assert!(!pipeline::embedded_unchanged(&compiled));
}

/// A module with no directory of its own, as the REPL's entries are, reads
/// from the working directory.
#[test]
fn a_module_with_no_file_reads_from_the_working_directory() {
    let here = std::env::current_dir().unwrap();
    let out = pipeline::run("Std.String.byteLength (includeStr \"Cargo.toml\")\n", &OPTS);
    assert!(out.diagnostics.is_empty(), "{:#?}", out.diagnostics);
    let len = std::fs::read_to_string(here.join("Cargo.toml")).unwrap().len();
    assert_eq!(out.evaluation, Some(Evaluation::Value(len.to_string())));
}
