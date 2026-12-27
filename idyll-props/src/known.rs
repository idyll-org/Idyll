//! Known bugs that made up programs run into, however they are gone round.
//!
//! What a property goes without, as it is a known bug, is said where it goes
//! without it. These a program comes to in too many ways to go round
//! them all, and a run with more cases always finds one more. So a failure
//! that says one of them is not one: it is counted, and shown, and
//! [`crate::check`] fails if there are more than a few. Once one is fixed,
//! take it out of here, too.

/// A bug, and whether what a failure says is it.
type Known = (&'static str, fn(&str) -> bool);

const KNOWN: [Known; 3] = [
    ("known_bug_effects_found_under_a_pattern_are_told", overflows),
    ("known_bug_a_type_worked_out_is_the_type", mismatched),
    ("known_bug_effects_not_known_yet_are_not_many", resumed),
];

/// The test of the known bug that a failure says, if it says one.
pub fn bug(why: &str) -> Option<&'static str> {
    KNOWN.iter().find(|(_, is)| is(why)).map(|(test, _)| *test)
}

fn overflows(why: &str) -> bool {
    let at = |place: &str| why.contains(&format!("idyllic-typecheck/src/{place}"));
    why.starts_with("panicked: attempt to subtract with overflow") && at("eval.rs")
}

/// Whether there are errors in `why`, and `known` says that each is one.
fn each_error(why: &str, known: impl Fn(&str) -> bool) -> bool {
    let errors: Vec<&str> = why.split("Error: ").skip(1).map(|e| e.split("Warning: ").next().unwrap_or(e)).collect();
    !errors.is_empty() && errors.iter().all(|e| known(e))
}

/// That two types are not one, and one of them is a function given something:
/// which it was to be worked out before.
fn mismatched(why: &str) -> bool {
    each_error(why, |e| e.starts_with("type mismatch") && e.lines().filter(|l| l.contains("-- ")).any(applied))
}

/// That effects not known yet, `?0`, are declared `@many`.
fn resumed(why: &str) -> bool {
    each_error(why, |e| e.starts_with("these effects may be resumed more than once") && e.contains("stands for effects resumed at most once, and ?"))
}

/// Whether a function written out is given something in `text`, as `f` is in
/// `(\x -> Int) y`.
fn applied(text: &str) -> bool {
    text.match_indices("(\\").any(|(at, _)| {
        let mut deep = 0;
        let close = text[at..].char_indices().find(|(_, c)| {
            deep += match c {
                '(' => 1,
                ')' => -1,
                _ => 0,
            };
            deep == 0
        });
        let after = close.and_then(|(i, _)| text[at + i + 1..].strip_prefix(' ')).unwrap_or("");
        after.starts_with(|c: char| c.is_alphanumeric() || "_(\"'{".contains(c)) && !after.starts_with("but this has type")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORKED_OUT: &str = "a program is refused\nError: type mismatch\n   |\n 1 |  (0, x3)\n   |   `---- expected (\\e0 -> \\x -> (Int)) e0 \"é\", but this has type Int\n----'\n";

    #[test]
    fn a_type_that_was_to_be_worked_out_is_known() {
        assert_eq!(bug(WORKED_OUT), Some("known_bug_a_type_worked_out_is_the_type"));
        assert_eq!(bug(&format!("{WORKED_OUT}Warning: unreachable\n")), Some("known_bug_a_type_worked_out_is_the_type"));
    }

    #[test]
    fn another_error_is_not() {
        let other = WORKED_OUT.replace("(\\e0 -> \\x -> (Int)) e0 \"é\"", "(\\e0 -> Int)");
        for why in [other.clone(), format!("{WORKED_OUT}Error: not in scope: x\n"), format!("{WORKED_OUT}{other}"), "the answers are two".into()] {
            assert_eq!(bug(&why), None, "{why}");
        }
    }

    #[test]
    fn effects_not_known_yet_are_known_and_others_not() {
        let of = |effects: &str| format!("Error: these effects may be resumed more than once\n  `-- the implicit argument e stands for effects resumed at most once, and {effects} has an operation declared @many\n");
        assert_eq!(bug(&of("?0")), Some("known_bug_effects_not_known_yet_are_not_many"));
        assert_eq!(bug(&of("Choose")), None);
    }

    #[test]
    fn an_overflow_is_known_where_it_is() {
        let at = |place: &str| format!("panicked: attempt to subtract with overflow, at /idyll/compiler/{place}:604:62");
        assert!(bug(&at("idyllic-typecheck/src/eval.rs")).is_some());
        assert_eq!(bug(&at("idyllic-typecheck/src/unify.rs")), None);
    }
}
