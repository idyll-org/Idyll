//! What holds of the lexer, the layout, the parser, the formatter and the
//! linter on any text: programs, and programs changed at random.

use idyll_props::check::{each, holds_of_text, Looked};
use idyll_props::read::{first_difference, front, syntax, tokens, Front};
use idyll_props::seeds;
use idyllic_diagnostics::{render, Diagnostic, OutputStyle};
use idyllic_lint::{fix, lint, Config, NoFacts};
use idyllic_span::Span;

/// Whether `span` is a piece of `src`: in it, and cutting no character.
fn piece(src: &str, span: Span) -> bool {
    span.start <= span.end && span.end <= src.len() && src.is_char_boundary(span.start) && src.is_char_boundary(span.end)
}

fn placed(src: &str, said: &[Diagnostic]) -> Result<(), String> {
    for d in said {
        for l in &d.labels {
            if !piece(src, l.span) {
                return Err(format!("a label is no piece of the source\n{} at {:?}", d.message, l.span));
            }
        }
    }
    Ok(())
}

/// Whatever the text, each pass says what is wrong with it and goes on: none
/// panics, every token and every label is a piece of the text, and what is
/// said can be shown.
#[test]
fn no_text_stops_the_front_end() {
    holds_of_text("no_text_stops_the_front_end", 3_000, 6, |src| {
        let Front { lexed, tokens, diagnostics } = front(src);
        let mut before = 0;
        for t in &lexed.tokens {
            if !piece(src, t.span) {
                return Err(format!("a token is no piece of the source\n{:?} at {:?}", t.node, t.span));
            }
            if t.span.start < before {
                return Err(format!("tokens overlap\n{:?} at {:?} starts before {before}", t.node, t.span));
            }
            before = t.span.end;
        }
        for t in &tokens {
            if !piece(src, t.span) {
                return Err(format!("a laid-out token is no piece of the source\n{:?} at {:?}", t.node, t.span));
            }
        }
        placed(src, &diagnostics)?;
        render(&diagnostics, "a.idl", src, OutputStyle::PLAIN);
        let laid = idyllic_layout::layout(&idyllic_span::LineIndex::new(src), &lexed.tokens);
        idyllic_format::tree::read_lossy(src, &lexed, &laid);
        placed(src, &lint(src, &NoFacts, &Config::default()).diagnostics)
    });
}

/// The comments of `src`, in order (a byte order mark before the first is
/// none, and no part of it).
fn comments(src: &str) -> Vec<String> {
    let blank = |c: char| c.is_whitespace() || c == '\u{feff}';
    let lexed = idyllic_lexer::tokenize(src);
    let mut out = Vec::new();
    let mut at = 0;
    let gaps = lexed.tokens.iter().map(|t| (t.span.start, t.span.end)).chain([(src.len(), src.len())]);
    for (start, end) in gaps {
        for line in src.get(at..start).unwrap_or("").lines().map(|l| l.trim_matches(blank)).filter(|l| !l.is_empty()) {
            out.push(line.to_string());
        }
        at = at.max(end);
    }
    out
}

/// Setting a program out gives the same program, with every comment it had;
/// `None` for one that cannot be, as it has errors.
fn set_out(src: &str) -> Result<Option<String>, String> {
    let Ok(once) = idyllic_format::format(src) else { return Ok(None) };
    let same = |what: &str, a: &str, b: &str| if a == b { Ok(()) } else { Err(format!("{what}\n{}\n{once:?}", first_difference(a, b))) };
    match (syntax(src), syntax(&once)) {
        (Some(a), Some(b)) => same("set out, it is another program", &a, &b)?,
        // (one that calls macros, which the parser alone cannot read)
        (None, _) => same("set out, it is other tokens", &tokens(src), &tokens(&once))?,
        (Some(_), None) => return Err(format!("set out, it does not parse\n{once:?}")),
    }
    if comments(src) != comments(&once) {
        return Err(format!("set out, its comments are others\n{:?}\n{:?}", comments(src), comments(&once)));
    }
    Ok(Some(once))
}

/// `src` set out twice, if it can be: once, and that again, which is the
/// same program too.
fn twice(src: &str) -> Result<Option<(String, String)>, String> {
    let Some(once) = set_out(src)? else { return Ok(None) };
    match set_out(&once)? {
        Some(again) => Ok(Some((once, again))),
        None => Err(format!("set out, it cannot be set out again\n{once:?}")),
    }
}

/// The two ways setting a program out again is known to change it
/// ([`known_bug_setting_out_again_changes_nothing`]).
fn known_to_drift(once: &str, again: &str) -> bool {
    // the lines after the first of something it leaves as it was written move
    // again, and nothing else does
    let but_for_indentation = once.lines().map(str::trim_start).eq(again.lines().map(str::trim_start));
    // what is too long for a line only for the spaces in it is now on fewer
    let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let joined = words(once) == words(again) && again.lines().count() < once.lines().count();
    but_for_indentation || joined
}

