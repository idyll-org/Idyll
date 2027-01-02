//! The standard library, `lib/Std/`, which every program has as `Std`: that
//! it compiles, and that what it defines does what it says, run on the AxCut
//! machine.

use idyllic::pipeline::{self, Evaluation, Options};
use idyllic_diagnostics::OutputStyle;

const OPTS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

/// The value of a program, which must check and run.
fn value(src: &str) -> String {
    let out = pipeline::run(src, &OPTS);
    let errors: Vec<String> = out.diagnostics.iter().map(|d| format!("{}: {:?}", d.message, d.labels)).collect();
    assert!(errors.is_empty(), "{src}\n{errors:#?}");
    match out.evaluation {
        Some(Evaluation::Value(v)) => v,
        other => panic!("{src}\nran to {other:?}"),
    }
}

/// The same, on Silo, as native code.
fn value_on_silo(src: &str) -> String {
    let package = pipeline::PackageSource::single("Main", "Main.idl", src);
    let out = pipeline::run_package_on(&package, &OPTS, Vec::new(), idyllic::runtime::Runtime::Silo);
    assert!(out.diagnostics.is_empty(), "{src}\n{:#?}", out.diagnostics);
    match out.evaluation {
        Some(Evaluation::Value(v)) => v,
        other => panic!("{src}\nran on Silo to {other:?}"),
    }
}

/// A program's value on Glade and on Silo, which must be the one value.
fn value_on_both(src: &str) -> String {
    let glade = value(src);
    assert_eq!(value_on_silo(src), glade, "{src}");
    glade
}

/// What a program prints, running its `main`.
fn printed(src: &str) -> String {
    let out = pipeline::run(src, &OPTS);
    assert!(out.diagnostics.is_empty(), "{src}\n{:#?}", out.diagnostics);
    out.printed
}

/// The messages of a program that does not check.
fn rejected(src: &str) -> Vec<String> {
    let out = pipeline::run(src, &OPTS);
    assert!(out.has_errors(), "{src} checked");
    out.diagnostics.iter().map(|d| d.message.clone()).collect()
}

/// A type of a program's own is `Ord` by its `<` and no more said, as `Int`
/// is. Whether that ends is judged by `Ord`'s own `compare`, which is another
/// package's code: what it names of the prelude (`<`) is the prelude's, and
/// not a definition of that package's that is as far along.
#[test]
fn a_type_is_ord_by_its_less_than() {
    let w = "use Std.Cmp (Ord, compare, max)\nuse Std.Ordering (Ordering, isLess)\nuse Std.Ordering.Ordering.*\n\n\
             data W = W Int\n\n\
             instance PartialEq W where\n  W x == W y = x == y\n\n";
    let by = |less: &str| format!("{w}instance PartialOrd W where\n{less}\n\ninstance Ord W where\n\n");
    let own = by("  W x < W y = x < y");
    assert_eq!(value(&format!("{own}(compare (W 1) (W 2), compare (W 2) (W 1), compare (W 1) (W 1))")), "(Less, Greater, Equal)");
    assert_eq!(value(&format!("{own}max (W 1) (W 2)")), "W 2");
    assert_eq!(value(&format!("{}compare (W 1) (W 2)", by("  W x < W y = False"))), "Equal");
    // one whose `<` is by `compare`, which is by `<`, is not
    let round = rejected(&format!("{}compare (W 1) (W 2)", by("  x < y = isLess (compare x y)")));
    assert!(round.iter().any(|m| m.contains("may not terminate")), "{round:?}");
}

#[test]
fn std_compiles_without_a_diagnostic() {
    let out = pipeline::check_package_with(&idyllic::stdlib::source(), pipeline::Deps::default(), &OPTS, false);
    let all: Vec<String> = out.diagnostics.iter().map(|d| format!("{}: {:?}", d.message, d.labels)).collect();
    assert!(all.is_empty(), "{all:#?}");
}

#[test]
fn std_is_there_without_being_asked_for_and_only_where_used() {
    // no `[dependencies]`, no `use`: written in full
    assert_eq!(value("Std.Num.Int.abs (0 - 5)"), "5");
    // nothing is in scope unqualified until a `use` says so, so a program
    // of its own names never clashes with it
    assert_eq!(value("data Nat = Z | S Nat\n\nuse Nat.*\n\nmap : Int -> Int\nmap n = n\n\nmap 3"), "3");
    assert!(rejected("abs (0 - 5)").iter().any(|m| m.contains("not in scope")));
}

#[test]
fn lists() {
    let l = "use Std.Collections.List (map, foldr, foldl, filter, reverse, sum, length, take, drop, zipWith, sortBy, range, maximum)\nuse Std.Num.Nat (fromInt)\n\n";
    // each element of a list is used once: `map` is given a function of a
    // linear argument
    assert_eq!(value(&format!("{l}sum (map (\\(x : Int) -> x + 1) #[1, 2, 3])")), "9");
    assert_eq!(value(&format!("{l}reverse #[1, 2, 3]")), "#[3, 2, 1]");
    assert_eq!(value(&format!("{l}foldl (\\(acc : Int) (x : Int) -> acc - x) 10 #[1, 2, 3]")), "4");
    assert_eq!(value(&format!("{l}filter (\\(x : [] Int) -> x % 2 == 0) (range 1 (fromInt 6))")), "#[2, 4, 6]");
    assert_eq!(value(&format!("{l}length (take (fromInt 2) (drop (fromInt 1) #[1, 2, 3, 4]))")), "2");
    assert_eq!(value(&format!("{l}zipWith (\\(a : Int) (b : Int) -> a * b) #[1, 2, 3] #[4, 5]")), "#[4, 10]");
    assert_eq!(value(&format!("{l}sortBy Std.Num.Int.compare #[3, 1, 2]")), "#[1, 2, 3]");
    assert_eq!(value(&format!("{l}maximum #[3, 9, 2]")), "Just 9");
}

#[test]
fn a_list_is_indexed_safely_with_a_fin() {
    // `Fin (size xs)` has an index for each element, and `nth` needs no Maybe
    let src = "use Std.Collections.List (nth)\nuse Std.Num.Fin.Fin.*\n\nnth #[10, 20, 30] (FS FZ)";
    assert_eq!(value(src), "20");
    // an index past the end is a type error, not a run-time one
    let past = "use Std.Collections.List (nth)\nuse Std.Num.Fin.Fin.*\n\nnth #[10] (FS FZ)";
    assert!(rejected(past).iter().any(|m| m.contains("mismatch")), "{:?}", rejected(past));
}

#[test]
fn vectors_carry_their_length() {
    let v = "use Std.Collections.Vec (Vec, head, append, zip, reverse, toList, fromList, index, splitAt)\nuse Std.Collections.Vec.Vec.*\nuse Std.Num.Nat.Nat.*\nuse Std.Num.Fin.Fin.*\nuse Std.Tuple (fst)\n\n";
    assert_eq!(value(&format!("{v}head (Cons 1 (Cons 2 Nil))")), "1");
    assert_eq!(value(&format!("{v}toList (reverse (append (Cons 1 Nil) (Cons 2 (Cons 3 Nil))))")), "#[3, 2, 1]");
    assert_eq!(value(&format!("{v}index (FS (FS FZ)) (fromList #[5, 6, 7])")), "7");
    assert_eq!(value(&format!("{v}toList (fst (splitAt (S Z) (fromList #[5, 6, 7])))")), "#[5]");
    // the head of an empty vector is not a run-time error: there is none
    assert!(!rejected(&format!("{v}head Nil")).is_empty());
    // nor is zipping two of different lengths
    assert!(!rejected(&format!("{v}zip (Cons 1 Nil) (Cons 2 (Cons 3 Nil))")).is_empty());
}

#[test]
fn naturals_compute_in_types_and_their_proofs_check() {
    let n = "use Std.Num.Nat (Nat, plus, plusComm, decEq, fromInt, toInt, times, show)\nuse Std.Num.Nat.Nat.*\nuse Std.Eq (Eq)\nuse Std.Eq.Eq.*\nuse Std.Dec (isYes)\n\n";
    assert_eq!(value(&format!("{n}toInt (times (fromInt 6) (fromInt 7))")), "42");
    assert_eq!(value(&format!("{n}show (fromInt 1000)")), "\"1000\"");
    // `plus (S Z) (S Z)` computes to `S (S Z)` in a type
    assert_eq!(value(&format!("{n}two : Eq (plus (S Z) (S Z)) (S (S Z))\ntwo = Refl\n\n1")), "1");
    // a proof by induction, used at particular numbers
    assert_eq!(value(&format!("{n}swapped : Eq (plus (S Z) (S (S Z))) (plus (S (S Z)) (S Z))\nswapped = plusComm (S Z) (S (S Z))\n\n1")), "1");
    // a decision, with its proof either way
    assert_eq!(value(&format!("{n}isYes (decEq (fromInt 3) (fromInt 3))")), "True");
    assert_eq!(value(&format!("{n}isYes (decEq (fromInt 3) (fromInt 4))")), "False");
    // and a false equation has no proof
    assert!(!rejected(&format!("{n}wrong : Eq (plus (S Z) (S Z)) (S Z)\nwrong = Refl\n\n1")).is_empty());
}

#[test]
fn a_length_is_written_with_plus() {
    // `+` at `Nat` is `plus`, the prelude's `Add`'s instance for it, and
    // computes in types: so `append` says its length as it is said
    let src = "use Std.Num.Nat (Nat, plusComm)\nuse Std.Num.Nat.Nat.*\nuse Std.Eq (Eq)\nuse Std.Eq.Eq.*\n\n\
               data Vec : Nat -> Type -> Type where\n  Nil : {a : Type} -> Vec Z a\n  Cons : {n : Nat} -> {a : Type} -> a -> Vec n a -> Vec (S n) a\n\n\
               use Vec.*\n\n\
               append : {n m : Nat} -> {a : Type} -> Vec n a -> Vec m a -> Vec (n + m) a\nappend Nil ys = ys\nappend (Cons x xs) ys = Cons x (append xs ys)\n\n\
               three : Vec (S (S (S Z))) Int\nthree = append (Cons 1 Nil) (Cons 2 (Cons 3 Nil))\n\n\
               swapped : Eq (S Z + S (S Z)) (S (S Z) + S Z)\nswapped = plusComm (S Z) (S (S Z))\n\n";
    assert_eq!(value(&format!("{src}three")), "Cons 1 (Cons 2 (Cons 3 Nil))");
    // a length that is not the sum is a mismatch
    assert!(!rejected(&format!("{src}two : Vec (S (S Z)) Int\ntwo = append (Cons 1 Nil) (Cons 2 (Cons 3 Nil))\n\ntwo")).is_empty());
    // and `+` at `Int` is the primitive still
    assert_eq!(value("(2 + 3) * 4 - 6 / 2 % 2"), "19");
}

#[test]
fn integers() {
    let i = "use Std.Num.Int (gcd, pow, max, abs)\n\n";
    assert_eq!(value(&format!("{i}gcd 84 36")), "12");
    assert_eq!(value(&format!("{i}pow 2 (Std.Num.Nat.fromInt 10)")), "1024");
    assert_eq!(value(&format!("{i}max (abs (0 - 7)) 3")), "7");
}

/// What Meadow's `Std.Num.Int` had beside these: `clamp`, `succ`, `pred`
/// and `lcm`.
#[test]
fn integers_clamped_counted_and_their_multiples() {
    let i = "use Std.Num.Int (clamp, succ, pred, lcm)\n\n";
    assert_eq!(value(&format!("{i}(clamp 0 10 42, clamp 0 10 (0 - 3), clamp 0 10 5, clamp 5 1 3)")), "(10, 0, 5, 5)");
    assert_eq!(value(&format!("{i}(succ 41, pred 43)")), "(42, 42)");
    assert_eq!(value(&format!("{i}(lcm 4 6, lcm (0 - 4) 6, lcm 0 5, lcm 5 0, lcm 7 7)")), "(12, 12, 0, 0, 7)");
    // it divides first, so an answer that fits is found though the product
    // of the two would not
    assert_eq!(value(&format!("{i}lcm 4611686018427387904 2")), "4611686018427387904");
}

/// `Std.State`'s ways to run a state, and to read and replace it.
#[test]
fn a_state_is_run_for_its_answer_or_its_end() {
    let s = "use Std.State (State, get, put, modify, getWith, swap)\nuse Std.State as State\n\n\
             tick : () -> Int ! State Int\ntick u = let n = get () in let v = put (n + 1) in n\n\n";
    assert_eq!(value(&format!("{s}State.eval 0 (\\(u : ()) -> let a = tick () in let b = tick () in a + b)")), "1");
    assert_eq!(value(&format!("{s}State.final 5 (\\(u : ()) -> modify (\\(n : [] Int) -> n + 3))")), "8");
    assert_eq!(value(&format!("{s}State.eval 5 (\\(u : ()) -> getWith (\\(n : Int) -> n * 2))")), "10");
    assert_eq!(value(&format!("{s}State.run 1 (\\(u : ()) -> swap 2)")), "(1, 2)");
    assert_eq!(value(&format!("{s}State.run 7 (\\(u : ()) -> 1)")), "(1, 7)");
}

/// The integers from one to another, the last of them included.
#[test]
fn inclusive_ranges_of_arrays_and_vectors() {
    let r = "use Std.Collections.Vector as V\nuse Std.Collections.Array as A\n\n";
    assert_eq!(value(&format!("{r}V.toList (V.rangeInclusive 1 4)")), "#[1, 2, 3, 4]");
    assert_eq!(value(&format!("{r}V.toList (V.rangeInclusive 3 2)")), "#[]");
    assert_eq!(value(&format!("{r}(Std.Collections.Array.length (A.rangeInclusive 0 0), Std.Collections.Array.length (A.rangeInclusive 0 (0 - 1)))")), "(1, 0)");
    // up to the largest `Int`, which nothing counts past
    assert_eq!(value(&format!("{r}Std.Collections.Array.length (A.rangeInclusive 9223372036854775805 9223372036854775807)")), "3");
}

/// `Std.Collections.UnionFind`, persistent disjoint sets.
#[test]
fn union_find_joins_groups_and_keeps_the_old_ones() {
    let u = "use Std.Collections.UnionFind (UnionFind)\nuse Std.Collections.UnionFind as UF\nuse Std.Collections.List as L\nuse Std.Tuple (fst, snd)\n\n\
             six : UnionFind ()\nsix = UF.union 1 3 (UF.union 2 3 (UF.union 0 1 (UF.make 6 ())))\n\n\
             hundred : UnionFind Int\nhundred = L.foldl (\\(uf : UnionFind Int) (i : Int) -> snd (UF.add (i * 10) uf)) UF.empty (L.range 0 (Std.Num.Nat.fromInt 100))\n\n\
             three : UnionFind Int\nthree = snd (UF.add 100 (snd (UF.add 10 (snd (UF.add 1 UF.empty)))))\n\n";
    let got = |e: &str| value(&format!("{u}{e}\n"));
    // each element alone to begin with
    assert_eq!(got("let uf = UF.make 5 () in (UF.size uf, UF.count uf, UF.same 0 1 uf, UF.sizeOf 3 uf, UF.find 4 uf)"), "(5, 5, False, 1, 4)");
    assert_eq!(got("(UF.size (UF.empty : UnionFind Int), UF.count (UF.make 0 ()), UF.size (UF.make (0 - 2) ()), UF.groups (UF.empty : UnionFind ()))"), "(0, 0, 0, #[])");
    // 0 reaches 2 through 1 and 3, but not 4
    assert_eq!(got("(UF.same 0 2 six, UF.same 0 4 six, UF.count six, UF.sizeOf 2 six, UF.find 0 six == UF.find 2 six)"), "(True, False, 3, 4, True)");
    assert_eq!(got("UF.groups six"), "#[#[0, 1, 2, 3], #[4], #[5]]");
    // joining what is one already changes nothing
    assert_eq!(got("let j = UF.union 0 1 (UF.make 3 ()) in (UF.count (UF.union 1 0 j), UF.count (UF.union 0 0 j), UF.sizeOf 0 (UF.union 1 0 j))"), "(2, 2, 2)");
    // the one it was made from is still there, unjoined
    assert_eq!(got("let a = UF.make 3 () in let b = UF.union 0 1 a in (UF.same 0 1 a, UF.same 0 1 b, UF.count a, UF.count b)"), "(False, True, 3, 2)");
    // `add` hands out the next numbers, growing as it goes
    assert_eq!(got("(UF.size hundred, UF.count hundred, UF.value 42 hundred, fst (UF.add 7 hundred))"), "(100, 100, Just 420, 100)");
    assert_eq!(
        got("let one = L.foldl (\\(uf : UnionFind Int) (i : Int) -> UF.union 0 i uf) hundred (L.range 1 (Std.Num.Nat.fromInt 99)) in (UF.count one, UF.sizeOf 57 one, UF.same 3 99 one)"),
        "(1, 100, True)"
    );
    // a group's value: joined by `unionWith`'s `f`, set through any element
    // of it, and `union` keeps the first group's
    let plus = "UF.unionWith (\\(x : Int) (y : Int) -> x + y) 0 1 three";
    assert_eq!(got(&format!("(UF.value 0 ({plus}), UF.value 1 ({plus}), UF.value 2 ({plus}))")), "(Just 11, Just 11, Just 100)");
    assert_eq!(got(&format!("UF.value 0 (UF.setValue 1 5 ({plus}))")), "Just 5");
    assert_eq!(got(&format!("UF.value 1 (UF.union 2 0 (UF.setValue 1 5 ({plus})))")), "Just 100");
    // what is not an element is in no group, and joins none
    assert_eq!(got("(UF.member 7 six, UF.member (0 - 1) six, UF.find 9 six, UF.same 9 9 six, UF.count (UF.union 0 9 six), UF.value 9 three, UF.sizeOf 9 six)"), "(False, False, 9, False, 3, Nothing, 0)");
}

/// Union by size: a group grown one element at a time, the new one named
/// first, keeps the larger tree on top (the pair `1` and `0` made first,
/// so `1`, not each newcomer in turn), and connected components come out
/// in order.
#[test]
fn union_find_stays_shallow_and_finds_components() {
    let u = "use Std.Collections.UnionFind (UnionFind)\nuse Std.Collections.UnionFind as UF\nuse Std.Collections.List as L\n\n";
    let chain = "L.foldl (\\(uf : UnionFind ()) (i : Int) -> UF.union i (i - 1) uf) (UF.make 2000 ()) (L.range 1 (Std.Num.Nat.fromInt 1999))";
    assert_eq!(value(&format!("{u}let uf = {chain} in (UF.count uf, UF.sizeOf 1999 uf, UF.find 1999 uf, UF.find 1000 uf)\n")), "(1, 2000, 1, 1)");
    let edges = "(0, 1) :: (1, 2) :: (3, 4) :: (5, 6) :: (6, 7) :: (7, 5) :: Nil";
    assert_eq!(
        value(&format!("{u}UF.groups (L.foldl (\\(uf : UnionFind ()) (e : (Int, Int)) -> UF.union (Std.Tuple.fst e) (Std.Tuple.snd e) uf) (UF.make 8 ()) ({edges}))\n")),
        "#[#[0, 1, 2], #[3, 4], #[5, 6, 7]]"
    );
}

#[test]
fn maybes_results_pairs_and_dependent_pairs() {
    assert_eq!(value("use Std.Maybe (withDefault, map)\n\nwithDefault 0 (map (\\(x : Int) -> x + 1) (Just 41))"), "42");
    assert_eq!(value("use Std.Result (andThen, withDefault)\n\nwithDefault 0 (andThen (\\(x : Int) -> Ok (x * 2)) (Ok 21 : Result String Int))"), "42");
    assert_eq!(value("use Std.Tuple (swap, fst)\n\nfst (swap (1, 2))"), "2");
    let some = "use Std.Collections.Vec (fromListSome, toList)\nuse Std.Sigma (Sigma, first)\nuse Std.Num.Nat (toInt)\n\ntoInt (first (fromListSome #[1, 2, 3]))";
    assert_eq!(value(some), "3");
}

#[test]
fn strings_and_the_console() {
    assert_eq!(value("Std.String.join \", \" #[\"a\", \"b\", \"c\"]"), "\"a, b, c\"");
    assert_eq!(value("Std.String.fromList Std.Num.Int.show #[1, 2]"), "\"#[1, 2]\"");
    assert_eq!(printed("main () = Std.Console.printLines #[\"one\", \"two\"]"), "one\ntwo\n");
}

#[test]
fn exceptions_state_and_generators_are_effects_with_handlers() {
    // `throw` gives up, and `toResult` makes a Result of it
    let throw = "use Std.Exn (Exn, throw, toResult, catch, withDefault, threw, ensure)\n\nsafeDiv : (a : [] Int) -> (b : [] Int) -> Int ! Exn String\nsafeDiv a b = if b == 0 then throw \"divide by zero\" else a / b\n\n";
    assert_eq!(value(&format!("{throw}toResult (\\(u : ()) -> safeDiv 7 2)")), "Ok 3");
    assert_eq!(value(&format!("{throw}toResult (\\(u : ()) -> safeDiv 7 0)")), "Err \"divide by zero\"");
    assert_eq!(value(&format!("{throw}catch (\\(e : String) -> e ++ \"!\") (\\(u : ()) -> throw \"oops\")")), "\"oops!\"");
    assert_eq!(value(&format!("{throw}withDefault 5 (\\(u : ()) -> safeDiv 7 0)")), "5");
    assert_eq!(value(&format!("{throw}threw (\\(u : ()) -> ensure (1 < 0) \"no\")")), "True");
    // a state threaded through, from a first one
    let state = "use Std.State (State, get, put, modify)\nuse Std.State as State\n\ncount : () -> Int ! State Int\ncount u = let v = modify (\\(n : [] Int) -> n + 1) in let w = modify (\\(n : [] Int) -> n * 10) in get ()\n\n";
    assert_eq!(value(&format!("{state}State.run 4 count")), "(50, 50)");
    // every value yielded, gathered into a list
    let yield_ = "use Std.Yield (Yield, yield, collect, each)\n\n";
    assert_eq!(value(&format!("{yield_}collect (\\(u : ()) -> each #[1, 2, 3])")), "#[1, 2, 3]");
}

#[test]
fn a_type_and_its_constructor_can_share_a_name() {
    // no `Mk`: the bare name is the type in a type, and the constructor in
    // a term or a pattern
    let t = "data Two a b = Two a b\nuse Two.*\n\nswap2 : Two Int Int -> Two Int Int\nswap2 (Two x y) = Two y x\n\n";
    assert_eq!(value(&format!("{t}swap2 (Two 1 2)")), "Two 2 1");
    // a path says which: through the type, the constructor; the module's,
    // the type
    assert_eq!(value(&format!("{t}Two.Two 3 4")), "Two 3 4");
    // `Std.Sigma.Sigma` is the module's, the type, in a term or a type;
    // `Std.Sigma.Sigma.Sigma`, through the type, the constructor
    let family = "Std.Sigma.Sigma Std.Num.Nat.Nat (\\(n : Std.Num.Nat.Nat) -> Std.Collections.Vec.Vec n Int)";
    let empty = "Std.Sigma.Sigma.Sigma Std.Num.Nat.Nat.Z Std.Collections.Vec.Vec.Nil";
    assert_eq!(value(&format!("Std.Num.Nat.toInt (Std.Sigma.first ({empty} : {family}))")), "0");
}

#[test]
fn tuples_are_pairs() {
    // in a term, a pattern and a type; a longer one nests to the right
    let t = "swap : (Int, Bool) -> (Bool, Int)\nswap (n, b) = (b, n)\n\nthird : {a b c : Type} -> (t : [0..1] (a, b, c)) -> c\nthird (x, y, z) = z\n\n";
    assert_eq!(value(&format!("{t}swap (1, True)")), "(True, 1)");
    assert_eq!(value(&format!("{t}third (1, \"two\", 3)")), "3");
    assert_eq!(value(&format!("{t}((1, 2), 3)")), "((1, 2), 3)");
    // a tuple is the prelude's `Pair`, so Std.Tuple's functions work on it
    assert_eq!(value("Std.Tuple.snd (1, 2, 3)"), "(2, 3)");
    // a tuple type may begin a binder's type, which grades may also do
    assert_eq!(value("apply : (g : (Int, Int) -> Int) -> Int\napply g = g (40, 2)\n\napply (Std.Tuple.uncurry (\\(x : Int) (y : Int) -> x + y))"), "42");
    // and a program's own `Pair` does not change what one is
    assert_eq!(value("data Pair = Pair Int\n\nlet p = (1, 2) in Std.Tuple.fst p"), "1");
}

#[test]
fn arrays() {
    let a = "use Std.Collections.Array (Index, get, set, update, map, foldl, foldr, filter, find, reverse, range, sum, zip, checkIndex, at, indices, toList)\n\n";
    assert_eq!(value(&format!("{a}get #[1; 2; 3] 1")), "Just 2");
    assert_eq!(value(&format!("{a}get #[1; 2; 3] 3")), "Nothing");
    // persistent: the old array is still there
    assert_eq!(value(&format!("{a}xs : Array Int\nxs = #[1; 2; 3]\n\nsum (set xs 0 10) + sum xs")), "21");
    assert_eq!(value(&format!("{a}map (\\(x : [] Int) -> x * x) (range 1 5)")), "#[1; 4; 9; 16]");
    assert_eq!(value(&format!("{a}filter (\\(x : [] Int) -> x % 2 == 0) (range 0 7)")), "#[0; 2; 4; 6]");
    assert_eq!(value(&format!("{a}reverse #[1; 2; 3]")), "#[3; 2; 1]");
    assert_eq!(value(&format!("{a}zip #[1; 2] #[\"a\"; \"b\"; \"c\"]")), "#[(1, \"a\"); (2, \"b\")]");
    // every element is read with a proof that its index is in range, so
    // nothing here aborts, at either end or past it
    assert_eq!(value(&format!("{a}xs : Array Int\nxs = #[;]\n\n(get #[1; 2; 3] (0 - 1), get #[1; 2; 3] 0, get xs 0)")), "(Nothing, Just 1, Nothing)");
    assert_eq!(value(&format!("{a}(update #[1; 2] 1 (\\(x : Int) -> x * 10), update #[1; 2] 2 (\\(x : Int) -> x * 10))")), "(#[1; 20], #[1; 2])");
    assert_eq!(value(&format!("{a}(foldl (\\(acc : Int) (x : Int) -> acc * 10 + x) 0 #[1; 2; 3], foldr (\\(x : Int) (acc : Int) -> acc * 10 + x) 0 #[1; 2; 3])")), "(123, 321)");
    assert_eq!(value(&format!("{a}(find (\\(x : Int) -> x > 1) #[1; 2; 3], find (\\(x : Int) -> x > 5) #[1; 2; 3])")), "(Just 2, Nothing)");
    // an index checked once, then used without failing
    assert_eq!(value(&format!("{a}xs : Array Int\nxs = #[10; 20; 30]\n\ncase checkIndex xs 2 of\n  Just i -> at xs i\n  Nothing -> 0")), "30");
    assert_eq!(value(&format!("{a}xs : Array Int\nxs = #[10; 20; 30]\n\ncase checkIndex xs 3 of\n  Just i -> at xs i\n  Nothing -> 0")), "0");
    assert_eq!(value(&format!("{a}xs : Array Int\nxs = #[10; 20; 30]\n\nStd.Collections.List.map (\\(i : Index (Std.Collections.Array.length xs)) -> at xs i) (indices xs)")), "#[10, 20, 30]");
    // an index of one array is not one of another
    let other = format!("{a}xs : Array Int\nxs = #[10; 20; 30]\n\nys : Array Int\nys = #[1;]\n\ncase checkIndex xs 2 of\n  Just i -> at ys i\n  Nothing -> 0");
    assert!(rejected(&other).iter().any(|m| m.contains("mismatch")), "{:?}", rejected(&other));
}

#[test]
fn an_index_outside_an_array_aborts_and_proves_nothing() {
    // `Array.getOrAbort` checks, and aborts with the index and the
    // length: an effect, which a handler can take
    let out = pipeline::run("main : () -> () ! Eff\nmain () = println (Std.Collections.Array.getOrAbort #[1; 2] 5)\n", &OPTS);
    assert!(out.diagnostics.is_empty(), "{:#?}", out.diagnostics);
    assert_eq!(out.evaluation, Some(Evaluation::Exited(1)));
    assert_eq!(out.errors, "Array.getOrAbort: index 5 out of bounds (len 2)\n");
    assert_eq!(value("handle Std.Collections.Array.getOrAbort #[1; 2] 5 with\n  abort m k -> let u = writeError m in 0 - 1\n"), "-1");
    assert_eq!(value("Std.Collections.Array.getOrAbort #[1; 2] 1"), "2");
    // so a pure term cannot be made of it, and nothing false can be proved
    // by one that stops
    let void = "data Void\n\nboom : Void\nboom = Std.Collections.Array.getOrAbort (Std.Collections.Array.fromList Nil) 0\n";
    assert!(rejected(void).iter().any(|m| m.contains("effects not allowed")), "{:?}", rejected(void));
    let typed = "data Void\n\nf : () -> Void\nf u = (Std.Collections.Array.getOrAbort #[;] 0 : Void)\n\n1\n";
    assert!(!rejected(typed).is_empty());
    // the pure read wants a proof, which no index outside the array has
    let forged = "data Void\n\nboom : Void\nboom = Std.Collections.Array.atProved (Std.Collections.Array.fromList Nil) 0 (InBounds.InBounds So.Oh So.Oh)\n";
    assert!(rejected(forged).iter().any(|m| m.contains("mismatch")), "{:?}", rejected(forged));
    let oh = "data Void\n\nboom : Void\nboom = Std.Collections.Array.atProved (Std.Collections.Array.fromList Nil) 0 So.Oh\n";
    assert!(rejected(oh).iter().any(|m| m.contains("mismatch")), "{:?}", rejected(oh));
    // nor can a program declare the native again, with a type of its own
    for ty in [
        "arrayAt : {a : Type} -> (xs : [0..1] Array a) -> (i : Int) -> a",
        "arrayAt : {a : Type} -> (xs : [0..1] Array a) -> (i : Int) -> (ok : [0] ()) -> a",
        "marrayGet : {a : Type} -> Array a -> Int -> a",
        "arrayLen : {a : Type} -> (xs : [0..1] Array a) -> Void",
    ] {
        let src = format!("data Void\n\n@native\n{ty}\n\n1\n");
        assert_eq!(rejected(&src), ["@native is for Std"], "{src}");
    }
}

#[test]
fn an_array_is_made_of_a_list_in_one_pass_over_it() {
    // a list that is not written out: counted, then each element written
    // into place once, whatever the elements are held as
    let made = "made : {a : Type} -> List a -> Array a\nmade xs = Std.Collections.Array.fromList xs\n\n";
    assert_eq!(value_on_both(&format!("{made}Std.Collections.Array.length (made (Nil : List Int))")), "0");
    assert_eq!(value_on_both(&format!("{made}Std.Collections.Array.toList (made (7 :: Nil))")), "#[7]");
    assert_eq!(value_on_both(&format!("{made}Std.Collections.Array.toList (made (1 :: 2 :: 3 :: Nil))")), "#[1, 2, 3]");
    assert_eq!(value_on_both(&format!("{made}Std.Collections.Array.toList (made (0.5 :: 1.5 :: Nil))")), "#[0.5, 1.5]");
    assert_eq!(value_on_both(&format!("{made}Std.Collections.Array.toList (made (\"a\" :: \"b\" :: Nil))")), "#[\"a\", \"b\"]");
    assert_eq!(value_on_both(&format!("{made}Std.Collections.Array.toList (made ((1 :: Nil) :: Nil :: Nil))")), "#[#[1], #[]]");
    // and a long one in a moment: pushed one element at a time onto a
    // persistent array, which Glade copies on each push, 300000 elements
    // took minutes
    let long = "build : (i : [] Int) -> (acc : List Int) -> List Int ! Div\n\
                build i acc = if i >= 300000 then acc else build (i + 1) (i :: acc)\n\n\
                let xs = Std.Collections.Array.fromList (build 0 Nil) in Std.Collections.Array.getOrAbort xs 0 + Std.Collections.Array.getOrAbort xs 299999 + Std.Collections.Array.length xs\n";
    assert_eq!(value_on_both(long), "599999");
}

