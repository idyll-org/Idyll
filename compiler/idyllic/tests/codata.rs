//! Codata and copatterns (docs/CODATA.md, Phase B): `codata T where D : T ->
//! a` declares a type by its destructors, `cocase` and a block of `D x -> e`
//! builds a value of one, an equation `(f p).D q = e` defines one by what is
//! observed of it, and `e.D` observes it. In Core, a value is a `cocase` and
//! an observation a projection; in Cut, a value is one object with a method
//! for each destructor.
//!
//! What runs is run here by `idyllic_cut::run`, the reference interpreter of
//! Cut, which needs no runtime; on CI the same programs run on Glade too.

use idyllic::pipeline::{self, Evaluation, Options};
use idyllic_cut::{parse, run};
use idyllic_diagnostics::OutputStyle;

const OPTS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

fn diags(out: &pipeline::Output) -> Vec<String> {
    out.diagnostics
        .iter()
        .map(|d| match d.labels.first() {
            Some(l) => format!("{}: {}", d.message, l.message),
            None => d.message.clone(),
        })
        .collect()
}

/// A program that must check: its Cut.
fn cut(src: &str) -> String {
    let out = pipeline::compile(src, &OPTS);
    assert!(out.diagnostics.is_empty(), "{src}\n{:#?}", diags(&out));
    match &out.cut {
        Some(cut) => cut.clone(),
        None => panic!("{src}\nnot lowered: {:?}", out.not_lowered),
    }
}

/// What a program that must check prints as its answer, run by Cut's
/// reference interpreter.
fn answer(src: &str) -> String {
    let cut = cut(src);
    let program = parse::program(&cut).unwrap_or_else(|e| panic!("{cut}\n{e:?}"));
    match run::run(&program, 3_000_000) {
        (_, run::Outcome::Done(Some(answer))) => answer.trim_start_matches(|c: char| !c.is_ascii_graphic() || c == '\u{1}').to_string(),
        other => panic!("{src}\n{cut}\nran to {other:?}"),
    }
}

/// The messages of a program that must not check.
fn rejects(src: &str) -> Vec<String> {
    let out = pipeline::run(src, &OPTS);
    let d = diags(&out);
    assert!(!d.is_empty(), "{src}\nwas accepted");
    d
}

/// The types of a program's declarations.
fn decls(src: &str) -> Vec<String> {
    let out = pipeline::run(src, &OPTS);
    assert!(out.diagnostics.is_empty(), "{src}\n{:#?}", diags(&out));
    out.decls.iter().map(|(x, ty)| format!("{x} : {ty}")).collect()
}

/// The example the design started from: a tree known only by how it is
/// walked, a Böhm–Berarducci encoding, its destructors upper case.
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

showing : TreeVisitor String
showing = cocase
  VisitLeaf n -> showInt n
  VisitBranch a b -> \"(\" ++ a ++ \" \" ++ b ++ \")\"

tree : Tree
tree = branch (leaf 1) (branch (leaf 2) (leaf 3))

";

const STREAM: &str = "\
codata Stream (a : Type) where
  Head : Stream a -> a
  Tail : Stream a -> Stream a

";

#[test]
fn a_codata_type_is_its_destructors() {
    let types = decls(TREE);
    assert!(types.contains(&"TreeVisitor : (a : Type) -> Type".to_string()), "{types:#?}");
    assert!(types.contains(&"TreeVisitor.VisitLeaf : {a : Type} -> (_ : [0..1] TreeVisitor a) -> Int -> a".to_string()), "{types:#?}");
    assert!(types.contains(&"Tree : Type 1".to_string()), "{types:#?}");
    assert!(types.contains(&"Tree.Walk : (_ : [0..1] Tree) -> {a : Type} -> TreeVisitor a -> a".to_string()), "{types:#?}");
}

#[test]
fn the_tree_is_walked_by_its_visitors() {
    assert_eq!(answer(&format!("{TREE}tree.Walk summing\n")), "6");
    assert_eq!(answer(&format!("{TREE}tree.Walk showing\n")), "\"(1 (2 3))\"");
}

#[test]
fn a_destructor_is_written_with_its_type_too() {
    assert_eq!(answer(&format!("{TREE}Tree.Walk tree summing\n")), "6");
}

#[test]
fn what_takes_a_type_is_given_one_by_hand() {
    assert_eq!(answer(&format!("{TREE}tree.Walk {{Int}} summing\n")), "6");
}

