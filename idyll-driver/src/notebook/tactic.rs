//! **Tactic mode**: a goal, `?name`, filled a step at a time at the
//! notebook's prompt (`:tactic ?name`, then a tactic per line).
//!
//! As the old REPL's tactic mode did (front/'s `Tactic.mw`), a proof is the
//! notebook's code with what has been built so far in the goal's place:
//! each tactic writes a term there, a term that may have goals of its own,
//! and the code is checked again. So nothing here is a second checker: a
//! new goal's type and what is in scope there are what the checker says of
//! it, and a step the checker does not take is not taken. The tactics:
//!
//! - `intro x y`: `(\x -> \y -> ?g1)`, for a goal that is a function;
//! - `intros`: as many as the goal's type takes, named as it names them;
//! - `exact e` (or `refine e`): `(e)`, which may have goals of its own;
//! - `apply f`: `(f ?g1 .. ?gn)`, the fewest arguments that check;
//! - `cases x` (or `induction x`): a `case` on `x`, a goal for each
//!   constructor (a recursive call on a field is the inductive hypothesis,
//!   which the checker sees is structural);
//! - `search`: what is in scope, and the constructors of the goal's type
//!   applied to it, then proof search, as `exact`;
//! - `undo`: the step before, back.
//!
//! What this module does is pure: the text each tactic would put in the
//! goal's place, which the worker tries ([`super::worker::Request::Try`]).

use super::worker::Goal;

/// What to try in a goal's place for a tactic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plan {
    /// each text in turn, the first the code checks with kept; with
    /// `search`, proof search's terms after them
    Try { attempts: Vec<String>, search: bool },
    /// a `case` on the variable, which the worker writes out once it knows
    /// the constructors of its type (the type's name, as the goal shows it)
    Cases { var: String, ty: String },
}

/// What `tactic` would try in the place of `goal`, in `code` (the notebook's
/// code, which fresh goal names must not be in); or why nothing.
pub fn plan(tactic: &str, goal: &Goal, code: &str) -> Result<Plan, String> {
    let tactic = tactic.trim();
    let (name, rest) = tactic.split_once(char::is_whitespace).map_or((tactic, ""), |(n, r)| (n, r.trim()));
    let args: Vec<&str> = rest.split_whitespace().collect();
    let focus = &goal.name;
    let one = |text: String| Ok(Plan::Try { attempts: vec![text], search: false });
    match name {
        "intro" | "intros" => {
            let taken: Vec<&str> = goal.context.iter().map(|(x, _)| x.as_str()).collect();
            let named = binders(&goal.ty);
            if named.is_empty() {
                return Err(format!("?{focus} is not a function: its type is {}", goal.ty));
            }
            let names: Vec<String> = if name == "intros" {
                named.iter().map(|x| unused(x, &taken)).collect()
            } else if args.is_empty() {
                vec![unused(&named[0], &taken)]
            } else if args.len() > named.len() {
                return Err(format!("?{focus} is not a function of {} arguments: its type is {}", args.len(), goal.ty));
            } else {
                args.iter().map(|a| a.to_string()).collect()
            };
            one(lambdas(&names, &fresh(code, focus, 1)))
        }
        "exact" | "refine" if rest.is_empty() => Err(format!("`{name}` takes a term")),
        "exact" | "refine" => one(format!("({rest})")),
        "apply" if rest.is_empty() => Err("`apply` takes a function".into()),
        "apply" => {
            let attempts = (0..=6)
                .map(|n| {
                    let goals: String = (1..=n).map(|i| format!(" ?{}", fresh(code, focus, i))).collect();
                    format!("({rest}{goals})")
                })
                .collect();
            Ok(Plan::Try { attempts, search: false })
        }
        "cases" | "induction" => {
            let [x] = args.as_slice() else { return Err(format!("`{name}` takes a variable")) };
            match goal.context.iter().find(|(v, _)| v == x) {
                Some((_, ty)) => Ok(Plan::Cases { var: x.to_string(), ty: head(ty).to_string() }),
                None => Err(format!("{x} is not a variable in scope at ?{focus}")),
            }
        }
        "search" | "auto" => {
            let mut attempts: Vec<String> = goal.context.iter().map(|(x, _)| x.clone()).collect();
            // (the constructors of the goal's type are the worker's to name;
            // the commonest of a proof is Refl)
            attempts.push("Refl".into());
            for (f, _) in &goal.context {
                for (x, _) in &goal.context {
                    attempts.push(format!("({f} {x})"));
                }
            }
            Ok(Plan::Try { attempts, search: true })
        }
        "" => Err("a tactic: intro, intros, exact, refine, apply, cases, induction, search or undo".into()),
        _ => Err(format!("no tactic `{name}`: intro, intros, exact, refine, apply, cases, induction, search or undo")),
    }
}

