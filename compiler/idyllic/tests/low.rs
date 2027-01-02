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
//!
//! The tests of the fragment's other features are `tests/low_<feature>.rs`,
//! sharing what is in `tests/low/common.rs`: `low_arith.rs` (machine
//! arithmetic) and `low_refused.rs` (what the fragment cannot have).

#[path = "low/common.rs"]
mod common;

use common::*;
use idyllic::pipeline::{self, Evaluation, PackageSource};
use std::path::Path;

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
