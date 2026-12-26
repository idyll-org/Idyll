//! A package as an editor reads it, a part at a time (`idyllic::editing`):
//! what is asked about a module is answered from its part alone, checked
//! against the parts it imports as they were compiled before, so that an
//! edit to one module checks that module's part again and nothing else.

use idyllic::editing::{self, Focused, Memory};
use idyllic::pipeline::{Deps, ModuleFile, PackageSource};

/// A package of these modules, by path (`""` the root, first).
fn package(modules: &[(&str, &str)]) -> PackageSource {
    let modules = modules
        .iter()
        .map(|(path, text)| {
            let path: Vec<String> = if path.is_empty() { Vec::new() } else { path.split('.').map(String::from).collect() };
            let file = if path.is_empty() { "src/Main.idl".to_string() } else { format!("src/{}.idl", path.join("/")) };
            ModuleFile { path, file, text: text.to_string() }
        })
        .collect();
    PackageSource { name: "App".into(), version: Some("0.1.0".into()), linear: false, modules, cfg: Default::default(), root: None }
}

const MAIN: &str = "use Shapes (area)\nuse Report (line)\n\nmain : () -> () ! Console\nmain u = putStrLn (line (area 3))\n";
const SHAPES: &str = "@pub\narea : Int -> Int\narea n = n * n\n";
const REPORT: &str = "use Shapes (area)\n\n@pub\nline : Int -> String\nline n = \"area ${n}\"\n";
const NOTES: &str = "@pub\nnote : String\nnote = \"unused\"\n";

fn modules<'a>(report: &'a str, notes: &'a str) -> Vec<(&'a str, &'a str)> {
    vec![("", MAIN), ("Shapes", SHAPES), ("Report", report), ("Notes", notes)]
}

/// The type the analysis gives the definition named `name` (`Module.x`).
fn type_of(analysis: &idyllic::pipeline::Analysis, name: &str) -> Option<String> {
    let checked = analysis.checked.as_ref()?;
    checked.decl_types.iter().find(|(_, x, _)| x == name).map(|(_, _, ty)| ty.to_string())
}

trait Part {
    fn part(self) -> idyllic::pipeline::Analysis;
}

impl Part for Focused {
    fn part(self) -> idyllic::pipeline::Analysis {
        match self {
            Focused::Part { analysis, .. } => analysis,
            Focused::Unread => panic!("a module of the part does not parse"),
            Focused::Whole => panic!("read whole"),
        }
    }
}

#[test]
fn an_edit_checks_its_part_again_and_nothing_else() {
    let mut memory = Memory::default();
    let report = 2;
    // the first time, the part asked about and the one it imports
    let a = editing::focus(&package(&modules(REPORT, NOTES)), Deps::default(), &mut memory, report).part();
    assert!(a.diagnostics.is_empty(), "{:#?}", a.diagnostics);
    assert_eq!(type_of(&a, "Report.line").as_deref(), Some("Int -> String"));
    assert_eq!(memory.parts_checked(), 2);
    // an edit to it: only its part, against what Shapes compiled to
    let edited = format!("{REPORT}\ntwice : Int -> Int\ntwice n = area n + area n\n");
    let a = editing::focus(&package(&modules(&edited, NOTES)), Deps::default(), &mut memory, report).part();
    assert!(a.diagnostics.is_empty(), "{:#?}", a.diagnostics);
    assert_eq!(type_of(&a, "Report.twice").as_deref(), Some("Int -> Int"));
    assert_eq!(memory.parts_checked(), 3);
    // every name it writes is there to be found, the imported `area` too
    let base = a.sources.file(report).base;
    let at = edited.rfind("area").unwrap();
    assert!(a.occurrences.iter().any(|o| o.span.start == base + at && !o.binds), "no occurrence of `area` where it is written");
    // what is wrong with the whole package: the two parts not yet checked
    // are, and the rest read back
    let d = editing::diagnose(&package(&modules(&edited, NOTES)), Deps::default(), &mut memory, &mut || false).expect("read in parts").expect("not stopped");
    assert!(d.diagnostics.is_empty(), "{:#?}", d.diagnostics);
    assert_eq!(memory.parts_checked(), 5);
    // and again, nothing to check
    editing::diagnose(&package(&modules(&edited, NOTES)), Deps::default(), &mut memory, &mut || false).expect("read in parts").expect("not stopped");
    assert_eq!(memory.parts_checked(), 5);
}

