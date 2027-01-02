//! What is known only inside a part of a program stays there. The effects a
//! `case`'s alternative has may be told by what matching bound in it, `Exn t`
//! with the `t` of a `Mk : {t : Type} -> t -> Pack`; outside it there is no
//! such `t`, so they may not get out, or what handles them would take the
//! value thrown for one of whatever type is in `t`'s place there.

use idyllic::pipeline::{self, Evaluation, Options};
use idyllic_diagnostics::OutputStyle;

fn run(src: &str) -> pipeline::Output {
    pipeline::run(src, &Options { debug: false, style: OutputStyle::PLAIN, live: false })
}

fn diags(out: &pipeline::Output) -> Vec<String> {
    out.diagnostics
        .iter()
        .map(|d| match d.labels.first() {
            Some(l) => format!("{}: {}", d.message, l.message),
            None => d.message.clone(),
        })
        .collect()
}

#[track_caller]
fn rejects(src: &str, expected: &[&str]) {
    assert_eq!(diags(&run(src)), expected, "{src}");
}

/// `part` of what is there has `effects`, which nothing outside it can say.
#[track_caller]
fn stays_in(part: &str, effects: &str, src: &str) {
    let expected = format!("effects known only inside: {part} has the effects {effects}, and what that is, is known only inside it");
    rejects(src, &[&expected]);
}

#[track_caller]
fn value(src: &str) -> String {
    let out = run(src);
    assert!(out.diagnostics.is_empty(), "{src}\nunexpected diagnostics: {:#?}", diags(&out));
    match (out.evaluation, out.body_type) {
        (Some(Evaluation::Value(v)), Some(ty)) => format!("{v} : {ty}"),
        other => panic!("{src}\nexpected a value, got {other:?}"),
    }
}

const ALTERNATIVE: &str = "an alternative of this";
const CLAUSE: &str = "this clause";
const LET: &str = "this";

const PACK: &str = "effect Exn (e : Type) where\n  throw : {a : Type} -> e -> a\n\n\
                    data Pack : Type 1 where\n  Mk : {t : Type} -> t -> Pack\n\nuse Pack.*\n\n\
                    pack : Int -> Pack\npack n = Mk \"hello\"\n\n";

/// An effect told by a value.
const AT: &str = "effect At (n : Int) where\n  at : () -> Int\n\n";

/// `f`, whose body handles `inner`, with its throws answered by `clause`.
fn answered(inner: &str, clause: &str) -> String {
    format!("{PACK}f : Pack -> Int\nf p = handle (1 + {inner}) with\n  throw e k -> {clause}\n\nf (pack 0)\n")
}

/// What is thrown given back where it was, as an `Int`: with a `String`
/// thrown, `1 +` that ran on its memory.
fn thrown(inner: &str) -> String {
    answered(inner, "k e")
}

fn handled_at(inner: &str) -> String {
    format!("{AT}f : (Int, Int) -> Int\nf p = handle {inner} with\n  at _ k -> 1\n\nf (1, 2)\n")
}

// ---------------------------------------------------------------------------
// Matching
// ---------------------------------------------------------------------------

#[test]
fn an_alternatives_hidden_type_does_not_leave_in_its_effects() {
    stays_in(ALTERNATIVE, "Exn t", &thrown("(case p of Mk x -> throw x)"));
    // whatever the handler does with what was thrown
    let ignored = format!("{PACK}f : Pack -> Int\nf p = handle (case p of Mk x -> throw x) with\n  throw e k -> 0\n\nf (pack 0)\n");
    stays_in(ALTERNATIVE, "Exn t", &ignored);
    // what is matched need not be a variable
    stays_in(ALTERNATIVE, "Exn t", &thrown("(case pack 1 of Mk x -> throw x)"));
    // with what the type is a part of
    stays_in(ALTERNATIVE, "Exn (Maybe t)", &thrown("(case p of Mk x -> throw (Just x))"));
}