#[test]
fn a_large_codata_type_is_inferred_large() {
    // a destructor that binds a type makes the type `Type 1`, written or not
    let src = "codata Fold where\n  Run : Fold -> {a : Type} -> a -> a\n\n1\n";
    assert!(decls(src).contains(&"Fold : Type 1".to_string()));
    // and nothing in `Type` holds one: no impredicativity
    let src = "codata Fold where\n  Run : Fold -> {a : Type} -> a -> a\n\nfolds : List Fold\nfolds = Nil\n\n1\n";
    assert!(rejects(src).iter().any(|m| m.contains("Type 1")), "{:?}", rejects(src));
}

#[test]
fn streams_by_copatterns_taken_at_their_word() {
    let src = format!(
        "{STREAM}@terminating\nnats : Int -> Stream Int\n(nats n).Head = n\n(nats n).Tail = nats (n + 1)\n\n\
         @terminating\nones : Stream Int\nones = cocase\n  Head -> 1\n  Tail -> ones\n\n\
         data N = Z | S N\n\n\
         takeS : N -> Stream a -> List a\ntakeS N.Z s = Nil\ntakeS (N.S k) s = s.Head :: takeS k s.Tail\n\n\
         (takeS (N.S (N.S (N.S (N.S N.Z)))) (nats 3), takeS (N.S (N.S N.Z)) ones)\n"
    );
    assert_eq!(answer(&src), "(3 :: 4 :: 5 :: 6 :: Nil, 1 :: 1 :: Nil)");
}

#[test]
fn a_stream_may_say_it_may_not_end() {
    // a definition that says it may not end makes no value
    let src = format!("{STREAM}from : Int -> Stream Int ! Div\nfrom n = cocase\n  Head -> n\n  Tail -> from (n + 1)\n\n1\n");
    // (a value whose making has an effect is no value of `Stream Int`)
    let _ = rejects(&src);
    let src = format!("{STREAM}@terminating\nfrom : Int -> Stream Int\nfrom n = cocase\n  Head -> n\n  Tail -> from (n + 1)\n\n((from 5).Tail.Tail.Head)\n");
    assert_eq!(answer(&src), "7");
    // or in its destructor's: observing the tail may not end, and the head
    // is still a value
    let lazy = "codata Lazy (a : Type) where\n  Head : Lazy a -> a\n  Tail : Lazy a -> Lazy a ! Div\n\n";
    let src = format!("{lazy}from : Int -> Lazy Int\nfrom n = cocase\n  Head -> n\n  Tail -> from (n + 1)\n\nones : Lazy Int\nones.Head = 1\nones.Tail = ones\n\n((from 5).Tail.Tail.Head + ones.Tail.Head)\n");
    assert_eq!(answer(&src), "8");
    // which is the way out for what does not give its answer first: what
    // `Tail` observes need not end
    let src = format!("{lazy}spin : Int -> Lazy Int\n(spin n).Head = n\n(spin n).Tail = (spin (n + 1)).Tail\n\n(spin 3).Head\n");
    assert_eq!(answer(&src), "3");
    // but only there
    let src = format!("{lazy}bad : Lazy Int\nbad.Head = bad.Head\nbad.Tail = bad\n\n1\n");
    assert!(rejects(&src).iter().any(|m| m.contains("bad may not terminate")), "{:?}", rejects(&src));
}

