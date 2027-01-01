//! The notebook's worker (`idyll notebook`): a notebook's code is checked,
//! its `idyll eval` cells are run against it on Glade, each seeing the code
//! and the eval cells before it, and the prompt has a session of its own
//! over the same code.

mod common;

use common::OPTS;
use idyll::notebook::doc::Notebook;
use idyll::notebook::worker::{self, Level, Reply, Request, RunCell};
use std::path::Path;
use std::time::Duration;

const BOOK: &str = "# Collatz\n\nHow many steps it takes to reach 1:\n\n```idyll\nsteps : Int -> Int ! Div\nsteps n\n  | n == 1 = 0\n  | n % 2 == 0 = 1 + steps (n / 2)\n  | otherwise = 1 + steps (3 * n + 1)\n```\n\n27 is the famous slow one.\n\n```idyll eval id=slow\nsteps 27\n```\n\nA run cell can define what the ones after it use:\n\n```idyll eval\ntwice : Int -> Int\ntwice n = n * 2\n```\n\n```idyll eval\ntwice (steps 27)\n```\n";

fn next(replies: &crossbeam_channel::Receiver<Reply>) -> Reply {
    replies.recv_timeout(Duration::from_secs(120)).expect("the worker answers")
}

fn load(nb: &Notebook, generation: u64) -> Request {
    let cells = (0..nb.cells().len()).map(|i| nb.cell_text(i).to_string()).collect();
    Request::Load { generation, file: "Collatz.lidl".into(), code: nb.read.code.clone(), cells, package: None }
}

#[test]
fn eval_cells_run_against_the_code_and_each_other_and_the_prompt_sees_the_code() {
    let nb = Notebook::new(Path::new("Collatz.lidl"), BOOK.to_string());
    let (to, from) = worker::start(OPTS);
    to.send(load(&nb, 1)).expect("sent");
    match next(&from) {
        Reply::Loaded { generation: 1, errors, tokens, problems, .. } => {
            assert_eq!(errors, 0, "{problems}");
            assert_eq!(tokens.len(), 4);
            // `steps` is coloured as the function it is
            let code = nb.cell_text(0);
            assert!(tokens[0].iter().any(|&((s, e), ty)| &code[s..e] == "steps" && ty == "function"), "{:?}", tokens[0]);
        }
        _ => panic!("a load"),
    }
    let cells = nb.runs().into_iter().map(|i| RunCell { cell: i, text: nb.cell_text(i).to_string(), hash: nb.hash(i), run: true }).collect();
    to.send(Request::Run { generation: 1, cells }).expect("sent");
    let mut said = Vec::new();
    loop {
        match next(&from) {
            Reply::Running { .. } => {}
            Reply::Ran { cell, said: s, .. } => said.push((cell, s)),
            Reply::Done { generation: 1 } => break,
            _ => panic!("a run"),
        }
    }
    assert_eq!(said[0], (1, "111 : Int".to_string()));
    assert!(said[1].1.starts_with("twice : "), "{}", said[1].1);
    assert_eq!(said[2], (3, "222 : Int".to_string()));

    // the prompt sees the code, but not what an eval cell defined
    to.send(Request::Prompt { entry: "steps 6".into() }).expect("sent");
    assert!(matches!(next(&from), Reply::Answered { said, .. } if said == "8 : Int"));
    to.send(Request::Prompt { entry: ":t steps".into() }).expect("sent");
    assert!(matches!(next(&from), Reply::Answered { said, .. } if said == "steps : Int -> Int ! Div"), "the type");
    to.send(Request::Prompt { entry: "twice 1".into() }).expect("sent");
    assert!(matches!(next(&from), Reply::Answered { said, .. } if said.contains("twice")));
}

