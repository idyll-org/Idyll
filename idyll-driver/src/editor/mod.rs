//! What an editor asks of `idyll` about one file, for a panel of its own
//! (Mira's Script panel is the first): each a command that reads the file and
//! writes what it found, as text or as JSON. docs/EDITOR.md says what each
//! writes.
//!
//! - [`tree`]: the file's lossless tree, nothing built or checked;
//! - [`names`]: its names, where each is defined and used and what type it
//!   has;
//! - [`rename`]: a name renamed everywhere it is meant.

pub mod names;
pub mod rename;
pub mod tree;
