//! The REPL.  What an entry *means* — checking it with the declarations made
//! so far in scope — is the compiler's business ([`Session`]); this module is
//! the line editing, history, commands and the tour around it.  It has
//! Tab completion, the `Ctrl-F` finder, an entry that
//! submits itself once it is whole, `:t`, `:module` and `:time`.  An entry
//! runs on Glade, Idyll's bytecode VM, as every Idyll program does: it is
//! lowered to Cut and handed to `glade run`.  Idyll adds proof search (`:prove`, and `?` in the finder) and
//! `:ir`, a pop-up of what a block of code is at each stage of the compiler.
//!
//! Each entry is compiled on its own, against the entries kept before it
//! (see [`Session`]).  `idyll repl` started inside a package reads the
//! package, with what it depends on, and compiles every entry against it
//! too: its root module's definitions, its modules (`Syntax.Expr`) and what
//! the root `use`s are in scope.  When one of its files changes the package
//! is read again before the next entry (or at once, with `:reload`), and
//! the definitions typed so far are entered again, those that no longer
//! check being dropped with what is wrong with them.

use idyll::complete;
use idyll::live::{self, Live};
use idyll::find::{Decl, Index};
use idyll::finder::{self, Catalog};
use idyll::highlight;
use idyll::tour::{self, Section, STEPS};
use idyll::viewer::{self, Tab, Viewer};
use idyllic::inspect;
use idyllic::pipeline::{self, Mode, Options, Session};
use rustyline::completion::{Completer, Pair};
use rustyline::error::ReadlineError;
use rustyline::highlight::{CmdKind, Highlighter};
use rustyline::history::DefaultHistory;
use rustyline::validate::{ValidationContext, ValidationResult, Validator};
use rustyline::config::Configurer;
use rustyline::{
    Cmd, ConditionalEventHandler, Config, Editor, Event, EventContext, EventHandler, Helper, Hinter, KeyCode, KeyEvent,
    Modifiers, RepeatCount,
};
use std::borrow::Cow;
use std::io::IsTerminal;
use std::path::Path;
use std::process::ExitCode;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

/// The REPL's history, in the user's own data directory: one for every
/// session wherever it is started, and never a file of the directory it
/// is started in, which may be a repository of someone else's (and would
/// then hold, and commit, whatever was typed).
fn history_file() -> Option<std::path::PathBuf> {
    let dir = idyll::user_dirs::data_dir()?;
    idyll::user_dirs::ensure(&dir).ok()?;
    let file = dir.join("repl_history");
    // a link there is not written through
    let linked = std::fs::symlink_metadata(&file).is_ok_and(|m| m.file_type().is_symlink());
    (!linked).then_some(file)
}
const PROMPT: &str = "> ";

const LOGO: &str = r"    ____    __      ____
   /  _/___/ /_  __/ / /
   / // __  / / / / / /
 _/ // /_/ / /_/ / / /
/___/\__,_/\__, /_/_/
          /____/";

/// The commands, for `:help`.
const COMMANDS: &[(&str, &str)] = &[
    (":t <expr>", "type-check without running (:type)"),
    (":module [<module>]", "list what is defined so far, or what a module of the package declares (:browse)"),
    (":reload", "read the package again, keeping what was defined since (:r); done by itself when a file changes"),
    (":goals", "the goals (?name) left in what is defined so far, each with its type and what is in scope"),
    (":find <query>", "search by name, or by a type like  Int -> String"),
    (":prove <type>", "look for a term of a type: proof search"),
    (":ir [stages] <code>", "what a block is at each stage of the compiler; :ir alone, the last entry"),
    (":time [<expr>]", "time every entry from now on, or stop; or time just this one"),
    (":reset", "forget every definition made so far"),
    (":tour", "a guided tour of the language, one step at a time"),
    (":next / :back / :try", "move through it (:n, :b); :try puts its example on the prompt"),
    (":tour <n> / <section> / off", "go to a step, or where a section starts; or leave the tour"),
    (":help", "this list (:h, :?)"),
    (":quit", "leave (:q, or Ctrl-C / Ctrl-D on an empty prompt)"),
];

/// Every command's name, for completion.
const COMMAND_NAMES: &[&str] = &[
    ":t", ":type", ":module", ":browse", ":reload", ":r", ":goals", ":find", ":prove", ":ir", ":time", ":reset",
    ":tour", ":next", ":back", ":try", ":help", ":quit",
];

/// The rustyline helper: an entry that knows when it is whole, completion,
/// and the prompt and what is typed at it in colour.
#[derive(Helper, Hinter, Default)]
struct ReplHelper {
    names: complete::Names,
    colour: bool,
    /// The session, lent to the prompt while a line is read: what an entry
    /// being typed is read against to colour it (see [`highlight`]).  The
    /// REPL takes it back when the line is in.
    session: Option<Session>,
    /// what the session's names are, by spelling, for an entry that does
    /// not read yet
    spelled: highlight::Spelled,
    /// The last entry coloured, and what it came to: an entry is asked for
    /// again whenever the cursor moves, and an answer costs a renaming.
    seen: std::cell::RefCell<Option<(String, String)>>,
}

impl Highlighter for ReplHelper {
    fn highlight_prompt<'b, 's: 'b, 'p: 'b>(&'s self, prompt: &'p str, default: bool) -> Cow<'b, str> {
        if default && self.colour {
            Cow::Owned(format!("\x1b[1;32m{prompt}\x1b[0m"))
        } else {
            Cow::Borrowed(prompt)
        }
    }

    /// What is typed, each token coloured as an editor colours it.
    fn highlight<'l>(&self, line: &'l str, _pos: usize) -> Cow<'l, str> {
        let Some(session) = self.session.as_ref().filter(|_| self.colour) else { return Cow::Borrowed(line) };
        if let Some((seen, painted)) = &*self.seen.borrow()
            && seen == line
        {
            return Cow::Owned(painted.clone());
        }
        // coloured as the code it shows: lined up under the first line,
        // its continuations are read without the prompt's width
        let shown = as_shown(line);
        let tokens = shown_to_typed(line, &shown, highlight::tokens(session, &self.spelled, &shown));
        let painted = highlight::Theme::detect().colour(line, &tokens);
        *self.seen.borrow_mut() = Some((line.to_string(), painted.clone()));
        Cow::Owned(painted)
    }

    /// Every key can change what a token is (`le` is a name, `let` a
    /// keyword, and `x` a parameter once `f x =` binds it), so the entry is
    /// coloured again after each; a move of the cursor alone changes nothing.
    fn highlight_char(&self, _line: &str, _pos: usize, kind: CmdKind) -> bool {
        self.colour && kind != CmdKind::MoveCursor
    }
}

impl Completer for ReplHelper {
    type Candidate = Pair;

    fn complete(&self, line: &str, pos: usize, _: &rustyline::Context<'_>) -> rustyline::Result<(usize, Vec<Pair>)> {
        let start = complete::word_start(line, pos);
        let candidates = self
            .names
            .candidates(&line[..pos], &line[start..pos])
            .into_iter()
            .map(|c| Pair { display: c.clone(), replacement: c })
            .collect();
        Ok((start, candidates))
    }
}

impl Validator for ReplHelper {
    fn validate(&self, ctx: &mut ValidationContext) -> rustyline::Result<ValidationResult> {
        Ok(if needs_continuation(ctx.input()) { ValidationResult::Incomplete } else { ValidationResult::Valid(None) })
    }
}

