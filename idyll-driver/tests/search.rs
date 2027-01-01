//! The REPL's searching, on the real prelude: by name, by type as Hoogle
//! does, proof search, and the pop-ups that show them (drawn into a buffer,
//! and driven with keys).

use idyll::find::{Decl, Index};
use idyll::finder::{Catalog, Choice, Picker, Reach, Step};
use idyll::viewer::{Tab, Viewer};
use idyllic::pipeline::{self, Options};
use idyllic_diagnostics::OutputStyle;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;

const OPTS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

/// What the finder knows of after the declarations `earlier`.
fn catalog(earlier: &str) -> Catalog {
    let checked = pipeline::check(earlier, &OPTS);
    let decls = Decl::all(&checked.declarations, &|ty| idyll::find::bare(earlier, ty));
    Catalog::new(Index::new(decls), earlier.to_string(), Some(OPTS))
}

/// The names of the best `n` answers to `query`.
fn found(c: &Catalog, query: &str, n: usize) -> Vec<String> {
    c.index.search(query, n).iter().map(|h| c.index.decls[h.decl].name.clone()).collect()
}

fn prove(earlier: &str, goal: &str) -> Vec<String> {
    let c = catalog(earlier);
    idyll::prove::prove(earlier, goal, &c.index.decls, &OPTS, 5).unwrap_or_else(|e| panic!("{goal}: {e}"))
}

#[test]
fn a_name_is_found_fuzzily_and_exactly_first() {
    let c = catalog("");
    assert_eq!(found(&c, "showInt", 1), vec!["showInt"]);
    assert_eq!(found(&c, "shwint", 1), vec!["showInt"]);
    assert!(found(&c, "Just", 3).contains(&"Maybe.Just".to_string()));
}

#[test]
fn a_type_finds_what_has_it() {
    let c = catalog("");
    // Hoogle's way: the result has to fit, and the rest is a price
    assert_eq!(found(&c, "Int -> String", 1), vec!["showInt"]);
    assert_eq!(found(&c, "String -> ()", 3).len(), 3);
    assert!(found(&c, ": Maybe a", 5).contains(&"Maybe.Nothing".to_string()));
}

#[test]
fn the_sessions_own_declarations_are_found_and_documented() {
    let c = catalog("-- twice what it is given\ndouble : Int -> Int\ndouble n = n * 2\n");
    let hits = c.index.search("Int -> Int", 5);
    let d = &c.index.decls[hits[0].decl];
    assert_eq!(d.name, "double");
    assert_eq!(d.doc.as_deref(), Some("twice what it is given"));
    assert_eq!(d.location.as_ref().map(|(_, line)| *line), Some(2));
    assert!(!d.prelude);
}

#[test]
fn a_constructor_is_spelled_as_the_prompt_can_write_it() {
    let c = catalog("data Nat = Z | S Nat\n");
    let spelling = |name: &str| c.index.decls.iter().find(|d| d.name == name).map(|d| d.spelling.clone());
    // not `use`d: under its type
    assert_eq!(spelling("Nat.Z").as_deref(), Some("Nat.Z"));
    // the prelude's `use`s put these in scope bare
    assert_eq!(spelling("Maybe.Just").as_deref(), Some("Just"));
    assert_eq!(spelling("List.::").as_deref(), Some("(::)"));
}

#[test]
fn proof_search_finds_terms_the_checker_accepts() {
    // the identity is the proof of `a -> a`
    assert_eq!(prove("", "{a : Type} -> a -> a").first().map(String::as_str), Some("\\x -> x"));
    // a name whose type is the goal is the smallest proof of it
    assert!(prove("", "(n : [] Int) -> String").contains(&"showInt".to_string()));
    // a constructor applied to what it needs
    let maybe = prove("", "Maybe Int");
    assert!(maybe.contains(&"Nothing".to_string()), "{maybe:?}");
    assert!(maybe.iter().any(|t| t.starts_with("Just ")), "{maybe:?}");
}

