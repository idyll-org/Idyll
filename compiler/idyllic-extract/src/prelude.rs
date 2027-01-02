//! The text every extracted translation unit starts with.

pub(crate) const PRELUDE: &str = r#"/* Made by idyllic --extract, of Idyll functions written against Std.Low
   (docs/LOW.md): plain C, with no runtime. */
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

/* What the model (Std.Low's runMem) would stop at, stopping here: define
   IDYLL_LOW_FAULT to do otherwise. */
#ifndef IDYLL_LOW_FAULT
#define IDYLL_LOW_FAULT idyll_low_fault
static void idyll_low_fault(const char *what, int64_t a, int64_t b) {
  fprintf(stderr, "fault: %s (%lld, %lld)\n", what, (long long)a, (long long)b);
  abort();
}
#endif

"#;