/// A natural number an eval cell comes to is written as the number it is,
/// `55 : Nat`, and not as fifty-five `S`s round a `Z`.
#[test]
fn an_eval_cell_writes_a_nat_as_a_number() {
    let book = "# Fibonacci\n\n```idyll\nfib : Nat -> Nat\nfib = loop 0 1\n  where\n    loop : Nat -> Nat -> Nat -> Nat\n    loop a b i\n      | i == 0 = a\n      | otherwise = loop b (a + b) (i - 1)\n```\n\n```idyll eval\nfib 10\n```\n\n```idyll eval\n(fib 0, Just (fib 20))\n```\n";
    let nb = Notebook::new(Path::new("Fibonacci.lidl"), book.to_string());
    let (to, from) = worker::start(OPTS);
    to.send(load(&nb, 1)).expect("sent");
    match next(&from) {
        Reply::Loaded { generation: 1, errors, problems, .. } => assert_eq!(errors, 0, "{problems}"),
        _ => panic!("a load"),
    }
    let cells = nb.runs().into_iter().map(|i| RunCell { cell: i, text: nb.cell_text(i).to_string(), hash: nb.hash(i), run: true }).collect();
    to.send(Request::Run { generation: 1, cells }).expect("sent");
    let mut said = Vec::new();
    loop {
        match next(&from) {
            Reply::Running { .. } => {}
            Reply::Ran { said: s, .. } => said.push(s),
            Reply::Done { generation: 1 } => break,
            _ => panic!("a run"),
        }
    }
    assert_eq!(said, ["55 : Nat", "(0, Just 6765) : (Nat, Maybe Nat)"]);
    // and so does the prompt
    to.send(Request::Prompt { entry: "fib 12".into() }).expect("sent");
    assert!(matches!(next(&from), Reply::Answered { said, .. } if said == "144 : Nat"));
}

/// An answer whose type has a `Debug` instance is written by it: a `BigInt`
/// as the number it is, not its limbs, and a list as its literal.
#[test]
fn an_eval_cell_writes_a_big_integer_in_decimal_and_a_list_as_its_literal() {
    let book = "# Fibonacci\n\n```idyll\nuse Std.Num.BigInt (BigInt)\n\nfib : Int -> BigInt\nfib n = go n 0 1\n  where\n    go : Int -> BigInt -> BigInt -> BigInt\n    go k a b\n      | k <= 0 = a\n      | otherwise = go (k - 1) b (a + b)\n```\n\n```idyll eval\nfib 100\n```\n\n```idyll eval\n#[fib 1, fib 2, fib 3]\n```\n";
    let nb = Notebook::new(Path::new("Fibonacci.lidl"), book.to_string());
    let (to, from) = worker::start(OPTS);
    to.send(load(&nb, 1)).expect("sent");
    match next(&from) {
        Reply::Loaded { generation: 1, errors, problems, .. } => assert_eq!(errors, 0, "{problems}"),
        _ => panic!("a load"),
    }
    let cells = nb.runs().into_iter().map(|i| RunCell { cell: i, text: nb.cell_text(i).to_string(), hash: nb.hash(i), run: true }).collect();
    to.send(Request::Run { generation: 1, cells }).expect("sent");
    let mut said = Vec::new();
    loop {
        match next(&from) {
            Reply::Running { .. } => {}
            Reply::Ran { said: s, .. } => said.push(s),
            Reply::Done { generation: 1 } => break,
            _ => panic!("a run"),
        }
    }
    assert_eq!(said, ["354224848179261915075 : BigInt", "#[1, 1, 2] : List BigInt"]);
    // and so does the prompt
    to.send(Request::Prompt { entry: "Just (fib 90)".into() }).expect("sent");
    match next(&from) {
        Reply::Answered { said, .. } => assert_eq!(said, "Just 2880067194370816120 : Maybe BigInt"),
        _ => panic!("an answer"),
    }
}

#[test]
fn what_is_wrong_with_the_code_is_said_at_the_notebooks_own_lines() {
    let nb = Notebook::new(Path::new("Broken.lidl"), "# Broken\n\nProse.\n\n```idyll\nx : Int\nx = \"no\"\n```\n".to_string());
    let (to, from) = worker::start(OPTS);
    to.send(load(&nb, 1)).expect("sent");
    match next(&from) {
        Reply::Loaded { errors, problems, .. } => {
            assert_eq!(errors, 1, "{problems}");
            // `x = "no"` is the file's seventh line
            assert!(problems.contains(":7:"), "{problems}");
        }
        _ => panic!("a load"),
    }
}

