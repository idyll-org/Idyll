//! A package's parts: the strongly connected components of its modules'
//! imports, checked one after another, each against the parts it imports
//! (see `idyllic::parts`). Modules may import each other in a circle; what
//! a package means is the same as if it were checked whole.

use idyllic::pipeline::{self, Deps, ModuleFile, Options, PackageSource};
use idyllic_diagnostics::OutputStyle;

const OPTIONS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

fn diags(out: &pipeline::Output) -> Vec<String> {
    out.diagnostics
        .iter()
        .map(|d| match d.labels.first() {
            Some(l) => format!("{}: {}", d.message, l.message),
            None => d.message.clone(),
        })
        .collect()
}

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

fn run(modules: &[(&str, &str)]) -> pipeline::Output {
    pipeline::run_package_with(&package(modules), Deps::default(), &OPTIONS, Vec::new())
}

const EVEN: &str = "use Odd (odd)\n\n@pub\neven : Int -> Bool ! Div\neven 0 = True\neven n = odd (n - 1)\n";
const ODD: &str = "use Even (even)\n\n@pub\nodd : Int -> Bool ! Div\nodd 0 = False\nodd n = even (n - 1)\n";

#[test]
fn modules_may_import_each_other() {
    let out = run(&[
        ("", "use Even (even)\nuse Shapes\n\nmain : () -> () ! {Console, Div}\nmain u = writeLine \"${even 10} ${Shapes.area (Shapes.Shape.Square 3)}\"\n"),
        ("Even", EVEN),
        ("Odd", ODD),
        ("Shapes", "@pub\ndata Shape = Square Int | Rect Int Int\n\nuse Shape.*\n\n@pub\narea : Shape -> Int\narea (Square n) = n * n\narea (Rect a b) = a * b\n"),
    ]);
    assert!(out.diagnostics.is_empty(), "{:#?}", diags(&out));
    assert_eq!(out.printed, "True 9\n");
}

#[test]
fn a_type_computes_across_parts_and_an_instance_is_seen_where_its_module_is() {
    let out = run(&[
        (
            "",
            "use Vectors (Vec, Length, three)\nuse Pretty\n\n\
             -- `Length` unfolds here, a part away from where it is defined\n\
             same : Vec 3 -> Vec (Length 1 2)\nsame v = v\n\n\
             main : () -> () ! Console\nmain u = writeLine (display (same three))\n",
        ),
        ("Vectors", "@pub\ndata Vec (n : Int) = Vec Int\n\n@pub\nLength : Int -> Int -> Int\nLength a b = a + b\n\n@pub\nthree : Vec 3\nthree = Vec.Vec 3\n"),
        ("Pretty", "use Vectors (Vec)\n\ninstance Display (Vec n) where\n  display v = case v of\n    Vec.Vec k -> \"a vector of ${k}\"\n"),
    ]);
    assert!(out.diagnostics.is_empty(), "{:#?}", diags(&out));
    assert_eq!(out.printed, "a vector of 3\n");
}

#[test]
fn a_part_that_does_not_check_stops_those_that_import_it() {
    let out = run(&[
        ("", "use Broken (oops)\nuse Fine (fine)\n\nmain : () -> () ! Console\nmain u = writeLine (fine ++ oops)\n"),
        ("Broken", "@pub\noops : String\noops = 2\n"),
        ("Fine", "@pub\nfine : String\nfine = 2\n"),
    ]);
    // each part that could be checked was: both errors are reported, and
    // the root, which imports them, is not checked to report more
    assert_eq!(diags(&out).len(), 2, "{:#?}", diags(&out));
    assert!(out.has_errors());
}

#[test]
fn what_a_module_keeps_to_itself_stays_there() {
    let out = run(&[
        ("", "use Secret (hidden)\n\nmain : () -> () ! Console\nmain u = writeLine hidden\n"),
        ("Secret", "@pub\nshown : String\nshown = \"a\"\n\n@pub(self)\nhidden : String\nhidden = \"b\"\n"),
    ]);
    assert!(out.has_errors(), "a private name was taken from another part");
}

/// Parts kept in memory, counting what is read back and what stored.
#[derive(Default)]
struct Kept {
    parts: std::cell::RefCell<std::collections::HashMap<String, (u64, idyllic::pipeline::CompiledPackage)>>,
    read: std::cell::Cell<usize>,
    stored: std::cell::Cell<usize>,
}

impl idyllic::pipeline::PartStore for Kept {
    fn salt(&self) -> u64 {
        7
    }

    fn load(&self, id: &str, key: u64) -> Option<idyllic::pipeline::CompiledPackage> {
        let found = self.parts.borrow().get(id).filter(|(k, _)| *k == key).map(|(_, p)| p.clone());
        if found.is_some() {
            self.read.set(self.read.get() + 1);
        }
        found
    }

    fn store(&self, id: &str, key: u64, part: &idyllic::pipeline::CompiledPackage) {
        self.stored.set(self.stored.get() + 1);
        self.parts.borrow_mut().insert(id.to_string(), (key, part.clone()));
    }
}

