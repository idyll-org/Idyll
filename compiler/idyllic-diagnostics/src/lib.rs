//! One diagnostic type for every pass, rendered through [ariadne].
//!
//! Each pass produces plain [`Diagnostic`] values — a severity, a headline, a
//! few labelled spans and optional help — and never touches ariadne itself.
//! [`render`] turns the whole batch into text once, against the source, so all
//! passes look the same and the terminal-capability decisions live in exactly
//! one place ([`OutputStyle`]).

use idyllic_span::{SourceMap, Span};
use ariadne::{sources, CharSet, Color, Config, IndexType, Label as ALabel, Report, ReportKind};
use std::io::IsTerminal;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Severity {
    Error,
    Warning,
    /// Advice that never fails a build: an editor shows it faintly. Only
    /// `idyll lint` gives these (docs/LINT.md).
    Hint,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Label {
    pub span: Span,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Diagnostic {
    pub severity: Severity,
    pub message: String,
    /// The first label is the primary one and decides where the report points.
    pub labels: Vec<Label>,
    pub help: Vec<String>,
    /// The rule that gave it, for a lint: `guards`. A pass's own diagnostics
    /// have none.
    #[serde(default)]
    pub code: Option<String>,
    /// Ways to fix it, each a set of edits to the source (docs/LINT.md).
    #[serde(default)]
    pub fixes: Vec<Fix>,
}

/// Whether a fix may be applied without a person looking at it. As clippy's
/// applicability and ruff's fix safety: a fix is `Safe` only once it has been
/// shown to compile to the same program.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum Applicability {
    /// The same program: `idyll lint --fix` applies it.
    Safe,
    /// Valid code, but it may change what the program does, or it chooses a
    /// name: applied only with `--unsafe-fixes`.
    Unsafe,
}

impl Applicability {
    pub fn as_str(self) -> &'static str {
        match self {
            Applicability::Safe => "safe",
            Applicability::Unsafe => "unsafe",
        }
    }
}

/// Replace the bytes `span` covers with `text`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Edit {
    pub span: Span,
    pub text: String,
}

/// One way to fix a diagnostic: what an editor's quick fix says, and the
/// edits it makes, none of them overlapping.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Fix {
    pub title: String,
    pub applicability: Applicability,
    pub edits: Vec<Edit>,
}

impl Diagnostic {
    pub fn error(message: impl Into<String>) -> Self {
        Diagnostic {
            severity: Severity::Error,
            message: message.into(),
            labels: Vec::new(),
            help: Vec::new(),
            code: None,
            fixes: Vec::new(),
        }
    }

    pub fn warning(message: impl Into<String>) -> Self {
        Diagnostic {
            severity: Severity::Warning,
            ..Diagnostic::error(message)
        }
    }

    pub fn hint(message: impl Into<String>) -> Self {
        Diagnostic {
            severity: Severity::Hint,
            ..Diagnostic::error(message)
        }
    }

    /// Name the rule that gave it.
    pub fn code(mut self, code: impl Into<String>) -> Self {
        self.code = Some(code.into());
        self
    }

    pub fn fix(mut self, fix: Fix) -> Self {
        self.fixes.push(fix);
        self
    }

    pub fn label(mut self, span: Span, message: impl Into<String>) -> Self {
        self.labels.push(Label { span, message: message.into() });
        self
    }

    pub fn help(mut self, message: impl Into<String>) -> Self {
        self.help.push(message.into());
        self
    }

    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }

    pub fn primary_span(&self) -> Span {
        self.labels.first().map_or(Span::at(0), |l| l.span)
    }
}

/// What the terminal we are printing to can render.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputStyle {
    /// Box-drawing gutters rather than ASCII art.
    pub unicode: bool,
    /// ANSI colour.
    pub color: bool,
}

impl OutputStyle {
    pub const PLAIN: OutputStyle = OutputStyle { unicode: false, color: false };