/// A `case` on `var`, a goal for each of `ctors` (each as it is spelled,
/// with how many explicit fields it has), laid out two columns in from the
/// line the goal at `at` is on, in `code`. `taken` is what is in scope.
pub fn cases(code: &str, at: usize, focus: &str, var: &str, ctors: &[(String, usize)], taken: &[String]) -> String {
    let line = code[..at].rfind('\n').map_or(0, |i| i + 1);
    let indent = " ".repeat(code[line..].len() - code[line..].trim_start_matches(' ').len() + 2);
    let mut taken: Vec<String> = taken.to_vec();
    let mut alts = String::new();
    for (i, (ctor, fields)) in ctors.iter().enumerate() {
        let vars: Vec<String> = (1..=*fields)
            .map(|j| {
                let name = unused(&format!("{var}{j}"), &taken.iter().map(String::as_str).collect::<Vec<_>>());
                taken.push(name.clone());
                name
            })
            .collect();
        let pattern = match ctor.as_str() {
            "(::)" | "::" => vars.join(" :: "),
            _ if vars.is_empty() => ctor.clone(),
            _ => format!("{ctor} {}", vars.join(" ")),
        };
        alts.push_str(&format!("\n{indent}{pattern} -> ?{}", fresh(code, focus, i + 1)));
    }
    format!("(case {var} of{alts})")
}

/// The type a data type's name is, of a type as the checker shows it:
/// `Vec n a` is `Vec`'s, `(Vec n a)` too.
pub fn head(ty: &str) -> &str {
    let ty = ty.trim().trim_start_matches('(');
    ty.split(|c: char| c.is_whitespace() || c == ')').next().unwrap_or(ty)
}

/// The names of the explicit arguments a type takes at the top, `x` for one
/// it does not name.
pub fn binders(ty: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = ty.trim();
    loop {
        let Some(arrow) = top_arrow(rest) else { return out };
        let domain = rest[..arrow].trim();
        if !domain.starts_with('{') {
            let named = domain.strip_prefix('(').and_then(|d| d.split_once(" : ")).map(|(x, _)| x.trim()).filter(|x| x.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '\''));
            out.push(match named {
                Some(x) if x != "_" => x.to_string(),
                _ => "x".to_string(),
            });
        }
        rest = rest[arrow + 2..].trim();
    }
}

/// Where the first `->` outside brackets is.
fn top_arrow(ty: &str) -> Option<usize> {
    let mut depth = 0i32;
    let bytes = ty.as_bytes();
    for i in 0..bytes.len() {
        match bytes[i] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b'!' if depth == 0 => return None,
            b'-' if depth == 0 && bytes.get(i + 1) == Some(&b'>') => return Some(i),
            _ => {}
        }
    }
    None
}

fn lambdas(names: &[String], body: &str) -> String {
    let heads: String = names.iter().map(|x| format!("\\{x} -> ")).collect();
    format!("({heads}?{body})")
}

