//! `Std.Low`'s memory as bytes (docs/LOW.md, "Step 1, as built"): blocks in
//! one flat space of bytes, one after another at multiples of 16; each
//! element the bytes of a `Stored` value, least significant first; reads
//! and writes of 1, 2, 4 or 8 bytes at a byte offset in a block, checked for
//! bounds and alignment; `disjoint` a comparison of byte ranges. And buffers
//! of each sized integer, made and read by C that `idyllic --extract` made,
//! agreeing with the model. (`tests/low.rs` holds the kernels to the model as
//! before; these are what the byte model added.)

use idyllic::pipeline::{self, Evaluation, Options, PackageSource};
use idyllic_diagnostics::OutputStyle;
use std::path::{Path, PathBuf};

const OPTS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

/// What `expr` comes to, after `decls`, in a module of its own.
fn value(decls: &str, expr: &str) -> String {
    let src = format!("{decls}\n{expr}\n");
    let run = pipeline::run_package(&PackageSource::single("Bytes", "Bytes.idl", &src), &OPTS, Vec::new());
    match run.evaluation {
        Some(Evaluation::Value(v)) => v,
        other => panic!("{src}\ncame to {other:?}\n{:#?}\n{}", run.diagnostics, run.errors),
    }
}

const USE: &str = "use Std.Low (Mem, Buffer, Fault, Stored, malloc, alloca, free, read, write, toList, withFrame, readSized, writeSized, readWord, writeWord, mallocSized, runMem, runMemFrom, emptyHeap, leaked, disjoint, contents, live, describe)\n";

/// Blocks are at byte addresses, one after another, each at a multiple of
/// 16 and at least a byte long: 5 bytes, then 16, then 24, then none.
#[test]
fn blocks_are_laid_out_in_bytes_one_after_another() {
    let decls = format!(
        "{USE}\nplaces : () -> () ! Mem\nplaces u =\n  let a = malloc (0 : UInt8) 5\n      b = malloc (0 : UInt32) 4\n      c = malloc (0 : UInt64) 3\n      d = malloc (0 : UInt8) 0\n  in ()\n"
    );
    assert_eq!(value(&decls, "case runMemFrom emptyHeap places of (r, h) -> leaked h"), "#[0, 16, 32, 64]");
}

/// An element is its bytes, least significant first, and a read of another
/// width sees them: a byte, two, a word of two elements; a byte written
/// changes the element it is in.
#[test]
fn an_element_is_its_bytes_least_significant_first() {
    let decls = format!(
        "{USE}\nbytesOf : () -> (Int, Int, Int, Int, UInt32) ! Mem\nbytesOf u =\n  let b = malloc (16909060 : UInt32) 2\n      first = readSized 0 0 1\n      fourth = readSized 0 3 1\n      half = readSized 0 4 2\n      word = readWord 0 0\n      v = writeSized 0 1 1 255\n  in (first, fourth, half, word, read b 0)\n"
    );
    // 16909060 is 0x01020304; 0x0102030401020304, and 0x0102FF04
    assert_eq!(value(&decls, "runMem bytesOf"), "Ok (4, 1, 772, 72623859723010820, 16973572)");
}

/// Each `Stored` type's values come back as they went in, at its extremes,
/// the signed ones negative; and the heap's `contents` of a buffer is what
/// was put there.
#[test]
fn every_stored_type_comes_back_as_it_went_in() {
    let decls = format!(
        "{USE}\nroundTrip : {{a : Type}} -> Stored a => a -> a -> (a, List a) ! Mem\nroundTrip init x =\n  let b = malloc init 2\n      u = write b 1 x\n  in (read b 1, toList b)\n\n\
         kept : {{a : Type}} -> Stored a => a -> List a\nkept x =\n  case runMemFrom emptyHeap (\\(u : ()) -> malloc x 3) of\n    (Ok b, h) -> contents h b\n    (Err f, h) -> Nil\n"
    );
    let expr = "(runMem (\\(u : ()) -> roundTrip (0 : Int8) (0 - 127 - 1)),\n\
                runMem (\\(u : ()) -> roundTrip (7 : Int16) (0 - 2)),\n\
                runMem (\\(u : ()) -> roundTrip (0 : Int32) (0 - 2147483647 - 1)),\n\
                runMem (\\(u : ()) -> roundTrip (1 : UInt16) 65535),\n\
                runMem (\\(u : ()) -> roundTrip (0 : UInt64) (0 - 1)),\n\
                runMem (\\(u : ()) -> roundTrip (0 - 9223372036854775807 - 1) 9223372036854775807),\n\
                runMem (\\(u : ()) -> roundTrip False True),\n\
                kept (0 - 3 : Int16), kept (200 : UInt8), kept True)";
    assert_eq!(
        value(&decls, expr),
        "(Ok (-128, #[0, -128]), Ok (-2, #[7, -2]), Ok (-2147483648, #[0, -2147483648]), Ok (65535, #[1, 65535]), \
         Ok (18446744073709551615, #[0, 18446744073709551615]), Ok (9223372036854775807, #[-9223372036854775808, 9223372036854775807]), \
         Ok (True, #[False, True]), #[-3, -3, -3], #[200, 200, 200], #[True, True, True])"
    );
}