#[test]
fn productive_corecursion_needs_nothing_said() {
    // a call under a destructor it is not observed by gives that
    // destructor's answer first (Phase C of docs/CODATA.md): no
    // `@terminating`, and no `! Div` anywhere
    let src = format!(
        "{STREAM}nats : Int -> Stream Int\n(nats n).Head = n\n(nats n).Tail = nats (n + 1)\n\n\
         ones : Stream Int\nones = cocase\n  Head -> 1\n  Tail -> ones\n\n\
         evens : Int -> Stream Int\n(evens n).Head = n\n(evens n).Tail.Head = n + 2\n(evens n).Tail.Tail = evens (n + 4)\n\n\
         data N = Z | S N\n\n\
         takeS : N -> Stream a -> List a\ntakeS N.Z s = Nil\ntakeS (N.S k) s = s.Head :: takeS k s.Tail\n\n\
         (takeS (N.S (N.S (N.S N.Z))) (nats 3), takeS (N.S (N.S N.Z)) ones, (evens 0).Tail.Tail.Tail.Head)\n"
    );
    assert_eq!(answer(&src), "(3 :: 4 :: 5 :: Nil, 1 :: 1 :: Nil, 6)");
    // what observes what it is given and calls itself under a destructor
    // (a map, a zip), and one of a constructor's fields
    let src = format!(
        "{STREAM}smap : (a -> b) -> Stream a -> Stream b\n(smap f s).Head = f s.Head\n(smap f s).Tail = smap f s.Tail\n\n\
         zipS : Stream Int -> Stream Int -> Stream Int\n(zipS a b).Head = a.Head + b.Head\n(zipS a b).Tail = zipS a.Tail b.Tail\n\n\
         from : Int -> Stream Int\nfrom n = cocase\n  Head -> n\n  Tail -> from (n + 1)\n\n\
         codata Rose where\n  Label : Rose -> Int\n  Kids : Rose -> List Rose\n\n\
         rose : Int -> Rose\n(rose n).Label = n\n(rose n).Kids = rose (n * 2) :: rose (n * 2 + 1) :: Nil\n\n\
         second : List Rose -> Int\nsecond (_ :: r :: _) = r.Label\nsecond _ = 0\n\n\
         ((zipS (smap (\\x -> x * 10) (from 1)) (from 1)).Tail.Head, second (rose 1).Kids)\n"
    );
    assert_eq!(answer(&src), "(22, 3)");
}

#[test]
fn corecursion_mixes_with_recursion() {
    // `zigzag (S n)` calls itself with a smaller argument under `Tail`, and
    // `zigzag Z` with a larger one; each round is under a destructor
    let src = format!(
        "{STREAM}data N = Z | S N\n\nuse N.*\n\n\
         count : N -> Int\ncount Z = 0\ncount (S n) = 1 + count n\n\n\
         zigzag : N -> Stream Int\n(zigzag Z).Head = 0\n(zigzag (S n)).Head = count (S n)\n(zigzag Z).Tail = zigzag (S Z)\n(zigzag (S n)).Tail = zigzag n\n\n\
         ((zigzag (S Z)).Head, (zigzag (S Z)).Tail.Head, (zigzag (S Z)).Tail.Tail.Head)\n"
    );
    assert_eq!(answer(&src), "(1, 0, 1)");
    // and a round that observes what it calls as often as it is under
    // destructors is fine where an argument gets smaller on it: `down`'s
    // `Head` goes down to `Z`, its `Tail` is under a destructor
    let src = format!(
        "{STREAM}data N = Z | S N\n\nuse N.*\n\n\
         down : N -> Stream Int\n(down Z).Head = 7\n(down (S n)).Head = (down n).Head\n(down n).Tail = down (S n)\n\n\
         (down (S (S Z))).Tail.Head\n"
    );
    assert_eq!(answer(&src), "7");
    // (what a call gives to a function, `1 + (down n).Head`, is not looked
    // into: that is a round with nothing known of its observations)
    let src = format!(
        "{STREAM}data N = Z | S N\n\nuse N.*\n\n\
         down : N -> Stream Int\n(down Z).Head = 0\n(down (S n)).Head = 1 + (down n).Head\n(down n).Tail = down (S n)\n\n1\n"
    );
    assert!(rejects(&src).iter().any(|m| m.starts_with("down may not terminate")), "{:?}", rejects(&src));
    // a local one, too, and one whose round goes through the definition
    // around it
    let src = format!(
        "{STREAM}local : Int -> Int\nlocal k = (go k).Tail.Tail.Head\n  where\n    go : Int -> Stream Int\n    (go j).Head = j\n    (go j).Tail = go (j + k)\n\n\
         fine : Stream Int\nfine = go 3\n  where\n    go : Int -> Stream Int\n    (go k).Head = k\n    (go k).Tail = fine\n\n\
         local 5 + fine.Tail.Tail.Head\n"
    );
    assert_eq!(answer(&src), "18");
}