#[test]
fn a_bounds_proof_is_written_out_where_the_numbers_are() {
    let two = "two : (ok : [0] InBounds 1 3) -> Int\ntwo ok = 5\n\n";
    assert_eq!(value(&format!("{two}two (InBounds.InBounds So.Oh So.Oh)")), "5");
    // half of one, where half is known
    assert_eq!(value("from0 : (n : Int) -> (hi : [0] So (intLt 0 n)) -> InBounds 0 n\nfrom0 n hi = InBounds.InBounds So.Oh hi\n\n1"), "1");
    let past = "two : (ok : [0] InBounds 5 3) -> Int\ntwo ok = 5\n\ntwo (InBounds.InBounds So.Oh So.Oh)\n";
    assert_eq!(rejected(past), ["type mismatch"]);
    let unknown = "f : (n : Int) -> InBounds 0 n\nf n = InBounds.InBounds So.Oh So.Oh\n\n1\n";
    assert_eq!(rejected(unknown), ["type mismatch"]);
}

/// `g01` to `g07` of what an audit tried: a read, or a division, waiting
/// for its proof.
#[test]
fn what_waits_for_a_proof_does_nothing_until_it_has_one() {
    let part = "part : {b : Type} -> (ys : Array b) -> (d : b) -> (i : Int) -> (f : ((ok : [0] InBounds i (Std.Collections.Array.length ys)) -> b)) -> b\n\
                part ys d i f = case Std.Collections.Array.inBounds ys i of\n  Just ok -> f ok\n  Nothing -> d\n\n\
                xs : Array Int\nxs = #[10; 20; 30]\n\n";
    // the native, given all but the proof
    assert_eq!(value_on_both(&format!("{part}(part xs 0 2 (Std.Collections.Array.atProved xs 2), part xs 0 3 (Std.Collections.Array.atProved xs 3), part xs 0 (0 - 1) (Std.Collections.Array.atProved xs (0 - 1)))")), "(30, 0, 0)");
    // and held in a variable, on the way to one
    let held = "v : Int -> Int\nv i = let f = Std.Collections.Array.atProved xs i in case Std.Collections.Array.inBounds xs i of\n  Just ok -> f ok\n  Nothing -> 0 - 1\n\n";
    assert_eq!(value_on_both(&format!("{part}{held}(v 1, v 9)")), "(20, -1)");
    // a lambda of one
    let lambda = "via : Int -> Int\nvia i = part xs 7 i (\\(ok : [0] InBounds i (Std.Collections.Array.length xs)) -> Std.Collections.Array.atProved xs i ok)\n\n";
    assert_eq!(value_on_both(&format!("{part}{lambda}(via 1, via 3)")), "(20, 7)");
    // the element is whatever the array holds
    let floats = "fl : Array Float\nfl = #[1.5; 2.5]\n\nss : Array String\nss = #[\"a\"; \"bc\"]\n\n";
    assert_eq!(
        value_on_both(&format!("{part}{floats}(part fl 0.0 1 (Std.Collections.Array.atProved fl 1), part fl 0.0 2 (Std.Collections.Array.atProved fl 2), part ss \"none\" 1 (Std.Collections.Array.atProved ss 1), part ss \"none\" 2 (Std.Collections.Array.atProved ss 2))")),
        "(2.5, 0.0, \"bc\", \"none\")"
    );
    // anything else that needs a proof: a division, in a function or a
    // lambda, whose argument is all that is left
    let division = "app : (b : Bool) -> (h : ((p : [0] So b) -> Int)) -> Int\napp b h = case holds b of\n  Just p -> h p\n  Nothing -> 0 - 1\n\n\
                    by : (x : Int) -> (y : Int) -> (p : [0] So (y != 0)) -> Int\nby x y p = x / y\n\n";
    assert_eq!(value_on_both(&format!("{division}(app (2 != 0) (by 4 2), app (0 != 0) (by 4 0), app (0 != 0) (\\(p : [0] So (0 != 0)) -> 4 / 0))")), "(2, -1, -1)");
    // and one with an effect does it each time it is applied, not once
    // before
    let effect = "app : (h : [] ((p : [0] Int) -> Int ! Console)) -> Int ! Console\napp h = let u = writeOutput \"before \" in h 1 + h 2\n\n\
                  f : (p : [0] Int) -> Int ! Console\nf p = let u = writeOutput \"ran \" in 1\n\n";
    let said = printed(&format!("{effect}main : () -> () ! Eff\nmain () = let a = println (app f) in println (app (\\(p : [0] Int) -> let u = writeOutput \"lam \" in 1))\n"));
    assert_eq!(said, "before ran ran 2\nbefore lam lam 2\n");
}

#[test]
fn an_array_read_with_a_default_is_total_on_every_runtime() {
    let src = "xs : Array Int\nxs = #[4; 5]\n\nf : Int -> Int\nf i = Std.Collections.Array.getOr 9 xs i\n\ng : (h : Int -> Int) -> Int\ng h = h 0 * 100 + h (0 - 1) * 10 + h 1\n\n\
               (f 0, f 1, f 2, f (0 - 1), f (0 - 9223372036854775807 - 1), g (Std.Collections.Array.getOr 9 xs), Std.Collections.Array.getOr 9 xs (0 - 2), Std.Bytes.getOr 3 xs (0 - 1))";
    assert_eq!(value_on_both(src), "(4, 5, 9, 9, 9, 495, 9, 3)");
}

#[test]
fn the_pure_read_takes_a_proof_from_an_ordinary_comparison() {
    // `Array.inBounds` is the comparison a program makes anyway, `0 <= i`
    // and `i < Array.length xs`, and gives the proof in the branch where it holds
    let get = "get : {a : Type} -> (xs : Array a) -> (i : Int) -> Maybe a\nget xs i = case Std.Collections.Array.inBounds xs i of\n  Just ok -> Just (Std.Collections.Array.atProved xs i ok)\n  Nothing -> Nothing\n\n";
    assert_eq!(value(&format!("{get}(get #[10; 20; 30] 2, get #[10; 20; 30] 3, get #[10; 20; 30] (0 - 1))")), "(Just 30, Nothing, Nothing)");
    // a sum in a loop, pure, with no `Abort`
    let sum = "@terminating\nsumFrom : (xs : Array Int) -> (i : Int) -> (acc : Int) -> Int\nsumFrom xs i acc = case Std.Collections.Array.inBounds xs i of\n  Just ok -> sumFrom xs (i + 1) (acc + Std.Collections.Array.atProved xs i ok)\n  Nothing -> acc\n\n";
    assert_eq!(value(&format!("{sum}sumFrom #[1; 2; 3; 4] 0 0")), "10");
    // the proof is for that array and that index: another's is refused
    let index = "f : (xs : Array Int) -> (i : Int) -> Int\nf xs i = case Std.Collections.Array.inBounds xs i of\n  Just ok -> Std.Collections.Array.atProved xs (i + 1) ok\n  Nothing -> 0\n\n1\n";
    assert!(rejected(index).iter().any(|m| m.contains("mismatch")), "{:?}", rejected(index));
    let array = "f : (xs : Array Int) -> (ys : Array Int) -> (i : Int) -> Int\nf xs ys i = case Std.Collections.Array.inBounds xs i of\n  Just ok -> Std.Collections.Array.atProved ys i ok\n  Nothing -> 0\n\n1\n";
    assert!(rejected(array).iter().any(|m| m.contains("mismatch")), "{:?}", rejected(array));
}

#[test]
fn a_function_from_a_module_that_is_not_linear_fits_the_library() {
    // the library is linear, and its functions take another's at whatever
    // grades its arguments have: `map` and `all` generic in them, `foldr`
    // taking any
    let src = "use Std.Collections.List (map, foldr, all)\n\n\
               double : Int -> Int\ndouble n = n + n\n\n\
               (map double #[1, 2], foldr (\\x acc -> if x < acc then acc else x) 0 #[3, 1], all (\\x -> 0 < x + x) #[1])";
    assert_eq!(value(src), "(#[2, 4], 3, True)");
    let state = "use Std.State (State, get, put)\nuse Std.State as State\n\n\
                 bump : () -> Int ! State Int\nbump u = let n = get () in let v = put (n + n) in n\n\n\
                 State.run 4 bump";
    assert_eq!(value(state), "(4, 8)");
}

#[test]
fn mutable_arrays() {
    let m = "use Std.Collections.Mut.Array (MArray, new, write, read, readOr, tryRead, freeze, thaw, swap, modify, generate)\n\n";
    assert_eq!(value(&format!("{m}freeze (write (write (new 3 0) 0 7) 2 9)")), "#[7; 0; 9]");
    assert_eq!(value(&format!("{m}freeze (swap (thaw (generate 4 0 (\\(i : [] Int) -> i * 10))) 0 3)")), "#[30; 10; 20; 0]");
    assert_eq!(value(&format!("{m}freeze (modify (new 2 5) 1 (\\(x : [] Int) -> x + x))")), "#[5; 10]");
    // an index that is not one changes nothing
    assert_eq!(value(&format!("{m}(freeze (modify (new 2 5) 2 (\\(x : [] Int) -> x + x)), freeze (swap (new 2 5) 0 9))")), "(#[5; 5], #[5; 5])");
    // a read gives back the array, which is linear and must be used, and
    // the element boxed, to use as often as wanted
    assert_eq!(value(&format!("{m}case read (new 2 21) 1 of\n  (b, m2) -> let [x] = b in (x + x, freeze m2)")), "(42, #[21; 21])");
    assert_eq!(value(&format!("{m}case readOr 7 (new 2 21) 2 of\n  (b, m2) -> let [x] = b in (x, freeze m2)")), "(7, #[21; 21])");
    assert_eq!(value(&format!("{m}case tryRead (new 2 21) (0 - 1) of\n  (found, m2) -> (Std.Maybe.isJust found, freeze m2)")), "(False, #[21; 21])");
    // and, in a linear module, dropping the array is an error
    assert!(!rejected(&format!("@linear\n\n{m}case read (new 2 21) 1 of\n  (b, m2) -> let [x] = b in x + x")).is_empty());
    // `read` checks the index, and aborts outside the array; the runtime's
    // read, which does not, is the module's own, and a pure read of an
    // empty `MArray Void` cannot be written
    let out = pipeline::run(&format!("{m}main : () -> () ! Eff\nmain () = case read (new 2 21) 5 of\n  (b, m2) -> let [x] = b in let a = freeze m2 in println x\n"), &OPTS);
    assert!(out.diagnostics.is_empty(), "{:#?}", out.diagnostics);
    assert_eq!((out.evaluation, out.errors.as_str()), (Some(Evaluation::Exited(1)), "Mut.Array.read: index 5 out of bounds\n"));
    assert!(!rejected("use Std.Collections.Mut.Array (marrayGet)\n\n1\n").is_empty());
    let void = format!("{m}data Void\n\nboom : Void\nboom = case read (thaw (Std.Collections.Array.fromList Nil)) 0 of\n  (b, m2) -> let [x] = b in let a = freeze m2 in x\n");
    assert!(rejected(&void).iter().any(|e| e.contains("effects not allowed")), "{:?}", rejected(&void));
}

/// A `let`'s mutable array given to a binding after it in the same `let`
/// is used there, as much as in its body.
#[test]
fn a_mutable_array_used_by_the_next_binding_is_used() {
    let m = "use Std.Collections.Mut.Array (MArray, new, write, freeze)\n\ndata A = A (MArray Int)\n\n\
             unA : A -> MArray Int\nunA (A.A m) = m\n\n";
    let twice = format!("{m}let m = new 2 0\n    a = A.A m\nin (freeze (write (unA a) 0 1), freeze (write m 1 2))\n");
    assert!(rejected(&twice).iter().any(|e| e == "a linear value used more than once"), "{:?}", rejected(&twice));
    let once = format!("{m}let m = new 2 0\n    a = A.A m\nin freeze (write (unA a) 0 1)\n");
    assert_eq!(value(&once), "#[1; 0]");
}

/// A mutable array bound by a pattern, as a field whose type is a type
/// parameter (`Maybe a`, `(a, b)`, `Box a`), or a record's, or as all that is
/// matched, is linear there too: used once, as a variable bound any other
/// way is (TC2-01).
#[test]
fn a_mutable_array_bound_by_a_pattern_is_used_once() {
    let m = "use Std.Collections.Mut.Array (MArray, new, write, read, freeze)\nuse Std.Thunk (Thunk, delay, force)\n\n\
             data Box a = Box a\n\nuse Box.*\n\nrecord Held (a : Type) = { held : a, tag : Int }\n\n";
    let twice = [
        "go : () -> (Array Int, Array Int)\ngo u =\n  case Just (new 2 0) of\n    Just m -> (freeze (write m 0 1), freeze (write m 1 2))\n    Nothing -> (freeze (new 0 0), freeze (new 0 0))\n\ngo ()\n",
        "dup : (MArray Int, Int) -> (Array Int, Array Int)\ndup (m, n) = (freeze (write m 0 1), freeze (write m 1 2))\n\ndup (new 2 0, 5)\n",
        "go : () -> (Array Int, Array Int)\ngo u =\n  let b : Box (Thunk (MArray Int)) = Box (delay (\\v -> new 2 0))\n  in case b of Box t -> (freeze (write (force t) 0 1), freeze (write (force t) 1 2))\n\ngo ()\n",
        "let (m, n) = (new 2 0, 5) in (freeze (write m 0 1), freeze (write m 1 2))\n",
        "(\\(Box m) -> (freeze (write m 0 1), freeze (write m 1 2))) (Box (new 2 0))\n",
        "case Held { held = new 2 0, tag = 1 } of\n  Held { held = m, tag = t } -> (freeze (write m 0 1), freeze (write m 1 2))\n",
        "case read (new 2 21) 1 of\n  (b, m2) -> (freeze m2, freeze m2)\n",
        // inside another pattern, and in the rest of a list
        "case (Just (new 2 0), 1) of\n  (Just m, n) -> (freeze (write m 0 n), freeze m)\n  (Nothing, n) -> (freeze (new 0 0), freeze (new 0 0))\n",
        "go : List (MArray Int) -> (List (MArray Int), List (MArray Int))\ngo (x :: xs) = (xs, xs)\ngo Nil = (Nil, Nil)\n\n1\n",
        // under `with`, and in a local function's equations
        "go : Int -> (Array Int, Array Int)\ngo n with (new n 0, n)\n  go n | (m, k) = (freeze (write m 0 1), freeze m)\n\ngo 2\n",
        "go : Int -> (Array Int, Array Int)\ngo n = f (new 2 0, n)\n  where\n    f : (MArray Int, Int) -> (Array Int, Array Int)\n    f (m, k) = (freeze (write m 0 1), freeze m)\n\ngo 1\n",
        // all of what is matched, named, and a part of it beside
        "case new 2 0 of\n  m -> (freeze (write m 0 1), freeze m)\n",
        "case Just (new 2 0) of\n  Nothing -> (Nothing, Nothing)\n  m -> (m, m)\n",
        "case (new 2 0, 1) of\n  p@(m, n) -> (p, m)\n",
        // a function that holds one, which may be called once
        "hold : (m : [1] MArray Int) -> (u : ()) -> Array Int\nhold m u = freeze m\n\ncase (hold (new 2 0), 1) of\n  (f, n) -> (f (), f ())\n",
    ];
    for body in twice {
        let src = format!("{m}{body}");
        assert!(rejected(&src).iter().any(|e| e == "a linear value used more than once"), "{src}\n{:?}", rejected(&src));
    }
    // each used once is as it was
    assert_eq!(value(&format!("{m}case Just (new 2 0) of\n  Just m -> freeze (write m 0 1)\n  Nothing -> freeze (new 0 0)\n")), "#[1; 0]");
    assert_eq!(value(&format!("{m}let (m, n) = (new 2 0, 5) in freeze (write m 0 n)\n")), "#[5; 0]");
    assert_eq!(value(&format!("{m}case read (new 2 21) 1 of\n  (b, m2) -> let [x] = b in (x + x, freeze m2)\n")), "(42, #[21; 21])");
    assert_eq!(value(&format!("{m}case new 2 0 of\n  m -> freeze (write m 0 1)\n")), "#[1; 0]");
    // or not at all, and once in each alternative
    assert_eq!(value(&format!("{m}case (new 2 0, 3) of\n  (m, n) -> n + n\n")), "6");
    assert_eq!(value(&format!("{m}go : (MArray Int, Bool) -> Array Int\ngo (m, b) = if b then freeze (write m 0 1) else freeze m\n\ngo (new 2 0, True)\n")), "#[1; 0]");
    // what is beside it, of no linear type, is used as often as wanted
    assert_eq!(value(&format!("{m}case (Just (new 2 0), 3) of\n  (Just m, n) -> freeze (write m 0 (n + n))\n  (Nothing, n) -> freeze (new 0 0)\n")), "#[6; 0]");
}

#[test]
fn a_mutable_array_is_written_in_place() {
    // a million writes to an array of a million: a write that copied the
    // array would take hours, and the run would time out
    let m = "use Std.Collections.Mut.Array (MArray, new, write, freeze)\n\n\
             fill : (m : MArray Int) -> (i : Int) -> MArray Int ! Div\n\
             fill m i = if i == 1000000 then m else fill (write m i i) (i + 1)\n\n";
    assert_eq!(value(&format!("{m}Std.Collections.Array.getOrAbort (freeze (fill (new 1000000 0) 0)) 999999")), "999999");
}

/// `forEach` over each of Std's containers: `f` of every element, for what
/// it does, in the container's order (a map's, by key).
#[test]
fn for_each_does_what_it_is_given_to_each_element_in_order() {
    let y = "use Std.Yield (Yield, yield, collect)\n\
             use Std.Collections.List as L\nuse Std.Collections.Vector (Vector)\nuse Std.Collections.Vector as V\n\
             use Std.Collections.Array as A\nuse Std.Collections.Vec (Vec)\nuse Std.Collections.Vec as Vec\n\
             use Std.Collections.Tree as T\nuse Std.Collections.Set as Set\nuse Std.Collections.Map as Map\n\
             use Std.Collections.HashMap as H\nuse Std.Maybe as M\nuse Std.Num.Nat.Nat.*\n\n";
    let got = |e: &str| value(&format!("{y}collect (\\(u : ()) -> {e})\n"));
    assert_eq!(got("L.forEach (\\(x : Int) -> yield (x * 10)) #[1, 2, 3]"), "#[10, 20, 30]");
    assert_eq!(got("L.forEach (\\(x : Int) -> yield x) (Nil : List Int)"), "#[]");
    assert_eq!(got("M.forEach (\\(x : Int) -> yield x) (Just 4)"), "#[4]");
    assert_eq!(got("M.forEach (\\(x : Int) -> yield x) (Nothing : Maybe Int)"), "#[]");
    assert_eq!(got("V.forEach (\\(x : Int) -> yield x) (#[1, 2, 3] : Vector Int)"), "#[1, 2, 3]");
    assert_eq!(got("A.forEach (\\(x : Int) -> yield x) #[1; 2]"), "#[1, 2]");
    assert_eq!(got("Vec.forEach (\\(x : Int) -> yield x) (#[1, 2] : Vec (S (S Z)) Int)"), "#[1, 2]");
    assert_eq!(got("T.forEach (\\(x : Int) -> yield x) (T.fromList (5 :: 3 :: 8 :: Nil))"), "#[3, 5, 8]");
    assert_eq!(got("Set.forEach (\\(x : Int) -> yield x) (Set.fromList (5 :: 3 :: 8 :: 3 :: Nil))"), "#[3, 5, 8]");
    assert_eq!(
        got("Map.forEach (\\(k : Int) (v : String) -> yield (k, v)) (Map.fromList ((2, \"b\") :: (1, \"a\") :: Nil))"),
        "#[(1, \"a\"), (2, \"b\")]"
    );
    // a hash map's order is its hashes', so only what is visited is checked
    assert_eq!(
        value(&format!("{y}L.length (collect (\\(u : ()) -> H.forEach (\\(k : Int) (v : Int) -> yield (k + v)) (H.fromList ((1, 10) :: (2, 20) :: (3, 30) :: Nil))))\n")),
        "3"
    );
}

/// `Std.Num.Float`'s `min` and `max`, as IEEE 754-2019's `minimumNumber`
/// and `maximumNumber`: a number over a NaN, and `-0.0` below `0.0`.
#[test]
fn float_min_and_max_prefer_a_number_and_order_the_zeros() {
    let f = "use Std.Num.Float as F\n\nnan : Float\nnan = 0.0 / 0.0\n\nnegZero : Float\nnegZero = 0.0 * (0.0 - 1.0)\n\n";
    let all = |e: &str| value(&format!("{f}{e}\n"));
    assert_eq!(all("(F.min 1.0 2.0 == 1.0, F.min 2.0 1.0 == 1.0, F.max 1.0 2.0 == 2.0, F.max (0.0 - 3.0) 2.5 == 2.5)"), "(True, True, True, True)");
    assert_eq!(all("(F.min nan 1.0 == 1.0, F.min 1.0 nan == 1.0, F.max nan 1.0 == 1.0, F.max 1.0 nan == 1.0)"), "(True, True, True, True)");
    assert_eq!(all("(F.isNaN (F.min nan nan), F.isNaN (F.max nan nan))"), "(True, True)");
    // the sign of a zero, by which infinity one over it is
    assert_eq!(all("(1.0 / F.min 0.0 negZero < 0.0, 1.0 / F.min negZero 0.0 < 0.0, 1.0 / F.max 0.0 negZero > 0.0, 1.0 / F.max negZero 0.0 > 0.0)"), "(True, True, True, True)");
}

/// `min` and `max` for the integers of each width, through `Std.Cmp`'s
/// `Ord`, and for `Fin n`, whose answer is below `n` still.
#[test]
fn every_integer_type_has_min_and_max() {
    let c = "use Std.Cmp (min, max, clamp)\nuse Std.Num.Fin (Fin, toInt)\nuse Std.Num.Fin.Fin.*\nuse Std.Num.Fin as Fin\n\n";
    let all = |e: &str| value(&format!("{c}{e}\n"));
    assert_eq!(all("(min (3 : Int8) 4, max (200 : UInt8) 7, clamp (0 : Int32) 10 42, min (5 : UInt64) 6)"), "(3, 200, 10, 5)");
    assert_eq!(all("(toInt (Fin.min (FS (FS FZ) : Fin 3) (FS FZ)), toInt (Fin.max (FS (FS FZ) : Fin 3) (FS FZ)), toInt (Fin.min (FZ : Fin 3) FZ))"), "(1, 2, 0)");
}

#[test]
fn rrb_vectors() {
    let v = "use Std.Collections.Vector (Vector, fromList, toList, len, get, set, pushBack, pushFront, popBack, popFront, append, take, drop, map, filter, foldl, reverse, range, sum, maximum, empty, isEmpty, splitAt, zip, concat, takeWhile)\n\n\
             big : (n : [] Int) -> Vector Int\nbig n = foldl (\\(v : [] Vector Int) (x : [] Int) -> pushBack v x) empty (range 0 n)\n\n\
             front : (n : [] Int) -> Vector Int\nfront n = foldl (\\(v : [] Vector Int) (x : [] Int) -> pushFront v x) empty (range 0 n)\n\n";
    assert_eq!(value(&format!("{v}toList (fromList #[1, 2, 3])")), "#[1, 2, 3]");
    assert_eq!(value(&format!("{v}get (fromList #[1, 2, 3]) 3")), "Nothing");
    // past one chunk, so into the tree, at both ends
    assert_eq!(value(&format!("{v}len (big 200)")), "200");
    assert_eq!(value(&format!("{v}get (big 200) 137")), "Just 137");
    assert_eq!(value(&format!("{v}get (front 200) 0")), "Just 199");
    assert_eq!(value(&format!("{v}get (front 200) 199")), "Just 0");
    assert_eq!(value(&format!("{v}get (set (big 200) 100 7) 100")), "Just 7");
    assert_eq!(value(&format!("{v}len (popBack (big 100))")), "99");
    assert_eq!(value(&format!("{v}get (popFront (big 100)) 0")), "Just 1");
    assert_eq!(value(&format!("{v}sum (append (big 50) (big 50))")), "2450");
    assert_eq!(value(&format!("{v}sum (take (big 100) 10) + sum (drop (big 100) 10)")), "4950");
    assert_eq!(value(&format!("{v}toList (map (\\(x : [] Int) -> x * 2) (fromList #[1, 2, 3]))")), "#[2, 4, 6]");
    assert_eq!(value(&format!("{v}len (filter (\\(x : [] Int) -> x % 2 == 0) (big 100))")), "50");
    assert_eq!(value(&format!("{v}get (reverse (big 100)) 0")), "Just 99");
    assert_eq!(value(&format!("{v}maximum (fromList #[1, 3, 2])")), "Just 3");
    // emptied, a vector is the empty vector, whichever way
    assert_eq!(value(&format!("{v}isEmpty (popBack (fromList #[1]))")), "True");
    assert_eq!(value(&format!("{v}isEmpty (drop (fromList #[1, 2]) 2)")), "True");
    assert_eq!(value(&format!("{v}toList (takeWhile (\\(x : [] Int) -> x < 3) (fromList #[1, 2, 3, 1]))")), "#[1, 2]");
    assert_eq!(value(&format!("{v}toList (concat (fromList #[fromList #[1, 2], fromList #[3]]))")), "#[1, 2, 3]");
}

#[test]
fn a_vector_is_drained_from_either_end() {
    // each length a shape of its own: a buffer and no tree, whole chunks,
    // a chunk more. Every element comes out, in order, once
    let drained = "use Std.Collections.Vector as V\nuse Std.Collections.Vector (Vector)\n\n\
                   front : (v : Vector Int) -> (i : Int) -> Bool ! Div\n\
                   front v i = case V.get v 0 of\n  Nothing -> V.len v == 0 and i == 0\n  Just x -> x == 100 - i and V.len v == i and front (V.popFront v) (i - 1)\n\n\
                   back : (v : Vector Int) -> (i : Int) -> Bool ! Div\n\
                   back v i = case V.last v of\n  Nothing -> V.len v == 0 and i == 0\n  Just x -> x == 99 + i and V.len v == i and back (V.popBack v) (i - 1)\n\n\
                   both : Int -> Bool ! Div\nboth n = front (V.range (100 - n) 100) n and back (V.range 100 (100 + n)) n\n\n\
                   (both 1, both 32, both 33, both 64, both 65, both 70, both 100, both 1100)";
    assert_eq!(value_on_both(drained), "(True, True, True, True, True, True, True, True)");
}

#[test]
fn a_vector_four_levels_deep() {
    // past 32 * 32 * 32 elements the tree is four levels high: pushed onto
    // at either end, read, written, mapped, built at once and drained, a
    // level lost each time the root is left one child
    let v = "use Std.Collections.Vector as V\nuse Std.Collections.Vector (Vector)\nuse Std.Collections.Array as A\n\n\
             @terminating\nback : (i : Int) -> (n : Int) -> (v : Vector Int) -> Vector Int\n\
             back i n v\n  | i < n = back (i + 1) n (V.pushBack v i)\n  | otherwise = v\n\n\
             @terminating\nfront : (i : Int) -> (n : Int) -> (v : Vector Int) -> Vector Int\n\
             front i n v\n  | i < n = front (i + 1) n (V.pushFront v (0 - 1 - i))\n  | otherwise = v\n\n\
             @terminating\nreads : (v : Vector Int) -> (i : Int) -> (acc : Bool) -> Bool\n\
             reads v i acc\n  | i < V.len v = reads v (i + 1) (acc and V.get v i == Just (i - 20000))\n  | otherwise = acc\n\n\
             @terminating\ndrain : (v : Vector Int) -> (n : Int) -> (acc : Int) -> Int\n\
             drain v n acc\n  | n == 0 = acc\n  | otherwise = drain (V.popFront (V.popBack v)) (n - 1) (acc + V.getOr 0 v 0 + V.getOr 0 v (V.len v - 1))\n\n\
             both : Vector Int\nboth = front 0 20000 (back 0 40000 V.empty)\n\n";
    assert_eq!(value_on_both(&format!("{v}(V.len both, reads both 0 True)")), "(60000, True)");
    assert_eq!(value_on_both(&format!("{v}(V.get (V.set both 59999 7) 59999, V.get (V.set both 3 7) 3, V.get (V.set both 30000 7) 30000)")), "(Just 7, Just 7, Just 7)");
    assert_eq!(value_on_both(&format!("{v}V.toArray (V.map (\\(x : Int) -> x * 2) both) == V.toArray (V.fromArray (A.map (\\(x : Int) -> x * 2) (V.toArray both)))")), "True");
    assert_eq!(value_on_both(&format!("{v}V.equalBy (\\(x : Int) (y : Int) -> x == y) (V.range (0 - 20000) 40000) both")), "True");
    // drained from both ends to a single chunk, each element seen once
    assert_eq!(value_on_both(&format!("{v}(drain both 29990 0, V.toList (V.popFront (V.popBack (V.range 0 3))))")), "(599770010, #[1])");
}

#[test]
fn either_sorting_and_comparing() {
    let e = "use Std.Either (Either, either, partitionEithers, lefts)\nuse Std.Either.Either.*\n\n";
    assert_eq!(value(&format!("{e}either (\\(n : Int) -> n + 1) (\\(m : Int) -> m * 2) (Left 41 : Either Int Int)")), "42");
    assert_eq!(value(&format!("{e}lefts #[Left 1, Right \"a\", Left 2]")), "#[1, 2]");
    let s = "use Std.Sort (sort, isSorted)\nuse Std.Sort as Sort\n\n";
    assert_eq!(value(&format!("{s}sort #[5, 3, 9, 1, 3]")), "#[1, 3, 3, 5, 9]");
    assert_eq!(value(&format!("{s}Sort.descending #[5, 3, 9]")), "#[9, 5, 3]");
    assert_eq!(value(&format!("{s}isSorted (sort #[4, 2, 8, 6])")), "True");
    assert_eq!(value(&format!("{s}Sort.array #[3; 1; 2]")), "#[1; 2; 3]");
    assert_eq!(value("Std.Cmp.lexicographic Std.Num.Int.compare #[1, 2] #[1, 3]"), "Less");
}

#[test]
fn characters_are_their_own_type() {
    assert_eq!(value("'a'"), "'a'");
    assert_eq!(value("#['\\'', '\"', '\\n', 'é']"), "#['\\'', '\"', '\\n', 'é']");
    assert_eq!(value("(Std.Char.code 'A', Std.Char.fromCode 955)"), "(65, 'λ')");
    // matched as literals are, by their code points
    let kind = "kind : (c : Char) -> String\nkind 'a' = \"a\"\nkind '\\n' = \"newline\"\nkind c = \"other\"\n\n";
    assert_eq!(value(&format!("{kind}(kind 'a', kind '\\n', kind 'z')")), "(\"a\", \"newline\", \"other\")");
    // and a code point that is no character stops the program
    let out = pipeline::run("Std.Char.fromCode 55296", &OPTS);
    assert_eq!(out.evaluation, Some(Evaluation::Stopped("charFromCode: 55296 is not a Unicode scalar value".into())));
}

#[test]
fn strings_are_taken_apart_by_bytes_and_characters() {
    let s = "use Std.String (byteLength, slice, byteAt, indexOf, split, words, lines, trim, toInt, toUpper, startsWith, endsWith, contains, chars, fromChars, charLength, charAt, equal, compare, join, repeat)\n\n";
    assert_eq!(value(&format!("{s}(byteLength \"héllo\", charLength \"héllo\")")), "(6, 5)");
    assert_eq!(value(&format!("{s}(slice \"hello\" 1 3, slice \"héllo\" 0 2, byteAt \"é\" 1, byteAt \"a\" 3)")), "(\"el\", \"h\u{fffd}\", Just 169, Nothing)");
    assert_eq!(value(&format!("{s}(indexOf \"l\" \"hello\", indexOf \"z\" \"hello\", contains \"ell\" \"hello\")")), "(Just 2, Nothing, True)");
    assert_eq!(value(&format!("{s}(startsWith \"he\" \"hello\", endsWith \"lo\" \"hello\", startsWith \"hello!\" \"hello\")")), "(True, True, False)");
    assert_eq!(value(&format!("{s}split \",\" \"a,b,,c\"")), "#[\"a\", \"b\", \"\", \"c\"]");
    assert_eq!(value(&format!("{s}words \"  hello   world\\tagain \"")), "#[\"hello\", \"world\", \"again\"]");
    assert_eq!(value(&format!("{s}lines \"one\\ntwo\\n\"")), "#[\"one\", \"two\"]");
    assert_eq!(value(&format!("{s}(trim \"  x  \", toUpper \"Hello, é!\")")), "(\"x\", \"HELLO, é!\")");
    assert_eq!(value(&format!("{s}(toInt \"-42\", toInt \"4x\", toInt \"-\")")), "(Just -42, Nothing, Nothing)");
    // the greatest and least `Int`, and nothing past them: a number no `Int`
    // holds is `Nothing`, not what it wraps round to
    assert_eq!(value(&format!("{s}(toInt \"9223372036854775807\", toInt \"-9223372036854775808\", toInt \"0009\", toInt \"-0\")")), "(Just 9223372036854775807, Just -9223372036854775808, Just 9, Just 0)");
    assert_eq!(value(&format!("{s}(toInt \"9223372036854775808\", toInt \"-9223372036854775809\", toInt \"18446744073709551696\", toInt \"99999999999999999999999\")")), "(Nothing, Nothing, Nothing, Nothing)");
    assert_eq!(value(&format!("{s}(charAt \"héllo\" 1, fromChars (chars \"round trip é\"))")), "(Just 'é', \"round trip é\")");
    assert_eq!(value(&format!("{s}(equal \"a\" \"a\", compare \"apple\" \"apricot\", join \"-\" #[\"a\", \"b\"], repeat \"ab\" 3)")), "(True, Less, \"a-b\", \"ababab\")");
    let c = "use Std.Char (isDigit, isSpace, isAlpha, toUpper, digitToInt, hexDigitToInt, fromCodeSafe)\n\n";
    assert_eq!(value(&format!("{c}(isDigit '7', isSpace '\\t', isAlpha 'é', toUpper 'q', digitToInt '9', hexDigitToInt 'F', fromCodeSafe 55296)")), "(True, True, False, 'Q', Just 9, Just 15, Nothing)");
}

