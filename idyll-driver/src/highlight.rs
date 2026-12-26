//! An entry coloured as it is typed at the REPL's prompt, as an editor
//! colours a file: each token by what the lexer made of it, and each name by
//! what it means.
//!
//! What a name means is found as the language server finds it for a file:
//! the entry is renamed and checked after what the session holds
//! ([`Session::analyse`]), as it will be when it is entered, and its names
//! are read off that ([`names::names_in_context`]) and cut into tokens by
//! the server's own [`colours::classified`].  So `id` is a function at the
//! prompt where it is one in an editor, and a name the entry itself binds
//! (`x` in `id x = x`) is coloured as it is bound.  While the entry does not
//! read yet, a name is coloured by what the session has under its spelling.
//!
//! The colours are Idyll Dark's (editors/vscode), which are Meadow's: in
//! 24-bit colour where the terminal says it has it (`COLORTERM`), and the
//! nearest of the 256 otherwise; Idyll Light's where the terminal says its
//! background is light (`COLORFGBG`).

use crate::editor::names::{self, Context, Index};
use crate::find::{Decl, Kind};
use crate::lsp::colours::{self, written_function};
use idyllic::pipeline::Session;
use std::collections::HashMap;
use std::sync::OnceLock;

/// What a name the entry does not resolve is, by its spelling: the
/// session's names, as the finder has them.  Made once an entry, not once a
/// key.
#[derive(Clone, Default)]
pub struct Spelled {
    by_name: HashMap<String, &'static str>,
}

impl Spelled {
    pub fn new(decls: &[Decl]) -> Spelled {
        let mut by_name = HashMap::new();
        for d in decls {
            let ty = match d.kind {
                Kind::Function => "function",
                Kind::Value => "variable",
                Kind::Constructor => "enumMember",
                Kind::Operation => "event",
                Kind::Type | Kind::Alias => "type",
                Kind::Effect => "interface",
            };
            for name in [&d.name, &d.spelling] {
                by_name.entry(name.trim_start_matches('(').trim_end_matches(')').to_string()).or_insert(ty);
            }
        }
        Spelled { by_name }
    }

    fn of(&self, name: &str) -> Option<&'static str> {
        self.by_name.get(name).copied()
    }
}

/// `entry` cut into stretches, each with the token type an editor would
/// give it (one of [`colours::TOKEN_TYPES`]), in order: see
/// [`colours::classified`].  A command's name is a keyword, and what
/// follows it is code.
pub fn tokens(session: &Session, spelled: &Spelled, entry: &str) -> Vec<((usize, usize), &'static str)> {
    if let Some(rest) = entry.strip_prefix(':') {
        let name_end = 1 + rest.find(char::is_whitespace).unwrap_or(rest.len());
        let mut out = vec![((0, name_end), "keyword")];
        let code = &entry[name_end..];
        out.extend(code_tokens(session, spelled, code).into_iter().map(|((a, b), t)| ((a + name_end, b + name_end), t)));
        return out;
    }
    code_tokens(session, spelled, entry)
}

fn code_tokens(session: &Session, spelled: &Spelled, code: &str) -> Vec<((usize, usize), &'static str)> {
    if code.trim().is_empty() {
        return Vec::new();
    }
    // A compiler that gives up on half an entry leaves it coloured by
    // spelling: whatever is wrong with it is said when it is entered.
    let meant = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| resolved(session, code))).unwrap_or_default();
    colours::classified(code, &meant, &|name| spelled.of(name)).into_iter().map(|(span, ty, _)| (span, ty)).collect()
}

type Resolved = std::collections::BTreeMap<(usize, usize), (&'static str, u32)>;

/// What each name of `code` was resolved to, by where it is in `code`.
fn resolved(session: &Session, code: &str) -> Resolved {
    // Renamed and not checked: the check is most of the time an entry
    // takes, too long to wait for at every key.  What it would say of a
    // name the entry defines, whether it is a function, is read off what
    // is written instead (see [`written_function`]); every other name's
    // type is its package's.
    let (analysis, start) = session.analyse(code, false);
    let std = idyllic::stdlib::compiled();
    session.compiled(|compiled| {
        let mut compiled = compiled.to_vec();
        if !compiled.iter().any(|(_, p)| p.name == idyllic::stdlib::NAME) {
            compiled.insert(0, (idyllic::stdlib::NAME, &*std));
        }
        let root: &[String] = &[];
        let context = Context {
            compiled,
            package: "Repl",
            modules: vec![(root, "<interactive>".to_string())],
            this: 0,
            file: "<interactive>",
            problems: &[],
        };
        let index = Index::in_context(&context, &analysis);
        let mut names = names::names_in_context(&context, &analysis, &index, 0);
        for d in &mut names.definitions {
            let written = match d.kind {
                names::Kind::Value => Some(code),
                // (from where the `let` binds it)
                names::Kind::Let => d.span.0.checked_sub(start).and_then(|at| code.get(at..)),
                _ => None,
            };
            if d.ty.is_none() && written.is_some_and(|code| written_function(code, &d.name)) {
                d.ty = Some("_ -> _".into());
            }
        }
        let end = start + code.len();
        colours::resolved(&names, |(a, b)| (a >= start && b <= end).then(|| (a - start, b - start)))
    })
}

/// How a token type is painted: a colour, and whether it is bold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Paint {
    pub rgb: (u8, u8, u8),
    pub bold: bool,
}

