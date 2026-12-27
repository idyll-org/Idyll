//! Whether every message in a pass's source is said by some program here. A
//! pass's errors are not all an enum's variants, and one kind may be said in
//! several ways; but each way is a string in the source.

use idyll_props::seeds::repo;

/// A string literal of a source file: its text, and its line.
struct Literal {
    text: String,
    line: usize,
    /// the source just before it
    before: String,
}

/// The string literals of Rust code, comments and characters passed over.
fn literals(code: &str) -> Vec<Literal> {
    let chars: Vec<char> = code.chars().collect();
    let at = |i: usize| chars.get(i).copied().unwrap_or('\0');
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        match at(i) {
            '/' if at(i + 1) == '/' => {
                while i < chars.len() && at(i) != '\n' {
                    i += 1;
                }
            }
            // `'x'`, `'\n'`, `'\''`; and not a lifetime, `'t`
            '\'' if at(i + 1) == '\\' => {
                i += 3;
                while at(i) != '\'' && i < chars.len() {
                    i += 1;
                }
                i += 1;
            }
            '\'' if at(i + 2) == '\'' => i += 3,
            '"' => {
                let start = i;
                let mut text = String::new();
                i += 1;
                while i < chars.len() && at(i) != '"' {
                    if at(i) != '\\' {
                        text.push(at(i));
                        i += 1;
                        continue;
                    }
                    match at(i + 1) {
                        'n' => text.push('\n'),
                        // the next line goes on where this one stops
                        '\n' => {
                            while at(i + 2).is_whitespace() {
                                i += 1;
                            }
                        }
                        c => text.push(c),
                    }
                    i += 2;
                }
                i += 1;
                let before: String = chars[start.saturating_sub(24)..start].iter().collect();
                let line = chars[..start].iter().filter(|c| **c == '\n').count() + 1;
                out.push(Literal { text, line, before });
            }
            _ => i += 1,
        }
    }
    out
}

/// The text of a `format!` string's line between its `{..}`s, in order.
fn pieces(line: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        let doubled = chars.peek() == Some(&c);
        match c {
            '{' | '}' if doubled => {
                chars.next();
                out.last_mut().expect("one").push(c);
            }
            '{' => {
                while chars.next().is_some_and(|c| c != '}') {}
                out.push(String::new());
            }
            c => out.last_mut().expect("one").push(c),
        }
    }
    out
}

/// Whether `line` has all of `pieces`, one after another.
fn has(line: &str, pieces: &[String]) -> bool {
    let mut rest = line;
    pieces.iter().all(|p| match rest.find(p.trim_end()) {
        Some(at) => {
            rest = &rest[at + p.trim_end().len()..];
            true
        }
        None => false,
    })
}

/// Every message of `sources` is said in `drawn`: each string literal of two
/// words or more that is not what a panic says, or a name of what the parser
/// wants. (`not_said` are those that are not, each with why; `part`, what the
/// part of the source to look at starts and ends with.) A literal is looked
/// for a line at a time, and as it is written if it is no `format!`'s. How
/// many were looked for is the answer, for a test to say it was enough.
pub fn all_said(sources: &[&str], part: Option<(&str, &str)>, drawn: &[&str], not_said: &[(&str, &str)]) -> usize {
    // (not the program's own lines, `12 | f x = x`, which are no message)
    let program = |l: &&str| l.split_once(" | ").is_some_and(|(n, _)| !n.trim().is_empty() && n.trim().bytes().all(|b| b.is_ascii_digit())) || l.starts_with("| ");
    let lines: Vec<&str> = drawn.iter().flat_map(|d| d.lines()).filter(|l| !program(l)).collect();
    let said = |text: &str| text.lines().all(|l| lines.iter().any(|d| d.contains(l.trim_end()) || has(d, &pieces(l))));
    let (mut looked, mut wrong, mut used) = (0, Vec::new(), vec![false; not_said.len()]);
    for source in sources {
        let code = std::fs::read_to_string(repo().join(source)).expect("a source file").replace("\r\n", "\n");
        // (its own tests are at its end)
        let code = code.split("#[cfg(test)]\nmod ").next().unwrap_or_default();
        let (from, code) = match part {
            None => (0, code),
            Some((start, end)) => {
                let from = code.find(start).unwrap_or_else(|| panic!("{source} has no {start:?} any more"));
                let to = code[from..].find(end).map_or(code.len(), |n| from + n);
                (code[..from].matches('\n').count(), &code[from..to])
            }
        };
        for l in literals(code) {
            let aside = [".expect(", "unreachable!(", "panic!(", ".labelled("].iter().any(|b| l.before.ends_with(b));
            if aside || !l.text.trim().contains(' ') {
                continue;
            }
            looked += 1;
            let known = not_said.iter().position(|(text, _)| l.text.contains(text));
            match (said(&l.text), known) {
                (true, None) => {}
                (false, Some(k)) => used[k] = true,
                (false, None) => wrong.push(format!("no program is told, of {source}:{}:\n  {:?}", from + l.line, l.text)),
                (true, Some(_)) => wrong.push(format!("a program is told {:?}, which is among what none is", l.text)),
            }
        }
    }
    wrong.extend(not_said.iter().zip(used).filter(|(_, used)| !used).map(|((text, _), _)| format!("{text:?} is not in the source any more")));
    assert!(wrong.is_empty(), "write the smallest program that is told each of these, or say why there is none:\n\n{}", wrong.join("\n"));
    looked
}