#[test]
fn files_and_the_process() {
    assert_eq!(printed("main : () -> () ! {Fs, Console}\nmain () = writeLine (Std.Fs.readToStringOr \"none\" \"/no/such/file\")"), "none\n");
    assert_eq!(printed("main : () -> () ! {Process, Console}\nmain () = println (Std.Process.argCount ())"), "0\n");
}

#[test]
fn ord_compares_and_min_and_max_choose() {
    let c = "use Std.Cmp (Ord, compare, min, max, clamp)\nuse Std.Num.Nat (Nat, fromInt, toInt)\nuse Std.Ordering.Ordering.*\n\n";
    // `compare` from `<`, at the prelude's types, and Nat's own
    assert_eq!(value(&format!("{c}(compare 1 2, compare \"b\" \"a\", compare 'c' 'c', compare (fromInt 3) (fromInt 2))\n")), "(Less, Greater, Equal, Greater)");
    assert_eq!(value(&format!("{c}(min 3 9, max \"a\" \"b\", clamp 0 10 42, toInt (max (fromInt 2) (fromInt 5)))\n")), "(3, \"b\", 10, 5)");
    // and Nat's `==` and `<`
    assert_eq!(value(&format!("{c}(fromInt 4 == fromInt 4, fromInt 1 < fromInt 2)\n")), "(True, True)");
}

#[test]
fn a_std_value_only_a_solved_argument_carries_still_links_std() {
    // `n` is used at run time, and is `S Z` only by what unification solved
    // it with: the program mentions Std nowhere else (it was linked without
    // Std, and its Cut named a constructor that was not there)
    let src = "use Std.Num.Nat (Nat)\nuse Std.Num.Nat.Nat.*\n\n\
               data Is : Nat -> Type where\n  It : Is (S Z)\n\n\
               pick : {n : [] Nat} -> Is n -> Nat\npick {n} _ = n\n\npick Is.It\n";
    assert_eq!(value(src), "1");
}

/// Maps and sets, and an order other than the usual one, for `Int`.
const ORDERED: &str = "use Std.Collections.Map (Map, MapBy)\nuse Std.Collections.Map as Map\n\
                       use Std.Collections.Set (Set, SetBy)\nuse Std.Collections.Set as Set\n\
                       use Std.Cmp (Ord, compare)\nuse Std.Collections.Vector as V\n\n\
                       instance down : Ord Int where\n  compare x y = compare y x\n\n";

#[test]
fn maps_keep_their_keys_in_order() {
    let m = "m : Map String Int\nm = Map.fromList ((\"b\", 2) :: (\"a\", 1) :: (\"c\", 3) :: Nil)\n\n";
    assert_eq!(
        value(&format!("{ORDERED}{m}(Map.toList m, Map.lookup \"b\" m, Map.lookup \"z\" m, Map.size m, Map.member \"c\" m)\n")),
        "(#[(\"a\", 1), (\"b\", 2), (\"c\", 3)], Just 2, Nothing, 3, True)"
    );
    // replaced, not duplicated; deleted; changed in place
    assert_eq!(
        value(&format!(
            "{ORDERED}{m}(Map.toList (Map.insert \"a\" 9 m), Map.toList (Map.delete \"b\" m), \
             Map.toList (Map.adjust \"c\" (\\v -> v * 10) m), Map.toList (Map.insertWith (\\new old -> new + old) \"a\" 5 m))\n"
        )),
        "(#[(\"a\", 9), (\"b\", 2), (\"c\", 3)], #[(\"a\", 1), (\"c\", 3)], \
         #[(\"a\", 1), (\"b\", 2), (\"c\", 30)], #[(\"a\", 6), (\"b\", 2), (\"c\", 3)])"
    );
    assert_eq!(
        value(&format!("{ORDERED}{m}(V.toList (Map.keys m), V.toList (Map.values m), Map.minEntry m, Map.maxEntry m, Map.getOr 0 \"q\" m)\n")),
        "(#[\"a\", \"b\", \"c\"], #[1, 2, 3], Just (\"a\", 1), Just (\"c\", 3), 0)"
    );
}

#[test]
fn a_map_keeps_the_order_it_was_built_with_in_its_type() {
    let d = "d : MapBy Int down String\nd = Map.insert @{down} 1 \"a\" (Map.insert @{down} 2 \"b\" (Map.empty @{down}))\n\n";
    // its keys in its order, and its own order used to look in it: what it
    // is is said by its type, whether or not the key's type is known first
    assert_eq!(value(&format!("{ORDERED}{d}(Map.toList d, Map.lookup 1 d, Map.lookup (1 : Int) d)\n")), "(#[(2, \"b\"), (1, \"a\")], Just \"a\", Just \"a\")");
    // and what wants a map in the usual order does not take it
    let usual = "count : Map Int String -> Int\ncount m = Map.size m\n\n";
    assert!(rejected(&format!("{ORDERED}{d}{usual}count d\n")).iter().any(|e| e == "type mismatch"));
}

#[test]
fn sets_hold_each_value_once_in_order() {
    let s = "a : Set Int\na = Set.fromList (3 :: 1 :: 2 :: 1 :: Nil)\n\nb : Set Int\nb = Set.fromList (3 :: 4 :: Nil)\n\n";
    assert_eq!(
        value(&format!(
            "{ORDERED}{s}(Set.toList a, Set.size a, Set.member 2 a, Set.toList (Set.union a b), Set.toList (Set.diff a b), \
             Set.toList (Set.intersect a b), Set.subset (Set.fromList (1 :: Nil)) a, Set.minElem a, Set.maxElem (Set.delete 3 a))\n"
        )),
        "(#[1, 2, 3], 3, True, #[1, 2, 3, 4], #[1, 2], #[3], True, Just 1, Just 2)"
    );
    assert_eq!(value(&format!("{ORDERED}Set.toList (Set.fromList @{{down}} (1 :: 3 :: 2 :: Nil))\n")), "#[3, 2, 1]");
}

/// `LawfulOrd`: `Nat`'s order with its laws proved, used where only the
/// laws give what a function claims, and an instance that claims laws it
/// does not prove refused.
#[test]
fn a_lawful_order_proves_its_laws() {
    let header = "use Std.Num.Nat (Nat)\nuse Std.Num.Nat.Nat.*\nuse Std.Num.Nat as N\n\
                  use Std.Cmp (Ord, LawfulOrd, compare, compareEqual, ordOf)\nuse Std.Eq (Eq)\nuse Std.Eq.Eq.*\n\
                  use Std.Ordering.Ordering.*\n\n";
    let same = "same : {a : Type} -> {auto o : Ord a} -> {auto l : LawfulOrd a o} -> (x : a) -> (y : a) -> Eq (compare @{o} x y) Equal -> Eq x y\n\
                same x y p = compareEqual x y p\n\n\
                two : Eq (S (S Z)) (S (S Z))\ntwo = same (S (S Z)) (S (S Z)) Refl\n\n\
                below : Eq (compare Z (S (S Z))) Less\nbelow = N.compareTrans Z (S Z) (S (S Z)) Refl Refl\n\n";
    assert_eq!(value(&format!("{header}{same}compare (S (S Z)) (S Z)\n")), "Greater");
    // `Int`'s comparison is a native, so nothing proves its laws
    let int = "instance LawfulOrd Int (ordOf Int) where\n  compareSelf x = Refl\n  compareFlip x y = Refl\n  \
               compareTrans x y z p q = q\n  compareEqual x y p = Refl\n\n";
    assert!(rejected(&format!("{header}{int}1\n")).iter().any(|e| e == "type mismatch"));
}

const HASHED: &str = "use Std.Collections.HashMap (HashMap, HashMapBy)\nuse Std.Collections.HashMap as HashMap\n\
                      use Std.Collections.List as L\nuse Std.Collections.Vector as V\nuse Std.Sort (sort)\n\
                      use Std.Hash (Hash, hash)\n\n\
                      instance same : Hash Int where\n  hash x = 12345\n\n\
                      sample : HashMap String Int\nsample = HashMap.fromList ((\"one\", 1) :: (\"two\", 2) :: (\"three\", 3) :: Nil)\n\n";

#[test]
fn an_array_is_a_key_as_a_list_is() {
    let src = "use Std.Collections.HashMap as HashMap\nuse Std.Hash (hash)\n\n\
               (hash #[1; 2] == hash (Std.Collections.Array.fromList (1 :: 2 :: Nil)), hash #[1; 2] == hash #[2; 1], \
               HashMap.lookup #[\"a\"; \"b\"] (HashMap.fromList ((#[\"a\"; \"b\"], 1) :: (#[\"b\"; \"a\"], 2) :: Nil)))\n";
    assert_eq!(value(src), "(True, False, Just 1)");
}

#[test]
fn hash_maps_find_what_was_put_in() {
    assert_eq!(
        value(&format!(
            "{HASHED}(HashMap.lookup \"two\" sample, HashMap.lookup \"four\" sample, HashMap.member \"one\" sample, \
             HashMap.getOr 0 \"four\" sample, HashMap.size sample)\n"
        )),
        "(Just 2, Nothing, True, 0, 3)"
    );
    // replaced rather than duplicated, the old map untouched; deleted
    assert_eq!(
        value(&format!(
            "{HASHED}(HashMap.lookup \"one\" (HashMap.insert \"one\" 100 sample), HashMap.size (HashMap.insert \"one\" 100 sample), \
             HashMap.lookup \"one\" sample, HashMap.lookup \"two\" (HashMap.delete \"two\" sample), HashMap.size (HashMap.delete \"two\" sample), \
             HashMap.size (HashMap.delete \"nine\" sample), HashMap.isEmpty (HashMap.delete \"one\" (HashMap.singleton \"one\" 1)))\n"
        )),
        "(Just 100, 3, Just 1, Nothing, 2, 3, True)"
    );
    // changed in place, and whole maps
    assert_eq!(
        value(&format!(
            "{HASHED}(HashMap.lookup \"one\" (HashMap.adjust \"one\" (\\v -> v + 1) sample), \
             HashMap.lookup \"one\" (HashMap.insertWith (\\new old -> new + old) \"one\" 10 sample), \
             HashMap.lookup \"nine\" (HashMap.alter (\\o -> Just 9) \"nine\" sample), HashMap.member \"one\" (HashMap.alter (\\o -> Nothing) \"one\" sample), \
             sort (V.toList (HashMap.values sample)), HashMap.foldl (\\acc k v -> acc + v) 0 sample, HashMap.lookup \"two\" (HashMap.map (\\v -> v * 10) sample), \
             HashMap.size (HashMap.filter (\\k v -> v > 1) sample), V.len (HashMap.toVec sample))\n"
        )),
        "(Just 2, Just 11, Just 9, False, #[1, 2, 3], 6, Just 20, 2, 3)"
    );
    let u = "u : HashMap String Int\nu = HashMap.union sample (HashMap.fromList ((\"two\", 22) :: (\"four\", 4) :: Nil))\n\n";
    assert_eq!(value(&format!("{HASHED}{u}(HashMap.size u, HashMap.lookup \"two\" u)\n")), "(4, Just 22)");
}

#[test]
fn a_hash_map_grows_and_shrinks_through_its_levels() {
    // two thousand keys is several levels deep
    let full = "full : HashMap Int Int\nfull = V.foldl (\\m i -> HashMap.insert i (i * i) m) HashMap.empty (V.range 0 2000)\n\n\
                half : HashMap Int Int\nhalf = V.foldl (\\m i -> HashMap.delete (i * 2) m) full (V.range 0 1000)\n\n";
    assert_eq!(
        value(&format!(
            "{HASHED}{full}(HashMap.size full, V.all (\\i -> HashMap.lookup i full == Just (i * i)) (V.range 0 2000), HashMap.lookup 2000 full, \
             HashMap.size half, V.all (\\i -> HashMap.member i half == (i % 2 == 1)) (V.range 0 2000))\n"
        )),
        "(2000, True, Nothing, 1000, True)"
    );
    // the same entries, the same shape: built forwards, backwards, or with
    // keys added and taken away again, the fold's order is the same
    let shapes = "forwards : HashMap Int Int\nforwards = V.foldl (\\m i -> HashMap.insert i i m) HashMap.empty (V.range 0 300)\n\n\
                  backwards : HashMap Int Int\nbackwards = V.foldl (\\m i -> HashMap.insert (299 - i) (299 - i) m) HashMap.empty (V.range 0 300)\n\n\
                  detour : HashMap Int Int\ndetour = V.foldl (\\m i -> HashMap.delete (i + 1000) m) (V.foldl (\\m i -> HashMap.insert (i + 1000) 0 m) forwards (V.range 0 300)) (V.range 0 300)\n\n";
    assert_eq!(
        value(&format!("{HASHED}{shapes}(HashMap.toList forwards == HashMap.toList backwards, HashMap.toList forwards == HashMap.toList detour)\n")),
        "(True, True)"
    );
}

#[test]
fn collections_hash_compare_and_show_where_their_elements_do() {
    // a vector, a map, a set, a hash map, a tree, an `Either` and a `Result`
    // each have a `Hash` (and an `==` and a `debug`) when what they hold
    // does: equal ones, however they were built, hash alike, as a `HashMap`
    // keyed by them needs
    let src = "use Std.Collections.Vector as V\nuse Std.Collections.Vector (Vector)\nuse Std.Collections.Map as M\n\
               use Std.Collections.Set as S\nuse Std.Collections.HashMap as H\nuse Std.Collections.HashMap (HashMap)\n\
               use Std.Collections.Tree as T\nuse Std.Either (Either)\nuse Std.Either.Either.*\nuse Std.Hash (Hash, hash)\n\n\
               same : {a : Type} -> {auto h : Hash a} -> a -> a -> (Bool, Bool)\nsame x y = (x == y, hash x == hash y)\n\n\
               names : HashMap (Vector String) Int\nnames = H.insert (V.fromList #[\"a\", \"b\"]) 1 H.empty\n\n";
    assert_eq!(
        value_on_both(&format!(
            "{src}#[same (V.fromList #[\"a\", \"b\"]) (V.pushBack (V.fromList #[\"a\"]) \"b\"), \
             same (M.fromList #[(1, \"one\"), (2, \"two\")]) (M.insert 1 \"one\" (M.insert 2 \"two\" M.empty)), \
             same (S.fromList #[3, 1, 2]) (S.insert 2 (S.fromList #[1, 3])), \
             same (H.fromList #[(\"x\", 1), (\"y\", 2)]) (H.fromList #[(\"y\", 2), (\"x\", 1)]), \
             same (T.fromList #[2, 1, 3]) (T.fromList #[1, 2, 3]), \
             same (Left 3 : Either Int String) (Left 3), same (Ok 1 : Result String Int) (Ok 1)]\n"
        )),
        "#[(True, True), (True, True), (True, True), (True, True), (True, True), (True, True), (True, True)]"
    );
    // unequal ones are told apart, and a vector is a hash map's key
    assert_eq!(
        value(&format!(
            "{src}(M.fromList #[(1, 2)] == M.fromList #[(1, 3)], S.fromList #[1] == S.fromList #[1, 2], \
             H.fromList #[(\"x\", 1)] == H.fromList #[(\"x\", 2)], H.fromList #[(\"x\", 1)] == H.fromList #[(\"x\", 1), (\"y\", 1)], \
             (Left 1 : Either Int Int) == Right 1, H.lookup (V.fromList #[\"a\", \"b\"]) names, H.lookup (V.fromList #[\"b\"]) names)\n"
        )),
        "(False, False, False, False, False, Just 1, Nothing)"
    );
    assert_eq!(
        value(&format!(
            "{src}(debug (M.fromList #[(1, \"one\")]), debug (S.fromList #[2, 1]), debug (H.fromList #[(\"x\", 1)]), debug (Right True : Either Int Bool))\n"
        )),
        "(\"Map.fromList #[(1, \\\"one\\\")]\", \"Set.fromList #[1, 2]\", \"HashMap.fromList #[(\\\"x\\\", 1)]\", \"Right True\")"
    );
}

#[test]
fn keys_whose_hashes_collide_are_told_apart_and_the_hash_is_in_the_type() {
    // every key hashed to one number by an instance of its own: a collision
    // node, searched with `==`, collapsed again as keys go
    let m = "m : HashMapBy Int same Int\nm = V.foldl (\\acc i -> HashMap.insert @{same} i (i * 10) acc) (HashMap.empty @{same}) (V.range 0 5)\n\n\
             few : HashMapBy Int same Int\nfew = V.foldl (\\acc i -> HashMap.delete @{same} i acc) m (V.range 1 5)\n\n";
    assert_eq!(
        value(&format!(
            "{HASHED}{m}(HashMap.size m, V.toList (V.map (\\i -> HashMap.lookup i m) (V.range 0 5)), HashMap.lookup 9 m, \
             HashMap.lookup 3 (HashMap.insert @{{same}} 3 99 m), HashMap.size (HashMap.insert @{{same}} 3 99 m), HashMap.size few, HashMap.toList few)\n"
        )),
        "(5, #[Just 0, Just 10, Just 20, Just 30, Just 40], Nothing, Just 99, 5, 1, #[(0, 0)])"
    );
    // and what wants a map hashed the usual way does not take it
    let usual = "count : HashMap Int Int -> Int\ncount h = HashMap.size h\n\n";
    assert!(rejected(&format!("{HASHED}{m}{usual}count m\n")).iter().any(|e| e == "type mismatch"));
}

const RANDOM: &str = "use Std.Random (withSeed, withSeedFrom, between, step, seed, shuffle, choose, nextFloat)\n\
                      use Std.Collections.Vector as V\nuse Std.Collections.Vector (Vector)\nuse Std.Tuple (snd)\n\n";

#[test]
fn a_seed_gives_the_same_numbers_on_every_engine() {
    // the same seeds give the same numbers: the same SplitMix64 on every
    // engine
    assert_eq!(
        value(&format!(
            "{RANDOM}(withSeed 42 (\\u -> between 1 7), step (seed 42), V.toList (withSeed 11 (\\u -> shuffle (V.range 1 6))), \
             withSeed 9 (\\u -> nextFloat ()))\n"
        )),
        "(1, (-5014216602933006456, -7046029254386353088), #[5, 1, 3, 2, 4], 0.6823627349789958)"
    );
}

#[test]
fn random_numbers_keep_to_their_ranges_and_runs_repeat() {
    assert_eq!(
        value(&format!(
            "{RANDOM}(withSeed 7 (\\u -> V.toList (V.map (\\i -> between 0 1000) (V.range 0 3))) == withSeed 7 (\\u -> V.toList (V.map (\\i -> between 0 1000) (V.range 0 3))), \
             withSeed 1 (\\u -> between 0 1000000) == withSeed 2 (\\u -> between 0 1000000), \
             withSeed 4 (\\u -> let n = between (0 - 10) 0 in if n < 0 then (0 - 10) <= n else False), \
             withSeed 1 (\\u -> between 5 5), withSeed 1 (\\u -> between 5 1), \
             withSeed 3 (\\u -> choose (V.range 0 0)), V.sum (withSeed 11 (\\u -> shuffle (V.range 1 6))), \
             snd (withSeedFrom 42 (\\u -> between 0 9)) == seed 42)\n"
        )),
        "(True, False, True, 5, 5, Nothing, 15, False)"
    );
}

/// A seeded draw over a span wider than an `Int` holds, from the least
/// `Int` to the greatest or nearly, falls anywhere in it, not at one end.
#[test]
fn a_seeded_draw_spans_the_widest_ranges() {
    let src = format!(
        "{RANDOM}least : Int\nleast = 0 - 9223372036854775807 - 1\n\nmost : Int\nmost = 9223372036854775807\n\n\
         lo : Int\nlo = 0 - 4611686018427387904\n\nhi : Int\nhi = 6917529027641081856\n\n\
         draws : (a : [] Int) -> (b : [] Int) -> Vector Int ! Random\ndraws a b = V.map (\\(i : Int) -> between a b) (V.range 0 50)\n\n\
         count : (p : Int -> Bool) -> (xs : Vector Int) -> Int\ncount p xs = V.len (V.filter p xs)\n\n\
         (withSeed 1 (\\u -> count (\\(x : Int) -> x == least) (draws least most)), \
         withSeed 2 (\\u -> count (\\(x : Int) -> x < lo or x >= hi) (draws lo hi)), \
         withSeed 2 (\\u -> count (\\(x : Int) -> x > 0 - 2305843009213693952 and x < 2305843009213693952) (draws lo hi)) > 5)\n"
    );
    assert_eq!(value(&src), "(0, 0, True)");
}

#[test]
fn durations_and_dates_are_read_and_written() {
    // what `Std.Time` writes for these numbers
    let src = "use Std.Time (formatNanos, formatMillis, formatTimestamp, formatReadable, formatAgo, formatDuration, utc, DateTime)\n\n\
               (formatNanos 742, formatNanos 1234, formatNanos 999600, formatNanos 125300000000, formatNanos 3723000000000, \
               formatMillis 273600000, formatTimestamp 1789405445123, formatReadable 1789405445123, formatTimestamp (0 - 86400001), \
               formatAgo 100000 40000, formatAgo 0 300000, formatDuration 3723004, (utc 0).weekday)\n";
    assert_eq!(
        value(src),
        "(\"742ns\", \"1.23µs\", \"1.00ms\", \"2m 05.3s\", \"1h 02m 03s\", \"3d 04h 00m\", \"2026-09-14T17:04:05.123Z\", \
         \"Mon 14 Sep 2026 17:04:05 UTC\", \"1969-12-30T23:59:59.999Z\", \"1m ago\", \"in 5m\", \"01:02:03.004\", 4)"
    );
}

#[test]
fn a_clock_of_ones_own_answers_the_time() {
    // stopped, or moving on by a tick at each reading and by a sleep
    let src = "use Std.Time (withClock, withTickingClock, elapsed)\n\n\
               (withClock 500 (\\u -> now () > 100), withTickingClock 10 5 (\\u -> let a = now () in let b = now () in b - a), \
               withTickingClock 0 1 (\\u -> let s = sleep 1000 in now ()), withClock 7 (\\u -> elapsed (\\v -> now ())))\n";
    assert_eq!(value(src), "(True, 5, 1000, 0)");
}

#[test]
fn bytes_are_read_and_written() {
    let src = "use Std.Bytes as Bytes\n\nb : Array UInt8\nb = #[0x34; 0x12; 0xff]\n\n\
               (Bytes.toHex (Bytes.fromString \"hé!\"), Bytes.toString (Bytes.fromString \"hé\"), Bytes.fromHex \"0aFf\", Bytes.fromHex \"abc\", \
               Bytes.getU16LE b 0, Bytes.getU16BE b 0, Bytes.toHex (Bytes.setU32BE (Bytes.fromString \"abcd\") 0 305419896), \
               Bytes.getOr (toUInt8 0) (Bytes.set b 0 511) 0, Bytes.get b 5, \
               Bytes.getU64LE (Bytes.setU64LE (Bytes.fromString \"12345678\") 0 (toUInt64 (0 - 1))) 0, Bytes.toHex (Bytes.setU16LE (Bytes.fromString \"ab\") 0 4660), \
               Bytes.length (Bytes.push b 4), Bytes.isEmpty Bytes.empty)\n";
    assert_eq!(
        value(src),
        "(\"68c3a921\", \"hé\", Just #[10; 255], Nothing, 4660, 13330, \"12345678\", 255, Nothing, 18446744073709551615, \"3412\", 4, True)"
    );
}

/// `Std.Random`'s secure randomness: the operating system's bytes, which no
/// seed touches, on Glade and on Silo. Two draws of 16 bytes agreeing by
/// chance is a 2^-128 event, of two `secureInt`s a 2^-64 one.
#[test]
fn secure_bytes_are_the_systems_and_no_seed_repeats_them() {
    let src = "use Std.Random (secureToken, secureInt, secureBetween, withSeed)\n\n\
               draw : () -> (Int, String) ! {Random, Entropy}\n\
               draw u = (nextInt (), secureToken 16)\n\n\
               same : (a : (Int, String)) -> (b : (Int, String)) -> (Bool, Bool)\n\
               same a b = case (a, b) of\n  ((n1, t1), (n2, t2)) -> (n1 == n2, t1 == t2)\n\n\
               (Std.Collections.Array.length (secureBytes 16), Std.Collections.Array.length (secureBytes 0), Std.String.byteLength (secureToken 16), secureToken 0, \
               secureToken 16 == secureToken 16, secureInt () == secureInt (), \
               same (withSeed 42 draw) (withSeed 42 draw), \
               let n = secureBetween 10 20 in if n >= 10 then n < 20 else False, secureBetween 5 5, secureBetween 7 3, \
               let m = secureBetween (0 - 9223372036854775807 - 1) 9223372036854775807 in m < 9223372036854775807)\n";
    assert_eq!(value_on_both(src), "(16, 0, 32, \"\", False, False, (True, False), True, 5, 7, True)");
}

/// `Entropy` is in `Runtime`, so a thread draws secure bytes as `main` does.
#[test]
fn a_thread_draws_secure_bytes() {
    let src = "use Std.Thread as Thread\nuse Std.Random (secureToken)\n\n\
               let t = Thread.spawn (\\u -> secureToken 8) in let s = Thread.await t in (Std.String.byteLength s, s == Thread.await t)\n";
    assert_eq!(value_on_both(src), "(16, True)");
}

/// A handler of `Entropy` answers in the system's place: what a test of
/// code that makes keys does to repeat itself.
#[test]
fn a_handler_of_entropy_answers_instead_of_the_system() {
    let src = "use Std.Random (secureToken, secureInt, secureBetween)\n\n\
               answering : (hex : String) -> Array UInt8\n\
               answering hex = case Std.Bytes.fromHex hex of\n  Just b -> b\n  Nothing -> Std.Bytes.fromString \"\"\n\n\
               (handle secureToken 2 with\n  return t -> t\n  secureBytes n k -> k (answering \"0102\"),\n \
               handle secureInt () with\n  return t -> t\n  secureBytes n k -> k (answering \"0102030405060708\"),\n \
               handle secureInt () with\n  return t -> t\n  secureBytes n k -> k (answering \"ffffffffffffffff\"),\n \
               handle secureBetween 10 20 with\n  return t -> t\n  secureBytes n k -> k (answering \"0000000000000000\"),\n \
               handle secureBetween 10 20 with\n  return t -> t\n  secureBytes n k -> k (answering \"0000000000000017\"))\n";
    // (all zeros is below the 6 draws that would favour the low end, every
    // time: after 64 tries the last is kept, rather than draw for ever)
    assert_eq!(value_on_both(src), "(\"0102\", 72623859790382856, -1, 10, 13)");
}

const PARSE: &str = "use Std.String.Parse as P\nuse Std.String.Parse (Parser, ParseError)\nuse Std.String.Parse.Char as C\n\
                     use Std.String.Parse.Lexer as L\nuse Std.Char (isDigit)\nuse Std.Collections.Vector as V\nuse Std.String as S\n\n\
                     errorOf : {a : Type} -> (r : Result (ParseError String) a) -> String\n\
                     errorOf (Ok x) = \"no error\"\nerrorOf (Err e) = S.trimEnd (P.errorText e)\n\n";

#[test]
fn parsers_say_what_they_found_and_wanted() {
    let src = format!(
        "{PARSE}digit : Parser String Char\ndigit = P.label \"a digit\" (P.satisfy isDigit)\n\n\
         (P.take1 \"héllo\" 1, P.takeN \"héllo\" 2 0, P.run (P.chunk \"ab\") \"abc\", P.run (P.takeWhile1 \"a digit\" isDigit) \"123x\", \
         errorOf (P.run (P.single 'a') \"b\"), errorOf (P.run (P.chunk \"let\") \"lex\"), \
         errorOf (P.run (P.alt (P.single 'a') (P.single 'b')) \"c\"), errorOf (P.run (P.single 'a') \"\\n\"), \
         errorOf (P.run (P.thenSkip (P.many digit) P.eof) \"12x\"), errorOf (P.run (P.skipThen (P.optional (P.single '-')) digit) \"x\"), \
         P.parse (P.skipThen (P.chunk \"let x = \") (P.chunk \"1\")) \"let x = y\", \
         P.run (P.alt (P.try (P.skipThen (P.single 'l') (P.single 'z'))) (P.single 'l')) \"let\")\n"
    );
    assert_eq!(
        value(&src),
        "(Just ('é', 3), Just (\"hé\", 3), Ok \"ab\", Ok \"123\", \"unexpected 'b'\\nexpecting 'a'\", \"unexpected \\\"lex\\\"\\nexpecting \\\"let\\\"\", \
         \"unexpected 'c'\\nexpecting 'a' or 'b'\", \"unexpected newline\\nexpecting 'a'\", \"unexpected 'x'\\nexpecting end of input or a digit\", \
         \"unexpected 'x'\\nexpecting a digit or '-'\", Err ((8, 9), \"unexpected 'y'\\nexpecting '1'\\n\"), Ok 'l')"
    );
}

#[test]
fn lexemes_numbers_and_indentation() {
    let src = format!(
        "{PARSE}use Std.Ordering.Ordering.*\n\n\
         sc : Parser String ()\nsc = L.space C.space1 (L.skipLineComment \"--\") (L.skipBlockCommentNested \"{{-\" \"-}}\")\n\n\
         ok : {{a : Type}} -> (p : Parser String a) -> (text : String) -> Result (ParseError String) a\nok p text = P.run (P.thenSkip p P.eof) text\n\n"
    );
    let src = format!(
        "{src}(ok (P.map V.toList (P.skipThen sc (P.many (L.lexeme sc L.decimal)))) \" 1 -- one\\n 2 {{- two {{- nested -}} -}} 3\", \
         ok L.hexadecimal \"fF\", ok L.octal \"755\", ok (L.signed sc L.decimal) \"- 7\", ok L.float \"2.5e-1\", errorOf (ok L.float \"3\"), \
         ok (P.map V.toList (P.skipThen (C.char '\"') (P.manyTill L.charLiteral (C.char '\"')))) \"\\\"\\\\x41\\\\u{{e9}}\\\"\", \
         errorOf (P.run (P.skipThen (C.string \"x:\\n\") (L.indentGuard C.space Greater 1)) \"x:\\ny\"), \
         P.run (C.stringIgnoreCase \"LeT\") \"lEt\")\n"
    );
    assert_eq!(
        value(&src),
        "(Ok #[1, 2, 3], Ok 255, Ok 493, Ok -7, Ok 0.25, \"unexpected end of input\\nexpecting a digit or '.'\", Ok #['A', 'é'], \
         \"incorrect indentation (got 1, should be greater than 1)\", Ok \"lEt\")"
    );
}

#[test]
fn streams_are_yielded_and_consumed() {
    let src = "use Std.Stream as St\nuse Std.Yield (Yield, yield)\nuse Std.Collections.Vector as V\n\n\
               @terminating\ncountdown : (n : Int) -> () ! Yield Int\ncountdown n = if n <= 0 then () else let u = yield n in countdown (n - 1)\n\n\
               (V.toList (St.toVec (\\u -> countdown 3)), St.toList (\\u -> countdown 3), St.sum (\\u -> St.range 1 5), St.count (\\u -> countdown 4), \
               V.toList (St.take 2 (\\u -> St.repeat 1000000 7)), V.toList (St.takeWhile (\\x -> x > 1) (\\u -> countdown 5)), \
               St.first (\\u -> countdown 0), St.find (\\x -> x % 2 == 0) (\\u -> St.ofList (1 :: 3 :: 4 :: 5 :: Nil)), \
               St.any (\\x -> x > 2) (\\u -> countdown 3), St.all (\\x -> x > 2) (\\u -> countdown 3), \
               St.toList (\\u -> St.map (\\x -> x * 10) (\\v -> St.filter (\\x -> x % 2 == 1) (\\w -> St.range 0 6))), \
               St.toList (\\u -> St.iterate 4 (\\x -> x * 2) 1))\n";
    assert_eq!(
        value(src),
        "(#[3, 2, 1], #[3, 2, 1], 10, 4, #[7, 7], #[5, 4, 3, 2], Nothing, Just 4, True, False, \
         #[10, 30, 50], #[1, 2, 4, 8])"
    );
}