#[test]
fn the_finder_searches_what_the_prompt_sees_and_ir_shows_a_cell_at_each_stage() {
    let nb = Notebook::new(Path::new("Collatz.lidl"), BOOK.to_string());
    let (to, from) = worker::start(OPTS);
    to.send(load(&nb, 1)).expect("sent");
    assert!(matches!(next(&from), Reply::Loaded { errors: 0, .. }));

    // the module's own declarations, and the prelude's, as the prompt names them
    to.send(Request::Catalog { stamp: 7 }).expect("sent");
    let catalog = match next(&from) {
        Reply::Catalog { stamp: 7, catalog } => catalog,
        _ => panic!("a catalog"),
    };
    let steps = catalog.index.decls.iter().position(|d| d.name == "steps").expect("steps is found");
    assert_eq!(catalog.choose(steps).text, "steps");
    // at its line in the notebook
    assert_eq!(catalog.index.decls[steps].location, Some(("Collatz.lidl".to_string(), 6)));
    assert!(catalog.index.decls.iter().any(|d| d.name == "showInt"), "the prelude's too");
    // and what is declared at the prompt, once it is
    to.send(Request::Prompt { entry: "halve : Int -> Int ! Div\nhalve n = n / 2".into() }).expect("sent");
    assert!(matches!(next(&from), Reply::Answered { declares: true, .. }));
    to.send(Request::Catalog { stamp: 8 }).expect("sent");
    assert!(matches!(next(&from), Reply::Catalog { catalog, .. } if catalog.index.decls.iter().any(|d| d.name == "halve")));

    // a run cell, after the module's code: every stage, and no errors
    let code: String = nb.cells().iter().enumerate().filter(|(_, c)| c.kind == idyllic::literate::Kind::Code).map(|(i, _)| nb.cell_text(i).to_string()).collect();
    to.send(Request::Ir { ask: 1, earlier: Some(code), code: Some("steps 27\n".into()), wanted: Vec::new() }).expect("sent");
    match next(&from) {
        Reply::Ir { ask: 1, title, tabs, errors } => {
            assert_eq!(title, "steps 27");
            assert!(errors.is_none(), "{errors:?}");
            let names: Vec<&str> = tabs.iter().map(|t| t.name.as_str()).collect();
            assert!(names.starts_with(&["tokens", "ast", "hir", "core", "cut"]), "{names:?}");
            let core = tabs.iter().find(|t| t.name == "core").expect("core");
            assert!(core.text.contains("steps"), "{}", core.text);
        }
        _ => panic!("the stages"),
    }
    // the stages asked for, of code after the prompt's session
    to.send(Request::Ir { ask: 1, earlier: None, code: Some("halve 8".into()), wanted: vec!["core".into()] }).expect("sent");
    assert!(matches!(next(&from), Reply::Ir { tabs, errors: None, .. } if tabs.len() == 1 && tabs[0].name == "core"));
    // the last entry at the prompt, and what is wrong with code that does not check
    to.send(Request::Prompt { entry: "steps 6".into() }).expect("sent");
    assert!(matches!(next(&from), Reply::Answered { .. }));
    to.send(Request::Ir { ask: 1, earlier: None, code: None, wanted: vec!["core".into()] }).expect("sent");
    assert!(matches!(next(&from), Reply::Ir { title, tabs, .. } if title == "steps 6" && tabs.len() == 1));
    to.send(Request::Ir { ask: 1, earlier: None, code: Some("steps \"no\"".into()), wanted: Vec::new() }).expect("sent");
    assert!(matches!(next(&from), Reply::Ir { errors: Some(e), .. } if !e.is_empty()));
}

#[test]
fn ir_with_nothing_entered_says_so() {
    let (to, from) = worker::start(OPTS);
    to.send(Request::Ir { ask: 1, earlier: None, code: None, wanted: Vec::new() }).expect("sent");
    assert!(matches!(next(&from), Reply::Ir { tabs, errors: Some(e), .. } if tabs.is_empty() && e.contains("nothing has been entered")));
}

