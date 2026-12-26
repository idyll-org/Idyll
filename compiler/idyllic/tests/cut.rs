//! Lowering to Cut, the runtimes' upper IR (`docs/CUT.md` in the
//! Glade repository).  Until the back end's parser and reference
//! interpreter run it, what is checked is the text: that each construct
//! lowers to what the spec says it is.  Fresh names are numbered; the tests
//! read them with the numbers left out (`n_1` as `n_N`).

use idyllic::pipeline::{self, Options};
use idyllic_diagnostics::OutputStyle;

fn cut(src: &str) -> Result<String, Vec<String>> {
    let out = pipeline::compile(src, &Options { debug: false, style: OutputStyle::PLAIN, live: false });
    assert!(!out.has_errors(), "{src}\n{:#?}", out.diagnostics);
    let mut checked = out.checked.expect("checked");
    idyllic_cut::lower::lower(&mut checked, "Main").map(|p| p.to_string())
}

/// The program as Cut, with fresh names' numbers left out.
fn lowered(src: &str) -> String {
    let text = cut(src).unwrap_or_else(|e| panic!("{src}\n{e:#?}"));
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '_' && chars.peek().is_some_and(|d| d.is_ascii_digit()) {
            while chars.peek().is_some_and(|d| d.is_ascii_digit()) {
                chars.next();
            }
            out.push('N');
        }
    }
    out
}

fn has(text: &str, part: &str) {
    assert!(text.contains(part), "expected\n{part}\nin\n{text}");
}

#[test]
fn a_function_is_a_def_and_the_expression_the_entry() {
    let text = lowered("double : Int -> Int\ndouble n = n * 2\n\ndouble 21\n");
    // its value is written out (see `an_answer_is_written_out_as_the_repl_writes_it`)
    has(&text, "cut 0\nentry idyll:Main/\"#entry\"\nanswer str\n");
    has(&text, "def idyll:Main/double (n_N: i64; k_N: ptr) ! {} =\n  prim mul(n_N, 2; k_N)");
    has(&text, "def idyll:Main/\"#entry\" (; k_N: ptr) =\n  idyll:Main/double(21; μ̃ answer_N: i64.\n    idyll:Prelude/showInt(answer_N; k_N))");
    // the prelude's effect alias is a type, nothing at run time
    assert!(!text.contains("Eff"), "{text}");
}

#[test]
fn data_is_declared_built_and_taken_apart() {
    let nat = "data Nat = Z | S Nat\n\nuse Nat.*\n\nplus : Nat -> Nat -> Nat\nplus Z m = m\nplus (S n) m = S (plus n m)\n\n";
    let text = lowered(&format!("{nat}plus (S Z) (S Z)\n"));
    has(&text, "data idyll:Main/Nat { Z; S(ptr) }");
    has(&text, "<x_N | case {\n    idyll:Main/Nat.Z =>\n      <m_N | k_N>;\n    idyll:Main/Nat.S(n_N: ptr) =>");
    has(&text, "idyll:Main/plus(n_N, m_N; μ̃ v_N: ptr.\n        <idyll:Main/Nat.S(v_N) | k_N>)");
}

#[test]
fn a_type_parameter_is_a_descriptor() {
    let text = lowered("id : {a : Type} -> a -> a\nid x = x\n\nid 3\n");
    has(&text, "def idyll:Main/id <'a_N = d_a_N> (d_a_N: desc, x_N: 'a_N; k_N: ptr) ! {} =\n  <x_N | k_N>");
    has(&text, "idyll:Main/id(desc(i64), 3; μ̃ answer_N: i64.");
}

#[test]
fn the_preludes_list_has_a_representation_variable_and_its_roles() {
    let text = lowered("sum : List Int -> Int\nsum Nil = 0\nsum (x :: xs) = x + sum xs\n\nsum (1 :: 2 :: Nil)\n");
    has(&text, "data idyll:Prelude/List <'a0> { Nil; \"::\"('a0, ptr) }");
    has(&text, "roles {\n  nil = idyll:Prelude/List.Nil\n  cons = idyll:Prelude/List.\"::\"\n}");
    has(&text, "idyll:Prelude/List.\"::\"(x_N: i64, xs_N: ptr) =>");
}

#[test]
fn values_and_the_world() {
    let text = lowered("greeting : String\ngreeting = \"hello\"\n\nmain : () -> () ! Eff\nmain () = putStr greeting\n");
    has(&text, "native {\n  idyll:Prelude/Console.putStr = Console.writeOutput\n}");
    has(&text, "val idyll:Main/greeting : str =\n  <\"hello\" | halt>");
    has(&text, "perform idyll:Prelude/Console.putStr(idyll:Main/greeting; k_N)");
    // a run of `main` answers nothing
    has(&text, "answer none");
    // a string expression is the answer
    has(&lowered("\"hi\"\n"), "answer str");
}

#[test]
fn a_bool_is_branched_on_with_if() {
    let text = lowered("if 1 < 2 then \"yes\" else \"no\"\n");
    // (the two ways meet at a join point, where the answer is written out)
    has(&text, "prim if(v__N; μ̃ u_N: unit.\n        <\"no\" | j_N>, μ̃ u_N: unit.\n        <\"yes\" | j_N>) | μ̃ answer_N: str.");
}

#[test]
fn handlers_bind_the_resumption_and_where_the_handle_goes() {
    let ask = "effect Ask where\n  ask : () -> Int\n\nsum3 : () -> Int ! Ask\nsum3 u = ask () + ask () + ask ()\n\n";
    let text = lowered(&format!("{ask}handle sum3 () with\n  ask _ k -> k 10\n"));
    has(&text, "effect idyll:Main/Ask { ask(unit) -> i64 }");
    has(&text, "perform idyll:Main/Ask.ask(unit; μ̃ v_N: i64.");
    has(&text, "idyll:Main/Ask.ask(v__N: unit; r_N: ptr, k_N: ptr) =>\n      <r_N | resume(10; k_N)>;");
    has(&text, "return(x_N: i64; k_N: ptr) =>\n      <x_N | k_N>");
    has(&text, "} in μ b_N.\n    idyll:Main/sum3(unit; b_N)\n  ; μ̃ answer_N: i64.");
    // an operation resumed more than once says so
    let choose = "effect Choose where\n  @many flip : () -> Bool\n\npick : () -> Int ! Choose\npick u = if flip () then 1 else 10\n\n";
    let text = lowered(&format!("{choose}handle pick () with\n  flip _ k -> k True + k False\n"));
    has(&text, "effect idyll:Main/Choose { @many flip(unit) -> bool }");
}

#[test]
fn a_partial_application_waits_for_the_rest() {
    let text = lowered("add : Int -> Int -> Int\nadd a b = a + b\n\nlet f = add 1 in f 2\n");
    // `add 1` is an object taking `b`, as an `i64`, then calling `add`
    has(&text, "<cocase {\n    apply(a_N: i64; k_N: ptr) =>\n      idyll:Main/add(1, a_N; k_N)\n  } | μ̃ f_N: ptr.\n    <f_N | apply(2; μ̃ answer_N: i64.");
}

#[test]
fn a_small_function_of_a_trait_at_a_known_instance_is_the_call_it_makes() {
    // `toUInt8 : Integer a => a -> UInt8` reads one method off the record it
    // is given, whose superclasses' records are in it: at `Int` it is the
    // primitive, and there is no record
    let text = lowered("f : Int -> UInt8\nf k = toUInt8 (k + 1)\n\nf 3\n");
    has(&text, "prim add(k_N, 1; μ̃ v_N: i64.\n    prim toUInt8(v_N; k_N))");
    assert!(!text.contains("Integer") && !text.contains("#instance"), "{text}");
    // so it is through another such, a superclass, and a method the instance
    // writes out
    let twice = "trait Num a => Twice (a : Type) where\n  half : a -> a\n\n\
                 instance Twice Int where\n  half n = n / 2\n\n\
                 back : {a : Type} -> Twice a => a -> a\nback x = half (x + x)\n\n\
                 again : {a : Type} -> Twice a => a -> a\nagain x = half (back x)\n\n";
    let text = lowered(&format!("{twice}g : Int -> Int\ng n = again n\n\ng 3\n"));
    assert!(text.contains("def idyll:Main/g (n_N: i64") && !text.contains("Twice") && !text.contains("again"), "{text}");
    // one that does more than apply things is called, its record made
    let more = "clamp : {a : Type} -> Integer a => a -> a\nclamp x = if x < 0 then 0 else x\n\nclamp (3 : Int)\n";
    has(&lowered(more), "idyll:Main/clamp(desc(i64), ");
    // and so is one given something that computes, where it would compute
    // it at another time, or twice, or never
    let drops = "trait Zero (a : Type) where\n  zero : a -> a\n\ninstance Zero Int where\n  zero n = 0\n\n\
                 none : {a : Type} -> Zero a => a -> a\nnone x = zero x\n\n\
                 say : Int -> Int ! Console\nsay n =\n  let () = putStrLn \"said\" in n\n\n";
    has(&lowered(&format!("{drops}none (say 3)\n")), "idyll:Main/none(");
    assert!(!lowered(&format!("{drops}f : Int -> Int\nf n = none n\n\nf 3\n")).contains("none"));
}

