//! A program changed at random: a few of its tokens dropped, doubled, moved
//! or replaced, a line indented otherwise, a piece of another program put in.
//! What is left is close to a program, which is where a parser, a layout or a
//! formatter goes wrong: text that is random from the start is refused at its
//! first token.

use crate::seeds::{self, Seed};
use proptest::prelude::*;

/// One change. A place in the text is a number of any size, taken modulo how
/// many there are when the change is made, so that every edit means something
/// in every text, and shrinking one leaves one that does.
#[derive(Debug, Clone)]
pub enum Edit {
    /// So many tokens left out, from one on.
    Drop { at: usize, len: usize },
    /// So many tokens written twice.
    Double { at: usize, len: usize },
    /// Two tokens exchanged.
    Swap { a: usize, b: usize },
    /// Something written before a token.
    Insert { at: usize, what: usize },
    /// Something written in place of a token.
    Replace { at: usize, what: usize },
    /// A piece of another program written before a token.
    Splice { at: usize, from: usize, start: usize, len: usize },
    /// A line indented by more or less.
    Indent { line: usize, by: i8 },
    /// A line and the ones after it indented by more or less.
    Shift { line: usize, lines: usize, by: i8 },
    /// A line joined to the one before it.
    Join { line: usize },
    /// A line broken before a token.
    Break { at: usize, indent: usize },
}

/// What is written in: every keyword and bracket, and the characters that
/// have been read wrongly before.
const WORDS: &[&str] = &[
    "let", "in", "case", "of", "where", "if", "then", "else", "handle", "with", "return", "data", "record", "effect", "trait",
    "instance", "module", "use", "macro", "codata", "cocase", "as", "forall", "infixl 6 +++", "@pub", "@derive(Debug)", "@allow(\"guards\")",
    "@terminating", "(", ")", "[", "]", "{", "}", "#[", ",", ";", ":", "=", "->", "=>", "<-", "\\", "|", "|>", "<|", "::", "..", ".", "_", "?",
    "?hole", "!", "@", "$", "`f`", "+", "-", "*", "==", "&&", "||", "<>", "0", "-1", "42", "1.5", "1e400", "0x7fffffffffffffff",
    "9223372036854775808", "200u8", "'a'", "'\\n'", "\"\"", "\"s\"", "\"${x}\"", "\"${\"${y}\"}\"", "\"unterminated", "\"${", "${", "'", "\\u{202e}",
    "x", "f", "Type", "Int", "T", "Nat.S", "Std.Bool.not", "[0]", "[1] ", "(x : Int)", "{a : Type}", "()", "-- a comment\n", "--", "{- block -}",
    "\n", "\n\n", "  ", "\t", "\r\n", "\r", "\u{c}", "é", "λ", "𝟙", "\u{200b}", "\u{202e}", "\u{feff}", "\0",
];

/// A program and what is done to it.
#[derive(Debug, Clone)]
pub struct Mutant {
    pub seed: usize,
    pub edits: Vec<Edit>,
}

impl Mutant {
    /// The program it starts from.
    pub fn seed(&self) -> &'static Seed {
        let seeds = seeds::short();
        &seeds[self.seed % seeds.len()]
    }

    /// The text it comes to.
    pub fn text(&self) -> String {
        self.edits.iter().fold(self.seed().text.clone(), |text, edit| edit.apply(&text))
    }
}

/// A program of the corpora or a file of the repository, with at most `most`
/// changes made to it; none is the first thing one shrinks to.
pub fn mutant(most: usize) -> impl Strategy<Value = Mutant> {
    (any::<prop::sample::Index>(), prop::collection::vec(edit(), 0..=most))
        .prop_map(|(seed, edits)| Mutant { seed: seed.index(seeds::short().len()), edits })
}

/// Any one change.
pub fn edit() -> impl Strategy<Value = Edit> {
    let place = 0usize..100_000;
    let what = 0..WORDS.len();
    prop_oneof![
        4 => (place.clone(), 1usize..4).prop_map(|(at, len)| Edit::Drop { at, len }),
        2 => (place.clone(), 1usize..6).prop_map(|(at, len)| Edit::Double { at, len }),
        2 => (place.clone(), place.clone()).prop_map(|(a, b)| Edit::Swap { a, b }),
        4 => (place.clone(), what.clone()).prop_map(|(at, what)| Edit::Insert { at, what }),
        3 => (place.clone(), what).prop_map(|(at, what)| Edit::Replace { at, what }),
        2 => (place.clone(), place.clone(), place.clone(), 1usize..12).prop_map(|(at, from, start, len)| Edit::Splice { at, from, start, len }),
        3 => (place.clone(), -4i8..=4).prop_map(|(line, by)| Edit::Indent { line, by }),
        3 => (place.clone(), 1usize..8, -4i8..=4).prop_map(|(line, lines, by)| Edit::Shift { line, lines, by }),
        2 => place.clone().prop_map(|line| Edit::Join { line }),
        3 => (place, 0usize..12).prop_map(|(at, indent)| Edit::Break { at, indent }),
    ]
}