#[test]
fn assertions_fail_when_they_should_and_say_what_failed() {
    let src = "use Std.Test (assert, assertEq, assertNeq, assertTrue, assertFalse, refute, failWith, didFail, failure, assertFails)\n\n\
               inner : () -> Int ! Test\ninner u = let ignored = assertEq 1 2 \"inner\" in 0\n\n\
               (didFail (\\u -> assertEq 1 1 \"fine\"), didFail (\\u -> assert False \"x\"), didFail (\\u -> assertNeq 1 1 \"x\"), \
               didFail (\\u -> assertTrue False \"x\"), didFail (\\u -> assertFalse False \"x\"), didFail (\\u -> refute True \"x\"), \
               didFail (\\u -> failWith \"x\"), didFail (\\u -> 1 + 2 * inner ()), didFail (\\u -> assertFails (\\v -> failWith \"e\") \"f\"), \
               failure (\\u -> assertEq (1 :: 2 :: Nil) (1 :: 3 :: Nil) \"lists\"), failure (\\u -> assertEq (Just \"a\") Nothing \"maybes\"))\n";
    assert_eq!(
        value(src),
        "(False, True, True, True, False, True, True, True, False, (True, \"lists: expected #[1, 3], got #[1, 2]\"), \
         True, \"maybes: expected Nothing, got Just \\\"a\\\"\")"
    );
}

const JSON: &str = r#"use Std.Json as J
use Std.Json (Json)
use Std.Collections.Vector as V
use Std.Collections.Vector (Vector)

parsed : (text : String) -> Json
parsed text = case J.parse text of
  Ok v -> v
  Err e -> Json.String ("parse failed: " ++ e)

vec : {a : Type} -> (xs : List a) -> Vector a
vec xs = V.fromList xs

"#;

#[test]
fn json_values_are_read() {
    // the atoms, numbers as `Int` or `Float`, containers, white space and
    // escapes (two layers of them: the Idyll literal, and the JSON in it)
    let src = format!(
        "{JSON}(parsed \"null\", parsed \"true\", parsed \"-7\", parsed \"\\\"hi\\\"\", parsed \"2e3\", parsed \"-2.5E-1\", parsed \"1.5\", \
         J.render (parsed \"[1,2]\"), J.render (parsed \"{{\\\"a\\\":1}}\"), J.render (parsed \"[[1],[2]]\"), J.render (parsed \"[ ]\"), \
         parsed \"  {{ \\\"a\\\" : [ 1 , 2 ] }}  \" == parsed \"{{\\\"a\\\":[1,2]}}\", \
         parsed \"\\\"a\\\\nb\\\\t\\\\\\\"c\\\\\\\\d\\\\/e\\\"\", parsed \"\\\"\\\\u0041\\\\ud83d\\\\ude00\\\"\", parsed \"123456789012345678\")\n"
    );
    assert_eq!(
        value(&src),
        "(Null, Bool True, Int -7, String \"hi\", Float 2000.0, Float -0.25, Float 1.5, \"[1,2]\", \"{\\\"a\\\":1}\", \"[[1],[2]]\", \"[]\", True, \
         String \"a\\nb\\t\\\"c\\\\d/e\", String \"A😀\", Int 123456789012345678)"
    );
}

/// What RFC 8259 says is not JSON is not read as it: a number with a leading
/// zero, a control character in a string unescaped. An object's repeated
/// name is kept, and `get` answers its last member, as JavaScript does.
#[test]
fn json_is_read_as_its_rfc_has_it() {
    let body = r#"isBad : (text : String) -> Bool
isBad text = case J.parse text of
  Ok v -> False
  Err e -> True

(V.all isBad (vec ("007" :: "-01" :: "00" :: "01.5" :: "-00.5" :: "[1, 02]" :: "{\"a\": 012}" :: "\"a\nb\"" :: "\"a\tb\"" :: "[\"\x01\"]" :: Nil)),
 (parsed "0", parsed "-0", parsed "0.5", parsed "0e2", parsed "[0, 10, 100]" == J.jArray (vec (Json.Int 0 :: Json.Int 10 :: Json.Int 100 :: Nil)), parsed "\"a\\tb\""),
 (J.get "a" (parsed "{\"a\": 1, \"b\": 2, \"a\": 3}"), J.render (parsed "{\"a\":1,\"a\":3}")))
"#;
    assert_eq!(
        value(&format!("{JSON}{body}")),
        r#"(True, (Int 0, Int 0, Float 0.5, Float 0.0, True, String "a\tb"), Just (Int 3), "{\"a\":1,\"a\":3}")"#
    );
}

#[test]
fn json_errors_say_where_and_what() {
    // what the scanner gives up on, the grammar still reads, or says what
    // is wrong with
    let src = format!(
        "{JSON}isBad : (text : String) -> Bool\nisBad text = case J.parse text of\n  Ok v -> False\n  Err e -> True\n\n\
         (J.parse \"{{\\\"a\\\": [1, 2,\\n  ]}}\", J.parseSpanned \"{{\\\"a\\\": [1, 2,\\n  ]}}\", \
         V.all isBad (vec (\"\" :: \" \" :: \"[1,\" :: \"[1,]\" :: \"{{\\\"a\\\"}}\" :: \"{{\\\"a\\\":}}\" :: \"{{a:1}}\" :: \"tru\" :: \"truex\" :: \"nul\" :: \"1 2\" :: \
         \"1.\" :: \"1e\" :: \"-\" :: \"--1\" :: \"\\\"open\" :: \"\\\"bad \\\\q escape\\\"\" :: \"\\\"\\\\ud800\\\"\" :: \"[1 2]\" :: \"{{\\\"a\\\":1,}}\" :: \"]\" :: \"1.5.2\" :: Nil)), \
         J.parse \"{{\\\"k\\\" 1}}\", parsed \"1234567890123456789012\" == parsed \"1234567890123456789012\")\n"
    );
    assert_eq!(
        value(&src),
        "(Err \"at offset 15: unexpected \\\"]}\\\"; expecting \\\"null\\\", \\\"true\\\", \\\"false\\\", a string, an array, an object, or a number\", Err ((15, 17), \"unexpected \\\"]}\\\"\\nexpecting \\\"null\\\", \\\"true\\\", \\\"false\\\", a string, an array, an object, or a number\\n\"), True, Err \"at offset 5: unexpected '1'; expecting ':'\", True)"
    );
}

#[test]
fn json_is_written_and_read_back() {
    let src = format!(
        "{JSON}awkward : Json\nawkward = Json.String \"tricky \\\" \\\\ \\n\\t\\x1b\"\n\n\
         (J.render Json.Null, J.render (Json.Int (0 - 7)), J.render (Json.Float 2.5), J.render (Json.Array (vec (Json.Int 1 :: Json.Bool False :: Nil))), \
         J.render (Json.Object (vec ((\"a\", Json.Int 1) :: Nil))), J.render (parsed \"{{\\\"a\\\":[1,2,3],\\\"b\\\":null,\\\"c\\\":\\\"x\\\"}}\"), \
         J.render awkward, parsed (J.render awkward) == awkward, J.quote \"say \\\"hi\\\"\", \
         J.renderIndented (Json.Array V.empty), J.renderIndented (Json.Object V.empty), J.renderIndented (Json.Array (vec (Json.Int 1 :: Nil))), \
         J.renderIndented (parsed \"{{\\\"a\\\":1,\\\"b\\\":[true,{{}}]}}\"))\n"
    );
    assert_eq!(
        value(&src),
        "(\"null\", \"-7\", \"2.5\", \"[1,false]\", \"{\\\"a\\\":1}\", \"{\\\"a\\\":[1,2,3],\\\"b\\\":null,\\\"c\\\":\\\"x\\\"}\", \"\\\"tricky \\\\\\\" \\\\\\\\ \\\\n\\\\t\\\\u001b\\\"\", True, \"\\\"say \\\\\\\"hi\\\\\\\"\\\"\", \"[]\", \"{}\", \"[\\n  1\\n]\", \"{\\n  \\\"a\\\": 1,\\n  \\\"b\\\": [\\n    true,\\n    {}\\n  ]\\n}\")"
    );
}

/// What `FLOATS` uses, which goes before `JSON`'s uses as `FLOATS` goes after.
const FLOAT_USES: &str = "use Std.String as S\nuse Std.Num.Float as F\nuse Std.Num.Bits (ushr)\n";

/// Floats for the tests of writing and reading them: the two infinities and
/// what is not a number, which no literal spells, and a float of each size,
/// drawn from a generator's bits.
const FLOATS: &str = r#"zero : Float
zero = 0.0

infinity : Float
infinity = 1.0 / zero

notANumber : Float
notANumber = zero / zero

-- `x` × 2^`k`, exactly where that is a float.
@terminating
timesTwoTo : (x : Float) -> (k : Int) -> Float
timesTwoTo x k = if k > 0 then timesTwoTo (x * 2.0) (k - 1) else if k < 0 then timesTwoTo (x * 0.5) (k + 1) else x

drawn : (s : Int) -> (lo : Int) -> (span : Int) -> Float
drawn s lo span =
  let x = timesTwoTo (toFloat (ushr s 11 : Int)) (lo + (ushr s 1 : Int) % span) in
  if s < 0 then 0.0 - x else x

stirred : (s : Int) -> Int
stirred s = s * 6364136223846793005 + 1442695040888963407

"#;

/// Whether a float is written and read back as itself, to the last bit and
/// the sign of a zero (which `==` does not see, and `floatShow` does).
const COMES_BACK: &str = r#"comesBack : (x : Float) -> Bool
comesBack x = case J.parse (J.render (Json.Float x)) of
  Ok (Json.Float y) -> floatShow y == floatShow x
  Ok other -> False
  Err e -> False

"#;

/// `JSON` without its parser, for what only writes: Silo builds it sooner.
const RENDER: &str = r#"use Std.Json as J
use Std.Json (Json)
use Std.Collections.Vector as V
use Std.Collections.Vector (Vector)

vec : {a : Type} -> (xs : List a) -> Vector a
vec xs = V.fromList xs

"#;

#[test]
fn json_negative_floats_are_written_right() {
    // the whole part was `floor`'s, one too low below zero, and the fraction
    // was what lay above that: -0.25 was written -1.750000; on both runtimes
    let src = [
        FLOAT_USES,
        RENDER,
        FLOATS,
        r#"(J.render (Json.Float (0.0 - 0.25)), J.render (Json.Float (0.0 - 0.8)), J.render (Json.Float (0.0 - 2.5)), J.render (Json.Float (0.0 - 1.5)),
 J.render (Json.Float (0.0 - 0.5)), J.render (Json.Float (0.0 - 4.0)), J.render (Json.Float (0.0 - 0.0000001)))
"#,
    ]
    .concat();
    assert_eq!(value_on_both(&src), "(\"-0.25\", \"-0.8\", \"-2.5\", \"-1.5\", \"-0.5\", \"-4.0\", \"-0.0000001\")");
}

#[test]
fn json_floats_are_written_in_full() {
    // the fewest digits that read back as the float, and never an exponent;
    // a whole float keeps its point, so it is a `Float` when read back; what
    // is not finite is written `null`, and is no float when read
    let src = [
        FLOAT_USES,
        JSON,
        FLOATS,
        r#"(J.render (Json.Float 3.141592653589793), J.render (Json.Float 0.1), J.render (Json.Float 3.0), parsed (J.render (Json.Float 3.0)),
 J.render (Json.Float (0.1 + 0.2)), J.render (Json.Float 0.0000001), J.render (Json.Float (timesTwoTo 1.0 70)),
 J.renderIndented (Json.Object (vec (("x", Json.Float 0.1) :: Nil))), parsed (J.render (Json.Float (0.0 - 0.8))), J.asFloat (parsed (J.render (Json.Float infinity))))
"#,
    ]
    .concat();
    assert_eq!(
        value(&src),
        "(\"3.141592653589793\", \"0.1\", \"3.0\", Float 3.0, \"0.30000000000000004\", \"0.0000001\", \"1180591620717411303424.0\", \"{\\n  \\\"x\\\": 0.1\\n}\", Float -0.8, Nothing)"
    );
}

#[test]
fn json_writes_what_is_not_finite_as_null() {
    // JSON has no infinity and no NaN; `floor` of one stopped the program.
    // On both runtimes
    let src = [
        FLOAT_USES,
        RENDER,
        FLOATS,
        r#"(J.render (Json.Float notANumber), J.render (Json.Float infinity), J.render (Json.Float (0.0 - infinity)),
 J.render (Json.Array (vec (Json.Float infinity :: Json.Float 1.5 :: Nil))), J.renderIndented (Json.Float notANumber))
"#,
    ]
    .concat();
    assert_eq!(value_on_both(&src), "(\"null\", \"null\", \"null\", \"[null,1.5]\", \"null\")");
}

#[test]
fn json_floats_that_are_hard_to_read_come_back() {
    // past an `Int`, past 10^22, at the ends of the range and below 2^-1022,
    // either side of half the least float, and the zero with a sign: each
    // read to the nearest float, and written and read back the same (on
    // Glade: Silo takes most of the time a test has to build the parser)
    let src = [
        FLOAT_USES,
        JSON,
        FLOATS,
        COMES_BACK,
        r#"texts : List String
texts = "0.1" :: "1e21" :: "1e23" :: "1e-7" :: "5e-324" :: "1.7976931348623157e308" :: "-0.0" :: "9007199254740994.0" :: "3.141592653589793"
  :: "0.30000000000000004" :: "2.2250738585072014e-308" :: "-1.5e-300" :: "1E+2" :: "9223372036854775808.0" :: "12345678901234567890.5"
  :: "4.9406564584124654e-324" :: "2.4703282292062328e-324" :: Nil

stable : (t : String) -> Bool
stable t = case parsed t of
  Json.Float x -> comesBack x and J.render (parsed (J.render (Json.Float x))) == J.render (Json.Float x)
  other -> False

-- Read as this float, to the last bit.
readAs : (tx : (String, Float)) -> Bool
readAs (t, x) = case parsed t of
  Json.Float y -> floatShow y == floatShow x
  other -> False

exact : List (String, Float)
exact = ("5e-324", timesTwoTo 1.0 (0 - 1074)) :: ("2.4703282292062328e-324", timesTwoTo 1.0 (0 - 1074)) :: ("2.4703282292062327e-324", 0.0)
  :: ("1.7976931348623157e308", timesTwoTo (toFloat 9007199254740991) 971) :: ("2.2250738585072014e-308", timesTwoTo 1.0 (0 - 1022))
  :: ("1e400", infinity) :: ("-1e400", 0.0 - infinity) :: ("1e-400", 0.0) :: ("-1e-400", 0.0 * (0.0 - 1.0))
  :: ("0.000000000000000000000000000000000000000000000000000000000000000000000000000000001e81", 1.0) :: Nil

(V.all stable (vec texts), V.all readAs (vec exact),
 V.toList (V.map (\(t : String) -> J.render (parsed t)) (vec ("1e21" :: "1e23" :: "-0.0" :: "9007199254740994.0" :: "1E+2" :: "9223372036854775808.0" :: "12345678901234567890.5" :: Nil))))
"#,
    ]
    .concat();
    assert_eq!(
        value(&src),
        "(True, True, #[\"1000000000000000000000.0\", \"99999999999999991611392.0\", \"-0.0\", \"9007199254740994.0\", \"100.0\", \
         \"9223372036854775808.0\", \"12345678901234567168.0\"])"
    );
}

#[test]
fn json_floats_of_every_size_come_back() {
    // a 53-bit mantissa and a power of two from the least float's to the
    // largest's, each written and read back
    let src = [
        FLOAT_USES,
        JSON,
        FLOATS,
        COMES_BACK,
        r#"@terminating
lost : (n : Int) -> (s : Int) -> (lo : Int) -> (span : Int) -> (bad : List String) -> List String
lost n s lo span bad =
  if n == 0 then bad
  else
    let x = drawn s lo span in
    lost (n - 1) (stirred s) lo span (if comesBack x then bad else floatShow x :: bad)

(lost 300 88172645463325252 (0 - 1074) 2045 Nil, lost 100 7 (0 - 80) 30 Nil, lost 100 11 (0 - 52) 10 Nil, lost 100 13 11 960 Nil)
"#,
    ]
    .concat();
    assert_eq!(value(&src), "(#[], #[], #[], #[])");
}

#[test]
fn json_integers_past_an_int_are_the_nearest_float() {
    // the most and the least an `Int` holds are `Int`s, and one past either,
    // rather than what it wraps round to, the nearest `Float`
    let src = [
        JSON,
        r#"(parsed "9223372036854775807", parsed "-9223372036854775808", parsed "9223372036854775808", parsed "-9223372036854775809",
 parsed "100000000000000000000000", J.index 0 (parsed "[1234567890123456789012]"), parsed "-0", J.render (parsed "18446744073709551616"))
"#,
    ]
    .concat();
    assert_eq!(
        value(&src),
        "(Int 9223372036854775807, Int -9223372036854775808, Float 9223372036854775808.0, Float -9223372036854775808.0, \
         Float 99999999999999991611392.0, Just (Float 1234567890123456774144.0), Int 0, \"18446744073709551616.0\")"
    );
}

#[test]
fn from_decimal_reads_the_nearest_float() {
    // `F.fromDecimal`: the one-step path and the long one, the ends of the
    // range, ties to the even float, and digits past the ones kept
    let src = [
        FLOAT_USES,
        FLOATS,
        r#"most : Float
most = timesTwoTo (toFloat 9007199254740991) 971

least : Float
least = timesTwoTo 1.0 (0 - 1074)

-- 1 + 2^-53, halfway from 1 to the float after it, and 1 + 3 × 2^-53, from
-- the float after that to the one after
tieDown : String
tieDown = "100000000000000011102230246251565404236316680908203125"

tieUp : String
tieUp = "100000000000000033306690738754696212708950042724609375"

(F.fromDecimal "15" (0 - 1) == 1.5, F.fromDecimal "1" (0 - 1) == 0.1, F.fromDecimal "0000015" (0 - 1) == 1.5, F.fromDecimal "000" 7 == 0.0,
 F.fromDecimal "17976931348623157" 292 == most, F.fromDecimal "5" (0 - 324) == least, F.fromDecimal "49" (0 - 325) == least,
 F.fromDecimal "22250738585072014" (0 - 324) == timesTwoTo 1.0 (0 - 1022),
 F.fromDecimal "2225073858507201" (0 - 323) == timesTwoTo (toFloat 4503599627370495) (0 - 1074), floatShow (F.fromDecimal "1" 23),
 F.fromDecimal "9007199254740993" 0 == toFloat 9007199254740992, F.fromDecimal "9007199254740995" 0 == toFloat 9007199254740996,
 F.fromDecimal "90071992547409930000000000000000000001" (0 - 22) == toFloat 9007199254740994,
 F.fromDecimal tieDown (0 - 53) == 1.0, F.fromDecimal (tieDown ++ "1") (0 - 54) == 1.0 + timesTwoTo 1.0 (0 - 52),
 F.fromDecimal tieUp (0 - 53) == 1.0 + timesTwoTo 1.0 (0 - 51),
 F.fromDecimal (tieDown ++ S.repeat "0" 900) (0 - 953) == 1.0, F.fromDecimal (tieDown ++ S.repeat "0" 900 ++ "1") (0 - 954) == 1.0 + timesTwoTo 1.0 (0 - 52),
 F.fromDecimal "17976931348623158" 292 == most, F.fromDecimal "17976931348623159" 292, F.fromDecimal "1" 1000000000000,
 F.fromDecimal "0" 1000000000000, F.fromDecimal "1" (0 - 1000000000000), floatShow (F.fromDecimal "123456789012345678901234567890" (0 - 30)))
"#,
    ]
    .concat();
    assert_eq!(
        value(&src),
        "(True, True, True, True, True, True, True, True, True, \"99999999999999991611392.0\", True, True, True, True, True, True, True, True, True, \
         inf, inf, 0.0, 0.0, \"0.12345678901234568\")"
    );
}

#[test]
fn from_decimal_reads_alike_on_both_runtimes() {
    // a few of those, each way through: Silo takes most of the time a test
    // has to build the long list
    let src = [
        FLOAT_USES,
        FLOATS,
        r#"(floatShow (F.fromDecimal "15" (0 - 1)), floatShow (F.fromDecimal "1" 23), floatShow (F.fromDecimal "9007199254740993" 0),
 F.fromDecimal "5" (0 - 324) == timesTwoTo 1.0 (0 - 1074), floatShow (F.fromDecimal "17976931348623159" 292))
"#,
    ]
    .concat();
    assert_eq!(value_on_both(&src), "(\"1.5\", \"99999999999999991611392.0\", \"9007199254740992.0\", True, \"inf\")");
}

#[test]
fn json_trees_are_looked_into() {
    let src = format!(
        "{JSON}v : Json\nv = parsed \"{{\\\"n\\\":{{\\\"deep\\\":true}},\\\"xs\\\":[10,20]}}\"\n\n\
         (J.path (vec (\"n\" :: \"deep\" :: Nil)) v, J.path (vec (\"n\" :: \"missing\" :: Nil)) v, J.index 1 (parsed \"[10,20]\"), J.index 9 (parsed \"[10]\"), \
         J.asInt (Json.Int 1), J.asInt (Json.String \"1\"), J.asString (Json.String \"x\"), J.asBool (Json.Bool True), J.isNull Json.Null, \
         J.asFloat (Json.Int 2), J.isNull (J.jInt 3), J.asArray (J.jString \"no\"), J.render (J.jObject (vec ((\"k\", J.jNull ()) :: Nil))))\n"
    );
    assert_eq!(
        value(&src),
        "(Just (Bool True), Nothing, Just (Int 20), Nothing, Just 1, Nothing, Just \"x\", Just True, True, Just 2.0, False, Nothing, \"{\\\"k\\\":null}\")"
    );
}

#[test]
fn cells_are_shared_and_changed() {
    let src = "use Std.Ref (modify, swap, bump, repeatN, getAndModify, modifyAndGet)\nuse Std.Tuple (fst)\n\n\
               countUp : (n : Int) -> Int ! Mut\ncountUp n =\n  let r = Std.Ref.new 0 in\n  let ignored = repeatN n (\\(u : ()) -> modify r (\\(x : Int) -> x + 1)) in\n  Std.Ref.get r\n\n\
               check : () -> (Int, Int, Int, Int, String, Int) ! Mut\ncheck u =\n  let r = Std.Ref.new 10 in\n  let s = Std.Ref.new \"a\" in\n  let old = swap r 20 in\n  let b = bump r 5 in\n  \
               let g = getAndModify s (\\(t : String) -> t ++ \"b\") in\n  let both = (r, r) in\n  let m = modifyAndGet (fst both) (\\(x : Int) -> x * 2) in\n  (countUp 7, old, b, Std.Ref.get r, Std.Ref.get s, m)\n\n\
               check ()\n";
    assert_eq!(value(src), "(7, 10, 25, 50, \"ab\", 50)");
}

#[test]
fn cells_make_a_union_find_and_tie_a_knot() {
    // MiniML's uses: type variables as cells linked as unification goes,
    // and a function that calls itself through a cell it is put in
    let src = "data Ty = TInt | TArrow Ty Ty | TVar (Ref Tv)\n\ndata Tv = Unbound Int | Link Ty\n\nuse Ty.*\nuse Tv.*\n\n\
               @terminating\nprune : (t : Ty) -> Ty ! Mut\nprune (TVar r) = case Std.Ref.get r of\n  Link t -> prune t\n  Unbound n -> TVar r\nprune t = t\n\n\
               @terminating\nshown : (t : Ty) -> String ! Mut\nshown t = case prune t of\n  TInt -> \"Int\"\n  TArrow a b -> \"(\" ++ shown a ++ \" -> \" ++ shown b ++ \")\"\n  \
               TVar r -> case Std.Ref.get r of\n    Unbound n -> \"t\" ++ showInt n\n    Link u -> \"?\"\n\n\
               tied : (n : Int) -> Int ! Mut\ntied n =\n  let cell = Std.Ref.new {Int -> Int ! Mut} (\\(k : Int) -> 0) in\n  \
               let f = \\(k : Int) -> if k <= 0 then 0 else k + (Std.Ref.get cell) (k - 1) in\n  let u = Std.Ref.set cell f in\n  f n\n\n\
               check : () -> (String, String, Int) ! Mut\ncheck u =\n  let a = Std.Ref.new (Unbound 0) in\n  let b = Std.Ref.new (Unbound 1) in\n  \
               let t = TArrow (TVar a) (TArrow (TVar b) (TVar a)) in\n  let x = shown t in\n  let y = Std.Ref.set a (Link TInt) in\n  let z = Std.Ref.set b (Link (TVar a)) in\n  (x, shown t, tied 10)\n\n\
               check ()\n";
    assert_eq!(value(src), "(\"(t0 -> (t1 -> t0))\", \"(Int -> (Int -> Int))\", 55)");
}

#[test]
fn a_cell_is_seen_in_a_type() {
    // making, reading or writing one is the effect `Mut`: a function that
    // says nothing of it may not
    let out = pipeline::run("peek : (n : Int) -> Int\npeek n = Std.Ref.get (Std.Ref.new n)\n\npeek 1\n", &OPTS);
    assert!(out.diagnostics.iter().any(|d| d.message.contains("effect")), "{:#?}", out.diagnostics);
}

/// Std.St's cells and arrays, threaded through, and the loops over them.
const ST: &str = "use Std.St as St\nuse Std.St (StRef, StArray)\nuse Std.Collections.Vector as V\nuse Std.Collections.Vector (Vector)\n\n";

#[test]
fn st_cells_and_arrays_are_changed_in_place() {
    // the state given back by each step rather than kept in a runSt
    let src = format!(
        "{ST}sumTo : (n : Int) -> Int\nsumTo n = St.value (St.forRange 1 (n + 1) (\\(i : [] Int) (r : StRef Int) -> St.modifyRef r (\\(t : [] Int) -> t + i)) (St.newRef 0))\n\n\
         reversed : (v : Vector Int) -> Vector Int\nreversed v = case St.length (St.fromVec v) of\n  (bn, a) -> let [n] = bn in let [v] = St.toVec (St.forRange 0 (n / 2) (\\(i : [] Int) (m : StArray Int) -> St.swap m i (n - 1 - i)) a) in v\n\n\
         fibStep : (i : [] Int) -> (m : StArray Int) -> StArray Int\nfibStep i m = case St.getOr 0 m (i - 1) of\n  (b1, m2) -> case St.getOr 0 m2 (i - 2) of\n    (b2, m3) -> let [x] = b1 in let [y] = b2 in St.set m3 i (x + y)\n\n\
         fibs : (n : Int) -> Vector Int\nfibs n =\n  let start = St.newArray n 0 in\n  let seeded = if n > 1 then St.set start 1 1 else start in\n  let [v] = St.toVec (St.forRange 2 n fibStep seeded) in v\n\n\
         below : (k : [] Int) -> (r : StRef Int) -> (Bool [], StRef Int)\nbelow k r = case St.getRef r of\n  (b, r2) -> let [x] = b in ([x < k], r2)\n\n\
         counted : () -> Int ! Div\ncounted u = St.value (St.while (below 5) (\\(r : StRef Int) -> St.modifyRef r (\\(x : [] Int) -> x + 1)) (St.newRef 0))\n\n\
         shared : Array Int\nshared = #[1; 2; 3]\n\n\
         (sumTo 100, V.toList (reversed (V.fromList (1 :: 2 :: 3 :: 4 :: 5 :: Nil))), V.toList (reversed V.empty), V.toList (fibs 10), St.freeze (St.set (St.thaw shared) 0 99), shared, counted ())\n"
    );
    assert_eq!(
        value(&src),
        "(5050, #[5, 4, 3, 2, 1], #[], #[0, 1, 1, 2, 3, 5, 8, 13, 21, 34], #[99; 2; 3], #[1; 2; 3], 5)"
    );
}

#[test]
fn a_linear_value_is_never_shared() {
    // `MArray` is a linear type, and so is a data type that holds one: a
    // value of one is used at most once, in any module, so that a write in
    // place is never seen through another name for it
    let m = "use Std.Collections.Mut.Array (MArray, new, write, freeze)\n\n";
    let linear = |src: &str| rejected(src).iter().filter(|e| e.contains("linear")).count();
    assert_eq!(linear(&format!("{m}f : () -> (Array Int, Array Int)\nf u = let m = new 2 0 in (freeze (write m 0 1), freeze m)\n\nf ()\n")), 1);
    assert_eq!(linear(&format!("{m}f : (m : MArray Int) -> (Array Int, Array Int)\nf m = (freeze (write m 0 1), freeze m)\n\n1\n")), 1);
    // not boxed to be used more often
    assert_eq!(linear(&format!("{m}f : () -> MArray Int []\nf u = [new 1 0]\n\n1\n")), 1);
    // not given for a type parameter something may use more than once
    assert_eq!(linear(&format!("{m}dup : {{a : Type}} -> (x : [] a) -> (a, a)\ndup x = (x, x)\n\nf : () -> (MArray Int, MArray Int)\nf u = dup (new 2 0)\n\n1\n")), 1);
    assert_eq!(linear(&format!("{m}f : () -> Ref (MArray Int) ! Mut\nf u = Std.Ref.new (new 2 0)\n\n1\n")), 1);
    // a data type of the program's own that holds one is linear too, its
    // other fields copied out of it as often as wanted
    let grid = format!("{m}data Grid = Grid (MArray Int) Int\n\nuse Grid.*\n\npoke : (g : Grid) -> Grid\npoke (Grid m n) = Grid (write m 0 n) (n + n)\n\ndone : (g : Grid) -> Array Int\ndone (Grid m n) = freeze m\n\n");
    assert_eq!(value(&format!("{grid}done (poke (poke (Grid (new 2 0) 7)))")), "#[14; 0]");
    assert_eq!(linear(&format!("{grid}f : () -> (Grid, Grid)\nf u = let g = Grid (new 1 0) 0 in (g, g)\n\n1\n")), 1);
    // a library's top-level value of one would be shared by its every use;
    // a program's is used at most once
    assert_eq!(value(&format!("{m}arr : MArray Int\narr = new 2 0\n\nfreeze (write arr 1 5)")), "#[0; 5]");
    assert_eq!(linear(&format!("{m}arr : MArray Int\narr = new 2 0\n\n(freeze arr, freeze arr)")), 1);
    // an array of them is linear as they are: reading one twice would give
    // one array, written in place, two names
    let held = format!("{m}xs : (n : Int) -> Array (MArray Int)\nxs n = #[new 1 0;]\n\n");
    assert_eq!(linear(&format!("{held}f : (ys : [] Array (MArray Int)) -> (Array Int, Array Int)\nf ys = case Std.Collections.Array.inBounds ys 0 of\n  Just ok -> (freeze (write (Std.Collections.Array.atProved ys 0 ok) 0 1), freeze (Std.Collections.Array.atProved ys 0 ok))\n  Nothing -> (#[;], #[;])\n\nf (xs 1)\n")), 1);
    assert_eq!(linear(&format!("{held}let ys = xs 1 in (Std.Collections.Array.toList ys, Std.Collections.Array.toList ys)\n")), 1);
    assert_eq!(value(&format!("{held}case Std.Collections.Array.toList (xs 1) of\n  m :: rest -> freeze (write m 0 3)\n  Nil -> #[;]")), "#[3;]");
    assert_eq!(value("let ys = #[#[1; 2]; #[3;]] in (Std.Collections.Array.length ys, Std.Collections.Array.length ys)"), "(2, 2)");
    // and what holds one many times over, and is no linear value itself,
    // is fine: a list of them, `Maybe` one, a pair
    assert_eq!(value(&format!("{m}case (Just (new 1 3), new 2 4 :: Nil) of\n  (Just a, b :: rest) -> (freeze a, freeze b)\n  other -> (#[0;], #[0;])")), "(#[3;], #[4; 4])");
}

