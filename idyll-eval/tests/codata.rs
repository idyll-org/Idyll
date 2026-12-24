//! Codata (docs/CODATA.md) as the reference interpreter runs it: a `cocase`
//! is an object of methods, each run in the environment it was made in when
//! a destructor observes it. (Needs no runtime: what Glade makes of the same
//! programs is `compiler/idyllic/tests/codata.rs`'s.)

use idyllic::pipeline::{self, Options};
use idyllic_diagnostics::OutputStyle;
use idyllic_world::World;

const OPTIONS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

fn answer(src: &str) -> String {
    let out = pipeline::compile(src, &OPTIONS);
    assert!(!out.has_errors(), "{src}\n{:?}", out.diagnostics.iter().map(|d| d.message.clone()).collect::<Vec<_>>());
    let checked = out.checked.as_ref().expect("checked");
    let mut world = World::captured();
    match idyll_eval::evaluate_in(checked, 1_000_000, &mut world) {
        Some(Ok(o)) => o.answer.unwrap_or_else(|| "<value>".into()),
        other => panic!("{src}\nran to {other:?}"),
    }
}

const TREE: &str = "\
codata TreeVisitor (a : Type) where
  VisitLeaf   : TreeVisitor a -> Int -> a
  VisitBranch : TreeVisitor a -> a -> a -> a

codata Tree : Type 1 where
  Walk : Tree -> {a : Type} -> TreeVisitor a -> a

leaf : Int -> Tree
(leaf x).Walk v = v.VisitLeaf x

branch : Tree -> Tree -> Tree
(branch l r).Walk v = v.VisitBranch (l.Walk v) (r.Walk v)

summing : TreeVisitor Int
summing = cocase
  VisitLeaf n -> n
  VisitBranch a b -> a + b

";

#[test]
fn a_tree_is_walked() {
    assert_eq!(answer(&format!("{TREE}(branch (leaf 1) (branch (leaf 2) (leaf 3))).Walk summing\n")), "6");
    assert_eq!(answer(&format!("{TREE}Tree.Walk (leaf 4) summing\n")), "4");
}

#[test]
fn a_stream_is_observed_as_far_as_wanted() {
    let src = "codata Stream (a : Type) where\n  Head : Stream a -> a\n  Tail : Stream a -> Stream a\n\n\
               @terminating\nnats : Int -> Stream Int\n(nats n).Head = n\n(nats n).Tail = nats (n + 1)\n\n\
               (nats 3).Tail.Tail.Head\n";
    assert_eq!(answer(src), "5");
}

#[test]
fn a_codata_value_is_shown_as_a_function_is() {
    assert_eq!(answer(&format!("{TREE}summing\n")), "<value>");
}
