Findings of audit68 (PR #68, 2bd49118 against master 39d7f437)
B1   accepted by both compilers now, refused by master: an Int used as a String (interpreter: Stuck; Cut: str given ptr).
     Matcher::alternative -> effect_outside, "parts.iter().find(is_in(inside))" folds `Exn Int` into the row variable `e`
     also where the case is the body of a `handle` (Allowed.all = false): the handler then sees `e` and no Exn, and checks its
     clause at an argument nothing determines.
B1b  the same cause: a right program master runs (100) is refused now ("could not infer a parameter of Exn").
F1   front/ only, as on master: `Exn (case b of ..)` is one effect whatever the case is (Strata's effectKey), so an Int is a String.
     Wider than the known "lambda or function type". The Rust compiler refuses it (master's took memory without end).
L1   refused by both compilers, as on master: "this has the effects ?0 x, but its type allows Exn a". Any call of an
     effect-polymorphic function (map, toResult, ..) in an alternative that says what a variable of the function's row is:
     the row variable of the call is made under the variables still unknown there, so without `a`, and can't be {Exn a}.