#[test]
fn a_let_pattern_a_lambda_and_an_equation_are_alternatives() {
    stays_in(ALTERNATIVE, "Exn t", &thrown("(let (Mk x) = p in throw x)"));
    stays_in(ALTERNATIVE, "Exn t", &thrown("(let (Mk x) = pack 1 in throw x)"));
    stays_in(ALTERNATIVE, "Exn t", &answered("(((\\(Mk x) -> throw x) : Pack -> Int ! Exn Int) p)", "e"));
    stays_in(ALTERNATIVE, "Exn t", &format!("{PACK}g : Pack -> Int ! Exn Int\ng (Mk x) = throw x\n\nhandle g (pack 0) with\n  throw e k -> e + 1\n"));
    let local = "let { g : Pack -> Int ! Exn Int; g (Mk x) = throw x } in g p";
    stays_in(ALTERNATIVE, "Exn t", &answered(&format!("({local})"), "e"));
}

#[test]
fn a_matched_match_inside_another_keeps_its_types_too() {
    // the outer one's type, in the inner one's effects
    stays_in(ALTERNATIVE, "Exn t", &thrown("(case p of Mk x -> case pack 1 of Mk y -> throw x)"));
    let two = "data Two : Type 1 where\n  One : Pack -> Two\n  None : Two\n\n\
               f : Two -> Int\nf p = handle (1 + (case p of { Two.One (Mk x) -> throw x; Two.None -> 0 })) with\n  throw e k -> k e\n\nf (Two.One (pack 0))\n";
    stays_in(ALTERNATIVE, "Exn t", &format!("{PACK}{two}"));
}

#[test]
fn a_guard_and_what_it_guards_are_in_the_alternative() {
    stays_in(ALTERNATIVE, "Exn t", &thrown("(case p of { Mk x | throw x -> 1 | otherwise -> 0 })"));
    stays_in(ALTERNATIVE, "Exn t", &thrown("(case p of { Mk x | 1 < 2 -> throw x | otherwise -> 0 })"));
}

#[test]
fn an_equation_under_with_is_an_alternative() {
    let with = |of: &str| format!("{PACK}h : Pack -> Int ! Exn Int\nh p with {of}\n  ... | Mk x = 1 + throw x\n\nhandle h (pack 0) with\n  throw e k -> e\n");
    stays_in(ALTERNATIVE, "Exn t", &with("p"));
    stays_in(ALTERNATIVE, "Exn t", &with("pack 1"));
}

#[test]
fn a_copatterns_match_is_an_alternative() {
    let boxed = |row: &str, eq: &str, get: &str| format!("{PACK}codata Box where\n  Get : Box -> Int{row}\n\nmk : Pack -> Box\n{eq}\n\n{get}\n");
    let inside = "(mk p).Get = handle (1 + (case p of Mk x -> throw x)) with\n  throw e k -> k e";
    stays_in(ALTERNATIVE, "Exn t", &boxed("", inside, "(mk (pack 0)).Get"));
    stays_in(ALTERNATIVE, "Exn t", &boxed(" ! Exn Int", "(mk (Mk x)).Get = throw x", "handle (mk (pack 0)).Get with\n  throw e k -> e"));
}

#[test]
fn a_where_function_is_checked_as_any_is() {
    let body = "f : Pack -> Int\nf p = handle (1 + go p) with\n    throw e k -> e\n  where\n    go : Pack -> Int ! Exn Int\n    go (Mk x) = throw x\n\nf (pack 0)\n";
    stays_in(ALTERNATIVE, "Exn t", &format!("{PACK}{body}"));
    // called where it was matched: what it does is done there
    stays_in(ALTERNATIVE, "Exn t", &thrown("(case p of Mk x -> let go = \\u -> (throw x : Int) in go ())"));
}

/// Two of them were taken for one effect: what one put, of its own type, the
/// other got, as its own.
#[test]
fn two_alternatives_hidden_types_are_not_one() {
    let src = "effect State (s : Type) where\n  get : () -> s\n  put : s -> ()\n\n\
               data Pack : Type 1 where\n  Mk : {t : Type} -> t -> (t -> Int) -> Pack\n\nuse Pack.*\n\n\
               f : Pack -> Pack -> Int\n\
               f p q = (handle ((case p of Mk x g -> let u = put x in 1) + (case q of Mk y g -> g (get ()))) with\n  \
               return x -> \\s -> x\n  get _ k -> \\s -> k s s\n  put s k -> \\r -> k () s) 0\n\n\
               f (Mk 7 (\\n -> n)) (Mk \"hello\" Std.String.byteLength)\n";
    let said = diags(&run(src));
    let state = "effects known only inside: an alternative of this has the effects State t, and what that is, is known only inside it";
    assert_eq!(said.first().map(String::as_str), Some(state), "{said:#?}");
}

