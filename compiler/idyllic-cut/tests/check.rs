//! The checker of the Cut the lowering makes, and the machine that runs it
//! looking at how each value is held: what they find, shown on Cut that was
//! once made of real programs, and answered wrongly or crashed.
//!
//! That they find nothing in what is made now is held to over every program
//! of the corpora, in `idyll-eval`'s tests, for this compiler's and front/'s.

use idyllic_cut::run::Outcome;

fn checked(text: &str) -> Vec<String> {
    idyllic_cut::check::check(&idyllic_cut::parse::program(text).expect("Cut"))
}

fn run(text: &str) -> Outcome {
    idyllic_cut::run::run(&idyllic_cut::parse::program(text).expect("Cut"), 10_000).1
}

const BOX: &str = "data idyll:Prelude/\"#Box\" <'a0> { Box('a0) }\n\n";

/// A local function lowered with what the first place that uses it knows,
/// where `x : Of b` is a `str`, and called from another, where it is an
/// `i64`: "no arm of the case matches" on Glade, and a crash on Silo.
#[test]
fn a_local_function_given_what_another_use_of_it_knows() {
    let text = format!(
        "cut 0\nentry idyll:Main/\"#entry\"\nanswer none\n\n{BOX}\
def idyll:Main/f.go (b_1: bool, x_2: str; k_3: ptr) ! {{}} =
  <x_2 | k_3>

def idyll:Main/f (b_4: bool, x_5: any; k_6: ptr) ! {{}} =
  prim if(b_4; μ̃ u_7: unit.
    idyll:Main/f.go(b_4, x_5; k_6), μ̃ u_8: unit.
    <x_5 | μ̃ b_9: ptr.
      <b_9 | case {{
        idyll:Prelude/\"#Box\".Box(v_10: i64) =>
          idyll:Main/f.go(b_4, v_10; k_6)
      }}>>)

def idyll:Main/\"#entry\" (; k_11: ptr) =
  idyll:Main/f(true, idyll:Prelude/\"#Box\".Box(5); k_11)
"
    );
    assert_eq!(checked(&text), ["in idyll:Main/f: `x_2` of idyll:Main/f.go is `str`, and is given `i64`"]);
    assert!(matches!(run(&text), Outcome::Wrong(_)), "{:?}", run(&text));
}

/// A clause's parameter said to be what a family of the operation's own makes
/// of an `Int`, and given the box it comes in: an address was the answer.
#[test]
fn a_clause_given_a_box_for_what_is_in_it() {
    let text = format!(
        "cut 0\nentry idyll:Main/\"#entry\"\nanswer none\n\n{BOX}\
effect idyll:Main/E {{ e1(desc, any) -> any }}

def idyll:Main/\"#generic1\" <'f_2 = d_1> (d_1: desc, x_3: 'f_2, r_4: ptr; k_5: ptr) ! {{}} =
  <r_4 | resume(x_3; k_5)>

def idyll:Main/\"#entry\" (; k_11: ptr) =
  <μ b_16.
    handle {{
      idyll:Main/E.e1(d_6: desc, x_7: any; r_8: ptr, k_9: ptr) =>
        idyll:Main/\"#generic1\"(d_6, x_7, r_8; k_9);
      return(x_10: i64; k_12: ptr) =>
        <x_10 | k_12>
    }} in μ b_13.
      perform idyll:Main/E.e1(desc(i64), idyll:Prelude/\"#Box\".Box(3); μ̃ b_14: ptr.
        <b_14 | case {{
          idyll:Prelude/\"#Box\".Box(v_15: i64) =>
            <v_15 | b_13>
        }}>)
    ; b_16 | μ̃ v_17: i64.
    <v_17 | k_11>>
"
    );
    assert!(checked(&text).iter().any(|why| why.contains("`x_3`") && why.contains("is given `any`")), "{:?}", checked(&text));
    assert!(matches!(run(&text), Outcome::Wrong(_)), "{:?}", run(&text));
}

/// A descriptor is put for the representation variable it is for: what
/// is given at `'a` is as the descriptor says, and no other.
#[test]
fn a_value_is_held_as_the_descriptor_beside_it_says() {
    let given = |d: &str, v: &str| {
        format!(
            "cut 0\nentry idyll:Main/\"#entry\"\nanswer none\n\n\
def idyll:Main/id <'a_2 = d_1> (d_1: desc, x_3: 'a_2; k_4: ptr) ! {{}} =
  <x_3 | k_4>

def idyll:Main/\"#entry\" (; k_5: ptr) =
  idyll:Main/id(desc({d}), {v}; k_5)
"
        )
    };
    assert_eq!(checked(&given("i64", "3")), [""; 0]);
    assert_eq!(run(&given("i64", "3")), Outcome::Done(None));
    assert_eq!(checked(&given("str", "\"s\"")), [""; 0]);
    assert_eq!(checked(&given("str", "3")), ["in idyll:Main/\"#entry\": `x_3` of idyll:Main/id is `str`, and is given `i64`"]);
    assert!(matches!(run(&given("str", "3")), Outcome::Wrong(_)));
    assert_eq!(checked(&given("any", "3")), ["in idyll:Main/\"#entry\": `x_3` of idyll:Main/id is `any`, and is given `i64`"]);
}

/// A closure's parameter that is erased, bound as what its type is held
/// as, an `i64`, and given `()` by what applies it, which knows it is erased:
/// the AxCut machine refuses it, and native code would read a number that is
/// not there. And a `unit` given a number. (What a closure takes is not in
/// the text, so only running it tells.)
#[test]
fn an_erased_parameter_is_unit_where_it_is_bound_and_given() {
    let given = |rep: &str, v: &str| {
        format!(
            "cut 0\nentry idyll:Main/\"#entry\"\nanswer none\n\n\
def idyll:Main/\"#entry\" (; k_1: ptr) =
  <cocase {{
    apply(n_2: {rep}; k_3: ptr) ! {{}} =>
      <5 | k_3>
  }} | apply({v}; μ̃ a_4: i64.
    <unit | k_1>)>
"
        )
    };
    assert_eq!(run(&given("unit", "unit")), Outcome::Done(None));
    assert_eq!(run(&given("i64", "unit")), Outcome::Wrong("`n_2` of a function is `i64`, and is given `unit`".into()));
    assert_eq!(run(&given("ptr", "unit")), Outcome::Wrong("`n_2` of a function is `ptr`, and is given `unit`".into()));
    assert_eq!(run(&given("unit", "42")), Outcome::Wrong("`n_2` of a function is `unit`, and is given `i64`".into()));
}

/// What the printer writes is read back as the same program.
#[test]
fn what_is_written_is_read_back() {
    let text = format!(
        "cut 0\nentry idyll:Main/\"#entry\"\nanswer none\n\n{BOX}\
def idyll:Main/\"#entry\" (; k_1: ptr) =
  <idyll:Prelude/\"#Box\".Box(3) | k_1>
"
    );
    let program = idyllic_cut::parse::program(&text).expect("Cut");
    assert_eq!(idyllic_cut::parse::program(&program.to_string()).as_ref(), Ok(&program));
}

/// A program to debug: its positions and names (`source S = "path"`,
/// `@S:a-b s`, `x: rep @"name" "type"`, `def S @"name"`, `apply @"name"`)
/// are read back as written, and the checker and the machine look through
/// them, as the program without them is.
#[test]
fn positions_and_names_are_read_back_and_looked_through() {
    let text = "cut 0\nentry idyll:Main/\"#entry\"\nanswer none

source idyll:App/\"src/Main.idl\" = \"/home/me/App/src/Main.idl\"

val idyll:App/total @\"total\" : i64 =
  @idyll:App/\"src/Main.idl\":40-45 prim add(1, 2; halt)

def idyll:App/double @\"double\" (x_1: i64 @\"x\" \"Int\"; k_2: ptr) ! {} =
  @idyll:App/\"src/Main.idl\":15-20 prim add(x_1, x_1; k_2)

def idyll:Main/\"#entry\" (; k_3: ptr) =
  <cocase {
    apply @\"twice\"(n_4: i64 @\"n\"; k_5: ptr) =>
      @idyll:App/\"src/Main.idl\":30-39 idyll:App/double(n_4; k_5)
  } | μ̃ f_6: ptr.
    <f_6 | apply(idyll:App/total; μ̃ v_7: i64.
      prim eq(v_7, 6; μ̃ b_8: bool.
        prim if(b_8; μ̃ u_9: unit.
          error \"wrong\", μ̃ u_10: unit.
          <unit | k_3>)))>>
";
    let program = idyllic_cut::parse::program(text).expect("Cut");
    assert_eq!(program.sources.len(), 1);
    assert_eq!(program.names.binders["x_1"], idyllic_cut::Shown { name: "x".into(), ty: "Int".into() });
    assert_eq!(program.names.binders["n_4"].ty, "");
    assert_eq!(program.names.methods["k_5"], "twice");
    assert_eq!(program.to_string(), text);
    assert!(checked(text).is_empty(), "{:?}", checked(text));
    assert_eq!(run(text), run(&program.stripped().to_string()));
    assert!(!matches!(run(text), Outcome::Stopped(_)), "{:?}", run(text));
    // one in a file nothing declares is refused
    assert!(idyllic_cut::parse::program(&text.replace("source idyll:App/\"src/Main.idl\" = \"/home/me/App/src/Main.idl\"\n", "")).is_err());
}

/// A function given to an operation whose effect is of a family: whoever
/// performed it gave one that takes a box, and the clause, knowing the family,
/// gave it the number. Each place is right by itself, so it is where the
/// function goes that says they differ.
#[test]
fn a_function_performed_takes_what_the_clause_does_not_give() {
    let text = "cut 0\nentry idyll:Main/\"#entry\"\nanswer none

effect idyll:Main/E { wi(ptr) -> i64 }

def idyll:Main/p (f_1: ptr; k_2: ptr) ! {idyll:Main/E} =
  <cocase {
    apply(v_3: any; k_4: ptr) =>
      <v_3 | μ̃ b_5: ptr.
        <b_5 | case {
          idyll:Prelude/\"#Box\".Box(v_6: i64) =>
            <f_1 | apply(v_6; k_4)>
        }>>
  } | μ̃ g_7: ptr.
    perform idyll:Main/E.wi(g_7; k_2)>

def idyll:Main/\"#entry\" (; k_8: ptr) =
  handle {
    idyll:Main/E.wi(g_9: ptr; r_10: ptr, k_11: ptr) =>
      <g_9 | apply(4; μ̃ v_12: i64.
        <r_10 | resume(v_12; k_11)>)>;
    return(r_13: i64; k_14: ptr) =>
      <r_13 | k_14>
  } in μ b_15.
    <cocase {
      apply(n_16: i64; k_17: ptr) =>
        prim add(n_16, 1; k_17)
    } | μ̃ f_18: ptr.
      idyll:Main/p(f_18; b_15)>
  ; k_8
";
    let text = text.replace("\n\neffect", &format!("\n\n{BOX}effect"));
    assert_eq!(checked(&text), ["in idyll:Main/\"#entry\": a function is given `i64`, and takes `any`"]);
    assert!(matches!(run(&text), Outcome::Wrong(_)), "{:?}", run(&text));
}

/// The same of what one gives back: a box, read as a number (and so a wrong
/// answer, with nothing said).
#[test]
fn a_function_performed_gives_what_the_clause_does_not_take() {
    let text = "cut 0\nentry idyll:Main/\"#entry\"\nanswer none

effect idyll:Main/E { wi(ptr) -> i64 }

def idyll:Main/p (; k_2: ptr) ! {idyll:Main/E} =
  <cocase {
    apply(v_3: bool; k_4: ptr) =>
      <idyll:Prelude/\"#Box\".Box(4) | k_4>
  } | μ̃ g_7: ptr.
    perform idyll:Main/E.wi(g_7; k_2)>

def idyll:Main/\"#entry\" (; k_8: ptr) =
  handle {
    idyll:Main/E.wi(g_9: ptr; r_10: ptr, k_11: ptr) =>
      <g_9 | apply(false; μ̃ v_12: i64.
        <r_10 | resume(v_12; k_11)>)>;
    return(r_13: i64; k_14: ptr) =>
      <r_13 | k_14>
  } in μ b_15.
    idyll:Main/p(; b_15)
  ; k_8
";
    let text = text.replace("\n\neffect", &format!("\n\n{BOX}effect"));
    assert_eq!(checked(&text), ["in idyll:Main/\"#entry\": what a function gives is wanted as `i64`, and it gives `ptr`"]);
    assert!(matches!(run(&text), Outcome::Wrong(_)), "{:?}", run(&text));
}

/// A resumption put where a function is, which gave it the number itself: what
/// resumes takes what the operation gives, a box.
#[test]
fn a_resumption_takes_what_its_operation_gives() {
    let text = format!(
        "cut 0\nentry idyll:Main/\"#entry\"\nanswer none\n\n{BOX}\
effect idyll:Main/G {{ gi(any) -> any }}

def idyll:Main/\"#entry\" (; k_8: ptr) =
  handle {{
    idyll:Main/G.gi(x_9: any; r_10: ptr, k_11: ptr) =>
      <r_10 | μ̃ j_12: ptr.
        <x_9 | case {{
          idyll:Prelude/\"#Box\".Box(v_13: i64) =>
            <j_12 | apply(v_13; k_11)>
        }}>>;
    return(r_14: i64; k_15: ptr) =>
      <r_14 | k_15>
  }} in μ b_16.
    perform idyll:Main/G.gi(idyll:Prelude/\"#Box\".Box(3); μ̃ b_17: ptr.
      <b_17 | case {{
        idyll:Prelude/\"#Box\".Box(v_18: i64) =>
          <v_18 | b_16>
      }}>)
  ; k_8
"
    );
    assert_eq!(checked(&text), ["in idyll:Main/\"#entry\": a resumption is given `i64`, and takes `any`"]);
    assert!(matches!(run(&text), Outcome::Wrong(_)), "{:?}", run(&text));
}

/// The same where a function that takes the number may be there too, which the
/// resumption is not excused by.
#[test]
fn a_resumption_beside_a_function_takes_what_its_operation_gives() {
    let text = format!(
        "cut 0\nentry idyll:Main/\"#entry\"\nanswer none\n\n{BOX}\
effect idyll:Main/G {{ gi(any) -> any }}

def idyll:Main/give (f_1: ptr; k_2: ptr) =
  <f_1 | apply(3; k_2)>

def idyll:Main/\"#entry\" (; k_8: ptr) =
  handle {{
    idyll:Main/G.gi(x_9: any; r_10: ptr, k_11: ptr) =>
      <cocase {{
        apply(n_12: i64; k_13: ptr) =>
          prim add(n_12, 1; k_13)
      }} | μ̃ f_14: ptr.
        idyll:Main/give(f_14; μ̃ n_15: i64.
          idyll:Main/give(r_10; k_11))>;
    return(r_16: i64; k_17: ptr) =>
      <r_16 | k_17>
  }} in μ b_18.
    perform idyll:Main/G.gi(idyll:Prelude/\"#Box\".Box(3); μ̃ b_19: ptr.
      <b_19 | case {{
        idyll:Prelude/\"#Box\".Box(v_20: i64) =>
          <v_20 | b_18>
      }}>)
  ; k_8
"
    );
    assert_eq!(checked(&text), ["in idyll:Main/give: a resumption is given `i64`, and takes `any`"]);
    assert!(matches!(run(&text), Outcome::Wrong(_)), "{:?}", run(&text));
}

/// What a build refuses a program for is only what is certainly wrong: not a
/// call nothing that may be there fits, which may never happen, nor what a
/// representation variable is.
#[test]
fn a_build_refuses_only_what_is_certainly_wrong() {
    let certain = |text: &str| idyllic_cut::check::certain(&idyllic_cut::parse::program(text).expect("Cut"));
    let program = |defs: &str| format!("cut 0\nentry idyll:Main/\"#entry\"\nanswer none\n\n{defs}");
    // `f (Just g) = g 1`, only ever given `Nothing`, and the one `Just` there is
    // has a function that takes a string
    let never = program(
        "data idyll:Main/M { N; J(ptr) }

def idyll:Main/f (m_1: ptr; k_2: ptr) =
  <m_1 | case {
    idyll:Main/M.N =>
      <0 | k_2>;
    idyll:Main/M.J(g_3: ptr) =>
      <g_3 | apply(1; k_2)>
  }>

def idyll:Main/h (m_4: ptr; k_5: ptr) =
  <m_4 | case {
    idyll:Main/M.N =>
      <0 | k_5>;
    idyll:Main/M.J(g_6: ptr) =>
      <g_6 | apply(\"ab\"; k_5)>
  }>

def idyll:Main/\"#entry\" (; k_7: ptr) =
  idyll:Main/f(idyll:Main/M.N; μ̃ n_8: i64.
    idyll:Main/h(idyll:Main/M.J(cocase {
      apply(s_9: str; k_10: ptr) =>
        prim stringByteLength(s_9; k_10)
    }); k_7))
",
    );
    assert_eq!(checked(&never), ["in idyll:Main/f: a function is given `i64`, and takes `str`"]);
    assert_eq!(certain(&never), [""; 0]);
    assert_eq!(run(&never), Outcome::Done(None));
    // a number at `'a`, not bound again as one
    let known = program(
        "def idyll:Main/f <'a_2 = d_1> (d_1: desc, n_3: 'a_2; k_4: ptr) =
  prim stringByteLength(n_3; k_4)

def idyll:Main/\"#entry\" (; k_5: ptr) =
  idyll:Main/f(desc(str), \"ab\"; k_5)
",
    );
    assert_eq!(checked(&known).len(), 1);
    assert_eq!(certain(&known), [""; 0]);
    // and a word given for a string is refused wherever it is
    let wrong = program(
        "def idyll:Main/f (s_1: str; k_2: ptr) =
  prim stringByteLength(s_1; k_2)

def idyll:Main/\"#entry\" (; k_3: ptr) =
  idyll:Main/f(3; k_3)
",
    );
    assert_eq!(certain(&wrong), ["in idyll:Main/\"#entry\": `s_1` of idyll:Main/f is `str`, and is given `i64`"]);
}

/// A string a match says an `a` is, given to `any` as it is: the back end's
/// copy for an `Int` has the number there, in the alternative for a string,
/// and refuses the program.
#[test]
fn what_a_match_says_is_a_string_is_not_given_to_any_as_it_is() {
    let program = |throw: &str| {
        format!(
            "cut 0\nentry idyll:Main/\"#entry\"\nanswer none\n\n\
data idyll:Main/Rep {{ RI; RS }}

effect idyll:Main/Exn {{ throw(any) -> i64 }}

def idyll:Prelude/\"#any\".str (x_20: str; k_21: ptr) ! {{}} =
  prim eq(0, 1; μ̃ b_22: bool.
    prim if(b_22; μ̃ u_23: unit.
      <x_20 | k_21>, μ̃ u_24: unit.
      idyll:Prelude/\"#any\".str(x_20; k_21)))

def idyll:Main/throws (s_30: str; k_31: ptr) =
  {throw}

def idyll:Main/f <'a_2 = d_1> (d_1: desc, r_3: ptr, x_4: 'a_2; k_5: ptr) =
  <r_3 | case {{
    idyll:Main/Rep.RI =>
      <x_4 | k_5>;
    idyll:Main/Rep.RS =>
      <x_4 | μ̃ v_6: str.
        idyll:Main/throws(v_6; k_5)>
  }}>

def idyll:Main/\"#entry\" (; k_7: ptr) =
  handle {{
    idyll:Main/Exn.throw(e_8: any; r_9: ptr, k_10: ptr) =>
      <0 | k_10>;
    return(x_11: i64; k_12: ptr) =>
      <x_11 | k_12>
  }} in μ b_13.
    idyll:Main/f(desc(i64), idyll:Main/Rep.RI, 4; b_13)
  ; k_7
"
        )
    };
    let copies = |text: &str| idyllic_cut::copies::check(&idyllic_cut::parse::program(text).expect("Cut"));
    let as_it_is = program("perform idyll:Main/Exn.throw(s_30; k_31)");
    assert_eq!(copies(&as_it_is), ["in idyll:Main/throws: the argument 0 of idyll:Main/Exn.throw is `any`, and is given `i64` in a copy", "in idyll:Main/throws: the argument 0 of idyll:Main/Exn.throw is `any`, and is given `f64` in a copy"]);
    assert_eq!(checked(&as_it_is), ["in idyll:Main/throws: the argument 0 of idyll:Main/Exn.throw is `any`, and is given what may be a word where it is not reached"]);
    // it runs all the same, as nothing gets there
    assert_eq!(run(&as_it_is), Outcome::Done(None));
    let kept = program("idyll:Prelude/\"#any\".str(s_30; μ̃ v_32: any.\n    perform idyll:Main/Exn.throw(v_32; k_31))");
    assert_eq!(copies(&kept), [""; 0]);
    assert_eq!(checked(&kept), [""; 0]);
    assert_eq!(run(&kept), Outcome::Done(None));
}
