//! What checking a program's Cut finds (`idyllic_cut::check`), for the tests
//! over the corpora.

use idyllic_cut::{check, copies, Program};

/// How the first line of a program of the corpora ends that calls a function
/// nowhere it gets to, `f (Just g) = g 1` only ever given `Nothing`: where
/// functions go does not tell that from one given what it does not take (see
/// `idyllic_cut::check`), so it is looked at but for that.
pub const NEVER: &str = ": a call that never happens";

/// What is wrong with the Cut made of the program `src`, as it is written and
/// as the runtimes make it before running it.
pub fn wrong(src: &str, cut: &Program) -> Vec<String> {
    let mut found = as_written(src, cut);
    found.extend(copies::check(cut));
    found
}

fn as_written(src: &str, cut: &Program) -> Vec<String> {
    if !src.lines().next().is_some_and(|l| l.ends_with(NEVER)) {
        return check::check(cut);
    }
    let found = check::each_place(cut);
    match found == check::check(cut) {
        true if found.is_empty() => vec!["nothing is found of the call that is said never to happen".into()],
        _ => found,
    }
}
