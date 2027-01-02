//! `@extract`'s machine arithmetic (docs/LOW.md, step 4): sized integers'
//! arithmetic, shifts, bits and conversions in C, held to the model's. The
//! helpers are `tests/low/common.rs`'s.

#[path = "low/common.rs"]
mod common;

use common::*;
use idyllic::pipeline::{self, Evaluation};

/// Machine arithmetic in C is Idyll's: it wraps at each width, a shift is
/// taken modulo the width, and a signed division of the least by -1 wraps
/// rather than trap, on the model and as C alike.
#[test]
fn arithmetic_wraps_as_idylls_does() {
    if !have_cc() {
        return;
    }
    let src = "use Std.Num.Bits (Bits, shl, shr, ushr, bitNot, popCount)\n\n\
               @extract\nmix : (a : UInt8) -> (b : UInt16) -> (c : Int32) -> (d : UInt64) -> (e : Int) -> Int\n\
               mix a b c d e = toInt (a * 200) + toInt (b * b) + toInt (c / (0 - 1)) + toInt (shl d 65) + (e * 3) + toInt (shr (0 - c) 1) + toInt (ushr (0 - c) 28) + toInt (bitNot a) + popCount d + toInt (toInt8 (a + 100)) + (if (c > 0) and (b >= 1) then 1 else 0)\n";
    let dir = scratch("arith");
    extracted(&single("Arith", src), &dir);
    let args = [(3u8, 300u16, -2147483648i64, 0xFFFF_FFFF_FFFF_FFFFu64, 0x4000_0000_0000_0001i64), (255, 65535, 7, 1, -5), (0, 0, -1, 1 << 63, i64::MIN)];
    let mut calls = String::new();
    let mut model = Vec::new();
    for (a, b, c, d, e) in args {
        calls.push_str(&format!("  printf(\"%lld\\n\", (long long)mix({a}, {b}, {c}, UINT64_C({d}), INT64_C({e})));\n"));
        let e_lit = if e == i64::MIN { "(0 - 9223372036854775807 - 1)".to_string() } else if e < 0 { format!("(0 - {})", -e) } else { e.to_string() };
        let d_lit = if d > i64::MAX as u64 { format!("(0 - {} - 1)", u64::MAX - d) } else { d.to_string() };
        let c_lit = if c < 0 { format!("(0 - {} - 1)", -c - 1) } else { c.to_string() };
        let run = pipeline::run_package(&single("Arith", &format!("{src}\nmix {a} {b} {c_lit} {d_lit} {e_lit}\n")), &OPTS, Vec::new());
        match run.evaluation {
            Some(Evaluation::Value(v)) => model.push(v),
            other => panic!("{other:?} {:#?}", run.diagnostics),
        }
    }
    let (status, out, err) = run_c(&dir, "arith.c", &calls, &["-O2", "-std=c11"]);
    assert_eq!(status, Some(0), "{err}");
    assert_eq!(out.lines().collect::<Vec<_>>(), model);
}
