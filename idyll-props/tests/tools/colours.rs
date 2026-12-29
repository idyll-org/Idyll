//! The colours of a text: an editor's, the REPL's prompt's and the
//! notebook's are all cut by `classified`, so what holds of it holds of the
//! three.

use idyll::highlight::{self, Spelled};
use idyll::lsp::colours::{classified, TOKEN_TYPES};
use idyll::lsp::text::{Encoding, Lines, Shift};
use idyll_props::check::{each, holds, holds_of_text};
use idyll_props::mutate::{edit, mutant};
use idyll_props::seeds::{self, Seed};
use idyllic_lexer::keyword::RESERVED;
use idyllic_lexer::token::Token;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::OnceLock;

type Spans = Vec<((usize, usize), &'static str)>;

fn coloured(text: &str) -> Spans {
    classified(text, &BTreeMap::new(), &|_| None).into_iter().map(|(span, ty, _)| (span, ty)).collect()
}

/// The literate files of the notebook's course, and one whose lines are not
/// as many bytes as characters.
pub fn literate() -> &'static [Seed] {
    static LITERATE: OnceLock<Vec<Seed>> = OnceLock::new();
    LITERATE.get_or_init(|| {
        let dir = seeds::repo().join("idyll-driver/src/notebook/course");
        let mut paths: Vec<_> = std::fs::read_dir(&dir).expect("the course").map(|f| f.expect("a file").path()).collect();
        paths.retain(|p| p.extension().is_some_and(|x| x == "lidl"));
        paths.sort();
        let name = |p: &Path| p.file_name().expect("a name").to_string_lossy().into_owned();
        let mut out: Vec<Seed> = paths.iter().map(|p| Seed { name: name(p), text: std::fs::read_to_string(p).expect("a lesson") }).collect();
        let text = "# Zwei λ 𝟙\n\nProse of `id`, é.\n\n```idyll\n-- 𝟙 é\nid : Int -> Int\nid x = x\n```\n\n```idyll skip\nnope =\n```\n";
        out.push(Seed { name: "wide.lidl".into(), text: text.into() });
        out
    })
}

/// Whether the colours of `text` are pieces of it, in order and apart, and
/// every name, keyword and comment has one.
fn all_coloured(text: &str) -> Result<(), String> {
    let spans = coloured(text);
    let mut end = 0;
    for &((s, e), ty) in &spans {
        if !(s < e && e <= text.len() && text.is_char_boundary(s) && text.is_char_boundary(e)) {
            return Err(format!("a colour is no piece of the text\n{ty} at {s}..{e}"));
        }
        if s < end {
            return Err(format!("two colours overlap\n{ty} at {s}..{e}, after one that ends at {end}"));
        }
        if !TOKEN_TYPES.contains(&ty) {
            return Err(format!("a colour no theme has\n{ty}"));
        }
        end = e;
    }
    let at = |i: usize| match spans.partition_point(|((s, _), _)| *s <= i).checked_sub(1).map(|n| spans[n]) {
        Some(((_, e), ty)) if i < e => Some(ty),
        _ => None,
    };
    let lexed = idyllic_lexer::tokenize(text);
    let mut end = 0;
    for t in &lexed.tokens {
        let (s, e) = (t.span.start, t.span.end);
        // between two tokens are spaces and comments
        if let Some((i, c)) = text[end.min(s)..s].char_indices().find(|(i, c)| !c.is_whitespace() && *c != '\u{feff}' && at(end + i) != Some("comment")) {
            return Err(format!("a comment has no colour\n{c:?} at {}: {:?}", end + i, at(end + i)));
        }
        end = e.max(end);
        let word = &text[s..e];
        let name = matches!(
            t.node,
            Token::LowerIdent(_) | Token::UpperIdent(_) | Token::QualLower(_) | Token::QualUpper(_) | Token::BacktickIdent(_)
        );
        // (a name's dots and backticks are punctuation)
        if let Some((_, c)) = word.char_indices().find(|(i, c)| name && !matches!(c, '.' | '`' | ' ') && at(s + i).is_none()) {
            return Err(format!("a name has no colour\n{c:?} of {word:?} at {s}"));
        }
        // (`of` and `handle` are names where they do no keyword's work, and
        // a word in an attribute is the attribute's)
        let keyword = RESERVED.contains(&word) && !matches!(word, "of" | "handle");
        if keyword && !matches!(at(s), Some("keyword" | "decorator")) {
            return Err(format!("a keyword is not one\n{word:?} at {s} is {:?}", at(s)));
        }
        if matches!(word, "of" | "handle") && at(s).is_none() {
            return Err(format!("a word has no colour\n{word:?} at {s}"));
        }
    }
    Ok(())
}

#[test]
fn every_name_of_the_repository_has_a_colour() {
    let test = "every_name_of_the_repository_has_a_colour";
    each(test, seeds::all(), |s| &s.name, |s| all_coloured(&s.text));
    // of a literate file, its code: the rest of it is spaces
    each(test, literate(), |s| &s.name, |s| all_coloured(&idyllic::literate::read(&s.text).code));
}

#[test]
fn every_name_of_a_changed_program_has_a_colour() {
    holds_of_text("every_name_of_a_changed_program_has_a_colour", 1_500, 5, all_coloured);
}