#[test]
fn what_is_wrong_is_placed_at_the_files_own_bytes_and_goals_are_marked_as_goals() {
    let text = "# Broken\n\nProse.\n\n```idyll\nx : Int\nx = \"no\"\n\ny : Int\ny = ?later\n```\n";
    let nb = Notebook::new(Path::new("Broken.lidl"), text.to_string());
    let (to, from) = worker::start(OPTS);
    to.send(load(&nb, 1)).expect("sent");
    let Reply::Loaded { diagnostics, problems, .. } = next(&from) else { panic!("a load") };
    let error = diagnostics.iter().find(|d| d.level == Level::Error).unwrap_or_else(|| panic!("an error: {diagnostics:?}\n{problems}"));
    assert!(text[error.span.0..error.span.1].contains("\"no\""), "{:?} is {:?}", error, &text[error.span.0..error.span.1]);
    assert!(!error.message.is_empty());
    let goal = diagnostics.iter().find(|d| d.level == Level::Goal).unwrap_or_else(|| panic!("a goal: {diagnostics:?}"));
    assert_eq!(&text[goal.span.0..goal.span.1], "?later");
    assert!(goal.message.contains("?later : Int"), "{goal:?}");
}

const LANG: &str = "# Language\n\n```idyll\ndata Nat = Z | S Nat\n\nuse Nat.*\n\n-- One more than it.\nnext : Nat -> Nat\nnext n = S n\n```\n\nThen:\n\n```idyll\ntwo : Nat\ntwo = next (next Z)\n\ndata Eq : {a : Type} -> a -> a -> Type where\n  Refl : {a : Type} -> {x : a} -> Eq x x\n\nuse Eq.*\n\nsame : (n : Nat) -> Eq n n\nsame n = ?p\n```\n";

#[test]
fn hover_and_go_to_definition_ask_the_language_server_in_process() {
    let nb = Notebook::new(Path::new("Language.lidl"), LANG.to_string());
    let (to, from) = worker::start(OPTS);
    let used = LANG.find("next (next").expect("there");
    to.send(Request::Hover { ask: 1, path: "Language.lidl".into(), text: LANG.into(), at: used + 1 }).expect("sent");
    match next(&from) {
        Reply::Hover { ask: 1, said: Some(said) } => {
            assert!(said.contains("next : ") && said.contains("-> Nat"), "its type: {said}");
            assert!(said.contains("One more than it."), "the doc comment: {said}");
        }
        _ => panic!("a hover"),
    }
    // over nothing, nothing
    to.send(Request::Hover { ask: 2, path: "Language.lidl".into(), text: LANG.into(), at: LANG.find("Then:").expect("there") }).expect("sent");
    assert!(matches!(next(&from), Reply::Hover { ask: 2, said: None }));
    // the definition is in the notebook, in its first cell
    to.send(Request::Definition { ask: 3, path: "Language.lidl".into(), text: LANG.into(), at: used + 1 }).expect("sent");
    match next(&from) {
        Reply::Definition { ask: 3, place: Some(place), .. } => {
            assert!(place.here, "{place:?}");
            assert!(LANG[place.at..].starts_with("next"), "{place:?}");
            assert!(place.at < nb.cells()[0].body.end, "{place:?}");
            assert!(matches!(place.line, 9 | 10), "{place:?}");
        }
        _ => panic!("a definition"),
    }
    // a name of the prelude's is defined elsewhere
    let int = "# I\n\n```idyll\nb : Bool\nb = intNe 1 2\n```\n";
    to.send(Request::Definition { ask: 4, path: "I.lidl".into(), text: int.into(), at: int.find("intNe").expect("there") }).expect("sent");
    match next(&from) {
        Reply::Definition { ask: 4, place: Some(place), .. } => {
            assert!(!place.here, "{place:?}");
            assert!(place.path.ends_with("Num/Int.idl"), "{place:?}");
        }
        Reply::Definition { ask: 4, place: None, why } => panic!("no definition: {why}"),
        _ => panic!("a definition"),
    }
}