/// `x`, or `x'`, `x''` and so on: a name nothing in `taken` has.
fn unused(x: &str, taken: &[&str]) -> String {
    let mut name = x.to_string();
    while taken.contains(&name.as_str()) {
        name.push('\'');
    }
    name
}

/// A goal name, `focus` and a number from `i` on, that `code` has no goal of.
pub fn fresh(code: &str, focus: &str, i: usize) -> String {
    (i..).map(|n| format!("{focus}{n}")).find(|name| !has_goal(code, name)).expect("a name")
}

/// Whether `code` has the goal `?name` (and not one whose name only starts
/// with it).
fn has_goal(code: &str, name: &str) -> bool {
    let goal = format!("?{name}");
    code.match_indices(&goal).any(|(at, _)| !code[at + goal.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_' || c == '\''))
}

/// The goals of a proof after a step: those the step made (in `now` and not
/// in `had`) first, then those still to do that are left.
pub fn after_step(goals: &[String], had: &[String], now: &[String]) -> Vec<String> {
    let made = now.iter().filter(|g| !had.contains(g)).cloned();
    made.chain(goals.iter().filter(|g| now.contains(g)).cloned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn goal(name: &str, ty: &str, context: &[(&str, &str)]) -> Goal {
        Goal { name: name.into(), ty: ty.into(), context: context.iter().map(|(x, t)| (x.to_string(), t.to_string())).collect(), span: (0, 0) }
    }

    #[test]
    fn intro_names_a_lambda_as_the_type_names_its_argument() {
        let g = goal("p", "(n : Nat) -> Nat -> Eq n n", &[]);
        assert_eq!(binders(&g.ty), ["n", "x"]);
        assert_eq!(plan("intro", &g, "f = ?p"), Ok(Plan::Try { attempts: vec!["(\\n -> ?p1)".into()], search: false }));
        assert_eq!(plan("intros", &g, "f = ?p ?p1"), Ok(Plan::Try { attempts: vec!["(\\n -> \\x -> ?p2)".into()], search: false }));
        assert_eq!(plan("intro a b", &g, ""), Ok(Plan::Try { attempts: vec!["(\\a -> \\b -> ?p1)".into()], search: false }));
        assert!(plan("intro", &goal("p", "Nat", &[]), "").is_err());
        // an implicit argument is not one to introduce, nor what an effect's
        // row says
        assert_eq!(binders("{a : Type} -> (x : [1] a) -> a ! Div"), ["x"]);
    }

    #[test]
    fn apply_tries_more_arguments_until_one_checks() {
        let Ok(Plan::Try { attempts, .. }) = plan("apply cong S", &goal("q", "T", &[]), "?q") else { panic!() };
        assert_eq!(attempts[..3], ["(cong S)".to_string(), "(cong S ?q1)".into(), "(cong S ?q1 ?q2)".into()]);
    }

    #[test]
    fn a_case_has_a_goal_for_each_constructor_laid_out_under_its_line() {
        let code = "plusOne : (n : Nat) -> T\nplusOne n = ?p\n";
        let at = code.find("?p").unwrap();
        let text = cases(code, at, "p", "n", &[("Z".into(), 0), ("S".into(), 1)], &["n".into()]);
        assert_eq!(text, "(case n of\n  Z -> ?p1\n  S n1 -> ?p2)");
        let g = goal("p", "T", &[("n", "Nat"), ("v", "(Vec n a)")]);
        assert_eq!(plan("cases v", &g, code), Ok(Plan::Cases { var: "v".into(), ty: "Vec".into() }));
        assert!(plan("cases m", &g, code).is_err());
    }

    #[test]
    fn fresh_goal_names_are_not_in_the_code() {
        assert_eq!(fresh("?p ?p1 ?p12", "p", 1), "p2");
        assert_eq!(fresh("?p10", "p", 1), "p1");
        assert_eq!(after_step(&["p".into(), "q".into()], &["p".into(), "q".into()], &["p1".into(), "p2".into(), "q".into()]), ["p1", "p2", "q"]);
    }
}