#[test]
fn a_hidden_effect_is_known_only_inside() {
    let run = "effect Ask where\n  ask : () -> Int\n\ndata Run : Type 1 where\n  Go : {e : Effect} -> (() -> Int ! e) -> Run\n\n";
    stays_in(ALTERNATIVE, "e", &format!("{run}f : Run -> Int\nf r = case r of Run.Go g -> g ()\n\nf (Run.Go (\\u -> ask ()))\n"));
    let handled = "f : Run -> Int\nf r = handle (case r of Run.Go g -> g ()) with\n  ask _ k -> k 1\n\nf (Run.Go (\\u -> ask ()))\n";
    stays_in(ALTERNATIVE, "e", &format!("{run}{handled}"));
}

#[test]
fn nor_do_values_matching_bound() {
    stays_in(ALTERNATIVE, "At a", &handled_at("(case p of (a, b) -> at {a} ())"));
    stays_in(ALTERNATIVE, "At a", &handled_at("((\\(a, b) -> at {a} ()) p)"));
    // what is matched, whole (it has no name but the alternative's)
    let whole = format!("{AT}g : Int -> Int\ng n = n + 1\n\nf : Int -> Int\nf m = handle (case g m of n -> at {{n}} ()) with\n  at _ k -> 1\n\nf 2\n");
    stays_in(ALTERNATIVE, "At _", &whole);
}

/// A search put off to the end of the definition finds what `Exn v.It`
/// is told by: nothing says before that it is the alternative's `t`.
#[test]
fn what_is_found_out_later_does_not_leave_either() {
    let src = format!(
        "{PACK}codata Says (t : Type) : Type 1 where\n  It : Says t -> Type\n\n\
         @hint\nitself : {{t : [] Type}} -> Says t\nitself {{t}} = cocase {{ It -> t }}\n\n\
         data W : {{t : Type}} -> Says t -> Type 1 where\n  MkW : {{t : Type}} -> {{v : Says t}} -> W v\n\n\
         op : {{t : Type}} -> {{auto v : Says t}} -> t -> W v ! Exn (v.It)\nop x = W.MkW\n\n\
         f : Pack -> Int\nf p = handle (case p of Mk x -> let w = op x in 1) with\n  throw e k -> 0\n\nf (pack 0)\n"
    );
    stays_in(ALTERNATIVE, "Exn t", &src);
}

// ---------------------------------------------------------------------------
// Handlers and lets
// ---------------------------------------------------------------------------

#[test]
fn what_an_operation_hides_does_not_leave_its_clause() {
    let give = "effect Give where\n  give : {t : Type} -> t -> Int\n\n";
    let hidden = "f : () -> Int\nf u = handle (handle (1 + give \"hello\") with\n    give x k -> 1 + throw x) with\n  throw e k -> k e\n\nf ()\n";
    stays_in(CLAUSE, "Exn t", &format!("{PACK}{give}{hidden}"));
    let arg = "effect Pick where\n  pick : Int -> Int\n\nf : () -> Int\nf u = handle (handle pick 3 with\n    pick n k -> at {n} ()) with\n  at _ k -> 1\n\nf ()\n";
    stays_in(CLAUSE, "At n", &format!("{AT}{arg}"));
}

#[test]
fn nor_does_what_a_return_clause_is_given() {
    let ask = "effect Ask where\n  ask : () -> Int\n\nf : () -> Int\nf u = handle (handle ask () with\n    return n -> n + at {n} ()\n    ask _ k -> k 1) with\n  at _ k -> 1\n\nf ()\n";
    stays_in(CLAUSE, "At n", &format!("{AT}{ask}"));
}

