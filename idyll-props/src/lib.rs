//! What the property tests share: the programs they start from ([`seeds`]),
//! changing one at random ([`mutate`]), reading one ([`read`]), and running a
//! property so that a failure can be run again ([`check`]).
//!
//! docs/TESTING.md says what goes here and what goes in the crates' own
//! tests.

pub mod check;
pub mod generate;
pub mod known;
pub mod mutate;
pub mod read;
pub mod seeds;