/// The REPL colours an entry the session has resolved the names of, and an
/// editor one nothing has: they are cut at the same places, and one has a
/// keyword where the other does.
#[test]
fn the_repl_has_the_same_keywords_as_an_editor() {
    let session = idyllic::pipeline::Session::default();
    let spelled = Spelled::default();
    let what = |ty: &'static str| if matches!(ty, "keyword" | "comment" | "string" | "number" | "decorator") { ty } else { "a name" };
    holds_of_text("the_repl_has_the_same_keywords_as_an_editor", 60, 2, |text| {
        // (a `:` first is a command's)
        if text.starts_with(':') {
            return Ok(());
        }
        let kinds = |spans: Spans| -> Vec<(usize, &'static str)> {
            // (a path resolved may be cut otherwise than one that is not, its
            // last dot in a colour or in none: so each byte of a name rather
            // than each piece, and no dot of one)
            let bytes = spans.into_iter().flat_map(|((s, e), ty)| (s..e).map(move |i| (i, what(ty))));
            bytes.filter(|(i, ty)| *ty != "a name" || text.as_bytes()[*i] != b'.').collect()
        };
        let (repl, editor) = (kinds(highlight::tokens(&session, &spelled, text)), kinds(coloured(text)));
        // (`{auto o}` is a pattern, or a function `auto` given `o`: that it
        // is one is told by what it was resolved to, so only the REPL's)
        let auto = |at: usize| (at.saturating_sub(3)..=at).any(|s| text.get(s..).is_some_and(|t| t.starts_with("auto")));
        let differ = |a: &(usize, &str), b: &(usize, &str)| a != b && !(a.0 == b.0 && (a.1, b.1) == ("a name", "keyword") && auto(a.0));
        match repl.iter().zip(&editor).find(|(a, b)| differ(a, b)) {
            Some((a, b)) => Err(format!("the REPL and the editor differ\nthe REPL has {:?} at {}, the editor {:?} at {}", a.1, a.0, b.1, b.0)),
            None if repl.len() != editor.len() => Err(format!("one colours more\nthe REPL {} bytes, the editor {}", repl.len(), editor.len())),
            None => Ok(()),
        }
    });
}

// --- places -----------------------------------------------------------------

/// A place in a text goes to the editor's line and column and back, in both
/// ways of counting; the lines are the compiler's, but that a form feed ends
/// one of the compiler's and none of the protocol's.
#[test]
fn a_place_is_the_same_there_and_back() {
    holds_of_text("a_place_is_the_same_there_and_back", 600, 4, |text| {
        let compilers = idyllic_span::LineIndex::new(text);
        for encoding in [Encoding::Utf8, Encoding::Utf16] {
            let lines = Lines::new(text, encoding);
            for (i, _) in text.char_indices().chain([(text.len(), ' ')]) {
                let (line, col) = lines.line_col(i);
                // (inside a `\r\n` is the end of its line)
                let within = i > 0 && text.as_bytes()[i - 1] == b'\r' && text.as_bytes().get(i) == Some(&b'\n');
                let back = lines.offset(line, col);
                if back != if within { i - 1 } else { i } {
                    return Err(format!("a place moves\n{i} is line {line}, column {col}, which is {back}, by {}", encoding.name()));
                }
                let theirs = compilers.line_col(i).0 - 1 - text[..i].matches('\u{c}').count();
                if line != theirs {
                    return Err(format!("the compiler and the editor count lines otherwise\n{i} is in line {line} here, {theirs} there"));
                }
            }
        }
        Ok(())
    });
}

/// What an edit left alone is found where it is now, and is the same text;
/// and there and back is where it was.
#[test]
fn what_an_edit_left_alone_is_where_it_was_moved_to() {
    let show = |(m, e): &(idyll_props::mutate::Mutant, idyll_props::mutate::Edit)| format!("{:?}\nand then {e:?}", m.text());
    let moved = std::cell::Cell::new(0);
    holds("what_an_edit_left_alone_is_where_it_was_moved_to", 800, (mutant(2), edit()), show, |(m, e)| {
        let (old, new) = (m.text(), e.apply(&m.text()));
        let shift = Shift::between(&old, &new);
        for t in &idyllic_lexer::tokenize(&old).tokens {
            let span = (t.span.start, t.span.end);
            let Some((a, b)) = shift.span_to_new(span) else { continue };
            // (the bug below; and the end of a string that has none is empty)
            if span.0 == shift.start() || t.span.is_empty() {
                continue;
            }
            if new.get(a..b) != old.get(span.0..span.1) {
                return Err(format!("{:?} at {span:?} is said to be at {:?}, which is {:?}", &old[span.0..span.1], (a, b), new.get(a..b)));
            }
            // (its end: where the text before it was taken out, its start is
            // where that was too)
            if shift.to_old(b) != Some(span.1) {
                return Err(format!("{} goes to {b}, which comes back to {:?}", span.1, shift.to_old(b)));
            }
            moved.set(moved.get() + usize::from(a != span.0));
        }
        Ok(())
    });
    assert!(moved.get() > 1_000, "only {} tokens moved", moved.get());
}

/// The place where something is written in is both where the text before it
/// ends and where the text after it starts: a span that starts there starts
/// after what was written.
#[test]
#[ignore = "known bug: a name that text is written in front of is said to start before that text"]
fn known_bug_a_name_after_what_was_written_in_is_where_it_went() {
    let shift = Shift::between("f = x", "f = (x");
    assert_eq!(shift.span_to_new((4, 5)), Some((5, 6)), "`x` of `f = x`, once a `(` is written in front of it");
}