    /// Colour follows the usual conventions — on for a terminal, off for a
    /// pipe or `TERM=dumb`, with `NO_COLOR` forcing it off and `FORCE_COLOR`
    /// / `CLICOLOR_FORCE` forcing it on.  Unicode is on unless the terminal
    /// declares itself dumb; the `--ascii` flag overrides it.
    pub fn detect() -> Self {
        let set = |k: &str| std::env::var_os(k).is_some_and(|v| !v.is_empty());
        let dumb = std::env::var("TERM").is_ok_and(|t| t == "dumb");
        let tty = std::io::stdout().is_terminal();
        let color = if set("NO_COLOR") {
            false
        } else if set("FORCE_COLOR") || set("CLICOLOR_FORCE") {
            true
        } else {
            tty && !dumb
        };
        OutputStyle { unicode: !dumb, color }
    }
}

/// What a report opens with: the message, and the rule that gave it, if a
/// rule did, as `[guards]`.
fn headline(d: &Diagnostic) -> String {
    match &d.code {
        Some(code) => format!("{} [{code}]", d.message),
        None => d.message.clone(),
    }
}

/// What a terminal shows of `c`, if not `c` itself: a control character
/// other than a tab or a line end (which a terminal can take as a command:
/// move the cursor, clear the screen, retitle the window, write the
/// clipboard) as its picture, `␛` for ESC; and a character that changes
/// the direction text is shown in, or a line or paragraph separator, as
/// `�`, as they would show what is around them in another order or on
/// another line than the one it is on.
fn shown_as(c: char, line_ends: bool) -> Option<char> {
    match c {
        '\t' | '\n' if line_ends => None,
        // (a carriage return or a form feed alone ends a line for the lexer
        // too: shown as the line end it is, so that the line numbers agree
        // with what the compiler counts, and the cursor stays)
        '\r' | '\x0c' if line_ends => Some('\n'),
        '\t' | '\n' => None,
        '\u{0}'..='\u{1f}' => char::from_u32(0x2400 + c as u32),
        '\u{7f}' => Some('\u{2421}'),
        '\u{80}'..='\u{9f}' | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => {
            Some('\u{fffd}')
        }
        _ => None,
    }
}

/// `text` as it is safe to print to a terminal: each character a terminal
/// would act on rather than show, as [`shown_as`] shows it. For what is
/// said (a message, a file's name), which has no line ends of its own but
/// `\n`.
pub fn printable(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.chars().any(|c| shown_as(c, false).is_some()) {
        return std::borrow::Cow::Borrowed(text);
    }
    std::borrow::Cow::Owned(text.chars().map(|c| shown_as(c, false).unwrap_or(c)).collect())
}

/// A source made [`printable`], line ends kept, with where each character
/// replaced by a longer one moved what came after it, so that a span into
/// the source is moved with it.
struct Printable {
    text: String,
    /// at each byte of the source a character replaced ended at, how many
    /// bytes longer the text is up to there
    moved: Vec<(usize, usize)>,
}

impl Printable {
    fn of(src: &str) -> Printable {
        if !src.chars().any(|c| shown_as(c, true).is_some()) {
            return Printable { text: src.to_string(), moved: Vec::new() };
        }
        let mut text = String::with_capacity(src.len());
        let mut moved = Vec::new();
        let mut longer = 0;
        for (at, c) in src.char_indices() {
            // (a carriage return before a line feed is one line end with it)
            let crlf = c == '\r' && src.as_bytes().get(at + 1) == Some(&b'\n');
            match shown_as(c, true).filter(|_| !crlf) {
                Some(by) => {
                    text.push(by);
                    if by.len_utf8() != c.len_utf8() {
                        longer += by.len_utf8() - c.len_utf8();
                        moved.push((at + c.len_utf8(), longer));
                    }
                }
                None => text.push(c),
            }
        }
        Printable { text, moved }
    }

    /// Where byte `at` of the source is in the text.
    fn at(&self, at: usize) -> usize {
        match self.moved.partition_point(|&(from, _)| from <= at) {
            0 => at,
            i => at + self.moved[i - 1].1,
        }
    }

