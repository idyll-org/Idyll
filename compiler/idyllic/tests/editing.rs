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

/// Every module of Std has the prelude's names in scope, and the prelude
/// takes them from thirty of Std's modules. An edit to one of those is not
/// an edit to all: a module is read with those it uses, by a `use` or by a
/// name the prelude gives, and not with each one that only uses the prelude
/// too. (What a hover after an edit waits for is what is checked here: 48
/// modules at once, it took two seconds.)
#[test]
fn a_module_of_std_is_read_without_those_that_only_share_the_prelude() {
    let std = idyllic::stdlib::source();
    let at = |path: &str| std.modules.iter().position(|m| m.path.join(".") == path).expect("a module of Std");
    let mut memory = Memory::default();
    for (path, most) in [("Maybe", 24), ("Num.Int", 24), ("Console", 16), ("Prelude", 1), ("Json", 1)] {
        let Focused::Part { analysis, modules } = editing::focus(&std, Deps::default(), &mut memory, at(path)) else {
            panic!("{path} is not read in parts");
        };
        assert!(modules.len() <= most, "{path} is read with {} modules", modules.len());
        assert!(analysis.diagnostics.is_empty(), "{path}: {:?}", analysis.diagnostics);
    }
    // after an edit, its part alone is checked, once
    let mut edited = idyllic::stdlib::source();
    edited.modules[at("Maybe")].text.push_str("\nedited : Int\nedited = 1\n");
    let before = (memory.parts_checked(), memory.times_checked());
    editing::focus(&edited, Deps::default(), &mut memory, at("Maybe"));
    assert_eq!((memory.parts_checked() - before.0, memory.times_checked() - before.1), (1, 1));
}

/// An instance written after what needs it is found by checking the part
/// once to see that it is needed, and again in an order that has it first.
/// An edit that leaves that as it is starts from the order found before;
/// one that does not is checked as if for the first time.
#[test]
fn the_order_a_part_is_checked_in_is_found_once() {
    // (`Paint`'s instance takes `Colour`'s, which a later module has)
    let colour = "use Main.Shade (dark)\n\n@pub\ndata Colour = Red | Blue\n\n@pub\ndata Paint = Paint Colour\n\ninstance PartialEq Paint where\n  Paint.Paint a == Paint.Paint b = a == b\n\n@pub\nnight : Paint -> Bool\nnight p = dark p\n";
    let shade = "use Main.Colour (Colour, Paint)\nuse Main.Colour.Colour.*\n\ninstance PartialEq Colour where\n  Red == Red = True\n  Blue == Blue = True\n  _ == _ = False\n\n@pub\ndark : Paint -> Bool\ndark p = p == Paint.Paint Blue\n";
    let with = |colour: &str, shade: &str| PackageSource { name: "Main".into(), ..package(&[("", "use Main.Colour (night)\n"), ("Colour", colour), ("Shade", shade)]) };
    let mut memory = Memory::default();
    let mut check = |colour: &str, shade: &str| {
        let before = memory.times_checked();
        let a = editing::focus(&with(colour, shade), Deps::default(), &mut memory, 1).part();
        let fresh = editing::focus(&with(colour, shade), Deps::default(), &mut Memory::default(), 1).part();
        let said = |a: &idyllic::pipeline::Analysis| format!("{:?} {:?}", a.diagnostics, type_of(a, "Colour.night"));
        assert_eq!(said(&a), said(&fresh));
        (memory.times_checked() - before, a.diagnostics.len())
    };
    assert_eq!(check(colour, shade), (2, 0));
    assert_eq!(check(&format!("-- moved down\n\n{colour}"), shade), (1, 0));
    assert_eq!(check(colour, &format!("-- so is the instance\n\n{shade}")), (1, 0));
    // `Paint`'s needs no other now, and may still come after it
    let named = colour.replace("= a == b", "= True");
    assert_eq!(check(&named, shade), (1, 0));
    // and one that is wrong is still wrong
    let gone = shade.replace("instance PartialEq Colour where\n  Red == Red = True\n  Blue == Blue = True\n  _ == _ = False\n", "");
    assert!(check(colour, &gone).1 > 0);
}

/// A name the prelude gives is there in each module of Std that writes it,
/// and one it stops giving is not.
#[test]
fn a_module_of_std_has_what_the_prelude_gives_as_it_is_now() {
    let mut std = idyllic::stdlib::source();
    let at = |path: &str| std.modules.iter().position(|m| m.path.join(".") == path).expect("a module of Std");
    let (void, prelude) = (at("Void"), at("Prelude"));
    std.modules[void].text.push_str("\nedited : Maybe (List Int)\nedited = Just #[1, 2] |> forget\n\nforget : Maybe (List Int) -> Maybe (List Int)\nforget _ = Nothing\n");
    let mut memory = Memory::default();
    let said = |std: &PackageSource, memory: &mut Memory| match editing::focus(std, Deps::default(), memory, void) {
        Focused::Part { analysis, .. } => analysis.diagnostics.iter().map(|d| d.message.clone()).collect::<Vec<_>>(),
        _ => panic!("not read in parts"),
    };
    assert_eq!(said(&std, &mut memory), Vec::<String>::new());
    std.modules[prelude].text = std.modules[prelude].text.replace("@pub use Std.Maybe (Maybe)\n", "");
    let now = said(&std, &mut memory);
    assert!(now.iter().any(|m| m.contains("Maybe")), "{now:?}");
}

