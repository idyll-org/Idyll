//! Natural numbers held as numbers at run time, and functions on them that
//! need not count (`idyllic_typecheck::counting`, `idyllic_cut::lower::nats`,
//! spec §6.6.4 and §14.8.2): a value of a type made like `Nat` is a big
//! integer that grows without limit, and a function of one of two shapes
//! takes one step, at run time and in a type. What a program means is what
//! it was.

use idyllic::pipeline::{self, Evaluation, Options};
use idyllic_diagnostics::OutputStyle;

const OPTIONS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

/// What a program's body comes to, and its type.
fn value(src: &str) -> (String, String) {
    let out = pipeline::run(src, &OPTIONS);
    let said: Vec<String> = out.diagnostics.iter().map(|d| format!("{}: {:?}", d.message, d.labels.first().map(|l| &l.message))).collect();
    assert!(said.is_empty(), "{src}\n{said:#?}");
    match out.evaluation {
        Some(Evaluation::Value(v)) => (v, out.body_type.unwrap_or_default()),
        other => panic!("{src}\n{other:?}"),
    }
}

fn cut(src: &str) -> String {
    let out = pipeline::compile(src, &OPTIONS);
    assert!(!out.has_errors(), "{src}\n{:#?}", out.diagnostics);
    let mut checked = out.checked.expect("checked");
    idyllic_cut::lower::lower(&mut checked, "Main").map(|p| p.to_string()).unwrap_or_else(|e| panic!("{src}\n{e:#?}"))
}

const NAT: &str = "use Std.Num.Nat as N\n\n";

/// A type of naturals of the program's own, with its own names: held as a
/// number too.
const PEANO: &str = "data Peano = Zero | Succ Peano\n\nuse Peano.*\n\n\
                     add : Peano -> Peano -> Peano\nadd Zero m = m\nadd (Succ n) m = Succ (add n m)\n\n\
                     mul : Peano -> Peano -> Peano\nmul Zero m = Zero\nmul (Succ n) m = add m (mul n m)\n\n\
                     toI : Peano -> Int\ntoI Zero = 0\ntoI (Succ n) = 1 + toI n\n\n\
                     half : Peano -> Peano\nhalf Zero = Zero\nhalf (Succ Zero) = Zero\nhalf (Succ (Succ n)) = Succ (half n)\n\n";

#[test]
fn a_natural_number_grows_without_limit() {
    let pow = "pow : Nat -> Nat -> Nat\npow b Nat.Z = 1\npow b (Nat.S e) = N.times b (pow b e)\n\n";
    assert_eq!(
        value(&format!("{NAT}{pow}big : Nat\nbig = pow 2 100\n\n(big, N.minus big 1, N.compare big (N.plus big 1), N.equal big big, N.toInt big)\n")),
        (
            "(1267650600228229401496703205376, 1267650600228229401496703205375, Less, True, 0)".into(),
            "(Nat, Nat, Ordering, Bool, Int)".into()
        )
    );
}

#[test]
fn matching_sees_zero_and_successor_still() {
    let src = "pred2 : Nat -> Nat\npred2 Nat.Z = 0\npred2 (Nat.S Nat.Z) = 0\npred2 (Nat.S (Nat.S n)) = n\n\n\
               (pred2 0, pred2 1, pred2 7, Nat.S (Nat.S Nat.Z))\n";
    assert_eq!(value(&format!("{NAT}{src}")).0, "(0, 0, 5, 2)");
}

#[test]
fn a_type_of_the_programs_own_counts_too() {
    let three = "three : Peano\nthree = Succ (Succ (Succ Zero))\n\n";
    assert_eq!(value(&format!("{PEANO}{three}(toI (mul three (add three three)), toI (half (mul three three)))\n")).0, "(18, 4)");
}

#[test]
fn a_function_of_either_shape_takes_one_step() {
    // a thousand million successors each way, which no run could count out
    let src = "n : Nat\nn = N.times 1000 1000000\n\n\
               (N.plus n 1, N.minus n 1, N.lessThan n (N.plus n 1), N.compare (N.double n) n, N.max n 7, N.min n 7, N.toInt n)\n";
    assert_eq!(value(&format!("{NAT}{src}")).0, "(1000000001, 999999999, True, Greater, 1000000000, 7, 1000000000)");
}

#[test]
fn the_loop_chris_wrote_runs_as_one_on_int_does() {
    let fib = "fib : Nat -> Nat\nfib = loop 0 1\n  where\n    loop : Nat -> Nat -> Nat -> Nat\n    loop a b i\n      \
               | i == 0 = a\n      | otherwise = loop b (a + b) (i - 1)\n\n";
    assert_eq!(value(&format!("{NAT}{fib}fib 90\n")), ("2880067194370816120".into(), "Nat".into()));
}

#[test]
fn a_large_number_in_a_type_is_checked_in_one_step() {
    let src = "use Std.Eq (Eq)\nuse Std.Eq.Eq.*\n\n\
               big : Eq (100000000 + 1 : Nat) 100000001\nbig = Refl\n\n\
               times : Eq (N.times 1000 1000000) 1000000000\ntimes = Refl\n\n()\n";
    assert_eq!(value(&format!("{NAT}{src}")).0, "()");
}

#[test]
fn a_natural_number_is_lowered_as_a_big_integer() {
    let text = cut(&format!("{PEANO}add (Succ Zero) (Succ Zero)\n"));
    // no value of the type is data
    assert!(!text.contains("data idyll:Main/Peano"), "{text}");
    assert!(text.contains("val idyll:Main/\"#nat.zero\" : ptr =\n  prim toBig(0;"), "{text}");
    // `add` takes one step, beside its body as written, which it calls once
    assert!(text.contains("def idyll:Main/add.\"#counted\" ("), "{text}");
    assert!(text.contains("idyll:Main/add.\"#counted\"(idyll:Main/\"#nat.zero\", "), "{text}");
    // whose `case` asks whether it is zero, and whose successor adds one
    assert!(text.contains("prim eq(n_"), "{text}");
    assert!(text.contains(", 1; μ̃ s_"), "{text}");
    // `half` is of neither shape, and counts as it is written
    let text = cut(&format!("{PEANO}half (Succ Zero)\n"));
    assert!(!text.contains("half.\"#counted\""), "{text}");
}