#[test]
fn proof_search_respects_linearity() {
    // `\x y -> x` drops `y`, which a linear argument may not be
    let found = prove("", "{a : Type} -> {b : Type} -> a -> (y : [1] b) -> a");
    assert!(found.is_empty(), "{found:?}");
    // with `y` allowed to go unused, it is a proof: as one that says nothing
    // is, outside a linear module
    assert_eq!(prove("", "{a : Type} -> {b : Type} -> a -> b -> a").first().map(String::as_str), Some("\\x y -> x"));
    assert_eq!(
        prove("", "{a : Type} -> {b : Type} -> a -> (y : [0..1] b) -> a").first().map(String::as_str),
        Some("\\x y -> x")
    );
}

#[test]
fn proof_search_uses_the_sessions_declarations() {
    let earlier = "data Nat = Z | S Nat\n\nuse Nat.*\n\ndouble : Nat -> Nat\ndouble Z = Z\ndouble (S n) = S (S (double n))\n";
    let found = prove(earlier, "Nat -> Nat");
    assert!(found.contains(&"double".to_string()), "{found:?}");
    // `use Nat.*` put `S` in scope bare
    assert!(found.contains(&"S".to_string()), "{found:?}");
}

#[test]
fn a_goal_that_is_not_a_type_says_why() {
    let c = catalog("");
    let err = idyll::prove::prove("", "Nonsense -> a", &c.index.decls, &OPTS, 5).expect_err("not a type");
    assert!(err.contains("Nonsense"), "{err}");
}