/// What makes types, given for a parameter, keeps a linear value to a use
/// as a type parameter does; and so does a type a constructor's result
/// does not show.
#[test]
fn a_linear_value_is_never_shared_through_what_makes_its_type() {
    let m = "use Std.Collections.Mut.Array (MArray, new, write, freeze)\n\n";
    let linear = |src: &str| rejected(src).iter().filter(|e| e.contains("linear")).count();
    let twice = "(Array Int, Array Int)";
    // a parameter that makes types, applied in the type of one shared
    let dup_f = "dupF : (f : [0] () -> Type) -> (x : [] f ()) -> (f (), f ())\ndupF f x = (x, x)\n\n";
    assert_eq!(
        linear(&format!("{m}{dup_f}go : () -> {twice}\ngo u = case dupF (\\v -> MArray Int) (new 2 0) of\n  (a, b) -> (freeze (write a 0 1), freeze (write b 1 2))\n\n1\n")),
        1
    );
    // a type parameter that a type made by another is given
    let dup_g = "dupG : {a : Type} -> {f : Type -> Type} -> (x : [] f a) -> (f a, f a)\ndupG x = (x, x)\n\n";
    assert_eq!(
        linear(&format!("{m}{dup_g}go : () -> {twice}\ngo u = case dupG {{MArray Int}} {{Maybe}} (Just (new 2 0)) of\n  (Just a, Just b) -> (freeze (write a 0 1), freeze (write b 1 2))\n  _ -> (#[;], #[;])\n\n1\n")),
        1
    );
    // but what such a parameter makes of a type that is no linear one is
    // fine, and so is what is shared only once
    assert_eq!(value(&format!("{dup_f}case dupF (\\v -> Int) 3 of\n  (a, b) -> a + b")), "6");
    assert_eq!(value(&format!("{dup_g}case dupG {{Int}} {{Maybe}} (Just 3) of\n  (Just a, Just b) -> a + b\n  _ -> 0")), "6");
    assert_eq!(value(&format!("{m}one : (f : [0] () -> Type) -> (x : [1] f ()) -> f ()\none f x = x\n\nfreeze (one (\\v -> MArray Int) (new 1 5))")), "#[5;]");
    // a constructor that hides the type of what it holds, given a linear
    // value, or one of a type that could be
    let ex = "data Ex : Type 1 where\n  MkEx : {a : Type} -> a -> (a -> Array Int) -> Ex\n\nuse Ex.*\n\n";
    let open = "run : Ex -> Array Int\nrun (MkEx x f) = f x\n\n";
    assert_eq!(linear(&format!("{m}{ex}{open}let e = MkEx (new 2 0) (\\x -> freeze (write x 0 1)) in (run e, run e)\n")), 1);
    let pack = "pack : {a : Type} -> (x : [1] a) -> (f : a -> Array Int) -> Ex\npack x f = MkEx x f\n\n";
    assert!(!rejected(&format!("{m}{ex}{pack}1\n")).is_empty());
    // one that says it keeps it to a use is linear itself
    let once = "data Once : Type 1 where\n  MkOnce : {a : Type} -> (x : [1] a) -> (a -> Array Int) -> Once\n\nuse Once.*\n\n\
                runOnce : Once -> Array Int\nrunOnce (MkOnce x f) = f x\n\n";
    assert_eq!(linear(&format!("{m}{once}let e = MkOnce (new 2 0) (\\x -> freeze (write x 0 1)) in (runOnce e, runOnce e)\n")), 1);
    assert_eq!(value(&format!("{m}{once}runOnce (MkOnce (new 2 0) (\\x -> freeze (write x 0 1)))")), "#[1; 0]");
    // and one of a type that is no linear one is shared as before
    assert_eq!(value(&format!("{ex}{open}let e = MkEx 3 (\\x -> #[x; x]) in (run e, run e)")), "(#[3; 3], #[3; 3])");
}

/// A parameter that makes types, of a function that answers a `Compact`
/// of what it makes, is to make what a region may hold.
#[test]
fn compact_regions_refuse_what_changes_or_runs_through_what_makes_its_type() {
    let src = "use Std.Compact (Compact, make, get)\n\n\
               mk : (f : [0] () -> Type) -> (x : [] f ()) -> Compact (f ())\nmk f x = make x\n\n\
               go : (n : Int) -> Int\ngo n = (get (mk (\\v -> Int -> Int) (\\x -> x + n))) 1\n\ngo 41\n";
    let messages = rejected(src);
    assert!(messages.iter().any(|m| m == "a compact cannot hold a function"), "{src}\n{messages:#?}");
    let src = "use Std.Compact (Compact, make, get)\n\n\
               mk : (f : [0] () -> Type) -> (x : [] f ()) -> Compact (f ())\nmk f x = make x\n\nget (mk (\\v -> Int) 41)\n";
    assert_eq!(value(src), "41");
}

// A handler that resumes an operation twice runs the rest of the
// computation twice: what was made before it and is used after, once each
// time, is used twice, so a linear value is not held across one.
#[test]
fn a_linear_value_is_not_held_where_an_operation_may_be_resumed_twice() {
    let m = "use Std.Collections.Mut.Array (MArray, new, write, freeze)\n\n\
             effect Choose where\n  @many flip : () -> Bool\n\n\
             data Tree = Leaf (Array Int) | Node Tree Tree\n\n";
    let both = |f: &str| format!("{m}{f}\n\nhandle f () with\n  return x -> Tree.Leaf x\n  flip _ k -> Tree.Node (k True) (k False)\n");
    let held = |src: &str| rejected(src).iter().filter(|e| e.contains("held where an operation may be resumed more than once")).count();
    // bound before the operation and used after it
    assert_eq!(held(&both("f : () -> Array Int ! Choose\nf u = let m = new 2 0 in if flip () then freeze (write m 0 1) else freeze m")), 1);
    // a parameter is held from the start
    assert_eq!(held(&format!("{m}g : (m : MArray Int) -> Array Int ! Choose\ng m = if flip () then freeze (write m 0 1) else freeze m\n\n1\n")), 1);
    // or taken by a pattern: a part of what is matched, or all of it
    assert_eq!(held(&both("f : () -> Array Int ! Choose\nf u = case (new 2 0, 1) of (m, n) -> if flip () then freeze (write m 0 n) else freeze m")), 1);
    assert_eq!(held(&both("f : () -> Array Int ! Choose\nf u = case new 2 0 of m -> if flip () then freeze (write m 0 1) else freeze m")), 1);
    // an argument given before one that performs it
    assert_eq!(held(&both("f : () -> Array Int ! Choose\nf u = freeze (write (new 2 0) 0 (if flip () then 1 else 2))")), 1);
    // made after it, each branch its own
    assert_eq!(
        value(&both("f : () -> Array Int ! Choose\nf u = if flip () then (let m = new 2 0 in freeze (write m 0 1)) else freeze (new 2 0)")),
        "Node (Leaf #[1; 0]) (Leaf #[0; 0])"
    );
    // and around an operation resumed at most once, as before
    let once = "effect Coin where\n  toss : () -> Bool\n\n";
    assert_eq!(
        value(&format!("{m}{once}f : () -> Array Int ! Coin\nf u = let m = new 2 0 in if toss () then freeze (write m 0 1) else freeze m\n\nhandle f () with\n  toss _ k -> k True\n")),
        "#[1; 0]"
    );
}

// The same where the handler that resumes it twice is inside what holds the
// value: the handler has taken the effect away, and the array is written
// twice all the same.
#[test]
fn a_handler_that_resumes_twice_uses_no_linear_value_from_around_it() {
    let m = "use Std.Collections.Mut.Array (MArray, new, write, freeze)\n\n\
             effect Choose where\n  @many flip : () -> Bool\n\n\
             data Tree = Leaf (Array Int) | Node Tree Tree\n\n";
    let held = |src: &str| rejected(src).iter().filter(|e| e.contains("held where an operation may be resumed more than once")).count();
    let twice = "flip _ k -> Tree.Node (k True) (k False)";
    let f = |body: &str, clauses: &str| format!("{m}f : (m : MArray Int) -> Tree\nf m = handle {body} with\n  {clauses}\n\nf (new 2 0)\n");
    // in what is handled, after the operation
    assert_eq!(held(&f("(if flip () then freeze (write m 0 1) else freeze m)", &format!("return x -> Tree.Leaf x\n  {twice}"))), 1);
    // in the `return` clause, which each resumption ends with
    assert_eq!(held(&f("(if flip () then () else ())", &format!("return u -> Tree.Leaf (freeze (write m 0 1))\n  {twice}"))), 1);
    // and so with one bound by a `let` around it
    let bound = format!("{m}g : () -> Tree\ng u = let m = new 2 0 in handle (if flip () then freeze (write m 0 1) else freeze m) with\n  return x -> Tree.Leaf x\n  {twice}\n\ng ()\n");
    assert_eq!(held(&bound), 1);
    // resumed once, it is used once
    let once = "flip _ k -> k True";
    assert_eq!(value(&f("(if flip () then freeze (write m 0 1) else freeze m)", &format!("return x -> Tree.Leaf x\n  {once}"))), "Leaf #[1; 0]");
    // and so in a function that performs it, whoever handles it
    let run = "run : (() -> Array Int ! Choose) -> Tree\nrun t = handle t () with\n  return x -> Tree.Leaf x\n  flip _ k -> Tree.Node (k True) (k False)\n\n";
    assert_eq!(held(&format!("{m}{run}f : (m : MArray Int) -> Tree\nf m = run (\\u -> if flip () then freeze (write m 0 1) else freeze m)\n\nf (new 2 0)\n")), 1);
    assert_eq!(held(&f("t ()", &format!("return x -> Tree.Leaf x\n  {twice}")).replace("f m = ", "f m = let t = \\(u : ()) -> if flip () then freeze (write m 0 1) else freeze m in ")), 1);
    // and nothing is said of one that is made inside, or is not linear
    assert_eq!(
        value(&format!("{m}{run}f : (n : [] Int) -> Tree\nf n = run (\\u -> let b = flip () in freeze (write (new 2 0) 0 (if b then n else n + 1)))\n\nf 5\n")),
        "Node (Leaf #[5; 0]) (Leaf #[6; 0])"
    );
}

#[test]
fn what_is_erased_is_passed_shown_and_freed_alike_on_both_runtimes() {
    // a function or constructor generic in the type of what it erases,
    // given where that type is known: it is passed what it takes itself
    let g = "data G (k : Type 1) : Type 1 where\n  G : (x : [0] k) -> (n : Int) -> G k\n\n\
             q : {k : Type 1} -> G k -> Int\nq (G.G x n) = n\n\n\
             fnk : {k : Type 1} -> (x : [0] k) -> (n : Int) -> Int\nfnk x n = n\n\n\
             mkg : (h : (x : [0] Type) -> (n : Int) -> G Type) -> Int\nmkg h = q (h Int 12)\n\n\
             ap : (h : (x : [0] Type) -> (n : Int) -> Int) -> Int\nap h = h Int 13\n\n";
    assert_eq!(value_on_both(&format!("{g}(mkg G.G, ap fnk)\n")), "(12, 13)");
    // an erased field is shown as `_`, and no value of its type is hidden
    // for it
    let t = "data T : Type where\n  A : (n : Int) -> T\n  B : (p : [0] Int) -> (n : Int) -> T\n  C : (p : [0] Int) -> T\n\n";
    assert_eq!(value_on_both(&format!("{t}T.A 3\n")), "A 3");
    assert_eq!(value_on_both(&format!("{t}(T.B 4 5, T.C 6 :: T.A 7 :: Nil, (Nothing : Maybe T))\n")), "(B _ 5, #[C _, A 7], Nothing)");
    // and what is given for an erased parameter is freed, once, by a closure
    // that takes it (Silo once kept each of these for good)
    let src = "zs : (x : [0] String) -> Int\nzs x = 1\n\n\
               call : (f : [] (String -> Int)) -> String -> Int\ncall f s = f s\n\n\
               loop : (f : [] (String -> Int)) -> (n : [] Int) -> (acc : [] Int) -> Int ! Div\n\
               loop f n acc = if n == 0 then acc else loop f (n - 1) (acc + call f (showInt n ++ \"!\"))\n\n\
               loop zs 100000 0\n";
    assert_eq!(value_on_both(src), "100000");
}

#[test]
fn the_console_is_read_and_written_by_handlers() {
    // what is written kept by `withOutput`,
    // what is read given by `withInput`, each passing the rest on
    let src = "use Std.Console (print, println, prompt, readLineOr, readWord, promptUntil, readAll, withInput, withOutput)\nuse Std.Collections.Vector as V\n\n\
               yes : (s : String) -> Maybe Bool\nyes s = if s == \"yes\" then Just True else Nothing\n\n\
               lines : (xs : List String) -> V.Vector String\nlines xs = V.fromList xs\n\n\
               (withOutput (\\(u : ()) -> let a = print \"a\" in let b = println \"b\" in println 42), \
               withOutput (\\(u : ()) -> let x = print \"x\" in 7), \
               withOutput (\\(u : ()) -> withInput (lines (\"ada\" :: Nil)) (\\(v : ()) -> prompt \"name: \")), \
               withInput (lines (\"one\" :: \"two\" :: Nil)) (\\(u : ()) -> (readLine (), readLine ())), \
               withInput (lines (\"only\" :: Nil)) (\\(u : ()) -> (readLine (), readLine (), readLine ())), \
               withInput (lines (\"here\" :: Nil)) (\\(u : ()) -> (readLineOr \"gone\", readLineOr \"gone\")), \
               withInput (lines (\"  rock  \" :: Nil)) (\\(u : ()) -> readWord ()), \
               withInput (lines (\"a\" :: \"b\" :: \"c\" :: Nil)) (\\(u : ()) -> (readLine (), V.toList (readAll ()))), \
               withOutput (\\(u : ()) -> withInput (lines (\"no\" :: \"maybe\" :: \"yes\" :: Nil)) (\\(v : ()) -> promptUntil \"?\" \"again\" yes)), \
               withOutput (\\(u : ()) -> withInput (lines (\"no\" :: \"no\" :: Nil)) (\\(v : ()) -> promptUntil \"?\" \"again\" yes)))\n";
    assert_eq!(
        value(src),
        "(((), \"ab\\n42\\n\"), (7, \"x\"), (Just \"ada\", \"name: \"), (Just \"one\", Just \"two\"), (Just \"only\", Nothing, Nothing), (\"here\", \"gone\"), Just \"rock\", (Just \"a\", #[\"b\", \"c\"]), (Just True, \"?again\\n?again\\n?\"), Nothing, \"?again\\n?again\\n?\")"
    );
}

/// `Std.Path`: paths as strings, the disk never touched.
#[test]
fn paths() {
    let run = |e: &str| value(&format!("use Std.Path as P\n\n{e}\n"));
    assert_eq!(run("P.join \"a/b\" \"c.txt\""), "\"a/b/c.txt\"");
    assert_eq!(run("P.join \"a/\" \"b\""), "\"a/b\"");
    assert_eq!(run("P.join \"a\" \"/b\""), "\"/b\"", "an absolute right-hand side wins");
    assert_eq!(run("P.fileName \"a/b/c.txt\""), "\"c.txt\"");
    assert_eq!(run("P.fileStem \"a/b/c.txt\""), "\"c\"");
    assert_eq!(run("P.extension \"a/b/c.txt\""), "\"txt\"");
    assert_eq!(run("P.extension \".gitignore\""), "\"\"", "a leading dot is a name");
    assert_eq!(run("P.parent \"a/b/c.txt\""), "Just \"a/b\"");
    assert_eq!(run("P.parent \"c.txt\""), "Nothing");
    assert_eq!(run("P.withExtension \"a/b/c.txt\" \"md\""), "\"a/b/c.md\"");
    assert_eq!(run("P.withFileName \"a/b/c.txt\" \"d.md\""), "\"a/b/d.md\"");
    assert_eq!(run("P.components \"/a//b/\""), "#[\"a\", \"b\"]");
    assert_eq!(run("P.normalize \"a/./b/../c\""), "\"a/c\"");
    assert_eq!(run("P.normalize \"/../a\""), "\"/a\"", "the root has no parent");
    assert_eq!(run("P.normalize \"../a\""), "\"../a\"", "a leading .. stays");
    // `.` and `..` are no file's name: what is joined onto a directory stays
    // in it
    assert_eq!(run("(P.fileName \"uploads/..\", P.fileName \"..\", P.fileName \"a/.\", P.fileName \"a/..b\")"), "(\"\", \"\", \"\", \"..b\")");
    assert_eq!(run("P.join \"/srv/uploads\" (P.fileName \"../..\")"), "\"/srv/uploads\"");
    // a drive is one on Windows alone (Std is built for the system it runs on)
    if cfg!(windows) {
        assert_eq!(run("P.isAbsolute \"C:/a\""), "True");
        assert_eq!(run("P.normalize \"C:\\\\Users\\\\me\\\\..\\\\you\""), "\"C:/Users/you\"", "a drive stays first");
        assert_eq!(run("P.join \"/srv/uploads\" \"c:evil\""), "\"c:evil\"");
    } else {
        assert_eq!(run("(P.isAbsolute \"C:/a\", P.isAbsolute \"a:b\")"), "(False, False)");
        assert_eq!(run("P.join \"/srv/uploads\" \"c:evil\""), "\"/srv/uploads/c:evil\"");
        assert_eq!(run("P.normalize \"x:y/../b\""), "\"b\"");
        assert_eq!(run("P.normalize \"C:\\\\Users\\\\me\\\\..\\\\you\""), "\"C:/Users/you\"", "`\\\\` is still a separator");
    }
}

/// `Std.Log`: lines at levels, captured, silenced or filtered by a
/// handler, and written to standard error by the world otherwise.
#[test]
fn logs() {
    let run = |e: &str| value(&format!("use Std.Log as Log\nuse Std.Log.Level.*\n\n{e}\n"));
    assert_eq!(
        run("Log.captured (\\u -> let a = Log.info \"one\" in let b = Log.warn \"two\" in let c = Log.log Error \"three\" in 7)"),
        "(7, #[(Info, \"one\"), (Warn, \"two\"), (Error, \"three\")])"
    );
    assert_eq!(
        run("Log.captured (\\u -> Log.atLeast Warn (\\v -> let a = Log.debug \"d\" in let b = Log.info \"i\" in Log.error \"e\"))"),
        "((), #[(Error, \"e\")])",
        "a level below the least is dropped"
    );
    assert_eq!(run("Log.silenced (\\u -> let a = Log.info \"x\" in 3)"), "3");
    assert_eq!(run("Log.rank (Log.levelOf 9)"), "3", "the nearest level");
}

/// `Std.Num.Float`: roots, sines, angles, exponentials and
/// logarithms from the four operations, each within a part in 10^15 (10^13
/// for `pow`, made through `exp` and `ln`) of the true value.
#[test]
fn floats() {
    let near = "near : Float -> Float -> Bool\nnear want got = F.abs (want - got) <= 0.000000000000001 * (1.0 + F.abs want)\n\n\
                close : Float -> Float -> Bool\nclose want got = F.abs (want - got) <= 0.0000000000001 * (1.0 + F.abs want)\n\n";
    let holds = |e: &str| assert_eq!(value(&format!("use Std.Num.Float as F\n\n{near}{e}\n")), "True", "{e}");
    holds("near 1.4142135623730951 (F.sqrt 2.0)");
    holds("near 0.001 (F.sqrt 0.000001)");
    holds("F.isNaN (F.sqrt (0.0 - 1.0))");
    holds("near 0.5 (F.sin (F.pi / 6.0))");
    holds("near (0.0 - 1.0) (F.cos F.pi)");
    holds("near (0.0 - 0.5063656411097588) (F.sin 100.0)");
    holds("near 0.8623188722876839 (F.cos 100.0)");
    holds("near (F.pi / 3.0) (F.atan 1.7320508075688772)");
    holds("near (3.0 * F.pi / 4.0) (F.atan2 1.0 (0.0 - 1.0))");
    holds("near 5.0 (F.hypot 3.0 4.0)");
    holds("near (F.pi / 6.0) (F.asin 0.5)");
    holds("F.isNaN (F.asin 1.5)");
    holds("near 2.718281828459045 (F.exp 1.0)");
    holds("near (0.0 - 6.907755278982137) (F.ln 0.001)");
    holds("close 1.4142135623730951 (F.pow 2.0 0.5)");
    holds("close (0.0 - 8.0) (F.pow (0.0 - 2.0) 3.0)");
    assert_eq!(value("use Std.Num.Float as F\n\n(F.ceil 1.2, F.ceil (0.0 - 1.2), F.round 2.5, F.round (0.0 - 2.5), F.round 2.4)\n"), "(2, -1, 3, -3, 2)");
}

/// `Std.Collections.Tree`, an unbalanced search tree: in order
/// whatever order it was built in, and compared by its elements, not its
/// shape.
#[test]
fn trees() {
    let run = |e: &str| {
        value(&format!(
            "use Std.Collections.Tree as T\nuse Std.Collections.Tree (Tree)\n\nsample : Tree Int\nsample = T.fromList (5 :: 3 :: 8 :: 1 :: Nil)\n\n{e}\n"
        ))
    };
    assert_eq!(run("(T.member 5 sample, T.member 9 sample, T.member 1 T.empty)"), "(True, False, False)");
    assert_eq!(run("(T.size sample, T.size (T.insert 5 sample), T.depth sample)"), "(4, 4, 3)", "re-inserting is no duplicate");
    assert_eq!(run("T.toList sample"), "#[1, 3, 5, 8]");
    assert_eq!(run("(T.minElem sample, T.maxElem sample)"), "(Just 1, Just 8)");
    assert_eq!(run("T.toList (T.delete 5 sample)"), "#[1, 3, 8]");
    assert_eq!(run("T.toList (T.map (\\(x : Int) -> x * 10) sample)"), "#[10, 30, 50, 80]");
    assert_eq!(run("(sample == T.fromList (8 :: 1 :: 3 :: 5 :: Nil), sample < T.insert 9 sample)"), "(True, True)", "by elements, not shape");
}

/// `Std.Test.Property`: a property checked on a hundred generated
/// cases, the same every run, and a failing one shrunk by its draws to the
/// smallest that still fails, named with its draws for `replay`.
#[test]
fn properties() {
    let run = |e: &str| {
        value(&format!(
            "use Std.Test (assertEq, assertTrue, failure)\nuse Std.Test.Property as P\nuse Std.Collections.Vector (Vector)\nuse Std.Collections.Vector as V\n\n\
             small : () -> Vector Int ! P.Gen\nsmall u = P.vector 20 (\\(x : ()) -> P.between 0 100)\n\n{e}\n"
        ))
    };
    assert_eq!(
        run("failure (\\(v : ()) -> P.forAll small (\\(xs : Vector Int) -> assertEq (V.reverse (V.reverse xs)) xs \"reversed twice\"))"),
        "(False, \"\")"
    );
    assert_eq!(
        run("failure (\\(v : ()) -> P.forAll small (\\(xs : Vector Int) -> assertTrue (V.len xs < 3) \"short\"))"),
        "(True, \"short: expected True, got False\\n  for #[0, 0, 0]\\n  after 1 cases, on draws #[1, 0, 1, 0, 1, 0, 0]\")",
        "shrunk to the smallest vector too long"
    );
    assert_eq!(
        run("failure (\\(v : ()) -> P.replay (V.fromList (1 :: 0 :: 1 :: 0 :: 1 :: 0 :: 0 :: Nil)) (\\(u : ()) -> assertTrue (V.len (small ()) < 3) \"short\"))"),
        "(True, \"short: expected True, got False\\n  on draws #[1, 0, 1, 0, 1, 0, 0]\")",
        "a failure's draws replayed"
    );
    assert_eq!(run("V.toList (P.generated (V.fromList (1 :: 7 :: 1 :: 9 :: Nil)) small)"), "#[7, 9]", "draws past the end are 0, and end it");
    assert_eq!(run("V.len (P.sample 7 (\\(u : ()) -> P.vector 3 (\\(w : ()) -> P.bool ()))) <= 3"), "True");
}

/// `Std.Test.Fuzz`, `check`: inputs made by changing examples, and
/// the one that fails shrunk to the fewest changes of the earliest example.
#[test]
fn fuzzing() {
    let run = |e: &str| {
        value(&format!(
            "use Std.Test (assertTrue, failure)\nuse Std.Test.Fuzz as F\nuse Std.Test.Property (generated)\nuse Std.Collections.Vector (Vector)\nuse Std.Collections.Vector as V\nuse Std.String as S\n\n\
             @terminating\ndepthOf : List Char -> Int -> Int\ndepthOf Nil depth = depth\n\
             depthOf (c :: rest) depth = if depth < 0 then depth else depthOf rest (if c == '(' then depth + 1 else if c == ')' then depth - 1 else depth)\n\n\
             balanced : String -> Bool\nbalanced s = depthOf (S.chars s) 0 == 0\n\n\
             made : List Int -> String\nmade draws = S.fromChars (V.toList (generated (V.fromList draws) (\\(u : ()) -> F.changed (V.fromList (\"abcdef\" :: \"XYZ\" :: Nil)) (V.fromList (\"let\" :: Nil)) (V.fromList (S.chars \"abcdef\")))))\n\n{e}\n"
        ))
    };
    assert_eq!(
        run("failure (\\(u : ()) -> F.check (V.fromList (\"(a (b) c)\" :: \"()\" :: Nil)) (V.fromList (\"(\" :: \")\" :: Nil)) (\\(s : String) -> assertTrue (balanced s) \"balanced\"))"),
        "(True, \"balanced: expected True, got False\\n  for \\\"a (b) c)\\\"\\n  after 1 cases, on draws #[0, 1, 0, 0, 0]\")",
        "the first example less a bracket"
    );
    assert_eq!(run("generated (V.fromList (1 :: Nil)) (\\(u : ()) -> F.mutated (V.fromList (\"abc\" :: \"xyz\" :: Nil)) V.empty)"), "\"xyz\"");
    assert_eq!(
        run("(made (0 :: 1 :: 1 :: Nil), made (1 :: 1 :: 1 :: Nil), made (2 :: 3 :: 0 :: 0 :: Nil), made (3 :: 0 :: 2 :: 1 :: 0 :: Nil), made (4 :: 6 :: 0 :: 0 :: 0 :: Nil))"),
        "(\"adef\", \"abcbcdef\", \"abcletdef\", \"XYZabcdef\", \"abcdefa\")",
        "each of the kinds of change"
    );
}

/// `Std.Bench`: its statistics and its report. Nothing here times
/// anything, which would make a test as flaky as the module is there to
/// keep benchmarks from being.
#[test]
fn benchmarks() {
    let run = |e: &str| {
        value(&format!(
            "use Std.Bench as B\nuse Std.Bench (Report)\nuse Std.Collections.Vector as V\n\n\
             r : Report\nr = Report {{ name = \"fib\", iterations = 64, samples = 12, best = 900, median = 1000, spread = 50, perSecond = 1000000, unitsPerCall = 1, unitsPerSecond = 1000000 }}\n\n\
             units : Report\nunits = Report {{ name = \"n\", iterations = 1, samples = 1, best = 1000, median = 1000, spread = 0, perSecond = 1000000, unitsPerCall = 1000, unitsPerSecond = 1000000000 }}\n\n{e}\n"
        ))
    };
    assert_eq!(run("(B.middle (V.fromList (1 :: 2 :: 3 :: Nil)), B.middle (V.fromList (1 :: 2 :: 3 :: 4 :: Nil)), B.middle V.empty)"), "(2, 3, 0)");
    assert_eq!(run("(B.formatNanos 999, B.formatNanos 1500, B.formatNanos 3000000000)"), "(\"999ns\", \"1.50\u{b5}s\", \"3.00s\")");
    assert_eq!(run("(B.formatCount 42, B.formatCount 1000, B.formatCount 12345678)"), "(\"42\", \"1_000\", \"12_345_678\")");
    assert_eq!(run("B.formatReport r"), "\"fib                   1.00\u{b5}s      900ns       +-50ns      1_000_000/s     x64\"");
    assert_eq!(run("(B.throughput units, B.throughput r)"), "(1000000000, 1000000)", "units win where there are units");
}

/// `Std.Collections.Mut.HashMap`, a table written in place, made
/// linear: each operation takes the table and gives it back, a read beside
/// what it read, and `entries` ends it.
#[test]
fn mutable_hash_maps() {
    let run = |e: &str| {
        value(&format!(
            "use Std.Collections.Mut.HashMap as MH\nuse Std.Collections.Mut.HashMap (HashMap)\nuse Std.Collections.Vector as V\n\n\
             countAll : List String -> HashMap String Int -> HashMap String Int\ncountAll Nil t = t\n\
             countAll (w :: ws) t = countAll ws (MH.insertWith (\\(a : [] Int) (b : [] Int) -> a + b) w 1 t)\n\n\
             filled : Int -> HashMap Int Int -> HashMap Int Int ! Div\nfilled i t = if i >= 100 then t else filled (i + 1) (MH.insert i (i * i) t)\n\n\
             result : Int ! Div\nresult = {e}\n\nresult\n"
        ))
    };
    assert_eq!(
        run("let [c] = MH.entries (countAll (\"a\" :: \"b\" :: \"a\" :: \"c\" :: \"a\" :: Nil) (MH.new ())) in V.len c * 100 + V.foldl (\\(n : Int) (p : (String, Int)) -> case p of\n  (w, k) -> if w == \"a\" then n + k else n) 0 c"),
        "303",
        "three words, and `a` counted three times"
    );
    assert_eq!(
        run("case MH.lookup 7 (filled 0 (MH.new ())) of\n  (b, t) -> let [found] = b in case MH.size (MH.delete 7 t) of\n    (bs, t2) -> let [n] = bs in let u = MH.done t2 in n * 1000 + (case found of\n      Just v -> v\n      Nothing -> 0)"),
        "99049",
        "a hundred entries, through growing, and one deleted"
    );
}

/// What a program needs to compare a mutable collection with its
/// persistent twin: numbers in no order, the same every run.
const STEPS: &str = "next : Int -> Int\nnext s = (s * 1103515245 + 12345) % 2147483648\n\n\
                     upTo : Int -> Int -> Int\nupTo n s = s / 65536 % n\n\n";

const MUT_VECTOR: &str = "use Std.Collections.Mut.Vector as MV\nuse Std.Collections.Vector as V\nuse Std.Collections.Vector (Vector)\nuse Std.Num.Nat (fromInt)\nuse Std.Collections.List as L\n\n\
                          @terminating\npushed : Int -> Int -> MV.Vector Int -> MV.Vector Int\npushed i n v = if i >= n then v else pushed (i + 1) n (MV.pushBack v (i * i))\n\n\
                          listed : MV.Vector Int -> List Int\nlisted v = let [xs] = MV.toVec v in V.toList xs\n\n";

/// `Std.Collections.Mut.Vector`: contiguous, growable, and linear.
#[test]
fn mutable_vectors_push_pop_read_and_write() {
    let got = |e: &str| value(&format!("{MUT_VECTOR}{e}\n"));
    assert_eq!(got("listed (pushed 0 5 (MV.new ()))"), "#[0, 1, 4, 9, 16]");
    assert_eq!(got("listed (MV.new ())"), "#[]");
    // reads give back the vector, and what they read boxed
    let read = |e: &str| got(&format!("case {e} of (b, v) -> let [x] = b in (x, listed v)"));
    assert_eq!(read("MV.get (pushed 0 3 (MV.new ())) 2"), "(Just 4, #[0, 1, 4])");
    // an index past the elements is none, though there is a slot there
    assert_eq!(read("MV.get (pushed 0 3 (MV.new ())) 3"), "(Nothing, #[0, 1, 4])");
    assert_eq!(read("MV.get (pushed 0 3 (MV.new ())) (0 - 1)"), "(Nothing, #[0, 1, 4])");
    assert_eq!(read("MV.getOr 7 (pushed 0 3 (MV.new ())) 3"), "(7, #[0, 1, 4])");
    assert_eq!(read("MV.getOr 7 (pushed 0 3 (MV.new ())) 1"), "(1, #[0, 1, 4])");
    assert_eq!(read("MV.last (pushed 0 3 (MV.new ()))"), "(Just 4, #[0, 1, 4])");
    assert_eq!(read("MV.last (MV.new ())"), "(Nothing, #[])");
    assert_eq!(read("MV.len (pushed 0 3 (MV.new ()))"), "(3, #[0, 1, 4])");
    assert_eq!(read("MV.isEmpty (MV.new ())"), "(True, #[])");
    assert_eq!(read("MV.popBack (pushed 0 3 (MV.new ()))"), "(Just 4, #[0, 1])");
    assert_eq!(read("MV.popBack (MV.new ())"), "(Nothing, #[])");
    // a write outside the elements changes nothing
    assert_eq!(got("listed (MV.set (pushed 0 3 (MV.new ())) 1 9)"), "#[0, 9, 4]");
    assert_eq!(got("listed (MV.set (pushed 0 3 (MV.new ())) 3 9)"), "#[0, 1, 4]");
    assert_eq!(got("listed (MV.set (pushed 0 3 (MV.new ())) (0 - 1) 9)"), "#[0, 1, 4]");
    assert_eq!(got("listed (MV.updateAt (pushed 0 3 (MV.new ())) 2 (\\(x : Int) -> x + 1))"), "#[0, 1, 5]");
    assert_eq!(got("listed (MV.updateAt (pushed 0 3 (MV.new ())) 3 (\\(x : Int) -> x + 1))"), "#[0, 1, 4]");
    assert_eq!(got("listed (MV.swap (pushed 0 3 (MV.new ())) 0 2)"), "#[4, 1, 0]");
    assert_eq!(got("listed (MV.swap (pushed 0 3 (MV.new ())) 0 3)"), "#[0, 1, 4]");
}