#[test]
fn a_small_function_of_a_trait_is_called_where_the_calls_it_makes_would_not_do_the_same() {
    // a method that is a function defined inside its instance, which stays
    // where it is
    let inside = "trait Desc (a : Type) where\n  desc : a -> Int\n\n\
                  instance Desc Int where\n  desc = go where\n    go : Int -> Int\n    go n = if n <= 0 then 5 else go (n - 1)\n\n\
                  desc2 : {a : Type} -> Desc a => a -> Int\ndesc2 x = desc x\n\n\
                  desc2 (3 : Int) + desc2 (4 : Int)\n";
    has(&lowered(inside), "idyll:Main/desc2(desc(i64), ");
    assert_eq!(pipeline::run(inside, &Options { debug: false, style: OutputStyle::PLAIN, live: false }).evaluation, Some(pipeline::Evaluation::Value("10".into())));
    // a method that does something before it is given all its arguments: a
    // call of `w` computes both of them first
    let order = "trait T (a : Type) where\n  fun : a -> (a -> a ! Console) ! Console\n\n\
                 mk : Int -> (Int -> Int ! Console) ! Console\nmk a = let () = putStrLn \"mk\" in \\b -> a + b\n\n\
                 instance T Int where\n  fun = mk\n\n\
                 w : {a : Type} -> T a => a -> a -> a ! Console\nw x y = fun x y\n\n\
                 say : Int -> Int ! Console\nsay n = let () = putStrLn (\"say \" ++ showInt n) in n\n\n\
                 main : () -> () ! Console\nmain () = putStrLn (showInt (w (say 1) (say 2)))\n";
    has(&lowered(order), "idyll:Main/w(desc(i64), ");
    // an instance with a field that is computed, which is computed once, as
    // its record is made
    let field = "trait Unit (a : Type) where\n  one : a\n  plus3 : a -> a -> a -> a\n\n\
                 instance Unit Int where\n  one = 6 / 6\n  plus3 x y z = x + y + z\n\n\
                 three : {a : Type} -> Unit a => a -> a\nthree x = plus3 one one one\n\nthree (0 : Int)\n";
    has(&lowered(field), "idyll:Main/three(desc(i64), ");
    // and one that comes to more than a few calls, which could be twice as
    // many for each such function between
    let mut many = "d0 : {n : Type} -> Num n => n -> n\nd0 x = x + x\n\n".to_string();
    for i in 1..12 {
        many += &format!("d{i} : {{n : Type}} -> Num n => n -> n\nd{i} x = d{} x + d{} x\n\n", i - 1, i - 1);
    }
    has(&lowered(&format!("{many}d11 (1 : Int)\n")), "idyll:Main/d11(desc(i64), ");
}

/// Functions a pipeline is made of: one given all it takes, and one given
/// all but the list it is piped.
const STAGES: &str = "scale : Int -> List Int -> List Int\n\
                      scale k Nil = Nil\n\
                      scale k (x :: xs) = x * k :: scale k xs\n\n\
                      total : List Int -> Int\n\
                      total Nil = 0\n\
                      total (x :: xs) = x + total xs\n\n";

#[test]
fn a_pipe_is_the_call_it_makes() {
    // `x |> f` and `f <| x` are `f x`: each stage is the call it would be
    // written as, with no object made of `scale 2` and no call of the
    // prelude's pipes, which are left out
    let nested = lowered(&format!("{STAGES}f : List Int -> Int\nf xs = total (scale 3 (scale 2 xs))\n\nf (1 :: 2 :: Nil)\n"));
    let forward = lowered(&format!("{STAGES}f : List Int -> Int\nf xs = xs |> scale 2 |> scale 3 |> total\n\nf (1 :: 2 :: Nil)\n"));
    let backward = lowered(&format!("{STAGES}f : List Int -> Int\nf xs = total <| scale 3 <| scale 2 xs\n\nf (1 :: 2 :: Nil)\n"));
    has(&nested, "idyll:Main/scale(2, xs_N; μ̃ v_N: ptr.");
    assert_eq!(forward, nested);
    assert_eq!(backward, nested);
    // and so is what a pipe gives, given more
    let add = "add : Int -> Int -> Int\nadd a b = a + b\n\n";
    assert_eq!(lowered(&format!("{add}(5 |> add) 6\n")), lowered(&format!("{add}add 5 6\n")));
    // and one in a function of several equations, which is compiled as a
    // recursive definition is
    let equations = |body: &str| lowered(&format!("p : Maybe Int -> (Int -> Int) -> Int\np Nothing f = 0\np (Just n) f = {body}\n\np (Just 1) (\\n -> n)\n"));
    assert_eq!(equations("n |> f"), equations("f n"));
    // as is a section, which is given its operand where it is called; but
    // a pipe given less is the prelude's function, waiting for the rest
    let section = lowered(&format!("{STAGES}let g = (|> total) in g (1 :: Nil)\n"));
    has(&section, "apply(v_section_N_N: ptr; k_N: ptr) ! {} =>\n      idyll:Main/total(v_section_N_N; k_N)");
    let partial = lowered(&format!("{STAGES}let g = (|>) (1 :: Nil) in g total\n"));
    has(&partial, "def idyll:Prelude/\"|>\"");
}

#[test]
fn a_pipe_computes_what_it_is_given_first() {
    // `x |> f` computes `x` before `f`, which `f x` would not: where both
    // do something, `x` is bound first
    let src = "tick : Int -> Int ! Console\n\
               tick n =\n  let\n    u = printInt n\n  in n\n\n\
               pick : Int -> (Int -> Int) ! Console\n\
               pick n =\n  let\n    u = printInt n\n  in \\x -> x * 10 + n\n\n\
               main : () -> () ! Console\n\
               main u = printInt (tick 1 |> pick 2)\n";
    let text = lowered(src);
    has(&text, "idyll:Main/tick(1; μ̃ x_N: i64.\n    idyll:Main/pick(2; μ̃ r_N: ptr.");
    assert!(!text.contains("\"|>\""), "{text}");
    // `f <| x` computes `f` first, as `f x` does
    let text = lowered(&src.replace("tick 1 |> pick 2", "pick 2 <| tick 1"));
    has(&text, "idyll:Main/pick(2; μ̃ r_N: ptr.\n    idyll:Main/tick(1; μ̃ v_N: i64.");
}

#[test]
fn a_recursive_definition_inside_another_is_lifted() {
    let nat = "data Nat = Z | S Nat\n\nuse Nat.*\n\nplus : Nat -> Nat -> Nat\nplus Z m = m\nplus (S n) m = S (plus n m)\n\n";
    let add_all = "addAll : (k : [] Nat) -> List Nat -> Nat\naddAll k xs =\n  let go : List Nat -> Nat\n      go Nil = Z\n      go (x :: rest) = plus k (plus x (go rest))\n  in go xs\n\n";
    let text = lowered(&format!("{nat}{add_all}addAll (S Z) (Z :: S Z :: Nil)\n"));
    // what it uses of where it was, `k`, is its first parameter
    has(&text, "def idyll:Main/addAll.go (k_N: ptr, x_N: ptr; k_N: ptr) ! {} =");
    // and every use passes it, the recursive one too
    has(&text, "idyll:Main/addAll.go(k_N, xs_N; k_N)");
    has(&text, "idyll:Main/addAll.go(k_N, rest_N;");
    assert!(!text.contains("not lowered"), "{text}");
}

#[test]
fn mutually_recursive_definitions_inside_another_pass_on_what_they_capture() {
    let nat = "data Nat = Z | S Nat\n\nuse Nat.*\n\n";
    let parity = "parity : (flip : [] Bool) -> Nat -> Bool\nparity flip n =\n  let even : Nat -> Bool\n      even Z = flip\n      even (S m) = odd m\n      odd : Nat -> Bool\n      odd Z = if flip then False else True\n      odd (S m) = even m\n  in even n\n\n";
    let text = lowered(&format!("{nat}{parity}parity True (S (S Z))\n"));
    // each uses `flip`, so each takes it, and passes it to the other
    has(&text, "def idyll:Main/parity.even (flip_N: bool, x_N: ptr; k_N: ptr) ! {} =");
    has(&text, "def idyll:Main/parity.odd (flip_N: bool, x_N: ptr; k_N: ptr) ! {} =");
    has(&text, "idyll:Main/parity.odd(flip_N, m_N; k_N)");
    has(&text, "idyll:Main/parity.even(flip_N, m_N; k_N)");
}