/// What the finder would find of `name`, after `code`, for `Ctrl-g` there.
fn sought(code: &str, name: &str) -> idyll::finder::Sought {
    let checked = idyllic::pipeline::check(code, &OPTS);
    let decls = idyll::find::Decl::all(&checked.declarations, &|ty| idyll::find::bare(code, ty));
    let d = decls.iter().find(|d| d.name == name).unwrap_or_else(|| panic!("{name} is found"));
    idyll::finder::Sought::of(d)
}

#[test]
fn ctrl_g_in_the_finder_finds_where_a_declaration_is_defined() {
    let (to, from) = worker::start(OPTS);
    let text_at = |place: &worker::Place| std::fs::read_to_string(&place.path).unwrap_or_else(|e| panic!("{place:?}: {e}"));
    // Std's, in its module written out, on the name
    to.send(Request::Locate { ask: 1, path: "Language.lidl".into(), text: LANG.into(), sought: sought("", "Std.Collections.List.length") }).expect("sent");
    match next(&from) {
        Reply::Definition { ask: 1, place: Some(place), .. } => {
            assert!(!place.here, "{place:?}");
            assert!(place.path.ends_with("Collections/List.idl"), "{place:?}");
            let text = text_at(&place);
            assert!(text[place.at..].starts_with("length"), "{place:?}: {:?}", &text[place.at..(place.at + 30).min(text.len())]);
            assert_eq!(text[..place.at].matches('\n').count() + 1, place.line);
        }
        Reply::Definition { place: None, why, .. } => panic!("no definition: {why}"),
        _ => panic!("a definition"),
    }
    // the prelude's
    to.send(Request::Locate { ask: 2, path: "Language.lidl".into(), text: LANG.into(), sought: sought("", "showInt") }).expect("sent");
    match next(&from) {
        Reply::Definition { ask: 2, place: Some(place), .. } => {
            let text = text_at(&place);
            assert!(text[place.at..].starts_with("showInt"), "{place:?}");
        }
        Reply::Definition { place: None, why, .. } => panic!("no definition: {why}"),
        _ => panic!("a definition"),
    }
    // the notebook's own, in the notebook
    let mut own = sought("data Nat = Z | S Nat\n\nuse Nat.*\n\nnext : Nat -> Nat\nnext n = S n\n", "next");
    own.location = Some(("Language.lidl".into(), 9));
    to.send(Request::Locate { ask: 3, path: "Language.lidl".into(), text: LANG.into(), sought: own.clone() }).expect("sent");
    match next(&from) {
        Reply::Definition { ask: 3, place: Some(place), .. } => {
            assert!(place.here, "{place:?}");
            assert!(LANG[place.at..].starts_with("next : Nat"), "{place:?}");
        }
        Reply::Definition { place: None, why, .. } => panic!("no definition: {why}"),
        _ => panic!("a definition"),
    }
    // one entered at the prompt has no file
    own.location = None;
    to.send(Request::Locate { ask: 4, path: "Language.lidl".into(), text: LANG.into(), sought: own }).expect("sent");
    assert!(matches!(next(&from), Reply::Definition { ask: 4, place: None, why } if why.contains("entered at the prompt")));
    // one the finder has no place for is found as the language server
    // finds a name: an operator, a trait's method
    let divide = sought("", "Std.Ops.Divide./");
    assert!(divide.location.is_none(), "the finder has a place for it now: {divide:?}");
    to.send(Request::Locate { ask: 5, path: "Language.lidl".into(), text: LANG.into(), sought: divide }).expect("sent");
    match next(&from) {
        Reply::Definition { ask: 5, place: Some(place), .. } => {
            assert!(place.path.ends_with("Ops.idl") || place.path.ends_with("Ops/Divide.idl"), "{place:?}");
            assert!(text_at(&place)[place.at..].starts_with('/') || text_at(&place)[place.at..].starts_with("(/)"), "{place:?}");
        }
        Reply::Definition { place: None, why, .. } => panic!("no definition: {why}"),
        _ => panic!("a definition"),
    }
}