#[test]
fn a_let_whose_definition_has_effects_is_known_only_in_its_body() {
    let ask = "effect Ask where\n  ask : () -> Int\n\n";
    let src = |n: &str| format!("{AT}{ask}f : () -> Int ! Ask\nf u = handle (let n = {n} in at {{n}} ()) with\n  at _ k -> k 1\n\nhandle f () with\n  ask _ k -> k 1\n");
    stays_in(LET, "At n", &src("ask ()"));
    // one with none is what it is defined as
    assert_eq!(value(&src("2 + 1")), "1 : Int");
}

/// The definitions of a `let` after it see it as the body does, and what
/// they do is done where the `let` is.
#[test]
fn nor_do_the_definitions_after_it_let_it_out() {
    let ask = "effect Ask where\n  ask : () -> Int\n\n";
    let src = |n: &str| format!("{AT}{ask}f : () -> Int ! Ask\nf u = handle (let {{ n = {n}; m = at {{n}} () }} in m) with\n  at _ k -> k 1\n\nhandle f () with\n  ask _ k -> k 1\n");
    stays_in(LET, "At n", &src("ask ()"));
    assert_eq!(value(&src("2 + 1")), "1 : Int");
    // `x.T`, out of the `let`, was the `x.T` of the operation's own `x`
    let any = "codata Any : Type 1 where\n  T : Any -> Type\n  V : (x : Any) -> x.T\n\n\
               effect Exn (e : Type) where\n  throw : {x : Any} -> e -> x.T\n\neffect Get where\n  get : () -> Any\n\n\
               s : Any\ns.T = String\ns.V = \"hello\"\n\nn : Any\nn.T = Int\nn.V = 1\n\n\
               f : () -> Int ! Get\nf u = handle (1 + (let { x = get (); y = throw {x.T} {n} (x.V) } in y)) with\n  throw e k -> k e\n\n\
               handle f () with\n  get _ k -> k s\n";
    stays_in(LET, "Exn x.T", any);
}

/// `let [n] = e in ..`: with effects in `e`, `n` has no value to go by, any
/// more than in `let n = e in ..`.
#[test]
fn an_opened_box_is_known_only_in_its_body_as_a_let_is() {
    let ask = "effect Ask where\n  ask : () -> Int\n\n";
    let src = |n: &str| format!("{AT}{ask}f : () -> Int ! Ask\nf u = handle (let [n] = [{n}] in at {{n}} ()) with\n  at _ k -> k 1\n\nhandle f () with\n  ask _ k -> k 1\n");
    stays_in(LET, "At n", &src("ask ()"));
    assert_eq!(value(&src("2 + 1")), "1 : Int");
    // the two are two runs of `ask`, and need not agree
    let same = "data Same : Int -> Int -> Type where\n  Refl : {x : Int} -> Same x x\n\n";
    let two = |a: &str| format!("{ask}{same}f : () -> Int ! Ask\nf u = let [n] = [{a}] in let [m] = [{a}] in let p = (Same.Refl : Same n m) in m - n\n\nhandle f () with\n  ask _ k -> k 1\n");
    rejects(&two("ask ()"), &["type mismatch: expected Same n m, but this has type Same n n"]);
    assert_eq!(value(&two("3")), "0 : Int");
    // and no type of what it is in may mention it
    let ty = format!("{ask}{same}f : () -> Int ! Ask\nf u = let p = (let [n] = ([ask ()] : Int []) in (Same.Refl : Same n n)) in 1\n\nhandle f () with\n  ask _ k -> k 1\n");
    rejects(&ty, &["a type cannot depend on this: the type of this depends on n, whose definition has effects"]);
}

// ---------------------------------------------------------------------------
// And what may
// ---------------------------------------------------------------------------

#[test]
fn an_effect_handled_inside_is_fine() {
    let inside = |f: &str| format!("{PACK}f : Pack -> Int\n{f}\n\nf (pack 0)\n");
    assert_eq!(value(&inside("f p = 1 + (case p of Mk x -> handle throw x with { throw e k -> 5 })")), "6 : Int");
    assert_eq!(value(&inside("f (Mk x) = handle (1 + throw x) with { throw e k -> 5 }")), "5 : Int");
    let give = "effect Give where\n  give : {t : Type} -> t -> Int\n\n";
    let clause = "f : () -> Int\nf u = handle (1 + give \"hello\") with\n  give x k -> k (handle throw x with { throw e j -> 4 })\n\nf ()\n";
    assert_eq!(value(&format!("{PACK}{give}{clause}")), "5 : Int");
}