#[test]
fn a_part_whose_inputs_did_not_change_is_read_back() {
    let kept = Kept::default();
    let run = |modules: &[(&str, &str)]| {
        let deps = Deps { parts: Some(&kept), ..Deps::default() };
        let out = pipeline::run_package_with(&package(modules), deps, &OPTIONS, Vec::new());
        assert!(out.diagnostics.is_empty(), "{:#?}", diags(&out));
        out.printed
    };
    let root = "use Even (even)\nuse Words (word)\n\nmain : () -> () ! {Console, Div}\nmain u = writeLine \"${even 4} ${word}\"\n";
    let words = |w: &str| format!("@pub\nword : String\nword = \"{w}\"\n");
    let first = run(&[("", root), ("Even", EVEN), ("Odd", ODD), ("Words", &words("one"))]);
    assert_eq!(first, "True one\n");
    // the two parts that are not the root's are kept
    assert_eq!((kept.read.get(), kept.stored.get()), (0, 2));
    // `Words` changed: `Even` and `Odd` are read back, `Words` checked again
    let second = run(&[("", root), ("Even", EVEN), ("Odd", ODD), ("Words", &words("two"))]);
    assert_eq!(second, "True two\n");
    assert_eq!((kept.read.get(), kept.stored.get()), (1, 3));
    // nothing changed: both are read back
    let third = run(&[("", root), ("Even", EVEN), ("Odd", ODD), ("Words", &words("two"))]);
    assert_eq!(third, "True two\n");
    assert_eq!((kept.read.get(), kept.stored.get()), (3, 3));
}

#[test]
fn what_only_a_part_besides_the_roots_uses_of_std_is_linked() {
    // the root's part names nothing of Std; `X`'s part does
    let out = run(&[
        ("", "use X (f)\n\nmain : () -> () ! Console\nmain u = writeLine (f \"abc\")\n"),
        ("X", "use Std.String as S\n\n@pub\nf : String -> String\nf s = S.take s 1\n"),
    ]);
    assert!(out.diagnostics.is_empty(), "{:#?}", diags(&out));
    assert!(out.not_lowered.is_empty(), "{:?}", out.not_lowered);
    assert_eq!(out.printed, "a\n");
}

/// What a package printed, what was said, its definitions' types and its Cut.
type CameTo = (String, Vec<String>, Vec<(String, String)>, Option<String>);

/// What a package comes to, its parts checked one after another and then
/// each on a thread of its own (`Deps::parallel_parts`): what it printed,
/// what was said, its definitions' types and the Cut it was lowered to.
fn both_ways(modules: &[(&str, &str)]) -> [CameTo; 2] {
    [false, true].map(|parallel_parts| {
        let deps = Deps { parallel_parts, ..Deps::default() };
        let ran = pipeline::run_package_with(&package(modules), deps, &OPTIONS, Vec::new());
        let lowered = pipeline::compile_package_with(&package(modules), deps, &OPTIONS);
        (ran.printed.clone(), diags(&ran), ran.decls.clone(), lowered.cut)
    })
}

#[test]
fn parts_checked_at_once_make_the_same_program() {
    let shapes = "@pub\ndata Shape = Square Int | Rect Int Int\n\nuse Shape.*\n\n@pub\narea : Shape -> Int\narea (Square n) = n * n\narea (Rect a b) = a * b\n";
    let words = "@pub\nword : String\nword = \"one\"\n";
    let modules = [
        ("", "use Even (even)\nuse Shapes\nuse Words (word)\n\nmain : () -> () ! {Console, Div}\nmain u = writeLine \"${even 10} ${Shapes.area (Shapes.Shape.Square 3)} ${word}\"\n"),
        ("Even", EVEN),
        ("Odd", ODD),
        ("Shapes", shapes),
        ("Words", words),
    ];
    let [one_by_one, at_once] = both_ways(&modules);
    assert!(one_by_one.1.is_empty(), "{:#?}", one_by_one.1);
    assert_eq!(one_by_one.0, "True 9 one\n");
    assert!(one_by_one.3.is_some(), "it lowers");
    assert_eq!(one_by_one, at_once);
}

#[test]
fn parts_checked_at_once_say_what_is_wrong_as_one_after_another_do() {
    let modules = [
        ("", "use Broken (oops)\nuse Fine (fine)\nuse Also (also)\n\nmain : () -> () ! Console\nmain u = writeLine (fine ++ oops ++ also)\n"),
        ("Broken", "@pub\noops : String\noops = 2\n"),
        ("Fine", "@pub\nfine : String\nfine = 2\n"),
        ("Also", "use Broken (oops)\n\n@pub\nalso : String\nalso = oops\n"),
    ];
    let [one_by_one, at_once] = both_ways(&modules);
    assert_eq!(one_by_one.1.len(), 2, "{:#?}", one_by_one.1);
    assert_eq!(one_by_one, at_once);
}

#[test]
fn parts_checked_at_once_are_kept_and_read_back() {
    let kept = Kept::default();
    let run = |modules: &[(&str, &str)]| {
        let deps = Deps { parts: Some(&kept), parallel_parts: true, ..Deps::default() };
        let out = pipeline::run_package_with(&package(modules), deps, &OPTIONS, Vec::new());
        assert!(out.diagnostics.is_empty(), "{:#?}", diags(&out));
        out.printed
    };
    let root = "use Even (even)\nuse Words (word)\n\nmain : () -> () ! {Console, Div}\nmain u = writeLine \"${even 4} ${word}\"\n";
    let words = |w: &str| format!("@pub\nword : String\nword = \"{w}\"\n");
    assert_eq!(run(&[("", root), ("Even", EVEN), ("Odd", ODD), ("Words", &words("one"))]), "True one\n");
    assert_eq!((kept.read.get(), kept.stored.get()), (0, 2));
    assert_eq!(run(&[("", root), ("Even", EVEN), ("Odd", ODD), ("Words", &words("two"))]), "True two\n");
    assert_eq!((kept.read.get(), kept.stored.get()), (1, 3));
}
