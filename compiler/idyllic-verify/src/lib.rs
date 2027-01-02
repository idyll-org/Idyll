//! Verification conditions for Idyll's low-level fragment (`Std.Low`, the
//! functions marked `@extract`; docs/LOW.md, "Step 3, as begun"),
//! discharged by an SMT solver run as a process.
//!
//! - [`smt`]: SMT-LIB 2 terms, scripts and models;
//! - [`solver`]: Z3 or cvc5, run with a time limit, its answer read back;
//! - [`vc`]: the obligations of a checked program's `@extract` functions;
//! - [`check`]: what each function may assume inferred, and each obligation
//!   given to the solver.

pub mod check;
pub mod smt;
pub mod solver;
pub mod vc;