/// Whether the entry being typed should keep taking lines rather than be
/// submitted.
///
/// - A command is submitted at once, but for `:ir` with code under it,
///   which is code like any other.
/// - A trailing `\` asks for another line.
/// - An entry of one line is submitted as soon as it parses, so that `1 + 2`
///   needs one Enter -- unless it is a signature, which is only half a
///   declaration, or it ends in something that wants more (`where`, `=`,
///   `->`, an open bracket).
/// - An entry of several lines is submitted by a blank line.  Idyll's
///   definitions may have several equations, each of which parses alone, so
///   there is no telling sooner that one is finished.
pub fn needs_continuation(input: &str) -> bool {
    let trimmed = input.trim_start();
    let multiline = input.contains('\n');
    if trimmed.starts_with(':') && !(trimmed.starts_with(":ir") && multiline) {
        return false;
    }
    if input.trim_end_matches([' ', '\t']).ends_with('\\') {
        return true;
    }
    // "blank" has to mean whitespace: auto-indent puts spaces on the line
    // before Enter is pressed
    if multiline {
        return input.rsplit('\n').next().is_some_and(|l| !l.trim().is_empty());
    }
    let code = strip_strings_and_comments(input);
    if opens_a_signature(&code) || bracket_depth(&code) > 0 || dangles(&code) {
        return true;
    }
    !parses_ok(input)
}

/// Whether a line is a signature with nothing defined yet: `f : T`, or
/// `(++) : T`.
fn opens_a_signature(line: &str) -> bool {
    let line = line.trim_start();
    let name_end = if line.starts_with('(') {
        line.find(')').map(|i| i + 1)
    } else {
        line.find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '\''))
    };
    let Some(end) = name_end else { return false };
    let name = &line[..end];
    let first = name.chars().next();
    let named = first.is_some_and(|c| c.is_lowercase() || c == '_' || c == '(');
    named && line[end..].trim_start().starts_with(':') && !line.contains('=')
}

/// Whether the line ends in something that wants more after it.
fn dangles(code: &str) -> bool {
    matches!(
        code.split_whitespace().last().unwrap_or(""),
        "->" | "=" | "where" | "of" | "with" | "let" | "in" | "if" | "then" | "else" | "\\" | "|" | "," | "::" | "++"
    )
}

/// Whether `input` lexes, lays out and parses with no errors.
fn parses_ok(input: &str) -> bool {
    let lexed = idyllic_lexer::tokenize(input);
    if !lexed.diagnostics.is_empty() {
        return false;
    }
    let laid_out = idyllic_layout::layout(&idyllic_span::LineIndex::new(input), &lexed.tokens);
    laid_out.errors.is_empty() && idyllic_parser::parse(input.len(), &laid_out.tokens).is_ok()
}

/// The code with string literals emptied and `--` comments gone, for
/// counting brackets and finding the last word.
fn strip_strings_and_comments(input: &str) -> String {
    let mut out = String::new();
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                out.push('"');
                while let Some(d) = chars.next() {
                    if d == '\\' {
                        chars.next();
                    } else if d == '"' {
                        break;
                    }
                }
                out.push('"');
            }
            '-' if chars.peek() == Some(&'-') => {
                for d in chars.by_ref() {
                    if d == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            c => out.push(c),
        }
    }
    out
}

fn bracket_depth(code: &str) -> i32 {
    code.chars().fold(0, |depth, c| match c {
        '(' | '[' | '{' => depth + 1,
        ')' | ']' | '}' => depth - 1,
        _ => depth,
    })
}

/// Turn `foo \<newline> bar` into `foo <newline> bar`: the marker goes, the
/// newline stays, so that spans stay where they were.
fn join_continuations(input: &str) -> String {
    input.split('\n').map(|l| l.trim_end().strip_suffix('\\').unwrap_or(l)).collect::<Vec<_>>().join("\n")
}

/// The entry with the lines after its first moved `prompt` columns left,
/// if they are lined up under the first line as the screen shows it: the
/// code as a file would have it.  Continuation lines have no prompt in front
/// of them, so Enter opens each one `prompt` columns in (see
/// [`AutoIndent`]), as Meadow's REPL did, and a line typed by hand to sit
/// under the first starts with those spaces too; layout would read them as
/// indentation (`id : a -> a` over `  id x = x` is one signature).  `None`
/// unless every later line that is not blank has that much indentation to
/// give.  Which of the two readings was meant only checking can tell (the
/// same text, pasted, may be a signature over its continuation), so
/// [`Repl::read_as_shown`] takes this one unless the entry as typed checks
/// better.
fn lined_up_under(entry: &str, prompt: usize) -> Option<String> {
    let mut lines = entry.split('\n');
    let first = lines.next()?;
    let rest: Vec<&str> = lines.collect();
    let indent = |l: &str| l.len() - l.trim_start_matches(' ').len();
    let mut written = rest.iter().filter(|l| !l.trim().is_empty()).peekable();
    if written.peek().is_none() || !written.all(|l| indent(l) >= prompt) {
        return None;
    }
    let moved = rest.iter().map(|l| l.get(prompt..).filter(|_| indent(l) >= prompt).unwrap_or(l.trim_start()));
    Some(std::iter::once(first).chain(moved).collect::<Vec<_>>().join("\n"))
}

/// The entry as the screen shows it (see [`lined_up_under`]) if it is lined
/// up so, and as typed if not: what its next line's indent is worked out
/// from, and what it is coloured as.
fn as_shown(entry: &str) -> Cow<'_, str> {
    match lined_up_under(entry, PROMPT.len()) {
        Some(shown) => Cow::Owned(shown),
        None => Cow::Borrowed(entry),
    }
}

/// The whitespace a continuation line opens with, given the entry before
/// the cursor: the prompt's width, which lines the code up under the first
/// line as it would be in a file (see [`lined_up_under`]), and then the
/// column [`continuation_indent`] says the next line belongs at.
fn auto_indent(before: &str) -> String {
    " ".repeat(PROMPT.len() + continuation_indent(&as_shown(before)))
}

/// Spans of `shown` (`typed` as [`as_shown`] has it) moved to where they
/// are in `typed`: each line of `shown` is the same line of `typed` with
/// some of its leading spaces taken off.
fn shown_to_typed<T>(typed: &str, shown: &str, spans: Vec<((usize, usize), T)>) -> Vec<((usize, usize), T)> {
    if typed.len() == shown.len() {
        return spans;
    }
    // where each line of `shown` starts, and how many bytes `typed`'s is
    // ahead there
    let mut lines: Vec<(usize, usize)> = Vec::new();
    let (mut at_shown, mut at_typed) = (0, 0);
    for (s, t) in shown.split('\n').zip(typed.split('\n')) {
        lines.push((at_shown, at_typed + (t.len() - s.len()) - at_shown));
        at_shown += s.len() + 1;
        at_typed += t.len() + 1;
    }
    let moved = |at: usize| at + lines.iter().rev().find(|(start, _)| *start <= at).map_or(0, |(_, ahead)| *ahead);
    spans.into_iter().map(|((a, b), t)| ((moved(a), moved(b)), t)).collect()
}