/// Two buffers are apart when their bytes are: different blocks are, a
/// buffer is not apart from itself, nor one of no elements, which counts as
/// a byte at its address.
#[test]
fn disjoint_compares_bytes() {
    let decls = format!(
        "{USE}\napart : () -> (Bool, Bool, Bool, Bool) ! Mem\napart u =\n  let a = malloc (0 : UInt8) 5\n      b = malloc (0 : UInt32) 4\n      e = malloc (0 : UInt8) 0\n  in (disjoint a b, disjoint a a, disjoint e e, disjoint b e)\n"
    );
    assert_eq!(value(&decls, "runMem apart"), "Ok (True, False, False, True)");
}

/// What the byte model catches: a read at a byte not a multiple of its
/// width, or of a width C has no scalar of; a block of such elements; past
/// the end, counted in the width read; an address inside a block but not
/// its start (no buffer was ever at it); and each said in words. A write
/// of two bytes at byte 6 of 8 is in bounds.
#[test]
fn the_byte_model_catches_misaligned_and_wild_accesses() {
    let two = "let b = malloc (0 : UInt32) 2 in";
    let expr = format!(
        "(runMem (\\(u : ()) -> {two} readSized 0 2 4),\n\
         runMem (\\(u : ()) -> {two} readSized 0 8 4),\n\
         runMem (\\(u : ()) -> {two} readSized 0 0 3),\n\
         runMem (\\(u : ()) -> mallocSized 3 0 4),\n\
         runMem (\\(u : ()) -> {two} readSized 4 0 1),\n\
         runMem (\\(u : ()) -> {two} writeSized 0 6 2 1),\n\
         describe (Fault.Misaligned 16 2 4), describe (Fault.BadSize 3))"
    );
    assert_eq!(
        value(USE, &expr),
        "(Err (Misaligned 0 2 4), Err (OutOfBounds 0 2 2), Err (Misaligned 0 0 3), Err (BadSize 3), Err (Wild 4), Ok (), \
         \"buffer 16 read or written 4 bytes at a time at byte 2, which C cannot\", \
         \"a buffer of elements of 3 bytes, which C has no scalar of\")"
    );
}

/// The faults the word-level operations gave, they give still: a word past
/// the end, counted in words, and a word read after the block was freed.
#[test]
fn the_word_operations_mean_what_they_did() {
    let expr = "(runMem (\\(u : ()) -> let b = malloc (5 : Int) 3 in (readWord 0 2, readWord 0 3)),\n\
                runMem (\\(u : ()) -> let b = malloc (5 : Int) 3 in let v = free b in readWord 0 0),\n\
                runMem (\\(u : ()) -> let b = malloc (0 : UInt8) 16 in let v = writeWord 0 1 (0 - 1) in toList b))";
    assert_eq!(
        value(USE, expr),
        "(Err (OutOfBounds 0 3 3), Err (Freed 0), Ok #[0, 0, 0, 0, 0, 0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255])"
    );
}

/// Whether there is a C compiler to build the C with.
fn have_cc() -> bool {
    let cc = idyllic::extract::c_compiler();
    let there = std::process::Command::new(&cc).arg("--version").output().is_ok_and(|o| o.status.success());
    if !there {
        eprintln!("no C compiler ({cc}) to build extracted C with: skipped");
    }
    there
}

/// A directory of the test's own.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("idyll-low-bytes-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    dir
}

/// A C program of `main`, with the extracted C included, built and run:
/// what it printed.
fn run_c(dir: &Path, c_file: &str, main: &str) -> String {
    let driver = dir.join("driver.c");
    std::fs::write(&driver, format!("#include \"{c_file}\"\n#include <stdio.h>\nint main(void) {{\n{main}\n  return 0;\n}}\n")).expect("the driver");
    let exe = dir.join("driver");
    let cc = idyllic::extract::c_compiler();
    let built = std::process::Command::new(&cc).args(["-O2", "-std=c11", "-Wall", "-Werror", "-o"]).arg(&exe).arg(&driver).current_dir(dir).output().expect("cc runs");
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let ran = std::process::Command::new(&exe).output().expect("the driver runs");
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
    String::from_utf8_lossy(&ran.stdout).into_owned()
}

/// Buffers of every sized integer and of `Int`, side by side in one frame,
/// filled and summed: the `Stored` dictionary is gone in C, each buffer an
/// array of its own C type, and the C's sums are the model's.
const SIZED: &str = "use Std.Low (Mem, Buffer, index, update, alloca, withFrame)