#[test]
fn unproductive_corecursion_is_refused() {
    let message = "no argument gets smaller on every round of its recursion, and no round calls it under more destructors than observe what it gives, so it has the effect Div";
    let refused = |src: &str, name: &str| {
        let got = rejects(src);
        assert!(got.iter().any(|m| m == &format!("{name} may not terminate: {message}")), "{src}\n{got:#?}");
    };
    // what observes itself as often as it is under destructors
    refused(&format!("{STREAM}bad : Stream Int\nbad.Head = bad.Head\nbad.Tail = bad\n\n1\n"), "bad");
    refused("codata Box where\n  Unbox : Box -> Int\n\nbox : Box\nbox.Unbox = box.Unbox\n\n1\n", "box");
    refused(&format!("{STREAM}bad : Stream Int\nbad = cocase\n  Head -> bad.Head\n  Tail -> bad\n\n1\n"), "bad");
    // or more often, or with a larger argument
    refused(&format!("{STREAM}skip : Int -> Stream Int\n(skip n).Head = n\n(skip n).Tail = (skip (n + 1)).Tail\n\n1\n"), "skip");
    refused(&format!("{STREAM}ahead : Stream Int\nahead.Head = ahead.Tail.Head\nahead.Tail = ahead\n\n1\n"), "ahead");
    // round two definitions, or a local one and the one around it
    refused(&format!("{STREAM}a : Stream Int\na.Head = b.Head\na.Tail = a\n\nb : Stream Int\nb.Head = a.Head\nb.Tail = b\n\n1\n"), "a");
    refused(
        &format!("{STREAM}top : Stream Int\ntop = go 0\n  where\n    go : Int -> Stream Int\n    (go k).Head = top.Head\n    (go k).Tail = go k\n\n1\n"),
        "go",
    );
    // and a call given to a function, which may observe it as often as it
    // likes, is no call under a destructor: `smap` here does not, but the
    // check does not look inside it
    let src = format!(
        "{STREAM}smap : (a -> b) -> Stream a -> Stream b\n(smap f s).Head = f s.Head\n(smap f s).Tail = smap f s.Tail\n\n\
         nats : Stream Int\nnats = cocase\n  Head -> 0\n  Tail -> smap (\\x -> x + 1) nats\n\n1\n"
    );
    refused(&src, "nats");
    // nor is one a `case` looks at, though a constructor holds it
    let src = "codata Box where\n  Unbox : Box -> Int\n\ndata Wrap = W Box\n\n\
               w : Wrap\nw = Wrap.W (cocase { Unbox -> case w of { Wrap.W b -> b.Unbox } })\n\n1\n";
    assert!(rejects(src).iter().any(|m| m.starts_with("w may not terminate")), "{:?}", rejects(src));
}

#[test]
fn no_unproductive_object_proves_void() {
    // `box.Unbox` would be a `Void`, if `box` were allowed to be pure
    let void = "data Void\n\ncodata Box where\n  Unbox : Box -> Void\n\n";
    for def in [
        "box : Box\nbox.Unbox = box.Unbox\n",
        "box : Box\nbox = cocase\n  Unbox -> box.Unbox\n",
        "box : Box\nbox.Unbox = other.Unbox\n\nother : Box\nother.Unbox = box.Unbox\n",
        "boxes : Int -> Box\n(boxes n).Unbox = (boxes (n + 1)).Unbox\n\nbox : Box\nbox = boxes 0\n",
        "data Wrap = W Box\n\nunwrap : Wrap -> Box\nunwrap (Wrap.W b) = b\n\nw : Wrap\nw = Wrap.W (cocase { Unbox -> (unwrap w).Unbox })\n\nbox : Box\nbox = unwrap w\n",
    ] {
        let src = format!("{void}{def}\nproof : Void\nproof = box.Unbox\n\n1\n");
        assert!(rejects(&src).iter().any(|m| m.contains("may not terminate")), "{src}\n{:#?}", rejects(&src));
    }
    // what may not end can still be had, where it says so: then observing
    // it is no proof, as it has the effect `Div`
    let src = "data Void\n\ncodata Box where\n  Unbox : Box -> Void ! Div\n\nbox : Box\nbox.Unbox = box.Unbox\n\nproof : Void\nproof = box.Unbox\n\n1\n";
    assert!(rejects(src).iter().any(|m| m.starts_with("effects not allowed")), "{:#?}", rejects(src));
}