/// The theme's colours, by token type.
pub struct Theme {
    colours: HashMap<String, (u8, u8, u8)>,
    /// 24-bit colour, or the nearest of the 256
    true_colour: bool,
}

const DARK: &str = include_str!("../../editors/vscode/themes/idyll-dark-color-theme.json");
const LIGHT: &str = include_str!("../../editors/vscode/themes/idyll-light-color-theme.json");

impl Theme {
    /// The theme for this terminal: see the module's documentation.
    pub fn detect() -> &'static Theme {
        static THEME: OnceLock<Theme> = OnceLock::new();
        THEME.get_or_init(|| {
            let true_colour = std::env::var("COLORTERM").is_ok_and(|v| v == "truecolor" || v == "24bit");
            Theme::new(if background_is_light() { LIGHT } else { DARK }, true_colour)
        })
    }

    /// The theme a VS Code colour theme's `semanticTokenColors` make.
    pub fn new(json: &str, true_colour: bool) -> Theme {
        let mut colours = HashMap::new();
        if let Ok(serde_json::Value::Object(theme)) = serde_json::from_str::<serde_json::Value>(json)
            && let Some(serde_json::Value::Object(tokens)) = theme.get("semanticTokenColors")
        {
            for (ty, colour) in tokens {
                // `"#B393F4"`, or `{ "foreground": "#B393F4", ... }`
                let hex = colour.as_str().or_else(|| colour.get("foreground").and_then(|f| f.as_str()));
                if let Some(rgb) = hex.and_then(parse_hex) {
                    colours.insert(ty.clone(), rgb);
                }
            }
        }
        Theme { colours, true_colour }
    }

    /// How a token of type `ty` is painted, if it is.  Operators and
    /// punctuation are the terminal's own text colour, whatever the theme's
    /// is, as is whatever the theme does not name.
    pub fn paint(&self, ty: &str) -> Option<Paint> {
        if matches!(ty, "operator" | "punctuation") {
            return None;
        }
        let rgb = *self.colours.get(ty)?;
        Some(Paint { rgb, bold: ty == "keyword" })
    }

    fn escape(&self, p: Paint) -> String {
        let (r, g, b) = p.rgb;
        let colour = if self.true_colour { format!("38;2;{r};{g};{b}") } else { format!("38;5;{}", nearest_256(p.rgb)) };
        if p.bold { format!("\x1b[1;{colour}m") } else { format!("\x1b[{colour}m") }
    }

    /// `entry`, its tokens painted.  A line at a time: a token over several
    /// lines (a string, a comment) does not paint what starts the next one,
    /// and so the escapes never sit between a newline and what the line
    /// editor puts at the start of a line.
    pub fn colour(&self, entry: &str, tokens: &[((usize, usize), &'static str)]) -> String {
        let mut out = String::with_capacity(entry.len() * 2);
        let mut at = 0;
        for &((s, e), ty) in tokens {
            if s < at || e > entry.len() || !entry.is_char_boundary(s) || !entry.is_char_boundary(e) {
                continue;
            }
            out.push_str(&entry[at..s]);
            match self.paint(ty) {
                Some(p) => {
                    let open = self.escape(p);
                    for (i, piece) in entry[s..e].split('\n').enumerate() {
                        if i > 0 {
                            out.push('\n');
                        }
                        if !piece.is_empty() {
                            out.push_str(&open);
                            out.push_str(piece);
                            out.push_str("\x1b[0m");
                        }
                    }
                }
                None => out.push_str(&entry[s..e]),
            }
            at = e;
        }
        out.push_str(&entry[at..]);
        out
    }
}

impl Theme {
    /// A type as the REPL prints it, painted: every capitalised word of a
    /// type is a type's name, whatever else is spelled that way.
    pub fn type_text(&self, ty: &str) -> String {
        let types = |name: &str| name.starts_with(char::is_uppercase).then_some("type");
        let tokens: Vec<((usize, usize), &'static str)> =
            colours::classified(ty, &Resolved::new(), &types).into_iter().map(|(span, t, _)| (span, t)).collect();
        self.colour(ty, &tokens)
    }

    /// `name : ty`, as the REPL says what an entry defined: the name as a
    /// name of what it is, and the type as [`Theme::type_text`] paints it.
    pub fn signature(&self, name: &str, ty: &str) -> String {
        let what = if ty.contains("->") { "function" } else { "variable" };
        let shown = match self.paint(what) {
            Some(p) if name.starts_with(|c: char| c.is_alphanumeric() || c == '_') => format!("{}{name}\x1b[0m", self.escape(p)),
            _ => name.to_string(),
        };
        format!("{shown} : {}", self.type_text(ty))
    }
}

/// Whether the terminal says its background is light: `COLORFGBG`, which
/// rxvt, Konsole and iTerm2 set, is `fg;bg`, and a background of 7 or 15
/// is white.
fn background_is_light() -> bool {
    std::env::var("COLORFGBG").is_ok_and(|v| matches!(v.rsplit(';').next(), Some("7" | "15")))
}

fn parse_hex(hex: &str) -> Option<(u8, u8, u8)> {
    let hex = hex.strip_prefix('#')?;
    if hex.len() < 6 {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok();
    Some((byte(0)?, byte(2)?, byte(4)?))
}

/// The xterm colour, of the 256, nearest `rgb`: of its 6×6×6 cube and its
/// greys (not the first 16, which every terminal sets as it likes).
fn nearest_256((r, g, b): (u8, u8, u8)) -> u8 {
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let level = |c: u8| LEVELS.iter().enumerate().min_by_key(|(_, l)| (i32::from(**l) - i32::from(c)).abs()).map_or(0, |(i, _)| i);
    let distance = |(x, y, z): (u8, u8, u8)| {
        let d = |a: u8, b: u8| (i32::from(a) - i32::from(b)).pow(2);
        d(x, r) + d(y, g) + d(z, b)
    };
    let (ri, gi, bi) = (level(r), level(g), level(b));
    let cube = (LEVELS[ri], LEVELS[gi], LEVELS[bi]);
    let cube_index = 16 + 36 * ri + 6 * gi + bi;
    let grey_step = ((i32::from(r) + i32::from(g) + i32::from(b)) / 3 - 8).clamp(0, 230) / 10;
    let grey_level = (8 + 10 * grey_step) as u8;
    let grey_index = 232 + grey_step as usize;
    if distance((grey_level, grey_level, grey_level)) < distance(cube) { grey_index as u8 } else { cube_index as u8 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_colours_are_the_editor_themes() {
        let dark = Theme::new(DARK, true);
        assert_eq!(dark.paint("keyword"), Some(Paint { rgb: (0xB3, 0x93, 0xF4), bold: true }));
        assert_eq!(dark.paint("function").map(|p| p.rgb), Some((0xFF, 0xE0, 0x8A)));
        assert_eq!(dark.paint("type").map(|p| p.rgb), Some((0xFF, 0xB0, 0x7A)));
        // the terminal's own text colour, on any background
        assert_eq!(dark.paint("operator"), None);
        let light = Theme::new(LIGHT, true);
        assert!(light.paint("keyword").is_some());
        assert_ne!(light.paint("function"), dark.paint("function"));
    }

    #[test]
    fn the_nearest_of_the_256_is_in_the_cube_or_the_greys() {
        assert_eq!(nearest_256((255, 255, 255)), 231);
        assert_eq!(nearest_256((0, 0, 0)), 16);
        assert_eq!(nearest_256((0x8C, 0x89, 0x8D)), 245);
        // Idyll Dark's types: orange
        assert_eq!(nearest_256((0xFF, 0xB0, 0x7A)), 216);
    }

    #[test]
    fn a_token_over_two_lines_is_painted_a_line_at_a_time() {
        let theme = Theme::new(DARK, true);
        let out = theme.colour("\"a\nb\" x", &[((0, 5), "string")]);
        assert_eq!(out, "\x1b[38;2;169;220;118m\"a\x1b[0m\n\x1b[38;2;169;220;118mb\"\x1b[0m x");
    }

    #[test]
    fn a_signature_is_painted_as_its_parts_are() {
        let theme = Theme::new(DARK, true);
        let shown = theme.signature("id", "{a : Type} -> a -> a");
        assert!(shown.starts_with("\x1b[38;2;255;224;138mid\x1b[0m : "), "{shown:?}");
        assert!(theme.type_text("Maybe Int").contains("\x1b[38;2;255;176;122mMaybe\x1b[0m"));
    }

    fn of(session: &Session, entry: &str) -> Vec<(String, &'static str)> {
        tokens(session, &Spelled::default(), entry).into_iter().map(|((s, e), t)| (entry[s..e].to_string(), t)).collect()
    }

    #[test]
    fn a_name_is_coloured_by_what_it_means() {
        let mut session = Session::default();
        let opts = idyllic::pipeline::Options { debug: false, style: idyllic_diagnostics::OutputStyle::PLAIN, live: false };
        let entered = session.enter_in("id : {a : Type} -> a -> a\nid x = x", &opts, idyllic::pipeline::Mode::Lower);
        assert!(!entered.output.has_errors());
        let got = of(&session, "id : {a : Type} -> a -> a\nid x = x");
        assert!(got.contains(&("id".to_string(), "function")), "{got:?}");
        assert!(got.contains(&("Type".to_string(), "keyword")) || got.contains(&("Type".to_string(), "type")), "{got:?}");
        assert!(got.contains(&("x".to_string(), "parameter")), "{got:?}");
        let got = of(&session, "four = let twice n = n * 2 in twice 2");
        assert_eq!(got.iter().filter(|t| **t == ("twice".to_string(), "function")).count(), 2, "{got:?}");
        let got = of(&session, "Just (\\n -> id n + 1)");
        assert!(got.contains(&("Just".to_string(), "enumMember")), "{got:?}");
        assert!(got.contains(&("id".to_string(), "function")), "{got:?}");
        assert!(got.contains(&("1".to_string(), "number")), "{got:?}");
        assert!(got.contains(&("n".to_string(), "parameter")), "{got:?}");
    }

    #[test]
    fn an_operator_is_a_function_wherever_it_is() {
        let mut session = Session::default();
        let opts = idyllic::pipeline::Options { debug: false, style: idyllic_diagnostics::OutputStyle::PLAIN, live: false };
        let cell = "infixl 6 <+>\n\n(<+>) : Int -> Int -> Int\n(<+>) a b = a * 10 + b\n\nboth = 1 <+> 2";
        let operators = |session: &Session, entry: &str| -> Vec<(String, &'static str)> {
            of(session, entry).into_iter().filter(|(text, _)| names::is_operator(text) && !text.starts_with('"')).collect()
        };
        let all_functions = |got: &[(String, &str)], n: usize| {
            assert_eq!(got.len(), n, "{got:?}");
            assert!(got.iter().all(|(_, ty)| matches!(*ty, "function" | "method")), "{got:?}");
        };
        // as a notebook's cell is coloured: before the session holds what it
        // defines, and after
        all_functions(&operators(&session, cell), 6);
        let entered = session.enter_in(cell, &opts, idyllic::pipeline::Mode::Lower);
        assert!(!entered.output.has_errors());
        all_functions(&operators(&session, cell), 6);
        all_functions(&operators(&session, "1 <+> 2 + 3"), 2);
        // the compiler's own, which has no declaration
        all_functions(&operators(&session, "\"a\" ++ \"b\""), 1);
        all_functions(&operators(&session, "let (<*>) a b = a * b in 2 <*> 3"), 3);
    }

    #[test]
    fn half_an_entry_is_coloured_by_spelling() {
        let session = Session::default();
        let decls: Vec<Decl> = Decl::all(&session.check(&idyllic::pipeline::Options {
            debug: false,
            style: idyllic_diagnostics::OutputStyle::PLAIN,
            live: false,
        }).declarations, &|_| true);
        let spelled = Spelled::new(&decls);
        let got: Vec<(String, &str)> =
            tokens(&session, &spelled, "Just (\\n -> ").into_iter().map(|((s, e), t)| ("Just (\\n -> "[s..e].to_string(), t)).collect();
        assert!(got.contains(&("Just".to_string(), "enumMember")), "{got:?}");
    }

    #[test]
    fn a_definition_is_a_function_by_what_is_written() {
        assert!(written_function("id : {a : Type} -> a -> a", "id"));
        assert!(written_function("double x = x * 2", "double"));
        assert!(written_function("absurd v impossible", "absurd"));
        assert!(!written_function("answer = 42", "answer"));
        assert!(!written_function("answer : Int", "answer"));
        assert!(!written_function("identity x = x", "id"));
    }

    #[test]
    fn a_command_is_a_keyword_and_its_code_is_code() {
        let session = Session::default();
        let got = of(&session, ":t 1 + 2");
        assert_eq!(got.first(), Some(&(":t".to_string(), "keyword")));
        assert!(got.contains(&("2".to_string(), "number")), "{got:?}");
    }
}