#[test]
fn proof_search_offers_every_term_the_checker_takes() {
    let nb = Notebook::new(Path::new("Language.lidl"), LANG.to_string());
    let (to, from) = worker::start(OPTS);
    to.send(load(&nb, 1)).expect("sent");
    let Reply::Loaded { goals, errors, problems, .. } = next(&from) else { panic!("a load") };
    assert_eq!(errors, 0, "{problems}");
    let goal = goals.into_iter().find(|g| g.name == "p").expect("the goal");
    to.send(Request::Search { generation: 1, code: nb.read.code.clone(), goal }).expect("sent");
    match next(&from) {
        Reply::Found { generation: 1, goal, terms, why } => {
            assert_eq!(goal, "p");
            assert!(terms.contains(&"Refl".to_string()), "{terms:?} {why}");
        }
        _ => panic!("found"),
    }
}

/// The tour's try box: what is typed in it has its type said as it is
/// typed, with nothing run, and is run on `Enter` as the prompt runs an
/// entry, saying whether it failed.
#[test]
fn the_try_box_is_typed_as_it_is_typed_and_run_on_enter() {
    let nb = Notebook::new(Path::new("Collatz.lidl"), BOOK.to_string());
    let (to, from) = worker::start(OPTS);
    to.send(load(&nb, 1)).expect("sent");
    assert!(matches!(next(&from), Reply::Loaded { generation: 1, .. }));
    to.send(Request::TypeOf { input: "steps 6".into() }).expect("sent");
    assert!(matches!(next(&from), Reply::TypeOf { input, said: Some(t), .. } if input == "steps 6" && t == ": Int"), "the type of an expression");
    to.send(Request::TypeOf { input: "half n = n / 2".into() }).expect("sent");
    let r = next(&from);
    assert!(matches!(&r, Reply::TypeOf { said: Some(t), .. } if t.starts_with("half : ") && t.ends_with("-> Int")), "what a declaration declares: {:?}", if let Reply::TypeOf { said, .. } = &r { said.clone() } else { None });
    to.send(Request::TypeOf { input: "steps (".into() }).expect("sent");
    assert!(matches!(next(&from), Reply::TypeOf { said: None, .. }), "nothing, for what does not check");
    // what is typed comes back coloured, as a cell is, checked or not
    let typed: [(&str, &[(&str, &str)]); 2] = [("steps 6", &[("steps", "function"), ("6", "number")]), ("steps (", &[("steps", "function")])];
    for (input, want) in typed {
        to.send(Request::TypeOf { input: input.into() }).expect("sent");
        match next(&from) {
            Reply::TypeOf { input: back, tokens, .. } => {
                assert_eq!(back, input);
                for &(word, ty) in want {
                    assert!(tokens.iter().any(|&((s, e), t)| &input[s..e] == word && t == ty), "{word} as {ty} in {input}: {tokens:?}");
                }
            }
            _ => panic!("its type"),
        }
    }
    // (asking the type kept nothing)
    to.send(Request::TryOut { entry: "half 9".into() }).expect("sent");
    assert!(matches!(next(&from), Reply::TriedOut { failed: true, .. }), "half was not declared by asking its type");
    to.send(Request::TryOut { entry: "steps 6".into() }).expect("sent");
    assert!(matches!(next(&from), Reply::TriedOut { entry, said, failed: false, declares: false } if entry == "steps 6" && said == "8 : Int"));
    to.send(Request::TryOut { entry: "half n = n / 2".into() }).expect("sent");
    assert!(matches!(next(&from), Reply::TriedOut { failed: false, declares: true, .. }));
    to.send(Request::TryOut { entry: "half 9".into() }).expect("sent");
    assert!(matches!(next(&from), Reply::TriedOut { said, failed: false, .. } if said == "4 : Int"), "what was tried is kept, as at the prompt");
}

