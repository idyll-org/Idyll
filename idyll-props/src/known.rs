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

const KNOWN: [Known; 6] = [
    ("known_bug_effects_found_under_a_pattern_are_told", overflows),
    ("known_bug_a_type_worked_out_is_the_type", mismatched),
    ("known_bug_effects_not_known_yet_are_not_many", resumed),
    ("known_bug_a_number_matched_is_of_the_type_its_row_says", taken_for_int),
    ("known_bug_a_constructors_type_matches_on_a_later_type", moved_before),
    ("known_bug_a_type_is_found_in_an_alternative", taken_too_soon),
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

/// That effects not known yet, `?0`, or none at all, `{}`, which they were
/// found to be since, are declared `@many`.
fn resumed(why: &str) -> bool {
    let unknown = |e: &str| ["?", "{} "].iter().any(|row| e.contains(&format!("stands for effects resumed at most once, and {row}")));
    each_error(why, |e| e.starts_with("these effects may be resumed more than once") && unknown(e))
}

/// That a data type, moved, has a constructor in one of its own's types that
/// is of a type declared after it.
fn moved_before(why: &str) -> bool {
    let changed = why.lines().any(|l| l.starts_with("it is changed to (") && l.contains("Moved"));
    let first = why.split("Error: ").nth(1).unwrap_or("");
    changed && first.starts_with("not in scope: ") && first.contains(" is declared, but after this needs it: a data type's own constructor")
}

/// That effects are of `Int` where the type says another number, and are the
/// same but for that, and for others not known yet, `?0`.
fn taken_for_int(why: &str) -> bool {
    each_error(why, |e| {
        let two = e.split_once("this has the effects ").and_then(|(_, rest)| rest.lines().next()?.split_once(", but its type allows "));
        let known = |effects: &'_ str| effects.split_once(" | ?").map_or(effects.to_string(), |(known, _)| known.to_string());
        e.starts_with("effects not allowed") && two.is_some_and(|(is, says)| but_for_numbers(&known(is), says, "Int"))
    })
}

/// That a type is of an `Int` or a `Float` where it was to be of another
/// number, which a literal was taken for before that was found.
fn taken_too_soon(why: &str) -> bool {
    each_error(why, |e| {
        let two = e.split_once("-- expected ").and_then(|(_, rest)| rest.lines().next()?.split_once(", but this has type "));
        e.starts_with("type mismatch") && two.is_some_and(|(says, is)| ["Int", "Float"].iter().any(|taken| but_for_numbers(is, says, taken)))
    })
}

/// Whether `is` and `says` are one but that `is` has `taken`, a number's
/// type, where `says` has another's.
fn but_for_numbers(is: &str, says: &str, taken: &str) -> bool {
    let words = |text: &'_ str| text.split([' ', '(', ')', ',', '{', '}']).filter(|w| !w.is_empty()).map(str::to_string).collect::<Vec<_>>();
    let number = |w: &str| ["Int", "UInt", "Float"].iter().any(|n| w.strip_prefix(n).is_some_and(|bits| bits.bytes().all(|b| b.is_ascii_digit())));
    let (is, says) = (words(is), words(says));
    is.len() == says.len() && is != says && is.iter().zip(&says).all(|(a, b)| a == b || (a == taken && number(b)))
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
        assert_eq!(bug(&of("{}")), Some("known_bug_effects_not_known_yet_are_not_many"));
        assert_eq!(bug(&of("Choose")), None);
        assert_eq!(bug(&of("{Choose}")), None);
    }

    #[test]
    fn a_number_taken_for_an_int_is_known() {
        let of = |is: &str, says: &str| format!("Error: effects not allowed\n  `-- this has the effects {is}, but its type allows {says}\n----'\n");
        assert_eq!(bug(&of("St (Int, a), Log", "St (UInt16, a), Log")), Some("known_bug_a_number_matched_is_of_the_type_its_row_says"));
        assert!(bug(&of("{Ef0 Int | ?0 x _}", "Ef0 UInt16")).is_some());
        for (is, says) in [("{Log | ?0 x _}", "St Int"), ("St Int", "Log"), ("St Int", "St String"), ("St Bool", "St Int"), ("St Int, Log", "St UInt16")] {
            assert_eq!(bug(&of(is, says)), None, "{is} and {says}");
        }
    }

    #[test]
    fn a_literal_taken_too_soon_is_known() {
        let of = |says: &str, is: &str| format!("Error: type mismatch\n  `-------- expected {says}, but this has type {is}\n----'\n: Int\n");
        assert_eq!(bug(&of("D0 (Maybe Float32)", "D0 (Maybe Float)")), Some("known_bug_a_type_is_found_in_an_alternative"));
        assert!(bug(&of("Maybe UInt8", "Maybe Int")).is_some());
        for (says, is) in [("Maybe Float", "Maybe Float32"), ("Maybe Int", "Maybe Bool"), ("Maybe Float32", "Float"), ("String", "Int")] {
            assert_eq!(bug(&of(says, is)), None, "{says} and {is}");
        }
    }

    #[test]
    fn a_constructor_of_a_later_type_is_known_of_what_is_moved() {
        let of = |edits: &str, help: &str| format!("a program that is accepted is refused\nit is changed to ([{edits}]):\ndata D = D\nError: not in scope: R\n   | Help: {help}\n---'\nError: unsolved metavariable\n");
        let help = "R is declared, but after this needs it: a data type's own constructor in its fields is one";
        assert_eq!(bug(&of("Moved, InCase", help)), Some("known_bug_a_constructors_type_matches_on_a_later_type"));
        assert_eq!(bug(&of("InCase", help)), None);
        assert_eq!(bug(&of("Moved", "did you mean S?")), None);
    }

    #[test]
    fn an_overflow_is_known_where_it_is() {
        let at = |place: &str| format!("panicked: attempt to subtract with overflow, at /idyll/compiler/{place}:604:62");
        assert!(bug(&at("idyllic-typecheck/src/eval.rs")).is_some());
        assert_eq!(bug(&at("idyllic-typecheck/src/unify.rs")), None);
    }
}
