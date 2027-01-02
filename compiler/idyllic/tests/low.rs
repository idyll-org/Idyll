//! `@extract`: C made of functions written against `Std.Low` (docs/LOW.md,
//! step 4), held to the model of memory they run on as Idyll (`runMem`).
//!
//! `tests/low/Kernels.idl` has loops over buffers marked `@extract`: a sum, a
//! reverse, two checksums of bytes, SHA-256's message schedule, and scratch
//! space on the stack. Its C is made, built into a library, and called by an
//! Idyll program through the binding the extraction writes, which runs each
//! function on the same input both ways and compares. The faults the model
//! catches stop the C too, and what the fragment cannot have is refused.
//! Each test needs a C compiler (`cc`, or `$CC`); with none, it says so and
//! passes.

use idyllic::pipeline::{self, Evaluation, Options, PackageSource};
use idyllic_diagnostics::OutputStyle;
use std::path::{Path, PathBuf};

const OPTS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

const KERNELS: &str = include_str!("low/Kernels.idl");
const HOST: &str = include_str!("low/Host.idl");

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
    let dir = std::env::temp_dir().join(format!("idyll-low-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    dir
}

/// A package of one module.
fn single(name: &str, src: &str) -> PackageSource {
    PackageSource::single(name, &format!("{name}.idl"), src)
}

/// The C made of `package`, written into `dir` and built.
fn extracted(package: &PackageSource, dir: &Path) -> idyllic_extract::Extracted {
    let x = pipeline::extract_package(package, &OPTS).unwrap_or_else(|why| panic!("not extracted:\n{why}"));
    idyllic::extract::write(&package.name, &x, dir).unwrap_or_else(|why| panic!("not written: {why}"));
    x
}

/// Why `src` is not extracted.
fn refused(src: &str) -> String {
    match pipeline::extract_package(&single("Refused", src), &OPTS) {
        Ok(x) => panic!("{src}\nwas extracted:\n{}", x.c),
        Err(why) => why,
    }
}

/// A C program of `main`, with the extracted C included, built with
/// `flags` and run: its exit status and what it wrote to stderr.
fn run_c(dir: &Path, c_file: &str, main: &str, flags: &[&str]) -> (Option<i32>, String, String) {
    let driver = dir.join(format!("driver-{}.c", flags.len()));
    std::fs::write(&driver, format!("#include \"{c_file}\"\n#include <stdio.h>\nint main(void) {{\n{main}\n  return 0;\n}}\n")).expect("the driver");
    let exe = dir.join(format!("driver-{}", flags.len()));
    let cc = idyllic::extract::c_compiler();
    let built = std::process::Command::new(&cc).args(flags).arg("-o").arg(&exe).arg(&driver).current_dir(dir).output().expect("cc runs");
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let ran = std::process::Command::new(&exe).output().expect("the driver runs");
    (ran.status.code(), String::from_utf8_lossy(&ran.stdout).into_owned(), String::from_utf8_lossy(&ran.stderr).into_owned())
}

/// Each kernel run on the model and as C, on lengths from none to a
/// thousand, through the binding: the same answers. And buffers made in C's
/// memory by the program, handed to the C, and read back; one of a length
/// its type does not allow refused by the binding.
#[test]
fn the_c_answers_as_the_model_does() {
    if !have_cc() {
        return;
    }
    let dir = scratch("kernels");
    let x = extracted(&single("Kernels", KERNELS), &dir);
    assert!(x.functions.iter().any(|f| f.c_name == "fnv1a"), "{:?}", x.functions);
    // an index proved in bounds is not checked; one read with `read` is
    let body = |name: &str| {
        let lines: Vec<&str> = x.c.lines().skip_while(|l| !(l.contains(&format!(" {name}(")) && l.ends_with(") {"))).collect();
        let end = lines.iter().position(|l| *l == "}").expect("its end");
        lines[..end].join("\n")
    };
    for proved in ["idyll_sumFrom", "idyll_fnvFrom", "idyll_adlerFrom", "idyll_swapFrom", "idyll_pattern"] {
        assert!(!body(proved).contains("IDYLL_LOW_FAULT"), "{}", body(proved));
    }
    assert_eq!(body("idyll_scheduleFrom").matches("index out of bounds").count(), 5, "{}", body("idyll_scheduleFrom"));
    let binding = std::fs::read_to_string(dir.join("KernelsC.idl")).expect("the binding");
    let lib = dir.join(idyllic::extract::library_file("kernels"));
    let host = HOST.replace("LIBRARY", &lib.display().to_string());
    let mut program = PackageSource::single("Host", "Main.idl", &host);
    for (path, text) in [("Kernels", KERNELS), ("KernelsC", binding.as_str())] {
        program.modules.push(pipeline::ModuleFile { path: vec![path.into()], file: format!("{path}.idl"), text: text.to_string() });
    }
    let out = pipeline::run_package(&program, &OPTS, Vec::new());
    assert!(!out.has_errors(), "{:#?}", out.diagnostics);
    assert!(matches!(out.evaluation, Some(Evaluation::Value(_)) | Some(Evaluation::Opaque)), "{:?}\n{}", out.evaluation, out.errors);
    assert_eq!(
        out.printed,
        "agreed 40\
         4000000006 101 100 99 98 97 schedule: a buffer's length is not what its type says"
    );
}

/// The worked example's `@extract` functions, as C, called by C: what the
/// model says of them (`idyll run examples/Buffers`), the C says.
#[test]
fn the_buffers_example_extracts() {
    if !have_cc() {
        return;
    }
    let dir = scratch("buffers");
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/Buffers");
    let package = pipeline::load_package(&example).expect("the example");
    let x = extracted(&package, &dir);
    let names: Vec<&str> = x.functions.iter().map(|f| f.c_name.as_str()).collect();
    assert_eq!(names, ["sum", "reverseInto", "squaresBelow"]);
    assert!(x.header.contains("uint32_t sum(uint32_t len, uint32_t *b);"), "{}", x.header);
    assert!(x.header.contains("void reverseInto(uint32_t len, uint8_t *src, uint8_t *dst);"), "{}", x.header);
    // no runtime: only C's own headers
    let includes: Vec<&str> = x.c.lines().filter(|l| l.starts_with("#include")).collect();
    assert_eq!(includes, ["#include <stdbool.h>", "#include <stdint.h>", "#include <stdio.h>", "#include <stdlib.h>"]);
    let (status, out, err) = run_c(
        &dir,
        "buffers.c",
        "  uint32_t words[4] = {1, 2, 3, 4000000000u};\n\
         uint8_t src[5] = {97, 98, 99, 100, 101}, dst[5];\n\
         reverseInto(5, src, dst);\n\
         printf(\"%u %u %u %u %u %u %u\\n\", squaresBelow(10), sum(4, words), dst[0], dst[1], dst[2], dst[3], dst[4]);",
        &["-O2", "-std=c11", "-Wall", "-Werror"],
    );
    assert_eq!((status, out.as_str(), err.as_str()), (Some(0), "285 4000000006 101 100 99 98 97\n", ""));
}

/// What the model stops a run at, the C stops at too, saying which: an index
/// past the end, a length past what a buffer may have, and a division by
/// zero. A read after `free` is not checked by the C (step 3 proves it
/// away), but it is what it is in C, which a sanitizer finds.
#[test]
fn the_faults_the_model_catches_stop_the_c() {
    if !have_cc() {
        return;
    }
    let dir = scratch("faults");
    extracted(&single("Kernels", KERNELS), &dir);
    let flags = ["-O1", "-std=c11"];
    let (status, _, err) = run_c(&dir, "kernels.c", "  printf(\"%u\\n\", pastTheEnd(4));", &flags);
    assert_ne!(status, Some(0));
    assert!(err.starts_with("fault: index out of bounds (4, 4)"), "{err}");
    let (status, _, err) = run_c(&dir, "kernels.c", "  printf(\"%u\\n\", tooBig());", &flags[..1]);
    assert_ne!(status, Some(0));
    assert!(err.starts_with("fault: a buffer too big (4294967295, 16777216)"), "{err}");
    let (status, _, err) = run_c(&dir, "kernels.c", "  printf(\"%u %u\\n\", divided(7, 2), divided(1, 0));", &[]);
    assert_ne!(status, Some(0));
    assert!(err.starts_with("fault: division by zero"), "{err}");
    // (a sanitizer, where the compiler has one)
    let asan = ["-g", "-fsanitize=address", "-Wno-use-after-free"];
    let cc = idyllic::extract::c_compiler();
    let probe = std::process::Command::new(&cc).args(asan).args(["-x", "c", "-o"]).arg(dir.join("probe")).arg("-").stdin(std::process::Stdio::piped()).spawn();
    let has_asan = probe.is_ok_and(|mut p| {
        use std::io::Write;
        let _ = p.stdin.take().map(|mut i| i.write_all(b"int main(void) { return 0; }\n"));
        p.wait().is_ok_and(|s| s.success())
    });
    if has_asan {
        let (status, _, err) = run_c(&dir, "kernels.c", "  printf(\"%u\\n\", afterFree(4));", &asan);
        assert_ne!(status, Some(0));
        assert!(err.contains("heap-use-after-free"), "{err}");
    }
    // and the model, which says so as Idyll
    let model = pipeline::run_package(
        &single("Faults", &format!("{KERNELS}\n(runMem (\\(u : ()) -> pastTheEnd 4), runMem tooBig, runMem (\\(u : ()) -> afterFree 4))\n").replace("use Std.Low (", "use Std.Low (runMem, ")),
        &OPTS,
        Vec::new(),
    );
    assert_eq!(model.evaluation, Some(Evaluation::Value("(Err (OutOfBounds 0 4 4), Err (TooBig 4294967295), Err (Freed 0))".into())), "{:#?}", model.diagnostics);
}

const LOW: &str = "use Std.Low (Mem, Buffer, index, update, read, write, malloc, alloca, free, pushFrame, popFrame, withFrame)\n\n";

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

/// `Byte` and `Nat8` to `Nat64` are the unsigned integers by other names, and
/// `toNat8` to `toNat64` their conversions: C's `uint8_t` to `uint64_t`, as
/// on the model.
#[test]
fn the_nat_names_are_the_unsigned_types() {
    if !have_cc() {
        return;
    }
    let src = "@extract\nsums : (a : Byte) -> (b : Nat16) -> (c : Nat32) -> (d : Nat64) -> Nat64\n\
               sums a b c d = toNat64 (a + toNat8 250) + toNat64 (b * toNat16 b) + toNat64 (c - toNat32 1) + d\n";
    let dir = scratch("nats");
    extracted(&single("Nats", src), &dir);
    let mut calls = String::new();
    let mut model = Vec::new();
    for (a, b, c, d) in [(10u8, 300u16, 0u32, 5u64), (255, 65535, 7, 0)] {
        calls.push_str(&format!("  printf(\"%llu\\n\", (unsigned long long)sums({a}, {b}, {c}, UINT64_C({d})));\n"));
        let run = pipeline::run_package(&single("Nats", &format!("{src}\nsums {a} {b} {c} {d}\n")), &OPTS, Vec::new());
        match run.evaluation {
            Some(Evaluation::Value(v)) => model.push(v),
            other => panic!("{other:?} {:#?}", run.diagnostics),
        }
    }
    let (status, out, err) = run_c(&dir, "nats.c", &calls, &["-O2", "-std=c11"]);
    assert_eq!(status, Some(0), "{err}");
    assert_eq!(out.lines().collect::<Vec<_>>(), model);
}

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