#[test]
fn a_productive_definition_unfolds_under_its_projections_only() {
    let defs = "nats : Int -> Stream Int\n(nats n).Head = n\n(nats n).Tail = nats (n + 1)\n\n\
                ones : Stream Int\nones = cocase\n  Head -> 1\n  Tail -> ones\n\n\
                ones2 : Stream Int\nones2.Head = 1\nones2.Tail = ones2\n\n";
    // under a projection it has a method for, it unfolds
    let src = format!(
        "{EQ}{STREAM}{defs}tl : Eq (Stream Int) (nats 0).Tail (nats 1)\ntl = Eq.Refl\n\n\
         hd : Eq Int (nats 4).Tail.Tail.Head 6\nhd = Eq.Refl\n\n\
         same : Eq (Stream Int) ones.Tail.Tail ones\nsame = Eq.Refl\n\n\
         eta : Eq (Stream Int) (cocase {{ Head -> 1; Tail -> ones }}) ones\neta = Eq.Refl\n\n1\n"
    );
    assert_eq!(answer(&src), "1");
    // and not otherwise: two streams of the same observations are not the
    // same, nor are two different ones, and each is said so at once
    for (a, b) in [("nats 0", "nats 1"), ("ones", "ones2"), ("ones", "nats 1")] {
        let src = format!("{EQ}{STREAM}{defs}no : Eq (Stream Int) ({a}) ({b})\nno = Eq.Refl\n\n1\n");
        assert!(rejects(&src).iter().any(|m| m.starts_with("type mismatch")), "{src}\n{:#?}", rejects(&src));
    }
}

#[test]
fn a_linear_variable_is_used_once_in_each_method() {
    // the t13/t14 example of docs/CODATA.md: a record of closures counts
    // `x` twice; a `cocase` counts it as a `case`'s alternatives do
    let choice = "codata Choice where\n  Left : Choice -> () -> Int\n  Right : Choice -> () -> Int\n\n\
                  pick : (x : [1] Int) -> Choice\npick x = cocase\n  Left u -> x\n  Right u -> x + 1\n\n";
    assert_eq!(answer(&format!("{choice}(pick 3).Right ()\n")), "4");
    // and observing it twice uses it twice
    let twice = format!("{choice}both : (x : [1] Int) -> (Int, Int)\nboth x = let c = pick x in (c.Left (), c.Right ())\n\n1\n");
    assert!(rejects(&twice).iter().any(|m| m.contains("x has grade 1, but is used 1..2 times")), "{:?}", rejects(&twice));
    // a record of closures, as before
    let record = "record RChoice = { left : () -> Int, right : () -> Int }\n\n\
                  pick : (x : [1] Int) -> RChoice\npick x = RChoice { left = \\u -> x, right = \\u -> x + 1 }\n\n1\n";
    assert!(rejects(record).iter().any(|m| m.contains("x has grade 1, but is used 2 times")), "{:?}", rejects(record));
}

#[test]
fn every_destructor_is_defined_once() {
    let missing = format!("{STREAM}bad : Stream Int\nbad = cocase\n  Head -> 1\n\n1\n");
    assert!(rejects(&missing).iter().any(|m| m == "not every destructor is defined: missing: Tail"), "{:?}", rejects(&missing));
    let twice = format!("{STREAM}@terminating\nbad : Stream Int\nbad = cocase\n  Head -> 1\n  Head -> 2\n  Tail -> bad\n\n1\n");
    assert!(rejects(&twice).iter().any(|m| m.starts_with("unreachable")), "{:?}", rejects(&twice));
    let not_one = format!("{STREAM}@terminating\nbad : Stream Int\nbad = cocase\n  Head -> 1\n  Tail -> bad\n  Size -> 3\n\n1\n");
    assert!(rejects(&not_one).iter().any(|m| m.contains("no codata type in scope has the destructor Size")), "{:?}", rejects(&not_one));
    // a copattern of each case of the patterns before it
    let partly = format!("{STREAM}f : Int -> Stream Int\n(f n).Head = n\n(f 0).Tail = f 1\n\n1\n");
    assert!(rejects(&partly).iter().any(|m| m.starts_with("the patterns do not cover every case")), "{:?}", rejects(&partly));
    // of a codata type only
    let not_codata = "n : Int\nn = cocase\n  Head -> 1\n\n1\n";
    assert!(!rejects(not_codata).is_empty());
}

#[test]
fn a_codata_type_with_no_destructors_has_one_value() {
    let src = "codata Top where\n\ntop : Top\ntop = cocase {}\n\nf : Int -> Top\nf n = cocase {}\n\n1\n";
    assert_eq!(answer(src), "1");
}