#[test]
fn an_effect_told_by_what_is_outside_leaves() {
    // the constructor's type is one there was already
    let same = "data P : Type -> Type 1 where\n  MkP : {t : Type} -> t -> P t\n\nf : {a : Type} -> P a -> Int ! Exn a\nf (P.MkP x) = throw x\n\nhandle f (P.MkP 3) with { throw e k -> e + 1 }\n";
    assert_eq!(value(&format!("{PACK}{same}")), "4 : Int");
    let result = "unwrap : Result a b -> b ! Exn a\nunwrap (Err e) = throw e\nunwrap (Ok x) = x\n\nr : Result String Int\nr = Err \"no\"\n\nhandle unwrap r + (case r of { Err e -> throw e; Ok x -> x }) with { throw e k -> Std.String.byteLength e }\n";
    assert_eq!(value(&format!("{PACK}{result}")), "2 : Int");
    // and an effect with nothing of the match in it
    assert_eq!(value(&format!("{PACK}f : Pack -> Int ! Exn String\nf (Mk x) = throw \"none\"\n\nhandle f (pack 0) with {{ throw e k -> Std.String.byteLength e }}\n")), "4 : Int");
}

/// A row still to be found, or a type in one, where the alternative ends is
/// not told by what is bound in it.
#[test]
fn what_is_not_known_yet_leaves_without_it() {
    let ask = "effect Ask where\n  ask : () -> Int\n\ndata Pack : Type 1 where\n  Mk : {t : Type} -> t -> (t -> Int ! Ask) -> Pack\n\nuse Pack.*\n\nrun : (() -> a ! e) -> a ! e\nrun g = g ()\n\n";
    let f = "f : Pack -> Int\nf p = handle run (\\u -> case p of Mk x g -> run (\\v -> g x)) with { ask _ k -> k 7 }\n\nf (Mk \"hello\" (\\s -> Std.String.byteLength s + ask ()))\n";
    assert_eq!(value(&format!("{ask}{f}")), "12 : Int");
    let nothing = "f : Pack -> Int\nf p = handle (case p of Mk x -> throw Nothing) with\n  throw e k -> case e of { Nothing -> 1; Just n -> n + 1 }\n\nf (pack 0)\n";
    assert_eq!(value(&format!("{PACK}{nothing}")), "1 : Int");
    // where matching said the type of a variable is of one bound after it:
    // `x` is a `List t`, with the `t` of `RL`
    let after = "data Rep : Type -> Type 1 where\n  RI : Rep Int\n  RL : {t : Type} -> Rep t -> Rep (List t)\n\nuse Rep.*\n\n\
                 f : {a : Type} -> Rep a -> (x : [] a) -> Int ! Exn (Maybe Int)\nf RI x = x\nf (RL r) x = throw Nothing\n\n\
                 handle f (RL RI) (4 :: Nil) with { throw e k -> 3 }\n";
    assert_eq!(value(&format!("{PACK}{after}")), "3 : Int");
}

// ---------------------------------------------------------------------------
// Matching on what an effect is
// ---------------------------------------------------------------------------

/// A match that says what an effect variable is says nothing of what is
/// handled around it: the effect is `Exn Int` there, not the variable, which
/// a handler of `Exn` would not see.
#[test]
fn an_effect_a_match_says_is_a_variable_is_handled_at_what_it_is() {
    let src = |clause: &str| {
        format!(
            "effect Exn (e : Type) where\n  throw : {{a : Type}} -> e -> a\n\ndata IsE : Effect -> Type 1 where\n  IE : IsE (Exn Int)\n\n\
             f : {{e : Effect}} -> IsE e -> Int ! e\nf p = handle (case p of {{ IsE.IE -> throw (3 : Int) }}) with\n  throw s k -> {clause}\n\n\
             handle f IsE.IE with {{ throw n k -> n }}\n"
        )
    };
    rejects(&src("Std.String.byteLength s"), &["type mismatch: expected String, but this has type Int"]);
    assert_eq!(value(&src("100")), "100 : Int");
}
