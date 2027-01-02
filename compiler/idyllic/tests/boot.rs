//! The compiler written in Idyll, `IdyllBoot/`, checked against this one, pass by
//! pass (the harness is `support/differential.rs`): each pass of `IdyllBoot/`
//! writes what it made as text, a dump after a line `== <file>`, and the same pass here
//! is written the same way, over every program of the corpora and
//! `IdyllBoot/`'s own sources.
//!
//! `IdyllBoot/` is built once a run, as native code, as the driver builds a
//! package (`idyll build --release`), with what it depends on (Lingua and
//! the packages it depends on, `IdyllBoot/vendor/`); Silo builds it (see
//! `idyllic::runtime`), and with no `silo` the tests say so and pass, except
//! on CI (`CI` set), where they fail. `IDYLL_BOOT_SKIP` says not to try, and
//! `IDYLL_BOOT_BUILT` names one built already: CI builds it in one job for
//! the several that run these tests ([`boot_is_built_as_the_driver_builds_it`]).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

#[path = "support/tutorial_examples.rs"]
#[allow(dead_code)]
mod tutorial_examples;

#[path = "support/differential.rs"]
#[allow(dead_code)]
mod harness;
use harness::*;

#[path = "support/driver.rs"]
#[allow(dead_code)]
mod driver;

/// `IdyllBoot/`, built natively as the driver builds it ([`build_boot`]),
/// once: its executable, or why there is none.
fn boot() -> Result<PathBuf, String> {
    static BUILT: OnceLock<Result<PathBuf, String>> = OnceLock::new();
    BUILT
        .get_or_init(|| {
            if std::env::var_os("IDYLL_BOOT_SKIP").is_some() {
                return Err("no runtime wanted here (IDYLL_BOOT_SKIP): IdyllBoot/ was not built".to_string());
            }
            if let Some(built) = std::env::var_os("IDYLL_BOOT_BUILT") {
                let exe = PathBuf::from(built);
                return if exe.is_file() { Ok(exe) } else { Err(format!("no IdyllBoot at {} (IDYLL_BOOT_BUILT)", exe.display())) };
            }
            Command::new(idyllic::runtime::executable(idyllic::runtime::Runtime::Silo))
                .arg("--version")
                .output()
                .map_err(|e| format!("no runtime to build IdyllBoot/ with: no `silo` ({e})"))?;
            let target = repo().join("IdyllBoot/target");
            std::fs::create_dir_all(&target).map_err(|e| format!("no {} for IdyllBoot/ ({e})", target.display()))?;
            let exe = target.join(format!("IdyllBoot{}", std::env::consts::EXE_SUFFIX));
            build_boot(&exe)?;
            Ok(exe)
        })
        .clone()
}

/// Build `IdyllBoot/` into `exe` as `idyll build --release IdyllBoot` does:
/// the package graph found from its manifest, so that its `[dependencies]`
/// (path dependencies on `IdyllBoot/vendor/`) are compiled, their macros
/// and derives run, before it; the program lowered to Cut unmarked; and
/// that built by Silo (`idyll::native`, whose directory is `silo/` beside
/// `exe`). What was compiled is kept in the driver's incremental cache, under
/// `IdyllBoot/target/`, for the next build to read back.
fn build_boot(exe: &Path) -> Result<(), String> {
    let dir = repo().join("IdyllBoot");
    let opts = idyllic::pipeline::Options { debug: false, style: idyllic_diagnostics::OutputStyle::PLAIN, live: false };
    let (entry, config) = driver::build_config(&format!("entry {}\nrelease\n", dir.display()));
    let out = idyll::pipeline::build(&entry, config, &opts);
    if let Some(d) = &out.problem {
        return Err(format!("IdyllBoot/ did not build: {} ({})", d.msg, d.filename));
    }
    if out.reported.iter().any(|r| r.errors() > 0) {
        let said: String = out.reported.iter().map(|r| idyllic_diagnostics::render_map(&r.diagnostics, &r.sources, opts.style)).collect();
        return Err(format!("IdyllBoot/ did not build:\n{said}"));
    }
    let linked = idyllic::pipeline::lower_compiled(&out.packages(), &opts, false);
    let cut = idyll::native::cut(&linked).map_err(|why| format!("IdyllBoot/ did not build: {why}"))?;
    idyll::native::compile(cut, &dir, exe, None).map_err(|why| format!("IdyllBoot/ did not build: {why}"))
}

/// What `scripts/boot-tests.sh build` runs, for CI's jobs that run these
/// tests to be given (`IDYLL_BOOT_BUILT`): `IdyllBoot/` built, as [`boot`]
/// builds it, into `IdyllBoot/target/`.
#[test]
#[ignore = "builds IdyllBoot/ for scripts/boot-tests.sh"]
fn boot_is_built_as_the_driver_builds_it() {
    if let Err(why) = boot() {
        panic!("{why}");
    }
}

/// The harness's `@cfg` configuration (`harness_cfg`), as IdyllBoot/ is told
/// it: `--cfg` and its key, after the pass.
fn cfg_key() -> &'static str {
    static KEY: OnceLock<String> = OnceLock::new();
    KEY.get_or_init(|| harness_cfg().key())
}

/// Every program of the corpora, and `IdyllBoot/`'s own sources (not the
/// packages of `IdyllBoot/vendor/`, which [`idl_files`] leaves out: Lingua is
/// held by [`boot_builds_with_lingua_as_the_driver_does`]); none if they are
/// to be compared with nothing (`IDYLL_BOOT_SKIP`).
fn programs() -> Vec<(String, String)> {
    if std::env::var_os("IDYLL_BOOT_SKIP").is_some() {
        return Vec::new();
    }
    let mut out = corpus();
    let repo = repo();
    let mut files = Vec::new();
    idl_files(&repo.join("IdyllBoot"), &mut files);
    // (but `StdSources.idl`, which is Std's sources and the prelude read in
    // with `includeStr`, by paths from IdyllBoot/src: read anywhere else, as each
    // side reads a program, they are other files or none)
    files.retain(|f| !f.ends_with("StdSources.idl"));
    files.sort();
    for f in files {
        let name = f.strip_prefix(&repo).unwrap_or(&f).to_string_lossy().replace(['/', '\\'], "-");
        let text = std::fs::read_to_string(&f).expect("a source file").replace("\r\n", "\n");
        out.push((name.trim_end_matches(".idl").to_string(), text));
    }
    out
}

/// The tokens, laid out; and each token's span and kind, before the layout,
/// which the tokens' text alone does not show.
#[test]
fn boot_lexes_and_lays_out_as_this_compiler_does() {
    lexes_as_this_compiler_does(&programs());
}

/// The lexical passes: the tokens laid out, and their kinds not.
const LEXICAL_PASSES: &[&str] = &["tokens", "kinds"];

/// [`agree_on`] for each of the lexical passes.
fn lexes_as_this_compiler_does(programs: &[(String, String)]) {
    for pass in LEXICAL_PASSES {
        let ours = if *pass == "kinds" { kinds } else { tokens };
        agree_on(boot(), &[pass], &[], programs, ours, |d| d.to_string());
    }
}

/// What the corpus has few of or none: the corners of the lexical grammar,
/// where logos's longest match and priorities decide, and the strings with
/// holes the Rust lexer reads by hand.
const LEXICAL_CORNERS: &[&str] = &[
    // keywords, and names that start with them
    "let letter in inside of off where whereas _ _x x_ inf infinity Type Types",
    // qualified names, and what stops one
    "Nat.Z Std.List.map A.B.c A.b.C A. A.1 Type.x M._ p.x",
    // operators, punctuation and comments
    "-> ->> :: : . .. <- <-- => =>> | || @ @@ ! !! \\ \\\\ ~ ^ ?x ?X ?? ?",
    "a --> b\nc -- d\n|-- e\n--\n---- f\ng :-- h",
    // numbers
    "0 00 007 0b101 0b2 0o17 0o8 0x1F 0xg 1.5 1. .5 0..1 1.5.3 12abc",
    // strings and characters, closed and not
    "\"a\" \"a\\\"b\" \"a\\\\\" \"open\n'c' '\\n' 'ab' '' ' '\\\n'é' \"é\" 'é",
    "\"a\\\nb\"",
    // strings with holes
    "\"a ${x} b ${f \"y\" 'c'} c\" \"${}\" \"${ }\" \"${x\" \"a ${ {x} } b\" \"${xs'}\"",
    "\"never ${closed\nx = 1",
    "\"\\${not a hole}\" \"$ {x}\" \"${\"${x}\"}\"",
    // backticks, closed and not
    "a `div` b `M.f` `M.` `x y` ` `1",
    // characters no token starts with, and spaces of every kind
    "x ¬ y ∞ → z\x0cw\x05v\x0bu\r\nt\rs",
    // escapes with digits, in strings, characters and holes, and an
    // escape's digits read only as far as it takes them
    "\"\\u{1F600}abc \\U0001F600x \\u00e9a \\x41B\" '\\x41' '\\u{7d}' '\\U0001F600' '\\u12' '\\u00e9 x\n\"a${f '\\u{7d}'}b\"",
    // `of` and `handle` where they are names, and where they are keywords
    "of = 1\nf of = case of of\n  of -> of\ng = case r.of of\n  A -> M.of\nh = case f (of x) of { y -> y }",
    "handle = 1\nf handle = handle\ng = handle x with\n  handle k -> handle k\nh = (handle 1, handle (handle 2) with\n  op k -> k)\ni = handle handle 1 + handle with { op k -> k }\nj = handle\n  handle\nk = \\handle -> handle . handle",
    // layout around all of it
    "f = let x = 1\n        y = 2\n  in x\ng = case x of\n  A -> (case y of\n    B -> 1)\n  C -> #[1;\n 2]\nh = { a = 1 }\n",
    "data V where\nx = 1\nf = let { a = 1 }\n in a\ng = do\n  }\n",
    "f x = let\n",
    "where",
    "",
    // views (docs/VIEWS.md): an equation's `with`, its scrutinee to the end of the line and its block from the next; spelt out, braced, at the end, nested
    "f n with g n\n  ... | True = 1\n  ... | False = 2",
    "half n with parity n\n  half .(double k) | Even k = k\n  ... | Odd k = k",
    "f n with g n { ... | True = 1; ... | False = 2 }",
    "f n with g n",
    // and where a `with` is not an equation's: in brackets, after `->`, after a `handle` (counted till the margin)
    "x = (f with y)",
    "f = \\x -> x with",
    "g = handle\n  e\n  with\n    return v -> v",
    "handle = 1\nf n with g n\n  ... | True = 1",
    "f a b with p a\n  f a b | True with q b\n    f a b | True | True = 1\n    ... | False = 2\n  ... | False = 3",
    // a keyword on the scrutinee's line opens nothing; handlers' `with`s beside an equation's; a `with` at the end of a line
    "f n with case n of\n  ... | x = 1\ng n with let y = n in y\n  ... | 0 = 1\n  ... | _ = 2",
    "x = handle ask () + 1 with\n  return v -> v\ny = handle\n      ask ()\n    with\n      return v -> v\nz = [f n with g]\nw = f n with g n\n  ... | True = 1",
    "f n with\n  g n\n  ... | True = 1",
    "effect Ask where\n  ask : () -> Int\n\nx : Int\nx = handle ask () + 1 with\n  return v -> v\n  ask u k -> k 41\n\ny : Int\ny = handle\n      ask ()\n    with\n      return v -> v\n      ask u k -> k 1\n\nz = x",
    // where two patterns match the same text (logos's priorities, Scythe's
    // order): keywords and names, `Type`, `_`, `inf` and `∞`
    "_ __ _' Type Type' TypeX inf inf' ∞∞ mod modules use used data data' let lets in into where effect effects handle handler with without case cases and andy or order of off if iff then thence else elsewhere",
    // punctuation and operators, `:`-headed operators, comments and operators
    "! !! \\ \\\\ : :: :- := :. . .. ... = == <- <-- <-> -> --> => =>> | || @ @@ ?a ?? ?_ ?A ?1 :--x\n--\n:--\n-- x\n-\n---\n|--|",
    // numbers that stop short
    "0 0b 0b1 0b12 0o 0o78 0x 0xFg 0. 0.0 00.5 1e5 9.9.9 0_1 1__",
    // characters no pattern starts with, of one to four bytes, and the
    // control characters: each an error of one character
    "a \u{1} b \u{7f} c é d → e ∀ f ✓ g 😀 h ∞→ i \u{a0}",
    // errors that end where logos's machine stops, never in a character
    "'é' 'é '€' '€ '😀' '😀 '\\é' '\\😀 '\\ `é` `x→ `M.é ?é :é \"é \"→ \"a\\é\" `M.`é",
    // newlines of every kind together, and a byte order mark
    "\u{feff}a\x0c\x0cb\r\r\n\n\rc\r\n",
    // `codata` and `cocase`, keywords, and names that start with them or
    // hold them; refused (`CODATA_CORNERS` has programs that use them)
    "codata codatas codata' codata_ cocase cocases cocase' _cocase Codata Cocase co data co case M.codata M.Codata M.Cocase x.codata x.Cocase `codata` `M.cocase` ?codata ?cocase",
    // as names, refused; and `cocase` opening a block, as `of` does, laid
    // out, braced, empty, and in brackets
    "codata = 1\nf cocase = cocase\nrecord R = { codata : Int, cocase : Int }\nx = cocase\n  Head -> 1\n  Tail n -> x\ny = cocase { Head -> 2 }\nz = cocase\nw = (cocase\n  Head -> 3)\ncodata S where\n  Head : S -> Int\nv = s.Head",
];

/// `tests/codata.rs`'s tree, a Böhm–Berarducci encoding: a codata type of
/// destructors with arguments, one that binds a type, copattern equations,
/// `cocase`s and projections.
macro_rules! codata_tree {
    () => {
        "codata TreeVisitor (a : Type) where\n  VisitLeaf   : TreeVisitor a -> Int -> a\n  VisitBranch : TreeVisitor a -> a -> a -> a\n\ncodata Tree : Type 1 where\n  Walk : Tree -> {a : Type} -> TreeVisitor a -> a\n\nleaf : Int -> Tree\n(leaf x).Walk v = v.VisitLeaf x\n\nbranch : Tree -> Tree -> Tree\n(branch l r).Walk v = v.VisitBranch (l.Walk v) (r.Walk v)\n\nsumming : TreeVisitor Int\nsumming = cocase\n  VisitLeaf n -> n\n  VisitBranch a b -> a + b\n\nshowing : TreeVisitor String\nshowing = cocase\n  VisitLeaf n -> showInt n\n  VisitBranch a b -> \"(\" ++ a ++ \" \" ++ b ++ \")\"\n\ntree : Tree\ntree = branch (leaf 1) (branch (leaf 2) (leaf 3))\n\n"
    };
}

/// `tests/codata.rs`'s streams.
macro_rules! codata_stream {
    () => {
        "codata Stream (a : Type) where\n  Head : Stream a -> a\n  Tail : Stream a -> Stream a\n\n"
    };
}

/// Codata (docs/CODATA.md), `tests/codata.rs`'s programs and the corners of
/// their syntax: parsed, renamed, put in order and checked
/// (docs/CODATA-PORT.md).
const CODATA_CORNERS: &[&str] = &[
    concat!(codata_tree!(), "tree.Walk summing\n"),
    concat!(codata_tree!(), "Tree.Walk tree summing\n"),
    concat!(codata_tree!(), "tree.Walk {Int} summing\n"),
    "codata Fold where\n  Run : Fold -> {a : Type} -> a -> a\n\nfolds : List Fold\nfolds = Nil\n\n1\n",
    concat!(
        codata_stream!(),
        "@terminating\nnats : Int -> Stream Int\n(nats n).Head = n\n(nats n).Tail = nats (n + 1)\n\n@terminating\nones : Stream Int\nones = cocase\n  Head -> 1\n  Tail -> ones\n\ndata N = Z | S N\n\ntakeS : N -> Stream a -> List a\ntakeS N.Z s = Nil\ntakeS (N.S k) s = s.Head :: takeS k s.Tail\n\n(takeS (N.S (N.S (N.S (N.S N.Z)))) (nats 3), takeS (N.S (N.S N.Z)) ones)\n"
    ),
    "codata Lazy (a : Type) where\n  Head : Lazy a -> a\n  Tail : Lazy a -> Lazy a ! Div\n\nfrom : Int -> Lazy Int\nfrom n = cocase\n  Head -> n\n  Tail -> from (n + 1)\n\nones : Lazy Int\nones.Head = 1\nones.Tail = ones\n\n((from 5).Tail.Tail.Head + ones.Tail.Head)\n",
    concat!(
        codata_stream!(),
        "nats : Int -> Stream Int\n(nats n).Head = n\n(nats n).Tail = nats (n + 1)\n\nevens : Int -> Stream Int\n(evens n).Head = n\n(evens n).Tail.Head = n + 2\n(evens n).Tail.Tail = evens (n + 4)\n\nsmap : (a -> b) -> Stream a -> Stream b\n(smap f s).Head = f s.Head\n(smap f s).Tail = smap f s.Tail\n\ncodata Rose where\n  Label : Rose -> Int\n  Kids : Rose -> List Rose\n\nrose : Int -> Rose\n(rose n).Label = n\n(rose n).Kids = rose (n * 2) :: rose (n * 2 + 1) :: Nil\n\n(evens 0).Tail.Tail.Tail.Head\n"
    ),
    concat!(
        codata_stream!(),
        "data N = Z | S N\n\nuse N.*\n\nzigzag : N -> Stream Int\n(zigzag Z).Head = 0\n(zigzag (S n)).Head = 1\n(zigzag Z).Tail = zigzag (S Z)\n(zigzag (S n)).Tail = zigzag n\n\nlocal : Int -> Int\nlocal k = (go k).Tail.Tail.Head\n  where\n    go : Int -> Stream Int\n    (go j).Head = j\n    (go j).Tail = go (j + k)\n\n(zigzag (S Z)).Tail.Head + local 5\n"
    ),
    concat!(codata_stream!(), "bad : Stream Int\nbad.Head = bad.Head\nbad.Tail = bad\n\n1\n"),
    "data Void\n\ncodata Box where\n  Unbox : Box -> Void\n\ndata Wrap = W Box\n\nunwrap : Wrap -> Box\nunwrap (Wrap.W b) = b\n\nw : Wrap\nw = Wrap.W (cocase { Unbox -> (unwrap w).Unbox })\n\nproof : Void\nproof = (unwrap w).Unbox\n\n1\n",
    "codata Choice where\n  Left : Choice -> () -> Int\n  Right : Choice -> () -> Int\n\npick : (x : [1] Int) -> Choice\npick x = cocase\n  Left u -> x\n  Right u -> x + 1\n\n(pick 3).Right ()\n",
    // a destructor missing, given twice, of no codata type; of what is not codata
    concat!(codata_stream!(), "bad : Stream Int\nbad = cocase\n  Head -> 1\n\n1\n"),
    concat!(codata_stream!(), "@terminating\nbad : Stream Int\nbad = cocase\n  Head -> 1\n  Head -> 2\n  Tail -> bad\n\n1\n"),
    concat!(codata_stream!(), "@terminating\nbad : Stream Int\nbad = cocase\n  Head -> 1\n  Tail -> bad\n  Size -> 3\n\n1\n"),
    concat!(codata_stream!(), "f : Int -> Stream Int\n(f n).Head = n\n(f 0).Tail = f 1\n\n1\n"),
    "n : Int\nn = cocase\n  Head -> 1\n\n1\n",
    // no destructors: braced and laid out, empty or not there
    "codata Top where\n\ntop : Top\ntop = cocase {}\n\nf : Int -> Top\nf n = cocase {}\n\ng : Int -> Top\ng n = cocase\n\n1\n",
    "codata Neg where\n  Ap : Neg -> Neg -> Int\n\n1\n",
    "data Nat2 = Z | S Nat2\n\nuse Nat2.*\n\ndata Vec : Nat2 -> Type where\n  VNil : Vec Z\n  VCons : Int -> Vec n -> Vec (S n)\n\ncodata Sigma (a : Type) (b : a -> Type) where\n  Fst : Sigma a b -> a\n  Snd : (s : Sigma a b) -> b s.Fst\n\none : Sigma Nat2 Vec\none = cocase\n  Fst -> S Z\n  Snd -> Vec.VCons 7 Vec.VNil\n\ncase one.Snd of\n  Vec.VCons x _ -> x\n",
    concat!(
        "data Eq (a : Type) (x : a) : a -> Type where\n  Refl : Eq a x x\n\n",
        codata_stream!(),
        "eta : (s : Stream Int) -> Eq (Stream Int) (cocase { Head -> s.Head; Tail -> s.Tail }) s\neta s = Eq.Refl\n\n1\n"
    ),
    // nested and chained copatterns, and one of no arguments, in parentheses or not
    concat!(
        codata_stream!(),
        "@terminating\nevens : Int -> Stream Int\n(evens n).Head = n\n(evens n).Tail.Head = n + 2\n(evens n).Tail.Tail = evens (n + 4)\n\ncodata P where\n  Fst : P -> Int\n  Snd : P -> Int\n\ncodata Fn where\n  At : Fn -> Int -> P\n\nf : Fn\n((f).At n).Fst = n\n(f.At n).Snd = n * 10\n\n((evens 0).Tail.Tail.Tail.Head, (f.At 3).Fst + (f.At 4).Snd)\n"
    ),
    concat!(
        codata_stream!(),
        "codata Job where\n  Run : Job -> Int ! Div\n\napp : (a -> b) -> a -> b\napp f x = f x\n\n@terminating\nnats : Int -> Stream Int\n(nats n).Head = n\n(nats n).Tail = nats (n + 1)\n\nslow : Job\nslow = cocase\n  Run -> 3\n\nlocal : Int -> Int\nlocal k = s.Tail.Head + s.Head\n  where\n    s : Stream Int\n    s.Head = k\n    s.Tail = nats 10\n\nrun : () -> Int ! Div\nrun u = app Stream.Head (nats 4) + slow.Run + local 7\n\nrun ()\n"
    ),
    // a destructor's own grade, kept; one that starts with an implicit
    // argument; a copattern's guards and `where`, and its parameters annotated
    concat!(
        codata_stream!(),
        "codata G where\n  Own : (g : [1] G) -> Int\n  Imp : {b : Type} -> G -> b -> b\n  Both : (g : G) -> (n : Int) -> Int\n\nf : Int -> Stream Int\n(f n).Head | n > 0 = n\n            | otherwise = 0\n(f n).Tail = g n\n  where\n    g m = f (m + 1)\n\nh : Int -> Stream Int\n(h (n : Int)).Head = n\n(h n).Tail = h n\n\n1\n"
    ),
    // a `cocase`'s alternatives with patterns, guards, qualified names, `impossible`-less
    concat!(
        codata_stream!(),
        "codata F where\n  Ap : F -> Int -> Int\n  Both : F -> (Int, Int) -> Int\n\nf : F\nf = cocase\n  Ap 0 -> 1\n  Ap n | n > 3 -> 2\n       | otherwise -> 3\n  F.Both (a, b) -> a + b\n\ns : Stream Int\ns = cocase { Stream.Head -> 1; Stream.Tail -> s; }\n\nt : Stream Int\nt = (cocase\n  Head -> 2\n  Tail -> t)\n\n1\n"
    ),
    // projections of upper-case names after a name, a parenthesis, a
    // record's field, and another projection
    concat!(codata_stream!(), "record R = { s : Stream Int }\n\nf : R -> Int\nf r = r.s.Tail.Head + (r.s).Head + r.s.Tail.Tail.Head\n\n1\n"),
    // what a codata type is not: constructors; a lower-case destructor in a
    // copattern; one with a space before its `.`; one of an operator
    "codata S = A | B\n\n1\n",
    "codata S where\n  Head : S -> Int\n  Tail : S -> S\n\nmk : S\nmk = cocase\n  Head -> 1\n  Tail -> mk\n\ncodata T = C Int\n",
    concat!(codata_stream!(), "f : Int -> Stream Int\n(f n).head = n\n\n1\n"),
    concat!(codata_stream!(), "f : Stream Int\nf .Head = 1\nf .Tail = f\n\n1\n"),
    concat!(codata_stream!(), "(<+>) : Stream Int\n(<+>).Head = 1\n(<+>).Tail = (<+>)\n\n1\n"),
    concat!(codata_stream!(), "(f n m).Head = n\n\n1\n"),
    // a destructor of a codata type in a module, by its path; and one no type has
    concat!("module M where\n  @pub\n  ", "codata Stream (a : Type) where\n    Head : Stream a -> a\n    Tail : Stream a -> Stream a\n\nuse M (Stream)\n\nones : Stream Int\nones = cocase\n  Stream.Head -> 1\n  Stream.Tail -> ones\n\nx = ones.Head\n"),
    concat!(codata_stream!(), "x : Stream Int -> Int\nx s = s.Nope\n\ny : Stream Int\ny = cocase\n  Nope -> 1\n"),
    // a record is no codata type, and a codata type no record
    concat!(codata_stream!(), "record R = { s : Int }\n\nr : R\nr = cocase\n  S -> 1\n\nt : Stream Int\nt = Stream { Head = 1, Tail = t }\n"),
];

/// What the corpus has few of: the ways a program is refused (attributes
/// where they do not go, or twice; separators; numbers out of range;
/// desugarings that do not fit), and forms it reads once or twice.
const PARSE_CORNERS: &[&str] = &[
    "@native\ndata T = A",
    "@seq(nil = N, cons = C)\nf : Int",
    "@pub(pkg)\nuse M",
    "@pub\nuse M (a, (+), (::), T)",
    "@pub\n@pub\nf : Int",
    "@terminating\nf x = x",
    "@terminating\n1 + 1",
    "@linear\nf : Int\n@linear\ng : Int",
    "@test\nf : () -> ()\n@hint\ng : Int\n@export(c_f)\nh : Int -> Int\n@extract\nk : Int -> Int",
    "@export\n@extract\nk : Int -> Int",
    "1 + 1\nf x = x",
    "module M where\n  f = 1\n  2",
    "@pub\nmodule M where\n  f = 1",
    "module M where { f = 1; g = 2 }\nx = M.f",
    "use M.* as N",
    "use M.* (a)",
    "use A.B.C as D (e, F)",
    "x = (1, 2 +)",
    "x = #[1, 2; 3]",
    "x = #[1;; 2]",
    "x = #[;]\ny = #[1;]\nz = #[,]\nw = #[]",
    "f #[a; b] = a",
    "x = 9223372036854775807\ny = 9223372036854775808",
    "x = 0x7FFFFFFFFFFFFFFF\ny = 0xFFFFFFFFFFFFFFFF",
    "infixl 10 <+>",
    "infixl 6 <+>, (<->), `plus`\nx = a <+> b <-> c `plus` d",
    "infixl 6 +",
    "infixr 6 <+>\ninfixl 6 <->\nx = a <+> b <-> c",
    "x = a == b == c",
    "x = a :: b ++ c :: d",
    "x = { p | y }\nz = { p | y, w = 2 }",
    "trait C a where\n  m : a -> Int\n  n x = 1",
    "trait C (f : Type -> Type) => D a where\n  Elem : Type\n  get : a -> Elem\n  def : Int\n  def = 1",
    // several traits, a list or a chain; one in parentheses; a list in a list; a trait of a tuple; a tuple before `->`; a comma at the end
    "f : (C a, D b) => a\ng : {a : Type} -> C a => (D a, E a, F a) => a ! Div\nh : (C a) => a\ni : ((C a, D a), (E a, F a)) => a\nj : (C (a, b), D a) => a\nk : (C a, D a) -> a\nl : ((C a, D a) => a) -> a",
    "trait (C a, D a) => E a where\n  m : a\ninstance (C a, D b) => E (a, b) where\n  m = 1\ninstance named : (C a, D b) => E (a, b) where\n  m = 1",
    "f : (C a, D a,) => a",
    "trait 3 where\n  m : Int",
    "instance C Int where\n  m : Int",
    "instance C Int where\n  m x = 1\n  m x y = 2",
    "instance loud : C Int where\n  m = 1",
    "instance C a => C (List a) where\n  m (x :: xs) = 1\n  m Nil = 0\n  n | True = 1",
    "instance 3 where\n  m = 1",
    "@derive(Display, Debug, PartialEq, PartialOrd)\ndata T a (b : Nat) = A | B a Int | C (T a b)",
    "@derive(Show)\ndata T = A",
    "@derive(Display)\ndata T where\n  A : T",
    "@derive(Display)\nf : Int",
    // a derive has its own name, and one with a path is another package's
    "@pub\n@derive_macro(Lexer)\nf : Int\nf = 1\n@derive(Kit.Lexer, Debug)\ndata T = @token(\"+\") A",
    "@derive_macro(Lexer)\ndata T = A",
    "@derive_macro(Debug)\nf : Int\nf = 1",
    "@derive_macro(Lexer)\n@derive_macro(Parser)\nf : Int\nf = 1",
    "@derive_macro(lexer)\nf : Int\nf = 1",
    // one that names no derive is another attribute, for a derive to read;
    // a derive's name, not a path, and one of them
    "@derive_macro\n@derive(Lexer)\ndata T = A",
    "@derive_macro()\nf : Int",
    "@derive_macro(Kit.Lexer)\nf : Int",
    "@derive_macro(Lexer, Parser)\nf : Int",
    "@derive_macro(Lexer)\n@native\nf : Int",
    "@derive_macro(Lexer)\nmodule M where\n  x = 1",
    "@derive_macro(Lexer)\nF : Int",
    "@derive(Std.Kit.Lexer, Kit.Parser)\ndata T = @token(\"+\") A",
    "@derive(Kit.Debug)\ndata T = @token(\"+\") A",
    "@derive()\ndata T = A",
    "@derive(Kit.lexer)\ndata T = A",
    // `@allow`, the linter's, which the compiler reads past on any item,
    // given one or more strings; any other it does not read is refused, but
    // for a derive to read on a data type, and `@allow` on a constructor is
    "@allow(\"ctor-prefix\")\ndata T = TA | TB\n@allow(\"guards\", \"let-chain\")\nf : Int -> Int\nf x = x\n@allow(\"pipe\")\ng x = x\n@pub\n@allow(\"unused-binder\")\n@terminating\nh : Int\nh = 1",
    "@allow(\"x\")\nrecord R = { a : Int }\n@allow(\"x\")\nmodule M where\n  @allow(\"y\")\n  x = 1",
    "@derive(Kit.Show)\n@allow(\"ctor-prefix\")\ndata T = @token(\"+\") A",
    "@allow(\"ctor-prefix\")\n@derive(Debug)\ndata T = A",
    "@allow\nf : Int",
    "@allow()\ndata T = A",
    "@allow(1)\nf : Int",
    "@allow(\"guards\", True)\nf : Int",
    "@allow(guards)\nf : Int",
    "@allow(\"guards\")\n@allow(\"pipe\")\nf : Int",
    "data T = @allow(\"x\") A",
    "@lint(\"guards\")\nf : Int",
    // a parameter no field mentions wants nothing; a record is derived by
    // its constructor, after its projections, and a trait is not
    "@derive(Display, PartialEq)\ndata Proxy a = Proxy | Tagged Int\n@derive(PartialEq)\ndata Pi a = Pi ((a : Type) -> a) | Arrow ((x : Int) -> a)\n@derive(PartialEq)\ndata L a = L (\\(a : Type) -> a)",
    "@pub\n@derive(Debug, PartialEq, PartialOrd)\nrecord P a b = { x : a, y : Int, z : List a }\n@derive(PartialEq)\nrecord E = {}",
    "@derive(PartialEq)\ntrait C (a : Type) where\n  m : a -> Int",
    "effect St s (t : Type) = {State s, Div | e}\neffect E where\n  @many op : Int -> Int\n  other : () -> ()",
    "f x = let [y] = x in y\ng = let { [y] = x } in y",
    "f = \\{a} @{b} x [y] () (z w : [1] Int) (v : (s, r) a) _ -> x",
    "f : {a : Type} -> {auto d : Show a} -> (x y : [] a) -> (z : (f y) a) -> Int ! {Log, Div | e}",
    "f x@(Just y) {z} @{w} .(g h) .k [u] #[a, b] (p, q) P { x, y = Nil } = 1",
    "f Nil impossible\ng x : Int impossible\nh = case x of\n  Nil impossible\n  x impossible",
    "x = handle e with\n  return y -> y\n  op a k -> k a",
    "x = \"a ${y :?} b ${z} c ${w:?}\"",
    "x = p.a.b (f x).c {Int} @{d}",
    "Matrix : Nat -> Type\nMatrix n = Vec n Int\n_ = writeLine \"a\"",
    "Z + m = m\nS n + m = S (n + m)\na `plus` b = 1\na `M.plus` b = 1",
    "f x | x > 0 = 1\n    | otherwise = 0\n  where y = 1\n        z = 2",
    // guards with a `where`: an `if` chain inside it when the last guard is
    // `True`, and each guard inside it when the guards may all fail
    "f x | x > m = 1\n    | x < m = 2\n    | True = 0\n  where m = 3\ng x | x > m = 1\n    | x < m = 2\n  where m = 3\ng x = 0",
    // a last `| otherwise` with a `where` stays, as the guard over the
    // chain, unless the `where` binds `otherwise` (by a definition or in a
    // pattern, not by a signature alone, nor inside a function it defines),
    // when each guard is inside the `where`; a parameter called `otherwise`
    // is still tested
    "pick otherwise n\n  | n < 0 = m\n  | otherwise = n\n  where m = 0\npick _ n = 7",
    "pick n\n  | n < 0 = 0\n  | otherwise = n\n  where otherwise = n > 5\npick n = 7",
    "f n\n  | n < y = 0\n  | otherwise = n\n  where (otherwise, y) = (n > 5, 3)\ng n\n  | n < y = 0\n  | otherwise = n\n  where all@(otherwise, y) = (n > 5, 3)",
    "f n\n  | otherwise = 1\n  | n < y = 2\n  where otherwise = n > 5\n        (y, z) = (3, 4)\ng n\n  | otherwise = 1\n  | n < y = 2\n  where (y, z) = (3, 4)",
    "f n\n  | n < 0 = 0\n  | True = n\n  where otherwise = False\ng n\n  | n < 0 = 0\n  | otherwise = n\n  where otherwise : Bool",
    "f n\n  | n < 0 = 0\n  | otherwise = n\n  where g otherwise = otherwise\n        h = let otherwise = False in otherwise",
    "x = [] \ny = [1..2]\nz = (+)\nw = (:: xs)\nv = (`div` 2)\nu = (a `div`)",
    "x : Int = 1",
    "f x",
    "data T = A | B Int String | (:+:) T T\ndata V : Type -> Type where\n  N : V a\n  (:>) : a -> V a -> V a",
    "record P a = { x : a, y : Type, z : x }\nrecord Q = { }",
    "@seq(nil = Nil, cons = (::))\ndata L a = Nil | (::) a (L a)",
    "data W = W (Int, Bool) | V () Int | U (a, (b, c), List d) (e)",
    // a qualified name is a field, alone and in a tuple's type
    "data T = C M.Loc | D (String, M.Loc) M.Loc Int | E M.f (M.Loc)",
    "record P = { p : (Int, Bool), q : () }\ndata G where\n  G : (Int, Bool) -> () -> G",
    // negative numbers: a `-` right before a number, and not right after an
    // operand, is its sign
    "x = -1\ny = f -1\nz = a-1\nw = a - 1\nv = (-1)\nu = (- 1)\nt = #[1, -2]\ns = x - -1\nr = 1 .. -1\nq = 1..-1",
    "x = -0x10\ny = -0.0\nz = -1.5\nw = -9223372036854775808\nv = -0b101",
    "x = -9223372036854775809",
    "f -1 = 0\nf n = case n of\n  -2 -> 1\n  _ -> -3",
    "x = (a)-1\ny = f(-1)\nz = [-1]\nw = g {-1}\nv = \"s\"-1\nt = 1-1\ns = 1.0-1\nq = p.x-1\no = if c then-1 else -2",
    "x = let\n  y = 1\n-1",
    // patterns bound by `let`, `where` and lambdas
    "x = let (a, b) = p in a\ny = let ((a, b), c) = p in c\nz = let\n  q = 1\n  (a, _) : (Int, Int) = p\n  r = a\nin r",
    "f = \\(a, b) -> a\ng = \\(x, _) y -> y\nh = \\{t} (a, b) -> a\nk = \\Point { x, y } (Just z) -> x\nm = \\(x : Int) (y) () -> x",
    "f p = a where\n  (a, b) = p\n  c = 1\ng x | x > 0 = a\n    | True = b\n  where (a, b) = x",
    "x = let Point { x = a } = p in a\ny = let (Just z) = m in z\nz = let { (a, b) = p; c = a } in c\nw = let (+) a b = a in 1 + 2",
    "x =\n  let (a, b) = p\n      c = b\n  in a",
    "y = let (a, b) = 1 = 2 in a",
    "x = \"\\u00e9a\\U0001F600b\\u{1F600}c\\x41d\\u{0}\"\ny = '\\u{7d}'\nz = '\\x41'\nw = \"${'\\u{7b}'}\"",
    "x = \"\\u12\"",
    "x = \"\\u{}\"",
    "x = '\\u{110000}'",
    "x = \"\\u{1234567}\"",
    "x = \"\\U1F600\"",
    "x = \"\\u{12\"",
    "of : Int -> Int\nof x = case of x of\n  of -> handle of\nhandle : Int -> Int\nhandle x = handle x\ny = handle (handle 1) with\n  handle a k -> k a\n  return v -> v\nrecord R = { of : Int, handle : Int }",
    // a row given to a type: of one effect (an implicit argument to the
    // parser), of several, with a tail, empty; and a tuple in an effect
    "a : Box {Fs}\nb : Box {Fs, Console}\nc : Box {Log | e}\nd : T {} Int\ne : Box {Fs} {Console | r}\nf : () -> Int ! St (String, Int)\ng : () -> Int ! {St (Int, Bool), W ()}",
    // views: guards and `where` under a `with`; `impossible` after the last pattern; a guard after `| p`
    "g a b with a\n  ... | True\n    | b = 0\n    | otherwise = 1\n    where c = 2\n  ... | False = 2",
    "f n with g n\n  ... | False impossible\n  ... | x impossible\n  ... | Even k impossible\n  ... | M.x impossible",
    "f n with g n\n  ... | True impossible\n  ... | Just impossible\n  ... | (x :: impossible)\n  ... | _x impossible",
    "f n b with g n\n  ... | False | x = 3",
    // `with`s nested four deep, and five (refused); spelt out at each depth, a guard after the patterns
    "f a with p a\n  ... | A with p a\n    ... | B with p a\n      ... | C with p a\n        ... | D = 1",
    "f a with p a\n  ... | A with p a\n    ... | B with p a\n      ... | C with p a\n        ... | D with p a\n          ... | E = 1",
    "f a with p a\n  f a | A with p a\n    f a | A | B with p a\n      f a | A | B | C with p a\n        f a | A | B | C | D = 1\n        f a | A | B | C | E | x = 2",
    // an equation under a `with` naming another function
    "f : Nat -> Int\nf n with isZero n\n  g n | True = 0\n  ... | False = 1",
    "f n with p n\n  ... | True with q n\n    g n | True | True = 0\n  ... | False = 1",
    // `@match_pattern`: on a signature, and not elsewhere, or twice
    "@match_pattern\ntwo : Nat\ntwo = S (S Z)",
    "@match_pattern\ndata T = T",
    "@match_pattern\n@match_pattern\nf : Int",
    "@match_pattern\nmodule M where\n  f = 1",
    "@match_pattern\nf x = x",
    "@match_pattern\nTwo : Nat\n@pub\n@match_pattern\n@hint\nthree : Nat",
    // a lower-case or qualified name applied to patterns, `M.two` alone, `x impossible` as an alternative
    "f (succ2 n) = 1\nf M.two = 2\nf (M.succ2 n) = 3\ng = case x of\n  succ2 two -> 1\n  h x -> 2\n  x impossible",
    "f (g x) = 1\nf (M.g x y) = 2\nh = case x of\n  x impossible\n  g y impossible\n  M.g impossible",
    "data Nat = Z | S Nat\nuse Nat.*\nh : Nat -> Int\nh n = case n of\n  Z -> 1\n  x impossible",
    "f : Int -> Int\nf x = x\nh = case 1 of\n  x impossible",
    "data Nat = Z | S Nat\nuse Nat.*\nf : Nat -> Int\nf n = case n of\n  g x -> 1\n  _ -> 2",
    // an operator's equation, a type on the equation, a clause with no right-hand side, patterns of every kind after `|`
    "a <+> b with g a\n  ... | True = 1\n  (<+>) a b | False = 2",
    "f n : Int with g n\n  ... | True = 1",
    "f n with g n\n  ... | True = 1\n  f n | False\n  ... | x",
    "f n with g n\n  f | True = 1",
    "f n with g n\n  ... | (Just x) = 1\n  ... | Just x :: rest = 2\n  ... | #[a, b] = 3\n  ... | {y} = 4",
    // a handler's clause's parameters annotated as a lambda's binders are;
    // and what is not one: a name alone in parentheses, a box, `()`, an
    // annotation with no type
    "x = handle e with\n  return (r : a) -> r\n  put (_ : [0] Int) k -> k ()\n  say (s t : String) (k : [0..1] _) -> k ()\n  tell (x : (1, 0) T) (y : [] Maybe a) k -> k x",
    "x = handle e with { return r -> r; op (x : [] Int) (k : _) -> k x }",
    "x = handle e with\n  op (x) k -> k ()",
    "x = handle e with\n  op [x] k -> k ()",
    "x = handle e with\n  op () k -> k ()",
    "x = handle e with\n  op (x : ) k -> k ()",
    "x = handle e with\n  op (x : [0]) k -> k ()",
    // attributes on a `where`'s and a `let`'s definitions (#349):
    // `@terminating` on a signature, in a `where`, in a `let` laid out, on
    // one line and in braces, a block split by a pattern bound (a `Let` each
    // side, each with its own), guards (the `where` in each), and a program
    // that is a `let` alone
    "fib : Int -> Int\nfib = loop 0 1\n  where\n    @terminating\n    loop : Int -> Int -> Int -> Int\n    loop a b i\n      | i == 0 = a\n      | otherwise = loop b (a + b) (i - 1)\n\nfib 10",
    "f : Int -> Int\nf n =\n  let @terminating\n      down : Int -> Int\n      down k = if k == 0 then 0 else down (k - 1)\n  in down n",
    "f n = let @terminating down : Int -> Int; down k = if k == 0 then 0 else down (k - 1) in down n",
    "f n = g n where { @terminating; g : Int -> Int; g k = k }",
    "f n =\n  let @terminating\n      a : Int -> Int\n      a k = k\n      (p, q) = (n, n)\n      @terminating\n      b : Int -> Int\n      b k = k\n      c : Int\n      c = 1\n  in a p + b q",
    "f n\n  | n > 0 = go n\n  | n < 0 = go 0\n  where\n    @terminating\n    go : Int -> Int\n    go k = k",
    "let @terminating\n    down : Int -> Int\n    down k = if k == 0 then 0 else down (k - 1)\nin down 3",
    // with `@cfg`s, and `@allow`, which leaves nothing in the tree
    "f n = g n\n  where\n    @cfg(unix)\n    @terminating\n    g : Int -> Int\n    g k = k",
    "f n = g n\n  where\n    @cfg(unix) @cfg(not(windows))\n    g : Int -> Int\n    g k = k",
    "f n = g n\n  where\n    @allow(\"guards\")\n    g : Int -> Int\n    g k = k",
    // and those it may not have: `@terminating` on an equation, twice; one
    // of a top-level declaration's, one Idyll does not know, `@allow` with
    // no strings; any on a pattern bound; and one on nothing
    "f n = g n\n  where\n    @terminating\n    g k = k",
    "f n = g n\n  where\n    @terminating\n    @terminating\n    g : Int -> Int\n    g k = k",
    "f n = g n\n  where\n    @pub\n    g : Int -> Int\n    g k = k",
    "f n = g n\n  where\n    @pub(pkg)\n    g : Int -> Int\n    g k = k",
    "f n = g n\n  where\n    @seq(nil = N, cons = C)\n    g : Int -> Int\n    g k = k",
    "f n = g n\n  where\n    @linear\n    g : Int -> Int\n    g k = k",
    "f n = g n\n  where\n    @derive(Debug)\n    g : Int -> Int\n    g k = k",
    "f n = g n\n  where\n    @native\n    g : Int -> Int\n    g k = k",
    "f n = g n\n  where\n    @test\n    g : Int -> Int\n    g k = k",
    "f n = g n\n  where\n    @export(c_g)\n    g : Int -> Int\n    g k = k",
    "f n = g n\n  where\n    @match_pattern\n    g : Int -> Int\n    g k = k",
    "f n = g n\n  where\n    @derive_macro(Lexer)\n    g : Int -> Int\n    g k = k",
    "f n = let @hint g : Int -> Int; g k = k in g n",
    "f n = let @extract g : Int -> Int; g k = k in g n",
    "f n = g n\n  where\n    @frobnicate\n    g : Int -> Int\n    g k = k",
    "f n = g n\n  where\n    @allow\n    g : Int -> Int\n    g k = k",
    "f n = g n\n  where\n    @allow(1)\n    g : Int -> Int\n    g k = k",
    "f n = g n\n  where\n    @allow(guards)\n    g : Int -> Int\n    g k = k",
    "f n = let @cfg(never_set) (a, b) = (n, n) in n",
    "f n = let @terminating (a, b) = (n, n) in a",
    "f n = g n\n  where\n    g : Int -> Int\n    g k = k\n    @terminating",
];

#[test]
fn boot_lexes_the_corners_as_this_compiler_does() {
    let programs: Vec<(String, String)> =
        LEXICAL_CORNERS.iter().enumerate().map(|(i, src)| (format!("corner-{i:02}"), src.to_string())).collect();
    lexes_as_this_compiler_does(&programs);
}

/// Programs nested deeper than the parser takes (`limits.rs`): by brackets,
/// by what nests without them, and by what only the program parsed nests
/// (an operator chain, an application's arguments, a sequence's elements);
/// each refused.
fn deep_corners() -> Vec<String> {
    let n = 24_500;
    let many = |s: &str, sep: &str| vec![s; n].join(sep);
    vec![
        format!("#[{}]", many("1", ", ")),
        format!("#[{};]", many("1", "; ")),
        many("1", "+"),
        format!("{}::Nil", many("1", "::")),
        format!("{}1{}", "if True then ".repeat(n), " else 2".repeat(n)),
        format!("f : Int -> Int\nf x = x\n\n{}1{}", "f (".repeat(n), ")".repeat(n)),
        format!("f x = x\n\nf{}", " 1".repeat(n)),
        format!("{}1{}", "#[".repeat(n), "]".repeat(n)),
        format!("\"{}\"", "${1}".repeat(n)),
        format!("{}1{}", "\"${".repeat(n), "}\"".repeat(n)),
        format!("{}1{}", "(".repeat(n), ")".repeat(n)),
        format!("{}x", "\\x -> ".repeat(n)),
        format!("{}x", "let x = 1 in ".repeat(n)),
        many("\"a\"", " ++ "),
        format!("f : List Int -> Int\nf ({}xs) = 1\nf _ = 0\n\nf []", "x :: ".repeat(n)),
    ]
}

#[test]
fn boot_parses_the_corners_as_this_compiler_does() {
    let programs: Vec<(String, String)> = LEXICAL_CORNERS
        .iter()
        .chain(PARSE_CORNERS)
        .chain(CODATA_CORNERS)
        .map(|src| src.to_string())
        .chain(deep_corners())
        .enumerate()
        .map(|(i, src)| (format!("corner-{i:02}"), src))
        .collect();
    agree_on(boot(), &["parse", "--cfg", cfg_key()], &[], &programs, parsed, |d| d.to_string());
}

#[test]
fn boot_parses_as_this_compiler_does() {
    agree_on(boot(), &["parse", "--cfg", cfg_key()], &[], &programs(), parsed, |d| d.to_string());
}

#[test]
fn boot_renames_as_this_compiler_does() {
    agree_on(
        boot(),
        &["rename", "--cfg", cfg_key(), "--with", "_Std.txt"],
        &borrowed(&std_files()),
        &programs(),
        |src| renamed(src),
        renumbered,
    );
}

/// What the corpus has few of: the renamer's corners (overloads, records,
/// traits, modules and visibility, binders, rows) and the ways it refuses a
/// program.
const RENAME_CORNERS: &[&str] = &[
    // names with more than one meaning, in a term and in a pattern
    "module M where\n  x = 1\nuse M (x)\nx = 2\ny = x",
    "module A where\n  f = 1\nmodule B where\n  f = 2\nuse A (f)\nuse B (f)\ng = f",
    "data T = C Int\nuse T.*\nmodule M where\n  data U = C Int\nuse M.U.*\nf (C x) = x",
    // a constructor's field named by a qualified name
    "module M where\n  data Loc = Loc Int\ndata T = C M.Loc | D (Int, M.Loc)\nuse T.*\nf (C (M.Loc.Loc n)) = n",
    // records built, read, updated and matched, and done wrongly
    "record Point = { x : Int, y : Int }\np = Point { x = 1, y = 2 }\nq = p.x\nr = { p | y = 3 }\nf (Point { x = a }) = a\ng : Point -> Int\ng pt = pt.y",
    "record P = { x : Int }\nrecord Q = { x : Int }\nf p = p.x",
    "record P = { x : Int }\nv = P { x = 1, x = 2 }",
    "record P = { x : Int, y : Int }\nv = P { x = 1 }",
    "record P = { x : Int }\nv = P { z = 1 }",
    "record Box a = { item : a }\nb = Box { item = 1 }\nc = Box.item b",
    // records that share a field name: read and updated by type, which the
    // checker finds; built and matched through the constructor
    "record A = { name : String }\nrecord B = { name : String, age : Int }\nf : B -> String\nf b = b.name\ng : A -> A\ng a = { a | name = \"x\" }\nh b = { b | age = 1 }\nk (B { age = n }) = n\nv = A { name = \"v\" }",
    "f b = { b | name = b.name, age = 2 }\nrecord A = { name : String, age : Int }\nrecord B = { name : String, age : Int }",
    "record P = { x : Int }\nrecord Q = { x : Int }\nf p = { p | x = 1, x = 2 }",
    // a record of another module: through a path to its type, or not named
    // at all
    "module M where\n  @pub\n  record Point = { x : Int, y : Int }\n  @pub\n  make n = Point { x = n, y = n }\nuse M (make)\na = M.Point { x = 1, y = 2 }\nf (M.Point { x = v }) = v\ng p = { p | y = 3 }\nh = (make 1).x",
    "module M where\n  record Hidden = { secret : Int }\n  @pub\n  hide n = Hidden { secret = n }\nuse M (hide)\nv = (hide 1).secret",
    "module M where\n  @pub\n  record P = { x : Int }\nrecord Q = { x : Int }\nf q = q.x\nuse M as N\ng = (N.P { x = 1 }).x",
    // a module named as the type it gives: a path through it finds the
    // type's fields and constructors where the module gives no such name,
    // and the module's own names first
    "module Options where\n  @pub\n  record Options = { width : Int }\n  @pub\n  data Opt = Opt Int\nuse Options (Options)\nw o = Options.width o\nm = Options { width = 1 }\nf (Options { width = v }) = v",
    "module Shape where\n  @pub\n  data Shape = Circle Int | Square Int\nuse Shape\nc = Shape.Circle 1\nf (Shape.Square n) = n\ng = Shape.Shape",
    "module Options where\n  @pub\n  record Options = { width : Int }\n  @pub\n  width = 3\nuse Options (Options)\nw = Options.width",
    "module Options where\n  record Options = { width : Int }\nw = Options.width",
    "module Baler where\n  module Options where\n    @pub\n    record Options = { width : Int }\nuse Baler.Options\nw = Baler.Options.width\nv = Options.width",
    // traits: defaults filled in, superclasses
    "trait Describe (a : Type) where\n  describe : a -> String\n  twice : a -> String\n  twice x = describe x ++ describe x\ninstance Describe Int where\n  describe n = \"int\"\nv = twice 3",
    "trait Eq2 a => Ord2 (a : Type) where\n  lt : a -> a -> Bool\ntrait Eq2 (a : Type) where\n  eq : a -> a -> Bool\ninstance Eq2 Int where\n  eq a b = a == b\ninstance Ord2 Int where\n  lt a b = a < b",
    // binders: unboxing, grades, a linear module
    "f [x] = x\ng = \\[y] -> y\nh (z : [1] Int) = z\nk : (a : [0] Type) -> (x : a) -> a\nk a x = x",
    "@linear\nf : Int -> Int\nf x = x\ng : {a : Type} -> a -> a\ng x = x",
    "f x = let [y] = x in y",
    // sequences, effects, handlers, rows that name a constructor's name
    "@seq(nil = N, cons = K)\ndata L a = N | K a (L a)\nxs : L Int\nxs = #[1, 2, 3]\nf : L Int -> Int\nf #[a, b] = a\nf _ = 0",
    "effect Ask where\n  ask : () -> Int\nf : () -> Int ! {Ask}\nf u = ask ()\ng = handle f () with\n  return y -> y\n  ask u k -> k 3",
    "data Op = Div | Log\nuse Op.*\nf : Int -> Int ! {Div}\nf x = x\ng : Int -> Int ! Div\ng x = x\nh = Div",
    "effect E = {Div}\nf : Int -> Int ! E\nf x = x",
    "x = #[1, 2, 3]\nz = case x of\n  #[a] -> a\n  _ -> 0",
    // modules: visibility, aliases, `@pub use`, paths, types' constructors
    "module M where\n  @pub\n  x = 1\n  y = 2\nuse M (x)\nz = x",
    "module M where\n  @pub\n  x = 1\n  y = 2\nuse M (y)\nz = y",
    "module M where\n  @pub\n  x = 1\n  y = 2\nz = M.y",
    "module M where\n  x = 1\nuse M as C\nz = C.x\nw = M.x",
    "module M where\n  x = 1\nmodule N where\n  @pub use M (x)\nuse N (x)\nz = x",
    "module A where\n  module B where\n    x = 1\nuse A.B (x)\ny = A.B.x\nz = x",
    "module M where\n  data T = A | B\nuse M.T.*\nuse M (T)\nf : T -> Int\nf A = 0\nf B = 1",
    "module M where\n  data T = A | B\nuse M.T\nf : T -> Int\nf x = 0",
    "module M where\n  data T = A | B\nuse M.*\nf : T -> Int\nf x = 0",
    "@pub(pkg)\nf = 1\nmodule M where\n  g = f",
    "module M where\n  @pub(super)\n  f = 1\n  h = 2\nmodule N where\n  g = M.f\n  k = M.h",
    "use M.x\nmodule M where\n  x = 1\ny = x",
    "x = Main.y\ny = 1",
    "module M where\n  @pub\n  x = 1\nmodule N where\n  @pub use M (x)\nuse N (x)\nz = x",
    "@pub(pkg)\nf = 1\nmodule M where\n  use Main (f)\n  g = f",
    "module M where\n  @pub(super)\n  f = 1\nmodule N where\n  g = M.f",
    "module M where\n  x = 1\nuse M.x\ny = x",
    "module M where\n  module Inner where\n    @pub\n    v = 1\n  w = Inner.v\nu = M.Inner.v",
    "data T = A | B\nuse T.*\nmodule M where\n  use Main.T.*\n  f A = 1\n  f B = 2",
    // inline signatures and result types, types defined by functions
    "x : Int = 1\nf y : Int = y\ng : Int -> Int\ng y : Int = y",
    "pairOf : Type -> Type\npairOf a = (a, a)\np : pairOf Int\np = (1, 2)",
    "g x = x\n  where y = x",
    // what the renamer refuses
    "x = 1\nx = 2",
    "f : Int -> Int\ng = 1",
    "y = nope",
    "data T = A\nv = A",
    "data T = A\nv = T.B",
    "use Nope",
    "data T = A\nuse T as Q",
    "module M where\n  x = 1\nmodule M where\n  y = 2",
    "data T = A | B\nuse T (A, C)",
    "module M where\n  x = 1\nuse M (z)",
    "data T where\n  A : Int -> T\n  A : T",
    "f : Int -> Int\nf : Int -> Int\nf x = x",
    // `otherwise`, patterns, strings' holes, `@derive`, `main`, attributes
    "otherwise = False\nf x | otherwise = 1\n    | True = 2",
    "f x | otherwise = 1\n    | True = 2",
    "data N = Z | S N\nuse N.*\ndata V : N -> Type where\n  VN : V Z\n  VC : {n : N} -> Int -> V n -> V (S n)\nuse V.*\nlen : {n : N} -> V n -> N\nlen {n} v = n\nf : (n : N) -> V n -> Int\nf .(Z) VN = 0\nf m (VC x rest) = x\ng all@(S k) = all\ng Z = Z",
    "x = 3\ns = \"a ${x} b ${x :?}\"",
    "@derive(Display, Debug, PartialEq, PartialOrd)\ndata T a = A | B a Int\nv = A == B 1 2",
    "@pub\n@derive(PartialEq)\nrecord P a = { x : Int, y : Int }\nv = P { x = 1, y = 2 } == P { x = 1, y = 2 }",
    "main : () -> () ! Eff\nmain u = writeLine \"hi\"",
    "@terminating\nf : Int -> Int\nf x = f x\n@hint\ng : Int\ng = 1",
    "@native\nfoo : Int -> Int\nv = foo 1",
    "f : {a : Type} -> a -> a\nf {a} x = (x : a)\ng : forall a. a -> a\ng x = x",
    "f = \\{a} @{b} x -> x\ng x = f {Int} @{3} x",
    "data T = A | B\nuse T.*\nf : Int -> Int\nf A = 1\nf x = 2",
    // a root that is a `let`, twins, tuples, signatures' free names
    "let f x = x\n    g = f 2\nin g",
    "data Pair2 = Pair2 Int Int\np = Pair2 1 2\nq : Pair2\nq = Pair2.Pair2 1 2\nt : (Int, Int)\nt = Pair 1 2\nu : Pair Int Int\nu = (1, 2)",
    "data T = A Int | B\nf (T.A x) = x\nf T.B = 0",
    "f : Vec n a -> Vec m a -> Vec (n + m) a\nf xs ys = xs",
    "x = #[1; 2; 3]\ny = [1, 2]\nz = case x of\n  #[a] -> a\n  _ -> 0",
    "f x = let [y] = x in y\ng = let (a, b) = (1, 2) in a",
    "data T = T Int\nf : T -> Int\nf (T n) = n\nv = T 3",
    // patterns bound by lambdas, `let` and `where`; negative numbers
    "f = \\(a, b) -> a\ng p = let (x, y) = p in x\nh p = a where\n  (a, b) = p\nk = \\(a, (b, _)) c -> a",
    "record Point = { x : Int, y : Int }\nf = \\Point { x, y } -> x\ng p = let Point { x = a } = p in a",
    "x = let\n  y = a\n  (a, b) = (1, 2)\nin y",
    "x = let\n  (a, b) = (1, 2)\n  y = a\n  (c, d) = (y, b)\nin c + d",
    "v = (-1, f -2)\nf n = n\ng -1 = 0\ng n = n",
    // `of` and `handle` as names: functions, parameters, fields, an operation
    "handle : Int -> Int\nhandle n = n\nof : Int -> Int\nof n = n\nrecord R = { of : Int, handle : Int }\nr = R { of = 1, handle = 2 }\nx = handle (of r.of)\ny = case of 1 of\n  z -> handle z\nf handle = handle 1",
    "effect Port where\n  handle : Int -> Int\ng : () -> Int ! Port\ng u = handle 1\nv = handle g () with\n  handle n k -> k n",
    // in a type, a type variable a signature quantifies over is not hidden
    // by a value of its name; in a term it is
    "firstOr : {m : Type} -> m -> Maybe m -> m\nfirstOr d x = case x of\n  Just m -> (\\(acc : m) -> acc) m\n  Nothing -> d\nkeep : m -> Maybe m -> m\nkeep d x = case x of\n  Just m -> (m : m)\n  Nothing -> d\nsame : {n : Int} -> Int -> Int\nsame n = (n : Int)\npair : {c : Type} -> (y : [] c) -> (c, c)\npair {c} y = dup {c} y\ndup : {a : Type} -> (y : [] a) -> (a, a)\ndup y = (y, y)",
    // a signature again starts another definition (a duplicate); one of another name between equations does not; one after its definition is its
    "h0 : Int -> Int\nh0 x = x + 1\nh1 : Int -> Int\nh1 x = h0 x + h0 (x + 1)\nh2 : Int -> Int\nh2 x = h1 x + h1 (x + 1)\nh3 : Int -> Int\nh3 x = h2 x + h2 (x + 1)\nloop : Int -> Int -> Int ! Div\nloop n acc = if n <= 0 then acc else step n (h3 acc)\nstep : Int -> Int -> Int ! Div\nstep n = loop (n - 1)\nstep : Int -> Int -> Int ! Div\nstep n acc = loop (n - 1) acc\n1",
    "f : Int -> Int\nf 0 = 1\nf n = n\nf : Int -> Int -> Int\nf 0 m = m\nf n m = n",
    "f : Int -> Int\nf 0 = 1\ng : Int\nf n = n\ng = 2",
    "f x = x + 1\nf : Int -> Int\ng : Int\ng = 1\ng : Int",
    "f x = x + 1\ng = f 1\nf : Int -> Int",
    // views: `...` renamed again, the equation's names beneath
    "g : Int -> Bool\ng n = True\nf : Int -> Int\nf n with g n\n  ... | True = n\n  f m | False = n",
    "data Nat = Z | S Nat\n\nuse Nat.*\n\ndouble : Nat -> Nat\ndouble Z = Z\ndouble (S k) = S (S (double k))\n\ndata Parity : Nat -> Type where\n  Even : (k : Nat) -> Parity (double k)\n  Odd : (k : Nat) -> Parity (S (double k))\n\nuse Parity.*\n\nparity : (n : Nat) -> Parity n\nparity Z = Even Z\nparity (S Z) = Odd Z\nparity (S (S n)) with parity n\n  ... | Even k = Even (S k)\n  ... | Odd k = Odd (S k)\n\nhalf : Nat -> Nat\nhalf n with parity n\n  ... | Even k = k\n  ... | Odd k = k",
    "data Nat = Z | S Nat\n\nuse Nat.*\n\ndouble : Nat -> Nat\ndouble Z = Z\ndouble (S k) = S (S (double k))\n\ndata Parity : Nat -> Type where\n  Even : (k : Nat) -> Parity (double k)\n  Odd : (k : Nat) -> Parity (S (double k))\n\nuse Parity.*\n\nparity : (n : Nat) -> Parity n\nparity Z = Even Z\nparity (S Z) = Odd Z\nparity (S (S n)) with parity n\n  ... | Even k = Even (S k)\n  ... | Odd k = Odd (S k)\n\nhalf : Nat -> Nat\nhalf n with parity n\n  half .(double k) | Even k = k\n  half .(S (double k)) | Odd k = k",
    // `@match_pattern`: a name that is not one, one hidden by a local variable, under a `with`, across a module, unbound
    "two = 1\nf two = two",
    "data Nat = Z | S Nat\n\nuse Nat.*\n\n@match_pattern\ntwo : Nat\ntwo = S (S Z)\nf two = 1\ng = \\two -> case Z of\n  two -> two",
    "data Nat = Z | S Nat\n\nuse Nat.*\n\n@match_pattern\ntwo : Nat\ntwo = S (S Z)\nf : Nat -> Bool -> Int\nf n b with b\n  f two b | True = 1\n  ... | _ = 0",
    "module M where\n  @pub\n  data N = Z | S N\n  @pub\n  @match_pattern\n  two : N\n  two = N.S (N.S N.Z)\nuse M (N, two)\nf : N -> Int\nf two = 2\nf M.two = 3\nf _ = 0",
    "f n = case n of\n  g x -> 1",
    // a name meaning one where an as-pattern, an annotation, unboxing or braces are; applied, and alone
    "data Nat = Z | S Nat\n\nuse Nat.*\n\n@match_pattern\ntwo : Nat\ntwo = S (S Z)\nf : (Nat, Nat) -> Int\nf (two, y) = 1\nf (x@two, _) = 2\nf _ = 3\ng (two : Nat) = two\nh [two] = two\nk {two} = 1",
    "data Nat = Z | S Nat\n\nuse Nat.*\n\n@match_pattern\nsucc2 : Nat -> Nat\nsucc2 n = S (S n)\nf : Nat -> Nat\nf (succ2 n) = n\nf succ2 = Z\nf n = n",
    // a handler's clause's annotations: each sees the parameters before
    // it and what is outside, but not its own; one names what is not there
    "effect E where\n  op : (n : Int) -> Int\ng : {a : Type} -> (() -> a ! E) -> a\ng act = handle act () with\n  return (r : a) -> r\n  op (n : Int) (k : (y : [1] Int) -> a) -> k n",
    "x = 1\ny = handle e with\n  return (x : x) -> x\n  op (a : x) (b : [] a) (k : T) -> k b",
    "y = handle e with\n  op (a : Nope) (b : [g] Int) k -> k a",
    // what `@terminating` on a local definition vouches for: in a program
    // that is a `let` alone, the top-level definition; elsewhere nothing the
    // dump writes, of two locals of one name
    "let @terminating\n    down : Int -> Int\n    down k = if k == 0 then 0 else down (k - 1)\nin down 3",
    "f : Int -> Int\nf n = go n\n  where\n    @terminating\n    go : Int -> Int\n    go k = go k\ng : Int -> Int\ng n = go n\n  where\n    go : Int -> Int\n    go k = go k",
];

#[test]
fn boot_renames_the_corners_as_this_compiler_does() {
    let programs: Vec<(String, String)> =
        RENAME_CORNERS.iter().chain(CODATA_CORNERS).enumerate().map(|(i, src)| (format!("corner-{i:02}"), src.to_string())).collect();
    agree_on(
        boot(),
        &["rename", "--cfg", cfg_key(), "--with", "_Std.txt"],
        &borrowed(&std_files()),
        &programs,
        |src| renamed(src),
        renumbered,
    );
}

#[test]
fn boot_orders_as_this_compiler_does() {
    agree_on(
        boot(),
        &["scc", "--cfg", cfg_key(), "--with", "_Std.txt"],
        &borrowed(&std_files()),
        &programs(),
        |src| scced(src),
        renumbered,
    );
}

/// What the corpus has few of: the ways dependency order groups bindings
/// (alone, recursive by matching, by a hint, mutually), where the early ones
/// go (superclass projections, hints), `let`s wherever they are, and data
/// types placed among the groups by the definitions they mention, the
/// prelude's among them.
const SCC_CORNERS: &[&str] = &[
    // mutual recursion, and a binding alone
    "f x = g x\ng x = f x\nh = 1",
    // a chain, a binding that uses itself, a pair
    "a = b\nb = c\nc = 1\nd = d\ne = f\nf = e",
    // definitions by matching with a signature are recursive; others are not
    "f : Int -> Int\nf 0 = 1\nf n = n\ng : Int -> Int\ng x = x\nh x = case x of\n  0 -> 1\n  _ -> 2\nk : Int -> Int\nk = \\x -> x",
    // traits: superclass projections and instances first
    "trait Eq2 (a : Type) where\n  eq : a -> a -> Bool\ntrait Eq2 a => Ord2 (a : Type) where\n  lt : a -> a -> Bool\ninstance Eq2 Int where\n  eq a b = a == b\ninstance Ord2 Int where\n  lt a b = a < b\nuse1 = lt 1 2\nuse0 = eq 1 2",
    // hints before what does not lead to them
    "@hint\ntwo : Int\ntwo = one + 1\none : Int\none = 1\n@hint\nthree : Int\nthree = 3\nx = two",
    // a data type that mentions a definition comes after its group
    "Span : Type\nSpan = (Int, Int)\ndata T = T Span\nf : T -> Int\nf (T s) = 1\ndata U = U Int\ng : U -> Int\ng (U n) = n",
    // natives in a data type are not definitions
    "data Cell = Cell (Ref Int)\ndata Plain = Plain Int\nf : Plain -> Int\nf (Plain n) = n\ndata Both = Both (Array Int) Cell",
    // data types after those their kinds mention
    "data V : Nat2 -> Type where\n  VNil : V Z2\ndata Nat2 = Z2 | S2 Nat2\nuse Nat2.*\ndata W (n : Nat2) (v : V n) = W",
    // a data type after one that comes after a definition
    "Elem : Type\nElem = Int\ndata A = A B Elem\ndata B = B A\nx : A -> Int\nx a = 1",
    // a data type and a definition that need each other
    "Alias : Type\nAlias = Rec\ndata Rec = Rec Alias",
    // `let`s, and `let`s in `let`s
    "f = let a = b\n        b = c\n        c = a\n        d = 1\n    in d\ng = let p = q\n        q = 2\n    in let r = p\n           s = r in s",
    // `let`s in a `case`, a signature, a guard
    "f : Int -> Int\nf x = let y : Int\n          y = case x of\n            0 -> let z = 1 in z\n            _ -> 2\n      in y\ng x | (let a = 1 in a) == x = 1\n    | otherwise = 0",
    // `let`s in types: a data type's, an operation's, a native's; in handlers, `main`
    "effect Ask where\n  ask : (let t = Int in t) -> Int\n@native\nfoo : (let t = Int in t) -> Int\ndata T = T (let t = Int in t)\nv = handle ask 1 with\n  return y -> let a = y in a\n  ask u k -> let b = k 3 in b\nmain = let m = 1 in m",
    // a root that is a `let`
    "let f x = g x\n    g x = h x\n    h x = x\n    k = f 1\nin k",
    // a cycle, written backwards
    "z = y\ny = x\nx = w\nw = z\nv = u\nu = 1",
    // modules
    "module M where\n  a = b\n  b = 1\nc = M.a\nd = e\ne = d",
    // mutual recursion through a constructor
    "data T = A | B\nuse T.*\nf : T -> Int\nf A = g B\nf B = 0\ng : T -> Int\ng t = f t",
    // a type function, and a data type that mentions one that mentions it
    "Pairish : Type -> Type\nPairish a = (a, a)\ndata P = P (Pairish Int)\ndata Q = Q P\nmk : Int -> Q\nmk n = Q (P (n, n))\ntwice : Q -> Q\ntwice q = q\n",
    // data types that mention the prelude's definitions, placed by the prelude's groups
    "data Late = Late (So (holds 1 2))\ndata Early = Early (So (intNe 1 2))\ndata Plain = Plain Int\ndata Mid = Mid (So (escaped 3 == \"\"))",
    // the prelude's definitions and the program's
    "data Late = Late (So (holds 1 2))\ndata Own = Own (So (own 1))\nown : Int -> Bool\nown x = intNe x 0\ndata Early = Early (So (intNe 1 2)) Own\ng : Early -> Int\ng e = 1",
    // two data types that need each other, mentioning the prelude's
    "data A = A (So (intGt 1 2)) B\ndata B = B (So (intNe 1 2)) A\nsize : A -> Int\nsize a = 1",
    // a data type that mentions a constant
    "k = 1\ndata D = D (So (intNe k 2))\nf : D -> Int\nf d = k",
    // a name with two meanings (a type, a constructor of two data types that
    // need each other) places a data type by the one it was renamed to
    "data Lit = Unit | Num Int\ndata Term = Lit Lit | Let Decl\ndata Decl = Def Term\nuse Term.*\ndata Attr = Attr (List Lit)\nk = 1\ndata D = D (So (intNe k 2))\nf : Attr -> Int\nf a = 1\ng : Term -> Int\ng t = k",
    // a recursion through one with a parameter left to its body, which calls a chain
    "h0 : Int -> Int\nh0 x = x + 1\nh1 : Int -> Int\nh1 x = h0 x + h0 (x + 1)\nh2 : Int -> Int\nh2 x = h1 x + h1 (x + 1)\nh3 : Int -> Int\nh3 x = h2 x + h2 (x + 1)\nloop : Int -> Int -> Int ! Div\nloop n acc = if n <= 0 then acc else step n (h3 acc)\nstep : Int -> Int -> Int ! Div\nstep n = loop (n - 1)\n1",
    // a `with`'s scrutinee defined after it; a match pattern used before it is defined; a `with` in a recursive group
    "f : Int -> Int\nf n with g n\n  ... | True = 1\n  ... | False = 2\ng : Int -> Bool\ng n = n == 0",
    "data Nat = Z | S Nat\n\nuse Nat.*\n\nname : Nat -> Int\nname two = 1\nname _ = 0\n@match_pattern\ntwo : Nat\ntwo = S (S Z)",
    "f : Int -> Int\nf n with g n\n  ... | True = h n\n  ... | False = 2\ng : Int -> Bool\ng n = f n == 0\nh : Int -> Int\nh n = n",
    // what a handler's clause's annotation mentions is what the clause's
    // definition depends on
    "effect E where\n  op : (b : [] Int) -> Int\ng : {a : Type} -> (() -> a ! E) -> a\ng act = handle act () with\n  return r -> r\n  op (b : Later) k -> k (size b)\nLater : Type\nLater = Int\nsize : Int -> Int\nsize b = b",
];

#[test]
fn boot_orders_the_corners_as_this_compiler_does() {
    let programs: Vec<(String, String)> = RENAME_CORNERS
        .iter()
        .chain(SCC_CORNERS)
        .chain(CODATA_CORNERS)
        .enumerate()
        .map(|(i, src)| (format!("corner-{i:02}"), src.to_string()))
        .collect();
    agree_on(
        boot(),
        &["scc", "--cfg", cfg_key(), "--with", "_Std.txt"],
        &borrowed(&std_files()),
        &programs,
        |src| scced(src),
        renumbered,
    );
}

/// The files `--with _Std.txt` reads, beside the programs: Std's manifest
/// and modules (see `harness::manifest`), the package every program depends
/// on, whose `Prelude` says what is in its scope.
fn std_files() -> Vec<(String, String)> {
    let (manifest, files) = manifest("Std", &std_modules());
    let mut out = vec![("_Std.txt".to_string(), manifest)];
    out.extend(files);
    out
}

/// [`std_files`], as `agree_on` takes them.
fn borrowed(files: &[(String, String)]) -> Vec<(&str, &str)> {
    files.iter().map(|(n, t)| (n.as_str(), t.as_str())).collect()
}

#[test]
fn boot_checks_as_this_compiler_does() {
    let files = std_files();
    agree_on(
        boot(),
        &["types", "--cfg", cfg_key(), "--with", "_Std.txt"],
        &borrowed(&files),
        &programs(),
        |src| typed(src),
        |d| renumbered_by(d, '?'),
    );
}

/// Std itself, its modules renamed and checked together as one package,
/// as the driver checks it (`harness::std_checked`).
#[test]
fn boot_checks_std_as_a_package_as_this_compiler_does() {
    let files = std_files();
    let (manifest, _) = manifest("Std", &std_modules());
    agree_on(
        boot(),
        &["package", "--cfg", cfg_key(), "--with", "_Std.txt"],
        &borrowed(&files),
        &[("Std".to_string(), manifest)],
        |_| typed_std_package(),
        |d| renumbered_by(d, '?'),
    );
}

/// What the corpus has few of, of what IdyllBoot/'s checker does so far: grades
/// worked out from uses, generalised signatures, holes and goals, implicit
/// and auto arguments, matching and its errors, termination, positivity,
/// literals at their types, a local lambda's row; effects and handlers,
/// `main`, and what nothing handles; sized numbers and floats, sequences,
/// names with several meanings, and modules inside a file.
const TYPE_CORNERS: &[&str] = &[
    // a name for a tuple of traits, which is one auto argument
    "Both : Type -> Type\nBoth a = (Debug a, PartialEq a)\nf : {a : Type} -> Debug a => Display a => Both a => PartialEq a => Int\nf = 1",
    // types that want several traits, shown with their list; one alone, ones apart, and one with a name
    "f : {a : Type} -> PartialEq a => Debug a => Display (a, a) => Int\nf = 1\ng : {a : Type} -> (PartialEq a, Debug a) => {b : Type} -> Debug b => {auto d : Display b} -> Int\ng = 1\nh : {a : Type} -> ((Debug a, PartialEq a) => a) -> Int\nh x = 1",
    // grades worked out from uses
    "f : Int -> Int -> Int\nf x y = x\ng : Bool -> Int -> Int\ng b n = if b then n else 0\nh : (Int -> Int) -> Int -> Int\nh k n = k (k n)",
    "pair : {a : Type} -> a -> (a, a)\npair x = (x, x)\nfirst : {a b : Type} -> (a, b) -> a\nfirst p = case p of\n  (x, y) -> x",
    // ...and a recursion handed to a function whose parameter's grade is a
    // variable, which the grade being worked out solves
    "app : {r : Grade} -> (f : (y : [r] Int) -> Int) -> (x : [r] Int) -> Int\napp f x = f x\nc1 : Int -> Int\nc1 n = if n <= 0 then 0 else n + (n - 1 |> c1)\nc2 : Int -> Int\nc2 n = if n <= 0 then 0 else n + (c2 <| n - 1)\nc3 : Int -> Int\nc3 n = if n <= 0 then 0 else n + app c3 (n - 1)",
    // signatures generalised over what they leave out
    "data Vec : Int -> Type -> Type where\n  VNil : Vec 0 a\nlen : Vec n a -> Int\nlen v = 0",
    "id2 : a -> a\nid2 x = x\nk : a -> b -> a\nk x y = x",
    // holes and goals
    "f : Int -> Int\nf x = _\ng : Int\ng = ?todo\nh : Bool\nh = _ ",
    // implicit arguments, given and worked out
    "id3 : {a : Type} -> a -> a\nid3 x = x\nn : Int\nn = id3 {Int} 3\nm = id3 True",
    // auto arguments and instances
    "trait Sized (a : Type) where\n  size : a -> Int\ninstance Sized Bool where\n  size b = 1\ninstance Sized Int where\n  size n = n\ntotal : {a : Type} -> Sized a => a -> a -> Int\ntotal x y = size x + size y\nz = total True False",
    "trait Def (a : Type) where\n  def : a\ninstance Def Int where\n  def = 0\ninstance Def Int where\n  def = 1\nx : Int\nx = def",
    "w : Int\nw = display 3 == \"3\"",
    // an instance that wants one written after it, and two that want each other's
    "trait Sized (a : Type) where\n  size : a -> Int\ndata A = A B\ndata B = B Int\nuse A.*\nuse B.*\ninstance Sized A where\n  size (A b) = size b\ninstance Sized B where\n  size (B n) = n\nz = size (A (B 3))",
    "trait Sized (a : Type) where\n  size : a -> Int\ndata T = Node Int F\ndata F = Empty | More T F\nuse T.*\nuse F.*\ninstance Sized T where\n  size (Node n f) = n + size f\ninstance Sized F where\n  size Empty = 0\n  size (More t f) = size t + size f\nz = size (Node 1 (More (Node 2 Empty) Empty))",
    // matching: missing, unreachable, impossible, wrong fields
    "data T = A | B | C\nuse T.*\nf : T -> Int\nf A = 1\nf B = 2\ng : T -> Int\ng A = 1\ng x = 2\ng B = 3\nh : T -> Int\nh (A x) = 1\nh y = 0",
    "data N = Z | S N\nuse N.*\ndata LTE : N -> N -> Type where\n  LZ : LTE Z n\n  LS : LTE m n -> LTE (S m) (S n)\nnope : LTE (S n) Z -> Int\nnope p impossible\nback : LTE (S m) (S n) -> LTE m n\nback (LS p) = p",
    // termination: structural, lexicographic, counting, and not
    "data N = Z | S N\nuse N.*\nplus : N -> N -> N\nplus Z m = m\nplus (S n) m = S (plus n m)\nack : N -> N -> N\nack Z n = S n\nack (S m) Z = ack m (S Z)\nack (S m) (S n) = ack m (ack (S m) n)\nloop : N -> N\nloop n = loop n",
    "down : Int -> Int\ndown n = if n <= 0 then 0 else down (n - 1)\nup : Int -> Int -> Int\nup i n = if i < n then up (i + 1) n else i\nbad : Int -> Int\nbad n = bad (n - 1)",
    // what computes in types
    "data N = Z | S N\nuse N.*\nplus : N -> N -> N\nplus Z m = m\nplus (S n) m = S (plus n m)\ndata V : N -> Type where\n  VN : V Z\n  VC : Int -> V n -> V (S n)\nappend : V n -> V m -> V (plus n m)\nappend VN ys = ys\nappend (VC x xs) ys = VC x (append xs ys)",
    // positivity
    "data Bad = Bad (Bad -> Int)\ndata Good = Good (Int -> Good)\ndata Rose = Rose (List Rose)",
    // literals at their types, and at a type variable
    "f : {a : Type} -> Integer a => a\nf = 3\ng : Int\ng = 2 + 3 * 4\nh = 5",
    // universes
    "data P : {a : Type} -> a -> Type where\n  MkP : {a : Type} -> {x : a} -> P x\nbad : Int\nbad = case (P.MkP {Type} {Int}) of\n  _ -> 1",
    // a local lambda's row, still to be found, is not one for each argument
    "g : Int -> Int\ng k =\n  let f = \\(n : Int) -> n |> (\\x -> x + 1) in\n  f 3",
    "h : Int -> (Int, Int)\nh k =\n  let f = \\(m : Int) -> \\(n : Int) -> (\\x -> x + m) <| n in\n  (f 1 2, f k k)",
    // an effect with a parameter, handled by a clause that gives back a function
    "effect State (s : Type) where\n  get : () -> s\n  put : s -> ()\ncounter : () -> Int ! {State Int}\ncounter u = let n = get () in let v = put (n + 1) in n\nrun : Int\nrun = (handle counter () with\n  return x -> \\s -> x\n  get u k -> \\s -> k s s\n  put s2 k -> \\s -> k () s2) 0",
    // handlers done wrongly: mixed effects, nothing but `return`, a clause twice, too few parameters, not an operation
    "effect Ask where\n  ask : () -> Int\neffect Tell where\n  tell : Int -> ()\nf : () -> Int ! {Ask, Tell}\nf u = let v = tell 1 in ask ()\nbad1 = handle f () with\n  ask u k -> k 1\n  tell n k -> k ()\nbad2 = handle f () with\n  return x -> x\nbad3 = handle f () with\n  ask u k -> k 1\n  ask v k -> k 2\nbad4 = handle f () with\n  ask k -> k 1\nbad5 = handle 3 with\n  nope u k -> k 1\nnope : Int -> Int\nnope x = x",
    // how often a clause resumes: `@many`, at most once, never
    "effect Choose where\n  @many choose : () -> Bool\neffect Once where\n  once : () -> Bool\nboth : () -> Int ! {Choose}\nboth u = if choose () then 1 else 2\nall = handle both () with\n  return x -> x\n  choose u k -> k True + k False\ntwice : () -> Int ! {Once}\ntwice u = if once () then 1 else 2\ntooMany = handle twice () with\n  return x -> x\n  once u k -> k True + k False\nabort = handle twice () with\n  return x -> x\n  once u k -> 0",
    // operations whose types are not an operation's
    "effect Bad where\n  notAFunction : Int\n  pureResult : Int -> Int ! Div\n  ok : {a : Type} -> a -> a\nx : Int\nx = 1",
    // `main`, of a type that is not `() -> () ! e`
    "main : Int\nmain = 3",
    "main : () -> Int\nmain u = 3",
    "effect Ask where\n  ask : () -> Int\nmain : () -> () ! {Ask}\nmain u = let n = ask () in ()",
    // effects nothing handles, at the top
    "effect Ask where\n  ask : () -> Int\nf : () -> Int ! {Ask}\nf u = ask ()\nx = f ()\ny : Int\ny = f ()",
    "effect Ask where\n  ask : () -> Int\nf : () -> Int ! {Ask}\nf u = ask ()\nf ()",
    // a handler whose effect is in the row twice
    "effect E (a : Type) where\n  op : a -> a\ng : () -> Int ! {E Int, E Bool}\ng u = op 1\nh = handle g () with\n  op x k -> k x",
    // effects and data types together, for strict positivity
    "data D = D (Int -> D)\neffect Bad where\n  give : () -> (Bad2 -> Int)\ndata Bad2 = Bad2 (() -> Int ! Bad)\neffect Fine where\n  fine : Int -> Int",
    // a clause that performs an effect of the body's
    "effect Log2 where\n  log2 : String -> ()\nloud : Int -> Int ! {Log2, Console}\nloud n = let u = log2 \"x\" in let v = writeLine \"y\" in n\nquiet : Int -> Int ! {Console}\nquiet n = handle loud n with\n  return x -> x\n  log2 s k -> let u = writeOutput s in k ()",
    // a generator, its clause resuming under a lambda
    "effect Gen (a : Type) where\n  yield : a -> ()\nnums : () -> () ! {Gen Int}\nnums u = let a = yield 1 in yield 2\nsum : Int\nsum = (handle nums () with\n  return x -> \\acc -> acc\n  yield n k -> \\acc -> k () (acc + n)) 0",
    // a handler that handles nothing, of a row variable
    "poly : {e : Effect} -> (() -> Int ! e) -> Int ! e\npoly f = f ()\nthree = poly (\\u -> 3)\nfour = handle poly (\\u -> 4) with\n  return x -> x",
    // a definition whose signature has effects and no arrow
    "effect Ask where\n  ask : () -> Int\nr : Int ! {Ask}\nr = ask ()\ns : Int\ns = handle r with\n  ask u k -> k 1\nrec : Int -> Int ! {Ask}\nrec n = if n <= 0 then ask () else rec (n - 1)",
    // an operation with no clause
    "effect Ask where\n  ask : () -> Int\n  more : Int -> Int\nf : () -> Int ! {Ask}\nf u = ask ()\nmissing = handle f () with\n  ask u k -> k 1",
    // an operation with its own implicit argument
    "effect Fail where\n  fail2 : {a : Type} -> String -> a\nsafeDiv : Int -> Int -> Int ! {Fail}\nsafeDiv a b = if b == 0 then fail2 \"zero\" else a\nrun : Maybe Int\nrun = handle safeDiv 4 2 with\n  return x -> Just x\n  fail2 msg k -> Nothing",
    // an operation of two arguments
    "effect Write where\n  write : String -> String -> ()\ngo : () -> () ! {Write}\ngo u = write \"a\" \"b\"\ndone : List String\ndone = handle go () with\n  return x -> Nil\n  write a b k -> a :: b :: k ()\nwrong = handle go () with\n  write a k -> k ()",
    // a handler's type, and the `return` it does without
    "effect Ask where\n  ask : () -> Int\nloop : Int -> Int ! Ask\nloop n = if n <= 0 then ask () else loop (n - 1)\nx : Int\nx = handle 3 with\n  return y -> True\n  ask u k -> k 1\ny : Bool\ny = handle 3 with\n  ask u k -> k 1",
    // what the clauses do that resuming does too, and what nothing handles
    "effect Ask where\n  ask : () -> Int\neffect Tell where\n  tell : Int -> ()\ng : () -> Int ! {Ask}\ng u = ask ()\nleak : Int ! {Tell}\nleak = handle g () with\n  return x -> x\n  ask u k -> let v = tell 3 in k 1\nstuck : Int\nstuck = handle g () with\n  return x -> x\n  ask u k -> let v = tell 3 in k 1",
    // an effect of `Effect []`, and one whose parameter is such a row
    "effect Pick where\n  @many pick : () -> Bool\neffect Box2 (e : Effect []) where\n  boxed : () -> Int\nh : () -> Int ! {Pick}\nh u = if pick () then 1 else 0",
    // an effect in a data type's field, strictly positive and not
    "effect Reader (r : Type) where\n  read : () -> r\ndata Env = Env (() -> Int ! Reader Env)\ndata Bad = Bad (Bad -> Int ! Reader Int)\ntwice : () -> Int ! {Reader Int}\ntwice u = read () + read ()",
    // a handler where a type is being worked out
    "effect Ask where\n  ask : () -> Int\nid2 : {a : Type} -> a -> a\nid2 x = x\nf : () -> Int ! {Ask}\nf u = id2 (handle ask () with\n  ask v k -> k 2)\ng : () -> Int\ng u = id2 (handle ask () with\n  ask v k -> k 2)",
    // state, by a handler of a computation given as an argument
    "effect St where\n  getS : () -> Int\n  putS : Int -> ()\nincr : () -> () ! St\nincr u = putS (getS () + 1)\nrunSt : (() -> () ! St) -> Int -> Int\nrunSt act s0 = (handle act () with\n  return x -> \\s -> s\n  getS u k -> \\s -> k s s\n  putS n k -> \\s -> k () n) s0\nr = runSt incr 4",
    // `main`, an expression beside it, and what the runtime handles
    "main : () -> () ! {Console, Div}\nmain u = writeLine \"x\"",
    "main : () -> () ! {Console}\nmain u = writeLine \"x\"\n1 + 2",
    "main : Int -> () ! {Console}\nmain n = writeLine \"x\"\nx = writeLine \"y\"",
    // a recursive group whose signatures have effects
    "effect Ask where\n  ask : () -> Int\na : Int ! Ask\na = b\nb : Int ! Ask\nb = a\nc : Int ! Div\nc = c",
    // handlers inside a definition and a constructor's argument
    "effect Ask where\n  ask : () -> Int\ninst : Int\ninst = handle (let r = ask () in r) with\n  return x -> x\n  ask u k -> k 7\ndata T = T (Int -> Int)\nmk : T\nmk = T (\\n -> handle ask () with\n  return x -> x + n\n  ask u k -> k n)",
    // a handler polymorphic in what else its body does
    "effect Ask where\n  ask : () -> Int\nw : {e : Effect} -> (() -> Int ! {Ask | e}) -> (() -> Int ! e)\nw f = \\u -> handle f () with\n  return x -> x\n  ask v k -> k 1\nz : Int ! Console\nz = w (\\u -> let p = writeLine \"a\" in ask ()) ()",
    // what a lambda's or a let's pattern is matched against, worked out from
    // the pattern where nothing else says it
    "swap = \\(a, b) -> (b, a)\nsum3 = \\(a, (b, c)) -> a + b + c\nk : (Int, Int) -> Int\nk = \\(a, b) -> a - b\nm = sum3 (1, (2, -3))",
    "f : Int -> Int\nf n = let (a, b) = (n, -1) in a * b\ng : Int -> Int\ng n =\n  let body = \\(x, y) -> x + y in\n  let (p, q) = (body (n, 1), n) in\n  p - q",
    // negative numbers: at a count of a program's own, at a grade, matched
    "data Count = Count Int\ninstance Integer Count where\n  toInt c = 0\n  toFloat c = toFloat 0\n  fromInt n = Count n\nc : Count\nc = -1\nd : Count\nd = 2\ns : Int -> Int\ns -1 = 0\ns n = n",
    "f : [-1] Int -> Int\nf x = 5",
    // a part of what is matched that nothing has said, a lambda's argument
    "data Shape = Circle Int | Square Int\nuse Shape.*\ng : Shape -> Int\ng s =\n  let area = \\a k -> case (a, k) of { (Circle r, n) -> r * n; (Square w, n) -> w } in\n  area s 2",
    // sized integers: a literal too big for its type, wrapped
    "x : Int8\nx = 300\ny : UInt8\ny = 255\nz : UInt64\nz = 9223372036854775807\nw : Int16\nw = 0 - 40000\nv : UInt32\nv = 4294967296",
    // sized integers in types, printed as the number their bits stand for
    "data P : UInt8 -> Type where\n  P1 : P 200\nuse P.*\nf : P 200 -> Int\nf P1 = 1\ng : P 456 -> Int\ng p = 0\ndata Q : Int8 -> Type where\n  Q1 : Q 127\n  Q2 : Q 255",
    // `Float32` in types, and floats with more digits than a double holds
    "data F : Float32 -> Type where\n  F1 : F 0.1\nuse F.*\nh : F 0.1 -> Int\nh F1 = 1\nk : F 16777217.0 -> Int\nk x = 2\ndata G : Float -> Type where\n  G1 : G 123456789012345678901234567890.5\n  G2 : G 0.000000000060771005063039659766",
    // number patterns at sized types and floats, each by its type's equality
    "f : Float32 -> Int\nf 0.1 = 1\nf 16777216.0 = 2\nf 16777217.0 = 3\nf _ = 0\ng : Int8 -> Int\ng 1 = 1\ng 127 = 2\ng _ = 0\nh : UInt16 -> Int\nh 65535 = 1\nh _ = 0\nfl : Float -> Int\nfl 0.5 = 1\nfl 0.50 = 2\nfl _ = 0",
    // number patterns too big for their type: each said, and its equation set aside (once split on for ever)
    "g : Int8 -> Int\ng 300 = 1\ng _ = 0\nh : Int8 -> Int\nh 1 = 2\nh 257 = 1\nh _ = 0\nk : Int8 -> Int\nk 257 = 1\nk 1 = 2\nk _ = 0\nu : UInt8 -> Int\nu -1 = 1\nu _ = 0\nv : UInt8 -> Int\nv 256 = 1\nv _ = 0\nw : UInt8 -> Int\nw 255 = 1\nw 0 = 2\nw _ = 0\n(g 44, h 1, u 0)",
    "m : Maybe Int8 -> Int\nm (Just 300) = 1\nm _ = 0\nc : Int8 -> Int\nc x = case x of\n  300 -> 1\n  _ -> 0\nt : Int8 -> Int8 -> Int\nt 1 300 = 1\nt 2 300 = 2\nt _ _ = 0\ns : Int8 -> Int8 -> Int\ns 1 2 = 1\ns _ 300 = 2\ns _ _ = 0\nn : Int8 -> Int\nn 300 = 1",
    // literals read at sized types, through `Integer` at a type variable
    "x : Float32\nx = 2.5\ny = (1.5 : Float32) + 2.25\nz : UInt64\nz = 3 * 4\nw : {n : Type} -> Integer n => n\nw = 7\nu : Int8\nu = w",
    // sized literals compared in types
    "data Eq2 : {a : Type} -> a -> a -> Type where\n  Refl : Eq2 x x\nuse Eq2.*\np : Eq2 (300 : UInt8) 44\np = Refl\nq : Eq2 (0.1 : Float32) 0.1\nq = Refl\nr : Eq2 (1.5 : Float) 1.5\nr = Refl\ns : Eq2 (2 : Int16) 3\ns = Refl\nt : Eq2 (16777217.0 : Float32) 16777216.0\nt = Refl",
    // sequences: with nothing to say, a `List`
    "#[]",
    // a sequence where no sequence is wanted
    "x : Int\nx = #[1, 2]\ny : List Bool\ny = #[True, 3]",
    // an `@seq` that cannot build its type
    "@seq(nil = A, cons = B)\ndata T = A Int | B Int T\n@seq(nil = C, cons = D)\ndata U = C | D U",
    // sequence patterns, of a type not yet known and of a `List`
    "f = \\xs -> case xs of { #[] -> 0; #[x] -> x; _ -> 1 }\ng : List Int -> Int\ng #[a, b, c] = a + b + c\ng #[] = 0\ng _ = 1",
    // a sequence's length in its type, built and matched
    "data Nat = Z | S Nat\nuse Nat.*\n@seq(nil = VNil, cons = VCons)\ndata Vec : Nat -> Type -> Type where\n  VNil : Vec Z a\n  VCons : a -> Vec n a -> Vec (S n) a\nuse Vec.*\nok : Vec (S (S Z)) Int\nok = #[1, 2]\nbad : Vec (S Z) Int\nbad = #[1, 2]\nhead2 : Vec (S n) a -> a\nhead2 #[x] = x\nhead2 (VCons x xs) = x",
    // a sequence read through a `Sequence` instance
    "data Bag = Bag (List Int)\ninstance Sequence Bag where\n  Element = Int\n  fromList xs = Bag xs\nb : Bag\nb = #[1, 2, 3]\nc : Bag\nc = #[True]\nn : Int\nn = case (#[4, 5] : Bag) of\n  Bag xs -> 0",
    // sequences of sequences, and of functions
    "x : List (List Int)\nx = #[#[1], #[], #[2, 3]]\nid2 : {a : Type} -> a -> a\nid2 y = y\nz = #[id2, \\v -> v + 1]",
    // overloaded names: a constructor two `use`s give, chosen by type, and one left ambiguous
    "use Maybe.*\nuse Box.*\ndata Box = Just Int | Empty\nsize : Box -> Int\nsize (Just n) = n\nsize Empty = 0\nmaybeSize : Maybe Bool -> Int\nmaybeSize (Just b) = 1\nmaybeSize Nothing = 0\n(size (Just 2), maybeSize (Just True), Just 4)",
    // a function two modules give, chosen by its argument
    "module A where\n  @pub\n  size : Int -> Int\n  size n = n\nmodule B where\n  @pub\n  size : Bool -> Int\n  size b = if b then 1 else 0\nuse A (size)\nuse B (size)\n(size 3, size True)",
    // a function two modules give: none fitting, and one put off
    "module A where\n  @pub\n  size : Int -> Int\n  size n = n\nmodule B where\n  @pub\n  size : Bool -> Int\n  size b = if b then 1 else 0\nuse A (size)\nuse B (size)\nf = size\ng : String -> Int\ng s = size s\nh x = size x + 1",
    // overloaded names chosen together, and put off till ambiguous
    "module A where\n  @pub\n  data Box = Just Int | Empty\n  @pub\n  get : Box -> Int\n  get b = 0\nmodule B where\n  @pub\n  get : Maybe Int -> Int\n  get m = 1\nuse A (get)\nuse B (get)\nuse A.Box.*\nuse Maybe.*\n(get (Just 1), let y = Just 2 in get y, get Nothing)",
    // an overloaded constructor in a pattern, of a type it fits and one it does not
    "use Maybe.*\nuse Box.*\ndata Box = Just Int | Empty\nf : Box -> Int\nf x = case x of\n  Just n -> n\n  Nothing -> 0\ng : Int -> Int\ng x = case x of\n  Just n -> n\n  _ -> 0",
    // a field two records with a parameter share, chosen by the record it is of
    // (`P Int` is no `Q ?a`), of a field, of what a `let` names, and compared;
    // of something neither record, which no meaning fits, and of what nothing
    // is known of, which is ambiguous
    "record P (a : Type) = { key : a, x : Int }\nrecord Q (a : Type) = { key : a, y : Int }\n\nignore : {a : Type} -> a -> Int\nignore _ = 7\n\nf : P Int -> Int\nf p = ignore p.key\n\ng : Q Int -> Int\ng q = ignore q.key\n\ncmp : P Int -> Q Int -> Bool\ncmp p q = p.key == q.key\n\ndeep : P (Q Int) -> Int\ndeep p = ignore p.key.key\n\nlets : P Int -> Bool\nlets p = let q = p in p.key == q.key\n\n(f (P { key = 1, x = 2 }), g (Q { key = 3, y = 4 }))\n",
    "record P (a : Type) = { key : a, x : Int }\nrecord Q (a : Type) = { key : a, y : Int }\n\nignore : {a : Type} -> a -> Int\nignore _ = 7\n\nf1 : Int -> Int\nf1 n = ignore n.key\n\nf2 : Maybe Int -> Int\nf2 n = ignore n.key\n\nf3 : (Int -> Int) -> Int\nf3 n = ignore n.key\n\nh = \\p -> ignore p.key\n\n1\n",
    // a function two modules give, which differ only inside the list they take
    "module Ps where\n  @pub\n  record P (a : Type) = { px : a }\n  @pub\n  count : {a : Type} -> List (P a) -> a -> a\n  count _ n = n\nmodule Qs where\n  @pub\n  record Q (a : Type) = { qx : a }\n  @pub\n  count : {a : Type} -> List (Q a) -> a -> a\n  count _ n = n\nuse Ps (P, count)\nuse Qs (Q, count)\n\nignore : {a : Type} -> a -> Int\nignore _ = 7\n\nf : List (P Int) -> Int\nf ps = ignore (count ps 1)\n\nf Nil\n",
    // a field of a type still to be worked out, `Col ?p String`, which is no
    // mismatch: chosen where the record is known, ambiguous where it is not
    "use Expr.*\nuse Phase.*\n\ndata Expr a = Expr Int\ndata Phase = InQuery | Fetched\n\nCol : Phase -> Type -> Type\nCol InQuery a = Expr a\nCol Fetched a = a\n\nrecord User (p : Phase) = { name : Col p String, x : Int }\nrecord Order (p : Phase) = { name : Col p String, y : Int }\n\nasc : {a : Type} -> Expr a -> Int\nasc (Expr n) = n\n\nf : User InQuery -> Int\nf u = asc u.name\n\nby : (User InQuery -> Int) -> Int\nby g = g (User { name = Expr 5, x = 1 })\n\ng = \\u -> asc u.name\n\n(by f, by (\\u -> asc u.name))\n",
    // modules inside a file: their names qualified, effects and a nested module among them
    "module E where\n  effect Ask where\n    ask : () -> Int\n  data T = T Int\n  @pub\n  t : T\n  t = T 1\n  module F where\n    @pub\n    deep : Int\n    deep = 2\nuse E (t)\nuse E.F (deep)\n(t, deep, E.F.deep)",
    // a module's instance and constructors used outside it
    "module M where\n  data T = A | B\n  use T.*\n  flip : T -> T\n  flip A = B\n  flip B = A\n  instance Display T where\n    display x = \"t\"\nuse M (T, flip)\nuse M.T.*\n(flip A, display B)",
    // a row given to a type's effect parameter: `{Fs}` taken as a row, not
    // an implicit argument, and several, a tail and a tuple in an effect
    "effect Fs where\n  read : () -> Int\neffect St (s : Type) where\n  peek : () -> s\nrecord Box (e : Effect) = { run : () -> Int ! e }\na : Box {Fs}\na = Box { run = \\(u : ()) -> 1 }\neffect Reading = {Fs}\nb : Box Reading\nb = a\nc : Box {Fs, Console}\nc = Box { run = \\(u : ()) -> read () }\nd : {e : Effect} -> Box {St (Int, Bool) | e}\nd = Box { run = \\(u : ()) -> case peek () of\n  (n, _) -> n }\nf : Box {Int}\nf = a",
    // a row has one of each effect: two that cannot be one, written or
    // worked out, and two that can
    "effect St (s : Type) where\n  get : () -> s\n  put : s -> ()\nboth : () -> Int ! {St String, St Int}\nboth u = get {Int} () + 1\nmixed = \\(u : ()) -> if get {Bool} () then get {Int} () else 0\ntwo : {s t : Type} -> () -> () ! {St s, St t}\ntwo u = ()\nsame = \\(u : ()) -> let b = put (get ()) in get {Int} ()",
    // a function with tighter grades, or fewer effects, inside a data type
    // that holds what it is given; not inside a reference, nor one that
    // takes it left of an arrow
    "size : Int -> String -> Int\nsize n s = n\nm : Maybe (Int -> String -> Int)\nm = Just size\np : (String, Int -> String -> Int)\np = (\"size\", size)\nl : List (Int -> String -> Int)\nl = #[size, size]\nquiet : Int -> Int ! Log\nquiet n = n\nq : Maybe (Int -> Int ! {Log, Time})\nq = Just quiet\nr : () -> Ref (Int -> String -> Int) ! Mut\nr u = Std.Ref.new size\ndata Sink a = Sink (a -> Int)\ns : Sink ((n : [1] Int) -> Int)\ns = Sink (\\(f : (n : [1] Int) -> Int) -> f 1)\nt : Sink (Int -> Int)\nt = s",
    // a pure function passed to an effect-polymorphic one, in a body with
    // effects, where a data type's parameter is matched with its result
    "effect Ask where\n  ask : () -> Int\ndata Box a = Box a\nunbox : {a : Type} -> Box a -> a\nunbox (Box t) = t\ndata T = A | B\nmapMaybe : {a b : Type} -> (f : (a -> b ! e)) -> (m : Maybe a) -> Maybe b ! e\nmapMaybe f Nothing = Nothing\nmapMaybe f (Just x) = Just (f x)\ngiven : Maybe (Box T) -> Maybe (Box T)\ngiven m = m\ndirect : () -> Maybe T ! Ask\ndirect u = mapMaybe unbox (Just (Box T.A))\ncalled : () -> Maybe T ! Ask\ncalled u = mapMaybe unbox (given (Just (Box T.A)))",
    // matching after `let`s, each defined by the one before: evaluated again from their terms
    "look : String -> Result String () ! Fs\nlook s = if exists s then Ok () else Err s\nchain : String -> Bool -> Result String () ! Fs\nchain d0 quick =\n  let\n    d1 = if quick then d0 ++ d0 else d0\n    r1 = look d1\n    d2 = if quick then d1 ++ d1 else d1\n    r2 = look d2\n  in case r1 of\n    Err e -> Err e\n    Ok _ -> case r2 of\n      Err e -> Err (e ++ d2)\n      Ok u -> Ok u",
    // a recursion that says `! Div`, one of it with a parameter left to its body
    "h0 : Int -> Int\nh0 x = x + 1\nh1 : Int -> Int\nh1 x = h0 x + h0 (x + 1)\nh2 : Int -> Int\nh2 x = h1 x + h1 (x + 1)\nh3 : Int -> Int\nh3 x = h2 x + h2 (x + 1)\nloop : Int -> Int -> Int ! Div\nloop n acc = if n <= 0 then acc else step n (h3 acc)\nstep : Int -> Int -> Int ! Div\nstep n = loop (n - 1)\n1",
    // a recursion through a chain that never calls back, ending and not
    "h0 : Int -> Int\nh0 x = x + 1\nh1 : Int -> Int\nh1 x = h0 x + h0 (x + 1)\nh2 : Int -> Int\nh2 x = h1 x + h1 (x + 1)\nh3 : Int -> Int\nh3 x = h2 x + h2 (x + 1)\nloop : Int -> Int -> Int\nloop n acc = if n <= 0 then acc else loop (n - 1) (h3 acc)\n1",
    "h0 : Int -> Int\nh0 x = x + 1\nh1 : Int -> Int\nh1 x = h0 x + h0 (x + 1)\nh2 : Int -> Int\nh2 x = h1 x + h1 (x + 1)\nh3 : Int -> Int\nh3 x = h2 x + h2 (x + 1)\nloop : Int -> Int -> Int\nloop n acc = if n <= 0 then acc else loop n (h3 acc)\n1",
    // a recursion found wrong is not also said to go on; one that says
    // nothing, with a parameter left to its body, is
    "loop : Int -> Int ! Div\nloop n = loop (n + True)\nf : Int -> Int -> Int\nf n = g n\ng : Int -> Int -> Int\ng n m = f n m",
    // a handler's clause's parameters annotated, each held to its
    // operation's type and grade as a lambda's binder is to the function
    // type wanted: as it says, dropped where it allows it, the return
    // clause's and the resumption's too
    "effect Sink where\n  put : (x : [1] Int) -> Int\n  say : (s : [] String) -> (n : [0..1] Int) -> ()\n\nquiet : {a : Type} -> (() -> a ! Sink) -> a\nquiet act = handle act () with\n  return (r : a) -> r\n  put (x : [1] Int) (k : [1] (y : [1] Int) -> a) -> k x\n  say (s : String) (_ : [0..1] Int) k -> k ()\n\ngo : () -> Int\ngo u = quiet (\\v -> let w = say \"hi\" 3 in put 4)",
    // dropped where it does not: the grade is refused, and an argument
    // left unused at its operation's grade is
    "effect Sink where\n  put : (x : [1] Int) -> Int\n  say : (s : [] String) -> (n : [0..1] Int) -> ()\n\nquiet : {a : Type} -> (() -> a ! Sink) -> a\nquiet act = handle act () with\n  return r -> r\n  put (_ : [0] Int) k -> k 0\n  say s n k -> k ()",
    "effect Sink where\n  put : (x : [1] Int) -> Int\n  say : (s : [] String) -> (n : [0..1] Int) -> ()\n\nquiet : {a : Type} -> (() -> a ! Sink) -> a\nquiet act = handle act () with\n  return r -> r\n  put _ k -> k 0\n  say s n k -> k ()",
    "effect Sink where\n  put : (x : [1] Int) -> Int\n  say : (s : [] String) -> (n : [0..1] Int) -> ()\n\nquiet : {a : Type} -> (() -> a ! Sink) -> a\nquiet act = handle act () with\n  return r -> r\n  put x k -> k (x + x)\n  say s n k -> k ()",
    // the wrong type, the wrong grades for `return`, a type-level grade
    "effect Sink where\n  put : (x : [1] Int) -> Int\n  say : (s : [] String) -> (n : [0..1] Int) -> ()\n\nquiet : {a : Type} -> (() -> a ! Sink) -> a\nquiet act = handle act () with\n  return (r : [0] a) -> r\n  put (x : String) k -> k x\n  say (s : (0, 0) String) n k -> k ()",
    // the resumption's grade written: an exception, or resumed twice where
    // the operation does not allow it
    "effect Sink where\n  put : (x : [1] Int) -> Int\n  say : (s : [] String) -> (n : [0..1] Int) -> ()\n\nfail : {a : Type} -> (() -> a ! Sink) -> Result Int a\nfail act = handle act () with\n  return r -> Ok r\n  put x (k : [0] (y : [1] Int) -> Result Int a) -> Err x\n  say s n (k : [0] _) -> Err 0",
    "effect Sink where\n  put : (x : [1] Int) -> Int\n  say : (s : [] String) -> (n : [0..1] Int) -> ()\n\nquiet : {a : Type} -> (() -> a ! Sink) -> a\nquiet act = handle act () with\n  return r -> r\n  put x (k : [2] _) -> let y = k x in k x\n  say s n k -> k ()",
    // an operation whose argument's type mentions the one before
    "effect Pick where\n  pick : (t : Type) -> (x : [] t) -> t\n\nfirst : {a : Type} -> (() -> a ! Pick) -> a\nfirst act = handle act () with\n  return r -> r\n  pick (t : Type) (x : t) k -> k x\n\nwrong : {a : Type} -> (() -> a ! Pick) -> a\nwrong act = handle act () with\n  return r -> r\n  pick (t : Type) (x : Int) k -> k x",
    // the prelude's `Fs`, whose bytes a handler may drop
    "refuse : {a : Type} -> (() -> a ! Fs) -> a ! Fs\nrefuse act = handle act () with\n  return x -> x\n  readToString p k -> k (readToString p)\n  readBytes p k -> k (readBytes p)\n  writeString p t k -> k (writeString p t)\n  writeBytes p (_ : [] Array UInt8) k -> k (Err p)\n  appendString p t k -> k (appendString p t)\n  removeFile p k -> k (removeFile p)\n  createDir p k -> k (createDir p)\n  createDirAll p k -> k (createDirAll p)\n  removeDir p k -> k (removeDir p)\n  removeDirAll p k -> k (removeDirAll p)\n  rename a b k -> k (rename a b)\n  copy a b k -> k (copy a b)\n  listDir p k -> k (listDir p)\n  exists p k -> k (exists p)\n  isFile p k -> k (isFile p)\n  isDir p k -> k (isDir p)\n  metadata p k -> k (metadata p)",
    // a `let`'s value, worked out when a type asks for it: in the types after
    // it, under an overloaded `+` tried, refined by a `case`, and wrong
    "data Nat2 = Z2 | S2 Nat2\nuse Nat2.*\ndata Vec2 : Nat2 -> Type -> Type where\n  VNil : Vec2 Z2 a\n  VCons : a -> Vec2 n a -> Vec2 (S2 n) a\nuse Vec2.*\nOf : Bool -> Type\nOf True = Int\nOf False = String\ndata Box : Bool -> Type where\n  MkT : Box True\n  MkF : Box False\nuse Box.*\ntwo : Vec2 (S2 (S2 Z2)) Int\ntwo = let n = S2 Z2 in let v : Vec2 n Int = VCons 1 VNil in VCons 2 v\nty : Int -> Int\nty x = let T = Int in let y : T = x + 1 in y + (1 : T)\nboxed : (b : Bool) -> Box b -> Of b\nboxed b bx = let z = b in case bx of\n  MkT -> (3 : Of z)\n  MkF -> (\"s\" : Of z)\nbad : Vec2 (S2 Z2) Int\nbad = let n = S2 (S2 Z2) in let v : Vec2 n Int = VCons 1 (VCons 2 VNil) in v",
    // ...and what it was worked out to in a meaning of `Pick` tried and
    // given up (`T` as `Vec2 (S2 Z2) Int`, `q`'s length taken to be one) is
    // given up with it (`q` a lambda's, its type's unknown not `T`'s own)
    "use Nat2.*\nuse Vec2.*\nuse Proxy.*\nuse A.*\nuse B.*\ndata Nat2 = Z2 | S2 Nat2\ndata Vec2 : Nat2 -> Type -> Type where\n  VNil : Vec2 Z2 a\n  VCons : a -> Vec2 n a -> Vec2 (S2 n) a\ndata Proxy : Nat2 -> Type where\n  P : Proxy k\ndata A = Pick (Proxy (S2 Z2)) (Vec2 (S2 (S2 Z2)) Int)\ndata B = Pick (Proxy (S2 (S2 Z2))) (Vec2 (S2 (S2 Z2)) Int)\nVecOf : {k : [] Nat2} -> Proxy k -> Type\nVecOf {k} _ = Vec2 k Int\ng = (\\q -> let T = VecOf q in Pick q (VCons 1 (VCons 2 VNil) : T)) P\n1",
    // `@terminating` on a local definition (#349, `tests/decls.rs`): a
    // loop the checker cannot see end, vouched for, and refused without it;
    // in a `let`, on one line, in a program that is a `let` alone, and in an
    // instance method's `where`
    "fib : Int -> Int\nfib = loop 0 1\n  where\n    @terminating\n    loop : Int -> Int -> Int -> Int\n    loop a b i\n      | i == 0 = a\n      | otherwise = loop b (a + b) (i - 1)\n\nfib 10",
    "fib : Int -> Int\nfib = loop 0 1\n  where\n    loop : Int -> Int -> Int -> Int\n    loop a b i\n      | i == 0 = a\n      | otherwise = loop b (a + b) (i - 1)\n\nfib 10",
    "f : Int -> Int\nf n =\n  let @terminating\n      down : Int -> Int\n      down k = if k == 0 then 0 else down (k - 1)\n  in down n\n\nf 3",
    "f : Int -> Int\nf n = let @terminating down : Int -> Int; down k = if k == 0 then 0 else down (k - 1) in down n\n\nf 3",
    "let @terminating\n    down : Int -> Int\n    down k = if k == 0 then 0 else down (k - 1)\nin down 3",
    "trait Count (a : Type) where\n  count : a -> Int\n\ninstance Count Int where\n  count n = go n\n    where\n      @terminating\n      go : Int -> Int\n      go k = if k == 0 then 0 else 1 + go (k - 1)\n\ncount 4",
    // only for its own definition: not one beside it, not one of the same
    // name elsewhere, not one it goes round with; and one used in a type,
    // which is not unfolded
    "g : Int -> Int\ng n = h n\n  where\n    @terminating\n    h : Int -> Int\n    h k = k\n    loop : Int -> Int\n    loop k = loop (k - 1)\n\ng 1",
    "f : Int -> Int\nf n = go n\n  where\n    @terminating\n    go : Int -> Int\n    go k = if k == 0 then 0 else go (k - 1)\n\ng : Int -> Int\ng n = go n\n  where\n    go : Int -> Int\n    go k = go (k - 1)\n\ng 1",
    "f : Int -> Int\nf n = a n\n  where\n    @terminating\n    a : Int -> Int\n    a k = b (k - 1)\n    b : Int -> Int\n    b k = a (k + 1)\n\nf 1",
    "f : Int -> Int\nf n = x\n  where\n    @terminating\n    ty : Int -> Type\n    ty k = if k == 0 then Int else ty (k - 1)\n    x : ty 0\n    x = n\n\nf 1",
];

/// A type of natural numbers of a program's own (`tests/nats.rs`'s `OWN`):
/// its addition, one recursing on the other argument, a function that is
/// not addition though it looks like it, multiplication, equality, and a
/// vector whose constructors are written with the addition. What
/// [`NAT_CORNERS`] are written after.
const NATS: &str = "data N = Zz | Ss N\n\nuse N.*\n\nadd : N -> N -> N\nadd Zz m = m\nadd (Ss n) m = Ss (add n m)\n\naddR : N -> N -> N\naddR n Zz = n\naddR n (Ss m) = Ss (addR n m)\n\nfake : N -> N -> N\nfake Zz m = m\nfake (Ss n) m = Ss (Ss (fake n m))\n\nmul : N -> N -> N\nmul Zz m = Zz\nmul (Ss n) m = add m (mul n m)\n\ndata Same : {a : Type} -> a -> a -> Type where\n  Refl : {a : Type} -> {x : a} -> Same x x\n\nuse Same.*\n\ndata V : N -> Type where\n  VNil : V Zz\n  VCons : Int -> V n -> V (add n (Ss Zz))\n\nuse V.*\n\n";

/// Natural numbers in types, as numbers (`nats.rs`, `tests/nats.rs`), each
/// after [`NATS`]: checked as [`TYPE_CORNERS`] are, after them.
const NAT_CORNERS: &[&str] = &[
    // a successor is one more whichever way it is written
    "one : (n : N) -> Same (Ss n) (add n (Ss Zz))\none n = Refl\n\nother : (n : N) -> Same (add (Ss Zz) n) (add n (Ss Zz))\nother n = Refl\n\nright : (n : N) -> Same (addR n (Ss Zz)) (Ss n)\nright n = Refl\n\n()\n",
    // addition is commutative and associative; a sum of several atoms read back
    // with the addition found first (`add`, the first unique), whichever is written
    "comm : (n : N) -> (m : N) -> Same (add n m) (add m n)\ncomm n m = Refl\n\nassoc : (a : N) -> (b : N) -> (c : N) -> Same (add (add a b) c) (add a (add b c))\nassoc a b c = Refl\n\ntwice : (n : N) -> Same (add n n) (addR n n)\ntwice n = Refl\n\n()\n",
    "twice : (n : N) -> Same (addR n n) (add n n)\ntwice n = Refl\n\ncomm : (n : N) -> (m : N) -> Same (add n m) (addR m n)\ncomm n m = Refl\n\n()\n",
    // what is not addition is not taken for it; nor is multiplication normalised; `Ss n` is not `n`
    "bad : (n : N) -> (m : N) -> Same (fake n m) (fake m n)\nbad n m = Refl\n\n()\n",
    "bad : (n : N) -> (m : N) -> Same (mul n m) (mul m n)\nbad n m = Refl\n\n()\n",
    "bad : (n : N) -> Same (Ss n) n\nbad n = Refl\n\n()\n",
    // matching sees zero and successor of a sum
    "hd : {n : N} -> V (Ss n) -> Int\nhd (VCons x xs) = x\n\ntl : {n : N} -> V (add n (Ss Zz)) -> V n\ntl (VCons x xs) = xs\n\nnone : V Zz -> Int\nnone VNil = 0\n\nlen : {n : N} -> V n -> N\nlen VNil = Zz\nlen (VCons x xs) = Ss (len xs)\n\n()\n",
    // an index found by taking away what both sides have
    "two : V (Ss (Ss Zz))\ntwo = VCons 1 (VCons 2 VNil)\n\nthree : V (add (Ss Zz) (Ss (Ss Zz)))\nthree = VCons 0 two\n\n()\n",
    // literals in a data type's declaration, at a type of natural numbers and
    // at one that is not
    "data W : N -> Type where\n  W0 : W 0\n  W1 : W 1\n  W2 : W 2 -> W (add 1 1)\n\nuse W.*\n\nw : W (Ss Zz)\nw = W1\n\nw2 : W (Ss (Ss Zz))\nw2 = W2 (W2 W0)\n\n()\n",
    "data T3 = A3 | B3 | C3\n\nuse T3.*\n\ndata Q : T3 -> Type where\n  Q0 : Q 0\n\n()\n",
    // indices unified: `0 = n + 1` absurd, `0 = n + m` solved, `n = n + 1`
    // absurd, and `n = n + m` stuck
    "nope : V Zz -> Int\nnope VNil = 0\nnope (VCons x xs) impossible\n\ndata IsZ : N -> Type where\n  ItIs : IsZ Zz\n\nuse IsZ.*\n\nboth : (n : N) -> (m : N) -> IsZ (add n m) -> Same n m\nboth n m ItIs = Refl\n\nloopy : (n : N) -> Same n (Ss n) -> Int\nloopy n Refl impossible\n\n()\n",
    "stuck : (n : N) -> (m : N) -> Same n (add n m) -> Int\nstuck n m Refl = 0\n\n()\n",
    // a metavariable that is all one side has left, solved; one that is added
    // to itself, not
    "two : V (Ss (Ss Zz))\ntwo = VCons 1 (VCons 2 VNil)\n\nvtail : {n : N} -> V (Ss n) -> V n\nvtail (VCons x xs) = xs\n\nt1 : V (Ss Zz)\nt1 = vtail two\n\n()\n",
    "two : V (Ss (Ss Zz))\ntwo = VCons 1 (VCons 2 VNil)\n\ndbl : {n : N} -> V (add n n) -> Int\ndbl v = 0\n\nd2 : Int\nd2 = dbl two\n\n()\n",
    // a type family on a sum: stuck on atoms alone, chosen on one with a number
    "T : N -> Type\nT Zz = Int\nT (Ss k) = Bool\n\ntf : (n : N) -> (m : N) -> T (add n m) -> T (add m n)\ntf n m x = x\n\ntg : (n : N) -> T (Ss (add n Zz)) -> Bool\ntg n x = x\n\nth : (n : N) -> T (add n (Ss Zz)) -> Bool\nth n x = x\n\n()\n",
    // positivity through a sum
    "data P : N -> Type where\n  PZ : P Zz\n  PC : P (add n n) -> P (Ss n)\n\nuse P.*\n\ndata R (k : N) : N -> Type where\n  RC : R k (add k (Ss Zz))\n\ndata Bad : N -> Type where\n  BadC : (Bad (add n n) -> Int) -> Bad (Ss n)\n\n()\n",
    // a recursion judged with an addition of data in it, which adds
    "loop2 : N -> N\nloop2 Zz = add (Ss Zz) (Ss (Ss Zz))\nloop2 (Ss k) = loop2 k\n\ncount : N -> Int\ncount Zz = 0\ncount (Ss k) = 1 + count k\n\nbig : Int\nbig = count (add (Ss (Ss Zz)) (loop2 (Ss Zz)))\n\nbig\n",
    // a nested type indexed by a sum, shown
    "data P : N -> Type -> Type where\n  Zero : {a : Type} -> a -> P Zz a\n  Succ : {a : Type} -> {n : N} -> P n (a, a) -> P (add n (Ss Zz)) a\n\nuse P.*\n\nSucc (Succ (Zero ((1, 2), (3, 4))))\n",
    // sums of several atoms, each way round
    "f : {n : N} -> (m : N) -> V (add n m) -> V (add m n)\nf m v = v\n\ng : (n : N) -> V (add n (add n n)) -> V (add (add n n) n)\ng n v = v\n\n()\n",
    // a data type written with the prelude's `+` and literals, at a type whose
    // instances are the program's: declared after the hints
    // (`declare_hints_ahead`), the prelude's groups being in the module, and
    // its literals its constructors, `fromInt`'s group not reached yet (this
    // `fromInt` is not the constructors)
    "instance Add N where\n  (+) = add\n\nthree : Int -> N\nthree k = Ss (Ss (Ss Zz))\n\ninstance Integer N where\n  toInt n = 0\n  toFloat n = 0.0\n  fromInt = three\n\ndata U : N -> Type where\n  UNil : U 0\n  UCons : Int -> U n -> U (n + 1)\n\nuse U.*\n\none : U (Ss Zz)\none = UCons 1 UNil\n\n()\n",
    // ...and with no literal, the instance of `+` found all the same
    "instance Add N where\n  (+) = add\n\ndata U : N -> Type where\n  UNil : U Zz\n  UCons : Int -> U n -> U (n + Ss Zz)\n\nuse U.*\n\none : U (Ss Zz)\none = UCons 1 UNil\n\n()\n",
];

/// Views, `with` and `@match_pattern` (docs/VIEWS.md, `tests/views.rs`),
/// which the corpus has none of yet: checked as [`TYPE_CORNERS`] are, after
/// them; and lowered with the corpus (`boot_lowers_as_this_compiler_does`).
const VIEW_CORNERS: &[&str] = &[
    // parity and half (docs/VIEWS.md), and half spelt out with dot patterns
    "data Nat = Z | S Nat\n\nuse Nat.*\n\ndouble : Nat -> Nat\ndouble Z = Z\ndouble (S k) = S (S (double k))\n\ndata Parity : Nat -> Type where\n  Even : (k : Nat) -> Parity (double k)\n  Odd : (k : Nat) -> Parity (S (double k))\n\nuse Parity.*\n\nparity : (n : Nat) -> Parity n\nparity Z = Even Z\nparity (S Z) = Odd Z\nparity (S (S n)) with parity n\n  ... | Even k = Even (S k)\n  ... | Odd k = Odd (S k)\n\nhalf : Nat -> Nat\nhalf n with parity n\n  ... | Even k = k\n  ... | Odd k = k\n\n(half (S (S (S (S (S Z))))), half (S (S (S (S Z)))))",
    "data Nat = Z | S Nat\n\nuse Nat.*\n\ndouble : Nat -> Nat\ndouble Z = Z\ndouble (S k) = S (S (double k))\n\ndata Parity : Nat -> Type where\n  Even : (k : Nat) -> Parity (double k)\n  Odd : (k : Nat) -> Parity (S (double k))\n\nuse Parity.*\n\nparity : (n : Nat) -> Parity n\nparity Z = Even Z\nparity (S Z) = Odd Z\nparity (S (S n)) with parity n\n  ... | Even k = Even (S k)\n  ... | Odd k = Odd (S k)\n\nhalf : Nat -> Nat\nhalf n with parity n\n  half .(double k) | Even k = k\n  half .(S (double k)) | Odd k = k\n\nhalf (S (S (S Z)))",
    "data Nat = Z | S Nat\n\nuse Nat.*\n\ndouble : Nat -> Nat\ndouble Z = Z\ndouble (S k) = S (S (double k))\n\ndata Parity : Nat -> Type where\n  Even : (k : Nat) -> Parity (double k)\n  Odd : (k : Nat) -> Parity (S (double k))\n\nuse Parity.*\n\nparity : (n : Nat) -> Parity n\nparity Z = Even Z\nparity (S Z) = Odd Z\nparity (S (S n)) with parity n\n  ... | Even k = Even (S k)\n  ... | Odd k = Odd (S k)\n\nhalf : Nat -> Nat\nhalf n with parity n\n  half .(double k) | Even k = k\n  ... | Odd k = k",
    "data Nat = Z | S Nat\nuse Nat.*\n\ndouble : Nat -> Nat\ndouble Z = Z\ndouble (S k) = S (S (double k))\n\ndata Parity : Nat -> Type where\n  Even : (k : Nat) -> Parity (double k)\n  Odd : (k : Nat) -> Parity (S (double k))\nuse Parity.*\n\nparity : (n : Nat) -> Parity n\nparity Z = Even Z\nparity (S Z) = Odd Z\nparity (S (S n)) with parity n\n  ... | Even k = Even (S k)\n  ... | Odd k = Odd (S k)\n\nhalf : Nat -> Nat\nhalf n with parity n\n  half .(double k) | Even k = k\n  ... | Odd k = k",
    // what is matched abstracted from the goal; a variable matched where it is
    "data Nat = Z | S Nat\n\nuse Nat.*\n\nisZero : Nat -> Bool\nisZero Z = True\nisZero (S _) = False\n\ndata So : Bool -> Type where\n  Oh : So True\n\nuse So.*\n\ndata Dec : Bool -> Type where\n  Yes : So b -> Dec b\n  No : Dec b\n\nuse Dec.*\n\ndecide : (n : Nat) -> Dec (isZero n)\ndecide n with isZero n\n  ... | True = Yes Oh\n  ... | False = No\n\ncase decide Z of\n  Yes _ -> 1\n  No -> 0",
    "data Eq : Bool -> Bool -> Type where\n  Refl : Eq x x\n\nuse Eq.*\n\ndata So : Bool -> Type where\n  Oh : So True\n\nuse So.*\n\ncheck : (b : Bool) -> Eq b True -> So b\ncheck b p with b\n  ... | True = Oh\n  ... | False impossible\n\ncase check True Refl of\n  Oh -> 1",
    "data Nat = Z | S Nat\nuse Nat.*\nisZero : Nat -> Bool\nisZero Z = True\nisZero (S n) = False\ndata So : Bool -> Type where\n  Oh : So True\nuse So.*\ndata Dec : Bool -> Type where\n  Yes : So b -> Dec b\n  No : Dec b\nuse Dec.*\ndecide : (n : Nat) -> Dec (isZero n)\ndecide n with isZero n\n  ... | True = Yes Oh\n  ... | False = No\n\ndata Eq : Bool -> Bool -> Type where\n  Refl : Eq x x\nuse Eq.*\ncheck : (b : Bool) -> Eq b True -> So b\ncheck b p with b\n  ... | True = Oh\n  ... | False impossible\n\ncover : Nat -> Int\ncover n with isZero n\n  ... | True = 0\ncover _ = 1",
    // guards, `where` and nested `with`s; a `with` in a local definition
    "data Nat = Z | S Nat\n\nuse Nat.*\n\nisZero : Nat -> Bool\nisZero Z = True\nisZero (S _) = False\n\nclassify : Nat -> Int\nclassify n with isZero n\n  ... | True = 0\n  ... | False\n    | m > 3 = 1\n    | otherwise = 2\n    where m = 5\n\nboth : Nat -> Nat -> Int\nboth a b with isZero a\n  ... | True with isZero b\n    both a b | True | True = 1\n    ... | False = 2\n  ... | False = 3\n\n(classify Z, classify (S Z), both Z Z, both Z (S Z), both (S Z) Z)",
    "data Nat = Z | S Nat\n\nuse Nat.*\n\nisZero : Nat -> Bool\nisZero Z = True\nisZero (S _) = False\n\nf : Nat -> Int\nf n = go n\n  where\n    go : Nat -> Int\n    go x with isZero x\n      ... | True = 10\n      ... | False = 20\n\nf (S Z)",
    "isZero : Int -> Bool\nisZero n = n == 0\n\nf : Int -> Bool -> Int\nf n b with isZero n\n  f n b | True with b\n    f n b | True | True = 1\n    ... | False = 2\n  ... | False = 3\n\ng : Bool -> Bool -> Int\ng a b with a\n  ... | True\n    | b = 0\n    | otherwise = 1\n    where c = 2\n  ... | False = 2\n\nh : Int -> Int\nh n = go n\n  where\n    go : Int -> Int\n    go x with isZero x\n      ... | True = 10\n      ... | False = 20",
    // cases covered among the equations under a `with`; one no case reaches; too few patterns, too many
    "data Nat = Z | S Nat\n\nuse Nat.*\n\nisZero : Nat -> Bool\nisZero Z = True\nisZero (S _) = False\n\nf : Nat -> Int\nf n with isZero n\n  ... | True = 0\nf _ = 1",
    "data Nat = Z | S Nat\n\nuse Nat.*\n\nisZero : Nat -> Bool\nisZero Z = True\nisZero (S _) = False\n\nf : Nat -> Nat -> Int\nf n m with isZero n\n  f n m | True = 0\n  f n m | False = 1\n  f n m | True = 2",
    "data Nat = Z | S Nat\n\nuse Nat.*\n\nisZero : Nat -> Bool\nisZero Z = True\nisZero (S _) = False\n\nf : Nat -> Nat -> Int\nf n m with isZero n\n  f n | True = 0\n  ... | False = 1",
    "data Nat = Z | S Nat\n\nuse Nat.*\n\nisZero : Nat -> Bool\nisZero Z = True\nisZero (S _) = False\n\nf : Nat -> Int\nf n with isZero n\n  f n m | True = 0\n  ... | False = 1",
    "isZero : Int -> Bool\nisZero n = n == 0\nf : Int -> Int -> Int\nf n m with isZero n\n  f n | True = 0\n  ... | False = 1",
    "isZero : Int -> Bool\nisZero n = n == 0\nf : Int -> Int\nf n with isZero n\n  g n | True = 0\n  ... | False = 1",
    // an implicit parent pattern, left out; a misplaced one
    "f : {a : Type} -> a -> Bool -> Int\nf {a} x b with b\n  f {a} x b | True = 1\n  f x b | False = 2\ng : Int -> Bool -> Int\ng x b with b\n  g {x} b | True = 1\n  ... | False = 2",
    // a linear scrutinee also used on the right; an effectful scrutinee, and a definition with effects
    "data Nat = Z | S Nat\n\nuse Nat.*\n\nisZero : Nat -> Bool\nisZero Z = True\nisZero (S _) = False\n\nf : (n : [1] Nat) -> Nat\nf n with isZero n\n  ... | True = n\n  ... | False = n\ng : (n : [1] Nat) -> Int\ng n with isZero n\n  ... | True = 1\n  ... | False = 0",
    "effect Ask where\n  ask : () -> Bool\n\nf : Int -> Int ! Ask\nf n with ask ()\n  ... | True = 1\n  ... | False = 2\nhere : Bool ! Ask\nhere = ask ()\ng : Int -> Int ! Ask\ng n with here\n  ... | True = n\n  ... | False = 0",
    // `@match_pattern`: names, a literal, an implicit argument; in a `case`; covering its cases; a local variable hiding one
    "data Nat = Z | S Nat\n\nuse Nat.*\n\n@match_pattern\ntwo : Nat\ntwo = S (S Z)\n\n@match_pattern\nsucc2 : Nat -> Nat\nsucc2 n = S (S n)\n\n@match_pattern\nsingle : a -> List a\nsingle x = x :: Nil\n\n@match_pattern\nten : Int\nten = 10\n\nname : Nat -> String\nname Z = \"zero\"\nname (S Z) = \"one\"\nname two = \"two\"\nname (succ2 n) = \"many\"\n\nonly : List Int -> Int\nonly (single x) = x\nonly _ = 0\n\nisTen : Int -> Bool\nisTen ten = True\nisTen _ = False\n\n(name two, name (succ2 (succ2 Z)), only #[7], isTen 10)",
    "data Nat = Z | S Nat\n\nuse Nat.*\n\n@match_pattern\ntwo : Nat\ntwo = S (S Z)\n\n@match_pattern\nsucc2 : Nat -> Nat\nsucc2 n = S (S n)\n\n@match_pattern\nsingle : a -> List a\nsingle x = x :: Nil\n\n@match_pattern\nten : Int\nten = 10\n\npick : Nat -> Nat\npick n = case n of\n  succ2 two -> two\n  _ -> succ2 Z\n\n(pick (S (S (S (S Z)))), pick Z)",
    "data Nat = Z | S Nat\n\nuse Nat.*\n\n@match_pattern\ntwo : Nat\ntwo = S (S Z)\n\n@match_pattern\nsucc2 : Nat -> Nat\nsucc2 n = S (S n)\n\n@match_pattern\nsingle : a -> List a\nsingle x = x :: Nil\n\n@match_pattern\nten : Int\nten = 10\n\nname : Nat -> String\nname Z = \"zero\"\nname two = \"two\"",
    "data Nat = Z | S Nat\n\nuse Nat.*\n\n@match_pattern\ntwo : Nat\ntwo = S (S Z)\n\n@match_pattern\nsucc2 : Nat -> Nat\nsucc2 n = S (S n)\n\n@match_pattern\nsingle : a -> List a\nsingle x = x :: Nil\n\n@match_pattern\nten : Int\nten = 10\n\nf : Nat -> Nat\nf = \\two -> case Z of\n  two -> S two\n\nf Z",
    "data Nat = Z | S Nat\nuse Nat.*\n\n@match_pattern\ntwo : Nat\ntwo = S (S Z)\n\n@match_pattern\nsucc2 : Nat -> Nat\nsucc2 n = S (S n)\n\nname : Nat -> String\nname Z = \"zero\"\nname (S Z) = \"one\"\nname two = \"two\"\nname (succ2 n) = \"many\"",
    // the three that do not unfold
    "data Nat = Z | S Nat\n\nuse Nat.*\n\n@match_pattern\ntwo : Nat\ntwo = S (S Z)\n\n@match_pattern\nsucc2 : Nat -> Nat\nsucc2 n = S (S n)\n\n@match_pattern\nsingle : a -> List a\nsingle x = x :: Nil\n\n@match_pattern\nten : Int\nten = 10\n\n@match_pattern\nbump : Int -> Int\nbump n = n + 1\n\n@match_pattern\nfirst : a -> a -> a\nfirst x y = x\n\nb : Int -> Int\nb (bump n) = n\nb _ = 0\n\nc : Int -> Int\nc (first x y) = x\nc _ = 0\n\nd : Nat -> Int\nd (two Z) = 1\nd _ = 0",
    "data Nat = Z | S Nat\nuse Nat.*\n@match_pattern\ntwo : Nat\ntwo = S (S Z)\n@match_pattern\nbump : Int -> Int\nbump n = n + 1\n@match_pattern\nfirst : a -> a -> a\nfirst x y = x\nb : Int -> Int\nb (bump n) = n\nb _ = 0\nc : Int -> Int\nc (first x y) = x\nc _ = 0\nd : Nat -> Int\nd (two Z) = 1\nd _ = 0\ne : Nat -> String\ne Z = \"zero\"\ne two = \"two\"",
    // under a `with`; Bool-valued; qualified; an argument twice, swapped, nested
    "data Nat = Z | S Nat\n\nuse Nat.*\n\n@match_pattern\ntwo : Nat\ntwo = S (S Z)\n\n@match_pattern\nsucc2 : Nat -> Nat\nsucc2 n = S (S n)\n\n@match_pattern\nsingle : a -> List a\nsingle x = x :: Nil\n\n@match_pattern\nten : Int\nten = 10\n\nisZero : Nat -> Bool\nisZero Z = True\nisZero (S _) = False\n\nf : Nat -> Int\nf n with isZero n\n  ... | True = 0\n  f two | False = 2\n  f (succ2 m) | False = 3\n  ... | False = 1\ng : Nat -> Int\ng n with n\n  ... | two = 2\n  ... | succ2 m = 3\n  ... | _ = 0",
    "@match_pattern\nyes : Bool\nyes = True\nf : Bool -> Int\nf yes = 1\nf False = 0\ng : Bool -> Int\ng b = case b of\n  yes -> 1\n  _ -> 0\nh : Int -> Int\nh n = case n of\n  yes -> 1\n  _ -> 0",
    "module M where\n  @pub\n  data N = Z | S N\n  @pub\n  @match_pattern\n  two : N\n  two = N.S (N.S N.Z)\nuse M (N)\nf : N -> Int\nf M.two = 2\nf _ = 0",
    "module M where\n  @pub\n  data N = Z | S N\n  @pub\n  @match_pattern\n  two : N\n  two = N.S (N.S N.Z)\nuse M (N)\nf : N -> Int\nf M.two = 2\nf _ = 0",
    "data Nat = Z | S Nat\n\nuse Nat.*\n\n@match_pattern\ntwice : Nat -> Nat\ntwice n = S n\n@match_pattern\nboth : Nat -> Nat -> (Nat, Nat)\nboth a b = (b, a)\n@match_pattern\ndup : Nat -> (Nat, Nat)\ndup a = (a, a)\n@match_pattern\nlen : {a : Type} -> List a -> Int\nlen xs = 3\nf : (Nat, Nat) -> Nat\nf (both x y) = x\nf (dup x) = x\ng : Nat -> Nat\ng (twice (twice n)) = n\ng _ = Z",
    // a scrutinee that does not check; patterns before the `|` that split further; a `with` on an implicit argument, and on the argument itself; on a pair
    "f : Int -> Int\nf n with 1 + True\n  ... | x = 1",
    "data Nat = Z | S Nat\n\nuse Nat.*\n\nisZero : Nat -> Bool\nisZero Z = True\nisZero (S _) = False\n\nf : Nat -> Nat -> Int\nf Z m = 0\nf (S n) m with isZero m\n  f (S n) m | True = 1\n  f (S Z) m | False = 2\n  f (S (S k)) m | False = 3",
    "data Nat = Z | S Nat\n\nuse Nat.*\n\ndata Vec : Nat -> Type -> Type where\n  VNil : Vec Z a\n  VCons : a -> Vec n a -> Vec (S n) a\nuse Vec.*\nlen : {n : Nat} -> {a : Type} -> Vec n a -> Nat\nlen {n} xs with n\n  ... | Z = Z\n  ... | S m = S m\nhd : {a : Type} -> {n : Nat} -> Vec (S n) a -> a\nhd xs with xs\n  ... | VCons y ys = y",
    "data Nat = Z | S Nat\n\nuse Nat.*\n\nisZero : Nat -> Bool\nisZero Z = True\nisZero (S _) = False\n\nf : Nat -> Int\nf n with (isZero n, n)\n  ... | (True, _) = 0\n  ... | (False, Z) = 1\n  ... | (False, S _) = 2",
    // a match pattern that unfolds to a sum (`nats.rs`): seen as the
    // successor it is
    "data N = Zz | Ss N\n\nuse N.*\n\nadd : N -> N -> N\nadd Zz m = m\nadd (Ss n) m = Ss (add n m)\n\n@match_pattern\nsucc1 : N -> N\nsucc1 n = add n (Ss Zz)\n\nname : N -> String\nname Zz = \"zero\"\nname (succ1 k) = \"more\"\n\nname (Ss Zz)\n",
];

/// The natives of mutable arrays, as `Std.Collections.Mut.Array` declares
/// them, and its functions, for a corner checked as a module of Std.
const MARRAY: &str = "@native\nMArray : Type -> Type\n@native\nmarrayNew : {a : Type} -> Int -> (x : [] a) -> MArray a\n@native\nmarrayLen : {a : Type} -> MArray a -> (Int [], MArray a)\n@native\nmarraySet : {a : Type} -> MArray a -> Int -> (x : [] a) -> MArray a\n@native\nmarrayFreeze : {a : Type} -> MArray a -> Array a\nnew : {a : Type} -> Int -> (x : [] a) -> MArray a\nnew n x = marrayNew n x\nwrite : {a : Type} -> MArray a -> Int -> (x : [] a) -> MArray a\nwrite m i x = marraySet m i x\nfreeze : {a : Type} -> MArray a -> Array a\nfreeze m = marrayFreeze m\n";

/// Linear types, which only Std can make (`MArray` is a native), checked as
/// a module of Std: each corner after [`MARRAY`]. A value of one used
/// twice, given to what may share it, boxed, at the top; a data type
/// holding one, matched; one used twice only once its type is known.
const STD_CORNERS: &[&str] = &[
    // used once each time, threaded through
    "fill : MArray Int -> Int -> MArray Int\nfill m n = write (write m 0 n) 1 n\nfirst : Array Int\nfirst = freeze (fill (new 2 0) 7)\nlen : MArray Int -> (Int [], MArray Int)\nlen m = marrayLen m",
    // used twice, directly and through a let
    "twice : MArray Int -> (Array Int, Array Int)\ntwice m = (freeze m, freeze m)\nlater : () -> (Array Int, Array Int)\nlater u = let m = new 2 0 in (freeze (write m 0 1), freeze m)",
    // given for a type parameter of something that may share it, or not
    "dup : {a : Type} -> (x : [] a) -> (a, a)\ndup x = (x, x)\nbad1 : () -> (MArray Int, MArray Int)\nbad1 u = dup (new 2 0)\nbad2 : () -> Ref (MArray Int) ! Mut\nbad2 u = Std.Ref.new (new 2 0)\nok1 : () -> Maybe (MArray Int)\nok1 u = Just (new 1 0)\nok2 : () -> List (MArray Int)\nok2 u = new 1 0 :: new 2 0 :: Nil\nbad3 : (MArray Int, MArray Int)\nbad3 = dup {MArray Int} (new 1 0)",
    // a data type holding one, linear itself; matched, its other fields copied
    "data Grid = Grid (MArray Int) Int\nuse Grid.*\npoke : (g : Grid) -> Grid\npoke (Grid m n) = Grid (write m 0 n) (n + n)\ndone : (g : Grid) -> Array Int\ndone (Grid m n) = freeze m\nshared : () -> Array Int\nshared u = let g = poke (Grid (new 2 0) 7) in let h = g in done h\nbad : () -> (Grid, Grid)\nbad u = let g = Grid (new 1 0) 0 in (g, g)\nboth : Grid -> (Array Int, Array Int)\nboth g = case g of\n  Grid m n -> (freeze m, freeze m)\ndone (poke (poke (Grid (new 2 0) 7)))",
    // boxed, to be used more often
    "boxed : MArray Int -> (MArray Int) []\nboxed m = [m]\nlater : () -> Int\nlater u = let b = [new 1 0] in 0",
    // a definition of a linear type at the top: of a library, and of a program
    "x : Int\nx = 1\ngrid : MArray Int\ngrid = new 1 0",
    "grid : MArray Int\ngrid = new 1 0\n(freeze grid, freeze grid)",
    "grid : MArray Int\ngrid = new 1 0\nalso : Array Int\nalso = freeze grid\nfreeze grid",
    "grid : MArray Int\ngrid = new 1 0\nalso : Array Int\nalso = freeze grid\n(also, freeze grid)",
    "grid : MArray Int\ngrid = new 1 0\nmain : () -> () ! Console\nmain u = let a = freeze grid in writeLine \"x\"",
    // used twice, which is found to matter only once its type is known
    "f : Int -> (Array Int, Array Int)\nf n =\n  let dup = \\x -> (x, x)\n   in case dup (new 2 0) of\n        (a, b) -> (freeze a, freeze b)",
    "g : Int -> (Array Int, Array Int)\ng n = let p = (\\y -> (y, y)) (new 1 0) in case p of\n  (a, b) -> (freeze a, freeze b)",
    // an array of linear values is linear
    "xs : (n : Int) -> Array (MArray Int)\nxs n = #[new 1 0;]\nf : (ys : [] Array (MArray Int)) -> (ok : [0] InBounds 0 (Std.Collections.Array.length ys)) -> (Array Int, Array Int)\nf ys ok = (freeze (write (Std.Collections.Array.atProved ys 0 ok) 0 1), freeze (Std.Collections.Array.atProved ys 0 ok))",
    // a pair of one and a number, matched: the number as often as wanted
    "split : (MArray Int, Int) -> (Array Int, Int)\nsplit p = case p of\n  (m, n) -> (freeze m, n + n)\nagain : (MArray Int, Int) -> (Array Int, Array Int)\nagain p = case p of\n  (m, n) -> (freeze m, freeze m)",
    // a parameter of a linear type given a grade, and one in a `@linear` module
    "many : (m : [] MArray Int) -> (Array Int, Array Int)\nmany m = (freeze m, freeze m)\nnone : (m : [0] MArray Int) -> Int\nnone m = 1\nonce : (m : [1] MArray Int) -> Int\nonce m = 1",
    "@linear\nkeep : (n : Int) -> MArray Int -> MArray Int\nkeep n m = write m n n\ndrop : MArray Int -> Int\ndrop m = 0",
    // what C may call uses what it uses, once, or more often
    "grid : MArray Int\ngrid = new 1 0\n@export\nsize : Int -> Int\nsize n = Std.Collections.Array.length (freeze grid)",
    "grid : MArray Int\ngrid = new 1 0\n@export\nsize : Int -> Int\nsize n = Std.Collections.Array.length (freeze grid)\n@export\nagain : Int -> Int\nagain n = Std.Collections.Array.length (freeze grid)",
];

/// Natives in a module that is not Std's, unknown natives, and natives of
/// the wrong type, in Std.
const NATIVE_CORNERS: &[&str] = &[
    "@native\nfoo : Int\n@native\nmarrayGet : Int -> Int\n@native\nnewRef : {a : Type} -> a -> Ref a\n@native\nTVar : Int\n@native\nWhat : Type -> Type\nx : Int\nx = 1",
];

/// Compact regions' natives, as Std.Compact declares them, and `make`.
const COMPACT: &str = "@native\nCompact : Type -> Type\n@native\ncompact : {a : Type} -> (x : [] a) -> Compact a\n@native\ngetCompact : {a : Type} -> (c : Compact a) -> a\n@native\ncompactAdd : {a : Type} -> {b : Type} -> (c : Compact a) -> (x : [] b) -> Compact b\n@native\ncompactSize : {a : Type} -> (c : Compact a) -> Int\nmake : {a : Type} -> (x : [] a) -> Compact a\nmake x = compact x\n";

/// Compact regions (`compact.rs`), checked as a module of Std: each corner
/// after [`COMPACT`] (two bring `MArray`'s natives of their own). What a
/// region may hold, given directly or for the type parameter of a function
/// that compacts one; what is not checked (`getCompact`, `compactSize`).
const COMPACT_CORNERS: &[&str] = &[
    // s00_natives_ok: 0 Uncompactable
    "x : Int\nx = compactSize (compact (1 :: Nil))\ny : Compact Int\ny = compactAdd (compact True) 2\nz : Int\nz = getCompact (compact 3)",
    // s01_fun: 2 Uncompactable
    "x : Compact (Int -> Int)\nx = compact (\\y -> y)\nw : Compact (Int -> Int)\nw = compactAdd (compact 1) (\\y -> y)",
    // s02_marray: 1 Uncompactable
    "@native\nMArray : Type -> Type\n@native\nmarrayNew : {a : Type} -> Int -> (x : [] a) -> MArray a\n@native\nmarrayFreeze : {a : Type} -> MArray a -> Array a\nx : () -> Compact (MArray Int)\nx u = make (marrayNew 1 0)",
    // s03_marray_in_data: 1 Uncompactable
    "@native\nMArray : Type -> Type\n@native\nmarrayNew : {a : Type} -> Int -> (x : [] a) -> MArray a\n@native\nmarrayFreeze : {a : Type} -> MArray a -> Array a\ndata G = G (MArray Int)\nx : (g : [] G) -> Compact G\nx g = make g",
    // s04_ref_task_chan_tvar: 4 Uncompactable
    "a : (r : [] Ref Int) -> Compact (Ref Int)\na r = make r\nb : (t : [] Task Int) -> Compact (Task Int)\nb t = make t\nc : (ch : [] Channel Int) -> Compact (Channel Int)\nc ch = make ch\nd : (v : [] TVar Int) -> Compact (TVar Int)\nd v = make v",
    // s05_generic_wrap: 1 Uncompactable
    "data Box a = Box a\nboxed : {a : Type} -> (x : [] a) -> Compact (Box a)\nboxed x = make (Box x)\nbad : Compact (Box (Int -> Int))\nbad = boxed (\\y -> y)\nok : Compact (Box Int)\nok = boxed 1",
    // s06_rec_and_index: 2 Uncompactable
    "data T a = Leaf | Node a (T a)\nuse T.*\nok : Compact (T Int)\nok = make Leaf\nbad : Compact (T (Int -> Int))\nbad = make Leaf\ndata U = U0 | U1 (Int -> Int) U\nuse U.*\nbad2 : Compact U\nbad2 = make U0",
    // s07_get_add_no_check: 0 Uncompactable
    "g : (c : Compact (Int -> Int)) -> Int -> Int\ng c = getCompact c\ns : (c : Compact (Int -> Int)) -> Int\ns c = compactSize c\na : (c : Compact (Int -> Int)) -> Compact Int\na c = compactAdd c 1",
    // s08_nested_compact_result: 1 Uncompactable
    "twice : {a : Type} -> (x : [] a) -> Compact (Compact a)\ntwice x = make (make x)\nbad : Compact (Compact (Int -> Int))\nbad = twice (\\y -> y)",
    // s09_pair_result: 1 Uncompactable
    "both : {a : Type} -> (x : [] a) -> (Compact a, Compact a)\nboth x = (make x, make x)\nbad : (Compact (Int -> Int), Compact (Int -> Int))\nbad = both (\\y -> y)",
];

#[test]
fn boot_checks_linear_types_as_this_compiler_does() {
    let mut programs: Vec<(String, String)> =
        STD_CORNERS.iter().enumerate().map(|(i, src)| (format!("std-corner-{i:02}"), format!("{MARRAY}{src}"))).collect();
    programs.extend(NATIVE_CORNERS.iter().enumerate().map(|(i, src)| (format!("native-corner-{i:02}"), src.to_string())));
    programs.extend(COMPACT_CORNERS.iter().enumerate().map(|(i, src)| (format!("compact-corner-{i:02}"), format!("{COMPACT}{src}"))));
    // and Std's own modules, each as if alone (those that use another
    // module of Std's are an error to both)
    let repo = repo();
    let mut files = Vec::new();
    idl_files(&repo.join("lib/Std"), &mut files);
    files.sort();
    for f in files {
        let name = f.strip_prefix(&repo).unwrap_or(&f).to_string_lossy().replace(['/', '\\'], "-");
        let text = std::fs::read_to_string(&f).unwrap().replace("\r\n", "\n");
        programs.push((name.trim_end_matches(".idl").to_string(), text));
    }
    agree_on(
        boot(),
        &["types", "--cfg", cfg_key(), "--std", "--with", "_Std.txt"],
        &borrowed(&std_files()),
        &programs,
        |src| typed_std(src),
        |d| renumbered_by(d, '?'),
    );
}

/// The holes in the checker the tests of `soundness.rs`,
/// `soundness_ends.rs` and `soundness_nested.rs` close, which the corpus
/// has none of: what an alternative, a handler's clause or a `let` leaves
/// of effects told by what is bound in it; an instance not seen to end, and
/// a call made of what a function throws away; and a recursion inside
/// another, known by what is around it, in a type and in what it shows.
/// Checked as [`TYPE_CORNERS`] are, after them.
const SOUNDNESS_CORNERS: &[&str] = &[
    // an effect that names what is bound inside (`soundness.rs`)
    "effect State (s : Type) where\n  get : () -> s\n  put : s -> ()\n\ndata Pack : Type 1 where\n  Mk : {t : Type} -> t -> (t -> Int) -> Pack\n\nuse Pack.*\n\nf : Pack -> Pack -> Int\nf p q = (handle ((case p of Mk x g -> let u = put x in 1) + (case q of Mk y g -> g (get ()))) with\n  return x -> \\s -> x\n  get _ k -> \\s -> k s s\n  put s k -> \\r -> k () s) 0\n\nf (Mk 7 (\\n -> n)) (Mk \"hello\" Std.String.byteLength)\n",
    "effect Ask where\n  ask : () -> Int\n\ndata Run : Type 1 where\n  Go : {e : Effect} -> (() -> Int ! e) -> Run\n\nf : Run -> Int\nf r = case r of Run.Go g -> g ()\n\nf (Run.Go (\\u -> ask ()))\n",
    "effect Ask where\n  ask : () -> Int\n\ndata Same : Int -> Int -> Type where\n  Refl : {x : Int} -> Same x x\n\nf : () -> Int ! Ask\nf u = let [n] = [ask ()] in let [m] = [ask ()] in let p = (Same.Refl : Same n m) in m - n\n\nhandle f () with\n  ask _ k -> k 1\n",
    "effect At (n : Int) where\n  at : () -> Int\n\neffect Pick where\n  pick : Int -> Int\n\nf : () -> Int\nf u = handle (handle pick 3 with\n    pick n k -> at {n} ()) with\n  at _ k -> 1\n\nf ()\n",
    "effect Ask where\n  ask : () -> Int\n\ndata Same : Int -> Int -> Type where\n  Refl : {x : Int} -> Same x x\n\nf : () -> Int ! Ask\nf u = let p = (let [n] = ([ask ()] : Int []) in (Same.Refl : Same n n)) in 1\n\nhandle f () with\n  ask _ k -> k 1\n",
    "effect Exn (e : Type) where\n  throw : {a : Type} -> e -> a\n\ndata Pack : Type 1 where\n  Mk : {t : Type} -> t -> Pack\n\nuse Pack.*\n\npack : Int -> Pack\npack n = Mk \"hello\"\n\nf : Pack -> Int\nf p = handle (case p of Mk x -> throw Nothing) with\n  throw e k -> case e of { Nothing -> 1; Just n -> n + 1 }\n\nf (pack 0)\n",
    "effect Ask where\n  ask : () -> Int\n\ndata Run : Type 1 where\n  Go : {e : Effect} -> (() -> Int ! e) -> Run\n\nf : Run -> Int\nf r = handle (case r of Run.Go g -> g ()) with\n  ask _ k -> k 1\n\nf (Run.Go (\\u -> ask ()))\n",
    "effect Exn (e : Type) where\n  throw : {a : Type} -> e -> a\n\ndata Pack : Type 1 where\n  Mk : {t : Type} -> t -> Pack\n\nuse Pack.*\n\npack : Int -> Pack\npack n = Mk \"hello\"\n\nf : Pack -> Int\nf p = handle (1 + (let (Mk x) = pack 1 in throw x)) with\n  throw e k -> k e\n\nf (pack 0)\n",
    "effect At (n : Int) where\n  at : () -> Int\n\nf : (Int, Int) -> Int\nf p = handle ((\\(a, b) -> at {a} ()) p) with\n  at _ k -> 1\n\nf (1, 2)\n",
    // instances not seen to end, and calls thrown away (`soundness_ends.rs`)
    "trait Two (a : Type) where\n  one : a -> Int\n  two : a -> Int\n  one x = two x\n  two x = one x\n\ninstance Two Int where\n",
    "data Void\n\ndata N = Z | S N\n\nuse N.*\n\ntrait Magic (a : Type) where\n  magic : Int -> a\n\ntrait Down (a : Type) where\n  down : a -> Void\n\ntrait Run (a : Type) where\n  run : a -> Int ! Div\n\nloop : N -> Int ! Div\nloop n = run n\n\ninstance Run N where\n  run n = loop n\n",
    "data N = Z | S N\n\nuse N.*\n\ncall : {b : Type} -> (N -> b) -> N -> b\ncall k n = go n\n  where\n    go : N -> b\n    go Z = k (S n)\n    go (S m) = go m\n\nf : N -> Int\nf Z = 0\nf (S n) = call f n\n",
    "data N = Z | S N\n\nuse N.*\n\nfirst : {a b : Type} -> a -> b -> a\nfirst x y = x\n\nf : N -> Int\nf Z = 0\nf (S n) = first 3 (f (S n))\n",
    "data Void\n\ndata N = Z | S N\n\nuse N.*\n\ntrait Magic (a : Type) where\n  magic : Int -> a\n\ntrait Down (a : Type) where\n  down : a -> Void\n\ncall : {a b : Type} -> N -> (a -> b) -> a -> b\ncall Z f x = f x\ncall (S n) f x = call n f x\n\neach : {a b : Type} -> (a -> b) -> List a -> List b\neach f Nil = Nil\neach f (x :: xs) = f x :: each f xs\n\njoin : List String -> String\njoin Nil = \"\"\njoin (x :: xs) = x ++ join xs\n\ncall2 : {a b : Type} -> N -> (a -> a -> b) -> a -> a -> b\ncall2 Z f x y = f y y\ncall2 (S n) f x y = call2 n f y x\n\ntrait P (a : Type) where\n  p : a -> a -> Int\n\ninstance P N where\n  p (S a) (S b) = call2 Z p a (S b)\n  p a b = 0\n",
    "data Void\n\ndata N = Z | S N\n\nuse N.*\n\ntrait Magic (a : Type) where\n  magic : Int -> a\n\ntrait Down (a : Type) where\n  down : a -> Void\n\nf : Int -> Void\nf n = magic n\n\ninstance Magic Void where\n  magic n = f n\n",
    "data Void\n\ndata N = Z | S N\n\nuse N.*\n\ntrait Magic (a : Type) where\n  magic : Int -> a\n\ntrait Down (a : Type) where\n  down : a -> Void\n\n@terminating\ninstance Magic Void where\n  magic n = magic n\n",
    "data Void\n\ndata N = Z | S N\n\nuse N.*\n\ntrait Magic (a : Type) where\n  magic : Int -> a\n\ntrait Down (a : Type) where\n  down : a -> Void\n\ndata A = A B\n\ndata B = B A\n\ninstance Down A where\n  down a = down (B.B a)\n\ninstance Down B where\n  down b = down (A.A b)\n",
    "data Void\n\ndata N = Z | S N\n\nuse N.*\n\ntrait Magic (a : Type) where\n  magic : Int -> a\n\ntrait Down (a : Type) where\n  down : a -> Void\n\ntrait Eq (a : Type) where\n  eq : a -> a -> Bool\n\ntrait Eq a => Cmp (a : Type) where\n  cmp : a -> a -> Int\n  same : a -> a -> Bool\n  same x y = eq x y\n\ninstance Eq N where\n  eq x y = cmp x y == 0\n\ninstance Cmp N where\n  cmp Z Z = 0\n  cmp (S a) (S b) = cmp a b\n  cmp a b = 1\n",
    "data Void\n\ndata N = Z | S N\n\nuse N.*\n\ntrait Magic (a : Type) where\n  magic : Int -> a\n\ntrait Down (a : Type) where\n  down : a -> Void\n\ntrait M (a : Type) where\n  m : a -> N -> Int\n\ninstance M Int where\n  m x n = go n\n    where\n      go : N -> Int\n      go Z = x\n      go (S k) = 1 + m x n\n",
    "trait Run (a : Type) where\n  run : a -> Int ! Div\n\ninstance Run Int where\n  run n = run n\n",
    "data Void\n\ndata N = Z | S N\n\nuse N.*\n\ntrait Magic (a : Type) where\n  magic : Int -> a\n\ntrait Down (a : Type) where\n  down : a -> Void\n\n@terminating\ninstance mv : Magic Void where\n  magic n = magic @{mv} n\n",
    "data N = Z | S N\n\nuse N.*\n\ndata T = L | P T T\n\nside : N -> (T, T) -> Int\nside Z (a, b) = f a + f b\nside (S n) p = side n p\n\nf : T -> Int\nf T.L = 0\nf (T.P a b) = side (S Z) (a, T.L)\n",
    "trait Run (a : Type) where\n  run : a -> Int ! Div\n\ninstance Run Int where\n  run n = go n\n    where\n      go : Int -> Int ! Div\n      go k = run k\n",
    "trait Show (a : Type) where\n  show : a -> String\n\ninstance Show Int where\n  show n = showInt n\n\ninstance Show a => Show (List a) where\n  show Nil = \"\"\n  show (x :: xs) = show x ++ show xs\n\ndata A = A (List B)\n\ndata B = B (List A)\n\ninstance Show A where\n  show (A.A bs) = show bs\n\ninstance Show B where\n  show b = show (A.A (b :: Nil) :: Nil)\n",
    "data N = Z | S N\n\nuse N.*\n\ndata T = L | P T T\n\nside : N -> (T, T) -> Int\nside Z (a, b) = f a + f b\nside (S n) p = side n p\n\nf : T -> Int\nf T.L = 0\nf (T.P a b) = side (S Z) (b, b)\n",
    "data N = Z | S N\n\nuse N.*\n\ndata T = L | P T T\n\nside : N -> (T, T) -> Int\nside Z (a, b) = f a + f b\nside (S n) p = side n p\n\nf : T -> Int\nf T.L = 0\nf (T.P a b) = side (S Z) (a, b)\n",
    // a call thrown away by an equation a match chooses (`soundness_ends.rs`)
    "g : Bool -> Int -> Int\ng True x = 3\ng False x = x\n\nf : List Int -> Int\nf Nil = 0\nf (x :: xs) = g True (f (x :: xs))\n",
    "data P = P Int Int\n\nfirst : P -> Int\nfirst (P.P a b) = a\n\nf : List Int -> Int\nf Nil = 0\nf (x :: xs) = first (P.P 3 (f (x :: xs)))\n",
    "later : Bool -> Int -> Int\nlater True = \\x -> 3\nlater False = \\x -> x\n\nf : List Int -> Int\nf Nil = 0\nf (x :: xs) = later True (f (x :: xs))\n",
    "orElse : Int -> Maybe Int -> Int\norElse d Nothing = d\norElse d (Just x) = x\n\nf : List Int -> Int\nf Nil = 0\nf (x :: xs) = orElse (f (x :: xs)) (Just 3)\n",
    "g : Bool -> Int -> Int\ng True x = 3\ng False x = x\n\nf : List Int -> Int\nf Nil = 0\nf (x :: xs) = g True (g False (f (x :: xs)))\n",
    "g : Bool -> Int -> Int\ng True x = 3\ng False x = x\n\nrecord R = { yes : Bool }\n\nr : Bool -> R\nr b = R { yes = b }\n\npick : R -> Int -> Int\npick r x = g r.yes x\n\nf : List Int -> Int\nf Nil = 0\nf (x :: xs) = pick (r True) (f (x :: xs))\n",
    "g : Bool -> Int -> Int\ng True x = 3\ng False x = x\n\nh : (Int -> Int) -> Int\nh k = 3\n\nf : List Int -> Int\nf Nil = 0\nf (x :: xs) = h (\\y -> g True (f xs))\n",
    // a recursion inside another, known by what is around it (`soundness_nested.rs`)
    "data Void\n\ndata Nat2 = Z | S Nat2\n\nuse Nat2.*\n\ndata Same : {a : Type} -> a -> a -> Type where\n  Refl : {a : Type} -> {x : a} -> Same x x\n\ndata T = A | B | C\n\nuse T.*\n\ntrait Num2 (a : Type) where\n  num : Nat2\n\ninstance ia : Num2 Int where\n  num = Z\n\ninstance ib : Num2 Int where\n  num = S Z\n\ntrait Tr (a : Type) where\n  base : a -> Nat2\n  f : a -> Nat2 -> Nat2\n  f x m = let { g : Nat2 -> Nat2; g Z = base x; g (S k) = g k } in g m\n\ninstance Tr T where\n  base _ = Z\n\ninstance Tr Nat2 where\n  base _ = S Z\n\ne : (m : Nat2) -> Same (f A m) (f Z m)\ne m = Same.Refl\n",
    "data Void\n\ndata Nat2 = Z | S Nat2\n\nuse Nat2.*\n\nap : (Nat2 -> Void) -> Nat2 -> Void\nap k n = go n\n  where\n    go : Nat2 -> Void\n    go Z = k n\n    go (S m) = go m\n\nf : Nat2 -> Void\nf n = ap f n\n",
    "data Void\n\ndata Nat2 = Z | S Nat2\n\nuse Nat2.*\n\ndata Same : {a : Type} -> a -> a -> Type where\n  Refl : {a : Type} -> {x : a} -> Same x x\n\nf : Nat2 -> Nat2 -> Nat2\nf n m = let { g : Nat2 -> Nat2; g Z = n; g (S k) = g k } in g m\n\ne : (m : Nat2) -> Same (f Z m) (f (S Z) m)\ne m = Same.Refl\n",
    "data Void\n\ndata Nat2 = Z | S Nat2\n\nuse Nat2.*\n\ndata Same : {a : Type} -> a -> a -> Type where\n  Refl : {a : Type} -> {x : a} -> Same x x\n\ndata Sg : Nat2 -> Type where\n  Sg : {t : Nat2} -> (r : Nat2) -> Same r t -> Sg t\n\neffect Choose where\n  @many flip : () -> Nat2\n\ncall : {a b : Type} -> Nat2 -> (a -> b) -> a -> b\ncall Z f x = f x\ncall (S n) f x = call n f x\n\nr = handle (let n = flip () in let { g : Nat2 -> Nat2; g Z = n; g (S m) = call m g m } in Sg.Sg (g Z) Same.Refl) with\n  return x -> (x, 0)\n  flip _ k -> case k Z of { (a, u) -> case k (S Z) of { (b, w) -> (a, 1) } }\n\ncase r of { (a, b) -> b }\n",
    "data Void\n\ndata Nat2 = Z | S Nat2\n\nuse Nat2.*\n\ndata D : Type where\n  MkD : let { f : Nat2 -> Type; f Z = D; f (S m) = f m } in (n : Nat2) -> f n -> D\n",
    "data Void\n\ndata Nat2 = Z | S Nat2\n\nuse Nat2.*\n\ndata Same : {a : Type} -> a -> a -> Type where\n  Refl : {a : Type} -> {x : a} -> Same x x\n\ndata Sg : Nat2 -> Type where\n  Sg : {t : Nat2} -> (r : Nat2) -> Same r t -> Sg t\n\neffect Choose where\n  @many flip : () -> Nat2\n\ncall : {a b : Type} -> Nat2 -> (a -> b) -> a -> b\ncall Z f x = f x\ncall (S n) f x = call n f x\n\ncase (handle (let n = flip () in let { g : Nat2 -> Nat2; g Z = n; g (S m) = call m g m } in Sg.Sg (g Z) Same.Refl) with\n  return x -> (x, 0)\n  flip _ k -> case k Z of { (a, u) -> case k (S Z) of { (b, w) -> (a, 1) } }\n) of { (a, b) -> b }\n",
    "data Void\n\ndata Nat2 = Z | S Nat2\n\nuse Nat2.*\n\ndata Same : {a : Type} -> a -> a -> Type where\n  Refl : {a : Type} -> {x : a} -> Same x x\n\ndata T = A | B | C\n\nuse T.*\n\ntrait Num2 (a : Type) where\n  num : Nat2\n\ninstance ia : Num2 Int where\n  num = Z\n\ninstance ib : Num2 Int where\n  num = S Z\n\ntrait Tr (a : Type) where\n  base : a -> Nat2\n  f : a -> Nat2 -> Nat2\n  f x m = let { g : Nat2 -> Nat2; g Z = base x; g (S k) = g k } in g m\n\ninstance Tr T where\n  base _ = Z\n\ninstance Tr Nat2 where\n  base _ = S Z\n\ne : (m : Nat2) -> Same (f A m) (f A m)\ne m = Same.Refl\n",
    "data Void\n\ndata Nat2 = Z | S Nat2\n\nuse Nat2.*\n\neffect E where\n  get : let { f : Nat2 -> Type; f Z = (() -> Void ! E) -> Void; f (S m) = f m } in (n : Nat2) -> f n -> Void\n",
    "data Void\n\ndata Nat2 = Z | S Nat2\n\nuse Nat2.*\n\ndata Same : {a : Type} -> a -> a -> Type where\n  Refl : {a : Type} -> {x : a} -> Same x x\n\ndata Sg : Nat2 -> Type where\n  Sg : {t : Nat2} -> (r : Nat2) -> Same r t -> Sg t\n\neffect Choose where\n  @many flip : () -> Nat2\n\ncall : {a b : Type} -> Nat2 -> (a -> b) -> a -> b\ncall Z f x = f x\ncall (S n) f x = call n f x\n\nf : () -> Int\nf u = case (handle (let n = flip () in let { g : Nat2 -> Nat2; g Z = n; g (S m) = g m } in Sg.Sg (g Z) Same.Refl) with\n  return x -> (x, 0)\n  flip _ k -> case k Z of { (a, u) -> case k (S Z) of { (b, w) -> (a, 1) } }\n) of { (a, b) -> b }\n",
];

#[test]
fn boot_checks_the_corners_as_this_compiler_does() {
    let programs: Vec<(String, String)> = TYPE_CORNERS
        .iter()
        .chain(VIEW_CORNERS)
        .map(|src| src.to_string())
        .chain(NAT_CORNERS.iter().map(|src| format!("{NATS}{src}")))
        .chain(SOUNDNESS_CORNERS.iter().map(|src| src.to_string()))
        .chain(CODATA_CORNERS.iter().map(|src| src.to_string()))
        .enumerate()
        .map(|(i, src)| (format!("corner-{i:02}"), src))
        .collect();
    agree_on(
        boot(),
        &["types", "--cfg", cfg_key(), "--with", "_Std.txt"],
        &borrowed(&std_files()),
        &programs,
        |src| typed(src),
        |d| renumbered_by(d, '?'),
    );
}

/// Programs Rust's checker handles in a fraction of a second, which IdyllBoot/'s
/// took exponentially long over, or for ever, before it shared what it
/// works out as Rust's does: each a name, and the program.
///
/// - `chain-K`: `hk x = h(k-1) x + h(k-1) (x + 1)`, `K` deep, each argument
///   evaluated where nothing looks at it (`elab.rs`'s `apply_to`);
/// - `calls-chain-K`: a recursion that calls it, whose body the termination
///   check makes normal (`consing`: `2^K` parts as a tree, `K^2` shared);
/// - `nested-D`: eight recursions through `h x = x * x + x` nested `D` deep,
///   `3^D` as a tree (`sharing`);
/// - `matching-D`: matching on a pair of one such, which refines the
///   definitions after what it learns (`matching.rs`'s `refine`);
/// - `spin`: a recursion that calls a count to a billion and a list of
///   thousands, data of literals the check leaves uncomputed (`judging`),
///   and `judged`: recursions whose bounds and steps are such data, worked
///   out after all (`termination.rs`'s `number`);
/// - `strings-N`: a list literal of `N` strings, quadratic when each tail
///   was evaluated (`apply_to`);
/// - `let-K`, `where-K`, `case-K`, `if-K`: a call of the chain bound by a
///   `let` (or a `where`), and matched on by a `case` (or an `if`), which
///   lowering binds by a `let` of its own: its value, `2^K` stuck `+`s, was
///   worked out where it was bound, which nothing asks for
///   (`Env::push_delayed`).
fn shared_programs() -> Vec<(String, String)> {
    let chain = |k: usize| {
        (1..=k).fold("h0 : Int -> Int\nh0 x = x + 1\n\n".to_string(), |s, i| {
            format!("{s}h{i} : Int -> Int\nh{i} x = h{} x + h{} (x + 1)\n\n", i - 1, i - 1)
        })
    };
    let calls = |k: usize| format!("{}loop : Int -> Int -> Int\nloop n acc = if n <= 0 then acc else loop (n - 1) (h{k} acc)\n\n1\n", chain(k));
    let deep = |depth: usize, t: &str| (0..depth).fold(t.to_string(), |inner, _| format!("h ({inner})"));
    let nested = |depth: usize| {
        let h = deep(depth, "toFloat n");
        let f = |k: usize| format!("f{k} : (n : Int) -> Float\nf{k} n = if n <= 0 then 0.0 else {h} + f{k} (n - 1)\n\n");
        format!("h : Float -> Float\nh x = x * x + x\n\n{}floor (f0 0)\n", (0..8).map(f).collect::<String>())
    };
    let matching = |depth: usize| {
        let a = deep(depth, "t");
        let g = |k: usize| {
            format!(
                "g{k} : (p : Bool) -> (t : Float) -> Float\ng{k} p t =\n  let a = {a} in\n  let goal = if p then (a, t) else (t, a) in\n  \
                 case goal of\n    (x, y) -> x + y\n\n"
            )
        };
        format!("h : Float -> Float\nh x = x * x + x\n\n{}floor (g0 False 0.0)\n", (0..8).map(g).collect::<String>())
    };
    let spin = "counting : (i : Int) -> (n : Int) -> List Int\ncounting i n = if i < n then i :: counting (i + 1) n else Nil\n\n\
                spin : (n : Int) -> Int\nspin n = if n <= 0 then 0 else spin (n - 1)\n\n\
                len : List Int -> Int\nlen Nil = 0\nlen (_ :: rest) = 1 + len rest\n\n\
                f : (n : Int) -> Int\nf n = if n <= 0 then 0 else spin 1000000000 + len (counting 0 13440) + f (n - 1)\n\nf 0\n";
    let judged = "len : List Int -> Int\nlen Nil = 0\nlen (_ :: rest) = 1 + len rest\n\n\
                  table : List Int\ntable = #[3, 1, 4, 1, 5]\n\n\
                  up : (i : Int) -> Int\nup i = if i < len table then up (i + 1) else i\n\n\
                  down : (n : Int) -> Int\ndown n = if n <= len table then n else down (n - len table)\n\n\
                  never : (n : Int) -> Int\nnever n = if len table == 0 then never (n + 1) else n\n\n\
                  wrong : (i : Int) -> Int\nwrong i = if len table < i then wrong (i + 1) else i\n\n\
                  data IEq : Int -> Int -> Type where\n  IRefl : IEq x x\n\nuse IEq.*\n\n\
                  a : IEq (up 0) 5\na = IRefl\n\nb : IEq (down 12) 2\nb = IRefl\n\nc : IEq (never 7) 7\nc = IRefl\n\nd : IEq (wrong 0) 0\nd = IRefl\n";
    let strings = |n: usize| format!("xs : List String\nxs = #[{}]\n", (0..n).map(|i| format!("\"s{i}\"")).collect::<Vec<_>>().join(", "));
    let bound = |k: usize, body: &str| format!("{}{}\n1\n", chain(k), body.replace("hK", &format!("h{k}")));
    vec![
        ("chain-22".to_string(), format!("{}1\n", chain(22))),
        ("calls-chain-22".to_string(), calls(22)),
        ("nested-14".to_string(), nested(14)),
        ("matching-14".to_string(), matching(14)),
        ("spin".to_string(), spin.to_string()),
        ("judged".to_string(), judged.to_string()),
        ("strings-8000".to_string(), strings(8000)),
        ("let-20".to_string(), bound(20, "g : Int -> Int\ng x = let y = hK x in y\n")),
        ("where-20".to_string(), bound(20, "g : Int -> Int\ng x = y\n  where y = hK x\n")),
        ("case-20".to_string(), bound(20, "g : Int -> Int\ng x = case hK x of\n  0 -> 1\n  n -> n\n")),
        ("if-20".to_string(), bound(20, "g : Int -> Int\ng x = if hK x == 0 then 1 else 2\n")),
    ]
}

/// Each of [`shared_programs`] checked by IdyllBoot/ within a bound far above
/// what it takes (under a second) and below what it took when it spelled
/// them out (many minutes, or for ever); and then as this compiler checks
/// it. They are checked in one run, since a run checks Std first, which
/// takes a minute or more: IdyllBoot/ names each program as it comes to it
/// (`== <file>`), so one that regresses is named, and stopped.
#[test]
fn boot_checks_what_is_shared_in_time_as_this_compiler_does() {
    let programs = shared_programs();
    let theirs = boot().and_then(|exe| dumps_in(&checked_in_time(&exe, &programs), &programs));
    agree_with("types", theirs, &programs, |src| typed(src), |d| renumbered_by(d, '?'));
}

/// What IdyllBoot/ writes of `programs` checked with Std, each in no more than
/// two minutes.
fn checked_in_time(exe: &std::path::Path, programs: &[(String, String)]) -> String {
    use std::io::BufRead;
    use std::sync::mpsc::{channel, RecvTimeoutError};
    use std::time::{Duration, Instant};
    let dir = std::env::temp_dir().join(format!("idyll-boot-shared-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a directory for the programs");
    for (file, text) in std_files() {
        std::fs::write(dir.join(file), text).expect("Std written");
    }
    let files: Vec<String> = programs.iter().map(|(name, _)| format!("{name}.idl")).collect();
    for (file, (_, src)) in files.iter().zip(programs) {
        std::fs::write(dir.join(file), src).expect("a program written");
    }
    let mut child = Command::new(exe)
        .args(["types", "--cfg", cfg_key(), "--with", "_Std.txt"])
        .args(&files)
        .current_dir(&dir)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("IdyllBoot/ starts");
    let out = std::io::BufReader::new(child.stdout.take().expect("its output"));
    let (say, said) = channel();
    std::thread::spawn(move || out.lines().map_while(Result::ok).try_for_each(|line| say.send(line)));
    let mut text = String::new();
    // what it is on, since when, and for how long it may be
    let (mut on, mut since, mut most) = ("Std".to_string(), Instant::now(), Duration::from_secs(900));
    loop {
        match said.recv_timeout(most.saturating_sub(since.elapsed())) {
            Ok(line) => {
                if let Some(file) = line.strip_prefix("== ").filter(|f| files.iter().any(|g| g == f)) {
                    eprintln!("{on}: {:.2?}", since.elapsed());
                    (on, since, most) = (file.to_string(), Instant::now(), Duration::from_secs(120));
                }
                text.push_str(&line);
                text.push('\n');
            }
            // (its output has ended, and so has it)
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = std::fs::remove_dir_all(&dir);
                panic!("IdyllBoot/ took more than {most:?} to check {on}, which it shares as Rust's checker does");
            }
        }
    }
    let status = child.wait().expect("IdyllBoot/ is waited for");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(status.success(), "IdyllBoot/ failed ({status}) on {on}");
    text
}

/// What the corpus has few of, of a program checked with Std as its
/// dependency: Std's transparent definitions computing in its types, its
/// instances found by a search, its records built and read, its effects
/// handled, its traits' defaults, its sequences; Std's names with several
/// meanings, paths into it, aliases, what it does not make `@pub`; instances
/// of its traits for its types (orphans) or for what it has one for
/// (overlaps); and `@export`.
const PACKAGE_CORNERS: &[&str] = &[
    // transparent definitions of Std's computing in a program's types, its proofs used, one that does not hold
    "use Std.Num.Nat (Nat, plus, double, plusZero, plusComm)\nuse Std.Num.Nat.Nat.*\nuse Std.Eq (Eq)\nuse Std.Eq.Eq.*\ntwo : Nat\ntwo = S (S Z)\np : Eq (plus two two) (S (S (S (S Z))))\np = Refl\nq : Eq (double two) (plus two two)\nq = Refl\nr : (n : Nat) -> Eq (n + Z) n\nr n = plusZero n\ns : (n : Nat) -> (m : Nat) -> Eq (m + n) (n + m)\ns n m = plusComm m n\nbad : Eq (plus two Z) Z\nbad = Refl",
    // its instances, found by a search: of its own traits, and of the prelude's for its types; and one there is none of
    "use Std.Cmp (Ord, compare, min, max, clamp)\nuse Std.Ordering (Ordering)\nuse Std.Num.Nat (Nat)\nuse Std.Num.Nat.Nat.*\nuse Std.Hash (Hash, hash)\na : Int\na = min 3 4\nb : Nat\nb = max Z (S Z)\nc : Ordering\nc = compare \"a\" \"b\"\nd : Bool\nd = S Z < Z\ne : Nat\ne = S Z + S (S Z)\nf : Int\nf = hash 'x'\ng : Bool\ng = clamp True False True\nh : Nat\nh = 3\nclamp 1 9 (hash 5)",
    // its records, built, read and updated, and matched
    "use Std.Bench (BenchConfig)\ncfg : BenchConfig\ncfg = BenchConfig { warmupNanos = 1, sampleNanos = 2, samples = 3 }\nn : Int\nn = cfg.samples + cfg.warmupNanos\nm : BenchConfig\nm = { cfg | samples = 4 }\nk : BenchConfig -> Int\nk (BenchConfig { samples = s }) = s",
    // its effects: performed, handled by its handlers and by hand, and left unhandled
    "use Std.State (State, get, put, modify)\nuse Std.State as State\nuse Std.Exn (Exn, throw)\ncounter : () -> Int ! State Int\ncounter u = let _ = modify (\\x -> x + 1) in get ()\nrun : (Int, Int)\nrun = State.run 0 counter\nby : Int\nby = handle counter () with\n  return x -> x\n  get u k -> k 5\n  put s k -> k ()\nfails : Int -> Int ! Exn String\nfails n = if n < 0 then throw \"negative\" else n\nloose : Int\nloose = fails 3\ncounter ()",
    // its sequences: a `@seq` type's literal and pattern, and a `Sequence` instance's
    "use Std.Num.Nat (Nat)\nuse Std.Num.Nat.Nat.*\nuse Std.Collections.Vec (Vec, head)\nuse Std.Collections.Vector (Vector)\nthree : Vec (S (S (S Z))) Int\nthree = #[1, 2, 3]\nfirst : Int\nfirst = head three\nsecond : Vec (S (S Z)) Int -> Int\nsecond #[a, b] = b\nv : Vector Int\nv = #[1, 2, 3]\nwrong : Vec (S Z) Int\nwrong = #[1, 2]",
    // names two of its modules give, chosen by type; paths into it, written in full and through an alias; its constructors brought by a glob
    "use Std.Collections.List (map)\nuse Std.Maybe (map, withDefault)\nuse Std.Collections.Map as M\nuse Std.Num.Nat.Nat.*\nxs : List Int\nxs = map (\\x -> x + 1) (1 :: 2 :: Nil)\nmx : Maybe Int\nmx = map (\\x -> x + 1) (Just 1)\nboth : Int\nboth = withDefault 0 (map (\\x -> x) Nothing)\ntable : M.Map Int String\ntable = M.insert 1 \"one\" M.empty\nfound : Maybe String\nfound = M.lookup 1 table\nn : Std.Num.Nat.Nat\nn = Std.Num.Nat.plus (S Z) Z\nambiguous = map",
    // a function of an array and one of a list, chosen by which it is given
    "use Std.Collections.List (length)\nuse Std.Collections.Array (length)\n\nofArray : Array String -> Int\nofArray xs = length xs\n\nofList : List String -> Int\nofList xs = length xs\n\n(ofArray #[\"a\"; \"b\"], ofList (\"c\" :: Nil))\n",
    // what Std does not make `@pub`
    "use Std.Hash (intHash)\nx : Int\nx = intHash 1",
    // a module of Std's named as Std's own root's
    "use Std (Std)\nx : Int\nx = 1",
    // instances of Std's traits: for a type of the program's, for one of the prelude's (an orphan), and for one Std has one for
    "use Std.Cmp (Ord, compare)\nuse Std.Hash (Hash, hash)\nuse Std.Ordering (Ordering)\nuse Std.Ordering.Ordering.*\ndata Colour = Red | Green\nuse Colour.*\neqC : Colour -> Colour -> Bool\neqC a b = True\nltC : Colour -> Colour -> Bool\nltC a b = False\ninstance PartialEq Colour where\n  (==) = eqC\ninstance PartialOrd Colour where\n  (<) = ltC\ninstance Ord Colour where\n  compare = \\a b -> Equal\ninstance Hash Colour where\n  hash = \\c -> 0\ninstance Hash Bool where\n  hash = \\b -> 2\ninstance Hash Int where\n  hash = \\n -> n\nc : Ordering\nc = compare Red Green",
    // a trait's method given by an instance of the program's with its default left out
    "use Std.Num.Bits (Bits, bitAnd, popCount)\nx : Int\nx = popCount (bitAnd 12 10)\ny : Int8\ny = bitAnd 3 5",
    // `@export`: what C may call, and what it may not, beside a program's Std
    "use Std.Num.Nat (Nat)\n@export\ninc : Int -> Int\ninc n = n + 1\n@export(c_twice)\ntwice : (x : Int) -> Bool -> UInt8\ntwice x b = 1\n@export\ncounts : Int -> () -> Char\ncounts n u = 'c'\n@export\nbad1 : String -> Int\nbad1 s = 1\n@export\nbad2 : {a : Type} -> a -> Int\nbad2 x = 1\n@export\nbad3 : Int -> Nat\nbad3 n = Std.Num.Nat.Nat.Z\n@export\nbad4 : Int\nbad4 = 3\n@export\nconsole : Int -> () ! Console\nconsole n = writeLine \"x\"",
    // its definitions with effects at the top, and `main` with its effects
    "use Std.State (State, get, run)\nuse Std.Console (println)\nmain : () -> () ! Console\nmain u = println \"hi\"\nhere : Int ! State Int\nhere = get ()",
    // compact regions (`Std.Compact`): what one may hold, given directly, through a
    // function that compacts what it is given, through a data type's fields (Std's
    // own, an indexed one, a recursive one); and what is fine
    // w00_ok_list: 0 Uncompactable
    "use Std.Compact (Compact, make, get, add, size)\nx : Int\nx = size (make (1 :: 2 :: Nil))\ny : List Int\ny = get (make (1 :: Nil))",
    // w01_fun: 1 Uncompactable
    "Std.Compact.make (\\(x : Int) -> x + 1)",
    // w02_just_fun: 1 Uncompactable
    "Std.Compact.make (Just (\\(x : Int) -> x))",
    // w03_ref: 1 Uncompactable
    "f : () -> Std.Compact.Compact (List (Ref Int)) ! Mut\nf u = Std.Compact.make (Std.Ref.new 1 :: Nil)\n\nf ()",
    // w04_add_fun: 1 Uncompactable
    "Std.Compact.add (Std.Compact.make 1) (\\(x : Int) -> x)",
    // w05_box_caller: 1 Uncompactable
    "data Box a = Box a\n\nboxed : {a : Type} -> (x : [] a) -> Std.Compact.Compact (Box a)\nboxed x = Std.Compact.make (Box x)\n\nboxed (\\(y : Int) -> y)",
    // w06_hashmap_fun: 1 Uncompactable
    "use Std.Collections.HashMap as HashMap\n\nStd.Compact.make (HashMap.insert 1 (\\(x : Int) -> x) HashMap.empty)",
    // w07_ok_tuple: 0 Uncompactable
    "Std.Compact.get (Std.Compact.make (#[1; 2], \"x\", 'c', 1.5))",
    // w08_sized_generic: 0 Uncompactable
    "data Box a = Box a\n\nsized : {a : Type} -> (x : [] a) -> Int\nsized x = Std.Compact.size (Std.Compact.make (Box x))\n\nf : () -> Int ! Mut\nf u = sized (Std.Ref.new 1)\n\nf ()",
    // w09_nested_ok: 0 Uncompactable
    "use Std.Compact (Compact, make, get, add, size)\ninner : Compact (List Int)\ninner = make (1 :: Nil)\nouter : Compact (Compact (List Int), String)\nouter = make (inner, \"l\")",
    // w10_rec_data: 1 Uncompactable
    "use Std.Compact (Compact, make, get, add, size)\ndata T = Leaf | Node (Int -> Int) T\nuse T.*\nx : Compact T\nx = make Leaf",
    // w11_phantom: 0 Uncompactable
    "use Std.Compact (Compact, make, get, add, size)\ndata Ph a = Ph Int\nuse Ph.*\nx : Compact (Ph (Int -> Int))\nx = make (Ph 1)",
    // w12_array_fun: 1 Uncompactable
    "use Std.Compact (Compact, make, get, add, size)\nx : Compact (Array (Int -> Int))\nx = make #[\\y -> y;]",
    // w13_tuple_result: 1 Uncompactable
    "use Std.Compact (Compact, make, get, add, size)\npairUp : {a : Type} -> (x : [] a) -> (Compact a, Int)\npairUp x = (make x, 1)\nz : (Compact (Int -> Int), Int)\nz = pairUp (\\y -> y)",
    // w14_list_result: 1 Uncompactable
    "use Std.Compact (Compact, make, get, add, size)\nmany : {a : Type} -> (x : [] a) -> List (Compact a)\nmany x = make x :: Nil\nz : List (Compact (Int -> Int))\nz = many (\\y -> y)",
    // w15_curried: 1 Uncompactable
    "use Std.Compact (Compact, make, get, add, size)\nmk : {a : Type} -> Int -> (x : [] a) -> Compact a\nmk n x = make x\nz : Compact (Int -> Int)\nz = mk 1 (\\y -> y)",
    // w16_compact_of_list_a: 1 Uncompactable
    "use Std.Compact (Compact, make, get, add, size)\nwrap : {a : Type} -> (x : [] a) -> Compact (List a)\nwrap x = make (x :: Nil)\nz : Compact (List (Int -> Int))\nz = wrap (\\y -> y)",
    // w17_indexed: 1 Uncompactable
    "use Std.Compact (Compact, make, get, add, size)\ndata V : Int -> Type -> Type where\n  VNil : V 0 a\n  VCons : a -> V n a -> V (n + 1) a\nuse V.*\nz : Compact (V 1 (Int -> Int))\nz = make (VCons (\\y -> y) VNil)",
    // w18_record_fun: 1 Uncompactable
    "use Std.Compact (Compact, make, get, add, size)\nrecord R = { f : Int -> Int, n : Int }\nz : Compact R\nz = make (R { f = \\y -> y, n = 1 })",
    // w19_effect_result: 1 Uncompactable
    "use Std.Compact (Compact, make, get, add, size)\nmkE : {a : Type} -> (x : [] a) -> Compact a ! Console\nmkE x = let _ = writeLine \"x\" in make x\nmain : () -> () ! Console\nmain u = let c = mkE (\\(y : Int) -> y) in ()",
    // w20_task: 1 Uncompactable
    "use Std.Compact (Compact, make, get, add, size)\nf : (t : [] Task Int) -> Compact (Task Int)\nf t = make t",
    // w21_alias: 1 Uncompactable
    "use Std.Compact (Compact, make, get, add, size)\nF : Type\nF = Int -> Int\nz : Compact F\nz = make (\\y -> y)",
    // w22_meta_nil: 0 Uncompactable
    "use Std.Compact (Compact, make, get, add, size)\nz : Int\nz = size (make Nil)",
    // w23_maybe_compact: 0 Uncompactable
    "use Std.Compact (Compact, make, get, add, size)\nz : Compact (Maybe (Compact Int))\nz = make (Just (make 1))",
    // w24_explicit_type: 1 Uncompactable
    "use Std.Compact (Compact, make, get, add, size)\nz : Compact (Int -> Int)\nz = make {Int -> Int} (\\y -> y)",
    // w25_hash_eq: 0 Uncompactable
    "use Std.Compact (Compact, make, get, add, size)\nuse Std.Hash (hash)\nz : (Bool, Int)\nz = (make 1 == make 1, hash (make 2))",
    // w26_two_errors: 2 Uncompactable
    "use Std.Compact (Compact, make, get, add, size)\nz : (Compact (Int -> Int), Compact (Int -> Int))\nz = (make (\\y -> y), make (\\y -> y + 1))",
    // w27_local_let: 1 Uncompactable
    "use Std.Compact (Compact, make, get, add, size)\nz : Int\nz = let c = make (\\(y : Int) -> y) in size c",
    // w28_implicit_field: 0 Uncompactable
    "use Std.Compact (Compact, make, get, add, size)\ndata E where\n  E1 : {f : Int -> Int} -> Int -> E\nuse E.*\nz : Compact E\nz = make (E1 {\\y -> y} 3)",
    // w29_erased_fun_field: 0 Uncompactable
    "use Std.Compact (Compact, make, get, add, size)\ndata G where\n  G1 : (f : [0] (Int -> Int)) -> Int -> G\nuse G.*\nz : Compact G\nz = make (G1 (\\y -> y) 1)",
    // w30_channel_tvar: 2 Uncompactable
    "use Std.Compact (Compact, make, get, add, size)\nf : (c : [] Channel Int) -> Compact (Channel Int)\nf c = make c\ng : (v : [] TVar Int) -> Compact (Maybe (TVar Int))\ng v = make (Just v)",
    // w31_ref_param: 1 Uncompactable
    "use Std.Compact (Compact, make, get, add, size)\nf : (r : [] Ref Int) -> Int\nf r = size (make r)",
    // w32_unrelated_param: 0 Uncompactable
    "use Std.Compact (Compact, make, get, add, size)\nk : {a : Type} -> (x : [] a) -> Compact Int\nk x = make 1\nz : Compact Int\nz = k (\\(y : Int) -> y)",
    // w33_box_fun: 1 Uncompactable
    "use Std.Compact (Compact, make, get, add, size)\nz : Compact (Int -> Int) []\nz = [make (\\y -> y)]",
];

/// Std's `Nat`, and a vector of it written with numbers and `+`, `Nil : Vec
/// 0 a` and `Cons : a -> Vec n a -> Vec (n + 1) a` (`tests/nats.rs`'s
/// `STD_VEC`): what [`STD_VEC_CORNERS`] are written after.
const STD_VEC: &str = "use Std.Num.Nat (Nat)\nuse Std.Num.Nat.Nat.*\nuse Std.Eq (Eq)\nuse Std.Eq.Eq.*\n\ndata Vec : Nat -> Type -> Type where\n  Nil : Vec 0 a\n  Cons : a -> Vec n a -> Vec (n + 1) a\n\nuse Vec.*\n\n";

/// Natural numbers in types with Std, each after [`STD_VEC`]: checked as
/// [`PACKAGE_CORNERS`] are, after them.
const STD_VEC_CORNERS: &[&str] = &[
    // Std's `Nat` with numbers and `n + 1`, and one that does not hold
    "three : Vec 3 Int\nthree = Cons 1 (Cons 2 (Cons 3 Nil))\n\nhead : {n : Nat} -> Vec (n + 1) a -> a\nhead (Cons x xs) = x\n\nfirst : {n : Nat} -> Vec (S n) a -> a\nfirst v = head v\n\nsnoc : {n : Nat} -> Vec n a -> a -> Vec (1 + n) a\nsnoc Nil y = Cons y Nil\nsnoc (Cons x xs) y = Cons x (snoc xs y)\n\nbig : Eq (500 + 500) 1000\nbig = Refl\n\nzero : (n : Nat) -> Eq (n + 0) n\nzero n = Refl\n\n()\n",
    "bad : (n : Nat) -> Eq (n + 1) n\nbad n = Refl\n\n()\n",
    "append : {n m : Nat} -> Vec n a -> Vec m a -> Vec (n + m) a\nappend Nil ys = ys\nappend (Cons x xs) ys = Cons x (append xs ys)\n\nlen : {n : Nat} -> Vec n a -> Nat\nlen Nil = 0\nlen (Cons x xs) = len xs + 1\n\n(len (append (Cons 1 Nil) (Cons 2 (Cons 3 Nil))), 0)\n",    // large numbers in types, worked out in one step by the functions that
    // need not count (`termination.rs`'s `unfold_counted`); one that does
    // not hold, read back by halves; a hole solved to one; and Std's
    // functions that need not count used while a group is judged
    "use Std.Num.Nat as N\n\nbig : Eq (100000000 + 1 : Nat) 100000001\nbig = Refl\n\ntimes : Eq (N.times 1000 1000000) 1000000000\ntimes = Refl\n\nsmall : Eq (N.times 30 (N.plus 2 3)) 150\nsmall = Refl\n\n()\n",
    "bad : Eq (100 : Nat) 101\nbad = Refl\n\n()\n",
    "pick : (n : Nat) -> Eq n 100 -> Nat\npick n e = n\n\npick _ Refl\n",
    "use Std.Num.Nat as N\n\ng : Nat -> Int\ng Z = 0\ng (S n) = N.toInt (N.times 30 30) + g n\n\nh : Nat -> Nat\nh Z = N.plus 40 2\nh (S n) = h n\n\n(g 2, h 3)\n",
];

/// The holes in the checker `soundness_ends.rs` and `std.rs` close with
/// Std: instances of Std's traits that call Std's functions, which are
/// followed into; and a handler that resumes its operation more than once
/// while a linear value is held. Checked as [`PACKAGE_CORNERS`] are, after
/// them.
const SOUNDNESS_STD_CORNERS: &[&str] = &[
    "use Std.Collections.List as L\nuse Std.String as Str\n\ndata X = Leaf String | Node String (List X)\n\ninstance Debug X where\n  debug (X.Leaf s) = s\n  debug (X.Node s ks) = s ++ Str.join \",\" (L.map debug (L.reverse ks))\n",
    "use Std.Collections.List as L\nuse Std.String as Str\n\ndata X = Leaf String | Node String (List X)\n\n@terminating\ninstance Debug X where\n  debug (X.Leaf s) = s\n  debug (X.Node s ks) = s ++ Str.join \",\" (L.map debug (L.reverse ks))\n",
    "use Std.Collections.List as L\nuse Std.String as Str\n\ndata X = Leaf String | Node String (List X)\n\ninstance Debug X where\n  debug (X.Leaf s) = s\n  debug (X.Node s ks) = s ++ Str.join \",\" (L.map debug ks)\n",
    "use Std.Collections.Mut.Array (MArray, new, write, freeze)\n\neffect Choose where\n  @many flip : () -> Bool\n\ndata Tree = Leaf (Array Int) | Node Tree Tree\n\nf : (m : MArray Int) -> Tree\nf m = handle (if flip () then freeze (write m 0 1) else freeze m) with\n  return x -> Tree.Leaf x\n  flip _ k -> Tree.Node (k True) (k False)\n\nf (new 2 0)\n",
    "use Std.Collections.Mut.Array (MArray, new, write, freeze)\n\neffect Choose where\n  @many flip : () -> Bool\n\ndata Tree = Leaf (Array Int) | Node Tree Tree\n\ng : () -> Tree\ng u = let m = new 2 0 in handle (if flip () then freeze (write m 0 1) else freeze m) with\n  return x -> Tree.Leaf x\n  flip _ k -> Tree.Node (k True) (k False)\n\ng ()\n",
    "use Std.Collections.Mut.Array (MArray, new, write, freeze)\n\neffect Choose where\n  @many flip : () -> Bool\n\ndata Tree = Leaf (Array Int) | Node Tree Tree\n\nf : (m : MArray Int) -> Tree\nf m = let t = \\(u : ()) -> if flip () then freeze (write m 0 1) else freeze m in handle t () with\n  return x -> Tree.Leaf x\n  flip _ k -> Tree.Node (k True) (k False)\n\nf (new 2 0)\n",
    "use Std.Collections.Mut.Array (MArray, new, write, freeze)\n\neffect Choose where\n  @many flip : () -> Bool\n\ndata Tree = Leaf (Array Int) | Node Tree Tree\n\nf : (m : MArray Int) -> Tree\nf m = handle (if flip () then () else ()) with\n  return u -> Tree.Leaf (freeze (write m 0 1))\n  flip _ k -> Tree.Node (k True) (k False)\n\nf (new 2 0)\n",
    "use Std.Collections.Mut.Array (MArray, new, write, freeze)\n\neffect Choose where\n  @many flip : () -> Bool\n\ndata Tree = Leaf (Array Int) | Node Tree Tree\n\nrun : (() -> Array Int ! Choose) -> Tree\nrun t = handle t () with\n  return x -> Tree.Leaf x\n  flip _ k -> Tree.Node (k True) (k False)\n\nf : (m : MArray Int) -> Tree\nf m = run (\\u -> if flip () then freeze (write m 0 1) else freeze m)\n\nf (new 2 0)\n",
    "use Std.Collections.Mut.Array (MArray, new, write, freeze)\n\neffect Choose where\n  @many flip : () -> Bool\n\ndata Tree = Leaf (Array Int) | Node Tree Tree\n\nf : (m : MArray Int) -> Tree\nf m = handle (if flip () then freeze (write m 0 1) else freeze m) with\n  return x -> Tree.Leaf x\n  flip _ k -> k True\n\nf (new 2 0)\n",
    "use Std.Collections.Mut.Array (MArray, new, write, freeze)\n\neffect Choose where\n  @many flip : () -> Bool\n\ndata Tree = Leaf (Array Int) | Node Tree Tree\n\nrun : (() -> Array Int ! Choose) -> Tree\nrun t = handle t () with\n  return x -> Tree.Leaf x\n  flip _ k -> Tree.Node (k True) (k False)\n\nf : (n : [] Int) -> Tree\nf n = run (\\u -> let b = flip () in freeze (write (new 2 0) 0 (if b then n else n + 1)))\n\nf 5\n",
];

/// The holes in the checker the audit's fixes close, with Std: a data type
/// that may be written to is not widened (`graded.rs`); a step that may
/// take an `Int` past its end is not counted (`matching.rs`); an auto
/// binder a search finds is charged (`auto.rs`); a row variable beside an
/// effect is known to lack it, and nothing else (`effects.rs`), and an
/// argument of a linear type is not held where an operation may be resumed
/// twice (`std.rs`). Checked as
/// [`PACKAGE_CORNERS`] are, after [`SOUNDNESS_STD_CORNERS`].
const AUDIT_CORNERS: &[&str] = &[
    // a data type that holds what may be written to is compared as written; one that holds an array, or whose effect takes what it is given, widens (`graded.rs`)
    "use Std.Collections.Mut.Array (MArray)\n\ndata Cell a = Cell (Ref a)\n\ndata Twice a = Twice (Cell a) (Cell a)\n\ndata Many a = Many (MArray a)\n\neffect Put a where\n  put : Ref a -> ()\n\ndata Job a = Job (() -> Int ! Put a)\n\nloosen : Cell (Maybe (() -> Int)) -> Cell (Maybe (() -> Int ! Abort))\nloosen c = c\n",
    "use Std.Collections.Mut.Array (MArray)\n\ndata Cell a = Cell (Ref a)\n\ndata Twice a = Twice (Cell a) (Cell a)\n\ndata Many a = Many (MArray a)\n\neffect Put a where\n  put : Ref a -> ()\n\ndata Job a = Job (() -> Int ! Put a)\n\nloosen : Cell (Maybe ((n : [1] Int) -> Int)) -> Cell (Maybe (Int -> Int))\nloosen c = c\n",
    "use Std.Collections.Mut.Array (MArray)\n\ndata Cell a = Cell (Ref a)\n\ndata Twice a = Twice (Cell a) (Cell a)\n\ndata Many a = Many (MArray a)\n\neffect Put a where\n  put : Ref a -> ()\n\ndata Job a = Job (() -> Int ! Put a)\n\nloosen : Twice (Maybe (() -> Int)) -> Twice (Maybe (() -> Int ! Abort))\nloosen c = c\n",
    "use Std.Collections.Mut.Array (MArray)\n\ndata Cell a = Cell (Ref a)\n\ndata Twice a = Twice (Cell a) (Cell a)\n\ndata Many a = Many (MArray a)\n\neffect Put a where\n  put : Ref a -> ()\n\ndata Job a = Job (() -> Int ! Put a)\n\nloosen : Twice (Maybe ((n : [1] Int) -> Int)) -> Twice (Maybe (Int -> Int))\nloosen c = c\n",
    "use Std.Collections.Mut.Array (MArray)\n\ndata Cell a = Cell (Ref a)\n\ndata Twice a = Twice (Cell a) (Cell a)\n\ndata Many a = Many (MArray a)\n\neffect Put a where\n  put : Ref a -> ()\n\ndata Job a = Job (() -> Int ! Put a)\n\nloosen : Many (Maybe (() -> Int)) -> Many (Maybe (() -> Int ! Abort))\nloosen c = c\n",
    "use Std.Collections.Mut.Array (MArray)\n\ndata Cell a = Cell (Ref a)\n\ndata Twice a = Twice (Cell a) (Cell a)\n\ndata Many a = Many (MArray a)\n\neffect Put a where\n  put : Ref a -> ()\n\ndata Job a = Job (() -> Int ! Put a)\n\nloosen : Many (Maybe ((n : [1] Int) -> Int)) -> Many (Maybe (Int -> Int))\nloosen c = c\n",
    "use Std.Collections.Mut.Array (MArray)\n\ndata Cell a = Cell (Ref a)\n\ndata Twice a = Twice (Cell a) (Cell a)\n\ndata Many a = Many (MArray a)\n\neffect Put a where\n  put : Ref a -> ()\n\ndata Job a = Job (() -> Int ! Put a)\n\nloosen : Job (Maybe (() -> Int)) -> Job (Maybe (() -> Int ! Abort))\nloosen c = c\n",
    "use Std.Collections.Mut.Array (MArray)\n\ndata Cell a = Cell (Ref a)\n\ndata Twice a = Twice (Cell a) (Cell a)\n\ndata Many a = Many (MArray a)\n\neffect Put a where\n  put : Ref a -> ()\n\ndata Job a = Job (() -> Int ! Put a)\n\nloosen : Job (Maybe ((n : [1] Int) -> Int)) -> Job (Maybe (Int -> Int))\nloosen c = c\n",
    "data Row a = Row (Array a) Int\n\neffect Say a where\n  say : a -> ()\n\ndata Talk a = Talk (() -> Int ! Say a)\n\nloosen : Row (Maybe ((n : [1] Int) -> Int)) -> Row (Maybe (Int -> Int))\nloosen c = c\n",
    "data Row a = Row (Array a) Int\n\neffect Say a where\n  say : a -> ()\n\ndata Talk a = Talk (() -> Int ! Say a)\n\nloosen : Talk (Maybe ((n : [1] Int) -> Int)) -> Talk (Maybe (Int -> Int))\nloosen c = c\n",
    // a step that may take an Int past its end before the test stops it does not end; one far enough from the end does (`matching.rs`)
    "up : (i : Int) -> (n : Int) -> Int\nup i n = if i < n then up (i + 4611686018427387904) n else i\n\n1\n",
    "up : (i : Int) -> (n : Int) -> Int\nup i n = if i < n then up (i + 2) n else i\n\n1\n",
    "up : (i : Int) -> (n : Int) -> Int\nup i n = if n < i then i else up (i + 1) n\n\n1\n",
    "down : (n : Int) -> Int\ndown n = if n <= (0 - 9223372036854775807 - 1) then 0 else down (n - 4611686018427387904)\n\n1\n",
    "down : (n : Int) -> Int\ndown n = if n < (0 - 9223372036854775807 - 1) then 0 else down (n - 1)\n\n1\n",
    "upTo : (i : Int) -> Int\nupTo i = if i > 9223372036854775806 then i else upTo (i + 2)\n\n1\n",
    "up : (i : Int) -> (n : Int) -> Int\nup i n = if i < n then up (i + 1) n else i\n\ndown : (n : Int) -> Int\ndown n = if n <= (0 - 9223372036854775807) then 0 else down (n - 1)\n\nupTo : (i : Int) -> Int\nupTo i = if i > 9223372036854775805 then i else upTo (i + 2)\n\n(up 0 5, down (0 - 9223372036854775805), upTo 9223372036854775804)\n",
    "data IEq : Int -> Int -> Type where\n  IRefl : IEq x x\n\nuse IEq.*\n\nup : (i : Int) -> (n : Int) -> Int\nup i n = if i < n then up (i + 4611686018427387904) n else i\n\nt : IEq (up 0 9223372036854775807) 0\nt = IRefl\n",
    // an auto binder a search finds is charged, as often as the parameter it is given for says (`auto.rs`)
    "record Describe (a : Type) = { describe : a -> String }\n\n@hint\ndescribeInt : Describe Int\ndescribeInt = Describe { describe = \\(n : Int) -> showInt n }\n\n@hint\ndescribeBool : Describe Bool\ndescribeBool = Describe { describe = \\(b : Bool) -> if b then \"yes\" else \"no\" }\n\nsay : {a : Type} -> {auto d : Describe a} -> a -> String\nsay x = d.describe x\n\nerasedSay : {a : Type} -> {auto d : [0] Describe a} -> a -> String\nerasedSay x = say x\n\nerasedSay 42\n",
    "record Describe (a : Type) = { describe : a -> String }\n\n@hint\ndescribeInt : Describe Int\ndescribeInt = Describe { describe = \\(n : Int) -> showInt n }\n\n@hint\ndescribeBool : Describe Bool\ndescribeBool = Describe { describe = \\(b : Bool) -> if b then \"yes\" else \"no\" }\n\nsay : {a : Type} -> {auto d : Describe a} -> a -> String\nsay x = d.describe x\n\nsayOnce : {auto d : [1] Describe Int} -> Int -> String\nsayOnce x = case d of\n  Describe.Describe f -> f x\n\ntwiceSay : {auto d : [1] Describe Int} -> Int -> String\ntwiceSay x = sayOnce x ++ sayOnce x\n\ntwiceSay 42\n",
    "record Describe (a : Type) = { describe : a -> String }\n\n@hint\ndescribeInt : Describe Int\ndescribeInt = Describe { describe = \\(n : Int) -> showInt n }\n\n@hint\ndescribeBool : Describe Bool\ndescribeBool = Describe { describe = \\(b : Bool) -> if b then \"yes\" else \"no\" }\n\nsay : {a : Type} -> {auto d : Describe a} -> a -> String\nsay x = d.describe x\n\nsayOnce : {auto d : [1] Describe Int} -> Int -> String\nsayOnce x = case d of\n  Describe.Describe f -> f x\n\nonceSay : {auto d : [1] Describe Int} -> Int -> String\nonceSay x = sayOnce x\n\nonceSay 42\n",
    "record Describe (a : Type) = { describe : a -> String }\n\n@hint\ndescribeInt : Describe Int\ndescribeInt = Describe { describe = \\(n : Int) -> showInt n }\n\n@hint\ndescribeBool : Describe Bool\ndescribeBool = Describe { describe = \\(b : Bool) -> if b then \"yes\" else \"no\" }\n\nsay : {a : Type} -> {auto d : Describe a} -> a -> String\nsay x = d.describe x\n\nsayOnce : {auto d : [1] Describe Int} -> Int -> String\nsayOnce x = case d of\n  Describe.Describe f -> f x\n\nerasedSay : {auto d : [0] Describe Int} -> Int -> String\nerasedSay x = sayOnce x\n\nerasedSay 42\n",
    "data Nat = Z | S Nat\n\nuse Nat.*\n\ndata LTE : Nat -> Nat -> Type where\n  LTEZero : LTE Z n\n  LTESucc : LTE n m -> LTE (S n) (S m)\n\nuse LTE.*\n\nsmaller : (n : Nat) -> (m : Nat) -> {auto p : [0] LTE n m} -> Int\nsmaller n m = 1\n\nsmallerToo : (n : Nat) -> (m : Nat) -> {auto p : [0] LTE n m} -> Int\nsmallerToo n m = smaller n m\n\n@hint\nlteZero : {n : Nat} -> LTE Z n\nlteZero = LTEZero\n\nsmallerToo Z Z\n",
    "record Describe (a : Type) = { describe : a -> String }\n\n@hint\ndescribeInt : Describe Int\ndescribeInt = Describe { describe = \\(n : Int) -> showInt n }\n\n@hint\ndescribeBool : Describe Bool\ndescribeBool = Describe { describe = \\(b : Bool) -> if b then \"yes\" else \"no\" }\n\nsay : {a : Type} -> {auto d : Describe a} -> a -> String\nsay x = d.describe x\n\nsayLater : {a : Type} -> {auto d : [0] Describe a} -> a -> String\nsayLater x = let f = \\y -> say y in f x\n\nsayLater 42\n",
    // a handler answers no more than its row variables are known to lack (`effects.rs`); a linear value is not held where an operation may be resumed twice, an argument given before one that performs it among them (`std.rs`)
    "effect St (s : Type) where\n  get : () -> s\n  put : s -> ()\n\npoly : (f : () -> Int ! e) -> Int ! e\npoly f = handle f () with\n  get u k -> k 1\n  put n k -> k ()\n",
    "effect St (s : Type) where\n  get : () -> s\n  put : s -> ()\n\ncounting : (f : () -> Int ! e) -> Int ! e\ncounting f = handle get {Int} () + f () with\n  get u k -> k 1\n  put n k -> k ()\n",
    "effect St (s : Type) where\n  get : () -> s\n  put : s -> ()\n\nthreadSt : {s a : Type} -> (body : () -> a ! {St s | e}) -> (start : s) -> a ! e\nthreadSt body start = ((handle body () with\n  return x -> \\(st : s) -> x\n  get u k -> \\(st : s) -> k st st\n  put new k -> \\(st : s) -> k () new) : (st : s) -> a ! e) start\n\nrunSt : {s a : Type} -> (init : s) -> (body : () -> a ! {St s | e}) -> a ! e\nrunSt init body = threadSt body init\n\nuser : (g : () -> Int ! {St String | r}) -> Int ! r\nuser g = runSt \"abc\" g\n\nrunSt 40 (\\u -> let n = get () in user (\\v -> Std.String.byteLength (get ()) + n - 1))",
    "effect St (s : Type) where\n  get : () -> s\n  put : s -> ()\n\nthreadSt : {s a : Type} -> (body : () -> a ! {St s | e}) -> (start : s) -> a ! e\nthreadSt body start = ((handle body () with\n  return x -> \\(st : s) -> x\n  get u k -> \\(st : s) -> k st st\n  put new k -> \\(st : s) -> k () new) : (st : s) -> a ! e) start\n\nrunSt : {s a : Type} -> (init : s) -> (body : () -> a ! {St s | e}) -> a ! e\nrunSt init body = threadSt body init\n\nuser : (g : () -> Int ! r) -> Int ! r\nuser g = runSt \"abc\" (\\u -> Std.String.byteLength (get ()) + g ())\n",
    "effect St (s : Type) where\n  get : () -> s\n  put : s -> ()\n\nthreadSt : {s a : Type} -> (body : () -> a ! {St s | e}) -> (start : s) -> a ! e\nthreadSt body start = ((handle body () with\n  return x -> \\(st : s) -> x\n  get u k -> \\(st : s) -> k st st\n  put new k -> \\(st : s) -> k () new) : (st : s) -> a ! e) start\n\nrunSt : {s a : Type} -> (init : s) -> (body : () -> a ! {St s | e}) -> a ! e\nrunSt init body = threadSt body init\n\ng : (h : () -> Int ! r) -> () -> Int ! {St String | r}\ng h u = Std.String.byteLength (get ()) + h ()\n\nouter : () -> Int\nouter u = runSt 5 (\\v -> runSt \"s\" (g (\\w -> get () + 1)))\n",
    "effect St (s : Type) where\n  get : () -> s\n  put : s -> ()\n\nhandle 3 with\n  get u k -> k 1\n  put n k -> k ()",
    "use Std.Collections.Mut.Array (MArray, new, write, freeze)\n\neffect Choose where\n  @many flip : () -> Bool\n\ndata Tree = Leaf (Array Int) | Node Tree Tree\n\nf : () -> Array Int ! Choose\nf u = let m = new 2 0 in if flip () then freeze (write m 0 1) else freeze m\n\nhandle f () with\n  return x -> Tree.Leaf x\n  flip _ k -> Tree.Node (k True) (k False)\n",
    "use Std.Collections.Mut.Array (MArray, new, write, freeze)\n\neffect Choose where\n  @many flip : () -> Bool\n\ndata Tree = Leaf (Array Int) | Node Tree Tree\n\ng : (m : MArray Int) -> Array Int ! Choose\ng m = if flip () then freeze (write m 0 1) else freeze m\n\n1\n",
    "use Std.Collections.Mut.Array (MArray, new, write, freeze)\n\neffect Choose where\n  @many flip : () -> Bool\n\ndata Tree = Leaf (Array Int) | Node Tree Tree\n\nf : () -> Array Int ! Choose\nf u = freeze (write (new 2 0) 0 (if flip () then 1 else 2))\n\nhandle f () with\n  return x -> Tree.Leaf x\n  flip _ k -> Tree.Node (k True) (k False)\n",
    "use Std.Collections.Mut.Array (MArray, new, write, freeze)\n\neffect Choose where\n  @many flip : () -> Bool\n\ndata Tree = Leaf (Array Int) | Node Tree Tree\n\nf : () -> Array Int ! Choose\nf u = if flip () then (let m = new 2 0 in freeze (write m 0 1)) else freeze (new 2 0)\n\nhandle f () with\n  return x -> Tree.Leaf x\n  flip _ k -> Tree.Node (k True) (k False)\n",
    "use Std.Collections.Mut.Array (MArray, new, write, freeze)\n\neffect Choose where\n  @many flip : () -> Bool\n\ndata Tree = Leaf (Array Int) | Node Tree Tree\n\neffect Coin where\n  toss : () -> Bool\n\nf : () -> Array Int ! Coin\nf u = let m = new 2 0 in if toss () then freeze (write m 0 1) else freeze m\n\nhandle f () with\n  toss _ k -> k True\n",
];

#[test]
fn boot_checks_programs_with_std_as_this_compiler_does() {
    let files = std_files();
    let programs: Vec<(String, String)> = PACKAGE_CORNERS
        .iter()
        .map(|src| src.to_string())
        .chain(STD_VEC_CORNERS.iter().map(|src| format!("{STD_VEC}{src}")))
        .chain(SOUNDNESS_STD_CORNERS.iter().map(|src| src.to_string()))
        .chain(AUDIT_CORNERS.iter().map(|src| src.to_string()))
        .enumerate()
        .map(|(i, src)| (format!("package-corner-{i:02}"), src))
        .collect();
    agree_on(
        boot(),
        &["types", "--cfg", cfg_key(), "--with", "_Std.txt"],
        &borrowed(&files),
        &programs,
        |src| typed(src),
        |d| renumbered_by(d, '?'),
    );
}

/// A package with definitions `@match_pattern` lets a pattern name
/// (`tests/views.rs`'s `a_package_may_match_on_another_packages_match_patterns`):
/// what [`MATCH_PATTERN_PROGRAMS`] are checked with.
const MATCH_PATTERN_PACKAGE: &str = "@pub\ndata Nat = Z | S Nat\n\nuse Nat.*\n\n@pub\n@match_pattern\ntwo : Nat\ntwo = S (S Z)\n\n@pub\n@match_pattern\nsucc2 : Nat -> Nat\nsucc2 n = S (S n)\n\n@match_pattern\nthree : Nat\nthree = S two\n";

/// Programs matching on [`MATCH_PATTERN_PACKAGE`]'s match patterns from
/// outside it: by name, covering the cases or not, under a `with`,
/// qualified; one it does not make `@pub`; and one that does not use it.
const MATCH_PATTERN_PROGRAMS: &[&str] = &[
    "use Util (Nat, two, succ2)\nuse Util.Nat.*\n\nname : Nat -> String\nname Z = \"zero\"\nname (S Z) = \"one\"\nname two = \"two\"\nname (succ2 n) = \"many\"\n\n(name two, name (S (S (S Z))))\n",
    "use Util (Nat, two, succ2)\nuse Util.Nat.*\n\nname : Nat -> String\nname Z = \"zero\"\nname two = \"two\"\n",
    "use Util (Nat, two, succ2)\nuse Util.Nat.*\nf : Nat -> Bool -> Int\nf n b with n\n  ... | two = 2\n  ... | succ2 m = 3\n  ... | _ = 0",
    "use Util (Nat)\nuse Util.Nat.*\nf : Nat -> Int\nf Util.two = 2\nf (Util.succ2 n) = 1\nf _ = 0",
    "use Util (Nat, three)\nf : Nat -> Int\nf three = 3\nf _ = 0",
    "f : Int -> Int\nf two = two",
];

#[test]
fn boot_matches_on_another_packages_match_patterns_as_this_compiler_does() {
    let modules = vec![(Vec::new(), MATCH_PATTERN_PACKAGE.to_string())];
    let dep = package_compiled("Util", &modules).expect("the package checks");
    let (manifest, files) = manifest("Util", &modules);
    let mut extra = std_files();
    extra.push(("_Util.txt".to_string(), manifest));
    extra.extend(files);
    let programs: Vec<(String, String)> =
        MATCH_PATTERN_PROGRAMS.iter().enumerate().map(|(i, src)| (format!("match-pattern-{i:02}"), src.to_string())).collect();
    agree_on(
        boot(),
        &["types", "--cfg", cfg_key(), "--with", "_Std.txt", "--with", "_Util.txt"],
        &borrowed(&extra),
        &programs,
        |src| typed_with("Util", &dep, src),
        |d| renumbered_by(d, '?'),
    );
}

/// `@cfg` (`idyllic-parser/src/cfg.rs`), which the corpus has none of: on
/// every kind of item and on each part that takes one, the equations of a
/// definition left out with it, `@linear` kept from an item left out, what
/// is wrong inside a module left out (an item's `@cfg`, not read; a part's,
/// read as it is parsed), attributes wrong on an item left out, every
/// condition that cannot be read, and the attributes for a derive (#93)
/// among a constructor's. Each is read under each of [`cfgs`].
const CFG_CORNERS: &[&str] = &[
    // items: signatures and their equations, under opposite conditions
    "@cfg(windows)\nnewline : String\nnewline = \"\\r\\n\"\n\n@cfg(not(windows))\nnewline : String\nnewline = \"\\n\"\n\nnewline",
    // constructors, both forms, fields, inline and on their own line, operations, both block forms
    "data Mode = Plain | @cfg(fast) Turbo\n\nx = Mode.Plain",
    "data Op : Type where\n  Add : Op\n  @cfg(fast)\n  Mul : Op\n\nx = Op.Add",
    "data E = @cfg(fast)\n  Turbo | Plain\n\nx = E.Plain",
    "data E = @cfg(not(fast)) A | @cfg(fast) B\nx = 1",
    "record Settings = {\n  name : String,\n  @cfg(windows)\n  registryKey : String,\n}\n\ns : Settings\ns = Settings { name = \"x\" }",
    "record R = { @cfg(windows) a : Int, b : Int }\n\nr = R { b = 1 }",
    "record R = { @cfg(fast); @cfg(test) a : Int, @cfg(release) b : Int }\nr = R {}",
    "effect Ask where\n  ask : String -> String\n  @cfg(windows)\n  registry : String -> String\n\nx = 1",
    "effect E where { @cfg(windows) op : Int; @cfg(not(windows)) @many op2 : Int -> Int }\n\nx = 1",
    "effect E where\n  @cfg(fast) @many op : Int -> Int\n  @cfg(fast)\n  @many\n  other : () -> ()\nx = 1",
    // a data type, a trait and an instance, an effect, a `use`, a `@test`, a record
    "@cfg(windows)\ntrait Sh a where\n  sh : a -> String\n\n@cfg(windows)\ninstance Sh Int where\n  sh n = \"i\"\n\nx = 1",
    "@cfg(test)\ndata T = A\n@cfg(not(test))\ndata T = B\n@cfg(fast)\neffect F where\n  f : Int\n@cfg(feature = \"gpu\")\nrecord G = { g : Int }\nx = T.B",
    "@cfg(windows)\nuse Nope (x)\n\ny = 1",
    "@cfg(test)\n@test\nchecks : () -> ()\nchecks u = u\nx = 1",
    "@test\n@cfg(test)\nchecks : () -> ()\nchecks u = u\nx = 1",
    "@cfg(windows)\n@derive(PartialEq)\ndata T = A | B\n\nx = 1",
    "@pub\n@cfg(release)\ndata T = A\n@cfg(debug)\n@pub\ndata T = B\nx = 1",
    // modules, kept and left out
    "@cfg(test)\nmodule Tests where\n  checks : Int\n  checks = 1\n\n@cfg(not(test))\nmodule Tests where\n  checks : Int\n  checks = 2\n\nuse Tests (checks)\n\nchecks",
    "@cfg(windows)\n@pub\nmodule M where\n  f = 1\nx = 1",
    "module M where\n  @cfg(fast)\n  f : Int\n  f = 1\n  @cfg(not(fast))\n  f : Int\n  f = 2\nx = M.f",
    // where `@cfg` does not go: an expression, a fixity
    "@cfg(unix)\ninfixl 6 <+>\n\nx = 1",
    "x = 1\n\n@cfg(unix)\n2",
    "@cfg(fast)\n1 + 1",
    // an upper-case signature, which reads as an expression
    "@cfg(unix)\nT : Type\nT = Int\n\nx : T\nx = 1",
    "@cfg(windows)\nT : Type\nT = Int\nx = 1",
    // the equations of a definition left out go with it; any kept item ends that
    "@cfg(gpu)\nf : Int -> Int\nf 0 = 1\nf n = n\n\nf : Int -> Int\nf n = 2\n\nf 3",
    "@cfg(unix)\nf 0 = 1\nf n = n\n\n@cfg(windows)\nf n = 2\n\nf 1",
    "f : Int -> Int\n@cfg(windows)\nf 0 = 1\nf n = n\n\nf 1",
    "@cfg(windows)\nf : Int\ng : Int\ng = 1\nf = 2\n\ng",
    "@cfg(windows)\nf : Int -> Int\nf 0 = 1\n@cfg(unix)\nf n = n\nf 2",
    "@cfg(windows)\ndata D = D\nf : Int\nf = 1\nf",
    "@cfg(windows)\nf x = 1\ndata D = D\nf x = 2\nf 1",
    // `@linear` is the module's, even on an item left out
    "@cfg(windows)\n@linear\nf : Int\nf = 1\n\nx = 2",
    // an item's `@cfg` in a module left out is not read; a part's is
    "@cfg(windows)\nmodule M where\n  @cfg(os = \"linx\")\n  f : Int\n  f = 1\n\nx = 1",
    "@cfg(windows)\nmodule M where\n  data T = A | @cfg(os = \"linx\") B\n\nx = 1",
    // attributes wrong on an item left out are still wrong
    "@cfg(windows)\n@pub\n@pub\nf : Int\nf = 1\n\nx = 1",
    "1\n@cfg(windows)\nf : Int\nf = 1",
    // conditions: combinations, words, keys, values
    "@cfg(all(unix, not(test)))\na : Int\na = 1\n\n@cfg(any(os = \"macos\", arch = \"x86_64\"))\n@cfg(fast)\nb : Int\nb = 10\n\n@cfg(not(all(any(os = \"macos\", arch = \"x86_64\"), fast)))\nb : Int\nb = 20\n\n@cfg(backend = \"glade\")\nc : Int\nc = 200\n\na + b + c",
    "@cfg(Fast)\na : Int\na = 1\n\n@cfg(mode = \"x\")\nb : Int\nb = 2\n\n@cfg(feature = \"gpu\")\nc : Int\nc = 3\n\n@cfg(gpu)\nd : Int\nd = 4\n\n0",
    "@cfg(any())\nf : Int\nf = 1\n\n@cfg(all())\ng : Int\ng = 2\n\ng",
    "@cfg(os = \"lin\\u{75}x\")\nf : Int\nf = 1\n\nf",
    "@cfg(family = \"unix\")\na = 1\n@cfg(family = \"windows\")\nb = 2\n@cfg(profile = \"release\")\nc = 3\n@cfg(backend = \"silo\")\nd = 4\n@cfg(arch = \"aarch64\")\ne = 5\n@cfg(os = \"ios\")\nf = 6\n@cfg(release)\ng = 7\n@cfg(debug)\nh = 8\n@cfg(Windows)\ni = 9\nx = 0",
    "@cfg(any(windows, fast, all(test, release)))\nf = 1\nx = 0",
    "@cfg(unix); x : Int\nx = 1",
    "@cfg(fast)\n@cfg(test)\nboth = 1\nx = 0",
    // conditions that cannot be read
    "@cfg(os = \"linx\")\nx : Int\nx = 1",
    "data E = Plain | @cfg(arch = \"mips\") Turbo\n\nx = E.Plain",
    "@cfg(unix, windows)\nx : Int\nx = 1",
    "@cfg(not())\nf : Int\nf = 1\n\nx = 1",
    "@cfg(not(unix, windows))\nf = 1\nx = 1",
    "@cfg(os = linux)\nf : Int\nf = 1\n\nx = 1",
    "@cfg(os)\nf = 1\nx = 1",
    "@cfg(feature)\nf = 1\nx = 1",
    "@cfg(either(unix))\nf = 1\nx = 1",
    "@cfg(backend = \"jit\")\nf = 1\nx = 1",
    "@cfg(any(windows, os = \"linx\"))\nf = 1\nx = 1",
    "@cfg(all(os = \"linx\", windows))\nf = 1\nx = 1",
    "@cfg(windows)\n@cfg(os = \"linx\")\nf = 1\nx = 1",
    "@cfg()\nf = 1\nx = 1",
    "@cfg\nf = 1\nx = 1",
    "@cfg(os = \"${x}\")\nf = 1\nx = 1",
    "@cfg(Type)\nf = 1\nx = 1",
    "record R = { @cfg(os = \"linx\") a : Int }\nx = 1",
    "effect E where\n  @cfg(arch = \"z\") op : Int\nx = 1",
    "effect E where { @cfg(windows) op : Int; @cfg(os = \"linx\") op2 : Int }\n\nx = 1",
    // (a `@cfg` with nothing after it, in a block that then fails)
    "effect E where { op : Int; @cfg(os = \"linx\") }\nx = 1",
    "data T = A | @cfg(os = \"linx\")\nx = 1",
    "@cfg(windows)\nmacro m where\n  x\n\nx = 1",
    // other attributes, for a derive: on constructors, kept or left out with them, and on items
    "@derive(Show)\ndata T = @token(\"+\") A | B\n\nx = T.B",
    // a derive named by its path, and a function that is one
    "@derive(Kit.Show)\ndata T = @token(\"+\") A | B\n\nx = T.B",
    "@pub\n@derive_macro(Show)\nf : Int\nf = 1\nx = f",
    "@derive(Show)\ndata T = @token(\"+\") @cfg(fast) A | @cfg(not(fast)) @skip B\n\nx = 1",
    "data T = @token(\"+\") A | B\n\nx = 1",
    "data T = @cfg(fast) @token(\"+\") A | B\n\nx = 1",
    "@derive(PartialEq)\ndata T = @token(\"+\") A | B\nx = 1",
    "@derive(Show)\ndata T where\n  @token(\"a\", 1, True, 'c', 2.5, ())\n  @cfg(fast)\n  A : T\n  @skip; B : T\nx = 1",
    "@derive(Show)\n@skip(\"--\")\ndata T = A\nx = 1",
    "@skip(\"--\")\ndata T = A\nx = 1",
    "@skip\nf : Int\nf = 1",
    "@derive(Show, PartialEq)\n@cfg(fast)\n@other()\ndata T = @a @b(1) A\nx = 1",
    "@derive(Show)\nrecord R = { a : Int }\n@derive(Show)\n@skip\nrecord Q = { b : Int }\nx = 1",
    "@derive(Show)\n@skip\ntrait C a where\n  m : a -> Int\nx = 1",
    "@skip\nmodule M where\n  f = 1\nx = 1",
    "data T = @token(x) A\nx = 1",
    // local definitions (#349): two of one name under opposite conditions;
    // one with no signature, whose equations after the first go with it; a
    // signature of the name of one left out, kept; a pattern bound between,
    // which ends what goes with one left out; `@terminating` with it; in an
    // instance method's `where`; and conditions that cannot be read
    "f : Int -> String\nf n = g n\n  where\n    @cfg(windows)\n    g : Int -> String\n    g k = \"on\"\n    @cfg(not(windows))\n    g : Int -> String\n    g k = \"off\"\n\nf 1",
    "f : Int -> Int\nf n = let @cfg(fast) g k = k; g k = k + 1; @cfg(not(fast)) g k = k + 2 in g n\n\nf 1",
    "f : Int -> Int\nf n = g n\n  where\n    @cfg(windows)\n    g : Int -> Int\n    g : Int -> Int\n    g k = k\n\nf 1",
    "f : Int -> Int\nf n = let @cfg(windows) g k = k; (a, b) = (n, n); g k = a in g b\n\nf 1",
    "f : Int -> Int\nf n = g n\n  where\n    @cfg(windows)\n    @terminating\n    g : Int -> Int\n    g k = g k\n    @cfg(not(windows))\n    g : Int -> Int\n    g k = k\n\nf 1",
    "trait Count (a : Type) where\n  count : a -> Int\n\ninstance Count Int where\n  count n = go n\n    where\n      @cfg(windows)\n      go : Int -> Int\n      go k = 0\n      @cfg(not(windows))\n      go : Int -> Int\n      go k = k\n\ncount 4",
    "f : Int -> Int\nf n = g n\n  where\n    @cfg(unix, windows)\n    g : Int -> Int\n    g k = k\n\nf 1",
    "f : Int -> Int\nf n = g n\n  where\n    @cfg(os)\n    g : Int -> Int\n    g k = k\n\nf 1",
];

/// What [`CFG_CORNERS`] are read under: the harness's configuration, and
/// others that differ from it in each way a condition asks about.
fn cfgs() -> Vec<(&'static str, idyllic_parser::Cfg)> {
    let base = harness_cfg();
    let other = idyllic_parser::Cfg {
        os: "windows".to_string(),
        arch: "aarch64".to_string(),
        profile: "release".to_string(),
        backend: "silo".to_string(),
        ..base.clone()
    };
    let mac = idyllic_parser::Cfg { os: "macos".to_string(), ..base.clone() }.with_flags("fast, feature = \"gpu\", mode=x");
    vec![
        ("harness", base.clone()),
        ("fast", base.clone().with_flags("fast")),
        ("test", idyllic_parser::Cfg { test: true, ..base.clone() }),
        ("windows", other),
        ("gpu", base.clone().with_flags("feature=gpu")),
        ("macos", mac),
    ]
}

fn cfg_programs() -> Vec<(String, String)> {
    CFG_CORNERS.iter().enumerate().map(|(i, src)| (format!("cfg-corner-{i:02}"), src.to_string())).collect()
}

#[test]
fn boot_lexes_the_cfg_corners_as_this_compiler_does() {
    lexes_as_this_compiler_does(&cfg_programs());
}

#[test]
fn boot_parses_the_cfg_corners_as_this_compiler_does() {
    for (_, cfg) in cfgs() {
        let key = cfg.key();
        agree_on(boot(), &["parse", "--cfg", &key], &[], &cfg_programs(), |src| parsed_cfg(src, &cfg), |d| d.to_string());
    }
}

#[test]
fn boot_renames_and_orders_the_cfg_corners_as_this_compiler_does() {
    for (_, cfg) in cfgs() {
        let from = Reading { cfg: cfg.clone(), dir: None };
        let key = cfg.key();
        agree_on(
            boot(),
            &["rename", "--cfg", &key, "--with", "_Std.txt"],
            &borrowed(&std_files()),
            &cfg_programs(),
            |src| renamed_in(&from, src),
            renumbered,
        );
        agree_on(
            boot(),
            &["scc", "--cfg", &key, "--with", "_Std.txt"],
            &borrowed(&std_files()),
            &cfg_programs(),
            |src| scced_in(&from, src),
            renumbered,
        );
    }
}

// (all of them at once: each run of IdyllBoot/ checks Std first, which is
// nearly all it does here)
#[test]
fn boot_checks_the_cfg_corners_as_this_compiler_does() {
    std::thread::scope(|s| {
        for (_, cfg) in cfgs() {
            s.spawn(move || {
                let from = Reading { cfg: cfg.clone(), dir: None };
                let key = cfg.key();
                agree_on(
                    boot(),
                    &["types", "--cfg", &key, "--with", "_Std.txt"],
                    &borrowed(&std_files()),
                    &cfg_programs(),
                    |src| typed_in(&from, src),
                    |d| renumbered_by(d, '?'),
                );
            });
        }
    });
}

/// A Std whose prelude gives on names that `@cfg` picks among: by a flag,
/// by what a build is for, and by the platform.
const FLAGGED_STD: [(&str, &str); 2] = [
    ("Prelude", "@pub\nuse Flags.*\n"),
    (
        "Flags",
        "@pub\n@cfg(fast)\nwhenFast = ()\n@pub\n@cfg(not(fast))\nnotFast = ()\n\
         @pub\n@cfg(any(test, release, feature = \"gpu\"))\nwhenTested = ()\n@pub\n@cfg(not(any(test, release, feature = \"gpu\")))\nnotTested = ()\n\
         @pub\n@cfg(windows)\nonWindows = ()\n@pub\n@cfg(not(windows))\nnotWindows = ()\n",
    ),
];

/// Std is read with the platform alone (`Cfg::platform`): its `@cfg`s do
/// not see a build's flags, its profile or whether it is a test, so the
/// names in every program's scope are the same whatever the build.
#[test]
fn boot_reads_std_with_the_platform_as_this_compiler_does() {
    let modules: Vec<(Vec<String>, String)> = FLAGGED_STD.iter().map(|(path, text)| (vec![path.to_string()], text.to_string())).collect();
    let (manifest, files) = manifest("Std", &modules);
    let mut extra = vec![("_Std.txt".to_string(), manifest)];
    extra.extend(files);
    let names = ["whenFast", "notFast", "whenTested", "notTested", "onWindows", "notWindows"];
    let programs: Vec<(String, String)> =
        names.iter().enumerate().map(|(i, x)| (format!("platform-{i:02}"), format!("x = {x}"))).collect();
    for (_, cfg) in cfgs() {
        let std = package_names("Std", &modules, &cfg.platform());
        // (here: one of each two is there, and never the one a build decides)
        let given = |x: &str| renamed_after(&std, &cfg, &format!("x = {x}")) != "(error)";
        let windows = cfg.os == "windows";
        assert_eq!(names.map(given), [false, true, false, true, windows, !windows]);
        agree_on(
            boot(),
            &["rename", "--cfg", &cfg.key(), "--with", "_Std.txt"],
            &borrowed(&extra),
            &programs,
            |src| renamed_after(&std, &cfg, src),
            renumbered,
        );
    }
}

/// A directory of files for `includeStr` to read, made afresh: text with
/// quotes, a tab, a non-ASCII letter, a CRLF, a NUL and a DEL; a file in a
/// directory below; an empty one; one that is not UTF-8; and a directory.
fn embedded_files(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("idyll-boot-embed-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("sub/deeper")).expect("a scratch directory");
    std::fs::create_dir_all(dir.join("adir")).expect("a scratch directory");
    std::fs::write(dir.join("note.txt"), "hello \"there\"\n\tü\r\nnul \0 del \x7f end").unwrap();
    std::fs::write(dir.join("sub/far.txt"), "far away\n").unwrap();
    std::fs::write(dir.join("sub/deeper/deep.txt"), "deep down").unwrap();
    std::fs::write(dir.join("empty.txt"), "").unwrap();
    std::fs::write(dir.join("bad.bin"), [0x66, 0x6f, 0xff, 0xfe, 0x6f]).unwrap();
    std::fs::write(dir.join("code.txt"), "${not a hole} \\n {}").unwrap();
    // and a file beside the directory, outside it
    let far = far_of(&dir);
    let _ = std::fs::remove_dir_all(&far);
    std::fs::create_dir_all(&far).expect("a scratch directory");
    std::fs::write(far.join("far.txt"), "from afar").unwrap();
    dir
}

/// The directory beside [`embedded_files`]'s, with a file outside it.
fn far_of(dir: &std::path::Path) -> PathBuf {
    let mut far = dir.as_os_str().to_owned();
    far.push("-far");
    PathBuf::from(far)
}

/// `includeStr` (#126), in the renamer: a file's text read beside the
/// program's (`--dir`), from a directory below or above, an absolute path,
/// in a module written inside the file; and where it is not one, a name
/// in scope by that name, of one's own, a `use`d one, a local, a parameter,
/// a pattern's; and what is wrong: no path, a path not a literal, a file
/// that is not there, a directory, one that is not UTF-8, one outside the
/// directory, however the path gets there. `{DIR}` is the directory, whole,
/// and `{NAME}` its last part.
const EMBED_CORNERS: &[&str] = &[
    "includeStr \"note.txt\"",
    "note : String\nnote = includeStr (\"note.txt\")\n\nnote",
    "includeStr \"note.txt\" ++ \"!\"",
    "x = includeStr \"sub/far.txt\"\ny = includeStr \"./sub/deeper/deep.txt\"\nz = includeStr \"sub/../note.txt\"\nw = includeStr \"empty.txt\"\nv = includeStr \"code.txt\"\nx",
    "x = includeStr \"{DIR}/sub/far.txt\"\ny = includeStr \"{DIR}/note.txt\"\nx",
    "module M where\n  @pub\n  t : String\n  t = includeStr \"sub/far.txt\"\n  module N where\n    u = includeStr \"note.txt\"\nM.t",
    "f : Int -> String\nf n = if n > 0 then includeStr \"note.txt\" else includeStr \"empty.txt\"\ng = \\x -> includeStr \"sub/far.txt\"\nh = let s = includeStr \"empty.txt\" in s\nf 1",
    "x = case includeStr \"empty.txt\" of\n  \"\" -> 0\n  _ -> 1\nx",
    // a name of that name in scope wins
    "includeStr : String -> String\nincludeStr s = s\n\nincludeStr \"note.txt\"",
    "let includeStr = \\(s : String) -> s in includeStr \"nope.txt\"",
    "module M where\n  @pub\n  includeStr : String -> String\n  includeStr s = s\n\nuse M (includeStr)\n\nincludeStr \"nope.txt\"",
    "case \"a\" of\n  includeStr -> includeStr",
    "f : (includeStr : String -> String) -> String\nf includeStr = includeStr \"nope.txt\"\n\nf (\\s -> s)",
    "x : includeStr \"note.txt\"\nx = 1\n\nx",
    "f : () -> () ! {includeStr \"note.txt\"}\nf u = u\n\n1",
    "M.includeStr \"note.txt\"",
    "module M where\n  @pub\n  f : Int\n  f = 1\nincludeStr \"note.txt\"",
    // what is wrong
    "includeStr",
    "x = includeStr\nx \"note.txt\"",
    "place : String\nplace = \"note.txt\"\n\nincludeStr place",
    "includeStr $ \"note.txt\"",
    "includeStr \"${\"note\"}.txt\"",
    "\"note.txt\" |> includeStr",
    "includeStr \"note.txt\" \"more\"",
    "includeStr \"nope.txt\"",
    "includeStr \"adir\"",
    "includeStr \"bad.bin\"",
    "includeStr \"sub\"",
    "includeStr \"{DIR}/nope.txt\"",
    "includeStr 3",
    "@cfg(windows)\nx = includeStr \"nope.txt\"\n@cfg(not(windows))\nx = includeStr \"note.txt\"\nx",
    // a file outside the directory, which is no repository or package
    "includeStr \"{DIR}-far/far.txt\"",
    "includeStr \"../{NAME}-far/far.txt\"",
    "includeStr \"sub/../../{NAME}-far/far.txt\"",
    "includeStr \"{DIR}/sub/../../{NAME}-far/far.txt\"",
];

/// [`EMBED_CORNERS`], `{DIR}` written as `dir`.
fn embed_programs(dir: &std::path::Path) -> Vec<(String, String)> {
    EMBED_CORNERS
        .iter()
        .enumerate()
        .map(|(i, src)| {
            let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            (format!("embed-corner-{i:02}"), src.replace("{DIR}", &dir.to_string_lossy()).replace("{NAME}", &name))
        })
        .collect()
}

#[test]
fn boot_embeds_as_this_compiler_does() {
    let dir = embedded_files("files");
    let programs = embed_programs(&dir);
    let dir_arg = dir.to_string_lossy().into_owned();
    // beside the files, and (absolute paths alone agreeing) with no directory
    for from in [Reading { cfg: harness_cfg(), dir: Some(dir.clone()) }, Reading { cfg: harness_cfg().with_flags("fast"), dir: Some(dir.clone()) }] {
        let key = from.cfg.key();
        agree_on(
            boot(),
            &["rename", "--cfg", &key, "--dir", &dir_arg, "--with", "_Std.txt"],
            &borrowed(&std_files()),
            &programs,
            |src| renamed_in(&from, src),
            renumbered,
        );
        agree_on(
            boot(),
            &["scc", "--dir", &dir_arg, "--cfg", &key, "--with", "_Std.txt"],
            &borrowed(&std_files()),
            &programs,
            |src| scced_in(&from, src),
            renumbered,
        );
        agree_on(
            boot(),
            &["types", "--cfg", &key, "--with", "_Std.txt", "--dir", &dir_arg],
            &borrowed(&std_files()),
            &programs,
            |src| typed_in(&from, src),
            |d| renumbered_by(d, '?'),
        );
    }
    // a trailing `/` on the directory is no different
    let from = Reading { cfg: harness_cfg(), dir: Some(dir.clone()) };
    let slashed = format!("{dir_arg}/");
    agree_on(
        boot(),
        &["rename", "--cfg", cfg_key(), "--dir", &slashed, "--with", "_Std.txt"],
        &borrowed(&std_files()),
        &programs,
        |src| renamed_in(&from, src),
        renumbered,
    );
    let absolute: Vec<(String, String)> = programs.iter().filter(|(_, src)| src.contains(&dir_arg) || !src.contains(".txt")).cloned().collect();
    agree_on(
        boot(),
        &["rename", "--cfg", cfg_key(), "--with", "_Std.txt"],
        &borrowed(&std_files()),
        &absolute,
        |src| renamed(src),
        renumbered,
    );
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(far_of(&dir));
}

/// A package's modules each read beside their own file, as the manifest
/// names it (`PackageSource::module_dir`): the root in `src/`, one below it
/// in `src/Deep/`, and the module written inside that file with it; and,
/// under `fast`, a path that goes up from `src/`.
#[test]
fn boot_embeds_in_a_package_as_this_compiler_does() {
    let dir = embedded_files("package");
    let src = dir.join("src");
    std::fs::create_dir_all(src.join("Deep")).unwrap();
    // (the package's files are those of the folder its manifest is in)
    std::fs::write(dir.join("Idyll.toml"), "[package]\nname = \"Main\"\n").unwrap();
    // (each file only where its module is, so that one read from anywhere
    // else is an error)
    std::fs::write(src.join("root.txt"), "the root's").unwrap();
    std::fs::write(src.join("Deep/deep.txt"), "the deep one's").unwrap();
    let modules: Vec<(Vec<String>, PathBuf, String)> = vec![
        (Vec::new(), src.join("Main.idl"), "use Deep (deep)\n\nroot : String\nroot = includeStr \"root.txt\"\n\nboth : String\nboth = root ++ deep\n\n@cfg(fast)\nfar : String\nfar = includeStr \"../sub/far.txt\"".to_string()),
        (vec!["Deep".to_string()], src.join("Deep/Deep.idl"), "@pub\ndeep : String\ndeep = includeStr \"deep.txt\"\n\nmodule Inner where\n  inner : String\n  inner = includeStr \"deep.txt\"".to_string()),
    ];
    let mut manifest = "Main\n".to_string();
    for (path, file, text) in &modules {
        std::fs::write(file, text).unwrap();
        let shown = if path.is_empty() { "-".to_string() } else { path.join(".") };
        manifest.push_str(&format!("{shown} {}\n", file.display()));
    }
    for cfg in [harness_cfg(), harness_cfg().with_flags("fast")] {
        let key = cfg.key();
        agree_on(
            boot(),
            &["package", "--cfg", &key, "--with", "_Std.txt"],
            &borrowed(&std_files()),
            &[("Main".to_string(), manifest.clone())],
            |_| typed_package("Main", &modules, &cfg),
            |d| renumbered_by(d, '?'),
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(far_of(&dir));
}

/// What each program is lowered from, as this compiler checks one to run
/// (`harness::linked_core`): checked as the program to run, linked with
/// Std where it uses it, its metavariables solved and what it never uses
/// left out, and written out as Core, whole.
#[test]
fn boot_links_as_this_compiler_does() {
    let files = std_files();
    agree_on(
        boot(),
        &["link", "--cfg", cfg_key(), "--with", "_Std.txt"],
        &borrowed(&files),
        &programs(),
        |src| linked_core(src),
        |d| renumbered_by(d, '?'),
    );
}

/// What each program is lowered to, as Cut's text (`harness::lowered`):
/// checked and linked as `boot_links_as_this_compiler_does` has it, lowered
/// as `pipeline` lowers a program it runs, unmarked, and printed. What
/// IdyllBoot/ does not lower yet is `(unsupported ..)`, counted (nothing of the
/// corpus is); where this compiler refuses one, IdyllBoot/ refuses it in the
/// same words. With them, [`VIEW_CORNERS`], which the corpus has none of
/// yet ([`MATCH_PATTERN_PROGRAMS`] are not: they need a package besides
/// Std, and this lowers with Std alone).
#[test]
fn boot_lowers_as_this_compiler_does() {
    let files = std_files();
    let mut programs = programs();
    programs.extend(VIEW_CORNERS.iter().enumerate().map(|(i, src)| (format!("view-corner-{i:02}"), src.to_string())));
    agree_on(
        boot(),
        &["lower", "--cfg", cfg_key(), "--with", "_Std.txt"],
        &borrowed(&files),
        &programs,
        |src| lowered(src),
        |d| d.to_string(),
    );
}

/// What the corpus has none of, lowered: the natives with no primitive
/// that only Std's `Ffi` and `Process` use (`lower/natives.rs`'s
/// `make_ffi`), the runtime's tuples made and taken apart; a nested type
/// indexed by a sum, shown (`typer.rs`'s `apart`); Std's pipes; and small
/// functions of a trait at a known instance, made the calls they make and
/// not (`lower/wrappers.rs`). With them, [`CODATA_CORNERS`]: codata
/// (docs/CODATA-PORT.md), which the corpus has none of yet; and
/// [`RUN_CORNERS`], which are run on Glade too.
const LOWER_CORNERS: &[&str] = &[
    // a nested type indexed by a natural number written with an addition:
    // only `Zero` at the depth its index says (`nats_apart`)
    "data N = Zz | Ss N\n\nuse N.*\n\nadd : N -> N -> N\nadd Zz m = m\nadd (Ss n) m = Ss (add n m)\n\ndata P : N -> Type -> Type where\n  Zero : {a : Type} -> a -> P Zz a\n  Succ : {a : Type} -> {n : N} -> P n (a, a) -> P (add n (Ss Zz)) a\n\nuse P.*\n\nSucc (Succ (Succ (Zero (((1, 2), (3, 4)), ((5, 6), (7, 8))))))\n",
    // a command run with a variable of its own: `envVar`, `processStatus`, `processStdout`, `processStderr`
    "use Std.Process (Output, runCommand, command, withEnv)\n\nmain : () -> () ! Process\nmain _ = case runCommand (withEnv \"A\" \"b\" (command \"true\")) of\n  Ok o -> if o.status == 0 then () else ()\n  Err e -> ()\n",
    // a C function called: `ffiArg`, `ffiAnswerInt`, `ffiAnswerText`, `ffiAnswerFloat`
    "use Std.Ffi as F\n\nmain : () -> () ! Process\nmain _ = case F.own () of\n  Ok lib -> (case F.function lib \"labs\" of\n    Ok f -> (case F.callInt f (F.Arg.Int 3 :: F.Arg.Float 1.5 :: F.Arg.String \"x\" :: Nil) of\n      Ok n -> (case F.callString f Nil of\n        Ok s -> (case F.callFloat f Nil of { Ok x -> (); Err e -> () })\n        Err e -> ())\n      Err e -> ())\n    Err e -> ())\n  Err e -> ()\n",
    // the prelude's pipes given all they take, the calls they make
    // (`lower/pipes.rs`): forward and backward, given more, inside a
    // recursive definition; a section and a pipe given less, the prelude's
    // functions
    "scale : Int -> List Int -> List Int\nscale k Nil = Nil\nscale k (x :: xs) = x * k :: scale k xs\n\ntotal : List Int -> Int\ntotal Nil = 0\ntotal (x :: xs) = x + total xs\n\nadd : Int -> Int -> Int\nadd a b = a + b\n\ncount : Int -> Int\ncount n = if n <= 0 then 0 else (n |> add 1) + count (n - 1)\n\nf : List Int -> Int\nf xs = xs |> scale 2 |> scale 3 |> total\n\ng : List Int -> Int\ng xs = total <| scale 3 <| scale 2 xs\n\nlet h = (|> total) in let k = (|>) (1 :: Nil) in (f (1 :: 2 :: Nil), g (3 :: Nil), (5 |> add) 6, (add <| 1) 2, h (4 :: Nil), k total, count 3)\n",
    // and where what is piped and what it is piped to both do something:
    // `x |> f` computes `x` first, `f <| x` computes `f` first
    "tick : Int -> Int ! Console\ntick n =\n  let\n    u = println n\n  in n\n\npick : Int -> (Int -> Int) ! Console\npick n =\n  let\n    u = println n\n  in \\x -> x * 10 + n\n\nmain : () -> () ! Console\nmain u =\n  let\n    a = println (tick 1 |> pick 2)\n  in println (pick 4 <| tick 3)\n",
    // a small function of a trait at a known instance, the call it makes
    // (`lower/wrappers.rs`): `toUInt8` at `Int`, through another such, a
    // superclass and a method the instance writes out, and given only what
    // computes nothing
    "trait Num a => Twice (a : Type) where\n  half : a -> a\n\ninstance Twice Int where\n  half n = n / 2\n\nback : {a : Type} -> Twice a => a -> a\nback x = half (x + x)\n\nagain : {a : Type} -> Twice a => a -> a\nagain x = half (back x)\n\ntrait Zero (a : Type) where\n  zero : a -> a\n\ninstance Zero Int where\n  zero n = 0\n\nnone : {a : Type} -> Zero a => a -> a\nnone x = zero x\n\nf : Int -> UInt8\nf k = toUInt8 (k + 1)\n\ng : Int -> Int\ng n = again n + none n\n\n(f 3, g 3)\n",
    // and where it stays the call it is: a body that does more than apply
    // things, a method that is a function defined inside its instance, an
    // instance with a field that computes, more than a few calls
    "clamp : {a : Type} -> Integer a => a -> a\nclamp x = if x < 0 then 0 else x\n\ntrait Desc (a : Type) where\n  desc : a -> Int\n\ninstance Desc Int where\n  desc = go where\n    go : Int -> Int\n    go n = if n <= 0 then 5 else go (n - 1)\n\ndesc2 : {a : Type} -> Desc a => a -> Int\ndesc2 x = desc x\n\ntrait Unit (a : Type) where\n  one : a\n  plus3 : a -> a -> a -> a\n\ninstance Unit Int where\n  one = 6 / 6\n  plus3 x y z = x + y + z\n\nthree : {a : Type} -> Unit a => a -> a\nthree x = plus3 one one one\n\nd0 : {n : Type} -> Num n => n -> n\nd0 x = x + x\n\nd1 : {n : Type} -> Num n => n -> n\nd1 x = d0 x + d0 x\n\nd2 : {n : Type} -> Num n => n -> n\nd2 x = d1 x + d1 x\n\nd3 : {n : Type} -> Num n => n -> n\nd3 x = d2 x + d2 x\n\nd4 : {n : Type} -> Num n => n -> n\nd4 x = d3 x + d3 x\n\n(clamp (3 : Int), desc2 (3 : Int), three (0 : Int), d4 (1 : Int))\n",
    // and where what it is given would be computed at another time, or
    // twice, or never: a method that does something before it is given all
    // its arguments, an argument it drops
    "trait T (a : Type) where\n  fun : a -> (a -> a ! Console) ! Console\n\nmk : Int -> (Int -> Int ! Console) ! Console\nmk a = let () = writeLine \"mk\" in \\b -> a + b\n\ninstance T Int where\n  fun = mk\n\nw : {a : Type} -> T a => a -> a -> a ! Console\nw x y = fun x y\n\ntrait Zero (a : Type) where\n  zero : a -> a\n\ninstance Zero Int where\n  zero n = 0\n\nnone : {a : Type} -> Zero a => a -> a\nnone x = zero x\n\nsay : Int -> Int ! Console\nsay n = let () = writeLine (\"say \" ++ showInt n) in n\n\nmain : () -> () ! Console\nmain () = writeLine (showInt (w (say 1) (say 2) + none (say 3)))\n",
    // a local function's own variables, at the levels of the top-level
    // definitions after the one it is in, which are not used for them
    // (`prune.rs`)
    "f : Int -> Int -> Int\nf a b = let { g : Int -> Int; g 0 = b; g x = x } in g a\n\nk : Int\nk = 7\n\nm : String\nm = \"unused\"\n\nf 2 3\n",    // natural numbers held as numbers (`lower/nats.rs`): a function of
    // each shape that need not count (`counting.rs`), taking one step beside
    // its body as written, `#counted`: down one argument by successors
    // (none, one, two), by another argument added (on either side), by an
    // `Int` (either side, one and two), inside a box; down both at once
    // (wrapping none and one); down the second argument
    "data P = Z | S P\n\nuse P.*\n\ndrop : P -> P -> P\ndrop Z m = m\ndrop (S n) m = drop n m\n\nplus : P -> P -> P\nplus Z m = m\nplus (S n) m = S (plus n m)\n\ndouble : P -> P\ndouble Z = Z\ndouble (S n) = S (S (double n))\n\ntimesL : P -> P -> P\ntimesL Z m = Z\ntimesL (S n) m = plus m (timesL n m)\n\ntimesR : P -> P -> P\ntimesR Z m = Z\ntimesR (S n) m = plus (timesR n m) m\n\ncount : P -> Int\ncount Z = 0\ncount (S n) = 1 + count n\n\ncount2 : P -> Int\ncount2 Z = 5\ncount2 (S n) = count2 n + 2\n\nminus : P -> P -> P\nminus Z m = Z\nminus (S n) Z = S n\nminus (S n) (S m) = minus n m\n\nsame : P -> P -> Bool\nsame Z Z = True\nsame Z (S m) = False\nsame (S n) Z = False\nsame (S n) (S m) = same n m\n\nmax : P -> P -> P\nmax Z m = m\nmax (S n) Z = S n\nmax (S n) (S m) = S (max n m)\n\naddR : P -> P -> P\naddR n Z = n\naddR n (S m) = S (addR n m)\n\ncopied : (m : [1] P) -> P []\ncopied Z = [Z]\ncopied (S m) = let [k] = copied m in [S k]\n\nthree : P\nthree = S (S (S Z))\n\n(count (drop three three), count (double three), count (timesL three three), count (timesR three (S Z)), count2 three, count (minus three (S Z)), same three three, count (max three (S Z)), count (addR three three), let [c] = copied three in count c)\n",
    // and functions of no shape: on an erased number, a local one, one
    // that takes an `Int` too, one that adds the number it takes apart,
    // one whose number is a type variable's; and one whose type is a
    // synonym of a type of natural numbers, which is one
    "data P = Z | S P\n\nuse P.*\n\nplus : P -> P -> P\nplus Z m = m\nplus (S n) m = S (plus n m)\n\nkeep : (e : [0] P) -> P -> P\nkeep e Z = Z\nkeep e (S n) = S (keep e n)\n\nouter : P -> P\nouter x = go x\n  where\n    go : P -> P\n    go Z = Z\n    go (S n) = S (go n)\n\nmixed : Int -> P -> P\nmixed k Z = Z\nmixed k (S n) = S (mixed k n)\n\nself : P -> P\nself x = case x of\n  Z -> Z\n  S n -> plus x (self n)\n\nQ : Type\nQ = P\n\nviaQ : Q -> P\nviaQ Z = Z\nviaQ (S n) = S (viaQ n)\n\ngen : {a : Type} -> a -> P -> P\ngen x Z = Z\ngen x (S n) = S (gen x n)\n\ntoI : P -> Int\ntoI Z = 0\ntoI (S n) = 1 + toI n\n\n(toI (keep Z (S Z)), toI (outer (S (S Z))), toI (mixed 3 (S Z)), toI (self (S (S Z))), toI (viaQ (S Z)), toI (gen 1 (S Z)))\n",
    // a literal at a type of natural numbers worked out when compiled
    // (`Typer::counted_literal`): `0`, `1024`, and `1025`, which is not; a
    // function of an `Int` to a type of them; one that prints; one that may
    // not end
    "use Std.Num.Nat as N\n\ndata P = Z | S P\n\nuse P.*\n\ng : Int -> P\ng n = if n <= 0 then Z else S Z\n\nh : Int -> Nat ! Console\nh n =\n  let\n    u = writeLine \"h\"\n  in 2\n\nd : Int -> Nat ! Div\nd n = if n <= 0 then 0 else d (n - 1)\n\ntoI : P -> Int\ntoI Z = 0\ntoI (S n) = 1 + toI n\n\nmain : () -> () ! {Console, Div}\nmain u =\n  let\n    a = (0 : Nat)\n    b = (1024 : Nat)\n    c = (1025 : Nat)\n  in writeLine (showInt (toI (g 7)) ++ \" \" ++ showInt (N.toInt (N.plus (N.plus a b) (N.plus c (N.plus (h 3) (d 2))))))\n",
    // a `case` on one with a wildcard, with the zero last, nested; a
    // successor in a pair, a `let`, a handler's clause, what a function
    // value is given and a `cocase`
    "data P = Z | S P\n\nuse P.*\n\nisZ : P -> Bool\nisZ (S n) = False\nisZ _ = True\n\nlast : P -> Int\nlast (S n) = 1\nlast Z = 0\n\nhalf : P -> P\nhalf Z = Z\nhalf (S Z) = Z\nhalf (S (S n)) = S (half n)\n\neffect Ask where\n  ask : () -> P\n\nasked : () -> P ! Ask\nasked u = S (ask ())\n\nap : (P -> P) -> P -> P\nap f x = f (S x)\n\ncodata Box where\n  Get : Box -> P\n\nmk : P -> Box\nmk n = cocase\n  Get -> S n\n\n((S Z, S (S Z)), let x = S Z in S x, isZ Z, isZ (S Z), last (S Z), half (S (S (S Z))), handle asked () with\n  return x -> S x\n  ask u k -> k (S (S Z)), ap (\\y -> S y) Z, (mk Z).Get)\n",
    // shown: inside `Just` and a list, and a program with nothing but a
    // string to show
    "(Just (3 : Nat), (1 :: 2 :: Nil : List Nat), \"hi\")\n",
    "\"hi\"\n",
    // a hole solved to a number above 64, read back by halves (`let h = ..
    // in plus h h`), kept to run
    "use Std.Eq (Eq)\nuse Std.Eq.Eq.*\n\npick : (n : Nat) -> Eq n 100 -> Nat\npick n e = n\n\npick _ Refl\n",
    // loops in a `where`, a `let` and an instance method's `where` that
    // `@terminating` vouches for (#349)
    "fib : Int -> Int\nfib = loop 0 1\n  where\n    @terminating\n    loop : Int -> Int -> Int -> Int\n    loop a b i\n      | i == 0 = a\n      | otherwise = loop b (a + b) (i - 1)\n\nfib 10\n",
    "f : Int -> Int\nf n =\n  let @terminating\n      down : Int -> Int\n      down k = if k == 0 then 0 else down (k - 1)\n  in down n\n\nf 3\n",
    "trait Count (a : Type) where\n  count : a -> Int\n\ninstance Count Int where\n  count n = go n\n    where\n      @terminating\n      go : Int -> Int\n      go k = if k == 0 then 0 else 1 + go (k - 1)\n\ncount 4\n",
];

#[test]
fn boot_lowers_the_corners_as_this_compiler_does() {
    let files = std_files();
    let mut programs: Vec<(String, String)> =
        LOWER_CORNERS.iter().chain(RUN_CORNERS).enumerate().map(|(i, src)| (format!("lower-corner-{i:02}"), src.to_string())).collect();
    programs.extend(CODATA_CORNERS.iter().enumerate().map(|(i, src)| (format!("codata-corner-{i:02}"), src.to_string())));
    agree_on(
        boot(),
        &["lower", "--cfg", cfg_key(), "--with", "_Std.txt"],
        &borrowed(&files),
        &programs,
        |src| lowered(src),
        |d| d.to_string(),
    );
}

/// What each program does run on the reference interpreter
/// (`harness::evaluated`): checked and linked as
/// `boot_links_as_this_compiler_does` has it, and run by `idyll_eval` as
/// the compiler runs a macro's call or a derive written in Idyll, in a
/// captured world, with `EVAL_FUEL` steps; IdyllBoot/'s `Machine.idl` the
/// same. Both say what was printed, and printed as errors, then the answer
/// as the REPL shows it and how many steps it took, or why it stopped: as
/// running out of steps is something a program can be seen to do, each
/// step is counted as `idyll_eval` counts it. With the corpus, `idyll-eval`'s
/// own programs of codata (`tests/codata.rs`), [`CODATA_CORNERS`],
/// [`LOWER_CORNERS`], [`RUN_CORNERS`] and [`EVAL_CORNERS`].
#[test]
fn boot_evaluates_as_idyll_eval() {
    let files = std_files();
    let mut programs = programs();
    let corners = EVAL_CORNERS.iter().chain(IDYLL_EVAL_CODATA).chain(CODATA_CORNERS).chain(LOWER_CORNERS).chain(RUN_CORNERS);
    programs.extend(corners.enumerate().map(|(i, src)| (format!("eval-corner-{i:02}"), src.to_string())));
    agree_on(
        boot(),
        &["evaluate", "--cfg", cfg_key(), "--with", "_Std.txt"],
        &borrowed(&files),
        &programs,
        |src| evaluated(src),
        |d| d.to_string(),
    );
}

/// A run stopped for want of steps, at the step `idyll_eval` stops it at:
/// each of [`EVAL_CORNERS`] given one step, a few hundred, as many as it
/// takes and one fewer (`-- fuel N` on its first line says how many, to
/// both).
#[test]
fn boot_runs_out_of_fuel_as_idyll_eval() {
    let files = std_files();
    let steps = |src: &str| evaluated(src).lines().find_map(|l| l.strip_prefix("steps ").and_then(|n| n.parse::<u64>().ok()));
    let mut programs = Vec::new();
    for (i, src) in EVAL_CORNERS.iter().enumerate() {
        let mut fuels = vec![1, 300];
        fuels.extend(steps(src).into_iter().flat_map(|n| [n - 1, n]));
        for fuel in fuels {
            programs.push((format!("eval-corner-{i:02}-fuel-{fuel}"), format!("-- fuel {fuel}\n{src}")));
        }
    }
    let tripped = programs.iter().filter(|(_, src)| evaluated(src).ends_with("stopped out of fuel")).count();
    eprintln!("evaluate: {tripped} of {} runs out of fuel", programs.len());
    assert!(tripped > EVAL_CORNERS.len(), "too few runs ran out of fuel");
    agree_on(
        boot(),
        &["evaluate", "--cfg", cfg_key(), "--with", "_Std.txt"],
        &borrowed(&files),
        &programs,
        |src| evaluated(src),
        |d| d.to_string(),
    );
}

/// `idyll-eval`'s `tests/codata.rs`: a tree walked by a visitor, a stream
/// observed as far as wanted, and a codata value, which has nothing to
/// show.
const IDYLL_EVAL_CODATA: &[&str] = &[
    "codata TreeVisitor (a : Type) where\n  VisitLeaf   : TreeVisitor a -> Int -> a\n  VisitBranch : TreeVisitor a -> a -> a -> a\n\ncodata Tree : Type 1 where\n  Walk : Tree -> {a : Type} -> TreeVisitor a -> a\n\nleaf : Int -> Tree\n(leaf x).Walk v = v.VisitLeaf x\n\nbranch : Tree -> Tree -> Tree\n(branch l r).Walk v = v.VisitBranch (l.Walk v) (r.Walk v)\n\nsumming : TreeVisitor Int\nsumming = cocase\n  VisitLeaf n -> n\n  VisitBranch a b -> a + b\n\n(branch (leaf 1) (branch (leaf 2) (leaf 3))).Walk summing\n",
    "codata TreeVisitor (a : Type) where\n  VisitLeaf   : TreeVisitor a -> Int -> a\n  VisitBranch : TreeVisitor a -> a -> a -> a\n\ncodata Tree : Type 1 where\n  Walk : Tree -> {a : Type} -> TreeVisitor a -> a\n\nleaf : Int -> Tree\n(leaf x).Walk v = v.VisitLeaf x\n\nbranch : Tree -> Tree -> Tree\n(branch l r).Walk v = v.VisitBranch (l.Walk v) (r.Walk v)\n\nsumming : TreeVisitor Int\nsumming = cocase\n  VisitLeaf n -> n\n  VisitBranch a b -> a + b\n\nTree.Walk (leaf 4) summing\n",
    "codata Stream (a : Type) where\n  Head : Stream a -> a\n  Tail : Stream a -> Stream a\n\n@terminating\nnats : Int -> Stream Int\n(nats n).Head = n\n(nats n).Tail = nats (n + 1)\n\n(nats 3).Tail.Tail.Head\n",
    "codata TreeVisitor (a : Type) where\n  VisitLeaf   : TreeVisitor a -> Int -> a\n  VisitBranch : TreeVisitor a -> a -> a -> a\n\nsumming : TreeVisitor Int\nsumming = cocase\n  VisitLeaf n -> n\n  VisitBranch a b -> a + b\n\nsumming\n",
];

/// What the corpus has few of, run: handlers and their resumptions, the
/// world's operations, the natives (sized integers, floats, bits, hashes,
/// strings, bytes, arrays, cells, compact regions), what stops a program
/// (dividing by zero, an index out of bounds, `exit`, a failed test,
/// giving up), the answer shown (strings with every kind of character,
/// tuples, lists, arrays, a function), and a run that never ends.
const EVAL_CORNERS: &[&str] = &[
    // a handler that resumes twice, and one that never does
    "effect Choose where\n  @many flip : Unit -> Bool\n\npick : Unit -> Int ! Choose\npick u = if flip () then 1 else 10\n\nhandle pick () with\n  return x -> x * 2\n  flip _ k -> k True + k False\n",
    "effect Fail where\n  fail : Unit -> Int\n\nsafeDiv : (a : [] Int) -> (b : [] Int) -> Int ! Fail\nsafeDiv a b = if b == 0 then fail () else a / b\n\n(handle safeDiv 7 0 with\n  return x -> x + 1\n  fail _ k -> 0, handle safeDiv 7 2 with\n  return x -> x + 1\n  fail _ k -> 0)\n",
    // state threaded through a handler's answer, and nested handlers
    "effect State (s : Type) where\n  get : Unit -> s\n  put : (x : [] s) -> Unit\n\ncounter : Unit -> Int ! State Int\ncounter u =\n  let a = get () in\n  let b = put (a + 1) in\n  let c = get () in\n  c * 10\n\nrun : (s : [] Int) -> Int\nrun s0 = ((handle counter () with\n  return x -> \\(s : [] Int) -> x\n  get _ k -> \\(s : [] Int) -> k s s\n  put s2 k -> \\(s : [] Int) -> k () s2) : (s : [] Int) -> Int) s0\n\nrun 4\n",
    // the world's: printing, errors, logging, random numbers, input
    "main : () -> () ! Eff\nmain u =\n  let _ = writeLine \"out\"\n      _ = writeError \"err\\n\"\n      _ = Std.Log.info \"logged\"\n      _ = println (intBetween 10 20)\n      _ = println (nextInt ())\n      _ = println (nextSeed ())\n  in case readLine () of\n    Just l -> writeLine l\n    Nothing -> writeLine \"no input\"\n",
    // stopped: by `exit`, by a failed test, by giving up, by dividing by
    // zero, by an index out of bounds
    "main : () -> () ! Eff\nmain u = let _ = writeLine \"before\" in exit 3\n",
    "main : () -> () ! {Test, Console}\nmain u = let _ = writeLine \"testing\" in fail \"it is wrong\"\n",
    "use Std.Exn (abort)\n\nmain : () -> () ! {Console, Std.Exn.Abort}\nmain u = let _ = writeLine \"about to give up\" in abort \"gave up\"\n",
    "let z = 0 in 7 / z\n",
    "Std.Collections.Array.getOr 9 #[1; 2] 5 + Std.Collections.Array.length (Std.Collections.Array.push #[1; 2] 3)\n",
    // sized integers: wrapping, dividing, comparing, shown; and bits
    "(toInt8 127 + toInt8 1, toUInt8 3 - toUInt8 5, toInt16 (0 - 7) / toInt16 2, toInt32 (0 - 7) % toInt32 2, toUInt64 (0 - 1), toUInt64 (0 - 1) / toUInt64 3, toUInt64 (0 - 1) > toUInt64 1, toInt (toUInt32 (0 - 1)), toFloat (toUInt64 (0 - 1)))\n",
    "use Std.Num.Bits (bitAnd, bitOr, bitXor, bitNot, shl, shr, ushr, popCount)\n\n(bitAnd 12 10, bitOr 12 10, bitXor 12 10, bitNot 5, shl 1 65, shr (0 - 8) 1, ushr (0 - 8) 60, popCount (0 - 1), shl (toInt8 1) 7, shr (toInt8 (0 - 128)) 3, ushr (toInt8 (0 - 128)) 3, bitNot (toUInt16 0), popCount (toUInt64 (0 - 1)))\n",
    // floats: arithmetic, shown, floored, converted
    "sq : Float -> Float\nsq x = x * x\n\n(1.5 + 2.25, 1.0 / 3.0, 2.0 * 3.0, floor (0.0 - 1.5), toFloat32 0.1, toFloat64 (toFloat32 0.1), sq (sq (sq (sq (sq (sq (sq (sq (sq 10.0)))))))), 0.1 + 0.2 == 0.3, 1.0 < 2.0, 0.0 - sq (sq (sq (sq (sq (sq (sq (sq (sq 10.0)))))))), 100000000000000000000.0, 0.000001)\n",
    "floor (1.0 / 0.0)\n",
    // hashes of every kind
    "use Std.Hash (hash)\n\n(hash 42, hash \"hello\", hash 'x', hash True, hash 1.5, hash (toUInt64 (0 - 1)), hash (toInt8 (0 - 3)), hash (toFloat32 2.5))\n",
    // strings, characters and bytes
    "(Std.String.byteLength \"héllo\", Std.String.byteOrStop \"héllo\" 1, Std.String.slice \"héllo\" 0 2, Std.String.compareBytes \"ab\" \"b\", Std.String.search \"a,b,c\" \",\" 2, Std.String.fromCharArray (Std.String.toCharArray \"λx\"), Std.Char.code 'é', Std.Char.fromCode 955, Std.Bytes.toHex (Std.Bytes.fromString \"hé\"), Std.Bytes.toString (Std.Bytes.fromString \"ok\"), Std.Bytes.fromHex \"0aff\", Std.Bytes.fromHex \"0\")\n",
    "Std.String.byteOrStop \"abc\" 3\n",
    "Std.Char.fromCode 55296\n",
    // the answer shown: escapes, tuples, lists, nested lists, arrays,
    // boxes, what a constructor's erased field is
    "(\"tab\\there \\\"q\\\" \\\\ \\u{7f} \\u{200b} \\u{301} é 😀\", '\\n', '\\'', '\"', 'é', (1, (2, 3)), ((1, 2), 3), (1 :: Nil) :: Nil, Just (1 :: 2 :: Nil), Std.Collections.Array.fromList (1 :: 2 :: Nil), Std.Collections.Array.fromList (True :: Nil), (), #[1, 2])\n",
    "data P (a : Type) = MkP a\n\nf : {a : Type} -> a -> P a\nf x = P.MkP x\n\n(f True, \\(x : Int) -> x)\n",
    // arrays from lists and back, sliced, set, concatenated
    "(Std.Collections.Array.toList (Std.Collections.Array.slice (Std.Collections.Array.fromList (1 :: 2 :: 3 :: 4 :: Nil)) 1 3), Std.Collections.Array.replace (Std.Collections.Array.fromList (1 :: 2 :: 3 :: Nil)) 0 9, Std.Collections.Array.append (Std.Collections.Array.fromList (1 :: Nil)) (Std.Collections.Array.fromList (2 :: 3 :: Nil)), Std.Collections.Array.withoutLast (Std.Collections.Array.fromList (1 :: 2 :: Nil)), Std.Collections.Array.slice (Std.Collections.Array.fromList (1 :: 2 :: 3 :: Nil)) 2 1)\n",
    // cells
    "f : () -> (Int, Int) ! Mut\nf u = let r = Std.Ref.new 1 in let a = Std.Ref.get r in let w = Std.Ref.set r 2 in (a, Std.Ref.get r)\n\nf ()\n",
    // compact regions: what is shared counted once, what is added again not
    // counted again, and what cannot go in refused
    "data Pt = Pt Int Int\n\nxs : List Pt\nxs = Pt 1 2 :: Pt 3 4 :: Nil\n\nc : Std.Compact.Compact (List Pt, List Pt)\nc = Std.Compact.make (xs, xs)\n\nd : Std.Compact.Compact (List Pt)\nd = Std.Compact.add c (Pt 0 0 :: xs)\n\n(Std.Compact.size c, Std.Compact.size d, Std.Compact.get d)\n",
    "data Box a = Box a\n\nsized : {a : Type} -> (x : [] a) -> Int\nsized x = Std.Compact.size (Std.Compact.make (Box x))\n\nf : () -> Int ! Mut\nf u = sized (Std.Ref.new 1)\n\nf ()\n",
    // a recursive definition, evaluated again where it was defined, and a
    // run that never ends
    "sumTo : Int -> Int ! Div\nsumTo n = if n <= 0 then 0 else n + sumTo (n - 1)\n\nsumTo 100\n",
    "loop : Int -> Int ! Div\nloop n = loop (n + 1)\n\nloop 0\n",    // `otherwise` under a `where`: a parameter called that, and what the
    // `where` binds, are what the last guard tests
    "pick : Bool -> Int -> Int\npick otherwise n\n  | n < 0 = m\n  | otherwise = n\n  where m = 0\npick _ n = 7\n\npick True 3 + pick False 3 * 10\n",
    "pick : Int -> Int\npick n\n  | n < 0 = 0\n  | otherwise = n\n  where otherwise = n > 5\npick n = 7\n\npick 9 + pick 3 * 10\n",
    // loops in a `where`, a `let` and an instance method's `where` that
    // `@terminating` vouches for (#349)
    "fib : Int -> Int\nfib = loop 0 1\n  where\n    @terminating\n    loop : Int -> Int -> Int -> Int\n    loop a b i\n      | i == 0 = a\n      | otherwise = loop b (a + b) (i - 1)\n\nfib 10\n",
    "f : Int -> Int\nf n =\n  let @terminating\n      down : Int -> Int\n      down k = if k == 0 then 0 else down (k - 1)\n  in down n\n\nf 3\n",
    "trait Count (a : Type) where\n  count : a -> Int\n\ninstance Count Int where\n  count n = go n\n    where\n      @terminating\n      go : Int -> Int\n      go k = if k == 0 then 0 else 1 + go (k - 1)\n\ncount 4\n",
];

/// What the checks of Cut find of what each program is lowered to
/// (`harness::held`, `findings`): `idyllic_cut::check`'s `check` (each
/// place, then where functions go), `each_place`, `certain`, and
/// `copies::check`; or, where there is no Cut, what `lower` says. Of the
/// corpus, `check` finds the calls that never happen (`support/held.rs`'s
/// `NEVER`), and `certain` nothing: [`CUT_CORNERS`] are what it finds
/// something in.
#[test]
fn boot_holds_cut_as_this_compiler_does() {
    let files = std_files();
    let mut programs = programs();
    programs.extend(VIEW_CORNERS.iter().enumerate().map(|(i, src)| (format!("view-corner-{i:02}"), src.to_string())));
    programs.extend(LOWER_CORNERS.iter().chain(RUN_CORNERS).enumerate().map(|(i, src)| (format!("lower-corner-{i:02}"), src.to_string())));
    programs.extend(CODATA_CORNERS.iter().enumerate().map(|(i, src)| (format!("codata-corner-{i:02}"), src.to_string())));
    agree_on(
        boot(),
        &["held", "--cfg", cfg_key(), "--with", "_Std.txt"],
        &borrowed(&files),
        &programs,
        |src| held(src),
        |d| d.to_string(),
    );
}

/// Cut written by hand, for the checks of Cut (`held`): each wrong in a way
/// the lowering never is, so that what `check`, `certain`, where functions
/// go and the back end's copies say of it is said (the corpus's Cut has
/// nothing for `certain` to say). Some are `idyllic-cut`'s own tests'
/// (`idyllic-cut/tests/check.rs`); the rest one for each thing said.
const CUT_CORNERS: &[&str] = &[
    // a name not bound; a continuation not bound; a value nothing declares
    r##"cut 0
entry idyll:Main/"#entry"
answer none

def idyll:Main/"#entry" (; k_1: ptr) =
  <x_9 | μ̃ y_2: i64.
    <idyll:Main/nothing | μ̃ z_3: ptr.
      <y_2 | j_4>>>
"##,
    // a constructor given nothing that takes two, one given too few, one no data declares
    r##"cut 0
entry idyll:Main/"#entry"
answer none

data idyll:Main/P { Pair(i64, str); None }

def idyll:Main/"#entry" (; k_1: ptr) =
  <idyll:Main/P.Pair | μ̃ a_2: ptr.
    <idyll:Main/P.Pair(1) | μ̃ b_3: ptr.
      <idyll:Main/Q.Q(1) | μ̃ c_4: ptr.
        <idyll:Main/P.None | k_1>>>>
"##,
    // a field given what it is not; two of one representation variable unlike
    r##"cut 0
entry idyll:Main/"#entry"
answer none

data idyll:Main/P <'a> { Pair(i64, str); Two('a, 'a); One('a) }

def idyll:Main/"#entry" (; k_1: ptr) =
  <idyll:Main/P.Pair("s", 2) | μ̃ a_2: ptr.
    <idyll:Main/P.Two(1, "s") | μ̃ b_3: ptr.
      <idyll:Main/P.Two(unit, 2.5) | μ̃ c_4: ptr.
        <idyll:Main/P.Two(true, '\u{61}') | μ̃ d_5: ptr.
          <idyll:Main/P.One(idyll:Main/P.One(3)) | k_1>>>>>
"##,
    // a field matched out as what it is not; as many bound as it has not;
    // two of one representation variable bound unlike; a tuple's fields
    r##"cut 0
entry idyll:Main/"#entry"
answer none

data idyll:Main/P <'a> { Pair(i64, str); Two('a, 'a); Box(any) }

def idyll:Main/"#entry" (p_1: ptr; k_2: ptr) =
  <p_1 | case {
    idyll:Main/P.Pair(a_3: str, b_4: str) =>
      <a_3 | k_2>;
    idyll:Main/P.Two(c_5: i64, d_6: str) =>
      <c_5 | k_2>;
    idyll:Main/P.Box(e_7: i64) =>
      <e_7 | k_2>;
    idyll:Main/P.Box(f_8: ptr, g_9: ptr) =>
      <f_8 | k_2>;
    idyll:Main/Q.Q =>
      <0 | k_2>;
    #tuple(h_10: f64, i_11: char) =>
      <h_10 | k_2>
  }>
"##,
    // a computation where a value is wanted; a `let` given what it is not
    r##"cut 0
entry idyll:Main/"#entry"
answer none

def idyll:Main/"#entry" (; k_1: ptr) =
  let x_2: i64 = μ j_3. <1 | j_3> in
  let y_4: str = 3 in
  let z_5: unit = 4 in
  let w_6: any = 5 in
  let v_7: ptr = "s" in
  let u_8: bool = desc(i64) in
  <x_2 | k_1>
"##,
    // a call given too few, a definition that is none, a descriptor not given
    r##"cut 0
entry idyll:Main/"#entry"
answer none

def idyll:Main/id <'a_2 = d_1> (d_1: desc, x_3: 'a_2; k_4: ptr) =
  <x_3 | k_4>

def idyll:Main/two (a_5: i64, b_6: str; k_7: ptr) =
  <a_5 | k_7>

def idyll:Main/"#entry" (; k_8: ptr) =
  idyll:Main/two(1; μ̃ x_9: i64.
    idyll:Main/three(1, 2, 3; μ̃ y_10: i64.
      idyll:Main/id(3, 4; μ̃ z_11: i64.
        idyll:Main/id(desc(str), 4; μ̃ w_12: str.
          idyll:Main/two("s", 4; k_8)))))
"##,
    // what a continuation takes, what is matched on and called, and the
    // entry's answer, given what they are not
    r##"cut 0
entry idyll:Main/"#entry"
answer str

def idyll:Main/f (x_1: i64; k_2: ptr) =
  <μ j_3.
    <"s" | j_3> | μ̃ y_4: i64.
    <y_4 | case {
      #tuple(a_5: i64) =>
        <a_5 | apply(1; μ̃ b_6: i64.
          <b_6 | k_2>)>
    }>>

def idyll:Main/"#entry" (; k_7: ptr) =
  idyll:Main/f(1; μ̃ r_8: i64.
    <r_8 | k_7>)
"##,
    // a `val` that is not what it says; an operation that is none, given
    // too few, a clause that takes too many and as what it is not
    r##"cut 0
entry idyll:Main/"#entry"
answer none

effect idyll:Main/E { ask(i64, str) -> i64; tell(ptr) -> unit }

val idyll:Main/v : str =
  <3 | halt>

def idyll:Main/"#entry" (; k_1: ptr) =
  handle {
    idyll:Main/E.ask(a_2: str, b_3: str, c_4: i64; r_5: ptr, k_6: ptr) =>
      <r_5 | resume(1; k_6)>;
    idyll:Main/E.tell(a_7: unit; r_8: ptr, k_9: ptr) =>
      <r_8 | resume(unit; k_9)>;
    idyll:Main/F.nope(; r_10: ptr, k_11: ptr) =>
      <0 | k_11>;
    return(x_12: i64; k_13: ptr) =>
      <x_12 | k_13>
  } in μ b_14.
    perform idyll:Main/E.ask("s"; μ̃ n_15: str.
      perform idyll:Main/E.ask(1, 2; μ̃ m_16: i64.
        perform idyll:Main/F.nope(; b_14)))
  ; k_1
"##,
    // primitives given what they are not
    r##"cut 0
entry idyll:Main/"#entry"
answer none

def idyll:Main/"#entry" (; k_1: ptr) =
  prim stringByteLength(3; μ̃ a_2: i64.
    prim add(a_2, "s"; μ̃ b_3: i64.
      prim eq(1.5, 2; μ̃ c_4: bool.
        prim charCode(1; μ̃ d_6: i64.
          prim stringSlice("s", "t", 2.0; μ̃ e_7: str.
            prim concatStrings("s"; μ̃ f_8: str.
              prim stringCompare(1, 2; μ̃ g_9: i64.
                prim arrayLen(1; μ̃ h_10: i64.
                  prim arrayPush(true, 1; μ̃ i_11: ptr.
                    prim stringToChars(1; μ̃ j_12: i64.
                      prim if(3; μ̃ u_5: unit.
                        <j_12 | k_1>, μ̃ u_13: unit.
                        <0 | k_1>)))))))))))
"##,
    // a natural number held as a big integer (`lower/nats.rs`): `toBig`
    // given what is no `i64`, and an `i64` put first beside a `ptr`; a
    // `ptr` put first beside an `i64`, which is how one is computed with
    r##"cut 0
entry idyll:Main/"#entry"
answer none

def idyll:Main/"#entry" (; k_1: ptr) =
  prim toBig(true; μ̃ a_2: ptr.
    prim add(1, a_2; μ̃ b_3: i64.
      prim add(a_2, 1; μ̃ c_4: ptr.
        prim eq(c_4, 0; μ̃ d_5: bool.
          prim sub(c_4, 1; μ̃ e_6: ptr.
            prim mul(e_6, 2; μ̃ f_7: ptr.
              prim lt(f_7, a_2; μ̃ g_8: bool.
                <f_7 | k_1>)))))))
"##,
    // a value at `'a` bound again, `any` taken out as what it is, a word
    // given at a representation variable a descriptor says
    r##"cut 0
entry idyll:Main/"#entry"
answer none

def idyll:Main/f <'a_2 = d_1> (d_1: desc, x_3: 'a_2, y_4: any; k_5: ptr) =
  <x_3 | μ̃ s_6: str.
    <y_4 | μ̃ n_7: i64.
      <y_4 | μ̃ p_8: ptr.
        <s_6 | μ̃ t_9: 'a_2.
          <n_7 | μ̃ u_10: any.
            <y_4 | k_5>>>>>>

def idyll:Main/g <'b_12 = e_11> (e_11: desc, x_13: 'b_12; k_14: ptr) =
  idyll:Main/f(e_11, x_13, 3; μ̃ r_15: 'b_12.
    <r_15 | k_14>)

def idyll:Main/"#entry" (; k_16: ptr) =
  idyll:Main/g(desc(i64), "s"; k_16)
"##,
    // what a call gives, wanted as what it is not, by the ways it gives it
    r##"cut 0
entry idyll:Main/"#entry"
answer none

def idyll:Main/s (; k_1: ptr) =
  <"s" | k_1>

def idyll:Main/n (b_2: bool; k_3: ptr) =
  prim if(b_2; μ̃ u_4: unit.
    <1 | k_3>, μ̃ u_5: unit.
    idyll:Main/s(; k_3))

def idyll:Main/m (; k_6: ptr) =
  <idyll:Main/P.Box(1) | k_6>

def idyll:Main/"#entry" (; k_7: ptr) =
  idyll:Main/s(; μ̃ a_8: i64.
    idyll:Main/n(true; μ̃ b_9: f64.
      idyll:Main/s(; μ̃ c_10: any.
        idyll:Main/m(; μ̃ d_11: any.
          idyll:Main/n(false; μ̃ e_12: any.
            <e_12 | k_7>)))))

data idyll:Main/P { Box(i64) }
"##,
    // a program to debug: its positions and names are read and looked
    // through
    r##"cut 0
entry idyll:Main/"#entry"
answer none

source idyll:App/"src/Main.idl" = "/home/me/App/src/Main.idl"

val idyll:App/total @"total" : i64 =
  @idyll:App/"src/Main.idl":40-45 prim add(1, "two"; halt)

def idyll:App/double @"double" (x_1: i64 @"x" "Int"; k_2: ptr) ! {} =
  @idyll:App/"src/Main.idl":15-20 prim add(x_1, x_1; k_2)

def idyll:Main/"#entry" (; k_3: ptr) =
  <cocase {
    apply @"twice"(n_4: i64 @"n"; k_5: ptr) =>
      @idyll:App/"src/Main.idl":30-39 idyll:App/double(n_4; k_5)
  } | μ̃ f_6: ptr.
    <f_6 | apply(idyll:App/total; μ̃ v_7: i64.
      prim eq(v_7, 6; μ̃ b_8: bool.
        prim if(b_8; μ̃ u_9: unit.
          error "wrong", μ̃ u_10: unit.
          <unit | k_3>)))>>
"##,
    // a position in a file no `source` declares
    r##"cut 0
entry idyll:Main/"#entry"
answer none

def idyll:Main/"#entry" (; k_3: ptr) =
  @idyll:App/"src/Main.idl":30-39 <1 | k_3>
"##,
    // not Cut
    "cut 0\nentry idyll:Main/\"#entry\"\nanswer none\n\ndef idyll:Main/\"#entry\" (; k_3: ptr) =\n  <1 | k_3\n",
    "cut 0\nfoo\n",
    "cut 0\ndef idyll:Main/f (x: i64; k: ptr) = <x | k> ~\n",
    // literals of every kind, exports, roles, natives, an effect row and
    // variables, and arrays and tuples
    r##"cut 0
entry idyll:Main/"#entry"
answer str
export "c_add" = idyll:Main/add -> i64

data idyll:Main/"T'" { "K'"(i64); L }

roles {
  list-cons = idyll:Main/"T'"."K'"
}

native {
  idyll:Prelude/Console.writeOutput = Console.writeOutput
}

effect idyll:Prelude/Console { @many writeOutput(str) -> unit }

def idyll:Main/add (a_1: i64, b_2: i64; k_3: ptr) ! {idyll:Prelude/Console | e} =
  prim add(a_1, b_2; k_3)

def idyll:Main/g <'a_5 = d_4; e: Effect, m: ManyEffect> (d_4: desc, x_6: 'a_5; k_7: ptr) ! {| e, m} =
  <#tuple(x_6, -3, 1.5e3, -inf, inf, NaN, '\u{1f600}', "a\"b\\c\n\t\r", [1, 2], idyll:Main/"T'"."K'"(9223372036854775807), idyll:Main/"T'".L) | μ̃ t_8: ptr.
    <t_8 | case {
      #tuple(a_9: i64, b_10: i64) =>
        <a_9 | k_7>
    }>>

def idyll:Main/"#entry" (; k_11: ptr) =
  idyll:Main/g(desc(u8), 3; μ̃ r_12: u8.
    <"done" | k_11>)
"##,
    // a word in an `any` field of a copy, not of the def as written
    r##"cut 0
entry idyll:Main/"#entry"
answer none

data idyll:Main/B { Box(any) }

def idyll:Main/wrap <'a_2 = d_1> (d_1: desc, x_3: 'a_2; k_4: ptr) =
  <idyll:Main/B.Box(x_3) | k_4>

def idyll:Main/loop <'a_6 = d_5> (d_5: desc, x_7: 'a_6; k_8: ptr) =
  idyll:Main/loop(d_5, x_7; k_8)

def idyll:Main/"#entry" (; k_9: ptr) =
  idyll:Main/wrap(desc(str), "s"; μ̃ b_10: ptr.
    idyll:Main/loop(desc(i64), 3; k_9))
"##,
];
/// `idyllic-cut`'s own tests' Cut (`idyllic-cut/tests/check.rs`), each
/// wrong in a way one check finds.
fn check_tests_cut() -> Vec<String> {
    let head = "cut 0\nentry idyll:Main/\"#entry\"\nanswer none\n\n";
    let boxed = "data idyll:Prelude/\"#Box\" <'a0> { Box('a0) }\n\n";
    let given = |d: &str, v: &str| {
        format!("{head}def idyll:Main/id <'a_2 = d_1> (d_1: desc, x_3: 'a_2; k_4: ptr) ! {{}} =\n  <x_3 | k_4>\n\ndef idyll:Main/\"#entry\" (; k_5: ptr) =\n  idyll:Main/id(desc({d}), {v}; k_5)\n")
    };
    let mut out = vec![given("i64", "3"), given("str", "\"s\""), given("str", "3"), given("any", "3")];
    out.push(format!(
        "{head}{boxed}def idyll:Main/f.go (b_1: bool, x_2: str; k_3: ptr) ! {{}} =\n  <x_2 | k_3>\n\n\
def idyll:Main/f (b_4: bool, x_5: any; k_6: ptr) ! {{}} =\n  prim if(b_4; μ̃ u_7: unit.\n    idyll:Main/f.go(b_4, x_5; k_6), μ̃ u_8: unit.\n    <x_5 | μ̃ b_9: ptr.\n      <b_9 | case {{\n        idyll:Prelude/\"#Box\".Box(v_10: i64) =>\n          idyll:Main/f.go(b_4, v_10; k_6)\n      }}>>)\n\n\
def idyll:Main/\"#entry\" (; k_11: ptr) =\n  idyll:Main/f(true, idyll:Prelude/\"#Box\".Box(5); k_11)\n"
    ));
    out.push(format!(
        "{head}{boxed}effect idyll:Main/E {{ e1(desc, any) -> any }}\n\n\
def idyll:Main/\"#generic1\" <'f_2 = d_1> (d_1: desc, x_3: 'f_2, r_4: ptr; k_5: ptr) ! {{}} =\n  <r_4 | resume(x_3; k_5)>\n\n\
def idyll:Main/\"#entry\" (; k_11: ptr) =\n  <μ b_16.\n    handle {{\n      idyll:Main/E.e1(d_6: desc, x_7: any; r_8: ptr, k_9: ptr) =>\n        idyll:Main/\"#generic1\"(d_6, x_7, r_8; k_9);\n      return(x_10: i64; k_12: ptr) =>\n        <x_10 | k_12>\n    }} in μ b_13.\n      perform idyll:Main/E.e1(desc(i64), idyll:Prelude/\"#Box\".Box(3); μ̃ b_14: ptr.\n        <b_14 | case {{\n          idyll:Prelude/\"#Box\".Box(v_15: i64) =>\n            <v_15 | b_13>\n        }}>)\n    ; b_16 | μ̃ v_17: i64.\n    <v_17 | k_11>>\n"
    ));
    out.push(format!(
        "{head}{boxed}effect idyll:Main/E {{ wi(ptr) -> i64 }}\n\n\
def idyll:Main/p (f_1: ptr; k_2: ptr) ! {{idyll:Main/E}} =\n  <cocase {{\n    apply(v_3: any; k_4: ptr) =>\n      <v_3 | μ̃ b_5: ptr.\n        <b_5 | case {{\n          idyll:Prelude/\"#Box\".Box(v_6: i64) =>\n            <f_1 | apply(v_6; k_4)>\n        }}>>\n  }} | μ̃ g_7: ptr.\n    perform idyll:Main/E.wi(g_7; k_2)>\n\n\
def idyll:Main/\"#entry\" (; k_8: ptr) =\n  handle {{\n    idyll:Main/E.wi(g_9: ptr; r_10: ptr, k_11: ptr) =>\n      <g_9 | apply(4; μ̃ v_12: i64.\n        <r_10 | resume(v_12; k_11)>)>;\n    return(r_13: i64; k_14: ptr) =>\n      <r_13 | k_14>\n  }} in μ b_15.\n    <cocase {{\n      apply(n_16: i64; k_17: ptr) =>\n        prim add(n_16, 1; k_17)\n    }} | μ̃ f_18: ptr.\n      idyll:Main/p(f_18; b_15)>\n  ; k_8\n"
    ));
    out.push(format!(
        "{head}{boxed}effect idyll:Main/E {{ wi(ptr) -> i64 }}\n\n\
def idyll:Main/p (; k_2: ptr) ! {{idyll:Main/E}} =\n  <cocase {{\n    apply(v_3: bool; k_4: ptr) =>\n      <idyll:Prelude/\"#Box\".Box(4) | k_4>\n  }} | μ̃ g_7: ptr.\n    perform idyll:Main/E.wi(g_7; k_2)>\n\n\
def idyll:Main/\"#entry\" (; k_8: ptr) =\n  handle {{\n    idyll:Main/E.wi(g_9: ptr; r_10: ptr, k_11: ptr) =>\n      <g_9 | apply(false; μ̃ v_12: i64.\n        <r_10 | resume(v_12; k_11)>)>;\n    return(r_13: i64; k_14: ptr) =>\n      <r_13 | k_14>\n  }} in μ b_15.\n    idyll:Main/p(; b_15)\n  ; k_8\n"
    ));
    out.push(format!(
        "{head}{boxed}effect idyll:Main/G {{ gi(any) -> any }}\n\n\
def idyll:Main/\"#entry\" (; k_8: ptr) =\n  handle {{\n    idyll:Main/G.gi(x_9: any; r_10: ptr, k_11: ptr) =>\n      <r_10 | μ̃ j_12: ptr.\n        <x_9 | case {{\n          idyll:Prelude/\"#Box\".Box(v_13: i64) =>\n            <j_12 | apply(v_13; k_11)>\n        }}>>;\n    return(r_14: i64; k_15: ptr) =>\n      <r_14 | k_15>\n  }} in μ b_16.\n    perform idyll:Main/G.gi(idyll:Prelude/\"#Box\".Box(3); μ̃ b_17: ptr.\n      <b_17 | case {{\n        idyll:Prelude/\"#Box\".Box(v_18: i64) =>\n          <v_18 | b_16>\n      }}>)\n  ; k_8\n"
    ));
    out.push(format!(
        "{head}{boxed}effect idyll:Main/G {{ gi(any) -> any }}\n\n\
def idyll:Main/give (f_1: ptr; k_2: ptr) =\n  <f_1 | apply(3; k_2)>\n\n\
def idyll:Main/\"#entry\" (; k_8: ptr) =\n  handle {{\n    idyll:Main/G.gi(x_9: any; r_10: ptr, k_11: ptr) =>\n      <cocase {{\n        apply(n_12: i64; k_13: ptr) =>\n          prim add(n_12, 1; k_13)\n      }} | μ̃ f_14: ptr.\n        idyll:Main/give(f_14; μ̃ n_15: i64.\n          idyll:Main/give(r_10; k_11))>;\n    return(r_16: i64; k_17: ptr) =>\n      <r_16 | k_17>\n  }} in μ b_18.\n    perform idyll:Main/G.gi(idyll:Prelude/\"#Box\".Box(3); μ̃ b_19: ptr.\n      <b_19 | case {{\n        idyll:Prelude/\"#Box\".Box(v_20: i64) =>\n          <v_20 | b_18>\n      }}>)\n  ; k_8\n"
    ));
    out.push(format!(
        "{head}data idyll:Main/M {{ N; J(ptr) }}\n\n\
def idyll:Main/f (m_1: ptr; k_2: ptr) =\n  <m_1 | case {{\n    idyll:Main/M.N =>\n      <0 | k_2>;\n    idyll:Main/M.J(g_3: ptr) =>\n      <g_3 | apply(1; k_2)>\n  }}>\n\n\
def idyll:Main/h (m_4: ptr; k_5: ptr) =\n  <m_4 | case {{\n    idyll:Main/M.N =>\n      <0 | k_5>;\n    idyll:Main/M.J(g_6: ptr) =>\n      <g_6 | apply(\"ab\"; k_5)>\n  }}>\n\n\
def idyll:Main/\"#entry\" (; k_7: ptr) =\n  idyll:Main/f(idyll:Main/M.N; μ̃ n_8: i64.\n    idyll:Main/h(idyll:Main/M.J(cocase {{\n      apply(s_9: str; k_10: ptr) =>\n        prim stringByteLength(s_9; k_10)\n    }}); k_7))\n"
    ));
    out.push(format!(
        "{head}def idyll:Main/f <'a_2 = d_1> (d_1: desc, n_3: 'a_2; k_4: ptr) =\n  prim stringByteLength(n_3; k_4)\n\ndef idyll:Main/\"#entry\" (; k_5: ptr) =\n  idyll:Main/f(desc(str), \"ab\"; k_5)\n"
    ));
    out.push(format!(
        "{head}def idyll:Main/f (s_1: str; k_2: ptr) =\n  prim stringByteLength(s_1; k_2)\n\ndef idyll:Main/\"#entry\" (; k_3: ptr) =\n  idyll:Main/f(3; k_3)\n"
    ));
    let throwing = |throw: &str| {
        format!(
            "{head}data idyll:Main/Rep {{ RI; RS }}\n\neffect idyll:Main/Exn {{ throw(any) -> i64 }}\n\n\
def idyll:Prelude/\"#any\".str (x_20: str; k_21: ptr) ! {{}} =\n  prim eq(0, 1; μ̃ b_22: bool.\n    prim if(b_22; μ̃ u_23: unit.\n      <x_20 | k_21>, μ̃ u_24: unit.\n      idyll:Prelude/\"#any\".str(x_20; k_21)))\n\n\
def idyll:Main/throws (s_30: str; k_31: ptr) =\n  {throw}\n\n\
def idyll:Main/f <'a_2 = d_1> (d_1: desc, r_3: ptr, x_4: 'a_2; k_5: ptr) =\n  <r_3 | case {{\n    idyll:Main/Rep.RI =>\n      <x_4 | k_5>;\n    idyll:Main/Rep.RS =>\n      <x_4 | μ̃ v_6: str.\n        idyll:Main/throws(v_6; k_5)>\n  }}>\n\n\
def idyll:Main/\"#entry\" (; k_7: ptr) =\n  handle {{\n    idyll:Main/Exn.throw(e_8: any; r_9: ptr, k_10: ptr) =>\n      <0 | k_10>;\n    return(x_11: i64; k_12: ptr) =>\n      <x_11 | k_12>\n  }} in μ b_13.\n    idyll:Main/f(desc(i64), idyll:Main/Rep.RI, 4; b_13)\n  ; k_7\n"
        )
    };
    out.push(throwing("perform idyll:Main/Exn.throw(s_30; k_31)"));
    out.push(throwing("idyll:Prelude/\"#any\".str(s_30; μ̃ v_32: any.\n    perform idyll:Main/Exn.throw(v_32; k_31))"));
    out
}

/// `text` with one representation written in it made another, each way
/// at its first place and at the one halfway through: Cut that is wrong,
/// as the lowering never makes it, for the checks to find.
fn mutations(text: &str) -> Vec<String> {
    const WAYS: &[(&str, &str)] = &[
        (": i64", ": str"),
        (": ptr", ": i64"),
        (": str", ": f64"),
        (": any", ": i64"),
        (": unit", ": ptr"),
        (": bool", ": any"),
        ("desc(i64)", "desc(str)"),
        ("desc(any)", "desc(i64)"),
        ("(any", "(i64"),
        ("-> i64", "-> str"),
        ("-> any", "-> bool"),
        (": 'a", ": i64"),
    ];
    let mut out: Vec<String> = Vec::new();
    for (from, to) in WAYS {
        let at: Vec<usize> = text.match_indices(from).map(|(i, _)| i).collect();
        let mut places = vec![];
        if let Some(&first) = at.first() {
            places.push(first);
        }
        if at.len() > 2 {
            places.push(at[at.len() / 2]);
        }
        for i in places {
            let made = format!("{}{to}{}", &text[..i], &text[i + from.len()..]);
            if !out.contains(&made) {
                out.push(made);
            }
        }
    }
    out
}

/// Cut for `cutheld`: [`CUT_CORNERS`], `idyllic-cut`'s tests', every
/// program of `cut-corpus/` (what the lowering makes, read back), and each
/// of those made wrong ([`mutations`]).
fn cut_programs() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = CUT_CORNERS.iter().enumerate().map(|(i, t)| (format!("cut-corner-{i:02}"), t.to_string())).collect();
    out.extend(check_tests_cut().into_iter().enumerate().map(|(i, t)| (format!("cut-test-{i:02}"), t)));
    let mut files = Vec::new();
    for dir in ["pure", "world", "handlers"] {
        let Ok(entries) = std::fs::read_dir(repo().join("cut-corpus").join(dir)) else { continue };
        for e in entries.flatten() {
            if e.path().extension().is_some_and(|x| x == "cut") {
                files.push(e.path());
            }
        }
    }
    files.sort();
    for f in files {
        let name = format!("cut-corpus-{}", f.file_stem().unwrap_or_default().to_string_lossy());
        let text = std::fs::read_to_string(&f).expect("a file of Cut").replace("\r\n", "\n");
        for (j, m) in mutations(&text).into_iter().enumerate() {
            out.push((format!("{name}-wrong-{j:02}"), m));
        }
        out.push((name, text));
    }
    out
}

/// What the checks of Cut find of Cut written out (`harness::cut_held`):
/// IdyllBoot/ reads it back (`CutRead.idl`, `parse.rs`) and checks it. Each
/// check finds something in some of them, `certain` among them, and every
/// one of [`CUT_CORNERS`] has something found in it, or is no Cut.
#[test]
fn boot_holds_cut_written_out_as_this_compiler_does() {
    let programs = cut_programs();
    // (what is found here, so that it is known the comparison is of
    // something)
    let found: Vec<String> = programs.iter().map(|(_, t)| cut_held(t)).collect();
    let finds = |check: &str| found.iter().filter(|d| d.lines().any(|l| l.starts_with(check) && !l.ends_with(": 0"))).count();
    let (check, certain, copies) = (finds("check: "), finds("certain: "), finds("copies: "));
    let flow = found.iter().filter(|d| d.contains("a function is given") || d.contains("what a function gives") || d.contains("a resumption is given")).count();
    let unread = found.iter().filter(|d| *d == "(not read)").count();
    eprintln!("cutheld: {} programs; `check` finds something in {check}, where functions go in {flow}, `certain` in {certain}, `copies` in {copies}; {unread} are no Cut", programs.len());
    assert!(certain > 50 && check > 50 && copies > 0 && flow > 0, "too little is found to compare");
    let quiet: Vec<usize> = (0..CUT_CORNERS.len()).filter(|i| found[*i].lines().all(|l| l.starts_with("  ") || l.ends_with(": 0"))).collect();
    assert!(quiet.is_empty(), "nothing is found of the corners {quiet:?}");
    agree_on(boot(), &["cutheld"], &[], &programs, cut_held, |d| d.to_string());
}

#[test]
#[ignore]
fn lowering_stats() {
    let dir = std::path::PathBuf::from(std::env::var("STATS_DIR").unwrap_or("/tmp/lowstats".into()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut counts: std::collections::BTreeMap<String, usize> = Default::default();
    for (name, text) in std_files() {
        std::fs::write(dir.join(name), text).unwrap();
    }
    std::fs::write(dir.join("_cfg_key"), cfg_key()).unwrap();
    let only = std::env::var("STATS_ONLY").ok();
    for (name, src) in programs() {
        if only.as_ref().is_some_and(|o| !name.starts_with(o.as_str())) {
            continue;
        }
        std::fs::write(dir.join(format!("{name}.idl")), &src).unwrap();
        let t = std::time::Instant::now();
        let core = linked_core(&src);
        let cut = lowered(&src);
        let kind = cut.lines().next().unwrap_or("").to_string();
        let kind = if kind.starts_with('(') { kind } else { "cut".to_string() };
        *counts.entry(kind).or_default() += 1;
        std::fs::write(dir.join(format!("{name}.core")), &core).unwrap();
        std::fs::write(dir.join(format!("{name}.cut")), &cut).unwrap();
        let ms = t.elapsed().as_millis();
        if ms > 2000 {
            eprintln!("slow: {name} {ms}ms");
        }
    }
    eprintln!("{counts:?}");
}

// --- the driver's package model -------------------------------------------------

/// The packages the driver's cases are about (`driver::tree`), written
/// afresh under a directory of the test's own and taken away after it,
/// and the repository's.
struct DriverTree {
    dir: PathBuf,
    repo: Vec<PathBuf>,
    keep: bool,
}

impl DriverTree {
    fn new(who: &str) -> DriverTree {
        let dir = std::env::temp_dir().join(format!("idyll-boot-driver-{who}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a scratch directory");
        let dir = dir.canonicalize().expect("the scratch directory");
        driver::tree(&dir);
        DriverTree { dir, repo: driver::repo_packages(&repo()), keep: false }
    }
}

impl Drop for DriverTree {
    fn drop(&mut self) {
        if !self.keep {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

/// A dump without what ends it (IdyllBoot/ writes a lockfile's last line break,
/// and the line after it, as its own), its line breaks as the harness
/// reads IdyllBoot/'s (`\r\n` as `\n`: a manifest with them, a member added).
fn trimmed(d: &str) -> String {
    d.replace("\r\n", "\n").trim_end().to_string()
}

/// `Idyll.toml` read as the driver reads it (`Manifest::load`): every
/// package of the driver's tests, every directory beside them (with no
/// manifest, by another name, one that cannot be read), the corners of
/// what the reader takes and passes over (`driver::MANIFEST_CORNERS`), and
/// every manifest of the repository.
#[test]
fn boot_reads_manifests_as_the_driver_does() {
    let t = DriverTree::new("manifest");
    agree_on(boot(), &["manifest"], &[], &driver::manifest_cases(&t.dir, &t.repo), driver::manifest_case, trimmed);
}

/// Versions and requirements (`semver.rs`): what is one, how they compare,
/// what a requirement takes and how two meet.
#[test]
fn boot_reads_versions_as_the_driver_does() {
    agree_on(boot(), &["semver"], &[], &driver::text_cases("semver", driver::SEMVER_CORNERS), driver::semver_case, trimmed);
}

/// `Idyll.lock` read, its entries inserted, and written again (`lock.rs`).
#[test]
fn boot_reads_lockfiles_as_the_driver_does() {
    agree_on(boot(), &["lock"], &[], &driver::text_cases("lock", driver::LOCK_CORNERS), driver::lock_case, trimmed);
}

/// Workspaces (`workspace.rs`): found from every directory of the tree,
/// loaded, what a command selects there, and a member added to every
/// manifest's text.
#[test]
fn boot_finds_workspaces_as_the_driver_does() {
    let t = DriverTree::new("workspace");
    agree_on(boot(), &["workspace"], &[], &driver::workspace_cases(&t.dir, &t.repo), driver::workspace_case, trimmed);
}

/// The package graph of a build (`PackageGraph`, `discover_with`), and
/// which features each package is built with (`configure`): every package
/// of the tree and of the repository, lone files, and builds asked for
/// several packages, features and flags. A build that reaches a git
/// dependency is fetched, which IdyllBoot/ does not do yet: those are counted,
/// `(unsupported ..)`.
#[test]
fn boot_resolves_packages_as_the_driver_does() {
    let t = DriverTree::new("resolve");
    agree_on(boot(), &["resolve"], &[], &driver::resolve_cases(&t.dir, &t.repo), driver::resolve_case, trimmed);
}

/// What a build compiles to, held to the driver's (`pipeline::build`, then
/// `lower_compiled` as `idyll build --emit cut` lowers it): the Cut of the
/// program the root package is, byte for byte, or what stopped it, for a
/// build of every package of the driver's tests' tree, every example of
/// the repository and every benchmark. Std is compiled once, with the
/// platform alone, every package after it against what its dependencies
/// compiled to, a package of several parts a part at a time. What IdyllBoot/
/// does not do yet (a git dependency, a macro or derive written in Idyll,
/// `@export`) is counted, `(unsupported ..)`.
#[test]
fn boot_builds_as_the_driver_does() {
    let t = DriverTree::new("cut");
    let cases = driver::cut_cases(&t.dir, &repo());
    agree_on(boot(), &["cut"], &[], &cases, driver::cut_case, trimmed);
}

/// What each package of a build expands its macros to (docs/MACROS.md),
/// held to the compiler's (`idyllic::macros::expanded`, by way of
/// `idyll::pipeline::expansions`): the files the macros wrote, each where it
/// starts and what it says; what the expansion said, each error and warning
/// with its labels, where they are, and its help (of a macro's program that
/// did not check, only that it could not be run: IdyllBoot/'s checker says
/// no more than that it found an error); and each module's tokens,
/// expanded, each where the compiler puts it. For a build of each package
/// of the tree's `macros/` (`driver::expand_cases`): `tests/macros.rs`'s
/// programs, and corners, those that run out of steps, nest too deep, write
/// more than a package may, write what is not Idyll or call a macro of
/// their own among them.
#[test]
fn boot_expands_macros_as_this_compiler_does() {
    let t = DriverTree::new("expand");
    agree_on(boot(), &["expand"], &[], &driver::expand_cases(&t.dir), expand_case, trimmed);
}

/// What `expand` writes of a case (see [`boot_expands_macros_as_this_compiler_does`]):
/// a line `package NAME` for each package of the build that has macros, in
/// the order they are compiled, and what its expansion came to; or what
/// stopped the build.
fn expand_case(text: &str) -> String {
    let (entry, config) = driver::build_config(text);
    let opts = idyllic::pipeline::Options { debug: false, style: idyllic_diagnostics::OutputStyle::PLAIN, live: false };
    let built = match idyll::pipeline::expansions(&entry, config, &opts) {
        Ok(b) => b,
        Err(d) => return format!("(stopped) {}", d.msg),
    };
    let mut out = Vec::new();
    for (name, expanded) in built {
        let Some(e) = expanded else { continue };
        out.push(format!("package {name}"));
        for (file, base, text) in &e.files {
            out.push(format!("file {} {base} {}", plain_quoted(file), plain_quoted(text)));
        }
        for d in &e.diagnostics {
            // (what the checker said of a macro's program that did not check)
            let message = match d.message.find("! could not be run: ") {
                Some(k) => d.message[..k + "! could not be run".len()].to_string(),
                None => d.message.clone(),
            };
            let mut line = format!("{} {}", if d.is_error() { "error" } else { "warning" }, plain_quoted(&message));
            for l in &d.labels {
                line.push_str(&format!(" @{}-{} {}", l.span.start, l.span.end, plain_quoted(&l.message)));
            }
            if !d.message.contains("! could not be run: ") {
                for h in &d.help {
                    line.push_str(&format!(" help {}", plain_quoted(h)));
                }
            }
            out.push(line);
        }
        for (k, tokens) in e.modules.iter().enumerate() {
            let shown: Vec<String> = tokens.iter().map(|t| format!("{}-{}:{}", t.span.start, t.span.end, kind_name(&t.node))).collect();
            out.push(format!("module {k} {}", shown.join(" ")));
        }
    }
    out.join("\n")
}

/// A program that calls Lingua's `syntax!` (`tests/lingua/TinySyntax/`: a
/// calculator's grammar, with a lexer Scythe wrote, and a `main` that draws
/// the tree of a parse), built with Lingua and the packages it depends on
/// from `IdyllBoot/vendor/` (IdyllBoot/vendor/README.md), path dependencies
/// all: what its macros expand to, its Cut, and what it prints run on
/// Glade, each held to the driver's. Lingua's runtime and all it depends
/// on are compiled by each side, each time. (The program's modules are
/// kept as text, as the corpus is: `idyll-driver/tests/tree.rs` holds every
/// `.idl` file of the repository to be read with no error, and the parser
/// alone cannot read a macro's call.)
#[test]
fn boot_builds_with_lingua_as_the_driver_does() {
    let t = DriverTree::new("lingua");
    let at = t.dir.join("lingua/TinySyntax");
    let vendor = repo().join("IdyllBoot/vendor");
    driver::write(
        &at.join("Idyll.toml"),
        &format!(
            "[package]\nname = \"TinySyntax\"\nversion = \"0.1.0\"\n\n[dependencies]\nLingua = {{ path = \"{}\" }}\nScythe = {{ path = \"{}\" }}\n",
            vendor.join("Lingua").display(),
            vendor.join("Scythe").display()
        ),
    );
    driver::write(&at.join("src/Main.idl"), include_str!("lingua/TinySyntax/Main.txt"));
    driver::write(&at.join("src/Tokens.idl"), include_str!("lingua/TinySyntax/Tokens.txt"));
    let cases = vec![("lingua-TinySyntax".to_string(), format!("entry {}\n", at.display()))];
    agree_on(boot(), &["expand"], &[], &cases, expand_case, trimmed);
    agree_on(boot(), &["cut"], &[], &cases, driver::cut_case, trimmed);
    agree_on(boot(), &["runcase"], &[], &cases, |text| driver::run_case(text, &[]), |d| trimmed(d).trim_start_matches('\n').to_string());
}

/// What the derives written in Idyll of a build write and say, held to
/// this compiler's (docs/ELAB.md): a build of each package of the tree's
/// `derives/` (`driver::derive_cases`): `tests/derives.rs`'s programs, and
/// corners, those whose derive gives up, writes what is not Idyll or an
/// expression, is not in scope or is no derive among them. (One that runs out
/// of steps is [`boot_stops_a_derive_that_never_ends_as_this_compiler_does`]'s.)
#[test]
fn boot_derives_as_this_compiler_does() {
    let t = DriverTree::new("derive");
    agree_on(boot(), &["derive"], &[], &driver::derive_cases(&t.dir), derive_case, trimmed);
}

/// A derive that never ends is stopped, and said to have run away, as this
/// compiler's is. `IdyllBoot/` takes half an hour over the steps a derive may
/// take, so this is run at night (`.github/workflows/properties.yml`).
#[test]
#[ignore = "takes half an hour: run at night"]
fn boot_stops_a_derive_that_never_ends_as_this_compiler_does() {
    let t = DriverTree::new("derive-spin");
    agree_on(boot(), &["derive"], &[], &driver::derive_that_never_ends(&t.dir), derive_case, trimmed);
}

/// As many steps as this compiler gives a derive, `IdyllBoot/` does.
#[test]
fn boot_gives_a_derive_as_many_steps_as_this_compiler_does() {
    let source = std::fs::read_to_string(repo().join("IdyllBoot/src/Derives.idl")).expect("IdyllBoot/'s derives");
    let given = source.lines().find_map(|l| l.strip_prefix("deriveFuel = "));
    assert_eq!(given, Some(idyllic::derive::FUEL.to_string().as_str()));
}

/// What `derive` writes of a case (see [`boot_derives_as_this_compiler_does`]):
/// a line `package NAME` for each package of the build that has derives
/// written in Idyll, in the order they are compiled, then each file its
/// derives wrote and what they said; or what stopped the build.
fn derive_case(text: &str) -> String {
    let (entry, config) = driver::build_config(text);
    let opts = idyllic::pipeline::Options { debug: false, style: idyllic_diagnostics::OutputStyle::PLAIN, live: false };
    let built = match idyll::pipeline::derivations(&entry, config, &opts) {
        Ok(b) => b,
        Err(d) => return format!("(stopped) {}", d.msg),
    };
    let mut out = Vec::new();
    for (name, derived) in built {
        let Some(d) = derived else { continue };
        out.push(format!("package {name}"));
        for (file, base, text) in &d.files {
            out.push(format!("file {} {base} {}", plain_quoted(file), plain_quoted(text)));
        }
        for d in &d.diagnostics {
            // (of a derive's program that did not check, only that it could
            // not be run: what IdyllBoot/'s checker says is not this one's)
            let cut = d.message.find(") could not run ").and_then(|k| d.message[k..].find(": ").map(|j| k + j));
            let message = cut.map_or(d.message.clone(), |k| d.message[..k].to_string());
            let mut line = format!("{} {}", if d.is_error() { "error" } else { "warning" }, plain_quoted(&message));
            for l in &d.labels {
                line.push_str(&format!(" @{}-{} {}", l.span.start, l.span.end, plain_quoted(&l.message)));
            }
            if cut.is_none() {
                for h in &d.help {
                    line.push_str(&format!(" help {}", plain_quoted(h)));
                }
            }
            out.push(line);
        }
    }
    out.join("\n")
}

/// What a build does when it is run on Glade, held to what `idyll run`
/// shows (the Cut lowered marked, run by Glade, its answer and its exit
/// told from what it printed): what it printed, its answer, its status, for
/// every example of the repository and every benchmark but `bytes`, which
/// runs for minutes on Glade; and [`CODATA_RUNS`] and [`RUN_CORNERS`], which
/// none of them has.
#[test]
fn boot_runs_as_the_driver_does() {
    let t = DriverTree::new("run");
    let mut cases = driver::tree_run_cases(&t.dir);
    cases.extend(driver::repo_cases(&t.dir, &repo()).into_iter().filter(|(name, _)| !name.contains("bench-bytes")));
    for (kind, runs) in [("codata", CODATA_RUNS), ("corner", RUN_CORNERS)] {
        let dir = t.dir.join("repo").join(kind);
        std::fs::create_dir_all(&dir).unwrap();
        for (i, src) in runs.iter().enumerate() {
            let file = dir.join(format!("Run{i:02}.idl"));
            std::fs::write(&file, src).unwrap();
            cases.push((format!("run-{kind}-{i:02}"), format!("entry {}\n", file.display())));
        }
    }
    // (what the harness reads of IdyllBoot/'s dump starts at its first line that
    // says something: a program that prints a line break first is read so)
    agree_on(boot(), &["runcase"], &[], &cases, |text| driver::run_case(text, &[]), |d| trimmed(d).trim_start_matches('\n').to_string());
}

/// Codata run on Glade (`tests/codata.rs`'s programs that it runs): the
/// tree walked by its visitors, streams by copatterns, a destructor as a
/// function, and what a destructor's type says may not end.
const CODATA_RUNS: &[&str] = &[
    concat!(codata_tree!(), "main : () -> () ! Console\nmain u = let x = println (tree.Walk summing) in writeLine (tree.Walk showing)\n"),
    concat!(
        codata_stream!(),
        "@terminating\nnats : Int -> Stream Int\n(nats n).Head = n\n(nats n).Tail = nats (n + 1)\n\n@terminating\nones : Stream Int\nones = cocase\n  Head -> 1\n  Tail -> ones\n\ndata N = Z | S N\n\ntakeS : N -> Stream a -> List a\ntakeS N.Z s = Nil\ntakeS (N.S k) s = s.Head :: takeS k s.Tail\n\n(takeS (N.S (N.S (N.S (N.S N.Z)))) (nats 3), takeS (N.S (N.S N.Z)) ones)\n"
    ),
    "codata Lazy (a : Type) where\n  Head : Lazy a -> a\n  Tail : Lazy a -> Lazy a ! Div\n\nfrom : Int -> Lazy Int\nfrom n = cocase\n  Head -> n\n  Tail -> from (n + 1)\n\nones : Lazy Int\nones.Head = 1\nones.Tail = ones\n\n((from 5).Tail.Tail.Head + ones.Tail.Head)\n",
    concat!(
        codata_stream!(),
        "codata Job where\n  Run : Job -> Int ! Div\n\napp : (a -> b) -> a -> b\napp f x = f x\n\n@terminating\nnats : Int -> Stream Int\n(nats n).Head = n\n(nats n).Tail = nats (n + 1)\n\nslow : Job\nslow = cocase\n  Run -> 3\n\nlocal : Int -> Int\nlocal k = s.Tail.Head + s.Head\n  where\n    s : Stream Int\n    s.Head = k\n    s.Tail = nats 10\n\nrun : () -> Int ! Div\nrun u = app Stream.Head (nats 4) + slow.Run + local 7\n\nrun ()\n"
    ),
];

/// What was lowered wrong once, and so answered wrong or stopped Glade:
/// lowered, evaluated and held as Cut with [`LOWER_CORNERS`], and run on
/// Glade. A function defined in what a value is piped to, `x |> (let { m =
/// n; g .. = .. m .. } in g)`, which is called as a copy defined under the
/// `let` the pipe is made (`lower/pipes.rs`'s `under`), in another such and
/// with a type that names what it is defined under; and a case whose
/// alternatives are of a type that only says what it is in each
/// (`typer.rs`'s `ty` of a `Core::Case`), the alternative that is no function
/// first and last, under a pair and a local definition.
const RUN_CORNERS: &[&str] = &[
    "f : Int -> Int\nf n = (if n == 5 then 3 else 1) |> (let { m = n; g : Int -> Int -> Int; g x 7 = x; g x y = m } in g 0)\n\n(f 5, f 2)\n",
    "f : Int -> Int\nf n = (if n == 5 then 3 else 1) |> (let { (p, q) = (0, n); g : Int -> Int; g _ | p == 8 = 9 | True = q } in \\_ -> g 0)\n\nf 2\n",
    "f : Bool -> Int -> Int\nf b n = (if n == 5 then 3 else 1) |> (let { c = b; g : Int -> Int -> Int; g x 7 = x; g x y = if c then x else y } in g 0)\n\n(f True 5, f False 5)\n",
    "f : Int -> Int\nf n = (if n == 5 then 3 else 1) |> (let { m = n; g : Int -> Int -> Int; g a 0 = m; g a k = a * 10 + m } in (if m == 5 then 2 else 1) |> (let { q = m + 1; h : Int -> Int -> Int -> Int; h a 0 z = q + z; h a k z = q * 100 + g a z } in h 6))\n\n(f 5, f 1)\n",
    "f : Int -> Int\nf n = (if n == 5 then 3 else 1) |> (let { m = n * 100; g : Int -> Int -> Int; g a 0 = a; g a k = (if k > 2 then 1 else 0) |> (let { p = m + a; go : Int -> Int -> Int; go b 9 = b; go b j = b + p + m + j } in go k) } in g 7)\n\n(f 5, f 1)\n",
    "f : Int -> String\nf n = (if n == 5 then 3 else 1) |> (let { m = n; h : {b : Type} -> b -> b -> Int -> b; h x z k = let { go : b -> Int -> b; go y 9 = y; go y j = if j == m then x else z } in go z k } in h \"a\" \"b\")\n\nf 1 ++ f 5\n",
    "data Tag = T0 | T1\nuse Tag.*\n\nOf : Tag -> Type\nOf T0 = Int\nOf T1 = Int -> Int\n\nf : (t : Tag) -> Of t -> Int\nf t x = ((case t of { T0 -> \\_ -> x; T1 -> x }) : Int -> Int) 0\n\n(f T1 (\\n -> n + 6), f T0 5)\n",
    "data Tag = T0 | T1\nuse Tag.*\n\nOf : Tag -> Type\nOf T0 = Int\nOf T1 = Int -> Int\n\nf : (t : Tag) -> Of t -> Int\nf t x = ((case t of { T1 -> x; T0 -> \\_ -> x }) : Int -> Int) 0\n\n(f T1 (\\n -> n + 6), f T0 5)\n",
    "data Tag = T0 | T1\nuse Tag.*\n\nOf : Tag -> Type\nOf T0 = Int\nOf T1 = Int -> Int\n\nf : (t : Tag) -> Of t -> Int\nf t x = let (a, _) = ((case t of { T0 -> (x, 1); T1 -> (x 0, 1) }) : (Int, Int)) in a\n\n(f T1 (\\n -> n + 6), f T0 5)\n",
    "data Tag = T0 | T1\nuse Tag.*\n\nOf : Tag -> Type\nOf T0 = Int\nOf T1 = Int -> Int\n\nf : (t : Tag) -> Of t -> Int\nf t x = let { g : Int -> Int; g = case t of { T0 -> \\_ -> x; T1 -> x } } in g 0\n\n(f T1 (\\n -> n + 6), f T0 5)\n",    // natural numbers held as numbers (`lower/nats.rs`, `tests/counted.rs`):
    // 2^100, the notebook's loop to fib 90 (matching the successor, where
    // the notebook's tests it against zero, which IdyllBoot/ does not see
    // ends yet: D-7.9), and a thousand million through Std's functions that
    // need not count
    "use Std.Num.Nat as N\n\npow : Nat -> Nat -> Nat\npow b Nat.Z = 1\npow b (Nat.S e) = N.times b (pow b e)\n\nbig : Nat\nbig = pow 2 100\n\n(big, N.minus big 1, N.compare big (N.plus big 1), N.equal big big, N.toInt big)\n",
    "fib : Nat -> Nat\nfib = loop 0 1\n  where\n    loop : Nat -> Nat -> Nat -> Nat\n    loop a b Nat.Z = a\n    loop a b (Nat.S i) = loop b (a + b) i\n\nfib 90\n",
    "use Std.Num.Nat as N\n\nn : Nat\nn = N.times 1000 1000000\n\n(N.plus n 1, N.minus n 1, N.lessThan n (N.plus n 1), N.compare (N.double n) n, N.max n 7, N.min n 7, N.toInt n)\n",
];

/// The driver's cases and what the driver makes of each, written to
/// `$DRIVER_DIR/<pass>/` (`NAME.idl`, the case, and `NAME.want`), to run
/// IdyllBoot/ on by hand: `IdyllBoot <pass> *.idl`.
#[test]
#[ignore]
fn driver_cases_written() {
    let mut t = DriverTree::new("written");
    t.keep = true;
    let (dir, repo) = (&t.dir, &t.repo);
    let out = PathBuf::from(std::env::var("DRIVER_DIR").unwrap_or_else(|_| "/tmp/driver-cases".into()));
    let passes: [(&str, Vec<(String, String)>, fn(&str) -> String); 5] = [
        ("manifest", driver::manifest_cases(dir, repo), driver::manifest_case),
        ("semver", driver::text_cases("semver", driver::SEMVER_CORNERS), driver::semver_case),
        ("lock", driver::text_cases("lock", driver::LOCK_CORNERS), driver::lock_case),
        ("workspace", driver::workspace_cases(dir, repo), driver::workspace_case),
        ("resolve", driver::resolve_cases(dir, repo), driver::resolve_case),
    ];
    for (pass, cases, dump) in passes {
        let at = out.join(pass);
        let _ = std::fs::remove_dir_all(&at);
        std::fs::create_dir_all(&at).unwrap();
        for (name, text) in cases {
            std::fs::write(at.join(format!("{name}.idl")), &text).unwrap();
            std::fs::write(at.join(format!("{name}.want")), trimmed(&dump(&text))).unwrap();
        }
    }
    eprintln!("the tree is at {}", dir.display());
}

// ---- the specification's conformance programs ----

#[path = "support/conformance.rs"]
#[allow(dead_code)]
mod conformance;

/// The specification's conformance programs (`spec/conformance/`, read by
/// `support/conformance.rs`), named for their paths there, and whether each
/// names a divergence (`-- divergence: D-N.k`); none if they are to be
/// compared with nothing (`IDYLL_BOOT_SKIP`).
fn spec_programs() -> (Vec<(String, String)>, Vec<bool>) {
    if std::env::var_os("IDYLL_BOOT_SKIP").is_some() {
        return (Vec::new(), Vec::new());
    }
    conformance::programs()
        .into_iter()
        .map(|p| {
            let name = format!("spec-{}", p.name.trim_end_matches(".idl").replace(['/', '\\', '.'], "-"));
            let diverges = p.header.as_ref().is_ok_and(|h| !h.divergences.is_empty());
            ((name, p.source), diverges)
        })
        .unzip()
}

/// [`agree_on`], over the conformance programs: but one that names a
/// divergence may differ, and is listed as an expected failure, not failed,
/// since what it is known to differ by may be IdyllBoot/'s. (So a
/// conformance program checks, is refused, and runs the same in both
/// compilers, or says why not. One that names a divergence and agrees is
/// not listed: its divergence may be the spec's with both.)
fn spec_agree_on(args: &[&str], extra: &[(&str, &str)], ours: impl Fn(&str) -> String + Sync, canon: impl Fn(&str) -> String + Sync) {
    let (programs, diverging) = spec_programs();
    if programs.is_empty() {
        eprintln!("{}: no conformance programs to compare", args[0]);
        return;
    }
    // this compiler's dumps made while IdyllBoot/ makes its own, on a thread
    // with the stack the compiler runs on
    let (theirs, ours) = std::thread::scope(|s| {
        let here = std::thread::Builder::new()
            .stack_size(256 << 20)
            .spawn_scoped(s, || programs.iter().map(|(_, src)| canon(&ours(src))).collect::<Vec<String>>())
            .expect("a thread starts");
        (dumps_of(boot(), args, extra, &programs), here.join().expect("this compiler's dumps"))
    });
    let theirs = match theirs {
        Ok(d) => d,
        // as `agree_with`: on CI the runtimes are installed
        Err(why) if why.starts_with("no runtime") && std::env::var_os("CI").is_none() => {
            eprintln!("{why}: nothing was compared");
            return;
        }
        Err(why) => panic!("{why}"),
    };
    let (mut differ, mut expected, mut unsupported) = (Vec::new(), Vec::new(), 0);
    for ((((name, _), theirs), ours), diverges) in programs.iter().zip(&theirs).zip(&ours).zip(&diverging) {
        if theirs.starts_with("(unsupported") {
            unsupported += 1;
            continue;
        }
        let theirs = canon(theirs);
        match (*ours == theirs, *diverges) {
            (false, false) => differ.push(format!("{name}: {}", first_difference(ours, &theirs))),
            (false, true) => expected.push(name.as_str()),
            (true, _) => {}
        }
    }
    let listed = if expected.is_empty() { String::new() } else { format!(": {}", expected.join(" ")) };
    eprintln!(
        "{}: {} conformance programs, {unsupported} not handled by IdyllBoot/ yet, {} differ and name a divergence (expected failures){listed}",
        args[0],
        programs.len(),
        expected.len(),
    );
    assert!(differ.is_empty(), "{} of {} conformance programs differ:\n{}", differ.len(), programs.len(), differ.join("\n"));
}

/// Their tokens, laid out and not, and what they parse to.
#[test]
fn boot_reads_the_spec_programs_as_this_compiler_does() {
    for pass in LEXICAL_PASSES {
        let ours = if *pass == "kinds" { kinds } else { tokens };
        spec_agree_on(&[pass], &[], ours, |d| d.to_string());
    }
    spec_agree_on(&["parse", "--cfg", cfg_key()], &[], parsed, |d| d.to_string());
}

/// What they rename to, with Std, and what checking them with Std makes of
/// them: their types, or what is wrong with them.
#[test]
fn boot_checks_the_spec_programs_as_this_compiler_does() {
    let files = std_files();
    spec_agree_on(&["rename", "--cfg", cfg_key(), "--with", "_Std.txt"], &borrowed(&files), |src| renamed(src), renumbered);
    spec_agree_on(&["types", "--cfg", cfg_key(), "--with", "_Std.txt"], &borrowed(&files), |src| typed(src), |d| renumbered_by(d, '?'));
}

/// What they come to on each compiler's reference interpreter, as
/// [`boot_evaluates_as_idyll_eval`] runs a program.
#[test]
fn boot_evaluates_the_spec_programs_as_idyll_eval() {
    let files = std_files();
    spec_agree_on(&["evaluate", "--cfg", cfg_key(), "--with", "_Std.txt"], &borrowed(&files), |src| evaluated(src), |d| d.to_string());
}
