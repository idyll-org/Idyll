//! `idyllic --verify`: the obligations of a package's `@extract` functions
//! ([`idyllic_verify`]): each `read` and `write` in bounds, and, if asked,
//! no arithmetic at a machine width overflowing, given to an SMT solver.

use crate::pipeline::{build, Deps, Options, PackageSource, Stage};
use idyllic_verify::vc::{self, Generated};
use std::path::Path;

/// The verification conditions of `package`'s `@extract` functions: the
/// package checked whole and linked, with where each term was written (its
/// files named from `dir`), then walked. `Err` is what is wrong: the
/// diagnostics, written out, or why there is nothing to verify.
pub fn generate(package: &PackageSource, dir: &Path, opts: &Options, vc_opts: &vc::Options) -> Result<Generated, String> {
    let deps = Deps { extracting: true, debug_info: Some(dir), ..Deps::default() };
    let mut out = build(package, deps, opts, true, Stage::Link);
    if out.has_errors() {
        return Err(idyllic_diagnostics::render_map(&out.diagnostics, &out.sources, opts.style));
    }
    let Some(checked) = out.checked.as_mut() else { return Err("the package did not check".into()) };
    vc::generate(checked, vc_opts).map_err(|why| format!("error: {why}\n"))
}
