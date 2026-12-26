//! Code and what it came to, painted for the notebook's screen in the
//! theme's colours (see [`crate::highlight::Theme`]): a cell's code by the
//! tokens the worker sent for it, and a line an entry said, `42 : Int` or
//! `double : Int -> Int`, as the line REPL paints it, its type by the
//! highlighter's own classifier.

use super::worker::Token;
use crate::highlight::Theme;
use ratatui::style::{Color, Style};
use ratatui::text::Span;
use std::sync::OnceLock;

/// The style the theme paints a token type in: nothing for what it leaves
/// the terminal's colour (operators, punctuation).
pub fn token_style(ty: &str) -> Style {
    Theme::detect().paint(ty).map_or_else(Style::default, |p| {
        let style = Style::new().fg(Color::Rgb(p.rgb.0, p.rgb.1, p.rgb.2));
        if p.bold { style.bold() } else { style }
    })
}

/// `text`, one line, each token in it painted: tokens in order, one over an
/// earlier one, or not on characters of `text`, left out.
pub fn coloured(text: &str, tokens: &[Token]) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    let mut at = 0;
    for &((s, e), ty) in tokens {
        let e = e.min(text.len());
        if s < at || s >= e || !text.is_char_boundary(s) || !text.is_char_boundary(e) {
            continue;
        }
        spans.push(Span::raw(text[at..s].to_string()));
        spans.push(Span::styled(text[s..e].to_string(), token_style(ty)));
        at = e;
    }
    if at < text.len() {
        spans.push(Span::raw(text[at..].to_string()));
    }
    spans
}

/// A line an entry said, painted when it is `what : type`: a name declared
/// as the name of what it is, any other value's literals and constructors
/// as they are, and the type as a type. Any other line (what was printed,
/// an error, a line of one) is as it was.
pub fn said(line: &str) -> Vec<Span<'static>> {
    let theme = Theme::detect();
    // (a type, `Int`, is said with its type alone, as `:t` says it)
    let typed = line.strip_prefix(": ").map(|ty| [vec![(": ".to_string(), None)], tokens_of(&theme.type_text(ty))].concat());
    let mut out = match (typed, colon(line).filter(|_| !line.starts_with(char::is_whitespace))) {
        (Some(out), _) => out,
        (None, Some(at)) => what_and_type(&line[..at], &line[at + 3..]),
        (None, None) => return vec![Span::raw(line.to_string())],
    };
    // (the classifier's text is the line's: should it not be, the line is
    // shown as it was)
    if out.iter().map(|(t, _)| t.as_str()).collect::<String>() != line {
        out = vec![(line.to_string(), None)];
    }
    out.into_iter().map(|(text, ty)| ty.map_or_else(|| Span::raw(text.clone()), |ty| Span::styled(text.clone(), token_style(ty)))).collect()
}

/// `what : ty`, painted: see [`said`].
fn what_and_type(what: &str, ty: &str) -> Vec<(String, Option<&'static str>)> {
    let theme = Theme::detect();
    if named(what) {
        tokens_of(&theme.signature(what, ty))
    } else {
        // (a capitalised word in a value is a constructor, unless what it
        // is is a type)
        let mut value = tokens_of(&theme.type_text(what));
        if !ty.rsplit("->").next().is_some_and(|last| last.trim_start().starts_with("Type")) {
            for (_, ty) in &mut value {
                if *ty == Some("type") {
                    *ty = Some("enumMember");
                }
            }
        }
        value.push((" : ".to_string(), None));
        value.extend(tokens_of(&theme.type_text(ty)));
        value
    }
}

/// Where the ` : ` between what a line says and its type is: the first not
/// in brackets, a string or a character.
fn colon(line: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut chars = line.char_indices();
    let mut before = ' ';
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => {
                while let Some((_, c)) = chars.next() {
                    match c {
                        '\\' => {
                            chars.next();
                        }
                        '"' => break,
                        _ => {}
                    }
                }
            }
            // (a prime after a name is part of it: `x'`)
            '\'' if !word(before) => {
                while let Some((_, c)) = chars.next() {
                    match c {
                        '\\' => {
                            chars.next();
                        }
                        '\'' => break,
                        _ => {}
                    }
                }
            }
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            ' ' if depth == 0 && line[i..].starts_with(" : ") => return Some(i),
            _ => {}
        }
        before = c;
    }
    None
}

fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '\''
}