#[test]
fn a_lifted_definition_is_told_the_types_it_was_generic_in() {
    let rev = "rev : {a : Type} -> List a -> List a\nrev xs =\n  let go : List a -> List a -> List a\n      go Nil acc = acc\n      go (x :: rest) acc = go rest (x :: acc)\n  in go xs Nil\n\n";
    let text = lowered(&format!("{rev}rev (1 :: 2 :: Nil)\n"));
    // `a` is the enclosing function's, so its descriptor is passed; `xs`,
    // which only an erased argument mentions, is not
    has(&text, "def idyll:Main/rev.go <'a_N = d_a_N> (d_a_N: desc, x_N: ptr, acc_N: ptr; k_N: ptr) ! {} =");
    has(&text, "idyll:Main/rev.go(d_a_N, xs_N, v_N; k_N)");
    has(&text, "idyll:Main/rev.go(d_a_N, rest_N, v_N; k_N)");
}

#[test]
fn what_a_program_uses_of_std_is_lowered_with_it_under_stds_symbols() {
    let text = lowered("use Std.Collections.List (sum)

sum #[1, 2]
");
    has(&text, "def idyll:Std/Collections.List.sum (");
    // and nothing of it that the program does not use
    assert!(!text.contains("idyll:Std/Collections.List.map"), "{text}");
}

#[test]
fn abort_is_given_up_on_in_the_programs_own_code() {
    // no runtime operation aborts: a handler around the entry writes the
    // message to standard error and exits with status 1, as Idyll's world
    let text = lowered("main : () -> () ! Abort\nmain () = abort \"no\"\n");
    has(&text, "idyll:Prelude/Abort.abort(message_N: str; r_N: ptr, k_N: ptr) =>");
    has(&text, "perform idyll:Prelude/Console.putErr(line_N;");
    has(&text, "perform idyll:Prelude/Process.exit(1;");
    // and it is not one of the runtime's
    assert!(!text.contains("Abort.abort = "), "{text}");
}

#[test]
fn an_array_is_the_runtimes_array() {
    let text = lowered("arrayGetOr 0 (arrayPush #[1; 2] 3) 0\n");
    has(&text, "<[1, 2] | μ̃ v_N: ptr.\n    prim arrayPush(v_N, 3; μ̃ v_N: ptr.\n      prim arrayGetOr(0, v_N, 0; μ̃ answer_N: i64.");
    // `arrayAt` is the runtime's `arrayGet`, its proof erased: nothing is
    // checked at run time but what the program checked itself
    let text = lowered("f : (xs : Array Int) -> Int\nf xs = case arrayIndex xs 1 of\n  Just ok -> arrayAt xs 1 ok\n  Nothing -> 0\n\nf #[1; 2]\n");
    has(&text, "prim arrayGet(xs_N, 1;");
    assert!(!text.contains("arrayAt"), "{text}");
}

#[test]
fn listing_a_directory_is_the_runtimes_read_dir() {
    let text = lowered(
        "first : (r : [0..1] Result String (Array String)) -> String
first (Ok names) = arrayGetOr \"none\" names 0
first (Err e) = e

main : () -> () ! {Fs, Console}
main () = putStrLn (first (listDir \".\"))
",
    );
    has(&text, "Fs.readDir");
}

/// The programs of type families, and of types a program has at run time
/// and not, and those a tutorial of dependent types has: each lowers, or is refused for what `-- refused` says it does.
/// What those that lower do is held to the reference interpreter in
/// `idyll-eval/`: on Glade by `tests/spec.rs`, on the back end's reference
/// machines by `tests/machines.rs`, and on Glade and Silo by the Cut corpus.
#[test]
fn a_program_of_type_families_is_lowered_or_refused() {
    let mut wrong = Vec::new();
    let (mut lowers, mut refused) = (0, 0);
    let both = format!("{}\n%%%\n{}", include_str!("corpus/families.txt"), include_str!("corpus/idioms.txt"));
    for src in both.replace("\r\n", "\n").split("\n%%%\n") {
        match (src.starts_with("-- refused"), cut(src)) {
            (false, Ok(_)) => lowers += 1,
            (true, Err(why)) if why.iter().all(|w| w.ends_with("this is not lowered yet") && w.contains("type ")) => refused += 1,
            (_, other) => wrong.push(format!("{}: {:?}", src.lines().next().unwrap_or(""), other.err())),
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(lowers > 380 && refused > 15, "{lowers} lowered, {refused} refused");
}

/// Where how a value is held is not told, the program is refused, and never
/// lowered on a guess: what says so names the type and the function, and
/// what to write instead where there is something.
#[test]
fn what_is_refused_says_the_type_the_function_and_what_to_write() {
    let of = "Of : (b : Bool) -> Type\nOf True = Int\nOf False = String\n\
              data Is : Bool -> Type where\n  Y : Is True\n  N : Is False\nuse Is.*\n\
              make : {b : Bool} -> Is b -> Of b\nmake Y = 41\nmake N = \"no\"\n";
    let refused = |body: &str| cut(&format!("{of}{body}")).err().unwrap_or_default().join("\n");
    let erased = "a value of type Of b is used where what that type computes to, and so how the value is represented, is not known, \
                  `b` being erased (`{b : [] Bool} ->` has it there when the program runs, and leaves what calls this as it is; so does `(b : Bool) ->`, where it is written out already)";
    // given straight to a function; performed; a function of one, given
    let why = refused("l : {b : Bool} -> Is b -> (f : Of b -> Int) -> Int\nl i f = f (make i)\nl Y (\\n -> n + 1)");
    assert!(why.contains("/l, ") && why.contains(erased), "{why}");
    let why = refused("effect C (s : Type) where\n  pt : s -> Int\nw : {b : Bool} -> Is b -> Int ! C (Of b)\nw i = pt (make i)\n\
                       handle w Y with\n  return r -> r\n  pt x k -> k x");
    assert!(why.contains("/w, ") && why.contains(erased), "{why}");
    let why = refused("g : {f : Bool -> Type} -> (h : {b : Bool} -> Is b -> f b) -> f True\ng h = h Y\ng {Of} make");
    assert!(why.contains("`b` being erased in what `g` is given for its `h` (`{b : [] Bool} ->` in the type of that `h` has it there"), "{why}");
    // one that a constructor does not keep, which taking it does not give
    let why = refused("data Some where\n  Mk : {b : Bool} -> Is b -> Some\nuse Some.*\n\
                       f : Some -> Int\nf (Mk i) = let x = make i in 4\nf (Mk Y)");
    assert!(
        why.contains("`b` being erased by `Mk` (give `Mk` one that is there when the program runs, `(b : Bool) ->` after its implicit ones)"),
        "{why}"
    );
    // and with it as they say, they lower
    for body in [
        "l : (b : Bool) -> Is b -> (f : Of b -> Int) -> Int\nl b i f = f (make i)\nl True Y (\\n -> n + 1)",
        "effect C (s : Type) where\n  pt : s -> Int\nw : (b : Bool) -> Is b -> Int ! C (Of b)\nw b i = pt (make i)\n\
         handle w True Y with\n  return r -> r\n  pt x k -> k x",
        "make' : (b : Bool) -> Is b -> Of b\nmake' b i = make i\n\
         g : {f : Bool -> Type} -> (h : (b : Bool) -> Is b -> f b) -> f True\ng h = h True Y\ng {Of} make'",
    ] {
        assert_eq!(refused(body), "");
    }
    // inside another value
    let why = refused("m : {f : Bool -> Type} -> (b : Bool) -> f b -> Maybe (f b)\nm b x = Just x\nm {Of} True 3");
    assert!(why.contains("m is given the type Of, which computes") && why.contains("takes a type, `{a : Type} ->`, in place of the family"), "{why}");
    let sigma = "data Sigma : (a : Type) -> (a -> Type) -> Type where\n  Sigma : {a : Type} -> {b : a -> Type} -> (x : a) -> b x -> Sigma a b\n\
                 F : Bool -> Bool -> Type\nF True b = Int\nF False b = Of b\n\
                 mk : (a : Bool) -> (b : Bool) -> F a b\nmk True b = 4\nmk False True = 3\nmk False False = \"no\"\n\
                 g : (a : Bool) -> Sigma Bool (F a)\n";
    let last = "case g True of Sigma.Sigma b x -> x";
    let why = refused(&format!("{sigma}g a = Sigma.Sigma True (mk a True)\n{last}"));
    assert!(why.contains("holds the type F a, which computes") && why.contains("made in each alternative of a `case` on `a`"), "{why}");
    // and as those say
    for body in [
        "g : {f : Bool -> Type} -> (h : {b : [] Bool} -> Is b -> f b) -> f True\ng h = h Y\ng {Of} make",
        "m : {a : Type} -> a -> Maybe a\nm x = Just x\nm {Of True} 3",
        "m : (b : Bool) -> Of b -> Maybe (Of b)\nm b x = Just x\nm True 3",
        &format!("{sigma}g a = case a of {{ True -> Sigma.Sigma True (mk a True); False -> Sigma.Sigma True (mk a True) }}\n{last}"),
    ] {
        assert_eq!(refused(body), "");
    }
}

/// A program whose answer is how long a list literal of `n` strings is.
fn listing(n: usize) -> String {
    let items: Vec<String> = (0..n).map(|i| format!("\"word{i}\"")).collect();
    format!(
        "words : List String\nwords = #[{}]\n\ncount : List String -> Int\ncount Nil = 0\ncount (_ :: rest) = 1 + count rest\n\ncount words\n",
        items.join(", ")
    )
}

#[test]
fn a_long_list_literal_is_lowered_in_time_and_text_that_grow_as_it_does() {
    // Each element of a literal is a `cons` given the rest of it, so what
    // it lowers to nests as deep as it is long. The checker once evaluated
    // the rest at each element, the lowering copied what came after it, the
    // checker of Cut its scope, and the printer indented each a level more:
    // a few thousand strings took gigabytes. Ten times the elements is now
    // about ten times the text and the time, and not a hundred.
    let timed = |n: usize| {
        let src = listing(n);
        let start = std::time::Instant::now();
        // (on a stack as deep as the nest, as the driver's is)
        let text = std::thread::scope(|s| {
            let run = std::thread::Builder::new().stack_size(1 << 30).spawn_scoped(s, || cut(&src)).expect("a thread");
            run.join().unwrap_or_else(|why| std::panic::resume_unwind(why))
        });
        let text = text.unwrap_or_else(|e| panic!("{e:#?}"));
        (start.elapsed(), text)
    };
    let (short, short_text) = timed(2_000);
    let (again, _) = timed(2_000);
    let (long, long_text) = timed(20_000);
    has(&long_text, "(\"word19999\", ");
    has(&long_text, "(\"word0\", ");
    assert!(long_text.len() < 15 * short_text.len(), "{} bytes, and {} for a tenth as many", long_text.len(), short_text.len());
    let short = short.min(again).max(std::time::Duration::from_millis(100));
    assert!(long < 30 * short, "{long:?}, and {short:?} for a tenth as many");
}

/// A program of `n` groups of top-level definitions, each a data type, a
/// record and four functions, the last of them calling the group before's:
/// its answer is what the last gives.
fn definitions(n: usize) -> String {
    let mut src = String::new();
    for i in 0..n {
        let before = if i == 0 { "0".to_string() } else { format!("f{} (n - 1)", i - 1) };
        src += &format!(
            "data T{i} = A{i} Int | B{i} Int Int | C{i}\n\n\
             record R{i} = {{ a{i} : Int, b{i} : Int }}\n\n\
             mk{i} : (n : Int) -> T{i}\n\
             mk{i} n = if n > 3 then T{i}.A{i} n else if n > 1 then T{i}.B{i} n (n + 1) else T{i}.C{i}\n\n\
             score{i} : (t : T{i}) -> Int\n\
             score{i} (T{i}.A{i} k) = k * 2\n\
             score{i} (T{i}.B{i} a b) = a + b\n\
             score{i} T{i}.C{i} = {i}\n\n\
             rec{i} : (n : Int) -> R{i}\n\
             rec{i} n = R{i} {{ a{i} = n, b{i} = n * 2 }}\n\n\
             f{i} : (n : Int) -> Int\n\
             f{i} n =\n  let t = mk{i} n in\n  let r = rec{i} n in\n  if n < 0 then r.b{i} else score{i} t + r.a{i} + {before}\n\n"
        );
    }
    src + &format!("f{} 20\n", n - 1)
}

#[test]
fn many_top_level_definitions_are_lowered_in_time_and_text_that_grow_as_they_do() {
    // Lowering keeps the scope at each level the top-level definitions
    // reach, and each kept a copy of every one before it, as each scope
    // entered while checking or lowering a definition copied them all: a
    // program of thousands took gigabytes, and time, in the square of how
    // many it had. Ten times the definitions is now about ten times the text
    // and the time, and not a hundred.
    let timed = |n: usize| {
        let src = definitions(n);
        let start = std::time::Instant::now();
        let text = cut(&src).unwrap_or_else(|e| panic!("{e:#?}"));
        (start.elapsed(), text)
    };
    let (short, short_text) = timed(40);
    let (again, _) = timed(40);
    let (long, long_text) = timed(400);
    has(&long_text, "def idyll:Main/f399 ");
    assert!(long_text.len() < 15 * short_text.len(), "{} bytes, and {} for a tenth as many", long_text.len(), short_text.len());
    // (it was 36 times; it is 8)
    let short = short.min(again).max(std::time::Duration::from_millis(100));
    assert!(long < 20 * short, "{long:?}, and {short:?} for a tenth as many");
}

#[test]
fn every_program_in_the_corpora_lowers() {
    // or says why not, which is only ever something not lowered yet
    let corpora = [include_str!("corpus/handwritten.txt"), include_str!("corpus/tutorial.txt")];
    let (mut lowered_ok, mut unexpected) = (0, Vec::new());
    for corpus in corpora {
        for src in corpus.replace("\r\n", "\n").split("\n%%%\n") {
            let out = pipeline::compile(src, &Options { debug: false, style: OutputStyle::PLAIN, live: false });
            if out.has_errors() || out.checked.as_ref().and_then(|c| c.program.as_ref()).is_none() {
                continue;
            }
            let mut checked = out.checked.expect("checked");
            match idyllic_cut::lower::lower(&mut checked, "Main") {
                Ok(_) => lowered_ok += 1,
                Err(errors) => {
                    for e in errors {
                        if !e.contains("not lowered yet") && !e.contains("has no runtime operation") {
                            unexpected.push(format!("{e}\nin:\n{src}"));
                        }
                    }
                }
            }
        }
    }
    assert!(lowered_ok > 40, "only {lowered_ok} programs lowered");
    assert!(unexpected.is_empty(), "{}", unexpected.join("\n\n"));
}

#[test]
fn an_answer_is_written_out_as_the_repl_writes_it() {
    // the runtimes print only strings, so a program's value is shown in
    // Cut, as the REPL shows it, and answered as a string
    let text = lowered("Just (1, True)\n");
    has(&text, "answer str");
    has(&text, "def idyll:Main/\"#show Maybe (Int, Bool)\" (x_N: ptr; k_N: ptr) ! {} =");
    has(&text, "prim concatStrings([\"Just\", \" \", s_N]; k_N)");
    // a tuple brings its own parentheses, and an integer is the prelude's
    // `showInt`
    has(&text, "prim concatStrings([\"(\", s_N, \")\"]; k_N)");
    has(&text, "def idyll:Prelude/showInt (");
    // a field with fields of its own is parenthesised
    let text = lowered("Just (1 :: Nil)\n");
    has(&text, "def idyll:Main/\"#atom List Int\"");
    // an array, a string and a box
    let text = lowered("#[\"a\"; \"b\"]\n");
    has(&text, "def idyll:Main/\"#show Array String\"");
    has(&text, "prim concatStrings([\"\\\"\", e_N, \"\\\"\"]");
    // a string is escaped as the REPL escapes it, `\t` for a tab, byte by
    // byte, with the runtime's string primitives
    let text = lowered("\"a\\tb\"\n");
    has(&text, "def idyll:Main/\"#escape\" (s_N: str; k_N: ptr) ! {} =");
    has(&text, "prim stringByteAt(s_N, i_N;");
    has(&text, "<\"\\\\t\" | k_N>");
    // a function has nothing to show
    has(&lowered("\\(x : Int) -> x\n"), "answer none");
    // and a run of `main` answers nothing
    has(&lowered("main : () -> () ! Console\nmain () = putStrLn \"hi\"\n"), "answer none");
}

#[test]
fn an_effect_variable_is_declared_on_its_def() {
    let text = lowered("twice : (f : [] (Int -> Int ! e)) -> Int -> Int ! e\ntwice f x = f (f x)\n\ntwice (\\(n : Int) -> n + 1) 0\n");
    has(&text, "def idyll:Main/twice <e_N: Effect> (f_N: ptr, x_N: i64; k_N: ptr) ! {| e_N} =");
    // one that may stand for an effect resumed more than once
    let text = lowered("again : {e : Effect []} -> (f : [2] (() -> Int ! e)) -> Int ! e\nagain f = f () + f ()\n\nagain (\\(u : ()) -> 1)\n");
    has(&text, "def idyll:Main/again <e_N: ManyEffect> (f_N: ptr; k_N: ptr) ! {| e_N} =");
    // and a recursive function inside it, lifted to a def of its own, has
    // it too: it performs through it as the one it was in does
    let text = lowered(
        "sumTo : {e : Effect []} -> Int -> (f : [] (() -> Int ! e)) -> Int ! {Div | e}\n\
         sumTo n f =\n  let go : Int -> Int -> Int ! {Div | e}\n      go i acc = if i == 0 then acc else go (i - 1) (acc + f ())\n  in go n 0\n\n\
         sumTo 3 (\\(u : ()) -> 1)\n",
    );
    has(&text, "def idyll:Main/sumTo.go <e_N: ManyEffect> (");
}

#[test]
fn a_def_and_a_closure_say_what_they_may_perform() {
    let choose = "effect Choose where\n  @many flip : () -> Bool\n\n";
    let text = lowered(&format!(
        "{choose}twice : (() -> Int ! Choose) -> Int ! Choose\ntwice f = f () + f ()\n\n\
         count : (() -> Int ! Choose) -> Int\ncount g = handle g () with\n  flip _ k -> k True + k False\n\n\
         count (\\(u : ()) -> twice (\\(v : ()) -> if flip () then 1 else 2))\n"
    ));
    // what a closure it is given performs, though it performs nothing itself
    has(&text, "def idyll:Main/twice (f_N: ptr; k_N: ptr) ! {idyll:Main/Choose} =");
    // not what it handles
    has(&text, "def idyll:Main/count (g_N: ptr; k_N: ptr) ! {} =");
    // and a closure says what calling it does
    has(&text, "apply(v_N: unit; k_N: ptr) ! {idyll:Main/Choose} =>");
    // a lifted definition names the variables it has from the one it was in
    let text = lowered(
        "sumTo : {e : Effect []} -> Int -> (f : [] (() -> Int ! e)) -> Int ! {Div | e}\n\
         sumTo n f =\n  let go : Int -> Int -> Int ! {Div | e}\n      go i acc = if i == 0 then acc else go (i - 1) (acc + f ())\n  in go n 0\n\n\
         sumTo 3 (\\(u : ()) -> 1)\n",
    );
    has(&text, "def idyll:Main/sumTo <e_N: ManyEffect> (n_N: i64, f_N: ptr; k_N: ptr) ! {| e_N} =");
    has(&text, "(f_N: ptr, i_N: i64, acc_N: i64; k_N: ptr) ! {| e_N} =");
}

#[test]
fn a_hole_is_lowered_as_what_it_was_solved_with() {
    // the types given as `_` are solved, and nothing at run time
    let src = "let ap : (a : Type) -> (b : a -> Type) -> (f : (x : a) -> b x) -> (y : a) -> b y = \\a b f y -> f y in ap _ _ (\\(n : Int) -> n) 3";
    assert!(cut(src).is_ok(), "{:?}", cut(src));
}

#[test]
fn a_package_with_a_version_is_named_with_it() {
    // `idyll:Util@0.1.0/double`: the symbols a back end links by say which
    // version of a package they are from
    let mut source = pipeline::PackageSource::single("Util", "src/Lib.idl", "double : Int -> Int\ndouble n = n * 2\n\ndouble 21\n");
    source.version = Some("0.1.0".into());
    let out = pipeline::check_package_with(&source, pipeline::Deps::default(), &Options { debug: false, style: OutputStyle::PLAIN, live: false }, true);
    assert!(!out.has_errors(), "{:#?}", out.diagnostics);
    let mut checked = out.checked.expect("checked");
    idyllic_typecheck::packages::link(&mut checked, &[&*idyllic::stdlib::compiled()]);
    let text = idyllic_cut::lower::lower(&mut checked, "Util@0.1.0").expect("lowers").to_string();
    has(&text, "def idyll:Util@0.1.0/double (");
    // Std has none
    has(&text, "idyll:Prelude/showInt");
}

#[test]
fn the_same_program_is_always_the_same_cut() {
    // recursive definitions came out in a hash map's order, which changes
    // from one run to the next; a build is known by what it is made of
    let src = "use Std.Collections.List (append, reverse, length, sum, map)\n\n\
               sum (map (\\(x : Int) -> x + 1) (reverse (append (1 :: 2 :: Nil) (3 :: Nil)))) + length (4 :: Nil)\n";
    let first = cut(src).expect("lowered");
    for _ in 0..8 {
        assert_eq!(cut(src).expect("lowered"), first);
    }
}

#[test]
fn a_native_with_no_primitive_is_a_def_of_the_programs_own() {
    // generic in the element, as a Cut function is: a descriptor for it
    let text = lowered("arrayToList #[1; 2]\n");
    has(&text, "def idyll:Main/\"#arrayToList\" <'a_N = d_N> (d_N: desc, xs_N: ptr; k_N: ptr) ! {} =");
    has(&text, "idyll:Main/\"#arrayToList\"(desc(i64), v_N;");
    has(&text, "prim arrayGet(xs_N, i_N; μ̃ e_N: 'a_N.");
    // a list that is not written out is counted, then written into a
    // mutable array of its length, made full of its first element, and
    // frozen: not pushed element by element onto a persistent array, which
    // a push copies
    let text = lowered("f : List Int -> Array Int\nf xs = arrayFromList xs\n\nf (1 :: Nil)\n");
    has(&text, "def idyll:Main/\"#arrayFromList\".count <'a_N = d_N> (d_N: desc, l_N: ptr, n_N: i64; k_N: ptr) ! {} =");
    has(&text, "idyll:Main/\"#arrayFromList\".count(d_N, t_N, 1; μ̃ n_N: i64.\n        prim stNewArray(n_N, h_N; μ̃ m_N: ptr.");
    has(&text, "idyll:Prelude/List.Nil =>\n      prim stFreeze(m_N; k_N);");
    has(&text, "prim stSetArray(m_N, i_N, h_N; μ̃ u_N: unit.");
    assert!(!text.contains("prim arrayPush("), "{text}");
    // a mutable array is the runtime's mutable one, written in place -- not
    // a persistent array, which a write copies -- and given back by a write
    let text = lowered("Std.Collections.Mut.Array.freeze (Std.Collections.Mut.Array.write (Std.Collections.Mut.Array.new 2 0) 1 5)\n");
    has(&text, "prim stNewArray(n_N, x_N; k_N)");
    has(&text, "prim stSetArray(m_N, i_N, x_N; μ̃ u_N: unit.\n    <m_N | k_N>)");
    has(&text, "prim stFreeze(m_N; k_N)");
    assert!(!text.contains("prim arraySet("), "{text}");
}

#[test]
fn a_method_of_a_known_instance_is_what_the_instance_gives() {
    // `plus2 n n` at `Int` is the instance's field, the primitive: no
    // record is looked into, and no method called
    let text = lowered(
        "trait Plus (a : Type) where\n  plus2 : a -> a -> a\n\ninstance Plus Int where\n  plus2 = intAdd\n\n\
         twice : Int -> Int\ntwice n = plus2 n n\n\ntwice 21\n",
    );
    has(&text, "def idyll:Main/twice (n_N: i64; k_N: ptr) ! {} =\n  prim add(n_N, n_N; k_N)");
    // where the instance is not known, the method is called with the record
    let text = lowered(
        "trait Plus (a : Type) where\n  plus2 : a -> a -> a\n\ninstance Plus Int where\n  plus2 = intAdd\n\n\
         twice : {a : Type} -> Plus a => Bool -> a -> a\ntwice b n = if b then plus2 n n else n\n\ntwice True 21\n",
    );
    has(&text, "idyll:Main/plus2(");
}

/// `Vec` with its index, and a function whose implicit argument is solved.
const INDEXED: &str = "data Nat = Z | S Nat\n\nuse Nat.*\n\n\
                       data Vec : Nat -> Type -> Type where\n  VNil : Vec Z a\n  VCons : a -> Vec n a -> Vec (S n) a\n\nuse Vec.*\n\n";

#[test]
fn a_solved_implicit_argument_is_what_it_was_solved_with_not_a_closure() {
    // the recursive call's `n` is a metavariable's solution, a function of
    // the context, applied to it: given the variable it comes to
    let src = format!(
        "{INDEXED}toList : {{n : [] Nat}} -> {{a : Type}} -> Vec n a -> List a\n\
         toList {{Z}} _ = (Nil : List a)\ntoList {{S _}} (VCons x xs) = x :: toList xs\n\n\
         toList (VCons 1 (VCons 2 VNil))\n"
    );
    let text = lowered(&src);
    has(&text, "idyll:Main/toList(x_N, d_a_N, xs_N;");
    assert!(!text.contains("cocase"), "{text}");
}

#[test]
fn what_only_a_solution_calls_is_kept() {
    // `twice m` is in an erased argument, and in what `n` was solved with
    let src = format!(
        "{INDEXED}data Proxy : Nat -> Type where\n  P : (n : [0] Nat) -> Proxy n\n\n\
         twice : Nat -> Nat\ntwice Z = Z\ntwice (S n) = S (S (twice n))\n\n\
         pick : {{n : [] Nat}} -> Proxy n -> Nat\npick {{n}} _ = n\n\n\
         f : Nat -> Nat\nf m = pick (Proxy.P (twice m))\n\nf (S Z)\n"
    );
    has(&lowered(&src), "def idyll:Main/twice");
}

#[test]
fn an_instance_a_type_names_is_passed_by_its_name() {
    // `size`'s `Hash Int` is what `s`'s type says it is, `instance Hash
    // Int`: the instance itself is passed, not a copy of what it unfolds to
    let src = "use Std.Collections.HashMap (HashMap)\nuse Std.Collections.HashMap as HashMap\n\n\
               s : HashMap Int Int\ns = HashMap.insert 1 2 HashMap.empty\n\nHashMap.size s\n";
    let text = lowered(src);
    let entry = &text[text.find("def idyll:Main/\"#entry\"").expect("the entry")..];
    assert!(!entry.contains("Hash.Hash.Hash("), "the instance rebuilt in the entry:\n{entry}");
}

#[test]
fn a_lambda_read_back_from_a_value_takes_what_its_parameter_does() {
    // the program's own instance, unfolded where `m`'s type names it: its
    // method `\x -> 7`, which says no type of its own, takes an `i64` as
    // `hash` does, not `any`
    let src = "use Std.Collections.HashMap (HashMapBy)\nuse Std.Collections.HashMap as HashMap\nuse Std.Hash (Hash)\n\n\
               instance same : Hash Int where\n  hash x = 7\n\n\
               m : HashMapBy Int same Int\nm = HashMap.insert @{same} 1 2 (HashMap.empty @{same})\n\nHashMap.lookup 1 m\n";
    let text = lowered(src);
    assert!(!text.contains(": any"), "a parameter of no known representation:\n{text}");
}

#[test]
fn a_cell_is_the_runtimes_own() {
    // `newRef`, `getRef` and `setRef` are the runtime's primitives, no
    // operations performed; what a cell holds is bound at its
    // representation, which the primitive does not say
    let text = lowered("bump : (r : Ref Int) -> Int ! Mut\nbump r = let u = setRef r (getRef r + 1) in getRef r\n\nbump (newRef 41)\n");
    assert!(text.contains("prim newRef(41;"), "{text}");
    assert!(text.contains("prim setRef(r_"), "{text}");
    assert!(text.contains("prim getRef(r_"), "{text}");
    assert!(text.contains(": i64."), "{text}");
    assert!(!text.contains("perform"), "{text}");
}

#[test]
fn a_value_at_an_operations_any_is_boxed() {
    // an operation generic in its effect's parameter takes and gives `any`,
    // which holds a word in a box: what is performed with goes in one, what a clause
    // is given comes out of one, and so do what it resumes with and what
    // the perform is given back (`docs/CUT.md`, open question 2)
    let src = "effect Cell (s : Type) where\n  get : () -> s\n  put : (x : [] s) -> ()\n\n\
               bump : () -> Int ! Cell Int\nbump u = let v = put (get () + 1) in get ()\n\n\
               run : (s : [] Int) -> Int\nrun = handle bump () with\n  return x -> \\(s : [] Int) -> x\n  get _ k -> \\(s : [] Int) -> k s s\n  put s2 k -> \\(s : [] Int) -> k () s2\n\n\
               run 41\n";
    let text = lowered(src);
    has(&text, "data idyll:Prelude/\"#Box\" <'a0> { Box('a0) }");
    has(&text, "effect idyll:Main/Cell { get(unit) -> any; put(any) -> unit }");
    has(&text, "perform idyll:Main/Cell.put(idyll:Prelude/\"#Box\".Box(");
    has(&text, "idyll:Prelude/\"#Box\".Box(v_N: i64) =>");
    has(&text, "apply(idyll:Prelude/\"#Box\".Box(s_N)");
}

const SIGMA: &str = "data Nat = Z | S Nat\n\nuse Nat.*\n\n\
                     data Sigma : (a : Type) -> (a -> Type) -> Type where\n  Sigma : {a : Type} -> {b : a -> Type} -> (x : a) -> b x -> Sigma a b\n\nuse Sigma.*\n\n";

#[test]
fn a_type_family_is_a_descriptor() {
    // a dependent pair's second field has the type its first says: what `b
    // x` is for every `x`, which a variable of the data type's stands for,
    // as one does for `a`; and a function generic in `b` is told it
    let src = format!("{SIGMA}second : Sigma Nat (\\k -> Int) -> Int\nsecond (Sigma k n) = n\n\nsecond (Sigma Z 5)\n");
    let text = lowered(&src);
    has(&text, "data idyll:Main/Sigma <'a0, 'a1> { Sigma('a0, 'a1) }");
    has(&text, "idyll:Main/Sigma.Sigma(v_N, 5)");
    assert!(!text.contains("#Box"), "{text}");
    let pack = "pack : {a : Type} -> {b : a -> Type} -> (x : a) -> b x -> Sigma a b\npack x y = Sigma x y\n\n";
    let text = lowered(&format!("{SIGMA}{pack}(pack Z 7 : Sigma Nat (\\k -> Int))\n"));
    has(&text, "def idyll:Main/pack <'a_N = d_a_N, 'b_N = d_b_N> (d_a_N: desc, d_b_N: desc, x_N: 'a_N, y_N: 'b_N; k_N: ptr)");
    has(&text, "idyll:Main/pack(desc(ptr), desc(i64), v_N, 7;");
}

#[test]
fn a_family_of_types_is_told_by_which_it_is_as() {
    // `f a`, with `f : Type -> Type`, is represented as what `f` makes is
    // whatever it is given (`List`), or as what it is given (`\a -> a`)
    let src = "twice : {f : Type -> Type} -> {a : Type} -> (x : [] f a) -> (f a, f a)\ntwice x = (x, x)\n\n";
    let text = lowered(&format!("{src}(twice {{\\a -> a}} {{Int}} 3, twice {{List}} {{Int}} Nil)\n"));
    has(&text, "def idyll:Main/twice <'a_N = d_a_N, 'of_N = d_of_N> (d_f_N: desc, which_N: i64, d_a_N: desc, d_of_N: desc, x_N: 'of_N; k_N: ptr)");
    has(&text, "idyll:Main/twice(desc(ptr), 0, desc(i64), desc(i64), 3;");
    has(&text, "idyll:Main/twice(desc(ptr), -1, desc(i64), desc(ptr),");
}

#[test]
fn what_is_under_a_type_a_constructor_holds_is_a_def_of_its_own() {
    // the type is matched as its descriptor, and only a `def` binds a
    // representation variable: there the `x`, held as `any`, is taken out
    let src = "data Some : Type 1 where\n  MkSome : (a : Type) -> (x : a) -> (f : a -> Int) -> Some\n\nuse Some.*\n\n\
               ask : Some -> Int\nask (MkSome a x f) = f x\n\nask (MkSome Int 3 (\\n -> n + 1))\n";
    let text = lowered(src);
    has(&text, "data idyll:Main/Some { MkSome(desc, any, ptr) }");
    has(&text, "idyll:Main/Some.MkSome(desc(i64), idyll:Prelude/\"#Box\".Box(3),");
    has(&text, "def idyll:Main/ask.\"#generic1\" <'a_N = d_a_N> (d_a_N: desc, x_N: any, f_N: ptr; k_N: ptr)");
    has(&text, "prim eq(d_a_N, desc(ptr);");
}

#[test]
fn a_partial_application_takes_what_comes_after_a_type_at_that_type() {
    // what is still to come after `b` is a closure generic in it
    let src = "two : (a : Type) -> (x : a) -> (b : Type) -> (y : b) -> a\ntwo a x b y = x\n\n\
               app : (k : (b : Type) -> b -> Int) -> Int\napp k = k Int 1\n\napp (two Int 20)\n";
    let text = lowered(src);
    has(&text, "def idyll:Main/\"#generic1\" <'b_N = d_b_N> (d_b_N: desc; k_N: ptr)");
    has(&text, "idyll:Main/two(desc(i64), 20, d_b_N, y_N; k_N)");
}

#[test]
fn an_operation_is_told_the_types_of_its_own() {
    // `a` is the operation's own, so whoever performs it says how what it
    // is given is represented, and its clause is a `def` generic in it
    let src = "effect Emit where\n  collect : {a : Type} -> a -> List a\n\n\
               go : Unit -> List Int ! Emit\ngo u = collect 3\n\n\
               handle go () with\n  return r -> r\n  collect x k -> k (x :: x :: Nil)\n";
    let text = lowered(src);
    has(&text, "effect idyll:Main/Emit { collect(desc, any) -> ptr }");
    has(&text, "perform idyll:Main/Emit.collect(desc(i64), idyll:Prelude/\"#Box\".Box(3);");
    has(&text, "def idyll:Main/\"#generic1\" <'a_N = d_a_N> (d_a_N: desc, x_N: any; k_N: ptr)");
    // and it goes on in the clause itself, after that. In the `def`, what
    // the clause was begun with is waiting for it to end, and a program that
    // performs in a loop keeps every one there has been
    has(&text, "idyll:Main/\"#generic1\"(a_N, x_N; μ̃ v_N: ptr.");
    has(&text, "<r_N | resume(v_N; k_N)>)");
    // what is only handed back is as it came, and there is nothing to tell
    let src = "effect Pass where\n  pass : {a : Type} -> a -> a\n\n\
               go : Int -> Int -> Int ! Pass\ngo n acc = if n <= 0 then acc else go (n - 1) (pass n)\n\n\
               handle go 9 0 with\n  return r -> r\n  pass x k -> k x\n";
    let text = lowered(src);
    assert!(!text.contains("#generic"), "{text}");
    has(&text, "<r_N | resume(x_N; k_N)>");
}

/// Millions of performings of an operation generic in what it is given, each
/// handled and gone on from, take the memory of one, whatever the clause does
/// with that first. Where what resumes is a `def` generic in the type, every
/// one waits there for those after it, a gigabyte of them. (Linux says how
/// much a process ever had.)
#[cfg(target_os = "linux")]
#[test]
fn a_loop_of_a_generic_operation_takes_no_more_the_longer_it_is() {
    let clauses = [
        "rd c d k -> k d",
        "rd c d k -> case c of { Nil -> k d; x :: r -> k x }",
        "rd c d k -> let y = d in k y",
        "rd c d k -> case (d, 1) of { (a, b) -> k a }",
        "rd c d k -> let j = k in j d",
        "rd c d k -> (let { f : Int -> Int; f i = if i <= 0 then (case d :: c of { Nil -> 0; q :: qs -> 1 }) else f (i - 1) } in if f 2 == 1 then k d else k d)",
    ];
    for clause in clauses {
        let text = cut(&format!(
            "effect E where\n  rd : {{a : Type}} -> List a -> a -> a\n\n\
             p : Int -> Int -> Int ! E\np n acc = if n <= 0 then acc else p (n - 1) (rd Nil n)\n\n\
             handle p 3000000 0 with\n  return r -> r\n  {clause}\n"
        ))
        .expect("lowers");
        let dir = std::env::temp_dir().join(format!("idyllic-memory-{}", std::process::id()));
        let exe = idyllic::runtime::build(&text, idyllic::runtime::Runtime::Silo, &dir, "loop").expect("native code");
        let mut running = std::process::Command::new(exe).stdout(std::process::Stdio::piped()).spawn().expect("it runs");
        let status = format!("/proc/{}/status", running.id());
        let mut most = 0;
        while running.try_wait().expect("it runs").is_none() {
            let said = std::fs::read_to_string(&status).unwrap_or_default();
            // (a process just started may still be seen with the memory of the
            // one that started it, this test's, which is under that one's
            // name: Linux tells the parent to go on before the child has let
            // go of what the two share)
            if !said.starts_with("Name:\tloop\n") {
                continue;
            }
            let kb = said.lines().find_map(|l| l.strip_prefix("VmHWM:")?.trim().strip_suffix(" kB")?.parse::<usize>().ok());
            most = most.max(kb.unwrap_or(0));
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let out = running.wait_with_output().expect("it runs");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "1", "{clause}");
        assert!(most > 0 && most < 100_000, "{clause}: {most} kB");
    }
}

/// A type that a constructor takes and its own type does not tell is held in its
/// value, as its descriptor: nothing else could say how what is of it is. One
/// the type does tell is not, and a list's or a pair's value is as small as it
/// was.
#[test]
fn a_type_a_constructors_own_does_not_tell_is_held() {
    let shown = "data Sh : Type 1 where\n  Sh : {a : Type} -> a -> (a -> String) -> Sh\n\nsh : Sh -> String\nsh (Sh.Sh x f) = f x\n\n";
    let text = lowered(&format!("{shown}sh (Sh.Sh 3 (\\n -> \"n\"))\n"));
    has(&text, "data idyll:Main/Sh { Sh(desc, any, ptr) }");
    has(&text, "idyll:Main/Sh.Sh(desc(i64), idyll:Prelude/\"#Box\".Box(3), cocase");
    // of a family that takes types, two things are
    let text = lowered("data Cn : Type 1 where\n  Cn : {f : Type -> Type} -> f Int -> Cn\n\nn : Cn -> Int\nn (Cn.Cn x) = 4\n\nn (Cn.Cn {List} Nil)\n");
    has(&text, "data idyll:Main/Cn { Cn(desc, i64, any) }");
    // and where the type says some of them, the others
    let ex = "data Ex : Type -> Type 1 where\n  Va : {a : Type} -> a -> Ex a\n  Fst : {a b : Type} -> Ex (a, b) -> Ex a\n  Pr : {a b : Type} -> Ex a -> Ex b -> Ex (a, b)\n\n\
              size : {a : Type} -> Ex a -> Int\nsize (Ex.Va x) = 1\nsize (Ex.Fst p) = size p\nsize (Ex.Pr x y) = size x + size y\n\n";
    let text = lowered(&format!("{ex}size (Ex.Fst (Ex.Pr (Ex.Va 1) (Ex.Va \"s\")))\n"));
    has(&text, "data idyll:Main/Ex <'a0> { Va('a0); Fst(desc, ptr); Pr(desc, desc, ptr, ptr) }");
    let plain = "data Tr a = Lf | Nd (Tr a) a (Tr a)\n\ndata Bx : Type -> Type where\n  Bx : {a : Type} -> a -> Bx a\n\nget : Bx Int -> Int\nget (Bx.Bx n) = n\n\n";
    let text = lowered(&format!("{plain}(get (Bx.Bx 3), Tr.Nd Tr.Lf 2.5 Tr.Lf, Just 3, 4 :: Nil)\n"));
    has(&text, "data idyll:Main/Tr <'a0> { Lf; Nd(ptr, 'a0, ptr) }");
    has(&text, "data idyll:Main/Bx <'a0> { Bx('a0) }");
    has(&text, "{ Nothing; Just('a0) }");
    has(&text, "{ Nil; \"::\"('a0, ptr) }");
}

/// A function with many values each of a type of its own to be worked out: what
/// is made a `def` inside another is named as part of what that is of, and is
/// not a name longer for each it is in.
#[test]
fn many_types_worked_out_are_not_named_by_how_deep_they_are() {
    let lets: String = (0..60).map(|i| format!("  let y{i} = idf (tp (n == {i}) {i}) in\n")).collect();
    let src = format!(
        "Of : Bool -> Type\nOf True = Int\nOf False = String\n\nidf : {{a : Type}} -> a -> a\nidf x = x\n\n\
         tp : (b : Bool) -> Int -> Of b\ntp True n = n\ntp False n = \"s\"\n\nf : (n : [] Int) -> Int\nf n =\n{lets}  n\n\nf 2\n"
    );
    let text = lowered(&src);
    has(&text, "def idyll:Main/f.\"#generic60\" ");
    assert!(!text.contains("\"#generic1\".\"#generic"), "{text}");
}

/// A type argument nobody wrote is worked out after the arguments before it:
/// working one out runs the program's own code, and the first argument may
/// stop the program, or perform.
#[test]
fn what_is_written_first_is_worked_out_first() {
    let of = "Of : Bool -> Type\nOf True = Int\nOf False = String\n\
              pick : (b : Bool) -> Of b\npick True = 3\npick False = \"no\"\n\
              two : {a : Type} -> Int -> a -> Int\ntwo n x = n\n\
              effect Stop where\n  stop : Unit -> Int\n";
    let text = lowered(&format!("{of}f : Int -> Int ! Stop\nf n = two (stop ()) (pick (10 / n == 5))\n\nhandle f 0 with\n  return r -> r\n  stop u k -> 99\n"));
    let f = &text[text.find("def idyll:Main/f ").expect("f")..];
    let (stop, div) = (f.find("Stop.stop").expect("performed"), f.find("prim div").expect("divided"));
    assert!(stop < div, "{f}");
}

#[test]
fn a_value_of_a_type_that_computes_is_any_where_it_is_kept() {
    let of = "Of : (b : Bool) -> Type\nOf True = Int\nOf False = String\n\n";
    let get = "get : (b : Bool) -> Of b -> Int\nget True n = n + 1\nget False s = 0\n\n";
    // a parameter takes it in a box, and it comes out where `b` is `True`
    let text = lowered(&format!("{of}{get}get True 41\n"));
    has(&text, "def idyll:Main/get (b_N: bool, n_N: any; k_N: ptr)");
    has(&text, "idyll:Main/get(true, idyll:Prelude/\"#Box\".Box(41);");
    // what a function gives back is as it is: `pick True` is an `i64`
    let pick = "pick : (b : Bool) -> Of b\npick True = 3\npick False = \"no\"\n\n";
    let text = lowered(&format!("{of}{pick}(pick True + 1, pick False)\n"));
    assert!(!text.contains("#Box"), "{text}");
    // and one of a type not known where it is kept is told by what `b` is:
    // the family is a `def` of its own, from a `Bool` to a descriptor
    let text = lowered(&format!("{of}{get}{pick}f : (b : Bool) -> Int\nf b = let x = pick b in get b x\n\nf True\n"));
    has(&text, "def idyll:Main/Of.\"#rep\" (b_N: bool; k_N: ptr) ! {} =\n  prim if(b_N; μ̃ u_N: unit.\n    <desc(str) | k_N>, μ̃ u_N: unit.\n    <desc(i64) | k_N>)");
    has(&text, "idyll:Main/Of.\"#rep\"(b_N; j_N)");
    has(&text, "idyll:Main/f.\"#generic1\"(b_N, d_N; k_N)");
    has(&text, "def idyll:Main/f.\"#generic1\" <'of_N = d_of_N> (b_N: bool, d_of_N: desc; k_N: ptr)");
    // where `b` is nothing at run time, nothing tells it, and the program
    // says so; and so where a function generic in the family would take what
    // it makes inside something else
    let is = "data Is : Bool -> Type where\n  T : Is True\n  F : Is False\n\nuse Is.*\n\nmake : {b : Bool} -> Is b -> Of b\nmake T = 3\nmake F = \"no\"\n\n";
    let why = cut(&format!("{of}{is}f : {{b : Bool}} -> Is b -> Int\nf i = let x = make i in 4\n\nf T\n")).expect_err("not lowered");
    assert_eq!(
        why,
        ["in idyll:Main/f, a value of type Of b is used where what that type computes to, and so how the value is represented, is not known, \
          `b` being erased (`{b : [] Bool} ->` has it there when the program runs, and leaves what calls this as it is; so does `(b : Bool) ->`, where it is written out already): this is not lowered yet"],
    );
    // a type whose every case is a pointer is one
    let text = lowered("F : Bool -> Type\nF True = List Int\nF False = String\n\nf : (b : Bool) -> (F b) -> F b\nf b x = let y = x in y\n\nf False \"s\"\n");
    assert!(!text.contains("#Box"), "{text}");
}

#[test]
fn a_closure_generic_in_a_type_is_a_def_of_its_own() {
    // a method binds no representation variable, so what comes after the
    // type is a `def` that binds one: `x` is at `'a`, as its caller's `Int`
    // makes `i64`, and not at `any`, which no word may be given to
    let text = lowered("((\\a x -> x) : (a : [0] Type) -> a -> a) Int 3\n");
    has(&text, "def idyll:Main/\"#generic1\" <'a_N = d_a_N> (d_a_N: desc; k_N: ptr) ! {} =");
    has(&text, "apply(x_N: 'a_N; k_N: ptr) ! {} =>");
    has(&text, "idyll:Main/\"#generic1\"(d_a_N; k_N)");
    has(&text, "apply(desc(i64);");
    // and it is told what a type of any grade is, not given `unit` for it
    let text = lowered("((\\a x -> x) : (a : Type) -> a -> a) Int 3\n");
    has(&text, "apply(desc(i64);");
}

/// What the Cut `src` is lowered to answers, run by the reference
/// interpreter of Cut that holds every binder to what it is said to be
/// (`idyllic_cut::run`).
fn ran(src: &str) -> String {
    let text = cut(src).unwrap_or_else(|e| panic!("{src}\n{e:#?}"));
    let p = idyllic_cut::parse::program(&text).expect("the Cut reads back");
    match idyllic_cut::run::run(&p, 3_000_000) {
        (_, idyllic_cut::run::Outcome::Done(Some(answer))) => answer.trim_start_matches(|c: char| !c.is_ascii_graphic() || c == '\u{1}').to_string(),
        (_, other) => panic!("{src}\n{other:?}\n{text}"),
    }
}

#[test]
fn an_erased_parameter_of_a_function_that_is_a_value_is_unit() {
    // whoever applies it gives it `()`, whatever its type is held as: it
    // was once bound as an `i64`, given `()`, which the AxCut machine refuses
    // and native code would read as a number
    let src = "(\\(n : [0] Int) -> 5) (6 * 7)\n";
    has(&lowered(src), "apply(n_N: unit; k_N: ptr) ! {} =>\n      <5 | k_N>\n  } | apply(unit; ");
    assert_eq!(ran(src), "5");
    // and so where it would be a pointer, a string or of a type variable:
    // a proof, what a `def` erases as a value, and a local signature's number
    let proof = "app : (b : Bool) -> (h : ((p : [0] So b) -> Int)) -> Int\napp b h = case holds b of\n  Just p -> h p\n  Nothing -> 0 - 1\n\n";
    let gen = "gen : {a : Type} -> (h : (x : [0] a) -> Int) -> (x : [0] a) -> Int\ngen h x = h x\n\nzs : (x : [0] String) -> Int\nzs x = 1\n\n";
    let local = "data P : {a : Type} -> a -> Type where\n  MkP : {a : Type} -> {x : a} -> P x\n\n\
                 u : Int\nu = f (P.MkP {Int} {2})\n  where\n    f : P x -> Int\n    f p = 1\n\n";
    let src = format!("{proof}{gen}{local}(app True (\\(p : [0] So True) -> 4), gen zs \"c\", gen (\\(x : [0] Float) -> 2) 1.5, u)\n");
    let text = lowered(&src);
    has(&text, "apply(p_N: unit; k_N: ptr) ! {} =>\n");
    has(&text, "apply(x_N: unit; k_N: ptr) ! {} =>\n");
    assert!(!text.contains("apply(a_N: str;") && !text.contains("apply(x_N: 'a_N;"), "{text}");
    assert_eq!(ran(&src), "(4, 1, 2, 1)");
}

#[test]
fn a_function_that_erases_where_one_that_does_not_is_wanted_takes_a_value() {
    // `never` may be given where an `Int -> Int` is wanted, as it uses its
    // argument less than that allows; but what calls an `Int -> Int` gives
    // it a value, and what calls `never` gives it `()`. So it is made one that
    // takes the value, and gives `never` nothing, wherever that is: given,
    // given back, bound, and chosen among others
    let never = "never : (x : [0] Int) -> Int\nnever x = 5\n\nonce : (h : Int -> Int) -> Int\nonce h = h 1\n\n";
    let rest = "f : Int -> Int\nf = never\n\npick : Bool -> Int -> Int\npick b\n  | b = never\n  | otherwise = intAdd 1\n\n\
                g : Int -> Int\ng n =\n  let\n    h : Int -> Int\n    h = never\n  in h n\n\n";
    let src = format!("{never}{rest}(once never, f 4, pick True 3, pick False 3, once (pick False), g 2)\n");
    let text = lowered(&src);
    has(&text, "apply(x_N: i64; k_N: ptr) ! {} =>\n        <f_N | apply(unit; k_N)>");
    assert_eq!(ran(&src), "(5, 5, 5, 4, 2, 5)");
    // and as far as the last argument that is erased: `mid 3` is given its
    // `r` as it is
    let mid = "mid : (p : Int) -> (q : [0] Int) -> (r : Int) -> Int\nmid p q r = p + r\n\ntwice : (h : Int -> Int -> Int) -> Int\ntwice h = h 1 2\n\n";
    assert_eq!(ran(&format!("{mid}twice (mid 3)\n")), "5");
}

#[test]
fn an_operations_erased_argument_is_unit() {
    // what performs it gives `()`, and its clause and its declaration say so
    let src = "effect Ask where\n  ask : (p : [0] Int) -> (n : Int) -> Int\n\n\
               run : (b : () -> Int ! {Ask}) -> Int\nrun b = handle b () with\n  return x -> x\n  ask p n k -> k (n + 1)\n\n\
               run (\\(u : ()) -> ask 1 20)\n";
    let text = lowered(src);
    has(&text, "effect idyll:Main/Ask { ask(unit, i64) -> i64 }");
    has(&text, "idyll:Main/Ask.ask(p_N: unit, n_N: i64; r_N: ptr, k_N: ptr) =>");
    has(&text, "perform idyll:Main/Ask.ask(unit, 20;");
    assert_eq!(ran(src), "21");
}