#[test]
fn what_a_part_said_stays_where_it_is_when_another_module_grows() {
    let mut memory = Memory::default();
    let wrong = "@pub\nnote : String\nnote = 2\n";
    let d = editing::diagnose(&package(&modules(REPORT, wrong)), Deps::default(), &mut memory, &mut || false).unwrap().unwrap();
    let place = |d: &editing::Diagnosed| {
        let label = &d.diagnostics.iter().find(|d| d.is_error()).expect("an error").labels[0];
        let (file, at) = d.sources.locate(label.span.start).expect("in a file");
        (file, d.sources.file(file).text[..at].lines().count())
    };
    assert_eq!(place(&d), (3, 3), "{:#?}", d.diagnostics);
    // Report, before Notes, grows: Notes is read back, and what it said is
    // still on its third line
    let checked = memory.parts_checked();
    let longer = format!("-- a comment\n-- and another\n{REPORT}");
    let d = editing::diagnose(&package(&modules(&longer, wrong)), Deps::default(), &mut memory, &mut || false).unwrap().unwrap();
    assert_eq!(place(&d), (3, 3), "{:#?}", d.diagnostics);
    // (Report and the root, which imports it, checked again; Shapes and
    // Notes read back)
    assert_eq!(memory.parts_checked(), checked + 2);
}

#[test]
fn a_run_stopped_keeps_what_it_checked() {
    let mut memory = Memory::default();
    let mut asked = 0;
    let stopped = editing::diagnose(&package(&modules(REPORT, NOTES)), Deps::default(), &mut memory, &mut || {
        asked += 1;
        asked > 2
    });
    assert!(matches!(stopped, Some(None)), "the run was to stop");
    assert_eq!(memory.parts_checked(), 2);
    editing::diagnose(&package(&modules(REPORT, NOTES)), Deps::default(), &mut memory, &mut || false).unwrap().unwrap();
    assert_eq!(memory.parts_checked(), 4);
}

#[test]
fn a_package_of_one_part_is_read_whole() {
    let mut memory = Memory::default();
    assert!(matches!(editing::focus(&package(&[("", "x : Int\nx = 1\n")]), Deps::default(), &mut memory, 0), Focused::Whole));
}

#[test]
fn a_module_half_written_is_not_checked_and_the_rest_still_are() {
    let mut memory = Memory::default();
    let half = "@pub\nnote : String\nnote = (\n";
    let focused = editing::focus(&package(&modules(REPORT, half)), Deps::default(), &mut memory, 3);
    assert!(matches!(focused, Focused::Unread));
    // Report is checked as ever, and what is wrong is that Notes does not
    // parse
    let a = editing::focus(&package(&modules(REPORT, half)), Deps::default(), &mut memory, 2).part();
    assert_eq!(type_of(&a, "Report.line").as_deref(), Some("Int -> String"));
    let d = editing::diagnose(&package(&modules(REPORT, half)), Deps::default(), &mut memory, &mut || false).unwrap().unwrap();
    assert_eq!(d.diagnostics.iter().filter(|d| d.is_error()).count(), 1, "{:#?}", d.diagnostics);
}

#[test]
fn a_part_that_does_not_check_is_still_what_those_that_import_it_see() {
    let mut memory = Memory::default();
    let wrong = "@pub\narea : Int -> Int\narea n = \"no\"\n";
    let ms = vec![("", MAIN), ("Shapes", wrong), ("Report", REPORT), ("Notes", NOTES)];
    let d = editing::diagnose(&package(&ms), Deps::default(), &mut memory, &mut || false).unwrap().unwrap();
    let errors: Vec<&str> = d.diagnostics.iter().filter(|d| d.is_error()).map(|d| d.message.as_str()).collect();
    // what is wrong in Shapes, and nothing of it again where it is used
    assert_eq!(errors.len(), 1, "{errors:#?}");
}