#[test]
fn a_destructor_takes_the_codata_type_strictly_positively() {
    let src = "codata Neg where\n  Ap : Neg -> Neg -> Int\n\n1\n";
    assert!(rejects(src).iter().any(|m| m.contains("not strictly positive")), "{:?}", rejects(src));
}

#[test]
fn copatterns_split_on_arguments_under_destructors() {
    let src = format!(
        "{STREAM}data N = Z | S N\n\nuse N.*\n\n\
         count : N -> Int\ncount Z = 0\ncount (S n) = 1 + count n\n\n\
         @terminating\nzigzag : N -> Stream Int\n(zigzag Z).Head = 0\n(zigzag (S n)).Head = count (S n)\n(zigzag Z).Tail = zigzag (S Z)\n(zigzag (S n)).Tail = zigzag n\n\n\
         ((zigzag (S Z)).Head, (zigzag (S Z)).Tail.Head, (zigzag (S Z)).Tail.Tail.Head)\n"
    );
    assert_eq!(answer(&src), "(1, 0, 1)");
}

#[test]
fn a_later_destructor_may_observe_an_earlier_one() {
    let src = "data Nat2 = Z | S Nat2\n\nuse Nat2.*\n\n\
               data Vec : Nat2 -> Type where\n  VNil : Vec Z\n  VCons : Int -> Vec n -> Vec (S n)\n\n\
               codata Sigma (a : Type) (b : a -> Type) where\n  Fst : Sigma a b -> a\n  Snd : (s : Sigma a b) -> b s.Fst\n\n\
               one : Sigma Nat2 Vec\none = cocase\n  Fst -> S Z\n  Snd -> Vec.VCons 7 Vec.VNil\n\n\
               case one.Snd of\n  Vec.VCons x _ -> x\n";
    assert_eq!(answer(src), "7");
}

/// `Eq`, for what conversion says.
const EQ: &str = "data Eq (a : Type) (x : a) : a -> Type where\n  Refl : Eq a x x\n\n";

#[test]
fn conversion_compares_observations() {
    // a definition by copatterns that is not recursive computes under a
    // projection
    let six = format!("{EQ}{TREE}six : Eq Int (tree.Walk summing) 6\nsix = Eq.Refl\n\n1\n");
    assert_eq!(answer(&six), "1");
    // eta, lazily: a `cocase` of a value's own observations is that value
    let eta = format!("{EQ}{STREAM}eta : (s : Stream Int) -> Eq (Stream Int) (cocase {{ Head -> s.Head; Tail -> s.Tail }}) s\neta s = Eq.Refl\n\n1\n");
    assert_eq!(answer(&eta), "1");
    let not_eta = format!("{EQ}{STREAM}no : (s : Stream Int) -> Eq (Stream Int) (cocase {{ Head -> 1; Tail -> s.Tail }}) s\nno s = Eq.Refl\n\n1\n");
    assert!(rejects(&not_eta).iter().any(|m| m.starts_with("type mismatch")), "{:?}", rejects(&not_eta));
}

#[test]
fn a_definition_taken_at_its_word_does_not_unfold() {
    // `@terminating` vouches for `nats` without the checker seeing why, so
    // it stays a constant: `(nats 0).Tail` is not `nats 1` in a type (Phase
    // C, which will see it is productive, makes it unfold under a projection)
    let src = format!(
        "{EQ}{STREAM}@terminating\nnats : Int -> Stream Int\n(nats n).Head = n\n(nats n).Tail = nats (n + 1)\n\n\
         same : Eq (Stream Int) (nats 0).Tail (nats 1)\nsame = Eq.Refl\n\n1\n"
    );
    assert!(rejects(&src).iter().any(|m| m.starts_with("type mismatch")), "{:?}", rejects(&src));
}

#[test]
fn a_value_is_one_object_with_a_method_for_each_destructor() {
    let cut = cut(&format!("{TREE}tree.Walk summing\n"));
    // `summing` is one object, its methods named and ordered as declared
    let at = cut.find("/summing (").unwrap_or_else(|| panic!("{cut}"));
    let def = &cut[at..];
    let def = &def[..def.find("\ndef ").unwrap_or(def.len())];
    let (leaf, branch) = (def.find("VisitLeaf(").expect("VisitLeaf"), def.find("VisitBranch(").expect("VisitBranch"));
    assert!(leaf < branch, "{def}");
    // and observing it calls a method
    assert!(cut.contains("Walk(;"), "{cut}");
}