/// An order found before is not what makes itself look right: `leafy`, no
/// longer needing the instance that calls it, is not checked in one group
/// with it, where a definition needs a signature and does not unfold.
#[test]
fn an_order_found_before_does_not_hold_a_definition_in_a_group() {
    let tree = "@pub\ndata Tree = Leaf | Node Tree Tree\n\ninstance PartialEq Tree where\n  Tree.Leaf == Tree.Leaf = True\n  Tree.Node a b == Tree.Node c d = a == c and leafy b == leafy d\n  _ == _ = False\n\n@pub\n";
    let unsigned = "leafy t = case t of\n  Tree.Leaf -> True\n  Tree.Node _ _ -> False\n";
    let same = "leafy : Tree -> Bool\nleafy t = True\n\ndata Same : Bool -> Bool -> Type where\n  Refl : {b : Bool} -> Same b b\n\np : Same (leafy Tree.Leaf) True\np = Same.Refl\n";
    let mut memory = Memory::default();
    for leafy in ["leafy : Tree -> Bool\nleafy t = t == Tree.Leaf\n", unsigned, &format!("{unsigned}\nx = 1\n"), same] {
        let text = format!("{tree}{leafy}");
        let said = |memory: &mut Memory| {
            let a = editing::focus(&package(&[("", "use Tree (leafy)\n"), ("Tree", &text)]), Deps::default(), memory, 1).part();
            a.diagnostics.iter().map(|d| d.message.clone()).collect::<Vec<_>>()
        };
        assert_eq!(said(&mut memory), said(&mut Memory::default()), "{leafy}");
    }
}

/// What `focus` says of module `at` of Std.
fn said_of(std: &PackageSource, memory: &mut Memory, at: usize) -> Vec<String> {
    editing::focus(std, Deps::default(), memory, at).part().diagnostics.iter().map(|d| d.message.clone()).collect()
}

/// While `Prelude` is half written, the rest of Std has what it last gave.
#[test]
fn a_module_of_std_is_still_read_while_the_prelude_is_half_written() {
    let mut std = idyllic::stdlib::source();
    let at = |path: &str| std.modules.iter().position(|m| m.path.join(".") == path).expect("a module of Std");
    let (json, prelude) = (at("Json"), at("Prelude"));
    let mut memory = Memory::default();
    assert_eq!(said_of(&std, &mut memory, json), Vec::<String>::new());
    std.modules[prelude].text.push_str("\n@pub use Std.Maybe (\n");
    std.modules[json].text.push_str("\nedited : Maybe Int\nedited = nope\n");
    // (the first is `Prelude`'s own)
    assert_eq!(said_of(&std, &mut memory, json), ["parse error", "name not in scope: nope"]);
}

/// A module of Std read without `Eff` still says which effects nothing
/// handles: those that are not the prelude's, which the runtime does.
#[test]
fn an_effect_nothing_handles_is_said_in_a_module_of_std() {
    let mut std = idyllic::stdlib::source();
    let at = |path: &str| std.modules.iter().position(|m| m.path.join(".") == path).expect("a module of Std");
    let (maybe, bytes) = (at("Maybe"), at("Bytes"));
    std.modules[maybe].text.push_str("\neffect Foo where\n  foo : () -> Int\n\nedited = foo ()\n");
    std.modules[bytes].text.push_str("\nedited = Std.Ref.new 0\n");
    let mut memory = Memory::default();
    assert_eq!(said_of(&std, &mut memory, bytes), Vec::<String>::new());
    assert_eq!(said_of(&std, &mut memory, maybe).len(), 1);
}

/// What the parts kept compiled to is of the package's parts as they are:
/// an edit that puts its modules in other parts leaves none of the old.
#[test]
fn what_is_kept_is_of_the_parts_there_are() {
    let mut std = idyllic::stdlib::source();
    let void = std.modules.iter().position(|m| m.path.join(".") == "Void").expect("a module of Std");
    let text = std.modules[void].text.clone();
    let mut memory = Memory::default();
    for more in ["", "yy : Int\nyy = 1\n", "yy = threadSpawn\n", "yy = display\n"] {
        std.modules[void].text = format!("{text}\n{more}");
        editing::diagnose(&std, Deps::default(), &mut memory, &mut || false).expect("read in parts").expect("not stopped");
        let kept = memory.compiled();
        let modules: usize = kept.iter().map(|p| p.names.modules.len()).sum();
        assert_eq!(modules, std.modules.len(), "after {more:?}");
        let mut spans: Vec<(usize, usize)> = kept.iter().map(|p| (p.uniques.start, p.uniques.end)).collect();
        spans.sort_unstable();
        assert!(spans.windows(2).all(|w| w[0].1 <= w[1].0), "after {more:?}: {spans:?}");
    }
}