#[test]
fn mutable_vectors_are_made_from_and_become_other_collections() {
    let got = |e: &str| value(&format!("{MUT_VECTOR}{e}\n"));
    assert_eq!(got("listed (MV.pushBack (MV.fromArray #[1; 2; 3]) 4)"), "#[1, 2, 3, 4]");
    assert_eq!(got("listed (MV.pushBack (MV.fromList (1 :: 2 :: Nil)) 3)"), "#[1, 2, 3]");
    assert_eq!(got("listed (MV.pushBack (MV.fromVec (V.range 0 3)) 3)"), "#[0, 1, 2, 3]");
    assert_eq!(got("listed (MV.pushBack (MV.replicate 2 7) 8)"), "#[7, 7, 8]");
    assert_eq!(got("listed (MV.replicate (0 - 1) 7)"), "#[]");
    // frozen, it is as long as its elements, not as its room
    assert_eq!(got("MV.freeze (pushed 0 5 (MV.new ()))"), "#[0; 1; 4; 9; 16]");
    assert_eq!(got("MV.freeze (MV.fromArray #[1; 2])"), "#[1; 2]");
    // a vector made from an array or a vector leaves it as it was
    assert_eq!(got("let xs = #[1; 2] in (MV.freeze (MV.set (MV.fromArray xs) 0 9), xs)"), "(#[9; 2], #[1; 2])");
    assert_eq!(got("let [n] = MV.foldl (\\(a : Int) (x : Int) -> a * 10 + x) 0 (MV.fromArray #[1; 2; 3]) in n"), "123");
}

#[test]
fn mutable_vectors_keep_the_room_they_are_given() {
    let got = |e: &str| value(&format!("{MUT_VECTOR}{e}\n"));
    let room = |e: &str| got(&format!("case MV.capacity ({e}) of (b, v) -> let [n] = b in (n, listed v)"));
    assert_eq!(room("MV.new ()"), "(0, #[])");
    assert_eq!(room("MV.withCapacity 100"), "(100, #[])");
    assert_eq!(room("pushed 0 2 (MV.withCapacity 100)"), "(100, #[0, 1])");
    // past it, it doubles
    assert_eq!(got("case MV.capacity (pushed 0 101 (MV.withCapacity 100)) of (b, v) -> let u = MV.done v in let [n] = b in n"), "200");
    assert_eq!(room("MV.reserve (pushed 0 2 (MV.new ())) 50"), "(52, #[0, 1])");
    // emptied, the room is kept
    assert_eq!(room("MV.clear (pushed 0 2 (MV.withCapacity 10))"), "(10, #[])");
    assert_eq!(room("pushed 3 5 (MV.clear (pushed 0 2 (MV.withCapacity 10)))"), "(10, #[9, 16])");
    assert_eq!(room("MV.truncate (pushed 0 4 (MV.withCapacity 10)) 1"), "(10, #[0])");
    assert_eq!(room("MV.truncate (pushed 0 2 (MV.withCapacity 10)) 9"), "(10, #[0, 1])");
    assert_eq!(room("MV.truncate (pushed 0 2 (MV.withCapacity 10)) (0 - 1)"), "(10, #[])");
}

/// The mutable `Vector` and the persistent one, given the same few
/// thousand steps, hold the same elements after them.
#[test]
fn a_mutable_vector_does_what_the_persistent_one_does() {
    let src = format!(
        "{MUT_VECTOR}{STEPS}\
         mut : Int -> Int -> MV.Vector Int -> MV.Vector Int ! Div\n\
         mut k s v\n  | k == 0 = v\n  | otherwise =\n    case MV.len v of\n      (bn, v1) ->\n        let [n] = bn in\n        let i = upTo (n + 2) (next s) - 1 in\n        \
         let op = upTo 8 s in\n        let s2 = next (next s) in\n        \
         if op < 4 then mut (k - 1) s2 (MV.pushBack v1 s)\n        \
         else if op == 4 then (case MV.popBack v1 of (b, v2) -> let [x] = b in mut (k - 1) s2 v2)\n        \
         else if op == 5 then mut (k - 1) s2 (MV.set v1 i s)\n        \
         else if op == 6 then mut (k - 1) s2 (MV.updateAt v1 i (\\(x : Int) -> x + 1))\n        \
         else mut (k - 1) s2 (if s % 40 == 0 then MV.truncate v1 (n / 2) else v1)\n\n\
         kept : Int -> Int -> Vector Int -> Vector Int ! Div\n\
         kept k s v\n  | k == 0 = v\n  | otherwise =\n    let n = V.len v in\n    let i = upTo (n + 2) (next s) - 1 in\n    \
         let op = upTo 8 s in\n    let s2 = next (next s) in\n    \
         if op < 4 then kept (k - 1) s2 (V.pushBack v s)\n    \
         else if op == 4 then kept (k - 1) s2 (V.popBack v)\n    \
         else if op == 5 then kept (k - 1) s2 (V.set v i s)\n    \
         else if op == 6 then kept (k - 1) s2 (V.updateAt v i (\\(x : Int) -> x + 1))\n    \
         else kept (k - 1) s2 (if s % 40 == 0 then V.take v (n / 2) else v)\n\n\
         answer : () -> (Bool, Bool) ! Div\nanswer u =\n  let [a] = MV.toVec (mut 5000 7 (MV.new ())) in\n  let b = kept 5000 7 V.empty in\n  \
         (V.toList a == V.toList b, V.len b > 500)\n\nanswer ()\n"
    );
    assert_eq!(value_on_both(&src), "(True, True)");
}

/// A million pushes: one that copied the vector would take hours, and the
/// run would time out.
#[test]
fn a_mutable_vector_is_written_in_place() {
    let src = format!("{MUT_VECTOR}answer : () -> Maybe Int ! Div\nanswer u = case MV.last (pushed 0 1000000 (MV.new ())) of (b, v) -> let u = MV.done v in let [x] = b in x\n\nanswer ()\n");
    assert_eq!(value_on_both(&src), "Just 999998000001");
}

const MUT_UNION_FIND: &str = "use Std.Collections.Mut.UnionFind as MU\nuse Std.Collections.Mut.UnionFind (UnionFind)\nuse Std.Collections.UnionFind as UF\n\n\
                              grouped : {a : Type} -> UnionFind a -> List (List Int)\ngrouped uf = let [gs] = MU.groups uf in gs\n\n\
                              six : () -> UnionFind Int\nsix u = MU.union 1 3 (MU.union 2 3 (MU.union 0 1 (MU.make 6 5)))\n\n\
                              three : () -> UnionFind Int\nthree u =\n  case MU.add 1 (MU.new ()) of\n    (b1, u1) -> let [i] = b1 in case MU.add 10 u1 of\n      (b2, u2) -> let [j] = b2 in case MU.add 100 u2 of\n        (b3, u3) -> let [k] = b3 in u3\n\n\
                              plus : () -> UnionFind Int\nplus u = MU.unionWith (\\(x : Int) (y : Int) -> x + y) 0 1 (three ())\n\n";

/// `Std.Collections.Mut.UnionFind`: disjoint sets changed in place.
#[test]
fn a_mutable_union_find_joins_groups() {
    let read = |e: &str| value(&format!("{MUT_UNION_FIND}case {e} of (b, uf) -> let [x] = b in (x, grouped uf)\n"));
    let apart = "#[#[0], #[1], #[2]]";
    let joined = "#[#[0, 1, 2, 3], #[4], #[5]]";
    assert_eq!(read("MU.size (three ())"), format!("(3, {apart})"));
    assert_eq!(read("MU.count (three ())"), format!("(3, {apart})"));
    assert_eq!(read("MU.find 2 (three ())"), format!("(2, {apart})"));
    // 0 reaches 2 through 1 and 3, but not 4
    assert_eq!(read("MU.same 0 2 (six ())"), format!("(True, {joined})"));
    assert_eq!(read("MU.same 0 4 (six ())"), format!("(False, {joined})"));
    assert_eq!(read("MU.count (six ())"), format!("(3, {joined})"));
    assert_eq!(read("MU.sizeOf 2 (six ())"), format!("(4, {joined})"));
    // joining what is one already changes nothing
    assert_eq!(read("MU.count (MU.union 0 0 (MU.union 2 0 (six ())))"), format!("(3, {joined})"));
    // a group's value: joined by `unionWith`'s `f`, set through any element
    // of it, and `union` keeps the first group's
    assert_eq!(read("MU.value 0 (plus ())"), "(Just 11, #[#[0, 1], #[2]])");
    assert_eq!(read("MU.value 1 (plus ())"), "(Just 11, #[#[0, 1], #[2]])");
    assert_eq!(read("MU.value 2 (plus ())"), "(Just 100, #[#[0, 1], #[2]])");
    assert_eq!(read("MU.value 0 (MU.setValue 1 5 (plus ()))"), "(Just 5, #[#[0, 1], #[2]])");
    assert_eq!(read("MU.value 1 (MU.union 2 0 (plus ()))"), "(Just 100, #[#[0, 1, 2]])");
}

#[test]
fn what_is_not_an_element_is_in_no_group_of_a_mutable_union_find() {
    let read = |e: &str| value(&format!("{MUT_UNION_FIND}case {e} of (b, uf) -> let u = MU.done uf in let [x] = b in x\n"));
    assert_eq!(read("MU.member 5 (six ())"), "True");
    assert_eq!(read("MU.member 6 (six ())"), "False");
    assert_eq!(read("MU.member (0 - 1) (six ())"), "False");
    assert_eq!(read("MU.find 9 (six ())"), "9");
    assert_eq!(read("MU.find (0 - 1) (six ())"), "-1");
    assert_eq!(read("MU.same 9 9 (six ())"), "False");
    assert_eq!(read("MU.sizeOf 9 (six ())"), "0");
    assert_eq!(read("MU.value 9 (six ())"), "Nothing");
    assert_eq!(read("MU.count (MU.union 0 9 (MU.union 9 0 (six ())))"), "3");
    assert_eq!(read("MU.value 0 (MU.setValue 9 1 (six ()))"), "Just 5");
    assert_eq!(read("MU.size (MU.make (0 - 2) 0)"), "0");
}

/// The mutable union-find and the persistent one, given the same unions,
/// have the same groups holding the same values.
#[test]
fn a_mutable_union_find_does_what_the_persistent_one_does() {
    let src = format!(
        "{MUT_UNION_FIND}{STEPS}\
         mut : Int -> Int -> UnionFind Int -> UnionFind Int ! Div\nmut k s uf\n  | k == 0 = uf\n  | otherwise =\n    \
         case MU.find (upTo 400 (next (next s))) uf of\n      (b, uf2) -> let [r] = b in\n        \
         mut (k - 1) (next (next s)) (MU.unionWith (\\(x : Int) (y : Int) -> x + y) (upTo 400 s) (upTo 400 (next s)) uf2)\n\n\
         kept : Int -> Int -> UF.UnionFind Int -> UF.UnionFind Int ! Div\nkept k s uf\n  | k == 0 = uf\n  | otherwise =\n    \
         kept (k - 1) (next (next s)) (UF.unionWith (\\(x : Int) (y : Int) -> x + y) (upTo 400 s) (upTo 400 (next s)) uf)\n\n\
         values : Int -> UnionFind Int -> List (Maybe Int) -> (List (Maybe Int) [], UnionFind Int) ! Div\nvalues i uf acc\n  | i < 0 = ([acc], uf)\n  | otherwise = case MU.value i uf of (b, uf2) -> let [x] = b in values (i - 1) uf2 (x :: acc)\n\n\
         olds : Int -> UF.UnionFind Int -> List (Maybe Int) -> List (Maybe Int) ! Div\nolds i uf acc\n  | i < 0 = acc\n  | otherwise = olds (i - 1) uf (UF.value i uf :: acc)\n\n\
         answer : () -> (Bool, Bool, Int) ! Div\nanswer u =\n  let old = kept 250 3 (UF.make 400 1) in\n  \
         case values 399 (mut 250 3 (MU.make 400 1)) Nil of\n    (b, uf) ->\n      let [xs] = b in\n      let [joined] = MU.groups uf in\n      (xs == olds 399 old Nil, joined == UF.groups old, UF.count old)\n\nanswer ()\n"
    );
    let got = value_on_both(&src);
    assert!(got.starts_with("(True, True, "), "{got}");
}

/// The mutable collections share their names with the persistent ones, so
/// a mismatch between the two says which module each is from.
#[test]
fn a_mutable_collection_taken_for_a_persistent_one_says_where_each_is_from() {
    let src = "use Std.Collections.Vector as V\nuse Std.Collections.Mut.Vector as MV\n\nf : MV.Vector Int -> Int\nf v = V.len v\n\n1\n";
    let out = pipeline::run(src, &OPTS);
    let help: Vec<&String> = out.diagnostics.iter().flat_map(|d| &d.help).collect();
    assert!(
        help.iter().any(|h| *h == "`Vector` is two types here: the one expected is `Std.Collections.Vector.Vector`, this one `Std.Collections.Mut.Vector.Vector`"),
        "{help:?}"
    );
}

/// Every mutable collection is linear: used once, or an error.
#[test]
fn mutable_collections_are_never_shared() {
    for (module, made, end) in [
        ("Array", "Array Int", "freeze (M.new 1 0)"),
        ("Vector", "Vector Int", "freeze (M.new ())"),
        ("HashMap", "HashMap Int Int", "done (M.new ())"),
        ("UnionFind", "UnionFind Int", "done (M.new ())"),
    ] {
        let (finish, start) = end.split_once(' ').unwrap();
        let src = format!("use Std.Collections.Mut.{module} as M\n\nf : M.{made} -> Int\nf m = let a = M.{finish} m in let b = M.{finish} m in 1\n\nf {start}\n");
        assert!(rejected(&src).iter().any(|e| e == "a linear value used more than once"), "{src}{:?}", rejected(&src));
    }
}

/// `Std.Low`: C's memory as the effect `Mem`, its buffers' lengths in their
/// types, run by `runMem` against a model of the heap written in Idyll.
const LOW: &str = "use Std.Low (Mem, Buffer, Fault, alloca, malloc, free, index, update, read, write, length, toList, withFrame, runMem, runMemFrom, emptyHeap, live, contents, leaked, describe)\n\
                   use Std.Result (withDefault)\n\n\
                   said : {a : Type} -> (r : Result Fault a) -> String\nsaid (Ok x) = \"ok\"\nsaid (Err f) = describe f\n\n";

#[test]
fn low_buffers_are_allocated_read_written_and_freed() {
    // a buffer on the heap, and one in a frame, which ends with it
    let src = format!(
        "{LOW}roundTrip : () -> (UInt32, UInt32, List UInt8) ! Mem\nroundTrip u =\n  let b = malloc (7 : UInt32) 3 in\n  let w = write b 1 40 in\n  \
         let x = read b 0 + read b 1 in\n  let n = length b in\n  let v = free b in\n  \
         let s = withFrame (\\(u : ()) -> let t = alloca (9 : UInt8) 2 in let w = write t 0 1 in toList t) in\n  (x, n, s)\n\n\
         withDefault (0, 0, Nil) (runMem roundTrip)\n"
    );
    assert_eq!(value(&src), "(47, 3, #[1, 9])");
}

#[test]
fn low_sums_a_buffer_as_its_specification_does() {
    // docs/LOW.md's example: a buffer's sum, held to a list's, wrapping at
    // 2^32 as `UInt32`'s `+` does
    let src = format!(
        "{LOW}spec : List UInt32 -> UInt32\nspec Nil = 0\nspec (x :: xs) = x + spec xs\n\n\
         sum : {{len : [] UInt32}} -> (b : Buffer UInt32 len) -> UInt32 ! Mem\nsum b = go b 0 0\n\n\
         @terminating\ngo : {{len : [] UInt32}} -> (b : Buffer UInt32 len) -> (i : UInt32) -> (acc : UInt32) -> UInt32 ! Mem\n\
         go b i acc = case holds (i < len) of\n  Just ok -> go b (i + 1) (acc + index b i ok)\n  Nothing -> acc\n\n\
         @terminating\nfill : {{len : [] UInt32}} -> (b : Buffer UInt32 len) -> (i : UInt32) -> () ! Mem\n\
         fill b i = case holds (i < len) of\n  Just ok -> let u = update b i ok (i * i) in fill b (i + 1)\n  Nothing -> ()\n\n\
         squares : (n : [] UInt32) -> (UInt32, Bool) ! Mem\nsquares n =\n  let b = malloc (0 : UInt32) n in\n  let u = fill b 0 in\n  \
         let s = sum b in\n  let ok = s == spec (toList b) in\n  let v = free b in\n  (s, ok)\n\n\
         wrapped : () -> UInt32 ! Mem\nwrapped u =\n  let b = malloc (2147483648 : UInt32) 3 in\n  let s = sum b in\n  let v = free b in\n  s\n\n\
         case withDefault (0, False) (runMem (\\(u : ()) -> squares 10)) of\n  (s, ok) -> (s, ok, withDefault 0 (runMem wrapped))\n"
    );
    assert_eq!(value(&src), "(285, True, 2147483648)");
}

#[test]
fn low_faults_are_caught_by_the_model() {
    // unverified: a use after a free or after a frame, an index out of
    // bounds, ends the run with what went wrong
    let src = format!(
        "{LOW}afterFree : () -> UInt32 ! Mem\nafterFree u = let b = malloc (7 : UInt32) 2 in let v = free b in read b 0\n\n\
         outOfBounds : () -> UInt32 ! Mem\noutOfBounds u = let b = malloc (7 : UInt32) 2 in read b 2\n\n\
         twiceFreed : () -> () ! Mem\ntwiceFreed u = let b = malloc (7 : UInt32) 2 in let v = free b in free b\n\n\
         escaped : () -> UInt32 ! Mem\nescaped u = let b = withFrame (\\(u : ()) -> (alloca (5 : UInt32) 3)) in read b 0\n\n\
         noFrame : () -> UInt32 ! Mem\nnoFrame u = let b = alloca (5 : UInt32) 1 in read b 0\n\n\
         onTheStack : () -> () ! Mem\nonTheStack u = withFrame (\\(u : ()) -> let b = alloca (5 : UInt32) 1 in free b)\n\n\
         wrapped : () -> UInt32 ! Mem\nwrapped u = let b = malloc (5 : UInt32) ((0 : UInt32) - 1) in read b 0\n\n\
         (said (runMem afterFree), said (runMem outOfBounds), said (runMem twiceFreed), said (runMem escaped), said (runMem noFrame), said (runMem onTheStack), said (runMem wrapped), runMem outOfBounds == Err (Fault.OutOfBounds 0 2 2))\n"
    );
    assert_eq!(
        value(&src),
        "(\"buffer 0 used after it was freed\", \"index 2 out of bounds of buffer 0, of length 2\", \"buffer 0 used after it was freed\", \
         \"buffer 0 used after its frame was popped\", \"no frame pushed to allocate in or pop\", \"buffer 0 freed, but alloca made it\", \
         \"a buffer of 4294967295 words is more than the model holds\", True)"
    );
}

#[test]
fn low_memory_is_looked_into_after_a_run() {
    // what a buffer holds, whether it is live, and what was never freed
    let src = format!(
        "{LOW}leaky : () -> Buffer UInt32 2 ! Mem\nleaky u =\n  let b = malloc (3 : UInt32) 2 in\n  let c = malloc (4 : UInt32) 2 in\n  \
         let v = write b 1 8 in\n  let w = free c in\n  b\n\n\
         case runMemFrom emptyHeap leaky of\n  (Ok b, h) -> (live h b, contents h b, leaked h)\n  (Err f, h) -> (False, Nil, Nil)\n"
    );
    assert_eq!(value(&src), "(True, #[3, 8], #[0])");
}

#[test]
fn low_indices_are_proved_in_bounds_and_lengths_are_not_claimed() {
    // `index` takes a proof that its index is below the length, which a
    // test gives in the branch where it came out true
    let src = format!(
        "{LOW}first : {{len : [] UInt32}} -> (b : Buffer UInt32 len) -> UInt32 ! Mem\n\
         first b = case holds (0 < len) of\n  Just ok -> index b 0 ok\n  Nothing -> 0\n\n\
         withDefault 0 (runMem (\\(u : ()) -> let b = malloc (7 : UInt32) 2 in first b))\n"
    );
    assert_eq!(value(&src), "7");
    // with none, it does not check
    assert!(!rejected(&format!("{LOW}f : (b : Buffer UInt32 2) -> UInt32 ! Mem\nf b = index b 0\n\n1\n")).is_empty());
    // the proof is of the buffer's own length: one claimed longer is no
    // buffer, as only Std.Low makes what a buffer holds
    let said = rejected(&format!(
        "{LOW}longer : (b : Buffer UInt32 2) -> Buffer UInt32 100 ! Mem\nlonger (Buffer.Buffer a) = Buffer.Buffer a\n\n1\n"
    ));
    assert!(said.iter().any(|m| m.contains("mismatch")), "{said:#?}");
    let said = rejected(&format!(
        "{LOW}forged : () -> Buffer UInt32 100\nforged u = Buffer.Buffer (Std.Low.Address.Address [0])\n\n1\n"
    ));
    assert!(said.iter().any(|m| m.contains("private")), "{said:#?}");
}

/// What the checker says of `src`, which is not run.
fn checked(src: &str) -> Vec<String> {
    pipeline::check(src, &OPTS).diagnostics.iter().map(|d| d.message.clone()).collect()
}

#[test]
fn low_an_index_known_when_compiled_needs_no_test() {
    // `3 < 64` at `UInt32` is `uint32Lt 3 64`, which the checker computes:
    // `So.Oh` is its proof, given by hand or found by the search
    let at = "at : {len : UInt32} -> Buffer UInt32 len -> (i : UInt32) -> {auto ok : [0] So (i < len)} -> UInt32 ! Mem\nat b i @{ok} = index b i ok\n\n";
    let src = format!(
        "{LOW}{at}third : (b : Buffer UInt32 64) -> UInt32 ! Mem\nthird b = index b 3 So.Oh\n\n\
         found : (b : Buffer UInt32 64) -> UInt32 ! Mem\nfound b = at b 5\n\n\
         withDefault 0 (runMem (\\(u : ()) -> let b = malloc (7 : UInt32) 64 in third b + found b))\n"
    );
    assert_eq!(value(&src), "14");
    // the last one in is too
    assert_eq!(checked(&format!("{LOW}{at}last : (b : Buffer UInt32 64) -> UInt32 ! Mem\nlast b = index b 63 So.Oh + at b 63\n\n1\n")), Vec::<String>::new());
    // one past the end is not, nor is one found by the search
    let said = checked(&format!("{LOW}past : (b : Buffer UInt32 64) -> UInt32 ! Mem\npast b = index b 64 So.Oh\n\n1\n"));
    assert!(said.iter().any(|m| m.contains("mismatch")), "{said:#?}");
    assert!(!checked(&format!("{LOW}{at}past : (b : Buffer UInt32 64) -> UInt32 ! Mem\npast b = at b 64\n\n1\n")).is_empty());
    // and an index the checker does not know still needs its test
    assert!(!checked(&format!("{LOW}{at}some : (b : Buffer UInt32 64) -> (i : UInt32) -> UInt32 ! Mem\nsome b i = at b i\n\n1\n")).is_empty());
}

#[test]
fn sized_natives_compute_on_literals_in_types() {
    // each width's arithmetic, comparisons and bits, wrapping as they do
    // when run
    let bits = "use Std.Num.Bits (bitAnd, shr, popCount)\n\n";
    for (test, holds) in [
        ("uint32Lt 3 64", true),
        ("uint32Lt 64 64", false),
        ("(3 : UInt32) < 64", true),
        ("(3 : UInt32) + 1 == 4", true),
        ("(3 : UInt8) != 4", true),
        ("(255 : UInt8) + 1 != 0", false),
        ("uint8Eq (uint8Add 255 1) 0", true),
        ("int8Lt (int8Add 127 1) 0", true),
        ("uint64Eq (uint64Mul 4294967296 4294967296) 0", true),
        ("uint16Eq (bitAnd 65535 255) 255", true),
        ("int32Eq (shr (int32FromInt (0 - 8)) 1) (int32FromInt (0 - 4))", true),
        ("intLt (uint32ToInt 4294967295) 0", false),
        ("intEq (popCount (255 : Int)) 8", true),
        ("intEq (uint8ToInt (uint8FromInt 300)) 44", true),
    ] {
        let said = checked(&format!("{bits}ok : So ({test})\nok = So.Oh\n\n1\n"));
        if holds {
            assert_eq!(said, Vec::<String>::new(), "{test}");
        } else {
            assert!(said.iter().any(|m| m.contains("mismatch")), "{test}: {said:#?}");
        }
    }
    // a division by zero is no value: it stays as it is written, and no
    // proof of it is found
    for test in ["uint32Eq (uint32Div 1 0) 0", "uint32Eq (uint32Mod 1 0) 1", "int8Eq (int8Div 1 0) 0"] {
        let said = checked(&format!("ok : So ({test})\nok = So.Oh\n\n1\n"));
        assert!(said.iter().any(|m| m.contains("mismatch")), "{test}: {said:#?}");
    }
    // and a float is never computed
    let said = checked("ok : So (floatLt 1.0 2.0)\nok = So.Oh\n\n1\n");
    assert!(said.iter().any(|m| m.contains("mismatch")), "{said:#?}");
}

#[test]
fn low_free_takes_its_handle_once() {
    // a handle held once is freed once: freeing it twice is a usage error,
    // with nothing to run
    let low = "use Std.Low (Mem, Buffer, free)\n\n";
    assert_eq!(value(&format!("{low}once : (b : [1] Buffer UInt32 2) -> () ! Mem\nonce b = free b\n\n1\n")), "1");
    assert!(
        rejected(&format!("{low}twice : (b : [1] Buffer UInt32 2) -> () ! Mem\ntwice b = let u = free b in free b\n\n1\n"))
            .iter()
            .any(|m| m.contains("usage")),
        "freed twice"
    );
}

/// `Std.Ffi` calls C on both runtimes: a string, an integer and a float in
/// and out, memory C fills, a struct laid out as C lays it out, its fields
/// read and written at their widths, and a function called through its
/// address in a table, as a C library hands its plugins their calls.
#[test]
fn c_is_called_through_std_ffi() {
    let ffi = "use Std.Ffi (Arg, CType, Library, Function, Ptr, open, function, callInt, callFloat, callPtr, withBuffer, withText, readText, readUnsigned, offsetOf, sizeOf, alignOf, field, writeInt, readInt, writeFloat, readFloat, writePtr, readPtr, addressOf, functionAt)\n\n\
               libc : () -> Result String Library ! Process\n\
               libc u = case open \"libc.so.6\" of\n  Ok l -> Ok l\n  Err e -> (case open \"libSystem.dylib\" of { Ok l -> Ok l; Err e2 -> open \"ucrtbase.dll\" })\n\n\
               bind : Result String a -> (a -> Result String b ! e) -> Result String b ! e\nbind (Ok x) f = f x\nbind (Err e) f = Err e\n\n\
               call : String -> (Function -> Result String b ! Process) -> Result String b ! Process\n\
               call name f = bind (libc ()) (\\l -> bind (function l name) f)\n\n";
    assert_eq!(
        value_on_both(&format!("{ffi}(call \"strlen\" (\\f -> callInt f (Arg.String \"héllo\" :: Nil)), call \"labs\" (\\f -> callInt f (Arg.Int (0 - 7) :: Nil)), call \"atof\" (\\f -> callFloat f (Arg.String \"2.5\" :: Nil)))")),
        "(Ok 6, Ok 7, Ok 2.5)"
    );
    let filled = "filled : Function -> Result String (String, List Int) ! Process\n\
                  filled f = withBuffer 16 (\\p -> bind (callPtr f (Arg.Ptr p :: Arg.Int 104 :: Arg.Int 3 :: Nil)) (\\q -> bind (readUnsigned p 1 4) (\\bs -> Ok (readText p 3, bs))))\n\n\
                  counted : Function -> Result String (Int, Int) ! Process\n\
                  counted f = withText \"héllo\" (\\p n -> bind (callInt f (Arg.Ptr p :: Nil)) (\\c -> Ok (c, n)))\n\n\
                  tabled : Function -> Result String Int ! Process\n\
                  tabled f = withBuffer 8 (\\t -> let u = writePtr t (addressOf f) in bind (readPtr t) (\\at -> callInt (functionAt at) (Arg.Int (0 - 9) :: Nil)))\n\n";
    assert_eq!(
        value_on_both(&format!("{ffi}{filled}(call \"memset\" filled, call \"strlen\" counted, call \"labs\" tabled)")),
        "(Ok (\"hhh\", #[104, 104, 104, 0]), Ok (6, 6), Ok 9)"
    );
    let layout = "shape : List CType\nshape = CType.U8 :: CType.U32 :: CType.U8 :: CType.F64 :: CType.U16 :: Nil\n\n\
                  transform : CType\ntransform = CType.Aligned 16 (CType.StructOf (CType.ArrayOf CType.F32 3 :: CType.ArrayOf CType.F32 4 :: CType.ArrayOf CType.F32 3 :: Nil))\n\n\
                  fields : () -> Result String (Int, Float) ! Process\n\
                  fields u = withBuffer 32 (\\p -> let a = writeInt (field p shape 1) CType.U32 4000000000 in let b = writeFloat (field p shape 3) CType.F64 0.5 in bind (readInt (field p shape 1) CType.U32) (\\n -> bind (readFloat (field p shape 3) CType.F64) (\\x -> Ok (n, x))))\n\n";
    assert_eq!(
        value_on_both(&format!("{ffi}{layout}((offsetOf shape 1, offsetOf shape 3, offsetOf shape 4), (sizeOf (CType.StructOf shape), alignOf (CType.StructOf shape)), (sizeOf transform, alignOf transform), offsetOf (CType.U8 :: transform :: Nil) 1, fields ())")),
        "((4, 16, 24), (32, 8), (48, 16), 16, Ok (4000000000, 0.5))"
    );
}

/// `Std.Thread` and `Std.Stm` on both runtimes: threads answering through
/// `await`, a channel fed by two threads and drained by a third, a `TVar`
/// changed by transactions on several threads, and `orElse` taking its
/// second branch when the first retries.
#[test]
fn threads_channels_and_transactions() {
    let uses = "use Std.Thread as Thread\nuse Std.Stm as Stm\n\n\
                fib : Int -> Int\nfib n = if n < 2 then n else fib (n - 1) + fib (n - 2)\n\n\
                produce : Channel Int -> Int -> Int -> () ! Thread\n\
                produce ch i n = if i >= n then () else let u = Thread.send ch i in produce ch (i + 1) n\n\n\
                drain : Channel Int -> Int -> Int -> Int ! Thread\n\
                drain ch n acc = if n <= 0 then acc else drain ch (n - 1) (acc + Thread.receive ch)\n\n";
    assert_eq!(
        value_on_both(&format!("{uses}let a = Thread.spawn (\\u -> fib 20) in let b = Thread.spawn (\\u -> \"done\") in let x = Thread.await a in (x, Thread.await b, Thread.await a)")),
        "(6765, \"done\", 6765)"
    );
    assert_eq!(
        value_on_both(&format!("{uses}let ch = Thread.newChannel () in let p = Thread.spawn (\\u -> produce ch 0 500) in let q = Thread.spawn (\\u -> produce ch 500 1000) in let r = Thread.spawn (\\u -> drain ch 1000 0) in Thread.await r")),
        "499500"
    );
    assert_eq!(
        value_on_both(&format!("{uses}let tv = Stm.newNow 0 in let ws = Thread.parMap (\\i -> Stm.atomically (\\u -> Stm.modify tv (\\x -> x + i))) (1 :: 2 :: 3 :: 4 :: Nil) in (ws, Stm.readNow tv)")),
        "(#[(), (), (), ()], 10)"
    );
    assert_eq!(
        value_on_both(&format!("{uses}let tv = Stm.newNow 3 in Stm.atomically (\\u -> Stm.orElse (\\v -> let c = Stm.check (Stm.read tv > 5) in 1) (\\v -> let w = Stm.write tv 9 in 2)) + Stm.readNow tv")),
        "11"
    );
}