#[test]
fn setting_a_changed_program_out_keeps_it() {
    let (looked, kept) = (Looked::default(), Looked::default());
    holds_of_text("setting_a_changed_program_out_keeps_it", 6_000, 4, |src| {
        let Some((once, again)) = twice(src)? else { return Ok(()) };
        looked.at_one();
        if idyllic_format::format_keeping(src).is_ok_and(|(_, kept)| !kept.is_empty()) {
            kept.at_one();
        }
        if once != again && !known_to_drift(&once, &again) {
            return Err(format!("set out again, it changes\n{once:?}\n{again:?}"));
        }
        Ok(())
    });
    looked.at_least("setting_a_changed_program_out_keeps_it", 1_500);
    // What the formatter would print as something else it keeps as it was
    // written, so a rule of its that went wrong would show here alone. A
    // changed program is kept now and then (an arrow on a line of its own,
    // in a file whose first line is indented); the corpora's never are.
    assert!(kept.count() * 100 <= looked.count(), "{} of {} programs have an item kept as it was written", kept.count(), looked.count());
}

const LAMBDA: &str = "(f   (n    ) (\\s -> Std.String.byteLength )      ( ) g   2.5 Float (  ), open go (Ex.Ex Float \n         (Obj.Obj 2.5 (\\x -> if x > 1.0 then 9 else 0))) go (Ex.Ex String (Obj.Obj \"abc\" (\\s ->  s))))";

#[test]
#[ignore = "known bug: a line after the first of what the formatter keeps as it was written moves each time (the audit's FZ-7), and a `let` or a function is joined the second time"]
fn known_bug_setting_out_again_changes_nothing() {
    for src in ["x : Int\n     y\n", "f : {a : Type\n  } -> Int\n", "let x  = 1 \n    in x", LAMBDA] {
        let (once, again) = twice(src).unwrap().expect("it is set out");
        assert_eq!(once, again, "{src:?}");
    }
    holds_of_text("known_bug_setting_out_again_changes_nothing", 6_000, 4, |src| match twice(src)? {
        Some((once, again)) if once != again => Err(format!("set out again, it changes\n{once:?}\n{again:?}")),
        _ => Ok(()),
    });
}

/// Most of the programs there are parse, and were looked at. (The count does
/// not grow with the cases: each program is one.)
fn assert_parsed(looked: &Looked, test: &str) {
    looked.at_least_in_all(test, 950);
}

/// However its lines end, and with a byte order mark before them, a program
/// is the same program.
#[test]
fn line_ends_do_not_change_a_program() {
    let looked = Looked::default();
    each("line_ends_do_not_change_a_program", seeds::all(), |s| &s.name, |s| {
        let plain = syntax(&s.text);
        for (how, text) in [
            ("ended by \\r\\n", s.text.replace('\n', "\r\n")),
            ("ended by \\r", s.text.replace('\n', "\r")),
            ("after a byte order mark", format!("\u{feff}{}", s.text)),
            ("with no last line end", s.text.trim_end_matches('\n').to_string()),
        ] {
            let read = syntax(&text);
            if read != plain {
                return Err(format!("{how}, {}", first_difference(plain.as_deref().unwrap_or("(error)"), read.as_deref().unwrap_or("(error)"))));
            }
        }
        // (one that does not parse has not to parse the other ways either)
        if plain.is_some() {
            looked.at_one();
        }
        Ok(())
    });
    assert_parsed(&looked, "line_ends_do_not_change_a_program");
}

/// Blank lines and comments between a program's items do not change it.
#[test]
fn what_is_between_items_does_not_change_a_program() {
    let looked = Looked::default();
    each("what_is_between_items_does_not_change_a_program", seeds::all(), |s| &s.name, |s| {
        // (a string or a macro's tokens may hold a line that looks like an
        // item's first, so only where the text around it is an item's)
        let Some(plain) = syntax(&s.text) else { return Ok(()) };
        looked.at_one();
        let starts_an_item = |l: &str| l.starts_with(|c: char| c.is_ascii_alphabetic() || c == '@');
        for (how, between) in [("blank lines", "\n\n"), ("a comment", "-- a comment\n"), ("an indented comment", "\n      -- let x = (\n\n"), ("spaces", "   \n")] {
            let text: String = s.text.split_inclusive('\n').map(|l| if starts_an_item(l) { format!("{between}{l}") } else { l.to_string() }).collect();
            let read = syntax(&text).unwrap_or("(error)".into());
            if read != plain {
                return Err(format!("with {how} between its items, {}", first_difference(&plain, &read)));
            }
        }
        Ok(())
    });
    assert_parsed(&looked, "what_is_between_items_does_not_change_a_program");
}

/// Fixing what the linter finds comes to an end, in a program that still
/// parses.
#[test]
fn lint_fixes_come_to_an_end() {
    let looked = Looked::default();
    holds_of_text("lint_fixes_come_to_an_end", 2_000, 2, |src| {
        for unsafe_too in [false, true] {
            let mut text = src.to_string();
            for round in 0.. {
                let found = lint(&text, &NoFacts, &Config::default());
                let fixes = fix::chosen(&found.diagnostics, unsafe_too);
                if fixes.is_empty() {
                    break;
                }
                // (what cannot be read once fixed is left as it was)
                let Ok(fixed) = idyllic_lint::fixed(&text, &fixes) else { break };
                if fixed.text == text || round > 20 {
                    return Err(format!("fixes do not end\n{text:?}"));
                }
                looked.at_one();
                if syntax(&text).is_some() && syntax(&fixed.text).is_none() {
                    return Err(format!("fixed, it does not parse\n{:?}", fixed.text));
                }
                text = fixed.text;
            }
        }
        Ok(())
    });
    looked.at_least("lint_fixes_come_to_an_end", 450);
}