/// The column the line after `code` belongs at, as a file has it, by what
/// layout makes of `code` (`idyllic_layout`):
///
/// - a level (two columns) in from the line above, after what opens a block
///   or wants a body: `where`, `of`, `with`, `let`, `=`, `->`, `if`,
///   `then`, `else`, `in`, a `\`, a `|` or an open bracket;
/// - the line above's own indentation after an operator or a comma, which
///   want more of the same expression, and under a guard (`| c = e`), where
///   the next guard goes;
/// - otherwise where the next item of the innermost block still open goes:
///   level with its first, as `case x of A -> 1` over `B -> 2` has it; and
///   at the left edge, where the next declaration or equation starts, when
///   no block is open (after `id : a -> a`, `id x = x`).
fn continuation_indent(code: &str) -> usize {
    use idyllic_lexer::token::Token;
    let line_start = |at: usize| code[..at].rfind('\n').map_or(0, |i| i + 1);
    let column = |at: usize| code[line_start(at)..at].chars().count();
    let indent_at = |at: usize| {
        let line = &code[line_start(at)..];
        line.len() - line.trim_start_matches(' ').len()
    };
    let lexed = idyllic_lexer::tokenize(code);
    let written = |t: &Token| !matches!(t, Token::Newline | Token::VLBrace | Token::VRBrace | Token::VSemi);
    let Some(last) = lexed.tokens.iter().rev().find(|t| written(&t.node)) else {
        // nothing yet, or only a comment: where the line above is
        return code.rsplit('\n').next().map_or(0, |l| l.len() - l.trim_start_matches(' ').len());
    };
    let own = indent_at(last.span.start);
    let first_on_line = lexed.tokens.iter().find(|t| written(&t.node) && t.span.start >= line_start(last.span.start));
    match &last.node {
        Token::Where | Token::Of | Token::With | Token::Cocase | Token::Let | Token::Eq | Token::RArrow | Token::If | Token::Then
        | Token::Else | Token::In | Token::BackSlash | Token::Bar | Token::LParen | Token::LBracket | Token::LBrace => return own + 2,
        Token::OpIdent(_) | Token::ConOpIdent(_) | Token::Comma => return own.max(2),
        _ => {}
    }
    if first_on_line.is_some_and(|t| t.node == Token::Bar) {
        return own;
    }
    // inside a bracket layout is suspended: what is in it goes on a level
    // in from where it was opened
    let mut brackets: Vec<usize> = Vec::new();
    for t in lexed.tokens.iter().filter(|t| t.span.start <= last.span.start) {
        match t.node {
            Token::LParen | Token::LBracket | Token::LBrace => brackets.push(t.span.start),
            Token::RParen | Token::RBracket | Token::RBrace => {
                brackets.pop();
            }
            _ => {}
        }
    }
    if let Some(&open) = brackets.last() {
        return indent_at(open) + 2;
    }
    // the blocks still open after the last token written, each with the
    // column of its first item once it has one (the file's own, at the left
    // edge, among them); those layout closes at the end of the text, after
    // it, are still open for the next line
    let laid = idyllic_layout::layout(&idyllic_span::LineIndex::new(code), &lexed.tokens);
    let mut open: Vec<Option<usize>> = Vec::new();
    for t in &laid.tokens {
        match t.node {
            Token::VLBrace => open.push(None),
            Token::VRBrace => {
                open.pop();
            }
            ref n if written(n) => {
                if let Some(top @ None) = open.last_mut() {
                    *top = Some(column(t.span.start));
                }
                if t.span == last.span {
                    break;
                }
            }
            _ => {}
        }
    }
    open.iter().rev().find_map(|c| *c).unwrap_or(0)
}

/// Opens a continuation line already indented.  Bound to Enter, where it
/// only fires while the entry is unfinished (a whole one still falls through
/// to the validator and is submitted), and to the keys that always break
/// the line: Alt-Enter, Shift-Enter, Ctrl-J.
struct AutoIndent {
    always: bool,
}

impl ConditionalEventHandler for AutoIndent {
    fn handle(&self, _: &Event, _: RepeatCount, _: bool, ctx: &EventContext<'_>) -> Option<Cmd> {
        if !self.always && !needs_continuation(ctx.line()) {
            return None;
        }
        // a blank line ends a multi-line entry, with no indent to hold it
        // open
        if !self.always && ctx.line().contains('\n') && ctx.line().rsplit('\n').next().is_some_and(|l| l.trim().is_empty())
        {
            return None;
        }
        let before = &ctx.line()[..ctx.pos()];
        Some(Cmd::Insert(1, format!("\n{}", auto_indent(before))))
    }
}

/// `Ctrl-F`: the finder, over the prompt.  What is chosen goes on the
/// prompt at the cursor; a `use` it needs is kept for when the line is
/// submitted, since nothing can be run from inside the line editor.
struct FindKey {
    catalog: Arc<RwLock<Catalog>>,
    needs: Arc<Mutex<Vec<String>>>,
}

impl ConditionalEventHandler for FindKey {
    fn handle(&self, _: &Event, _: RepeatCount, _: bool, _: &EventContext<'_>) -> Option<Cmd> {
        let catalog = self.catalog.read().ok()?;
        match finder::pick(&catalog) {
            Ok(Some(choice)) => {
                if let (Some(line), Ok(mut needs)) = (choice.needs, self.needs.lock()) {
                    if !needs.contains(&line) {
                        needs.push(line);
                    }
                }
                Some(Cmd::Insert(1, choice.text))
            }
            // closed without choosing, or the terminal would not have it:
            // the line goes back as it was
            _ => Some(Cmd::Repaint),
        }
    }
}

/// The way out: abandon the entry being typed, or, when there is none, leave.
/// Bound to Ctrl-C and its relatives, so that whichever "get me out of here"
/// key your hands know does what you meant — out of a half-typed multi-line
/// entry first, then out of the REPL.
struct Escape;

impl ConditionalEventHandler for Escape {
    fn handle(&self, _: &Event, _: RepeatCount, _: bool, ctx: &EventContext) -> Option<Cmd> {
        // `EndOfFile` only ends the session on an empty line, so ask for it
        // only then
        Some(if ctx.line().is_empty() { Cmd::EndOfFile } else { Cmd::Interrupt })
    }
}

/// Ctrl-C everywhere, Ctrl-\ (the terminal's "quit"), and on Windows Ctrl-Z,
/// which is end-of-input there.  (On Unix Ctrl-Z suspends, and is left
/// alone.)  Ctrl-D already leaves from an empty prompt.  Escape itself is not
/// bound: it is the prefix of every Alt- key.
fn escape_keys() -> Vec<rustyline::KeyEvent> {
    let mut keys = vec![rustyline::KeyEvent::ctrl('C'), rustyline::KeyEvent::ctrl('\\')];
    if cfg!(windows) {
        keys.push(rustyline::KeyEvent::ctrl('Z'));
    }
    keys
}

/// The line editor's keys: vim's, as the notebook's editor has them,
/// unless `keys = "helix"` in `config.toml`, when they are rustyline's own
/// (Emacs's: it has no Helix keys).
fn edit_mode() -> rustyline::EditMode {
    match idyll::notebook::editor::Keys::from_config() {
        idyll::notebook::editor::Keys::Vim => rustyline::EditMode::Vi,
        idyll::notebook::editor::Keys::Helix => rustyline::EditMode::Emacs,
    }
}

/// What to do after a command.
pub enum Flow {
    Continue,
    Quit,
}

/// Styling for what the REPL itself prints, following the same colour
/// decision as the diagnostics.
struct Paint {
    on: bool,
}

impl Paint {
    fn wrap(&self, code: &str, s: &str) -> String {
        if self.on { format!("\x1b[{code}m{s}\x1b[0m") } else { s.to_string() }
    }
    fn heading(&self, s: &str) -> String {
        self.wrap("1;32", s)
    }
    fn command(&self, s: &str) -> String {
        self.wrap("36", s)
    }
    fn strong(&self, s: &str) -> String {
        self.wrap("1;36", s)
    }
    fn dim(&self, s: &str) -> String {
        self.wrap("2", s)
    }
    fn bold(&self, s: &str) -> String {
        self.wrap("1", s)
    }
}

pub struct Repl {
    opts: Options,
    /// print each entry's Cut before its result
    cut: bool,
    paint: Paint,
    /// declarations stay in scope for later entries
    session: Session,
    /// report how long every entry took: `:time` turns it on and off
    timing: bool,
    /// the last entry that was code, for `:ir` with nothing after it
    /// (and the session's declarations as they were before it, which may
    /// now include the entry's own)
    last: Option<(String, String)>,
    /// what the finder and completion know of, refreshed after every entry
    catalog: Arc<RwLock<Catalog>>,
    names: complete::Names,
    /// what the session's names are, by spelling, for the prompt's colours
    spelled: highlight::Spelled,
    /// Which step of the tour is showing, if any.  The tour is not a mode:
    /// the prompt between steps is the ordinary one, and this is only where
    /// `:next` and `:try` carry on from.
    tour: Option<usize>,
    /// how many of the current step's examples `:try` has handed over
    tried: usize,
    /// what `:try` left to go on the prompt, instead of an empty line
    pending: Option<String>,
    /// the `use` lines that names chosen with `Ctrl-F` need, run before the
    /// line they were chosen for
    needs: Arc<Mutex<Vec<String>>>,
    /// whether a pop-up can be shown: stdout is a terminal
    tui: bool,
    /// the package the REPL is inside, if it was started in one
    live: Option<Live>,
    /// what to say once the banner is up
    notice: Vec<String>,
}