/// How a program ran on Silo, as native code.
fn evaluation_on_silo(src: &str) -> Option<Evaluation> {
    let package = pipeline::PackageSource::single("Main", "Main.idl", src);
    let out = pipeline::run_package_on(&package, &OPTS, Vec::new(), idyllic::runtime::Runtime::Silo);
    assert!(out.diagnostics.is_empty(), "{src}\n{:#?}", out.diagnostics);
    out.evaluation
}

/// How a program ran on Glade and on Silo, which must be the same.
fn evaluation_on_both(src: &str) -> Option<Evaluation> {
    let out = pipeline::run(src, &OPTS);
    assert!(out.diagnostics.is_empty(), "{src}\n{:#?}", out.diagnostics);
    assert_eq!(evaluation_on_silo(src), out.evaluation, "{src}");
    out.evaluation
}

/// A thread's releases (`bracket`, `finally`, `defer`): run newest first
/// where their bracket ends, or on the thread's way out, however it ends:
/// returning, failing, an `abort`, cancelled at a wait or in a pure loop.
/// One a handler dropped is released by the bracket around it.
#[test]
fn a_threads_releases_run_however_it_ends() {
    let uses = "use Std.Thread as Thread\nuse Std.Exn (toResult, throw)\n\n\
                note : (log : [] Ref Int) -> (n : [] Int) -> () ! Mut\n\
                note log n = Std.Ref.set log (Std.Ref.get log * 10 + n)\n\n\
                spin : (n : [] Int) -> Int ! Div\nspin n = spin (n + 1)\n\n\
                dropped : (log : [] Ref Int) -> Result String () ! Runtime\n\
                dropped log = toResult (\\w -> Thread.bracket (\\x -> ()) (\\x -> note log 2) (\\x -> throw \"dropped\"))\n\n";
    // in place, newest first, the deferred one before both
    assert_eq!(
        value_on_both(&format!("{uses}let log = Std.Ref.new 0 in let sum = Thread.bracket (\\v -> 1) (\\n -> note log n) (\\a -> Thread.bracket (\\v -> 2) (\\n -> note log n) (\\b -> let d = Thread.defer (\\w -> note log 3) in a + b)) in (sum, Std.Ref.get log)")),
        "(3, 321)"
    );
    // a handler that drops the rest of a bracket: released by the one around it
    assert_eq!(
        value_on_both(&format!("{uses}let log = Std.Ref.new 0 in let u = Thread.finally (\\v -> note log 1) (\\v -> let r = dropped log in note log 3) in Std.Ref.get log")),
        "321"
    );
    // a thread that fails: both, newest first
    assert_eq!(
        value_on_both(&format!("{uses}let told = Thread.newChannel () in let t = Thread.spawn (\\v -> Thread.finally (\\w -> Thread.send told \"first\") (\\w -> Thread.finally (\\x -> Thread.send told \"second\") (\\x -> 1 / 0))) in let a = Thread.receive told in (a, Thread.receive told)")),
        "(\"second\", \"first\")"
    );
    // an abort, cancelled waiting, cancelled in a pure loop
    assert_eq!(
        value_on_both(&format!("{uses}let told = Thread.newChannel () in let t = Thread.spawn (\\v -> Thread.finally (\\w -> Thread.send told \"aborted\") (\\w -> abort \"no\" + 1)) in Thread.receive told")),
        "\"aborted\""
    );
    assert_eq!(
        value_on_both(&format!("{uses}let told = Thread.newChannel () in let never = Thread.newChannel () in let t = Thread.spawn (\\v -> Thread.finally (\\w -> Thread.send told \"cancelled\") (\\w -> Thread.receive never + 1)) in let c = Thread.cancel t in Thread.receive told")),
        "\"cancelled\""
    );
    assert_eq!(
        value_on_both(&format!("{uses}let told = Thread.newChannel () in let t = Thread.spawn (\\v -> Thread.finally (\\w -> Thread.send told \"stopped\") (\\w -> spin 0)) in let c = Thread.cancel t in Thread.receive told")),
        "\"stopped\""
    );
}

/// An `abort` in a thread fails it, and `await` of it fails with the
/// message; in the program's first thread, with releases on its stack, the
/// program stops once they have run.
#[test]
fn an_abort_fails_its_thread() {
    let uses = "use Std.Thread as Thread\n\n";
    assert_eq!(
        evaluation_on_both(&format!("{uses}Thread.await (Thread.spawn (\\u -> abort \"gave up\" + 1))")),
        Some(Evaluation::Stopped("gave up".into()))
    );
    // a thread that handles its own aborts carries on
    let caught = "use Std.Thread as Thread\n\n\
                  caught : {a : Type} -> (body : (u : ()) -> a ! {Abort | e}) -> Result String a ! e\n\
                  caught body = handle body () with\n  return x -> Ok x\n  abort m k -> Err m\n\n\
                  Thread.await (Thread.spawn (\\u -> caught (\\v -> abort \"kept\" + 1)))";
    assert_eq!(value_on_both(caught), "Err \"kept\"");
    let main = "use Std.Thread as Thread\n\nmain : () -> () ! Eff\n\
                main u = Thread.finally (\\w -> writeLine \"released\") (\\w -> let x = writeLine \"body\" in abort \"main gave up\")\n";
    assert_eq!(evaluation_on_both(main), Some(Evaluation::Stopped("main gave up".into())));
    assert_eq!(printed(main), "body\nreleased\n");
}

/// `race`: the first to end decides, the other is cancelled; and `timeout`
/// over it, which wakes a sleeper it gave up on.
#[test]
fn race_and_timeout() {
    let uses = "use Std.Thread as Thread\nuse Std.Either (Either)\nuse Std.Either.Either.*\n\n\
                which : (r : Either Int String) -> String\nwhich (Left n) = \"left\"\nwhich (Right s) = s\n\n";
    assert_eq!(
        value_on_both(&format!("{uses}let gate = Thread.newChannel () in which (Thread.race (\\v -> Thread.receive gate + 0) (\\v -> \"quick\"))")),
        "\"quick\""
    );
    assert_eq!(
        value_on_both(&format!("{uses}(Thread.timeout 60000 (\\v -> 55), Thread.timeout 20 (\\v -> let w = sleep 3600000 in 1))")),
        "(Just 55, Nothing)"
    );
    // the winner's failure is the race's
    assert_eq!(
        evaluation_on_both(&format!("{uses}let gate = Thread.newChannel () in which (Thread.race (\\v -> Thread.receive gate + 0) (\\v -> abort \"lost\"))")),
        Some(Evaluation::Stopped("lost".into()))
    );
}

/// What a thread may do is in its type: what the runtime answers, and not
/// an effect the spawning thread handles; and what crosses to it is
/// copied, so a linear value never does.
#[test]
fn a_thread_does_only_what_the_runtime_answers() {
    let handled = "use Std.Thread as Thread\nuse Std.Exn (toResult, throw)\n\n\
                   toResult (\\u -> Thread.await (Thread.spawn (\\v -> throw \"no\")))";
    assert!(rejected(handled).iter().any(|m| m.contains("effects not allowed")), "{:?}", rejected(handled));
    // handled inside the thread, it may
    let inside = "use Std.Thread as Thread\nuse Std.Exn (toResult, throw)\n\n\
                  r : () -> Result String Int ! Thread\nr u = Thread.await (Thread.spawn (\\v -> toResult (\\w -> throw \"no\")))\n\nr ()";
    assert_eq!(value_on_both(inside), "Err \"no\"");
    let linear = "use Std.Thread as Thread\nuse Std.Collections.Mut.Array (MArray)\n\n\
                  f : (m : [1] MArray Int) -> () ! Thread\nf m = let ch = Thread.newChannel () in Thread.send ch m\n\n1";
    assert!(rejected(linear).iter().any(|m| m.contains("linear")), "{:?}", rejected(linear));
}

/// A thread may use its parent's handlers by being its guest: what it asks
/// for, its host performs, under the handlers around the host where it
/// waits. Logging into a handler that captures the lines, a state there is
/// one of, values yielded into the host's `collect`, an effect of the
/// program's own, and two at once; and a guest that fails failing its host.
#[test]
fn a_guest_uses_its_hosts_handlers() {
    let uses = "use Std.Thread as Thread\nuse Std.Thread (Remote, With)\nuse Std.Log as Log\nuse Std.State as State\n\
                use Std.State (get, put, modify, State)\nuse Std.Yield as Yield\nuse Std.Collections.List (sum, length)\n\n\
                effect Ask where\n  ask : () -> Int\n\n\
                forwardAsk : (p : [] Remote (With Ask e)) -> (body : (u : ()) -> a ! {Ask | r}) -> a ! {Thread | r}\n\
                forwardAsk p body = handle body () with\n  ask u k -> k (Thread.remote p (\\v -> ask ()))\n\n\
                work : Int -> Int ! Log\nwork n = let u = Log.info (\"working on \" ++ showInt n) in let w = Log.warn \"done\" in n * 2\n\n\
                hosted : (body : [] ((p : [] Remote e) -> a ! Eff)) -> a ! {e | Thread}\n\
                hosted body = let h = Thread.host () in Thread.awaitHosted (Thread.spawnHosted h body)\n\n";
    // the lines a guest says are the host's handler's to capture, in order
    assert_eq!(
        value_on_both(&format!("{uses}Log.captured (\\u -> hosted (\\p -> Log.forward p (\\v -> work 4)))")),
        "(8, #[(Info, \"working on 4\"), (Warn, \"done\")])"
    );
    // and every guest's, each in its own order
    assert_eq!(
        value_on_both(&format!("{uses}case Log.captured (\\u -> Thread.parMapHosted (\\p n -> Log.forward p (\\v -> work n)) (1 :: 2 :: 3 :: Nil)) of {{ (xs, said) -> (xs, length said) }}")),
        "(#[2, 4, 6], 6)"
    );
    // one state, the host's: a guest's `put` is the host's to see
    assert_eq!(
        value_on_both(&format!("{uses}State.run 10 (\\u -> let a = hosted (\\p -> State.forward p (\\v -> let w = put (get () + 5) in get ())) in (a, get ()))")),
        "((15, 15), 15)"
    );
    // a change asked for whole is never split by another guest's
    assert_eq!(
        value_on_both(&format!("{uses}State.run 100 (\\u -> sum (Thread.parMapHosted (\\p n -> let w = Thread.remote p (\\v -> modify (\\s -> s + n)) in n) (1 :: 2 :: 3 :: 4 :: Nil)))")),
        "(10, 110)"
    );
    // what a guest yields, the host's `collect` gathers
    assert_eq!(
        value_on_both(&format!("{uses}Yield.collect (\\u -> hosted (\\p -> Yield.forward p (\\v -> Yield.each (1 :: 2 :: 3 :: Nil))))")),
        "#[1, 2, 3]"
    );
    // an effect of the program's own
    assert_eq!(
        value_on_both(&format!("{uses}handle hosted (\\p -> forwardAsk p (\\u -> ask () + ask () * 10)) with {{ ask u k -> k 7 }}")),
        "77"
    );
    // a host of two effects, each forwarded by its own handler
    assert_eq!(
        value_on_both(&format!(
            "{uses}effect Shared = {{Log, State Int}}\n\n\
             step : Int -> Int ! {{Log, State Int}}\nstep n = let u = Log.info (\"adding \" ++ showInt n) in let v = put (get () + n) in get ()\n\n\
             both : (p : [] Remote Shared) -> Int -> Int ! Runtime\nboth p n = Log.forward p (\\u -> State.forward p (\\v -> step n))\n\n\
             State.run 10 (\\u -> Log.captured (\\v -> hosted (\\p -> both p 5)))"
        )),
        "((15, #[(Info, \"adding 5\")]), 15)"
    );
    // a guest that fails, here after asking, fails its host with its message
    for runtime in [idyllic::runtime::Runtime::Glade, idyllic::runtime::Runtime::Silo] {
        let src = format!("{uses}handle hosted (\\p -> forwardAsk p (\\u -> 10 / (ask () - 7))) with {{ ask u k -> k 7 }}");
        let package = pipeline::PackageSource::single("Main", "Main.idl", &src);
        let out = pipeline::run_package_on(&package, &OPTS, Vec::new(), runtime);
        assert!(out.diagnostics.is_empty(), "{:#?}", out.diagnostics);
        assert!(matches!(&out.evaluation, Some(Evaluation::Stopped(why)) if why.contains("division by zero")), "{:?}", out.evaluation);
    }
    // an `abort` in a guest fails it, after what it asked for was done, and
    // its host with the message; one guest of several failing so fails them
    // all, rather than leaving the host waiting
    assert_eq!(
        evaluation_on_both(&format!("{uses}hosted (\\p -> Log.forward p (\\v -> let n = work 1 in abort \"guest gave up\" + n))")),
        Some(Evaluation::Stopped("guest gave up".into()))
    );
    assert_eq!(
        evaluation_on_both(&format!("{uses}Thread.parMapHosted (\\p n -> if n == 2 then abort \"two\" else n) (1 :: 2 :: 3 :: Nil)")),
        Some(Evaluation::Stopped("two".into()))
    );
}

/// What forwarding cannot do soundly is refused: a thread started plainly
/// cannot reach a handler of its parent's (and is told of guests); an
/// effect whose operation may be resumed more than once has no host, a
/// guest going on once from where it asked; and a value used once is never
/// sent, so an operation taking a mutable array is not forwarded.
#[test]
fn what_a_guest_cannot_ask_for_is_refused() {
    let plain = "use Std.Thread as Thread\n\neffect Ask where\n  ask : () -> Int\n\n\
                 handle Thread.await (Thread.spawn (\\u -> ask ())) with { ask u k -> k 1 }";
    let out = pipeline::run(plain, &OPTS);
    let d = out.diagnostics.iter().find(|d| d.message == "effects not allowed").expect("refused");
    assert!(d.help.iter().any(|h| h.contains("spawnHosted")), "{d:?}");
    let many = "use Std.Thread as Thread\n\neffect Choose where\n  @many flip : () -> Bool\n\n\
                f : (h : [] Thread.Host Choose) -> () ! Thread\nf h = ()\n\n1";
    assert!(rejected(many).iter().any(|m| m.contains("type mismatch")), "{:?}", rejected(many));
    let many_with = "use Std.Thread as Thread\nuse Std.Thread (Remote, With)\n\neffect Choose where\n  @many flip : () -> Bool\n\n\
                     f : (p : [] Remote (With Choose e)) -> () ! Thread\nf p = ()\n\n1";
    assert!(rejected(many_with).iter().any(|m| m.contains("type mismatch")), "{:?}", rejected(many_with));
    let linear = "use Std.Thread as Thread\nuse Std.Thread (Remote, With)\nuse Std.Collections.Mut.Array (MArray)\n\n\
                  effect Keep where\n  keep : MArray Int -> ()\n\n\
                  forwardKeep : (p : [] Remote (With Keep e)) -> (body : (u : ()) -> a ! {Keep | r}) -> a ! {Thread | r}\n\
                  forwardKeep p body = handle body () with\n  keep m k -> k (Thread.remote p (\\v -> keep m))\n\n1";
    assert!(rejected(linear).iter().any(|m| m == "a linear value used more than once"), "{:?}", rejected(linear));
}

/// Another program run to its end, its exit status and what it wrote kept,
/// on Glade and on Silo: one that writes, one that fails, one that is not
/// there, and one given a directory and a variable.
#[test]
fn a_program_is_run_and_what_it_wrote_kept() {
    let shown = "use Std.Process (Output, run, runCommand, command, withArgs, withDir, withEnv, runOk)\n\n\
                 shown : Result String Output -> String\n\
                 shown (Ok out) = showInt out.status ++ \"|\" ++ out.stdout ++ \"|\" ++ out.stderr\n\
                 shown (Err why) = \"did not start\"\n\n";
    assert_eq!(value_on_both(&format!("{shown}shown (run \"echo\" #[\"hello\", \"world\"])")), "\"0|hello world\\n|\"");
    assert_eq!(
        value_on_both(&format!("{shown}shown (run \"sh\" #[\"-c\", \"echo out; echo err >&2; exit 3\"])")),
        "\"3|out\\n|err\\n\""
    );
    assert_eq!(value_on_both(&format!("{shown}shown (run \"idyll-no-such-program\" Nil)")), "\"did not start\"");
    let cmd = "command \"sh\" |> withArgs #[\"-c\", \"pwd; echo $GREETING\"] |> withDir \"/\" |> withEnv \"GREETING\" \"hi\"";
    assert_eq!(value_on_both(&format!("{shown}shown (runCommand ({cmd}))")), "\"0|/\\nhi\\n|\"");
    assert_eq!(value_on_both(&format!("{shown}runOk \"printf\" #[\"%s\", \"ok\"]")), "Ok \"ok\"");
    let failed = value_on_both(&format!("{shown}runOk \"sh\" #[\"-c\", \"echo no >&2; exit 1\"]"));
    assert_eq!(failed, "Err \"sh exited with status 1: no\\n\"");
}

/// A program run with what it writes going where this one's does: Glade
/// passes its standard output on, and only its status is answered.
#[test]
fn a_program_run_inheriting_writes_where_this_one_does() {
    let src = "use Std.Process (runInherit, runCommandInherit, command, withArgs)\n\n\
               (runInherit \"sh\" #[\"-c\", \"echo inherited; exit 4\"], runCommandInherit (command \"idyll-no-such-program\"))\n";
    let out = pipeline::run(src, &OPTS);
    assert!(out.diagnostics.is_empty(), "{:#?}", out.diagnostics);
    assert_eq!(out.printed, "inherited\n");
    let Some(Evaluation::Value(v)) = out.evaluation else { panic!("ran to {:?}", out.evaluation) };
    assert!(v.starts_with("(Ok 4, Err \""), "{v}");
    let silo = value_on_silo(src);
    assert!(silo.starts_with("(Ok 4, Err \""), "{silo}");
}

/// `readExact` by a handler of `Stdin`: so many bytes at a time, and
/// `Nothing` once fewer are left than it asks for. And `readText`, the rest
/// of the lines as one string.
#[test]
fn bytes_are_read_exactly_and_the_rest_as_text() {
    let src = "use Std.Console (withStdin, withInput, readText)\nuse Std.Collections.Vector as V\n\n\
               (withStdin \"Content-Length: 5\\r\\n\\r\\nhelloworld\" (\\(u : ()) -> (readExact 21, readExact 5, readExact 9, readExact 5, readExact 0)), \
               withInput (V.fromList (\"a\" :: \"b\" :: Nil)) (\\(u : ()) -> readText ()))\n";
    assert_eq!(
        value_on_both(src),
        "((Just \"Content-Length: 5\\r\\n\\r\\n\", Just \"hello\", Nothing, Nothing, Just \"\"), \"a\\nb\\n\")"
    );
}

