//! What `@extract` refuses (docs/LOW.md, step 4), each saying why. The
//! helpers are `tests/low/common.rs`'s.

#[path = "low/common.rs"]
mod common;

use common::*;

/// What is not in the fragment is refused, saying why: a closure, data,
/// an effect other than `Mem`, a function generic in a type, frames that do
/// not nest in a function, and a bounds check with no length to check
/// against.
#[test]
fn what_the_fragment_cannot_have_is_refused() {
    let says = |src: &str, why: &str| {
        let said = refused(&format!("{LOW}{src}"));
        assert!(said.contains(why), "{src}\nsaid:\n{said}\nnot: {why}");
    };
    // closures
    says(
        "@extract\nf : (x : UInt32) -> UInt32\nf x = apply (\\(y : UInt32) -> y + x) 1\n\napply : (g : UInt32 -> UInt32) -> (y : UInt32) -> UInt32\napply g y = g y\n",
        "apply cannot be extracted: its argument g is a function: closures are not extracted",
    );
    says("@extract\nf : (x : UInt32) -> UInt32\nf x = let g = \\(y : UInt32) -> y + x in g 1\n", "g is a function: closures are not extracted");
    says("@extract\nf : (g : UInt32 -> UInt32) -> UInt32\nf g = g 1\n", "its argument g is a function: closures are not extracted");
    // data
    says("@extract\nf : (x : UInt32) -> (UInt32, UInt32)\nf x = (x, x)\n", "data or a trait's dictionary");
    says("@extract\nf : (xs : List UInt32) -> UInt32\nf xs = 0\n", "its argument xs is List");
    says("@extract\nf : (s : String) -> UInt32\nf s = 0\n", "its argument s is a Str");
    // effects
    says("@extract\nf : (x : UInt32) -> UInt32 ! Abort\nf x = abort \"no\"\n", "it performs");
    // polymorphism
    says("@extract\nf : {a : Type} -> Integer a => (x : a) -> a\nf x = x\n", "it is generic in a type");
    // frames
    says("@extract\nf : (n : UInt32) -> UInt32 ! Mem\nf n = let b = alloca (0 : UInt32) n in 0\n", "alloca with no frame pushed");
    says("@extract\nf : (n : UInt32) -> () ! Mem\nf n = popFrame ()\n", "popFrame with no frame pushed");
    says("@extract\nf : (n : UInt32) -> () ! Mem\nf n = pushFrame ()\n", "it returns with a frame still pushed");
    // a bounds check needs the length
    says(
        "@extract\nf : {len : UInt32} -> (b : Buffer UInt32 len) -> UInt32 ! Mem\nf b = read b 0\n",
        "the bounds check of read needs the buffer's length at run time",
    );
    // and nothing marked
    assert!(refused("f : (x : UInt32) -> UInt32\nf x = x\n").contains("nothing is marked @extract"));
}
