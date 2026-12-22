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
    // a path that goes up, and one in parentheses, read the same way
    write(&dir.join("notes/far.txt"), "far");
    assert_eq!(file_value(&dir, "(includeStr \"../notes/far.txt\", includeStr (\"note.txt\") == \"hello \\\"there\\\"\\n\\tü\\n\")\n"), Ok("(\"far\", True)".into()));
}

#[test]
fn an_absolute_path_is_taken_as_it_is() {
    let dir = scratch("absolute");
    let far = scratch("absolute-far").join("far.txt");
    write(&far, "from afar");
    let src = format!("stringByteLength (includeStr {:?})\n", far.display().to_string());
    assert_eq!(file_value(&dir, &src), Ok("9".into()));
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
    let out = pipeline::run("stringByteLength (includeStr \"Cargo.toml\")\n", &OPTS);
    assert!(out.diagnostics.is_empty(), "{:#?}", out.diagnostics);
    let len = std::fs::read_to_string(here.join("Cargo.toml")).unwrap().len();
    assert_eq!(out.evaluation, Some(Evaluation::Value(len.to_string())));
}