    fn range(&self, r: std::ops::Range<usize>) -> std::ops::Range<usize> {
        self.at(r.start)..self.at(r.end)
    }
}

/// Render diagnostics in order, quoting the offending source lines.
pub fn render(diags: &[Diagnostic], file: &str, src: &str, style: OutputStyle) -> String {
    let mut buf: Vec<u8> = Vec::new();
    let config = || {
        Config::new()
            .with_index_type(IndexType::Byte)
            .with_char_set(if style.unicode { CharSet::Unicode } else { CharSet::Ascii })
            .with_color(style.color)
    };
    let file = printable(file).into_owned();
    let shown = Printable::of(src);
    // (each source read once, for every diagnostic, not once for each)
    let mut cache = sources([(file.clone(), shown.text.as_str())]);
    for d in diags {
        let (kind, primary) = match d.severity {
            Severity::Error => (ReportKind::Error, Color::Red),
            Severity::Warning => (ReportKind::Warning, Color::Yellow),
            Severity::Hint => (ReportKind::Advice, Color::Cyan),
        };
        let mut report = Report::build(kind, (file.clone(), shown.range(d.primary_span().range())))
            .with_config(config())
            .with_message(printable(&headline(d)).into_owned());
        for (i, l) in d.labels.iter().enumerate() {
            let color = if i == 0 { primary } else { Color::Blue };
            report = report.with_label(
                ALabel::new((file.clone(), shown.range(l.span.range())))
                    .with_message(printable(&l.message))
                    .with_color(color),
            );
        }
        for h in &d.help {
            report = report.with_help(printable(h));
        }
        report
            .finish()
            .write(&mut cache, &mut buf)
            .expect("writing to an in-memory buffer cannot fail");
    }
    String::from_utf8(buf).expect("ariadne emits UTF-8")
}

/// Render diagnostics whose spans are in `map`'s one address space: each
/// label is quoted from the file it points into.
pub fn render_map(diags: &[Diagnostic], map: &SourceMap, style: OutputStyle) -> String {
    let mut buf: Vec<u8> = Vec::new();
    let config = || {
        Config::new()
            .with_index_type(IndexType::Byte)
            .with_char_set(if style.unicode { CharSet::Unicode } else { CharSet::Ascii })
            .with_color(style.color)
    };
    // each file made printable, and read, once, for every diagnostic: only
    // those a diagnostic quotes, as the map holds the prelude and every
    // package's sources too
    let mut shown: std::collections::HashMap<usize, (String, Printable)> = std::collections::HashMap::new();
    let mut place = |span: Span| -> (String, std::ops::Range<usize>) {
        // (a span that is in no file is shown at the start of the first)
        let (file, range) = match map.locate(span.start) {
            Some((file, start)) => {
                let end = (start + span.len()).min(map.file(file).text.len());
                (file, start..end.max(start))
            }
            None if map.files().is_empty() => return (String::new(), 0..0),
            None => (0, 0..0),
        };
        let f = map.file(file);
        let (name, text) = shown.entry(file).or_insert_with(|| (printable(&f.name).into_owned(), Printable::of(&f.text)));
        (name.clone(), text.range(range))
    };
    let mut reports = Vec::new();
    for d in diags {
        let (kind, primary) = match d.severity {
            Severity::Error => (ReportKind::Error, Color::Red),
            Severity::Warning => (ReportKind::Warning, Color::Yellow),
            Severity::Hint => (ReportKind::Advice, Color::Cyan),
        };
        let mut report = Report::build(kind, place(d.primary_span())).with_config(config()).with_message(printable(&headline(d)).into_owned());
        for (i, l) in d.labels.iter().enumerate() {
            let color = if i == 0 { primary } else { Color::Blue };
            report = report.with_label(ALabel::new(place(l.span)).with_message(printable(&l.message)).with_color(color));
        }
        for h in &d.help {
            report = report.with_help(printable(h));
        }
        reports.push(report.finish());
    }
    let mut cache = sources(shown.into_values().map(|(name, text)| (name, text.text)));
    for report in reports {
        report.write(&mut cache, &mut buf).expect("writing to an in-memory buffer cannot fail");
    }
    String::from_utf8(buf).expect("ariadne emits UTF-8")
}

