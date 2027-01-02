//! `idyll repl` inside a package: the entries are written after the root
//! module, with the package's modules and dependencies in scope, and the
//! package is read again when its files change, keeping what was defined at
//! the prompt where it still checks.

mod common;

use common::{OPTS, on_big_stack, write};
use idyll::live::{self, Stamp, Unread};
use idyllic::pipeline::{Evaluation, Mode, Output, Session};
use std::path::{Path, PathBuf};

fn scratch(what: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("idyll-repl-{}-{what}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    dir
}

const SYNTAX: &str = "data Expr = Lit Int | Add Expr Expr\n\nhelper : Int -> Int\nhelper n = n + 1\n";

const MAIN: &str = "use Syntax (Expr)\n\n\
                    eval : Expr -> Int\n\
                    eval (Expr.Lit n) = n\n\
                    eval (Expr.Add a b) = eval a + eval b\n\n\
                    secret : Int\n\
                    secret = 41\n\n\
                    main () = printInt (eval (Expr.Add (Expr.Lit 40) (Expr.Lit 2)))\n";

/// A package `App` of two modules, the root using the other, in `dir`.
fn app(dir: &Path) -> PathBuf {
    let app = dir.join("app");
    write(&app.join("Idyll.toml"), "[package]\nname = \"App\"\nversion = \"0.1.0\"\n");
    write(&app.join("src/Syntax.idl"), SYNTAX);
    write(&app.join("src/Main.idl"), MAIN);
    app
}

/// The package at `path`, read, and a session inside it.
fn inside(path: &Path) -> (live::Live, Session) {
    let (live, checked) = live::load(path, &OPTS).unwrap_or_else(|why| panic!("{why}"));
    assert!(!checked.has_errors(), "{}", errors(&checked));
    let session = Session::in_package(live.loaded.clone());
    (live, session)
}

fn errors(out: &Output) -> String {
    out.diagnostics.iter().map(|d| d.message.clone()).collect::<Vec<_>>().join("; ")
}

/// The type of an expression entered, checked only, with nothing said.
fn type_of(session: &mut Session, expr: &str) -> String {
    let out = session.enter_in(expr, &OPTS, Mode::Check).output;
    assert!(!out.has_errors(), "{expr}: {}", errors(&out));
    out.body_type.unwrap_or_else(|| panic!("{expr} has no type"))
}

/// Enter declarations, which must check, and what they define.
fn define(session: &mut Session, decls: &str) -> Vec<String> {
    let out = session.enter_in(decls, &OPTS, Mode::Lower).output;
    assert!(!out.has_errors(), "{decls}: {}", errors(&out));
    out.decls.iter().map(|(x, _)| x.clone()).collect()
}

#[test]
fn the_roots_definitions_and_its_modules_are_in_scope() {
    on_big_stack(|| {
        let dir = scratch("scope");
        let (_, mut session) = inside(&app(&dir));
        // the root's own, even what it does not export
        assert_eq!(type_of(&mut session, "secret"), "Int");
        assert_eq!(type_of(&mut session, "eval (Expr.Lit 3)"), "Int");
        // another module, by its name, as the root reaches it
        assert_eq!(type_of(&mut session, "Syntax.helper 1"), "Int");
        // and Std, as every package has it
        assert!(type_of(&mut session, "Std.Collections.List.reverse").ends_with("List a) -> List a"));
    })
}

/// A goal in the package worked on is a warning, as one entered is, so that
/// the REPL can be used to fill it; one in what it depends on is an error.
#[test]
fn a_goal_in_the_package_is_a_warning() {
    on_big_stack(|| {
        let dir = scratch("goals");
        let root = app(&dir);
        write(&root.join("src/Main.idl"), &MAIN.replace("secret = 41", "secret = ?later"));
        let (live, checked) = live::load(&root, &OPTS).unwrap_or_else(|why| panic!("{why}"));
        assert!(!checked.has_errors() && errors(&checked).contains("goal ?later"), "{}", errors(&checked));
        let mut session = Session::in_package(live.loaded.clone());
        assert_eq!(type_of(&mut session, "secret"), "Int");
        // a package that depends on it does not load
        let user = dir.join("user");
        write(&user.join("Idyll.toml"), "[package]\nname = \"User\"\nversion = \"0.1.0\"\n\n[dependencies]\nApp = { path = \"../app\" }\n");
        write(&user.join("src/Main.idl"), "one : Int\none = 1\n");
        match live::load(&user, &OPTS) {
            Ok((live, checked)) => assert!(!live.loaded.checks() && checked.has_errors(), "{}", errors(&checked)),
            Err(why) => assert!(why.to_string().contains("App does not compile"), "{why}"),
        }
    })
}

#[test]
fn a_definition_entered_is_kept_and_only_it_is_reported() {
    on_big_stack(|| {
        let dir = scratch("define");
        let (_, mut session) = inside(&app(&dir));
        assert_eq!(define(&mut session, "twice : Int -> Int\ntwice n = secret * n"), vec!["twice"]);
        assert_eq!(define(&mut session, "thrice n = twice n + n"), vec!["thrice"]);
        assert_eq!(type_of(&mut session, "thrice 2"), "Int");
        assert_eq!(session.entries().len(), 2);
        // `main` is defined, not run: an entry has to call it
        let out = session.enter_in("secret", &OPTS, Mode::Lower).output;
        assert!(!out.ran_main);
    })
}

#[test]
fn what_is_said_of_an_entry_points_into_it_and_not_into_the_package() {
    on_big_stack(|| {
        let dir = scratch("errors");
        let (_, mut session) = inside(&app(&dir));
        define(&mut session, "twice n = n * 2");
        let out = session.enter_in("twice nope", &OPTS, Mode::Check).output;
        assert_eq!(out.diagnostics.len(), 1, "{}", errors(&out));
        let shown = out.display("<interactive>", "", OPTS.style);
        // in the entry's own file, by its own lines
        assert!(shown.contains("<interactive>:1:7"), "{shown}");
        assert!(!shown.contains("Main.idl"), "{shown}");
    })
}

#[test]
fn a_package_read_again_keeps_what_still_checks_and_drops_the_rest() {
    on_big_stack(|| {
        let dir = scratch("reload");
        let app = app(&dir);
        let (live, mut session) = inside(&app);
        define(&mut session, "plusSecret n = secret + n");
        define(&mut session, "useHelper = Syntax.helper 1");
        assert!(live.changed().is_empty());

        // `secret` is a String now
        write(&app.join("src/Main.idl"), &MAIN.replace("secret : Int\nsecret = 41", "secret : String\nsecret = \"forty-one\""));
        assert_eq!(live.changed(), vec![app.join("src/Main.idl").canonicalize().unwrap()]);
        let (live, checked) = live::load(&app, &OPTS).unwrap();
        assert!(!checked.has_errors(), "{}", errors(&checked));
        let dropped = session.reload(Some(live.loaded.clone()), &OPTS);
        assert_eq!(dropped.len(), 1);
        assert_eq!(dropped[0].entry, "plusSecret n = secret + n");
        assert_eq!(session.entries(), ["useHelper = Syntax.helper 1"]);
        let _ = checked;
        assert_eq!(type_of(&mut session, "secret"), "String");
        assert_eq!(type_of(&mut session, "useHelper"), "Int");

        // a new function in another module is there to be used
        write(&app.join("src/Syntax.idl"), &format!("{SYNTAX}\nlater : Int\nlater = 7\n"));
        let (live, checked) = live::load(&app, &OPTS).unwrap();
        assert!(!checked.has_errors(), "{}", errors(&checked));
        let dropped = session.reload(Some(live.loaded.clone()), &OPTS);
        assert!(dropped.is_empty());
        assert_eq!(type_of(&mut session, "Syntax.later + useHelper"), "Int");
    })
}

#[test]
fn an_entry_can_define_again_what_the_package_defines() {
    on_big_stack(|| {
        let dir = scratch("redefine");
        let (_, mut session) = inside(&app(&dir));
        assert_eq!(define(&mut session, "secret : String\nsecret = \"told\""), vec!["secret"]);
        assert_eq!(type_of(&mut session, "secret"), "String");
        // what used the package's still has the package's
        assert_eq!(type_of(&mut session, "eval (Expr.Lit 1)"), "Int");
    })
}

#[test]
fn a_package_with_errors_says_what_they_are() {
    on_big_stack(|| {
        let dir = scratch("broken");
        let app = app(&dir);
        write(&app.join("src/Syntax.idl"), "helper n = n + nothing\n");
        let (_, checked) = live::load(&app, &OPTS).unwrap();
        assert!(checked.has_errors());
        assert!(errors(&checked).contains("nothing"), "{}", errors(&checked));
    })
}

#[test]
fn a_root_that_ends_in_an_expression_is_taken_without_it() {
    on_big_stack(|| {
        let dir = scratch("closing");
        let app = dir.join("closing");
        write(&app.join("src/Main.idl"), "double n = n * 2\n\ndouble 21\n");
        let (live, mut session) = inside(&app);
        assert_eq!(live.loaded.left_out().as_deref(), Some("double 21"));
        assert_eq!(type_of(&mut session, "double 2"), "Int");
        assert_eq!(define(&mut session, "quad n = double (double n)"), vec!["quad"]);
    })
}

#[test]
fn a_dependency_is_reached_as_the_root_reaches_it() {
    on_big_stack(|| {
        let dir = scratch("dependency");
        write(&dir.join("util/Idyll.toml"), "[package]\nname = \"Util\"\nversion = \"0.1.0\"\n");
        write(&dir.join("util/src/Lib.idl"), "@pub answer : Int\nanswer = 42\n");
        let app = dir.join("app");
        write(
            &app.join("Idyll.toml"),
            "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n[dependencies]\nUtil = { path = \"../util\" }\n",
        );
        write(&app.join("src/Main.idl"), "use Util (answer)\n\nhalf = answer / 2\n");
        let (_, mut session) = inside(&app);
        assert_eq!(type_of(&mut session, "answer + half"), "Int");
        assert_eq!(type_of(&mut session, "Util.answer"), "Int");
    })
}

#[test]
fn the_package_is_found_from_inside_it_and_nowhere_else() {
    let dir = scratch("find");
    let app = app(&dir);
    let root = app.canonicalize().unwrap();
    assert_eq!(live::find_root(&app), Some(root.clone()));
    assert_eq!(live::find_root(&app.join("src")), Some(root.clone()));
    assert_eq!(live::find_root(&app.join("src/Syntax.idl")), Some(root));
    let outside = scratch("nowhere");
    assert!(matches!(live::load(&outside, &OPTS), Err(Unread::NoPackage(_))));
    write(&dir.join("ws/Idyll.toml"), "[workspace]\nmembers = []\n");
    assert!(matches!(live::load(&dir.join("ws"), &OPTS), Err(Unread::Workspace(_))));
}

#[test]
fn a_change_to_any_file_of_the_package_is_noticed() {
    let dir = scratch("stamp");
    let app = app(&dir);
    let before = Stamp::of(&app);
    assert!(before.changes(&Stamp::of(&app)).is_empty());
    write(&app.join("src/Geometry/Shapes.idl"), "area w = w * w\n");
    let added = Stamp::of(&app);
    assert_eq!(before.changes(&added), vec![app.join("src/Geometry/Shapes.idl")]);
    std::fs::remove_file(app.join("src/Syntax.idl")).unwrap();
    assert_eq!(added.changes(&Stamp::of(&app)), vec![app.join("src/Syntax.idl")]);
    // what a build writes is not the package's
    write(&app.join("target/debug/x.idl"), "x = 1\n");
    write(&app.join("src/.hidden.idl"), "x = 1\n");
    assert!(added.changes(&Stamp::of(&app)).len() == 1);
}

/// Runs on Glade, as every entry does: needs `glade` (CI installs it).
#[test]
fn an_entry_runs_with_the_packages_definitions() {
    on_big_stack(|| {
        let dir = scratch("run");
        let (_, mut session) = inside(&app(&dir));
        let out = session.enter("eval (Expr.Add (Expr.Lit secret) (Expr.Lit 1))", &OPTS).output;
        assert!(!out.has_errors(), "{}", errors(&out));
        assert!(matches!(&out.evaluation, Some(Evaluation::Value(v)) if v == "42"), "{:?}", out.evaluation);
    })
}
