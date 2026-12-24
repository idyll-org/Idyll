//! Natural numbers in types, as numbers: a type made like `Nat` (a
//! constructor with no fields and one whose one field is the type itself)
//! is compared as a number and a sum of what is stuck in it, its addition
//! is commutative and associative, and a literal is a number, not a tower
//! of successors. Matching still sees zero and successor.

use idyllic::pipeline::{self, Options};
use idyllic_diagnostics::OutputStyle;

fn run(src: &str) -> pipeline::Output {
    pipeline::run(src, &Options { debug: false, style: OutputStyle::PLAIN, live: false })
}

fn diags(out: &pipeline::Output) -> Vec<String> {
    out.diagnostics
        .iter()
        .map(|d| match d.labels.first() {
            Some(l) => format!("{}: {}", d.message, l.message),
            None => d.message.clone(),
        })
        .collect()
}

fn checks(src: &str) {
    let out = run(src);
    assert!(out.diagnostics.is_empty(), "{src}\nunexpected diagnostics: {:#?}", diags(&out));
}

fn rejects(src: &str, expected: &[&str]) {
    assert_eq!(diags(&run(src)), expected, "{src}");
}

/// A type of naturals of a program's own, its addition, a function that is
/// not addition though it looks like it, multiplication, equality, and a
/// vector whose constructors are written with the addition.
const OWN: &str = "data N = Zz | Ss N\n\nuse N.*\n\n\
                   add : N -> N -> N\nadd Zz m = m\nadd (Ss n) m = Ss (add n m)\n\n\
                   addR : N -> N -> N\naddR n Zz = n\naddR n (Ss m) = Ss (addR n m)\n\n\
                   fake : N -> N -> N\nfake Zz m = m\nfake (Ss n) m = Ss (Ss (fake n m))\n\n\
                   mul : N -> N -> N\nmul Zz m = Zz\nmul (Ss n) m = add m (mul n m)\n\n\
                   data Same : {a : Type} -> a -> a -> Type where\n  Refl : {a : Type} -> {x : a} -> Same x x\n\nuse Same.*\n\n\
                   data V : N -> Type where\n  VNil : V Zz\n  VCons : Int -> V n -> V (add n (Ss Zz))\n\nuse V.*\n\n";

/// Std's, written as Chris wanted to: `0` and `n + 1`.
const STD_VEC: &str = "use Std.Num.Nat (Nat)\nuse Std.Num.Nat.Nat.*\nuse Std.Eq (Eq)\nuse Std.Eq.Eq.*\n\n\
                       data Vec : Nat -> Type -> Type where\n  Nil : Vec 0 a\n  Cons : a -> Vec n a -> Vec (n + 1) a\n\nuse Vec.*\n\n";

#[test]
fn a_successor_is_one_more_whichever_way_it_is_written() {
    checks(&format!(
        "{OWN}one : (n : N) -> Same (Ss n) (add n (Ss Zz))\none n = Refl\n\n\
         other : (n : N) -> Same (add (Ss Zz) n) (add n (Ss Zz))\nother n = Refl\n\n\
         right : (n : N) -> Same (addR n (Ss Zz)) (Ss n)\nright n = Refl\n\n()\n"
    ));
}

#[test]
fn addition_is_commutative_and_associative_in_a_type() {
    checks(&format!(
        "{OWN}comm : (n : N) -> (m : N) -> Same (add n m) (add m n)\ncomm n m = Refl\n\n\
         assoc : (a : N) -> (b : N) -> (c : N) -> Same (add (add a b) c) (add a (add b c))\nassoc a b c = Refl\n\n\
         twice : (n : N) -> Same (add n n) (addR n n)\ntwice n = Refl\n\n()\n"
    ));
}

#[test]
fn what_is_not_addition_is_not_taken_for_it() {
    rejects(
        &format!("{OWN}bad : (n : N) -> (m : N) -> Same (fake n m) (fake m n)\nbad n m = Refl\n\n()\n"),
        &["type mismatch: expected Same N (fake n m) (fake m n), but this has type Same N (fake n m) (fake n m)"],
    );
    // (nor is multiplication normalised, whose sums of products are not
    // decidable)
    rejects(
        &format!("{OWN}bad : (n : N) -> (m : N) -> Same (mul n m) (mul m n)\nbad n m = Refl\n\n()\n"),
        &["type mismatch: expected Same N (mul n m) (mul m n), but this has type Same N (mul n m) (mul n m)"],
    );
    rejects(
        &format!("{OWN}bad : (n : N) -> Same (Ss n) n\nbad n = Refl\n\n()\n"),
        &["type mismatch: expected Same N (Ss n) n, but this has type Same N (Ss n) (Ss n)"],
    );
}

#[test]
fn matching_sees_zero_and_successor_of_a_sum() {
    checks(&format!(
        "{OWN}hd : {{n : N}} -> V (Ss n) -> Int\nhd (VCons x xs) = x\n\n\
         tl : {{n : N}} -> V (add n (Ss Zz)) -> V n\ntl (VCons x xs) = xs\n\n\
         -- (no `VCons` at zero, which is no sum with one in it)\n\
         none : V Zz -> Int\nnone VNil = 0\n\n\
         len : {{n : N}} -> V n -> N\nlen VNil = Zz\nlen (VCons x xs) = Ss (len xs)\n\n()\n"
    ));
}

#[test]
fn an_index_is_found_by_taking_away_what_both_sides_have() {
    checks(&format!("{OWN}two : V (Ss (Ss Zz))\ntwo = VCons 1 (VCons 2 VNil)\n\n()\n"));
}

#[test]
fn std_nat_takes_numbers_and_plus_one() {
    checks(&format!(
        "{STD_VEC}three : Vec 3 Int\nthree = Cons 1 (Cons 2 (Cons 3 Nil))\n\n\
         head : {{n : Nat}} -> Vec (n + 1) a -> a\nhead (Cons x xs) = x\n\n\
         first : {{n : Nat}} -> Vec (S n) a -> a\nfirst v = head v\n\n\
         snoc : {{n : Nat}} -> Vec n a -> a -> Vec (1 + n) a\nsnoc Nil y = Cons y Nil\nsnoc (Cons x xs) y = Cons x (snoc xs y)\n\n\
         big : Eq (500 + 500) 1000\nbig = Refl\n\n\
         zero : (n : Nat) -> Eq (n + 0) n\nzero n = Refl\n\n()\n"
    ));
    rejects(
        &format!("{STD_VEC}bad : (n : Nat) -> Eq (n + 1) n\nbad n = Refl\n\n()\n"),
        &["type mismatch: expected Eq Nat (S n) n, but this has type Eq Nat (S n) (S n)"],
    );
}