#[test]
fn an_error_in_one_declaration_leaves_the_rest_of_the_code_to_the_eval_cells_and_the_prompt() {
    // `fib` checks, `oops` does not: a cell that uses `fib` still runs, and
    // one that uses `oops` is told why it is not there
    let text = "# Fib\n\n```idyll\nfib : Int -> Int\nfib n = if n < 2 then n else fib (n - 1) + fib (n - 2)\n```\n\n```idyll\noops : Int\noops = \"no\"\n```\n\n```idyll eval\nfib 10\n```\n\n```idyll eval\noops + 1\n```\n";
    let nb = Notebook::new(Path::new("Fib.lidl"), text.to_string());
    let (to, from) = worker::start(OPTS);
    to.send(load(&nb, 1)).expect("sent");
    assert!(matches!(next(&from), Reply::Loaded { errors: 1, .. }), "the error is still said");
    let cells = nb.runs().into_iter().map(|i| RunCell { cell: i, text: nb.cell_text(i).to_string(), hash: nb.hash(i), run: true }).collect();
    to.send(Request::Run { generation: 1, cells }).expect("sent");
    let mut said = Vec::new();
    loop {
        match next(&from) {
            Reply::Running { .. } => {}
            Reply::Ran { cell, said: s, .. } => said.push((cell, s)),
            Reply::Done { generation: 1 } => break,
            _ => panic!("a run"),
        }
    }
    assert_eq!(said[0], (2, "55 : Int".to_string()));
    assert!(said[1].1.contains("left out") && said[1].1.contains("oops : Int"), "{}", said[1].1);
    // the prompt has `fib` too
    to.send(Request::Prompt { entry: "fib 10".into() }).expect("sent");
    assert!(matches!(next(&from), Reply::Answered { said, .. } if said == "55 : Int"));
}

const PIPED: &str = "# Piped\n\n```idyll\nuse Std.Collections.List (foldl, map)\n\nxs : List Int\nxs = #[1, 2]\n\nhalf : (n : Int) -> Int\nhalf n = n / 2\n\ndemo = xs |> fo\n```\n\nMore.\n\n```idyll\nuse Std.Ma\n\nother = ha\n```\n";

/// Completion in a cell asks the language server in process, as hover
/// does: after `xs |>`, what takes a list; in a `use`, the modules; and
/// elsewhere the names in scope. Each offer replaces the word being
/// written, from `start`.
#[test]
fn completion_asks_the_language_server_in_process() {
    let (to, from) = worker::start(OPTS);
    let labels = |items: &[worker::Offer]| -> Vec<String> { items.iter().map(|o| o.label.clone()).collect() };
    // after a pipe: what takes a list, and not `half`, which takes an Int
    let at = PIPED.find("|> fo").expect("there") + "|> fo".len();
    to.send(Request::Complete { ask: 1, path: "Piped.lidl".into(), text: PIPED.into(), at }).expect("sent");
    match next(&from) {
        Reply::Completed { ask: 1, start, items } => {
            assert_eq!(start, at - 2, "the word being written");
            let l = labels(&items);
            assert!(l.contains(&"foldl".to_string()) && !l.contains(&"half".to_string()), "{l:?}");
            let foldl = items.iter().find(|o| o.label == "foldl").expect("foldl");
            assert!(foldl.detail.as_deref().is_some_and(|d| d.contains("->")), "its type: {foldl:?}");
        }
        _ => panic!("a completion"),
    }
    // a `use`'s path, in a later cell
    let at = PIPED.find("use Std.Ma").expect("there") + "use Std.Ma".len();
    to.send(Request::Complete { ask: 2, path: "Piped.lidl".into(), text: PIPED.into(), at }).expect("sent");
    match next(&from) {
        Reply::Completed { ask: 2, start, items } => {
            assert_eq!(start, at - 2);
            assert!(labels(&items).contains(&"Maybe".to_string()), "{:?}", labels(&items));
        }
        _ => panic!("a completion"),
    }
    // a name of the notebook's own, from another cell
    let at = PIPED.find("= ha").expect("there") + "= ha".len();
    to.send(Request::Complete { ask: 3, path: "Piped.lidl".into(), text: PIPED.into(), at }).expect("sent");
    match next(&from) {
        Reply::Completed { ask: 3, items, .. } => assert!(labels(&items).contains(&"half".to_string()), "{:?}", labels(&items)),
        _ => panic!("a completion"),
    }
}