impl Repl {
    /// A REPL inside a package, read already (see [`live::load`]), whose
    /// check was `checked`: one with errors is not entered, and the REPL
    /// starts without it.
    pub fn new(opts: &Options, cut: bool, package: Option<(Live, pipeline::Output)>) -> Repl {
        let mut repl = Repl {
            opts: *opts,
            cut,
            paint: Paint { on: opts.style.color },
            session: Session::default(),
            timing: false,
            last: None,
            catalog: Arc::new(RwLock::new(Catalog::default())),
            names: complete::Names::default(),
            spelled: highlight::Spelled::default(),
            tour: None,
            tried: 0,
            pending: None,
            needs: Arc::default(),
            tui: std::io::stdout().is_terminal(),
            live: None,
            notice: Vec::new(),
        };
        if let Some((live, checked)) = package {
            if checked.has_errors() {
                repl.notice.push(package_errors(&live, checked, opts.style));
                repl.notice.push(repl.paint.dim(&format!(
                    "({} has errors, so the REPL starts without it; it is read again once a file changes)",
                    live.name()
                )));
                // (watched still: fixing it brings it in)
                repl.live = Some(live);
            } else {
                repl.session = Session::in_package(live.loaded.clone());
                repl.live = Some(live);
            }
        }
        repl.refresh();
        repl
    }

    /// Whether the session is inside its package: it may not be, when the
    /// package did not check as the REPL started.
    fn inside(&self) -> bool {
        self.session.package().is_some()
    }


    /// What the banner says of the package the REPL is in.
    fn loaded_line(&self) -> Option<String> {
        let live = self.live.as_ref()?;
        let others: Vec<String> = live.modules().into_iter().map(|(path, _)| path).filter(|p| !p.is_empty()).collect();
        let root = live.modules().first().map_or(String::new(), |(_, f)| live.shown(Path::new(f)));
        let mut line = format!("  {} {} ({root}): what its root module defines and uses is in scope", self.paint.strong("Package"), live.name());
        if !others.is_empty() {
            line.push_str(&format!(", and its modules {} by name", others.join(", ")));
        }
        if let Some(body) = self.session.package().and_then(|p| p.left_out()) {
            let first = body.lines().next().unwrap_or("");
            line.push_str(&format!("\n  (without the expression its root ends in, `{first}`)"));
        }
        Some(line)
    }

    /// Read the package again if its files changed since it was read (or
    /// whatever they are, with `force`), and enter what was defined since
    /// into it again.
    fn reload(&mut self, force: bool) {
        let Some(live) = &self.live else {
            if force {
                println!("{}", self.paint.dim("(there is no package to read again: `idyll repl` inside one reads it)"));
            }
            return;
        };
        let changed = live.changed();
        if changed.is_empty() && !force {
            return;
        }
        let what: Vec<String> = changed.iter().map(|f| live.shown(f)).collect();
        let dir = live.dir.clone();
        match live::load(&dir, &self.opts) {
            Err(why) => {
                println!("{}", self.paint.dim(&format!("(could not read the package again: {why})")));
                if let Some(live) = &mut self.live {
                    live.seen();
                }
            }
            Ok((fresh, checked)) if checked.has_errors() => {
                println!("{}", package_errors(&fresh, checked, self.opts.style));
                let keeping = if self.inside() { "the version that last checked is kept" } else { "the REPL carries on without it" };
                println!("{}", self.paint.dim(&format!("({} has errors, so {keeping}; it is read again once a file changes)", fresh.name())));
                self.live = Some(fresh);
            }
            Ok((fresh, checked)) => {
                let _ = checked;
                let dropped = self.session.reload(Some(fresh.loaded.clone()), &self.opts);
                let kept = self.session.entries().len();
                let because = if what.is_empty() { String::new() } else { format!(": {} changed", what.join(", ")) };
                println!("{}", self.paint.dim(&format!("(read {} again{because})", fresh.name())));
                for d in &dropped {
                    let first = d.entry.lines().next().unwrap_or("");
                    println!("{}", self.paint.dim(&format!("(dropped `{first}`, which no longer checks:)")));
                    println!("{}", idyllic_diagnostics::render_map(&d.output.diagnostics, &d.output.sources, self.opts.style).trim_end());
                }
                if !dropped.is_empty() || kept > 0 {
                    println!("{}", self.paint.dim(&format!("({kept} of what was defined is kept, {} dropped)", dropped.len())));
                }
                self.live = Some(fresh);
                self.last = None;
                self.refresh();
            }
        }
    }

    /// The text before an entry that `use` lines are looked for in: the
    /// session's, after the root module's inside a package.
    fn earlier(&self) -> String {
        match self.session.package() {
            Some(p) => format!("{}\n{}", p.root_code(), self.session.source()),
            None => self.session.source(),
        }
    }

    /// Bring what the finder and completion know of up to date with the
    /// session.
    fn refresh(&mut self) {
        let source = self.session.source();
        let earlier = self.earlier();
        let checked = self.session.check(&Options { live: false, ..self.opts });
        let decls = Decl::all(&checked.declarations, &|ty| idyll::find::bare(&earlier, ty));
        self.names = complete::Names::new(&decls, COMMAND_NAMES);
        self.spelled = highlight::Spelled::new(&decls);
        if let Ok(mut catalog) = self.catalog.write() {
            *catalog = Catalog::new(Index::new(decls), source, Some(self.opts));
        }
    }

    /// Handle one line or block typed at the prompt: a command, or code.
    pub fn handle(&mut self, entry: &str) -> Flow {
        let entry = join_continuations(entry);
        let trimmed = entry.trim();
        // what was edited since the last entry is what this one sees
        if !matches!(trimmed, ":r" | ":reload" | ":q" | ":quit") {
            self.reload(false);
        }
        if trimmed.starts_with(':') {
            return self.command(trimmed);
        }
        let code = self.read_as_shown(trimmed);
        self.last = Some((self.session.source().to_string(), code.clone()));
        self.enter(&code, false, self.timing);
        self.refresh();
        Flow::Continue
    }

    /// The entry as it is to be read: as it shows, if it is lined up under
    /// the first line ([`lined_up_under`]), as an entry typed with
    /// [`AutoIndent`]'s help is, unless the entry as typed checks and that
    /// does not, or both have errors and it has fewer (so that what is wrong
    /// is said of what was meant): code pasted with indentation of its own
    /// is read as it was written.
    fn read_as_shown(&mut self, entry: &str) -> String {
        let Some(shown) = lined_up_under(entry, PROMPT.len()) else { return entry.to_string() };
        let mut errors = |code: &str| {
            let checked = self.session.enter_in(code, &self.opts, Mode::Check);
            checked.output.diagnostics.iter().filter(|d| d.is_error()).count()
        };
        let as_shown = errors(&shown);
        if as_shown == 0 || errors(entry) >= as_shown { shown } else { entry.to_string() }
    }