/// `readExact` of the real input, on Glade and as a program Silo built: a
/// message framed by its length, as the Language Server Protocol frames one,
/// read after its header line, and then the input running out.
#[test]
fn bytes_are_read_exactly_from_standard_input() {
    use std::io::Write;
    let src = "use Std.Console (println)\nuse Std.String as S\n\n\
               main : () -> () ! Eff\n\
               main () = case readLine () of\n  \
                 Nothing -> println \"no header\"\n  \
                 Just header -> case S.toInt (S.drop header 16) of\n    \
                   Nothing -> println \"no length\"\n    \
                   Just n -> let blank = readLine () in case readExact n of\n      \
                     Nothing -> println \"short\"\n      \
                     Just body -> let u = println body in case readExact 100 of\n        \
                       Nothing -> println \"then the end\"\n        \
                       Just more -> println more\n";
    let out = pipeline::compile(src, &OPTS);
    assert!(out.diagnostics.is_empty(), "{:#?}", out.diagnostics);
    let cut = out.cut.expect("lowered");
    let input = b"Content-Length: 11\r\n\r\nhello\nthere and a little more";
    let fed = |mut cmd: std::process::Command| {
        let mut child = cmd
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .expect("it runs");
        child.stdin.take().expect("piped").write_all(input).expect("written");
        let out = child.wait_with_output().expect("it runs");
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let dir = std::env::temp_dir().join(format!("idyllic-read-exact-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a directory");
    let file = dir.join("main.cut");
    std::fs::write(&file, &cut).expect("written");
    let mut glade = std::process::Command::new(idyllic::runtime::executable(idyllic::runtime::Runtime::Glade));
    glade.arg("run").arg(&file);
    assert_eq!(fed(glade), "hello\nthere\nthen the end\n");
    let exe = idyllic::runtime::build(&cut, idyllic::runtime::Runtime::Silo, &dir, "main").expect("native code");
    assert_eq!(fed(std::process::Command::new(exe)), "hello\nthere\nthen the end\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `Std.Num.BigInt`, and `big`, which reads one from its decimal digits.
const BIG: &str = "use Std.Num.BigInt (BigInt, fromInt, fromString, show, pow)\nuse Std.Num.BigInt as B\n\n\
                   big : String -> BigInt\nbig s = case fromString s of\n  Just x -> x\n  Nothing -> B.zero\n\n";

/// The value of `e` under [`BIG`]'s `use`s, on Glade.
fn with_big(e: &str) -> String {
    value(&format!("{BIG}{e}\n"))
}

/// What `e`, a `BigInt`, is in decimal.
fn big(e: &str) -> String {
    with_big(&format!("show ({e})")).trim_matches('"').to_string()
}

#[test]
fn big_ints_are_made_from_ints_and_digits_and_shown() {
    assert_eq!(big("fromInt 0"), "0");
    assert_eq!(big("fromInt (0 - 42)"), "-42");
    // `Int`'s ends, the smallest of which has no `Int` negation
    assert_eq!(big("fromInt 9223372036854775807"), "9223372036854775807");
    assert_eq!(big("fromInt (0 - 9223372036854775807 - 1)"), "-9223372036854775808");
    assert_eq!(big("big \"-000123\""), "-123");
    assert_eq!(big("big \"1606938044258990275541962092341162602522202993782792835301376\""), "1606938044258990275541962092341162602522202993782792835301376");
    // a literal is one where a `BigInt` is wanted, through `fromInt`
    assert_eq!(big("(5 : BigInt) + 7"), "12");
    assert_eq!(with_big("display (fromInt 12) ++ \" \" ++ debug (fromInt (0 - 3))"), "\"12 -3\"");
}

#[test]
fn big_ints_read_from_text_only_what_is_digits() {
    let read = |s: &str| with_big(&format!("case fromString \"{s}\" of\n  Just x -> show x\n  Nothing -> \"none\""));
    assert_eq!(read("0"), "\"0\"");
    assert_eq!(read("-0"), "\"0\"");
    for bad in ["", "-", "12a", "+5", " 1", "1.5", "--1"] {
        assert_eq!(read(bad), "\"none\"", "{bad:?}");
    }
    // hexadecimal and the other bases, letters in either case
    assert_eq!(with_big("case B.fromHex \"-DEADbeef\" of\n  Just x -> show x\n  Nothing -> \"none\""), "\"-3735928559\"");
    assert_eq!(with_big("B.toHex (fromInt 3735928559)"), "\"deadbeef\"");
    assert_eq!(with_big("B.toStringRadix 2 (fromInt (0 - 10))"), "\"-1010\"");
    assert_eq!(with_big("B.toStringRadix 36 (fromInt 1295)"), "\"zz\"");
    assert_eq!(with_big("case B.fromStringRadix 36 \"ZZ\" of\n  Just x -> show x\n  Nothing -> \"none\""), "\"1295\"");
    assert_eq!(with_big("case B.fromStringRadix 8 \"8\" of\n  Just x -> show x\n  Nothing -> \"none\""), "\"none\"");
    // round trips, through each base, of numbers of many limbs
    let n = "(pow (fromInt 3) 100 - fromInt 1)";
    for radix in [2, 7, 10, 16, 36] {
        assert_eq!(
            big(&format!("case B.fromStringRadix {radix} (B.toStringRadix {radix} (B.negate {n})) of\n  Just x -> x\n  Nothing -> B.zero")),
            "-515377520732011331036461129765621272702107522000",
            "base {radix}"
        );
    }
}

#[test]
fn big_int_arithmetic_carries_across_limbs() {
    assert_eq!(big("fromInt 2147483647 + fromInt 1"), "2147483648");
    assert_eq!(big("pow (fromInt 2) 93 - fromInt 1 + fromInt 1"), "9903520314283042199192993792");
    assert_eq!(big("pow (fromInt 2) 124 - fromInt 1"), "21267647932558653966460912964485513215");
    assert_eq!(big("fromInt 4611686018427387903 * fromInt 4611686018427387903"), "21267647932558653957237540927630737409");
    // past `Int`, where an `Int` would wrap
    assert_eq!(big("fromInt 9223372036854775807 + fromInt 1"), "9223372036854775808");
    assert_eq!(big("pow (fromInt 2) 200"), "1606938044258990275541962092341162602522202993782792835301376");
    // the signs
    assert_eq!(big("fromInt 5 - big \"100000000000000000000\""), "-99999999999999999995");
    assert_eq!(big("big \"-100000000000000000000\" + big \"100000000000000000000\""), "0");
    assert_eq!(big("big \"-100000000000000000000\" * fromInt (0 - 3)"), "300000000000000000000");
    assert_eq!(big("B.negate (big \"-7\") * fromInt 0"), "0");
    assert_eq!(big("B.abs (big \"-100000000000000000000\")"), "100000000000000000000");
    assert_eq!(with_big("(B.sign (fromInt (0 - 9)), B.sign B.zero, B.sign (pow (fromInt 7) 40))"), "(-1, 0, 1)");
}

#[test]
fn big_ints_count_a_hundred_factorial() {
    // written once for every integer type, and run on a `BigInt`
    let factorial = "@terminating\nfactorial : {n : Type} -> Integer n => PartialEq n => Sub n => Mul n => (k : [] n) -> n\n\
                     factorial k = if k == 0 then 1 else k * factorial (k - 1)\n\n";
    assert_eq!(
        with_big(&format!("{factorial}show (factorial (fromInt 100))")).trim_matches('"'),
        "93326215443944152681699238856266700490715968264381621468592963895217599993229915608941463976156518286253697920827223758251185210916864000000000000000000000000"
    );
    assert_eq!(value_on_both(&format!("{BIG}{factorial}show (factorial (fromInt 30))")), "\"265252859812191058636308480000000\"");
}

#[test]
fn big_int_division_rounds_as_ints_do() {
    // `/` and `%` toward zero, as `Int`'s; `divMod` toward negative infinity
    for (a, b, quot, rem, div, modulo) in
        [(7, 2, 3, 1, 3, 1), (-7, 2, -3, -1, -4, 1), (7, -2, -3, 1, -4, -1), (-7, -2, 3, -1, 3, -1)]
    {
        let x = format!("(fromInt ({a}))").replace("(-", "(0 - ");
        let y = format!("(fromInt ({b}))").replace("(-", "(0 - ");
        assert_eq!(
            with_big(&format!("(toInt ({x} / {y}), toInt ({x} % {y}), toInt (B.floorDiv {x} {y}), toInt (B.floorMod {x} {y}))")),
            format!("({quot}, {rem}, {div}, {modulo})"),
            "{a} and {b}"
        );
        // and as `Int`'s own
        assert_eq!(value(&format!("(({a}) / ({b}), ({a}) % ({b}))").replace("(-", "(0 - ")), format!("({quot}, {rem})"));
    }
    // many limbs over many
    let x = "(pow (fromInt 2) 100 + fromInt 12345)";
    let y = "(B.negate (pow (fromInt 2) 70 + fromInt 3))";
    assert_eq!(big(&format!("{x} / {y}")), "-1073741823");
    assert_eq!(big(&format!("{x} % {y}")), "1180591620714190090300");
    assert_eq!(big(&format!("B.floorDiv {x} {y}")), "-1073741824");
    assert_eq!(big(&format!("B.floorMod {x} {y}")), "-3221213127");
    assert_eq!(big(&format!("{x} / ({x} + fromInt 1)")), "0");
    assert_eq!(big(&format!("({x} * {y}) / {y} - {x}")), "0");
    // quotient limbs guessed one too large, which algorithm D puts back
    assert_eq!(
        big("big \"73827624999109059941659622692462338269401279170252636161\" / big \"10633823986086367607184854863275098111\""),
        "6942716476754501937"
    );
    assert_eq!(
        big("big \"73827624999109059941659622692462338269401279170252636161\" % big \"10633823986086367607184854863275098111\""),
        "1045409446618559182240170645638095154"
    );
}

#[test]
fn big_int_division_by_zero_stops_as_an_ints_does() {
    for e in ["fromInt 5 / B.zero", "pow (fromInt 10) 30 % fromInt 0", "B.floorDiv (fromInt 1) B.zero", "B.sqrt (fromInt (0 - 4))"] {
        let out = pipeline::run(&format!("{BIG}toInt ({e})\n"), &OPTS);
        match out.evaluation {
            Some(Evaluation::Stopped(why)) => assert!(why.contains("by zero"), "{e}: {why}"),
            other => panic!("{e} ran to {other:?}"),
        }
    }
}

#[test]
fn big_ints_compare() {
    assert_eq!(
        with_big("(fromInt (0 - 1) < fromInt 1, pow (fromInt 2) 64 > pow (fromInt 2) 63, B.negate (pow (fromInt 2) 64) < B.negate (pow (fromInt 2) 63), \
                  big \"123456789012345678901\" == big \"123456789012345678901\", big \"123456789012345678901\" != big \"123456789012345678900\", \
                  fromInt 3 <= fromInt 3, fromInt 3 >= fromInt 4)"),
        "(True, True, True, True, True, True, False)"
    );
    assert_eq!(
        with_big("use Std.Cmp (compare)\n\n(compare (fromInt 1) (fromInt 2), compare B.zero B.zero, compare (pow (fromInt 2) 100) (fromInt (0 - 5)))"),
        "(Less, Equal, Greater)"
    );
    assert_eq!(big("B.max (fromInt (0 - 7)) (fromInt 2) + B.min (pow (fromInt 2) 70) (fromInt 1)"), "3");
}

#[test]
fn big_ints_convert_to_ints_and_floats() {
    let exact = |e: &str| with_big(&format!("B.toIntExact ({e})"));
    assert_eq!(exact("fromInt 9223372036854775807"), "Just 9223372036854775807");
    assert_eq!(exact("fromInt 9223372036854775807 + fromInt 1"), "Nothing");
    assert_eq!(exact("fromInt (0 - 9223372036854775807 - 1)"), "Just -9223372036854775808");
    assert_eq!(exact("fromInt (0 - 9223372036854775807 - 1) - fromInt 1"), "Nothing");
    assert_eq!(exact("B.zero"), "Just 0");
    // `toInt` keeps the low 64 bits, as a conversion to a sized integer does
    assert_eq!(with_big("(toInt (pow (fromInt 2) 64 + fromInt 5), toInt (fromInt 9223372036854775807 + fromInt 1), toInt (fromInt (0 - 12)))"), "(5, -9223372036854775808, -12)");
    assert_eq!(with_big("(toFloat (pow (fromInt 2) 100), B.toFloat (fromInt (0 - 3)))"), "(1267650600228229401496703205376.0, -3.0)");
}

#[test]
fn big_int_powers_roots_and_divisors() {
    assert_eq!(big("pow (fromInt 3) 100"), "515377520732011331036461129765621272702107522001");
    assert_eq!(big("pow (fromInt (0 - 2)) 3"), "-8");
    assert_eq!(big("pow B.zero 0"), "1");
    assert_eq!(with_big("(show (pow (fromInt 2) (0 - 1)), show (pow (fromInt (0 - 1)) (0 - 3)))"), "(\"0\", \"-1\")");
    assert_eq!(big("B.gcd (pow (fromInt 2) 100) (pow (fromInt 6) 50)"), "1125899906842624");
    assert_eq!(big("B.gcd (fromInt (0 - 12)) (fromInt 18)"), "6");
    assert_eq!(big("B.gcd B.zero B.zero"), "0");
    assert_eq!(big("B.lcm (pow (fromInt 2) 40 * fromInt 3) (pow (fromInt 2) 10 * pow (fromInt 5) 20)"), "314572800000000000000000000");
    assert_eq!(big("B.sqrt (pow (fromInt 10) 40 + fromInt 7)"), "100000000000000000000");
    assert_eq!(big("B.sqrt (pow (fromInt 2) 201)"), "1792728671193156477399422023278");
    assert_eq!(with_big("(B.isEven (pow (fromInt 2) 80), B.isOdd (fromInt (0 - 3)), B.bitLength (fromInt (0 - 255)), B.bitLength B.zero)"), "(True, True, 8, 0)");
}

#[test]
fn big_int_bits_are_twos_complement() {
    let bits = "use Std.Num.Bits (bitAnd, bitOr, bitXor, bitNot, shl, shr, popCount)\n\n";
    let b = |e: &str| value(&format!("{BIG}{bits}show ({e})\n")).trim_matches('"').to_string();
    assert_eq!(b("shl (fromInt 1) 100"), "1267650600228229401496703205376");
    assert_eq!(b("shr (B.negate (pow (fromInt 2) 70)) 3"), "-147573952589676412928");
    assert_eq!(b("shr (B.negate (pow (fromInt 2) 70) - fromInt 1) 70"), "-2");
    assert_eq!(b("shr (fromInt (0 - 1)) 1000"), "-1");
    assert_eq!(b("shl (pow (fromInt 2) 40) (0 - 38)"), "4");
    assert_eq!(b("bitAnd (fromInt (0 - 5)) (pow (fromInt 2) 65 + fromInt 3)"), "36893488147419103235");
    assert_eq!(b("bitOr (fromInt (0 - 5)) (pow (fromInt 2) 65)"), "-5");
    assert_eq!(b("bitXor (B.negate (pow (fromInt 2) 64)) (pow (fromInt 2) 64 - fromInt 1)"), "-1");
    assert_eq!(b("bitNot (pow (fromInt 2) 64)"), "-18446744073709551617");
    assert_eq!(value(&format!("{BIG}{bits}(popCount (pow (fromInt 2) 100 - fromInt 1), popCount (fromInt (0 - 5)), B.testBit (fromInt (0 - 2)) 0, B.testBit (fromInt (0 - 2)) 500)\n")), "(100, 2, False, True)");
}

#[test]
fn big_ints_hash_by_value() {
    // equal values made differently hash alike, as a `HashMap` needs
    assert_eq!(
        with_big("use Std.Hash (hash)\nuse Std.Collections.HashMap as HashMap\n\n\
                  (hash (pow (fromInt 2) 100) == hash (big \"1267650600228229401496703205376\"), hash (fromInt 1) == hash (fromInt (0 - 1)), \
                  HashMap.lookup (pow (fromInt 10) 30) (HashMap.insert (big \"1000000000000000000000000000000\") 7 (HashMap.insert (fromInt 3) 1 HashMap.empty)))"),
        "(True, False, Just 7)"
    );
}
/// `Std.Terminal` on both runtimes, its tests: keys, pastes and
/// changes of size given by `withEvents`, with no terminal, crossing to the
/// runtime's numbers and back.
#[test]
fn terminal_events_are_read() {
    let uses = "use Std.Terminal (Event, Code, Key, key, ctrl, alt, nextEvent, nextKey, withEvents, withRawMode, enterRaw, size)\n\
                use Std.Collections.Vector as V\n\n\
                six : () -> List Event ! Terminal\n\
                six u = let a = nextEvent () in let b = nextEvent () in let c = nextEvent () in let d = nextEvent () in let e = nextEvent () in let f = nextEvent () in a :: b :: c :: d :: e :: f :: Nil\n\n\
                held : (c : Code) -> Key\n\
                held c = Key { code = c, ctrl = True, alt = False, shift = True }\n\n\
                codes : List Code\n\
                codes = Code.Enter :: Code.Tab :: Code.Backspace :: Code.Delete :: Code.Escape :: Code.Up :: Code.Down :: Code.Left :: Code.Right :: Code.Home :: Code.End :: Code.PageUp :: Code.PageDown :: Code.Insert :: Code.Function 5 :: Nil\n\n\
                keys : (ks : List Key) -> List (Maybe Key) ! Terminal\n\
                keys Nil = Nil\n\
                keys (k :: rest) = let got = nextKey () in got :: keys rest\n\n";
    // each as it was given, then closed
    let given = "Event.Pressed (key (Code.Character \"\u{e9}\")) :: Event.Pressed (ctrl \"f\") :: Event.Pasted \"a\\nb\" :: Event.Resized :: Event.Pressed (alt Code.Enter) :: Nil";
    assert_eq!(
        value_on_both(&format!("{uses}let given = {given} in withEvents (V.fromList given) six == Std.Collections.List.append given (Event.Closed :: Nil)")),
        "True"
    );
    // every key, with what was held, survives the crossing
    assert_eq!(
        value_on_both(&format!("{uses}let ks = Std.Collections.List.map held codes in withEvents (V.fromList (Std.Collections.List.map Event.Pressed ks)) (\\(v : ()) -> keys ks) == Std.Collections.List.map Just ks")),
        "True"
    );
    // nextKey passes over what is not a key
    assert_eq!(
        value_on_both(&format!("{uses}withEvents (V.fromList (Event.Resized :: Event.Pasted \"p\" :: Event.Pressed (key Code.Up) :: Nil)) (\\(v : ()) -> let a = nextKey () in (a, nextKey ())) == (Just (key Code.Up), Nothing)")),
        "True"
    );
    // raw mode and the size need no terminal
    assert_eq!(value_on_both(&format!("{uses}withEvents V.empty (\\(v : ()) -> withRawMode (\\(x : ()) -> (enterRaw (), size ())))")), "(True, 80, 24)");
    // a key's fields, from another module
    assert_eq!(value_on_both(&format!("{uses}let k = ctrl \"x\" in (k.ctrl, k.alt, Std.Terminal.keyCode k == Code.Character \"x\")")), "(True, False, True)");
    // the runtime's own, with no terminal: no raw mode, no size, and the
    // input closed
    assert_eq!(value_on_both(&format!("{uses}let raw = enterRaw () in let s = size () in let e = nextEvent () in (raw, s, e == Event.Closed)")), "(False, (0, 0), True)");
}

/// `Std.Net` on both runtimes, its tests: on one thread, a
/// connection is made before it is accepted, and what is written waits in
/// the system until it is read.
#[test]
fn a_stream_carries_what_is_written_to_it() {
    let uses = "use Std.Net as Net\nuse Std.Collections.Vector as V\n\n\
                unwrapOr : {a : Type} -> Result String a -> a -> a\n\
                unwrapOr (Ok x) d = x\n\
                unwrapOr (Err e) d = d\n\n\
                carried : () -> (String, Int, String) ! Eff\n\
                carried u = case Net.listen \"127.0.0.1\" 0 of\n\
                \x20 Err why -> (\"listen \" ++ why, 0, \"\")\n\
                \x20 Ok l -> case Net.connect \"127.0.0.1\" (unwrapOr (Net.port l) 0) of\n\
                \x20   Err why -> (\"connect \" ++ why, 0, \"\")\n\
                \x20   Ok c -> case Net.accept l of\n\
                \x20     Err why -> (\"accept \" ++ why, 0, \"\")\n\
                \x20     Ok (s, peer) ->\n\
                \x20       let a = Net.writeText c \"hello\" in\n\
                \x20       let b = Net.close c in\n\
                \x20       let got = unwrapOr (Net.readText s 64) \"\" in\n\
                \x20       let rest = unwrapOr (Net.read s 64) (Std.Bytes.fromString \"?\") in\n\
                \x20       let x = Net.close s in\n\
                \x20       let again = Net.close s in\n\
                \x20       let y = Net.closeListener l in\n\
                \x20       (got, Std.Collections.Array.length rest, Std.String.take peer 10)\n\n\
                refused : () -> Bool ! Eff\n\
                refused u = case Net.connect \"127.0.0.1\" 1 of\n\
                \x20 Ok s -> let c = Net.close s in True\n\
                \x20 Err why -> why != \"\"\n\n";
    assert_eq!(value_on_both(&format!("{uses}carried ()")), "(\"hello\", 0, \"127.0.0.1:\")");
    assert_eq!(value_on_both(&format!("{uses}refused ()")), "True");
    assert_eq!(value_on_both(&format!("{uses}V.len (unwrapOr (Net.lookup \"localhost\") V.empty) > 0")), "True");
}

/// `Std.Tls` on both runtimes: a server on a thread of its own, with a
/// certificate an authority of the test's signed for `localhost`, and a
/// client that trusts that authority; and one that asks for another name,
/// which the handshake refuses.
#[test]
fn a_tls_session_carries_what_is_written_to_it() {
    let dir = std::env::temp_dir().join(format!("idyll-std-tls-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("ca.pem"), TEST_CA).unwrap();
    std::fs::write(dir.join("cert.pem"), TEST_CERT).unwrap();
    std::fs::write(dir.join("key.pem"), TEST_KEY).unwrap();
    let dir = dir.display();
    let src = format!(
        "use Std.Net as Net\nuse Std.Tls as Tls\nuse Std.Thread as Thread\n\n\
         serveOne : (l : Net.Listener) -> String ! Runtime\n\
         serveOne l = case Net.accept l of\n\
         \x20 Err why -> \"accept \" ++ why\n\
         \x20 Ok (plain, peer) -> case Tls.accept plain \"{dir}/cert.pem\" \"{dir}/key.pem\" of\n\
         \x20   Err why -> \"refused\"\n\
         \x20   Ok s -> case Net.readText s 64 of\n\
         \x20     Err why -> \"read \" ++ why\n\
         \x20     Ok got -> let w = Net.writeText s (\"you said \" ++ got) in let c = Net.close s in got\n\n\
         client : (p : Int) -> (name : String) -> String ! Eff\n\
         client p name = case Net.connect \"127.0.0.1\" p of\n\
         \x20 Err why -> \"connect \" ++ why\n\
         \x20 Ok plain -> case Tls.connectTrusting plain name \"{dir}/ca.pem\" of\n\
         \x20   Err why -> if Std.String.contains \"example.com\" why then \"not for that name\" else why\n\
         \x20   Ok s -> let w = Net.writeText s \"hi\" in case Net.readText s 64 of\n\
         \x20     Err why -> \"read \" ++ why\n\
         \x20     Ok back -> let c = Net.close s in back\n\n\
         both : (name : String) -> (String, String) ! Eff\n\
         both name = case Net.listen \"127.0.0.1\" 0 of\n\
         \x20 Err why -> (why, \"\")\n\
         \x20 Ok l -> case Net.port l of\n\
         \x20   Err why -> (why, \"\")\n\
         \x20   Ok p -> let t = Thread.spawn (\\(v : ()) -> serveOne l) in let back = client p name in let served = Thread.await t in let c = Net.closeListener l in (back, served)\n\n\
         (both \"localhost\", both \"example.com\")"
    );
    assert_eq!(value_on_both(&src), "((\"you said hi\", \"hi\"), \"not for that name\", \"refused\")");
}

/// `Std.Http`: its tests, through what it makes public
/// (`std/Http.idl`), each check that fails named with what it got. Servers
/// and clients on one thread where they can be, a thread of their own where
/// both ends wait. All of them on Glade; on Silo, whose build of all of
/// them takes longer than a test may, a request answered, a chunked body
/// and a URL.
#[test]
fn http_is_served_and_asked() {
    let checks = include_str!("std/Http.idl");
    assert_eq!(value(&format!("{checks}\nchecks ()\n")), "#[]");
    let some = "all (aRequestIsAnsweredOverAConnection () :: aChunkedBodyIsJoined () :: aUrlIsTakenApart () :: Nil)";
    assert_eq!(value_on_silo(&format!("{checks}\n{some}\n")), "#[]");
}

// A test authority, and a certificate it signed for `localhost` with its
// key, good until 2036: for `Std.Tls`'s test alone.
const TEST_CA: &str = "\
-----BEGIN CERTIFICATE-----\n\
MIIDEjCCAfqgAwIBAgIUEOtnQMgxTGMK15l1NkZjqZd/+pIwDQYJKoZIhvcNAQEL\n\
BQAwEjEQMA4GA1UEAwwHVGVzdCBDQTAeFw0yNjEyMjExMzMxMzNaFw0zNjEyMTgx\n\
MzMxMzNaMBIxEDAOBgNVBAMMB1Rlc3QgQ0EwggEiMA0GCSqGSIb3DQEBAQUAA4IB\n\
DwAwggEKAoIBAQDbFGHyHshZS8/p46DRMSKUG+LPptZDQRZ4goAKzZnwlCSUdSQO\n\
wB4pG0xn69w02vJPY+dNGGFUmUzkDWS1l8qpOQwa1niKPsedhtG5f9Pu6aIlgkgX\n\
PqwINSKb4CSoA+UdncVXXkVDIc2Xw87si58h/JW95biU5hEfdUqTAyp+/9uBr0zC\n\
m2QxDdO0YP3QiD8Uu+XrzqgDmR2N47pkt/5kgJKycEjsB/gvzbnVVWvYnbQECTha\n\
2KjDMaG7jFOgnnRD2jjDyEMOORad1oxyq/kaBMejN7xEkPu2jKW3mmQvtbo5pGim\n\
3i2CdTgOvSSYdSQ2/3GeyTphcFscYY+O75iXAgMBAAGjYDBeMB0GA1UdDgQWBBTn\n\
qlc46i/FAb0HS85sJbPq4h8TWjAfBgNVHSMEGDAWgBTnqlc46i/FAb0HS85sJbPq\n\
4h8TWjAPBgNVHRMBAf8EBTADAQH/MAsGA1UdDwQEAwICBDANBgkqhkiG9w0BAQsF\n\
AAOCAQEASCdla7T9sPSS+wukU3oS3DEOKQcGtbne8MhIR1GN6nUSN5b/0+enBQPN\n\
KhYA0aR3Y+k1jxjt1xI9MEbbej3gBcC3AlRo8wQKyvF7Wbgo0eHq3t4vUSdxTTf2\n\
ztYmFwfgCnPC1m4WugpPk7qUdeDdTHSAk8hN+WLUT7GE6aTOaLaF2yZuGABF1OjB\n\
FBtiWPekgAAcB0Z/nXYe8TK5whSvy9728NGmE1owD7u7xkQBm4vX65rtTtJs4tZy\n\
is3J8ZnguBpFthMaY2ceA5oHIsWgH9LkN8ZMjqjA6ah2HjXuExqrJ9Vj38WC70US\n\
tf6c/wFgZXqpmluyhu65sSca4sIfSw==\n\
-----END CERTIFICATE-----\n\
";
const TEST_CERT: &str = "\
-----BEGIN CERTIFICATE-----\n\
MIIDLDCCAhSgAwIBAgIUUO7xdNszPeufBataCUP7xJ0kIx4wDQYJKoZIhvcNAQEL\n\
BQAwEjEQMA4GA1UEAwwHVGVzdCBDQTAeFw0yNjEyMjExMzMxMzNaFw0zNjEyMTgx\n\
MzMxMzNaMBQxEjAQBgNVBAMMCWxvY2FsaG9zdDCCASIwDQYJKoZIhvcNAQEBBQAD\n\
ggEPADCCAQoCggEBANTZ68Ki2yxZ+AgNdxetjZUrKGmrCYTwGk5MwOfipuyVYjOJ\n\
9hJAy+61DsLxvPEloP2Tq2zmXq5UhKfqdTynJNXXc3/fNBglwy8pnlH21hCBLvBN\n\
xG1K8RYjVBF9HuhvtirOG9KXOkFSlhem6NLOQDsYYktqG4rJRO2SnIQwIc0A0h1S\n\
mygkWX5jB9uKFOITUqliYfw2hxpbwaHGqCoLOZ4451eu3Z5wiXtEDXxFDDA3aG8a\n\
5WV7uiUT2+e99mMvP+ubWLZa+QfOwy4zUo4r++XxKP46Z5JXOkHH1L7w0s02UvU3\n\
gJBL7RtMGaV6686A0JBTQlSxpJDPR70UgQgWRDcCAwEAAaN4MHYwFAYDVR0RBA0w\n\
C4IJbG9jYWxob3N0MAkGA1UdEwQCMAAwEwYDVR0lBAwwCgYIKwYBBQUHAwEwHQYD\n\
VR0OBBYEFMmamUQnmHiQGAUEWtD6aTtPp1rgMB8GA1UdIwQYMBaAFOeqVzjqL8UB\n\
vQdLzmwls+riHxNaMA0GCSqGSIb3DQEBCwUAA4IBAQDApcpX37hz6yX3Orjv1rRN\n\
dSiJ+okbuBUSKC9Sk+Yyj3s/fok2U26ZDZD8zephNUhdMBLbNXopysYkoHN/EIQu\n\
OUiPxBEQjLnPxIa3XjorQwi74jvucto0gQnzblRu1v8dt2fGFRCQ25bQC0+qjcpb\n\
Q9PjSvwfK80l7egFw/njZ+fl+vsY+Q4m8jGxDb0YAT53cO2kMbdMSn2rfvrAq+Il\n\
nWiiUWtshP5NCLwSa9RxwxMO8QHJ/LVO/PC4/QJEcHgx2ezkQ1JuWJti/ffAoM3q\n\
pdDryeQPVoC6UQNqer+gsrWdyAgPNmOLThXn3Da4UQFTepTPu4cXgG5cbRiXgLPp\n\
-----END CERTIFICATE-----\n\
";
const TEST_KEY: &str = "\
-----BEGIN PRIVATE KEY-----\n\
MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQDU2evCotssWfgI\n\
DXcXrY2VKyhpqwmE8BpOTMDn4qbslWIzifYSQMvutQ7C8bzxJaD9k6ts5l6uVISn\n\
6nU8pyTV13N/3zQYJcMvKZ5R9tYQgS7wTcRtSvEWI1QRfR7ob7YqzhvSlzpBUpYX\n\
pujSzkA7GGJLahuKyUTtkpyEMCHNANIdUpsoJFl+YwfbihTiE1KpYmH8NocaW8Gh\n\
xqgqCzmeOOdXrt2ecIl7RA18RQwwN2hvGuVle7olE9vnvfZjLz/rm1i2WvkHzsMu\n\
M1KOK/vl8Sj+OmeSVzpBx9S+8NLNNlL1N4CQS+0bTBmleuvOgNCQU0JUsaSQz0e9\n\
FIEIFkQ3AgMBAAECggEALRjs/ESgFmILjL05neEuLcxCmDzeW/W5RRy7BIZ/ooG2\n\
GEBjTBPBgZaIBaLNSvSTixaGDCE1L0+F+cPRyiOJyOsItC+Y7ILXu37gZfJcAYw1\n\
Y0G+2/80XGHo1nnBmjLNEH2x5GkZNSzn0yQQkVWUw1CTxvG42ytwuLtHATTnfHUM\n\
WvIST5FFbYEecpDHTgXD8pb8rovLyeUYU6mjhRuNXK1pvR7FYsKrQ6zaAr1P0wlp\n\
7X8r5uXuHt9Zc39ZDkFoJh9QXopBVx/apsCEyNnGTcypCeoXije0B4YKoNKphoLN\n\
YWelDsRiNbfsFELmDD4igu3q3kktiBb/wqifVjNy7QKBgQD7+GZxoY//j9Gj1nky\n\
tqdJUSlEnX7hW9aMYCajDjxNeoqsRiPMS9nTS7cXbHBibK86UellUDVhV1dFs191\n\
DMvpulC/eZ/Hnb8JHjOyGlgXPmQoooxqufmI4r1RF7DdiarXnr/w82jnpkqyWwgx\n\
jQjufaP1RJlOFmS8Wu0IH5ScGwKBgQDYQVy2Wa9jdV/viNrnX1QksqVn3K9mcGEf\n\
q/Lxp1DhwWGekde3oOM0SPjwuQjyp8DDLL4iw/a1yFXX5+X1CwLXgW9/1/k01iRO\n\
WsFibN3pGwTssbhqE2LN7zaTH8ExBcbLQ/AZeS+DyDT7upkIbIOfWaE1xhltzfz/\n\
X604T1vCFQKBgQCnElLjH4x6mSMZbrmYLdKIY79oVsHtrdZ557tWvLaxbQKMLknI\n\
SbcaSocRif6O1J/vnKaUXfW3IJGmjsRJuX1v8fFetMeENY2Y/ySqAJvOdbk11Gok\n\
zkGuSSHcpkfI7WKRbBq7Krqxdurqjj/Fk02LzVUs6Rp505Fh7yxiCYahZwKBgGGl\n\
Yc+Uv3URUrg9+1nt2XiYkcdMBocixzgd1Bz5h7PoNcP75oOryeuZ544KftfSl1+J\n\
nHDmO0fppZlPxK3Ywve8IjR/uK764nne0OM4dRsEcDzQIo0DI+II2YOlGv6ftRuj\n\
GY7nAWVnyUTBBMig9u3E8t3tDR5fnJVTBkweyTfhAoGAJNt/vUkAcxDvnjPuuXe8\n\
uqEBxkPyEBOoV434uMV/vyMRAvkcjafPcIHIO/5ayZCcaYJ145H19q/vOLxHohmK\n\
KiQkQgNsfT2eF0Ejwz+SzwOlCT6dBRoCTV/J750f9HjgmFtdVWVbDLpkCZkcbYXl\n\
KP8f7bS40gAvhYc/zPDVfGk=\n\
-----END PRIVATE KEY-----\n\
";

/// A file's bytes written and read back as they are, NUL and all; what
/// `metadata` says of the file, of a directory and of a path that is not
/// there; and where the program runs and what runs it: on Glade and as a
/// program Silo built.
#[test]
fn bytes_and_what_a_file_is_and_where_the_program_is() {
    let dir = std::env::temp_dir().join(format!("idyllic-metadata-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a directory");
    let d = dir.display();
    let src = format!(
        "\
         meta : Result String FileMeta -> (Bool, Bool, Int, Bool, Bool)\n\
         meta (Ok m) = (m.isFile, m.isDir, m.len, m.readonly, m.modified > 0)\n\
         meta (Err why) = (False, False, -1, False, False)\n\n\
         hex : Result String (Array UInt8) -> String\n\
         hex (Ok b) = Std.Bytes.toHex b\n\
         hex (Err why) = why\n\n\
         let w = writeBytes \"{d}/b.bin\" (Std.Bytes.fromString \"\\0\\x01hi\\xff\") in (w, hex (readBytes \"{d}/b.bin\"), meta (metadata \"{d}/b.bin\"), meta (metadata \"{d}\"), meta (metadata \"{d}/nope\"), currentExe () == \"\")\n"
    );
    assert_eq!(
        value_on_both(&src),
        "(Ok (), \"00016869c3bf\", (True, False, 6, False, True), (False, True, 4096, False, True), (False, False, -1, False, False), False)"
            .replace("4096", &std::fs::metadata(&dir).expect("there").len().to_string())
    );
    // the directory the program runs in is the one it was started in
    let here = std::env::current_dir().expect("a directory").display().to_string();
    assert_eq!(value_on_both("currentDir ()"), format!("{here:?}"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// `Std.Compact`: a value copied into a compact region comes back as it
/// went in, is used as the original is, compares and hashes as what it
/// holds does; a region grows with what is added to it, sharing what is
/// there already, and every compact of one region says the one size.
#[test]
fn compact_regions_hold_what_was_put_in() {
    let uses = "use Std.Compact (Compact, make, get, add, size)\n\
                use Std.Collections.HashMap as HM\n\
                use Std.Collections.HashMap (HashMap)\n\
                use Std.Collections.List (range, foldl)\n\
                use Std.Num.Nat (fromInt)\n\
                use Std.Hash (hash)\n\n\
                squares : (n : Int) -> HashMap Int Int\n\
                squares n = foldl (\\m i -> HM.insert i (i * i) m) HM.empty (range 0 (fromInt n))\n\n";
    // unchanged, and usable as the original
    assert_eq!(
        value_on_both(&format!("{uses}let m = squares 500 in let c = make m in (HM.size (get c), HM.lookup 21 (get c), HM.toList (get c) == HM.toList m)")),
        "(500, Just 441, True)"
    );
    // compared and hashed by what they hold
    assert_eq!(
        value_on_both(&format!("{uses}(make (1 :: 2 :: Nil) == make (1 :: 2 :: Nil), make \"x\" != make \"y\", hash (make (Just 7)) == hash (make (Just 7)))")),
        "(True, True, True)"
    );
    // both values kept; one region, grown, and one size
    assert_eq!(
        value_on_both(&format!("{uses}let c = make (squares 100) in let before = size c in let bigger = add c (HM.insert 1000 0 (get c)) in \
                                 (HM.size (get bigger), HM.size (get c), size c > before, size c == size bigger)")),
        "(101, 100, True, True)"
    );
    // one more entry on a compacted map copies a path, not the map again
    assert_eq!(
        value_on_both(&format!("{uses}let c = make (squares 2000) in let before = size c in let grown = add c (HM.insert 5000 1 (get c)) in size grown - before < before / 4")),
        "True"
    );
    // a compact may hold compacts; and an immediate needs no room
    assert_eq!(
        value_on_both(&format!("{uses}let inner = make (1 :: 2 :: Nil) in case get (make (inner, \"label\")) of\n  (i, s) -> (get i, s, size (make 42))")),
        "(#[1, 2], \"label\", 0)"
    );
}

/// A compacted value goes to another thread as it is: a region belongs to
/// no thread.
#[test]
fn compact_regions_cross_threads() {
    let uses = "use Std.Compact (make, get)\nuse Std.Thread as Thread\nuse Std.Collections.List (range, sum)\nuse Std.Num.Nat (fromInt)\n\n";
    assert_eq!(
        value_on_both(&format!("{uses}let c = make (range 1 (fromInt 100)) in let t = Thread.spawn (\\u -> sum (get c)) in Thread.await t")),
        "5050"
    );
}

/// What a compact region may not hold -- what changes, or runs -- is
/// refused where its type is known: at `make` and `add`, and at any
/// function that answers a `Compact` of what it is given.
#[test]
fn compact_regions_refuse_what_changes_or_runs() {
    let refused = |src: &str, what: &str| {
        let messages = rejected(src);
        assert!(messages.iter().any(|m| m == &format!("a compact cannot hold {what}")), "{src}\n{messages:#?}");
    };
    refused("Std.Compact.make (\\(x : Int) -> x + 1)", "a function");
    refused("Std.Compact.make (Just (\\(x : Int) -> x))", "a function");
    refused("f : () -> Std.Compact.Compact (List (Ref Int)) ! Mut\nf u = Std.Compact.make (Std.Ref.new 1 :: Nil)\n\nf ()", "a Ref");
    refused("Std.Compact.add (Std.Compact.make 1) (\\(x : Int) -> x)", "a function");
    // through a data type's parameter, and a function of the caller's that
    // answers a `Compact` of what it is given
    refused(
        "data Box a = Box a\n\nboxed : {a : Type} -> (x : [] a) -> Std.Compact.Compact (Box a)\nboxed x = Std.Compact.make (Box x)\n\nboxed (\\(y : Int) -> y)",
        "a function",
    );
    // a map of functions
    refused(
        "use Std.Collections.HashMap as HashMap\n\nStd.Compact.make (HashMap.insert 1 (\\(x : Int) -> x) HashMap.empty)",
        "a function",
    );
    // and what is fine is
    assert_eq!(value("Std.Compact.get (Std.Compact.make (#[1; 2], \"x\", 'c', 1.5))"), "(#[1; 2], \"x\", 'c', 1.5)");
}

/// Where the type is not known at the call, the runtime refuses what
/// cannot go in as it copies it.
#[test]
fn compact_regions_refuse_a_cell_when_they_copy_it() {
    let out = pipeline::run(
        "data Box a = Box a\n\nsized : {a : Type} -> (x : [] a) -> Int\nsized x = Std.Compact.size (Std.Compact.make (Box x))\n\n\
         f : () -> Int ! Mut\nf u = sized (Std.Ref.new 1)\n\nf ()\n",
        &OPTS,
    );
    assert!(out.diagnostics.is_empty(), "{:#?}", out.diagnostics);
    assert!(
        matches!(&out.evaluation, Some(Evaluation::Stopped(why)) if why.contains("cannot compact a Ref")),
        "{:?}",
        out.evaluation
    );
}

#[test]
fn the_prelude_defines_nothing_and_gives_on_what_std_does() {
    let (_, text) = idyllic::stdlib::MODULES.iter().find(|(m, _)| *m == "Prelude").expect("Std has a prelude");
    // (a `use`'s list of names may go on, indented, and be closed)
    let allowed = ["@pub use Std.", "--", " ", ")"];
    let told: Vec<&str> = text.lines().filter(|l| !l.is_empty() && !allowed.iter().any(|a| l.starts_with(a))).collect();
    assert!(told.is_empty(), "the prelude is for re-exports alone; define these in the module of Std they belong to: {told:#?}");
}

/// What every module has in scope with no `use`. A name more may clash with
/// one a program has, and a name less breaks each program that uses it, so
/// either is a change to make here too.
#[test]
fn the_prelude_gives_these_names() {
    let std = idyllic::stdlib::compiled();
    let mut given: Vec<&str> = std.names.exports.iter().filter(|(path, ..)| path == &["Prelude"]).map(|(_, name, ..)| name.as_str()).collect();
    given.sort_unstable();
    let wanted: Vec<&str> = PRELUDE.split_whitespace().collect();
    let more: Vec<_> = given.iter().filter(|x| !wanted.contains(x)).collect();
    let less: Vec<_> = wanted.iter().filter(|x| !given.contains(x)).collect();
    assert!(more.is_empty() && less.is_empty(), "the prelude gives {more:?} besides, and not {less:?}");
}

const PRELUDE: &str = "
    != % * + - / :: < << <= <| == > >= >> Abort Add Array Channel Console Debug Display Divide Eff
    Element Entropy EnvVar Err FfiAnswer FfiArg FileMeta Float64 Floating Fs InBounds Int64 Integer Just
    List Log Maybe Mul Mut Nat Net Nil Nothing Num Ok Pair PartialEq PartialOrd Process ProcessOutput
    Random Ref Rem Result Runtime Sequence So Stdin Stm Sub TVar Task Terminal TerminalEvent Test Thread
    Time abort appendString args argv conflictSignal copy createDir createDirAll currentDir currentExe
    currentPid debug display envVar eprintln exists exit fail ffiAlloc ffiCall ffiFailure ffiFree
    ffiOpen ffiReadFloats ffiReadInts ffiReadText ffiSymbol ffiWriteFloats ffiWriteInts float32Add
    float32Div float32Eq float32Floor float32Ge float32Gt float32Le float32Lt float32Mul float32Show
    float32Sub float32ToFloat floatAdd floatDiv floatEq floatFloor floatGe floatGt floatLe floatLt
    floatMul floatShow floatSub floatToFloat32 floor fromFloat fromInt fromList getEnv holds int16Add
    int16Div int16Eq int16FromInt int16Ge int16Gt int16Le int16Lt int16Mod int16Mul int16Show int16Sub
    int16ToFloat int16ToInt int32Add int32Div int32Eq int32FromInt int32Ge int32Gt int32Le int32Lt
    int32Mod int32Mul int32Show int32Sub int32ToFloat int32ToInt int8Add int8Div int8Eq int8FromInt
    int8Ge int8Gt int8Le int8Lt int8Mod int8Mul int8Show int8Sub int8ToFloat int8ToInt intBetween intGe
    intGt intLe intNe intToFloat isDir isFile isTerminal listDir logAt metadata monotonic netResolve
    nextInt nextSeed now otherwise print println rawMode readBytes readDir readExact readKey readLine
    readToString removeDir removeDirAll removeEnv removeFile rename retrySignal secureBytes setEnv
    showInt sleep spawnCaptured spawnInherited tcpAccept tcpClose tcpConnect tcpListen tcpLocalPort
    tcpRead tcpTimeout tcpWrite terminalSize tlsAccept tlsConnect toFloat toFloat32 toFloat64 toInt
    toInt16 toInt32 toInt64 toInt8 toUInt16 toUInt32 toUInt64 toUInt8 uint16Add uint16Div uint16Eq
    uint16FromInt uint16Ge uint16Gt uint16Le uint16Lt uint16Mod uint16Mul uint16Show uint16Sub
    uint16ToFloat uint16ToInt uint32Add uint32Div uint32Eq uint32FromInt uint32Ge uint32Gt uint32Le
    uint32Lt uint32Mod uint32Mul uint32Show uint32Sub uint32ToFloat uint32ToInt uint64Add uint64Div
    uint64Eq uint64FromInt uint64Ge uint64Gt uint64Le uint64Lt uint64Mod uint64Mul uint64Show uint64Sub
    uint64ToFloat uint64ToInt uint8Add uint8Div uint8Eq uint8FromInt uint8Ge uint8Gt uint8Le uint8Lt
    uint8Mod uint8Mul uint8Show uint8Sub uint8ToFloat uint8ToInt writeBytes writeError writeLine
    writeOutput writeString |>
";

/// The prelude's natives and operations take what they are given once, so
/// that a linear program may hand them what it holds.
#[test]
fn the_preludes_operations_take_a_linear_argument() {
    let src = "@linear\n\ntrait Holds (f : Type -> Type) where\n  items : f Int -> List Int\n\ninstance Holds Array where\n  items = \\xs -> Std.Collections.Array.toList xs\n\n\
               asked : (() -> Int ! Time) -> Int ! Time\nasked act = act ()\n\nlater : () -> Int ! Time\nlater u = now u\n\nonce : () -> Int ! Time\nonce () = asked now\n";
    let out = pipeline::check(src, &OPTS);
    assert!(!out.has_errors(), "{:#?}", out.diagnostics);
}