/// Whether what a line says is a name declared: `double`, or an operator
/// in brackets, `(<+>)`.
fn named(what: &str) -> bool {
    let bare = what.starts_with(|c: char| c.is_lowercase() || c == '_') && what.chars().all(word);
    let operator = what.len() > 2 && what.starts_with('(') && what.ends_with(')') && !what.contains(char::is_whitespace);
    bare || operator
}

/// The theme's painted text read back: each stretch, and the token type it
/// was painted as, if any.
fn tokens_of(painted: &str) -> Vec<(String, Option<&'static str>)> {
    let mut out = Vec::new();
    let mut pieces = painted.split("\x1b[");
    if let Some(first) = pieces.next().filter(|p| !p.is_empty()) {
        out.push((first.to_string(), None));
    }
    for piece in pieces {
        let Some((params, text)) = piece.split_once('m') else { continue };
        let ty = if params == "0" { None } else { escapes().iter().find(|(e, _)| e == params).map(|&(_, ty)| ty) };
        if !text.is_empty() {
            out.push((text.to_string(), ty));
        }
    }
    out
}

/// What the theme writes before a stretch of each token type it paints,
/// the first type for an escape two types share.
fn escapes() -> &'static [(String, &'static str)] {
    // the language server's token types (`type` before those that may
    // share its colour)
    const TYPES: &[&str] = &[
        "type", "keyword", "function", "variable", "parameter", "enumMember", "string", "number", "decorator", "interface",
        "typeParameter", "namespace", "property", "method", "event", "macro", "boolean", "comment",
    ];
    static ESCAPES: OnceLock<Vec<(String, &'static str)>> = OnceLock::new();
    ESCAPES.get_or_init(|| {
        let theme = Theme::detect();
        TYPES
            .iter()
            .filter_map(|&ty| {
                let painted = theme.colour("x", &[((0, 1), ty)]);
                let escape = painted.strip_prefix("\x1b[")?.strip_suffix("mx\x1b[0m")?;
                Some((escape.to_string(), ty))
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each stretch of a painted line that is painted, and the colour.
    fn painted(spans: &[Span<'static>]) -> Vec<(String, Option<Color>)> {
        spans.iter().filter(|s| s.style.fg.is_some()).map(|s| (s.content.to_string(), s.style.fg)).collect()
    }

    fn fg(ty: &str) -> Option<Color> {
        token_style(ty).fg
    }

    #[test]
    fn a_value_and_its_type_are_painted() {
        let got = said("42 : Int");
        assert_eq!(got.iter().map(|s| s.content.as_ref()).collect::<String>(), "42 : Int");
        assert_eq!(painted(&got), vec![("42".into(), fg("number")), ("Int".into(), fg("type"))]);
        let got = painted(&said("Just \"a : b\" : Maybe String"));
        assert!(got.contains(&("Just".into(), fg("enumMember"))), "a constructor: {got:?}");
        assert!(got.contains(&("\"a : b\"".into(), fg("string"))), "the string whole: {got:?}");
        assert!(got.contains(&("Maybe".into(), fg("type"))) && got.contains(&("String".into(), fg("type"))), "{got:?}");
        // a type is said with its type alone, as `:t` says it
        let got = said(": List Int");
        assert_eq!(got.iter().map(|s| s.content.as_ref()).collect::<String>(), ": List Int");
        assert_eq!(painted(&got), vec![("List".into(), fg("type")), ("Int".into(), fg("type"))]);
    }

    #[test]
    fn a_name_declared_is_painted_as_what_it_is() {
        let got = painted(&said("double : Int -> Int"));
        assert_eq!(got.first(), Some(&("double".into(), fg("function"))), "{got:?}");
        assert!(got.contains(&("Int".into(), fg("type"))), "{got:?}");
        let got = painted(&said("half : (n : [1] Int) -> Int"));
        assert_eq!(got.first(), Some(&("half".into(), fg("function"))), "the first ` : ` only: {got:?}");
        let got = painted(&said("answer : Int"));
        assert_eq!(got.first(), Some(&("answer".into(), fg("variable"))), "{got:?}");
        let got = painted(&said("Pair : Type -> Type 1"));
        assert_eq!(got.first(), Some(&("Pair".into(), fg("type"))), "a type declared: {got:?}");
    }

    #[test]
    fn a_line_that_is_not_a_value_and_its_type_is_left_as_it_is() {
        for line in ["error: name not in scope: x", "  at 1:9", "hello", "Total: 5"] {
            assert!(painted(&said(line)).is_empty(), "{line}: {:?}", said(line));
        }
    }
}