    fn command(&mut self, cmd: &str) -> Flow {
        let (name, rest) = match cmd.find(char::is_whitespace) {
            Some(i) => (&cmd[..i], cmd[i..].trim()),
            None => (cmd, ""),
        };
        let words: Vec<&str> = rest.split_whitespace().collect();
        match (name, words.as_slice()) {
            (":quit" | ":q", _) => return Flow::Quit,
            (":reset", _) => {
                self.session.reset();
                self.refresh();
                println!("{}", self.paint.dim("(every definition is forgotten)"));
            }
            (":help" | ":h" | ":?", _) => self.help(),
            (":t" | ":type", []) => println!("{}", self.paint.dim("(:t takes an expression to check)")),
            (":t" | ":type", _) => self.enter(rest, true, false),
            (":module" | ":browse", []) => self.module(),
            (":module" | ":browse", [name]) => self.module_of(name),
            (":reload" | ":r", _) => self.reload(true),
            (":goals", _) => self.goals(),
            (":time", []) => {
                self.timing = !self.timing;
                let now = if self.timing { "on" } else { "off" };
                println!("{}", self.paint.dim(&format!("(timing every entry: {now})")));
            }
            (":time", _) => {
                self.last = Some((self.session.source().to_string(), rest.to_string()));
                self.enter(rest, false, true);
                self.refresh();
            }
            (":find", _) => self.find(rest),
            (":prove", _) => self.prove(rest),
            (":ir", _) => self.ir(rest),
            (":tour", []) => match self.tour {
                Some(at) => self.show_step(at),
                None => self.contents(),
            },
            (":tour", ["off" | "end" | "stop"]) => {
                self.tour = None;
                println!("{}", self.paint.dim("(the tour is over; everything you defined is still here)"));
            }
            (":tour", [what]) => match (Section::named(what), what.parse::<usize>()) {
                (Some(section), _) => match section.first() {
                    Some(at) => self.show_step(at),
                    None => println!("{}", self.paint.dim("(that section has no steps yet)")),
                },
                (_, Ok(n)) if (1..=STEPS.len()).contains(&n) => self.show_step(n - 1),
                _ => {
                    println!("{}", self.paint.dim(&format!("(there is no step or section called {what})")));
                    self.contents();
                }
            },
            (":next" | ":n", _) => match self.tour {
                Some(at) if at + 1 < STEPS.len() => self.show_step(at + 1),
                Some(_) => {
                    self.tour = None;
                    println!(
                        "{}",
                        self.paint.dim(
                            "(that was the last step. The tour grows as Idyll does; TUTORIAL.md has everything in detail.)"
                        )
                    );
                }
                None => self.show_step(0),
            },
            (":back" | ":b", _) => match self.tour {
                Some(at) if at > 0 => self.show_step(at - 1),
                _ => self.show_step(0),
            },
            (":try", _) => match self.tour {
                Some(at) => {
                    let examples = STEPS[at].examples;
                    // round again rather than refusing: a step is worth
                    // running twice
                    if self.tried >= examples.len() {
                        self.tried = 0;
                    }
                    self.pending = Some(examples[self.tried].source.to_string());
                    self.tried += 1;
                }
                None => println!("{}", self.paint.dim("(`:tour` first, and `:try` will offer what to type)")),
            },
            _ => println!("{}", self.paint.dim(&format!("(unknown command {name}; :help lists them)"))),
        }
        Flow::Continue
    }

    /// Check an entry, and run it on Glade unless `type_only`.
    fn enter(&mut self, entry: &str, type_only: bool, timed: bool) {
        let started = Instant::now();
        let mut entered = if type_only {
            self.session.enter_in(entry, &self.opts, Mode::Check)
        } else {
            self.session.enter(entry, &self.opts)
        };
        let took = started.elapsed();
        if let Some(report) = entered.output.cut_report().filter(|_| self.cut && !type_only) {
            print!("{report}");
        }
        if type_only {
            entered.output.printed.clear();
        }
        let shown = entered.output.display("<interactive>", &entered.source, self.opts.style);
        println!("{}", if self.opts.style.color { self.coloured(&shown, &entered.output) } else { shown });
        if timed {
            println!("{}", self.paint.dim(&format!("({:.1} ms, checked, lowered and run on Glade)", took.as_secs_f64() * 1000.0)));
        }
    }