/// Where the tokens of `text` are (comments and what is no token are not
/// among them).
fn spans(text: &str) -> Vec<(usize, usize)> {
    let lexed = idyllic_lexer::tokenize(text);
    let whole = |at: usize| text.is_char_boundary(at);
    lexed.tokens.iter().map(|t| (t.span.start, t.span.end)).filter(|&(s, e)| s < e && whole(s) && whole(e)).collect()
}

/// The bytes tokens `at..at + len` cover.
fn covering(text: &str, at: usize, len: usize) -> Option<(usize, usize)> {
    let spans = spans(text);
    let first = at.checked_rem(spans.len())?;
    let last = (first + len.max(1) - 1).min(spans.len() - 1);
    Some((spans[first].0, spans[last].1.max(spans[first].0)))
}

fn indented(line: &str, by: i8) -> String {
    let body = line.trim_start_matches(' ');
    let width = line.len() - body.len();
    " ".repeat(width.saturating_add_signed(by.into())) + body
}

impl Edit {
    pub fn apply(&self, text: &str) -> String {
        let put = |s: usize, e: usize, what: &str| format!("{}{what}{}", &text[..s], &text[e..]);
        let done = match *self {
            Edit::Drop { at, len } => covering(text, at, len).map(|(s, e)| put(s, e, "")),
            Edit::Double { at, len } => covering(text, at, len).map(|(s, e)| put(s, s, &format!("{} ", &text[s..e]))),
            Edit::Swap { a, b } => covering(text, a, 1).zip(covering(text, b, 1)).and_then(|(x, y)| {
                let (x, y) = if x <= y { (x, y) } else { (y, x) };
                (x.1 <= y.0).then(|| format!("{}{}{}{}{}", &text[..x.0], &text[y.0..y.1], &text[x.1..y.0], &text[x.0..x.1], &text[y.1..]))
            }),
            Edit::Insert { at, what } => covering(text, at, 1).map(|(s, _)| put(s, s, &format!("{} ", WORDS[what % WORDS.len()]))),
            Edit::Replace { at, what } => covering(text, at, 1).map(|(s, e)| put(s, e, WORDS[what % WORDS.len()])),
            Edit::Splice { at, from, start, len } => {
                let other = &seeds::short()[from % seeds::short().len()].text;
                covering(text, at, 1).zip(covering(other, start, len)).map(|((s, _), (from, to))| put(s, s, &format!("{} ", &other[from..to])))
            }
            Edit::Indent { line, by } => Some(shifted(text, line, 1, by)),
            Edit::Shift { line, lines, by } => Some(shifted(text, line, lines, by)),
            Edit::Join { line } => {
                let breaks: Vec<usize> = text.match_indices('\n').map(|(at, _)| at).collect();
                line.checked_rem(breaks.len()).map(|i| put(breaks[i], breaks[i] + 1, " "))
            }
            Edit::Break { at, indent } => covering(text, at, 1).map(|(s, _)| put(s, s, &format!("\n{}", " ".repeat(indent)))),
        };
        done.unwrap_or_else(|| text.to_string())
    }
}

/// `text` with `lines` of its lines, from one on, indented by more or less.
fn shifted(text: &str, line: usize, lines: usize, by: i8) -> String {
    let all: Vec<&str> = text.split('\n').collect();
    let first = line % all.len();
    let there = |i: usize| i >= first && i < first + lines;
    all.iter().enumerate().map(|(i, l)| if there(i) && !l.is_empty() { indented(l, by) } else { l.to_string() }).collect::<Vec<_>>().join("\n")
}

/// `text` made smaller while `fails` still says so: lines left out, then
/// tokens, a half of them at a time down to one.
pub fn minimized(text: &str, fails: impl Fn(&str) -> bool) -> String {
    let mut best = text.to_string();
    let mut tries = 0;
    loop {
        let before = best.len();
        let lines = |t: &str| {
            let mut out = Vec::new();
            let mut at = 0;
            for l in t.split_inclusive('\n') {
                out.push((at, at + l.len()));
                at += l.len();
            }
            out
        };
        for pieces in [&lines as &dyn Fn(&str) -> Vec<(usize, usize)>, &spans] {
            let mut size = pieces(&best).len().max(1);
            while size > 0 {
                let mut at = 0;
                loop {
                    let all = pieces(&best);
                    if at >= all.len() || tries > 5_000 {
                        break;
                    }
                    let (from, to) = (all[at].0, all[(at + size - 1).min(all.len() - 1)].1);
                    let smaller = format!("{}{}", &best[..from], &best[to..]);
                    tries += 1;
                    if smaller.len() < best.len() && fails(&smaller) {
                        best = smaller;
                    } else {
                        at += size;
                    }
                }
                size /= 2;
            }
        }
        if best.len() == before || tries > 5_000 {
            return best;
        }
    }
}