@terminating
fill8 : {len : [] UInt32} -> Buffer Int8 len -> UInt32 -> () ! Mem
fill8 b i =
  case holds (i < len) of
    Just ok -> let u = update b i ok (toInt8 (i * 37 + 100)) in fill8 b (i + 1)
    Nothing -> ()

@terminating
fill16 : {len : [] UInt32} -> Buffer Int16 len -> UInt32 -> () ! Mem
fill16 b i =
  case holds (i < len) of
    Just ok -> let u = update b i ok (toInt16 (i * 4099)) in fill16 b (i + 1)
    Nothing -> ()

@terminating
fillU16 : {len : [] UInt32} -> Buffer UInt16 len -> UInt32 -> () ! Mem
fillU16 b i =
  case holds (i < len) of
    Just ok -> let u = update b i ok (toUInt16 (i * 40503)) in fillU16 b (i + 1)
    Nothing -> ()

@terminating
fillU64 : {len : [] UInt32} -> Buffer UInt64 len -> UInt32 -> () ! Mem
fillU64 b i =
  case holds (i < len) of
    Just ok -> let u = update b i ok (toUInt64 i * 7046029254386353131) in fillU64 b (i + 1)
    Nothing -> ()

@terminating
fillInt : {len : [] UInt32} -> Buffer Int len -> UInt32 -> () ! Mem
fillInt b i =
  case holds (i < len) of
    Just ok -> let u = update b i ok ((0 - 7) * toInt i * 1000000007) in fillInt b (i + 1)
    Nothing -> ()

@terminating
total8 : {len : [] UInt32} -> Buffer Int8 len -> UInt32 -> Int -> Int ! Mem
total8 b i acc =
  case holds (i < len) of
    Just ok -> total8 b (i + 1) (acc * 3 + toInt (index b i ok))
    Nothing -> acc

@terminating
total16 : {len : [] UInt32} -> Buffer Int16 len -> UInt32 -> Int -> Int ! Mem
total16 b i acc =
  case holds (i < len) of
    Just ok -> total16 b (i + 1) (acc * 3 + toInt (index b i ok))
    Nothing -> acc

@terminating
totalU16 : {len : [] UInt32} -> Buffer UInt16 len -> UInt32 -> Int -> Int ! Mem
totalU16 b i acc =
  case holds (i < len) of
    Just ok -> totalU16 b (i + 1) (acc * 3 + toInt (index b i ok))
    Nothing -> acc

@terminating
totalU64 : {len : [] UInt32} -> Buffer UInt64 len -> UInt32 -> Int -> Int ! Mem
totalU64 b i acc =
  case holds (i < len) of
    Just ok -> totalU64 b (i + 1) (acc * 3 + toInt (index b i ok))
    Nothing -> acc

@terminating
totalInt : {len : [] UInt32} -> Buffer Int len -> UInt32 -> Int -> Int ! Mem
totalInt b i acc =
  case holds (i < len) of
    Just ok -> totalInt b (i + 1) (acc * 3 + index b i ok)
    Nothing -> acc

@extract
sized : (n : UInt32) -> Int ! Mem
sized n =
  withFrame (\\(u : ()) ->
    let a = alloca (0 : Int8) n
        b = alloca (0 : Int16) n
        c = alloca (0 : UInt16) n
        d = alloca (0 : UInt64) n
        e = alloca (0 : Int) n
        v1 = fill8 a 0
        v2 = fill16 b 0
        v3 = fillU16 c 0
        v4 = fillU64 d 0
        v5 = fillInt e 0
    in total8 a 0 0 + total16 b 0 0 * 5 + totalU16 c 0 0 * 7 + totalU64 d 0 0 * 11 + totalInt e 0 0 * 13)
";

#[test]
fn buffers_of_every_width_agree_with_the_c() {
    if !have_cc() {
        return;
    }
    let dir = scratch("sized");
    let package = PackageSource::single("Sized", "Sized.idl", SIZED);
    let x = pipeline::extract_package(&package, &OPTS).unwrap_or_else(|why| panic!("not extracted:\n{why}"));
    idyllic::extract::write(&package.name, &x, &dir).unwrap_or_else(|why| panic!("not written: {why}"));
    for c in ["int8_t", "int16_t", "uint16_t", "uint64_t", "int64_t"] {
        assert!(x.c.contains(&format!("{c} frame_")), "no array of {c}:\n{}", x.c);
    }
    let lengths = [0u32, 1, 2, 7, 100, 1000];
    let calls: String = lengths.iter().map(|n| format!("  printf(\"%lld\\n\", (long long)sized({n}));\n")).collect();
    let from_c: Vec<String> = run_c(&dir, "sized.c", &calls).lines().map(|l| format!("Ok {l}")).collect();
    let runs: Vec<String> = lengths.iter().map(|n| format!("runMem (\\(u : ()) -> sized {n})")).collect();
    let model = value(&SIZED.replace("use Std.Low (", "use Std.Low (runMem, "), &format!("({})", runs.join(", ")));
    assert_eq!(model, format!("({})", from_c.join(", ")));
}