#[test]
fn it_runs_on_the_runtime() {
    // (on CI, where Glade is)
    let out = pipeline::run(&format!("{TREE}tree.Walk summing\n"), &OPTS);
    assert!(out.diagnostics.is_empty(), "{:#?}", diags(&out));
    match &out.evaluation {
        Some(Evaluation::Value(v)) => assert_eq!(v, "6"),
        Some(Evaluation::Failed(why)) if why.contains("needs `glade`") => {}
        other => panic!("ran to {other:?}"),
    }
}

#[test]
fn the_parser_reads_projections_of_upper_case_names() {
    // after a name, a parenthesis and another projection, as one name
    let src = format!("{STREAM}@terminating\nnats : Int -> Stream Int\n(nats n).Head = n\n(nats n).Tail = nats (n + 1)\n\n(nats 2).Tail.Tail.Head\n");
    assert_eq!(answer(&src), "4");
    // and a copattern equation nests, `((f p).D q).E`, or chains,
    // `(f p).D.E`, and what has no arguments needs no parentheses
    let src = format!(
        "{STREAM}@terminating\nevens : Int -> Stream Int\n(evens n).Head = n\n(evens n).Tail.Head = n + 2\n(evens n).Tail.Tail = evens (n + 4)\n\n\
         codata P where\n  Fst : P -> Int\n  Snd : P -> Int\n\n\
         codata Fn where\n  At : Fn -> Int -> P\n\n\
         f : Fn\n((f).At n).Fst = n\n(f.At n).Snd = n * 10\n\n\
         ((evens 0).Tail.Tail.Tail.Head, (f.At 3).Fst + (f.At 4).Snd)\n"
    );
    assert_eq!(answer(&src), "(6, 43)");
}

#[test]
fn the_formatter_sets_out_codata_as_it_is_written() {
    // what is set out already is left as it is: a `cocase` as a `case` is
    let tidy = "codata TreeVisitor (a : Type) where\n  VisitLeaf : TreeVisitor a -> Int -> a\n  VisitBranch : TreeVisitor a -> a -> a -> a\n\n\
                codata Tree : Type 1 where\n  Walk : Tree -> {a : Type} -> TreeVisitor a -> a\n\n\
                branch : Tree -> Tree -> Tree\n(branch l r).Walk v = v.VisitBranch (l.Walk v) (r.Walk v)\n\n\
                summing : TreeVisitor Int\nsumming =\n  cocase\n    VisitLeaf n -> n\n    VisitBranch a b -> a + b\n\n\
                codata Stream (a : Type) where\n  Head : Stream a -> a\n  Tail : Stream a -> Stream a\n\n\
                box : Stream Int\nbox.Head = 1\nbox.Tail = box\n\n\
                firsts : Int\nfirsts = box.Tail.Head + ((leaf 1).Walk summing)\n";
    assert_eq!(idyllic_format::format(tidy).map_err(|d| format!("{d:?}")), Ok(tidy.to_string()));
    // and what is not, is
    let messy = "codata P where\n  Fst  : P -> Int\n  Snd : P -> Int\n\np : P\np = cocase { Fst  ->   1 ; Snd->2 }\n";
    let set = idyllic_format::format(messy).map_err(|d| format!("{d:?}"));
    assert_eq!(set, Ok("codata P where\n  Fst : P -> Int\n  Snd : P -> Int\n\np : P\np = cocase { Fst -> 1; Snd -> 2 }\n".to_string()));
}

#[test]
fn a_destructor_is_a_function_too() {
    // given to another function, with its type's parameter and nothing
    // else; and one whose observing has an effect, which is the observer's;
    // and a local definition by copatterns
    let src = format!(
        "{STREAM}codata Job where\n  Run : Job -> Int ! Div\n\n\
         app : (a -> b) -> a -> b\napp f x = f x\n\n\
         @terminating\nnats : Int -> Stream Int\n(nats n).Head = n\n(nats n).Tail = nats (n + 1)\n\n\
         slow : Job\nslow = cocase\n  Run -> 3\n\n\
         local : Int -> Int\nlocal k = s.Tail.Head + s.Head\n  where\n    s : Stream Int\n    s.Head = k\n    s.Tail = nats 10\n\n\
         run : () -> Int ! Div\nrun u = app Stream.Head (nats 4) + slow.Run + local 7\n\n\
         run ()\n"
    );
    assert_eq!(answer(&src), "24");
}
