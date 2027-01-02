//! What the type checker says is wrong, drawn as a person sees it: for each
//! kind of error, the smallest programs that have it, one for each way it is
//! said. A new kind does not compile until it has a program here.

use crate::messages::all_said;
use crate::{drawn, in_parallel, quoted, snapshot, OPTIONS};
use idyllic::pipeline::{check_package_with, Deps, Output, PackageSource, TestSelection};
use idyllic_typecheck::TypeErrorKind;
use std::sync::OnceLock;

/// The programs of one kind of error, and the snapshot they are in.
struct Kind {
    name: &'static str,
    theme: &'static str,
    programs: &'static [&'static str],
}

/// Each kind with its programs, by theme, a test and a snapshot for each
/// theme; and the kinds no program has, each with why. The `match` is over
/// every kind there is.
macro_rules! kinds {
    (never { $($never:ident: $why:literal,)+ } $($theme:ident { $($kind:ident: [$($program:literal),+ $(,)?],)+ })+) => {
        const KINDS: &[Kind] = &[$($(Kind { name: stringify!($kind), theme: stringify!($theme), programs: &[$($program),+] },)+)+];
        const THEMES: &[&str] = &[$(stringify!($theme)),+];

        /// Not covered here? Write the smallest program that has the new
        /// kind under its theme in `kinds!`, one for each way it is said;
        /// then `INSTA_UPDATE=always cargo test --release --test said`, and
        /// read what it says.
        fn name_of(kind: &TypeErrorKind) -> &'static str {
            match kind {
                $($(TypeErrorKind::$kind { .. } => stringify!($kind),)+)+
                $(TypeErrorKind::$never { .. } => concat!(stringify!($never), " (which no program was known to have: ", $why, ")"),)+
            }
        }

        mod errors_of {
            $(
                #[test]
                fn $theme() {
                    super::hold(stringify!($theme));
                }
            )+
        }
    };
}