    /// What an entry said, with what it defined, or the type of its value,
    /// painted as the prompt paints code (see [`highlight::Theme`]).
    fn coloured(&self, shown: &str, output: &pipeline::Output) -> String {
        let theme = highlight::Theme::detect();
        shown
            .split('\n')
            .map(|line| {
                if let Some((x, ty)) = output.decls.iter().find(|(x, ty)| line == format!("{x} : {ty}")) {
                    return theme.signature(x, ty);
                }
                match &output.body_type {
                    Some(ty) if line.ends_with(&format!(": {ty}")) => {
                        format!("{}{}", &line[..line.len() - ty.len()], theme.type_text(ty))
                    }
                    _ => line.to_string(),
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn help(&self) {
        println!();
        for (cmd, what) in COMMANDS {
            println!("  {}  {what}", self.paint.command(&format!("{cmd:<28}")));
        }
        println!();
        println!("  {} completes names and commands.", self.paint.strong("Tab"));
        println!(
            "  {} finds a declaration, by name or by a type like {}; {} and a type looks for a term of it.",
            self.paint.strong("Ctrl-F"),
            self.paint.command("Int -> String"),
            self.paint.command("?")
        );
        println!(
            "  {}: {} / {} start a new line; a signature, or a line ending in {} or {}, keeps reading.",
            self.paint.strong("Several lines"),
            self.paint.command("Alt-Enter"),
            self.paint.command("Ctrl-J"),
            self.paint.command("where"),
            self.paint.command("=")
        );
        println!("  A blank line ends an entry of several lines.");
        println!();
    }

    /// `:module`: every definition made so far, with its type.
    fn module(&self) {
        if let Some(line) = self.loaded_line() {
            println!("{line}");
        }
        let own = self.session.own();
        if own.is_empty() {
            println!("{}", self.paint.dim("(nothing defined yet)"));
            return;
        }
        for (name, ty) in &own {
            if self.opts.style.color {
                println!("{}", highlight::Theme::detect().signature(name, ty));
            } else {
                println!("{name} : {ty}");
            }
        }
    }

    /// `:module <name>`: what a module of the package declares, with its
    /// type: the root's (by the package's name, or `Main`), or a child's by
    /// its path (`Syntax`, `Geometry.Shapes`).
    fn module_of(&self, name: &str) {
        let Some(live) = &self.live else {
            println!("{}", self.paint.dim("(there is no package: `idyll repl` inside one reads it)"));
            return;
        };
        let name = name.strip_prefix(&format!("{}.", live.name())).unwrap_or(name);
        let modules = live.modules();
        let root = name == live.name() || name == "Main" || name == "Lib";
        let Some((path, file)) = modules.iter().find(|(p, _)| if root { p.is_empty() } else { p == name }) else {
            let names: Vec<&str> = modules.iter().map(|(p, _)| p.as_str()).filter(|p| !p.is_empty()).collect();
            println!(
                "{}",
                self.paint.dim(&format!("(no module {name} in {}; it has {}{})", live.name(), live.name(), names.iter().map(|n| format!(", {n}")).collect::<String>()))
            );
            return;
        };
        let checked = self.session.check(&Options { live: false, ..self.opts });
        let own: Vec<_> = checked.declarations.iter().filter(|d| d.package.is_none() && !d.prelude && d.file == *file && !d.name.starts_with("__") && !d.name.contains('#')).collect();
        let shown = if path.is_empty() { live.name().to_string() } else { path.clone() };
        println!("{}", self.paint.dim(&format!("({shown}, {})", live.shown(Path::new(file)))));
        if own.is_empty() {
            println!("{}", self.paint.dim("(it declares nothing)"));
        }
        for d in own {
            let bare = d.name.strip_prefix(&format!("{path}.")).unwrap_or(&d.name);
            println!("{bare} : {}", d.shown);
        }
    }

    /// `:goals`: the goals, `?name`, left in what is defined so far, each
    /// with its type and the variables in scope where it is.
    fn goals(&self) {
        let goals = self.session.goals();
        if goals.is_empty() {
            println!("{}", self.paint.dim("(no goals)"));
            return;
        }
        for d in &goals {
            println!("{}", d.labels.first().map_or(d.message.clone(), |l| l.message.clone()));
            for line in d.help.iter().flat_map(|h| h.lines()) {
                println!("{}", self.paint.dim(line));
            }
        }
    }

    /// Run the `use` lines that names chosen with `Ctrl-F` asked for, each
    /// printed first.
    pub fn run_needs(&mut self) {
        let needs = self.needs.lock().map(|mut n| std::mem::take(&mut *n)).unwrap_or_default();
        for line in needs {
            println!("{}", self.paint.dim(&line));
            let _ = self.handle(&line);
        }
    }

    /// `:find`: the best answers to a query, by name or by type.
    fn find(&self, query: &str) {
        let Ok(catalog) = self.catalog.read() else { return };
        if query.trim_start().starts_with('?') {
            drop(catalog);
            return self.prove(query.trim_start().trim_start_matches('?'));
        }
        let hits = catalog.index.search_with(&idyll::find::Query::parse(query), 12, &|i, _| catalog.in_scope(i));
        if hits.is_empty() {
            println!("{}", self.paint.dim("(nothing matches)"));
        }
        for hit in hits {
            let d = &catalog.index.decls[hit.decl];
            let from = match (d.module.as_str(), catalog.reach(hit.decl)) {
                ("", _) => String::new(),
                ("Prelude", _) => "  (prelude)".to_string(),
                (_, finder::Reach::NeedsUse(line)) => format!("  ({line})"),
                (package, finder::Reach::Via(alias)) => format!("  ({package}, as {alias}.{})", d.short()),
                (package, _) => format!("  ({package})"),
            };
            println!(
                "{} {}{}",
                self.paint.dim(&format!("{:<6}", d.kind.label())),
                idyllic_diagnostics::printable(&d.headline()),
                self.paint.dim(&idyllic_diagnostics::printable(&from))
            );
        }
    }

    /// `:prove`: terms of a type, found and checked.
    fn prove(&self, goal: &str) {
        let Ok(catalog) = self.catalog.read() else { return };
        match idyll::prove::prove(&catalog.earlier, goal, &catalog.index.decls, &self.opts, 8) {
            Ok(found) if found.is_empty() => println!(
                "{}",
                self.paint.dim("(no term found: a goal that needs a `case`, or more than three deep, is beyond the search)")
            ),
            Ok(found) => {
                for term in found {
                    println!("{term}");
                }
            }
            Err(why) => println!("{}", why.trim_end()),
        }
    }

    /// `:ir`: a block of code at each stage of the compiler.
    fn ir(&mut self, rest: &str) {
        let stage_names: Vec<&str> = inspect::STAGES.iter().map(|(n, _)| *n).collect();
        // `:ir core,cut <code>` asks for those stages only
        let (wanted, code): (Vec<&str>, &str) = match rest.split_once(char::is_whitespace) {
            Some((first, code)) if first.split(',').all(|s| stage_names.contains(&s)) => {
                (first.split(',').collect(), code.trim())
            }
            None if !rest.is_empty() && rest.split(',').all(|s| stage_names.contains(&s)) => (rest.split(',').collect(), ""),
            _ => (Vec::new(), rest),
        };
        let (earlier, code) = if code.is_empty() {
            match &self.last {
                Some(last) => last.clone(),
                None => {
                    println!("{}", self.paint.dim("(:ir takes a block of code, or shows the last entry: there is none yet)"));
                    println!();
                    for (name, what) in inspect::STAGES {
                        println!("  {}  {what}", self.paint.command(&format!("{name:<8}")));
                    }
                    println!();
                    return;
                }
            }
        } else {
            (self.session.source().to_string(), code.to_string())
        };
        let inspection = inspect::inspect(&earlier, &code, &Options { live: false, ..self.opts }, &wanted);
        let about = |name: &str| inspect::STAGES.iter().find(|(n, _)| *n == name).map_or("", |(_, a)| a).to_string();
        let tabs: Vec<Tab> = inspection
            .stages
            .into_iter()
            .map(|(name, text)| Tab {
                name: name.to_string(),
                about: about(name),
                text: text.unwrap_or_else(|why| format!("({why})")),
            })
            .collect();
        let title = code.lines().next().unwrap_or("").to_string();
        if self.tui && !tabs.is_empty() {
            if let Err(e) = viewer::show(Viewer::new(&title, tabs)) {
                println!("{}", self.paint.dim(&format!("(the viewer could not open: {e})")));
            }
        } else {
            for tab in tabs {
                println!("{}", self.paint.heading(&format!("── {} ── {}", tab.name, tab.about)));
                println!("{}", tab.text);
                println!();
            }
        }
        if let Some(errors) = inspection.errors {
            println!("{}", errors.trim_end());
        }
    }

    /// What the tour has to offer: its sections, and where each begins.
    /// Shown before anything has started, because a tour whose shape you
    /// cannot see is one you have to take in order.
    fn contents(&self) {
        let p = &self.paint;
        println!();
        println!("  {}", p.heading("A tour of Idyll"));
        println!();
        for section in Section::ALL {
            let steps: Vec<(usize, &tour::Step)> =
                STEPS.iter().enumerate().filter(|(_, s)| s.section == section).collect();
            let Some((first, _)) = steps.first() else { continue };
            println!(
                "  {} {} steps, from {}",
                p.strong(&format!("{:<22}", section.title())),
                steps.len(),
                p.command(&format!(":tour {}", first + 1))
            );
            for (i, step) in &steps {
                println!("    {:>3}. {}", i + 1, step.title);
            }
            println!();
        }
        println!("  {} starts at the beginning, and a section can be started by name:", p.command(":next"));
        println!("  {} or {}.", p.command(":tour grades"), p.command(":tour dependent"));
        println!("  The examples define names, so take it again after a {}.", p.command(":reset"));
        println!();
    }

    /// Show step `at`, and remember that it is where we are.  What follows
    /// is the ordinary prompt: a step is something to read and then try,
    /// not a question to answer.
    fn show_step(&mut self, at: usize) {
        let p = &self.paint;
        let step = &STEPS[at];
        println!();
        println!("  {}  {}", p.heading(&tour::heading(at)), p.dim(&format!("({})", step.section.title())));
        println!();
        for line in step.text {
            if line.is_empty() {
                println!();
            } else {
                println!("  {line}");
            }
        }
        println!();
        for (i, ex) in step.examples.iter().enumerate() {
            let number = format!("{}.", i + 1);
            let mut lines = ex.source.lines();
            let first = lines.next().unwrap_or("");
            let rest: Vec<&str> = lines.collect();
            let note = match ex.rejected_with {
                Some(_) => format!("   {}", p.dim("(an error, on purpose)")),
                None => String::new(),
            };
            if rest.is_empty() {
                println!("  {} {first}{note}", p.strong(&number));
            } else {
                println!("  {} {first}", p.strong(&number));
                let last = rest.len() - 1;
                for (j, line) in rest.iter().enumerate() {
                    let tail = if j == last { note.as_str() } else { "" };
                    println!("  {} {line}{tail}", " ".repeat(number.len()));
                }
            }
        }
        println!();
        println!("  {} puts the next of those on the prompt (an empty line runs it),", p.command(":try"));
        println!("  {} moves on, {} goes back.", p.command(":next"), p.command(":back"));
        println!();
        self.tour = Some(at);
        self.tried = 0;
    }
}

/// What is wrong with a package, each error where it is, its files named
/// from the package's directory.
fn package_errors(live: &Live, mut checked: pipeline::Output, style: idyllic_diagnostics::OutputStyle) -> String {
    for i in 0..checked.sources.files().len() {
        let name = checked.sources.files()[i].name.clone();
        if Path::new(&name).is_absolute() {
            checked.sources.set_name(i, live.shown(Path::new(&name)));
        }
    }
    idyllic_diagnostics::render_map(&checked.diagnostics, &checked.sources, style).trim_end().to_string()
}

/// The banner the REPL starts with, as Meadow's was: the logo, the name and
/// version, and the few commands and keys to start with. Short, so that the
/// name is still on the screen at the first prompt; everything else there is
/// to say is `:help`'s.
fn banner(p: &Paint, package: Option<String>) -> String {
    let mut out = String::new();
    let mut line = |s: &str| {
        out.push_str(s);
        out.push('\n');
    };
    line("");
    line(&p.heading(LOGO));
    line("");
    line(&format!("  {}  {}", p.bold("Welcome to the Idyll interactive environment!"), p.dim(crate::VERSION)));
    line("");
    if let Some(package) = package {
        line(&package);
        line("");
    }
    line(&format!(
        "  {} commands and keys   {} a tour   {} quit",
        p.strong(":help"),
        p.strong(":tour"),
        p.strong(":q")
    ));
    line(&format!(
        "  {} completes   {} finds a declaration   {} starts a new line",
        p.strong("Tab"),
        p.strong("Ctrl-F"),
        p.strong("Ctrl-J")
    ));
    line("");
    out
}

/// The REPL; inside the package `package` is in (`idyll repl [path]`), if
/// given.
pub fn run(opts: &Options, cut: bool, package: Option<&Path>) -> ExitCode {
    run_starting(opts, cut, package, None)
}

/// The same, with `first` entered before the first prompt, as if typed.
pub fn run_starting(opts: &Options, cut: bool, package: Option<&Path>, first: Option<&str>) -> ExitCode {
    let package = match package {
        None => None,
        Some(path) => match live::load(path, opts) {
            Ok(loaded) => Some(loaded),
            Err(why) => {
                eprintln!("error: {why}");
                return ExitCode::FAILURE;
            }
        },
    };
    let editor = Config::builder()
        .max_history_size(1000)
        .map(|b| b.completion_type(rustyline::CompletionType::List).edit_mode(edit_mode()).build())
        .and_then(Editor::<ReplHelper, DefaultHistory>::with_config);
    let mut rl = match editor {
        Ok(rl) => rl,
        Err(e) => {
            eprintln!("error: cannot start the line editor: {e}");
            return ExitCode::FAILURE;
        }
    };
    let mut repl = Repl::new(opts, cut, package);
    let mut config = idyll::user_dirs::Watch::config();
    rl.set_helper(Some(ReplHelper {
        names: repl.names.clone(),
        colour: opts.style.color,
        spelled: repl.spelled.clone(),
        ..ReplHelper::default()
    }));
    for key in escape_keys() {
        rl.bind_sequence(key, EventHandler::Conditional(Box::new(Escape)));
    }
    rl.bind_sequence(
        rustyline::KeyEvent::ctrl('F'),
        EventHandler::Conditional(Box::new(FindKey { catalog: repl.catalog.clone(), needs: repl.needs.clone() })),
    );
    // keys that always break the line, on terminals that report them
    for key in [
        KeyEvent(KeyCode::Enter, Modifiers::ALT),
        KeyEvent(KeyCode::Enter, Modifiers::SHIFT),
        rustyline::KeyEvent::ctrl('J'),
    ] {
        rl.bind_sequence(key, EventHandler::Conditional(Box::new(AutoIndent { always: true })));
    }
    // plain Enter continues an unfinished entry, indented, and otherwise
    // falls through to the validator, which submits it
    rl.bind_sequence(
        KeyEvent(KeyCode::Enter, Modifiers::NONE),
        EventHandler::Conditional(Box::new(AutoIndent { always: false })),
    );
    // a missing history file is the normal first-run case
    let history = history_file();
    if let Some(file) = &history {
        let _ = rl.load_history(file);
    }
    print!("{}", banner(&repl.paint, repl.loaded_line()));
    for line in std::mem::take(&mut repl.notice) {
        println!("{line}");
    }
    if let Some(entry) = first
        && let Flow::Quit = repl.handle(entry)
    {
        return ExitCode::SUCCESS;
    }

    loop {
        // `:try` leaves an example on the prompt instead of running it, so
        // that it can be read and changed first
        // the prompt colours what is typed by reading it against the
        // session, so it has the session while a line is read
        if let Some(h) = rl.helper_mut() {
            h.session = Some(std::mem::take(&mut repl.session));
            *h.seen.borrow_mut() = None;
        }
        // keys changed in `config.toml` since the last line apply to this one
        if config.changed() {
            rl.set_edit_mode(edit_mode());
        }
        let read = match repl.pending.take() {
            Some(text) => rl.readline_with_initial(PROMPT, (&text, "")),
            None => rl.readline(PROMPT),
        };
        if let Some(session) = rl.helper_mut().and_then(|h| h.session.take()) {
            repl.session = session;
        }
        match read {
            Ok(raw) => {
                let entry = raw.trim_end();
                if entry.trim().is_empty() {
                    continue;
                }
                let _ = rl.add_history_entry(entry);
                if let Some(file) = &history {
                    let _ = rl.append_history(file);
                }
                // a name chosen with `Ctrl-F` that was not in scope asked
                // for a `use`, and it goes first -- said out loud, so that
                // nothing comes into scope without it being on the screen
                repl.run_needs();
                if let Flow::Quit = repl.handle(entry) {
                    break;
                }
                // what was defined is completable, and findable, now
                if let Some(h) = rl.helper_mut() {
                    h.names = repl.names.clone();
                    h.spelled = repl.spelled.clone();
                }
            }
            // an escape key with an entry half typed discards it; with
            // nothing typed it arrives as Eof, like Ctrl-D, and leaves
            Err(ReadlineError::Interrupted) => continue,
            Err(ReadlineError::Eof) => break,
            Err(e) => {
                eprintln!("readline error: {e}");
                break;
            }
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_banner_names_idyll_and_its_version_and_stays_short() {
        let shown = banner(&Paint { on: false }, None);
        assert!(shown.contains(LOGO), "{shown}");
        assert!(shown.contains("Welcome to the Idyll interactive environment!"), "{shown}");
        assert!(shown.contains(crate::VERSION), "{shown}");
        for start in [":help", ":tour", ":q", "Tab", "Ctrl-F", "Ctrl-J"] {
            assert!(shown.contains(start), "{start} is not in the banner:\n{shown}");
        }
        assert!(!shown.to_lowercase().contains("meadow"), "{shown}");
        // the logo, the welcome and two lines of keys: the name is still on
        // the screen at the first prompt
        assert!(shown.lines().count() <= 14, "{shown}");
        // nothing coloured when colour is off
        assert!(!shown.contains('\x1b'), "{shown}");
    }

    #[test]
    fn the_banner_says_which_package_the_repl_is_in() {
        let shown = banner(&Paint { on: false }, Some("  Package App (src/Main.idl)".into()));
        let welcome = shown.find("Welcome").expect("a welcome");
        let package = shown.find("Package App").expect("the package");
        let keys = shown.find(":help").expect("the keys");
        assert!(welcome < package && package < keys, "{shown}");
    }

    #[test]
    fn a_whole_line_is_submitted_and_half_of_one_is_not() {
        assert!(!needs_continuation("1 + 2"));
        assert!(!needs_continuation("double n = n * 2"));
        assert!(!needs_continuation(":t 1"));
        // a signature, which is half a declaration
        assert!(needs_continuation("double : Int -> Int"));
        assert!(needs_continuation("(++) : String -> String -> String"));
        // something that wants more
        assert!(needs_continuation("effect Ask where"));
        assert!(needs_continuation("f x ="));
        assert!(needs_continuation("(1 +"));
        assert!(needs_continuation("1 + \\"));
        // a string with a bracket in it is not open
        assert!(!needs_continuation("\"(\""));
    }

    #[test]
    fn several_lines_end_at_a_blank_one() {
        assert!(needs_continuation("double : Int -> Int\ndouble n = n * 2"));
        assert!(!needs_continuation("double : Int -> Int\ndouble n = n * 2\n"));
        assert!(!needs_continuation("double : Int -> Int\ndouble n = n * 2\n   "));
        // `:ir` with code under it is code
        assert!(needs_continuation(":ir\ndouble n = n * 2"));
        assert!(!needs_continuation(":ir\ndouble n = n * 2\n"));
    }

    #[test]
    fn lines_lined_up_under_the_first_are_moved_past_the_prompt() {
        assert_eq!(
            lined_up_under("id : {a : Type} -> a -> a\n  id x = x", 2).as_deref(),
            Some("id : {a : Type} -> a -> a\nid x = x")
        );
        assert_eq!(lined_up_under("f : Int -> Int\n  f x =\n    x + 1\n", 2).as_deref(), Some("f : Int -> Int\nf x =\n  x + 1\n"));
        // typed at the left edge, or pasted: nothing to move
        assert_eq!(lined_up_under("id : a -> a\nid x = x", 2), None);
        assert_eq!(lined_up_under("f : Int -> Int\nf x =\n  x + 1", 2), None);
        // deeper than the prompt: a body under its head, lined up
        assert_eq!(lined_up_under("f x =\n    x + 1", 2).as_deref(), Some("f x =\n  x + 1"));
        // one line under the prompt: nothing to move
        assert_eq!(lined_up_under("f x =\n    x + 1\n y", 2), None);
        assert_eq!(lined_up_under("1 + 2", 2), None);
    }

    #[test]
    fn an_entry_is_read_as_it_shows_only_when_that_reads_better() {
        let shown = std::thread::scope(|s| {
            let worker = std::thread::Builder::new().stack_size(256 << 20).spawn_scoped(s, || {
                let opts = Options { debug: false, style: idyllic_diagnostics::OutputStyle::PLAIN, live: false };
                let mut repl = Repl::new(&opts, false, None);
                [
                    // Chris's: the equation lined up under the signature
                    repl.read_as_shown("id : {a : Type} -> a -> a\n  id x = x"),
                    // a signature over its continuation checks as typed
                    repl.read_as_shown("f : Int\n  -> Int"),
                    // both readings wrong: the one that says less is wrong
                    repl.read_as_shown("h : Int -> Int\n  h x = x + \"s\""),
                ]
            });
            worker.expect("a thread").join().unwrap()
        });
        assert_eq!(shown[0], "id : {a : Type} -> a -> a\nid x = x");
        // (read either way, it is the same signature)
        assert!(shown[1] == "f : Int\n  -> Int" || shown[1] == "f : Int\n-> Int");
        assert_eq!(shown[2], "h : Int -> Int\nh x = x + \"s\"");
    }

    /// How each of `entries` is read, after what `before` defines.
    fn read_after(before: &'static [&'static str], entries: &'static [&'static str]) -> Vec<String> {
        std::thread::scope(|s| {
            // (the REPL runs the compiler on this much stack)
            let worker = std::thread::Builder::new().stack_size(256 << 20).spawn_scoped(s, || {
                let opts = Options { debug: false, style: idyllic_diagnostics::OutputStyle::PLAIN, live: false };
                let mut repl = Repl::new(&opts, false, None);
                for b in before {
                    let done = repl.session.enter_in(b, &opts, Mode::Check);
                    assert!(!done.output.has_errors(), "{b}: {:?}", done.output.diagnostics);
                    repl.enter(b, false, false);
                }
                entries.iter().map(|e| repl.read_as_shown(e)).collect()
            });
            worker.expect("a thread").join().unwrap()
        })
    }

    #[test]
    #[ignore = "known bug: an instance or a `where` indented by two loses what is in it"]
    fn known_bug_a_block_typed_two_in_stays_a_block() {
        let before = &["trait Named (a : Type) where\n    name : a -> String\n    name x = \"?\"", "data Foo = Foo"];
        // moved left, each checks: the block is empty, and what was in it is
        // a definition of its own
        let entries = &["instance Named Foo where\n  name x = \"foo\"", "f n = y where\n  y = 1"];
        assert_eq!(read_after(before, entries), entries);
    }

    #[test]
    #[ignore = "known bug: a signature with a `=>` in it is submitted before its equation is typed"]
    fn known_bug_a_signature_with_a_constraint_waits_for_its_equation() {
        assert!(needs_continuation("same : a -> a -> Bool"));
        assert!(needs_continuation("same : Eq a => a -> a -> Bool"));
    }

    /// Every program of a corpus, typed as the prompt has it -- each line
    /// under the first, the prompt's width in -- is the program again, and is
    /// not submitted before its last line.
    #[test]
    fn a_program_typed_under_the_prompt_is_the_program() {
        let corpus = include_str!("../../compiler/idyllic/tests/corpus/handwritten.txt").replace("\r\n", "\n");
        let mut programs = 0;
        for program in corpus.split("\n%%%\n").map(|p| p.trim_matches('\n')).filter(|p| p.contains('\n') && !p.starts_with(':')) {
            let typed = program.replace('\n', &format!("\n{}", " ".repeat(PROMPT.len())));
            assert_eq!(as_shown(&typed), program);
            // where each of its characters is in what was typed
            let every: Vec<_> = program.char_indices().filter(|(_, c)| *c != '\n').map(|(i, c)| ((i, i + c.len_utf8()), c)).collect();
            for ((a, b), c) in shown_to_typed(&typed, program, every) {
                assert_eq!(typed.get(a..b), Some(&*c.to_string()), "of {program:?}");
            }
            // (Enter on a line with nothing in it is what submits it)
            for (at, _) in program.match_indices('\n').skip(1) {
                let line = program[..at].rsplit('\n').next().unwrap_or("");
                assert_eq!(needs_continuation(&program[..at]), !line.trim().is_empty(), "{:?}", &program[..at]);
            }
            programs += 1;
        }
        assert!(programs > 100, "only {programs} programs of several lines");
    }

    #[test]
    fn a_continuation_is_indented_as_its_block_wants() {
        // a block, or a body, a level in
        assert_eq!(continuation_indent("effect Ask where"), 2);
        assert_eq!(continuation_indent("f x ="), 2);
        assert_eq!(continuation_indent("f x =\n  case x of"), 4);
        assert_eq!(continuation_indent("f x =\n  let y = x\n      z = y in"), 8);
        // the next item of the block still open, level with its first
        assert_eq!(continuation_indent("effect Ask where\n  ask : () -> Int"), 2);
        assert_eq!(continuation_indent("f x = case x of A -> 1"), 16);
        assert_eq!(continuation_indent("f x =\n  case x of\n    A -> 1"), 4);
        // the next declaration: after a signature, its equation
        assert_eq!(continuation_indent("double : Int -> Int"), 0);
        assert_eq!(continuation_indent("id : {a : Type} -> a -> a"), 0);
        assert_eq!(continuation_indent("f x =\n  x + 1"), 0);
        // more of the same expression, and the next guard
        assert_eq!(continuation_indent("f x = x +"), 2);
        assert_eq!(continuation_indent("f x =\n    x +"), 4);
        assert_eq!(continuation_indent("abs n\n  | n < 0 = 0 - n"), 2);
        // inside a bracket, a level in from the line it opened on
        assert_eq!(continuation_indent("xs = [ 1\n"), 2);
        // a string with a bracket in it opens nothing
        assert_eq!(continuation_indent("s = \"(\""), 0);
    }

    #[test]
    fn what_is_coloured_in_what_shows_is_coloured_where_it_was_typed() {
        let typed = "id : a -> a\n  id x = x";
        let shown = as_shown(typed);
        assert_eq!(shown, "id : a -> a\nid x = x");
        let spans = shown_to_typed(typed, &shown, vec![((0, 2), ()), ((12, 14), ()), ((19, 20), ())]);
        let words: Vec<&str> = spans.iter().map(|((a, b), _)| &typed[*a..*b]).collect();
        assert_eq!(words, ["id", "id", "x"]);
    }

    #[test]
    fn enter_lines_a_continuation_up_under_the_first_line() {
        // the prompt's width, so that it sits as it would in a file
        assert_eq!(auto_indent("id : {a : Type} -> a -> a"), "  ");
        assert_eq!(auto_indent("effect Ask where"), "    ");
        // what is already lined up is read as the file it shows
        assert_eq!(auto_indent("f x =\n    let y = x"), " ".repeat(2 + 6));
        assert_eq!(auto_indent("f x =\n    case x of\n      A -> 1"), " ".repeat(2 + 4));
    }
}