impl Diagnostic {
    /// The same, every span moved `by` bytes on: what a pass that saw one
    /// file reports, put where that file is in a [`SourceMap`].
    pub fn shifted(mut self, by: usize) -> Diagnostic {
        for l in &mut self.labels {
            l.span = Span::new(l.span.start + by, l.span.end + by);
        }
        for e in self.fixes.iter_mut().flat_map(|f| f.edits.iter_mut()) {
            e.span = Span::new(e.span.start + by, e.span.end + by);
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use idyllic_span::SourceMap;

    /// A control character in a source line, a message or a file's name is
    /// shown as its picture, never written to the terminal as it is; and a
    /// label after one still points at what it labels.
    #[test]
    fn control_characters_are_shown_not_written() {
        let src = "x = \"\x1b]0;title\x07\x1b[2J\" ++ 1\n";
        let at = src.find("++").unwrap();
        let d = Diagnostic::error("bad \x1b[31m").label(Span::new(at, at + 2), "here \u{9b}").help("\x07");
        let mut map = SourceMap::default();
        map.add("a\x1b]0;x\x07.idl", src);
        for out in [render(std::slice::from_ref(&d), "a\x1b.idl", src, OutputStyle::PLAIN), render_map(&[d], &map, OutputStyle::PLAIN)] {
            assert!(!out.chars().any(|c| c.is_control() && c != '\n'), "{out:?}");
            assert!(out.contains("x = \"␛]0;title␇␛[2J\" ++ 1"), "{out}");
            // the label is under the `++`
            let lines: Vec<&str> = out.lines().collect();
            let quoted = lines.iter().position(|l| l.contains("++ 1")).unwrap();
            let column = lines[quoted].chars().position(|c| c == '+').unwrap();
            let under = lines[quoted + 1].chars().nth(column);
            assert!(under.is_some_and(|c| c != ' '), "{out}");
            assert_eq!(lines[quoted + 1].chars().nth(column - 1), Some(' '), "{out}");
        }
    }

    /// A carriage return or a form feed alone ends a line, as the lexer
    /// reads it: the line numbers said are the compiler's.
    #[test]
    fn a_line_ends_where_the_lexer_reads_a_newline() {
        let src = "a\rb\x0cc = 1\n";
        let at = src.find('c').unwrap();
        let out = render(&[Diagnostic::error("e").label(Span::new(at, at + 1), "l")], "f.idl", src, OutputStyle::PLAIN);
        assert!(out.contains("f.idl:3:1"), "{out}");
        assert!(!out.contains('\r') && !out.contains('\x0c'), "{out:?}");
        // and `\r\n` is one
        let src = "a\r\nb\r\nc = 1\r\n";
        let at = src.find('c').unwrap();
        let out = render(&[Diagnostic::error("e").label(Span::new(at, at + 1), "l")], "f.idl", src, OutputStyle::PLAIN);
        assert!(out.contains("f.idl:3:1"), "{out}");
    }

    /// Many diagnostics, beside a large file none of them is in, are
    /// rendered in time linear in the source quoted, not in the sources
    /// times the diagnostics: each file is read once.
    #[test]
    fn many_diagnostics_are_rendered_in_linear_time() {
        let mut map = SourceMap::default();
        map.add("big.idl", &"x = 1\n".repeat(200_000));
        let src = "\"\n".repeat(5_000);
        let base = map.files()[0].end();
        map.add("bad.idl", &src);
        let diags: Vec<Diagnostic> =
            (0..5_000).map(|i| Diagnostic::error("unterminated string").label(Span::new(base + 2 * i, base + 2 * i + 1), "here")).collect();
        let started = std::time::Instant::now();
        let out = render_map(&diags, &map, OutputStyle::PLAIN);
        assert_eq!(out.matches("unterminated string").count(), 5_000);
        assert!(started.elapsed() < std::time::Duration::from_secs(10), "took {:?}", started.elapsed());
    }
}
