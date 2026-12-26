//! `Std.Collections.Graph`, persistent directed graphs: its tests are in
//! Idyll (`std/Graph.idl`), examples worked out by hand and properties of
//! any graph, each run on Glade and on Silo.

use idyllic::pipeline::{self, Evaluation, Options};
use idyllic::runtime::Runtime;
use idyllic_diagnostics::OutputStyle;

const OPTS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

const TESTS: &str = include_str!("std/Graph.idl");

/// What `e` is, with the tests' definitions in scope, on `runtime`.
fn value(e: &str, runtime: Runtime) -> String {
    let src = format!("{TESTS}\n{e}\n");
    let package = pipeline::PackageSource::single("Main", "Main.idl", &src);
    let out = pipeline::run_package_on(&package, &OPTS, Vec::new(), runtime);
    assert!(out.diagnostics.is_empty(), "{e}\n{:#?}", out.diagnostics);
    match out.evaluation {
        Some(Evaluation::Value(v)) => v,
        other => panic!("{e}\nran to {other:?}"),
    }
}

/// Every check in the file: those that fail say which, and what they got.
#[test]
fn graphs_answer_as_the_plainest_way_does() {
    assert_eq!(value("checks ()", Runtime::Glade), "Nil");
}

/// On Silo, whose build of all of them takes longer than a test may: the
/// strongly connected components, and sorting.
#[test]
fn graphs_answer_so_on_silo_too() {
    assert_eq!(value("run \"components\" componentsComeDependenciesFirst", Runtime::Silo), "Nil");
    assert_eq!(value("run \"sorting\" sortingWhatHasNoCycle", Runtime::Silo), "Nil");
}

/// A chain, a ring and a star of 100,000 vertices: a search as deep as the
/// graph is large runs out of no stack, nor of the time a test may take. (On
/// Silo, components and one search: building the rest takes too long.)
#[test]
fn a_graph_may_be_as_deep_as_it_is_large() {
    assert_eq!(value("deep 100000", Runtime::Glade), "(100000, 1, 100000, 100000, 100000, 100000, 600001)");
    let some = "(L.length (G.stronglyConnected (ring 100000)), L.length (G.postorder (0 :: Nil) (chain 100000)))";
    assert_eq!(value(some, Runtime::Silo), "(1, 100000)");
}