kinds! {
    never {
        GradeTooLarge: "a number too large for a grade is too large for an `Int`, and the parser says so first",
        MisplacedCopattern: "the parser reads `.D` as a copattern only after an equation's own arguments, and as a dot pattern elsewhere",
        Outlived: "it says that the checker is at fault",
    }
    types {
        Mismatch: [
            "use Std.Collections.Mut.Array (Array)\nwrap : Array Int -> Maybe (() -> Array Int)\nwrap m = Just (\\(u : ()) -> m)",
            r#"1 + "one""#,
            r#"
module M where
  data T = A
data T = A
t : T
t = M.T.A"#,
        ],
        NotAFunction: ["1 2"],
        BinderMismatch: [r"(\(x : Bool) -> 1) : Int -> Int"],
        RecursiveBindingNeedsSignature: ["x = x + 1"],
        TooMuchWork: [
            r#"
data IEq : Int -> Int -> Type where
  Refl : IEq a a
fib : Int -> Int
fib n = if n < 2 then n else fib (n - 1) + fib (n - 2)
p : IEq (fib 90) 0
p = IEq.Refl"#,
        ],
        UnknownVariable: ["data T = A | Int Int\nuse T.*"],
        UnsolvedMeta: [r"\x -> x"],
        NoImplicitArgument: ["f : Int -> Int\nf x = x\ny = f {Int} 3"],
        UniverseTooLarge: ["id : {a : Type} -> a -> a\nid x = x\ny = id Type"],
        LevelNotANumber: [r"\(n : Int) -> Type n"],
        NumberTooLarge: ["x : UInt8\nx = 256", "x : Int8\nx = -129"],
        NegativeNumber: [r"\(x : [-1] Int) -> x", "x : Std.Num.Nat.Nat\nx = -1"],
        NotASequence: ["x : Int\nx = #[1]", "f : Int -> Int\nf #[] = 1"],
        BadSeq: [
            "@seq(nil = Cons, cons = Nil)\ndata L a = Nil | Cons a (L a)",
            "@seq(nil = Nil, cons = Cons)\ndata L a = Nil | Cons a",
        ],
    }
    holes {
        SignatureLeavesOut: [
            "effect E where\n  op : (x : _) -> Int",
            "f : () -> () ! {includeStr \"check.rs\"}\nf u = u",
            "data T : {n : Int} -> Type where\n  A : {n : Int} -> T {(n)}\ndata U = B T",
            r#"
data T : {a : Type} -> {y : Maybe a} -> a -> Type where
  A : {y : Maybe a} -> T {(a)} {(y)} x
f : T x -> Int
f t = 1"#,
        ],
        HoleSolved: ["x : _\nx = 5"],
        HoleUnsolved: ["1 + _"],
        Goal: ["f : (n : [2] Int) -> Bool\nf n = ?rest"],
    }
    names {
        NoInstance: [
            "data T = A\nx = T.A == T.A",
            "f : a -> a -> Bool\nf x y = x == y",
        ],
        AmbiguousInstance: [r#"
trait Def (a : Type) where
  def : a
instance Def Int where
  def = 0
instance Def Int where
  def = 1
x : Int
x = def"#],
        UnknownInstance: ["trait T a where\n  op : Int -> a\nx = let y = op 1 in 1"],
        NoAutoArgument: ["f : Int -> Int\nf x = x\ny = f @{1} 2"],
        OrphanInstance: ["instance Display (Ref Int) where\n  display x = \"\""],
        OverlappingInstances: [r#"
data T a = A
trait Def (a : Type) where
  def : a
instance Def (T a) where
  def = T.A
instance Def (T Int) where
  def = T.A"#],
        NoMeaning: [
            "module M where\n  x = 1\nuse M (x)\nx = \"one\"\ny : Bool\ny = x",
            r#"
module M where
  f : Int -> Int
  f x = x
use M (f)
f : Bool -> Bool
f x = x
y = f "one""#,
        ],
        AmbiguousName: [
            "module M where\n  x = 1\nuse M (x)\nx = 2\ny = x",
            "module M where\n  x = 1\nuse M (x)\nx = 2\ny : Int\ny = x",
        ],
        UnknownRecord: ["record A = { x : Int }\nrecord B = { x : Int }\nf r = { r | x = 1 }"],
        NotOneOfTheRecords: ["record A = { x : Int }\nrecord B = { x : Int }\nf : Int -> Int\nf r = { r | x = 1 }"],
    }
    grades {
        UsageMismatch: [
            r"\(x : [0] Int) -> x",
            r"\(x : [1] Int) -> 2",
            r"\(x : [1] Int) -> x + x",
            r"\(x : [0..2] Int) -> x + x + x",
            "f : (a : (0, 0) Type) -> a -> a\nf a x = x",
            r#"
effect E where
  op : (x : [1] Int) -> Int
f : () -> Int ! E
f u = op 1
y = handle f () with
  op x k -> k (x + x)"#,
        ],
        FieldUsage: [
            "data T = A Int\nf : (t : [1] T) -> Int\nf (T.A n) = n + n",
            "@linear\ndata T = A Int\nf : T -> Int\nf (T.A n) = n + n",
        ],
        BinderGradeMismatch: [r"(\(x : [1] Int) -> x) : (x : [2] Int) -> Int"],
        UncheckedInTypeGrade: [r"\(n : (1, 0) Int) -> n"],
        EmptyRange: [r"\(x : [2..1] Int) -> x"],
        NotABox: ["let [x] = 3 in x"],
    }
    linear {
        LinearUsage: ["use Std.Collections.Mut.Array (Array)\nf : Array Int -> (Array Int, Array Int)\nf m = (m, m)"],
        LinearBox: ["use Std.Collections.Mut.Array (Array)\nf : Array Int -> (Array Int) []\nf m = [m]"],
        CalledOnce: [
            "use Std.Collections.Mut.Array (Array)\nuse Std.Collections.List (map)\nf : Array Int -> List (Array Int)\nf m = map (\\(u : ()) -> m) (() :: Nil)",
            "use Std.Collections.Mut.Array (Array)\nf : Array Int -> () -> Array Int\nf m =\n  let g = \\(u : ()) -> m\n  in g",
            "use Std.Collections.Mut.Array (Array, new)\nhold : Array Int -> () -> Array Int\nhold m u = m\n\ntwice : (() -> Array Int) -> (Array Int, Array Int)\ntwice f = (f (), f ())\n\ntwice (hold (new 2 0))",
        ],
        LinearAcrossMany: [
            r#"
use Std.Collections.Mut.Array (Array)
effect Choose where
  @many flip : () -> Bool
f : Array Int -> Array Int ! Choose
f m = let b = flip () in m"#,
            r#"
use Std.Collections.Mut.Array (Array, new, write)
effect Choose where
  @many flip : () -> Bool
f : () -> Array Int ! Choose
f u = write (new 2 0) 0 (if flip () then 1 else 2)"#,
        ],
        LinearInstance: [r#"
use Std.Collections.Mut.Array (Array, new)
twice : {a : Type} -> (x : [] a) -> (a, a)
twice x = (x, x)
f : () -> (Array Int, Array Int)
f u = twice (new 1 0)"#],
        LinearTopLevel: ["use Std.Collections.Mut.Array (Array, new)\nm : Array Int\nm = new 1 0"],
        Uncompactable: [
            r"Std.Compact.make (\(x : Int) -> x)",
            "f : (r : Ref Int) -> Std.Compact.Compact (Ref Int)\nf r = Std.Compact.make r",
        ],
    }
    matching {
        NotADataType: ["data T : Type where\n  A : T\n  B : (t : T) -> (case t of T.A -> Int) -> T"],
        NotAConstructor: ["f : Int -> Int\nf (f x) = x"],
        NotAMatchPattern: [
            "f : Int -> Int\nf (g n) = n\n@match_pattern\ng : Int -> Int\ng n = n + 1",
            "f : Int -> Int\nf (g n) = n\n@match_pattern\ng : Int -> Int -> Int\ng n m = n",
        ],
        NotAConstructorOf: ["f : Int -> Int\nf (Maybe.Just n) = n"],
        WrongFieldCount: ["f : Maybe Int -> Int\nf Maybe.Nothing = 0\nf (Maybe.Just n m) = n"],
        MissingCases: [
            "f : Bool -> Int\nf True = 1",
            "f : Int -> Int\nf 0 = 1",
            "f : Maybe (Maybe Bool) -> Int\nf (Maybe.Just (Maybe.Just True)) = 1",
        ],
        UnreachableClause: ["f : Int -> Int\nf n = 1\nf 0 = 2"],
        ImpossibleClause: [r#"
data T : Bool -> Type where
  A : T True
f : (b : Bool) -> T b -> Int
f True _ = 1
f False T.A = 2"#],
        ClauseArity: ["f : Int -> Int -> Int\nf 0 = 1\nf n m = 2"],
        TooManyPatterns: ["f : Int -> Int\nf n 1 = 1"],
        CannotSplit: [r#"
data T : Bool -> Type where
  A : (b : Bool) -> T b
f : (g : Bool -> Bool) -> (b : Bool) -> T (g b) -> Int
f g b (T.A True) = 1
f g b (T.A c) = 2"#],
        IndexUnificationStuck: [r#"
data T : Bool -> Type where
  A : T True
f : (g : Bool -> Bool) -> (b : Bool) -> T (g b) -> Int
f g b T.A = 1"#],
        NotImpossible: ["f : Bool -> Int\nf True = 1\nf False impossible"],
        DotMismatch: [r#"
data T = A | B
data Eq : T -> T -> Type where
  Refl : Eq x x
f : (a : T) -> (b : [0] T) -> Eq a b -> Int
f a .T.A Eq.Refl = 1"#],
        MisplacedImplicitPattern: ["f : Int -> Int\nf {x} = x"],
    }
    codata {
        NotCodata: ["codata S where\n  Hd : S -> Int\nn : Int\nn.Hd = 1"],
        NoSuchDestructor: [r#"
codata S where
  Hd : S -> Int
codata T where
  Lo : T -> Int
s : S
s.Hd = 1
s.Lo = 1"#],
        MissingDestructors: ["codata S where\n  Hd : S -> Int\n  Tl : S -> Int\ns : S\ns.Hd = 1"],
        MixedCopatterns: [r#"
codata S where
  Hd : S -> Int
f : Int -> S
(f n).Hd = n
f n = f n"#],
        DtorSelf: ["codata S where\n  Hd : Int -> Int", "codata S (a : Type) where\n  Hd : S Int -> Int"],
    }
    data {
        DataKindNotType: ["data T : Int where\n  A : T"],
        CtorResult: ["data T : Type where\n  A : Int"],
        CtorImplicit: ["data T : Type where\n  A : Int -> {n : Int} -> T"],
        IndexedNeedsSignatures: ["data T : Int -> Type = A"],
        LargeField: ["data T = A Type"],
        NotStrictlyPositive: [
            "data T = A (T -> Int)",
            "data F a = B (a -> Int)\ndata T = A (F T)",
            "data T (a : Type) = A (T (T a))",
            "data T (f : Type -> Type) = A (f (T f))",
            "data T : Type -> Type where\n  A : T (T Int)",
            "effect E where\n  op : ((() -> Int ! E) -> Int) -> Int",
            "effect E where\n  op : () -> Maybe (() -> Int ! E)",
        ],
    }
    effects {
        EffectNotAllowed: [
            r#"f : () -> ()
f u = putStrLn "hello""#,
            r#"
effect Ask where
  ask : () -> Int
f : () -> Int ! Ask
f u = let v = putStrLn "hello" in ask ()"#,
            r#"
use Std.Thread as Thread
effect Ask where
  ask : () -> Int
f : () -> () ! Eff
f u = let t = Thread.spawn (\v -> let n = ask () in ()) in ()"#,
        ],
        EffectTwice: ["effect St s where\n  get : () -> s\nf : () -> Int ! {St Int, St Bool}\nf u = 1"],
        MayHaveEffect: [
            r#"
effect St s where
  get : () -> s
f : (g : () -> Int ! e) -> Int ! e
f g = handle g () with
  get u k -> k 1"#,
            r#"
effect St s where
  get : () -> s
f : (g : () -> Int ! e) -> Int ! {St Int | e}
f g = get ()
h : (g : () -> Int ! r) -> (() -> Int ! {St Int | s}) -> Int
h g k = 1
i : (g : () -> Int ! r) -> Int
i g = h g (\u -> f g)"#,
        ],
        ImpureType: [r#"
data T : Int -> Type where
  A : T 1
n : () -> Int ! Div
n u = n u
f : T (n ()) -> Int
f t = 1"#],
        ImpureArgument: [
            "n : () -> Int ! Div\nn u = n u\nf : (x : [0] Int) -> Int\nf x = 1\ny : () -> Int ! Div\ny u = f (n ())",
            r#"
data T : Int -> Type where
  A : (x : Int) -> T x
n : () -> Int ! Div
n u = n u
T.A (n ())"#,
        ],
        EffectfulLetEscapes: [r#"
data T : Int -> Type where
  A : (x : Int) -> T x
n : () -> Int ! Div
n u = n u
let x = n () in T.A x"#],
        EffectEscapes: [
            r#"
effect Exn (e : Type) where
  throw : {a : Type} -> e -> a
data Pack : Type 1 where
  Mk : {t : Type} -> t -> Pack
f : Pack -> Int
f p = handle (case p of Pack.Mk x -> throw x) with
  throw e k -> 1"#,
        ],
        InstanceMayNotTerminate: [
            r#"
data Void
trait T (a : Type) where
  t : Int -> a
instance T Void where
  t n = t n"#,
        ],
        MayNotTerminate: [
            "f : Bool -> Bool\nf b = f b",
            "f : Int -> Int\nf 0 = 0\nf n = f (n - 1)",
            "f : Int -> Int\nf n = f (n + 1)",
            "f : Int -> Int -> Int\nf i n = if i < n then f (i + 2) n else i",
            "use Std.Num.Nat (Nat)\nf : Nat -> Nat\nf i = f (i - 1)",
            r#"
f : Int -> Int -> Int
f n k = if n <= 0 then 0 else go k
  where
    go : Int -> Int
    go m = if m <= 0 then f (n - 1) k else go (m - 1)"#,
            "codata S where\n  Hd : S -> Int\ns : S\ns.Hd = s.Hd",
        ],
        EffectOutsideArrow: ["n : Int ! Div\nn = n"],
        UnhandledEffects: ["effect Ask where\n  ask : () -> Int\nask ()"],
        MainType: ["main : Int\nmain = 3"],
    }
    handlers {
        OpSignature: ["effect Ask where\n  ask : Int"],
        NotAnOperation: ["f : Int -> Int\nf x = x\nhandle 1 with\n  f x k -> k 1"],
        HandlerMixesEffects: [r#"
effect Ask where
  ask : () -> Int
effect Tell where
  tell : Int -> ()
f : () -> Int ! {Ask, Tell}
f u = ask ()
g : () -> Int ! Tell
g v = handle f () with
  ask u k -> k 1
  tell n k -> k ()"#],
        HandlerHandlesNothing: ["handle 1 with\n  return x -> x"],
        MissingOperations: ["effect E where\n  a : () -> Int\n  b : () -> Int\nhandle a () with\n  a u k -> k 1"],
        DuplicateOperation: ["effect E where\n  a : () -> Int\nhandle a () with\n  a u k -> k 1\n  a u k -> k 2"],
        ClauseParams: [
            "effect E where\n  a : () -> Int\nhandle a () with\n  a k -> k 1",
            "effect E where\n  a : () -> Int\nhandle a () with\n  return x y -> x\n  a u k -> k 1",
        ],
        AmbiguousHandler: ["effect St s where\n  get : () -> s\nf : () -> Int ! {St Int, St Bool}\nf u = 1\nhandle f () with\n  get u k -> k 1"],
        ResumedEffects: [r#"
effect St where
  get : () -> Int
f : () -> Int ! {St, Div}
f u = f ()
g : Int -> Int ! Div
g n = (handle f () with
  return x -> \(s : Int) -> x
  get u k -> \(s : Int) -> k s s) n"#],
        ResumesTooOften: ["effect E where\n  a : () -> Int\nhandle a () with\n  a u k -> k 1 + k 2"],
        ManyEffectsInRow: [r#"
effect Choose where
  @many flip : () -> Bool
call : (f : () -> Int ! e) -> Int ! e
call f = f ()
g : () -> Int ! Choose
g u = call (\v -> if flip () then 1 else 2)"#],
    }
    outside {
        NativeOutsideStd: ["@native\nstringLength : String -> Int"],
        UnknownNative: ["@native\nnope : Int -> Int"],
        NativeSignature: ["@native\nstringCompare : String", "@native\nArray : Type -> Int"],
        ExportType: [
            "@export\nx : Int\nx = 1",
            "@export\nf : String -> Int\nf s = 1",
            "@export\nf : Int -> String\nf n = \"\"",
            "@export\nf : {a : Type} -> Int -> Int\nf n = n",
            "effect Ask where\n  ask : () -> Int\n@export\nf : Int -> Int ! Ask\nf n = ask ()",
        ],
        TestType: ["@test\nt : Int\nt = 1"],
        NoTestRunner: ["@test\nt : () -> ()\nt u = u"],
    }
}

pub fn names() -> impl Iterator<Item = String> {
    THEMES.iter().map(|t| format!("check-{t}"))
}

/// `program` checked as what has `kind` is: most as a program, a native in
/// Std, a test as `idyll test` does (and in a Std that has no `Std.Test`).
fn checked(kind: &str, program: &str) -> Output {
    let (package, testing) = match kind {
        "UnknownNative" | "NativeSignature" => ("Std", false),
        "TestType" => ("Main", true),
        "NoTestRunner" => ("Std", true),
        _ => ("Main", false),
    };
    let every = TestSelection::default();
    let deps = Deps { tests: testing.then_some(&every), ..Deps::default() };
    check_package_with(&PackageSource::single(package, "Main.idl", program), deps, &OPTIONS, true)
}

/// What is said of a program, and the kinds of error in it.
struct Said {
    kind: &'static Kind,
    program: &'static str,
    drawn: String,
    found: Vec<&'static str>,
}

/// Every program here, checked, once for all the tests.
fn said() -> &'static [Said] {
    static SAID: OnceLock<Vec<Said>> = OnceLock::new();
    SAID.get_or_init(|| {
        let programs: Vec<(&Kind, &str)> = KINDS.iter().flat_map(|k| k.programs.iter().map(move |p| (k, *p))).collect();
        in_parallel(&programs, |&(kind, program)| {
            let out = checked(kind.name, program.trim_matches('\n'));
            let found = out.checked.iter().flat_map(|c| &c.errors).map(|e| name_of(&e.kind)).collect();
            Said { kind, program, drawn: drawn(&out), found }
        })
    })
}

fn hold(theme: &str) {
    let said: Vec<&Said> = said().iter().filter(|s| s.kind.theme == theme).collect();
    for s in &said {
        let kind = s.kind.name;
        assert!(s.found.contains(&kind), "a program here for {kind} has {:?}:\n{}\n{}", s.found, quoted(s.program), s.drawn);
    }
    let entry = |s: &&Said| format!("# {}\n{}\n{}", s.kind.name, quoted(s.program), s.drawn);
    snapshot(&format!("check-{theme}"), &said.iter().map(entry).collect::<Vec<_>>().join("\n"));
}

/// Each way a kind is said, and not only each kind: another help where an
/// `Int` is counted down, say.
#[test]
fn every_message_of_the_checker_is_said() {
    let source = "compiler/idyllic-typecheck/src/lib.rs";
    let not_said = [
        ("grade is too large", "GradeTooLarge"),
        ("grades are counts that fit a machine word", "GradeTooLarge"),
        ("internal error: something was left unknown", "Outlived"),
        ("please report this as a bug in Idyll", "Outlived"),
        ("a copattern is not a pattern", "MisplacedCopattern"),
        ("`.D` observes what an equation defines", "MisplacedCopattern"),
        ("the search went round too many hints", "known_bug_a_search_that_goes_too_deep_does_not_say_so"),
        ("idyll test runs them with Std.Test's", "known_bug_the_help_of_an_error_with_no_place_is_lost"),
    ];
    let drawn: Vec<&str> = said().iter().map(|s| s.drawn.as_str()).collect();
    let looked = all_said(&[source], Some(("    fn diagnostic(&self, spans: &SpanTable)", "\n}\n")), &drawn, &not_said);
    assert!(looked > 200, "only {looked} messages in {source}");
}

/// The help of an error is a way out of it.
fn help(program: &str) -> String {
    let out = checked("", program);
    out.diagnostics.iter().flat_map(|d| d.help.clone()).collect::<Vec<_>>().join("\n")
}

/// `f` is what was written: in full, it is `A.f`.
#[test]
#[ignore = "known bug: the help says to write `f` in full \"as `f`\""]
fn known_bug_an_ambiguous_name_is_not_written_in_full() {
    let program = "module A where\n  f = 1\nmodule B where\n  f = 2\nuse A (f)\nuse B (f)\ng = f";
    assert!(!checked("", &program.replace("g = f", "g = A.f")).has_errors());
    assert!(help(program).contains("as `A.f`"), "{program}\nis told\n{}", help(program));
}

/// Two types of one name, each of a module of this package, are told apart.
#[test]
fn two_types_of_one_name_are_told_apart() {
    let program = "module M where\n  data T = A\ndata T = A\nt : T\nt = M.T.A";
    let help = help(program);
    assert!(help.starts_with("`T` is two types here"), "{program}\nis told\n{help}");
    assert!(help.contains("`Main.T`") && help.contains("`Main.M.T`"), "{program}\nis told\n{help}");
}

/// An instance that wants itself is looked for without end, and what stops
/// the search is not what is said.
#[test]
#[ignore = "known bug: `instance T a => T a` is told only that nothing gives a `T Int`"]
fn known_bug_a_search_that_goes_too_deep_does_not_say_so() {
    let program = "trait T (a : Type) where\n  op : a -> Int\ninstance T a => T a where\n  op x = 1\nx = op (1 : Int)";
    assert!(help(program).contains("the search went round too many hints"), "{program}\nis told\n{}", help(program));
}

/// An error that is nowhere in the program has its help drawn too.
#[test]
#[ignore = "known bug: an error with no label is drawn as its first line alone"]
fn known_bug_the_help_of_an_error_with_no_place_is_lost() {
    let program = "@test\nt : () -> ()\nt u = u";
    let said = drawn(&checked("NoTestRunner", program));
    assert!(said.contains("Std.Test's testWanted"), "{program}\nis told\n{said}");
}