fn press(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn typed(picker: &mut Picker, text: &str) {
    for c in text.chars() {
        picker.key(press(KeyCode::Char(c)));
    }
}

/// What a frame drew, as lines of text.
fn screen(draw: impl FnOnce(&mut ratatui::Frame)) -> String {
    let mut terminal = Terminal::new(TestBackend::new(120, 30)).expect("a terminal");
    let frame = terminal.draw(draw).expect("drawn");
    let buffer = frame.buffer;
    (0..buffer.area.height)
        .map(|y| (0..buffer.area.width).map(|x| buffer[(x, y)].symbol()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn the_finder_narrows_as_it_is_typed_and_inserts_the_spelling() {
    let c = catalog("");
    let mut picker = Picker::new(&c).plain();
    typed(&mut picker, "Int -> String");
    assert_eq!(picker.listed().next().map(|d| d.name.as_str()), Some("showInt"));
    let drawn = screen(|f| picker.draw(f));
    assert!(drawn.contains("by type"), "{drawn}");
    assert!(drawn.contains("showInt"), "{drawn}");
    assert!(drawn.contains("from    the prelude"), "{drawn}");
    assert_eq!(picker.key(press(KeyCode::Enter)), Step::Choose("showInt".into()));
}

#[test]
fn the_finder_searches_for_a_proof_on_enter_and_inserts_it_on_the_next() {
    let c = catalog("");
    let mut picker = Picker::new(&c).plain();
    typed(&mut picker, "? {a : Type} -> a -> a");
    assert!(screen(|f| picker.draw(f)).contains("↵ search"));
    assert_eq!(picker.key(press(KeyCode::Enter)), Step::Continue);
    assert_eq!(picker.proofs().and_then(|p| p.first()).map(String::as_str), Some("\\x -> x"));
    assert!(screen(|f| picker.draw(f)).contains("checked: a term of the goal"));
    assert_eq!(picker.key(press(KeyCode::Enter)), Step::Choose("\\x -> x".into()));
    // typing again asks again
    typed(&mut picker, " ");
    assert!(picker.proofs().is_none());
}

#[test]
fn the_viewer_moves_between_stages_and_scrolls() {
    let tab = |name: &str, lines: usize| Tab {
        name: name.into(),
        about: format!("about {name}"),
        text: (0..lines).map(|i| format!("{name} line {i}")).collect::<Vec<_>>().join("\n"),
    };
    let mut viewer = Viewer::new("double n = n * 2", vec![tab("tokens", 3), tab("core", 200)]).plain();
    let drawn = screen(|f| viewer.draw(f));
    assert!(drawn.contains("1 tokens") && drawn.contains("2 core"), "{drawn}");
    assert!(drawn.contains("tokens line 0"), "{drawn}");
    viewer.key(press(KeyCode::Right));
    assert_eq!(viewer.showing().name, "core");
    viewer.key(press(KeyCode::PageDown));
    let drawn = screen(|f| viewer.draw(f));
    assert!(!drawn.contains("core line 0 "), "{drawn}");
    assert!(drawn.contains("of 200"), "{drawn}");
    viewer.key(press(KeyCode::Char('1')));
    assert_eq!(viewer.showing().name, "tokens");
    assert!(viewer.key(press(KeyCode::Esc)));
}

// --- what Meadow's search did, and Idyll's now does ------------------------

/// The index of the declaration named `name` in full.
fn decl(c: &Catalog, name: &str) -> usize {
    c.index.decls.iter().position(|d| d.name == name).unwrap_or_else(|| panic!("no {name}"))
}

#[test]
fn a_dot_or_a_space_searches_the_whole_path() {
    let c = catalog("");
    assert_eq!(found(&c, "Vector.len", 1), vec!["Std.Collections.Vector.len"]);
    let vec_len = found(&c, "vec len", 5);
    assert!(vec_len.contains(&"Std.Collections.Vector.len".to_string()), "{vec_len:?}");
    assert!(!vec_len.contains(&"FileMeta.len".to_string()), "{vec_len:?}");
    // a plain name is matched by its own letters, not its module's
    let len = found(&c, "len", 40);
    assert!(!len.iter().any(|n| n.ends_with("nonIndented")), "{len:?}");
}

#[test]
fn a_half_typed_type_finds_what_it_is_on_its_way_to() {
    let c = catalog("");
    let map = found(&c, "(a -> b) -> List a", 1);
    assert_eq!(map, vec!["Std.Collections.List.map"]);
}

#[test]
fn an_interface_in_the_query_ranks_what_asks_for_it() {
    let c = catalog("");
    assert_eq!(found(&c, "Display a => a -> String", 1), vec!["display"]);
    assert_eq!(found(&c, "Debug a => a -> String", 1), vec!["debug"]);
    assert_eq!(found(&c, "{auto d : Debug a} -> a -> String", 1), vec!["debug"]);
}

#[test]
fn what_is_in_scope_wins_a_tie() {
    // with no `use`, the session's and the prelude's come first
    let c = catalog("");
    let first = &c.index.decls[c.index.search("len", 1)[0].decl];
    assert!(!first.from_dependency(), "{}", first.name);
    // once a `use` brings the vector's in, it does
    let c = catalog("use Std.Collections.Vector (len)\n");
    let hits = c.index.search_with(&idyll::find::Query::parse("len"), 1, &|i, _| c.in_scope(i));
    assert_eq!(c.index.decls[hits[0].decl].name, "Std.Collections.Vector.len");
}

#[test]
fn a_name_not_in_scope_brings_its_use_with_it() {
    let c = catalog("");
    let len = decl(&c, "Std.Collections.Vector.len");
    assert_eq!(c.reach(len), Reach::NeedsUse("use Std.Collections.Vector (len)".into()));
    let mut picker = Picker::new(&c).plain();
    typed(&mut picker, "Vector.len");
    let drawn = screen(|f| picker.draw(f));
    assert!(drawn.contains("not yet; ↵ also runs"), "{drawn}");
    assert!(drawn.contains("use Std.Collections.Vector (len)"), "{drawn}");
    assert_eq!(
        picker.key(press(KeyCode::Enter)),
        Step::Choose(Choice { text: "len".into(), needs: Some("use Std.Collections.Vector (len)".into()) })
    );
}

#[test]
fn a_name_in_scope_goes_on_the_prompt_as_it_is() {
    for using in ["use Std.Collections.Vector (len)\n", "use Std.Collections.Vector\n", "use Std.Collections.Vector.*\n"] {
        let c = catalog(using);
        let len = decl(&c, "Std.Collections.Vector.len");
        assert_eq!(c.reach(len), Reach::InScope, "{using}");
        assert_eq!(c.choose(len), Choice::from("len"));
    }
    // the prelude's are in scope with no `use`
    let c = catalog("");
    assert_eq!(c.choose(decl(&c, "showInt")), Choice::from("showInt"));
}

#[test]
fn a_name_reached_through_a_qualifier_is_written_with_it() {
    let c = catalog("use Std.Collections.List as L\n");
    let length = decl(&c, "Std.Collections.List.length");
    assert_eq!(c.reach(length), Reach::Via("L".into()));
    assert_eq!(c.choose(length), Choice::from("L.length"));
    let mut picker = Picker::new(&c).plain();
    typed(&mut picker, "List.length");
    assert!(screen(|f| picker.draw(f)).contains("as L.length"));
}

#[test]
fn a_name_in_scope_that_means_something_else_is_not_in_scope() {
    // the later `use` wins: `length` is the list's
    let c = catalog("use Std.Collections.Vector (length)\nuse Std.Collections.List (length)\n");
    assert_eq!(c.reach(decl(&c, "Std.Collections.List.length")), Reach::InScope);
    assert_eq!(
        c.reach(decl(&c, "Std.Collections.Vector.length")),
        Reach::NeedsUse("use Std.Collections.Vector (length)".into())
    );
    // and a definition after a `use` hides what it brought in
    let c = catalog("use Std.Collections.Vector (len)\nlen : Int\nlen = 3\n");
    assert_ne!(c.reach(decl(&c, "Std.Collections.Vector.len")), Reach::InScope);
}

#[test]
fn the_librarys_declarations_say_where_they_were_written() {
    let c = catalog("");
    let d = &c.index.decls[decl(&c, "Std.Collections.List.length")];
    let (file, line) = d.location.as_ref().expect("a place");
    assert_eq!(file, "lib/Std/src/Collections/List.idl");
    assert!(*line > 0);
    assert_eq!(d.doc.as_deref(), Some("How many elements, as an `Int`."));
    // a constructor, under its type
    let left = &c.index.decls[decl(&c, "Std.Either.Either.Left")];
    assert_eq!(left.location.as_ref().map(|(f, _)| f.as_str()), Some("lib/Std/src/Either.idl"));
    // and the finder shows both
    let mut picker = Picker::new(&c).plain();
    typed(&mut picker, "List.length");
    let drawn = screen(|f| picker.draw(f));
    assert!(drawn.contains("lib/Std/src/Collections/List.idl"), "{drawn}");
    assert!(drawn.contains("How many elements"), "{drawn}");
}

#[test]
fn the_compilers_own_names_are_not_found() {
    let c = catalog("");
    assert!(c.index.decls.iter().all(|d| !d.name.contains(".#")), "a `#` name is listed");
}

#[test]
fn nearly_every_library_declaration_has_its_place() {
    let c = catalog("");
    let std: Vec<_> = c.index.decls.iter().filter(|d| d.module == "Std").collect();
    let placed = std.iter().filter(|d| d.location.is_some()).count();
    let missing: Vec<_> = std.iter().filter(|d| d.location.is_none()).map(|d| d.name.as_str()).take(40).collect();
    assert!(placed * 100 >= std.len() * 99, "only {placed} of {}: {missing:?}", std.len());
}

#[test]
fn ctrl_g_in_the_finder_goes_to_the_definition_of_the_name_chosen() {
    let c = catalog("steps : Int -> Int\nsteps n = n\n");
    // the line REPL's finder has nowhere to open a file
    let mut plain = Picker::new(&c).plain();
    typed(&mut plain, "List.length");
    assert_eq!(plain.key(KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL)), Step::Continue);
    assert!(!screen(|f| plain.draw(f)).contains("^g"));
    let mut picker = Picker::new(&c).plain().jumps();
    typed(&mut picker, "List.length");
    let ctrl_g = KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL);
    let Step::Jump(sought) = picker.key(ctrl_g) else { panic!("a jump to its definition") };
    assert_eq!(sought.name, "Std.Collections.List.length");
    assert_eq!(sought.module, "Std");
    assert_eq!(sought.location.as_ref().map(|(f, _)| f.as_str()), Some("lib/Std/src/Collections/List.idl"));
    // Alt-Enter too, as a terminal that sends no Ctrl-g has it
    let alt_enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::ALT);
    assert!(matches!(picker.key(alt_enter), Step::Jump(s) if s.name == "Std.Collections.List.length"));
    // the finder says so
    assert!(screen(|f| picker.draw(f)).contains("^g source"), "{}", screen(|f| picker.draw(f)));
    // and with nothing chosen, nothing happens
    typed(&mut picker, "qqqqqqqqqqzzzz");
    assert_eq!(picker.key(ctrl_g), Step::Continue);
}
