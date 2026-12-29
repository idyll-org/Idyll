//! Macros written in Idyll: `pass! { … }` runs `pass`, an ordinary Idyll
//! function of a package this one depends on, on the tokens between the
//! brackets, and what it answers takes the call's place (docs/MACROS.md).
//!
//! It happens after layout and before parsing, on each module's tokens:
//!
//! 1. a call is a name touching a `!` touching an opening bracket; it stands
//!    where a declaration does if an item starts there, and otherwise where
//!    an expression does;
//! 2. its tokens are written as an Idyll expression that builds their
//!    `List Std.Macro.TokenTree` -- a block laid out by indentation as a
//!    `Laid` of its items -- each with the place it was written at;
//! 3. a program of the module's `use`s of other packages and
//!    `Std.Macro.expanding .. name (..)` is checked against the package's
//!    dependencies, linked, and run on the reference interpreter;
//! 4. the tokens it answers are written as text, a file of their own, laid
//!    out, and put in the call's place, each token the macro passed through
//!    given back the place it was written at.
//!
//! A call that asks for a compile-time binding nothing has defined yet is
//! set aside and run again once a round has defined something; when nothing
//! more can be, it is answered that there is none.

use crate::pipeline::{self, Deps, Lexed, Options, PackageSource, Stage};
use idyllic_diagnostics::Diagnostic;
use idyllic_lexer::keyword::Soft;
use idyllic_lexer::token::Token;
use idyllic_span::{SourceMap, Span, Spanned};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// The steps one call may take: what runs at compile time runs in every
/// build and in the editor, so one that runs away is stopped, and said to
/// have, rather than waited on. A macro of this repository's takes fewer
/// than 10^5 (a derive may take more: see `crate::derive::FUEL`).
const FUEL: u64 = 200_000_000;

/// How many macro calls a package's expansion may make, each nested one
/// counted, and how many tokens they may be given and write in all: an
/// expansion that calls itself twice, or doubles what it is given, nests no
/// deeper than [`DEPTH`] and yet runs 2^64 calls, or writes 2^64 tokens. A
/// package of this repository's makes a few dozen calls, of a few hundred
/// tokens. `IDYLL_MACRO_CALLS` and `IDYLL_MACRO_TOKENS` say otherwise.
const CALLS: usize = 1_000;
const TOKENS: usize = 200_000;

/// The steps a package's macro calls may take in all, so that a call that
/// runs away spends what the package has, and no call after it runs: a
/// thousand calls could otherwise take [`FUEL`] steps each. (A call of
/// Lingua's `syntax!` takes about 1.2 · 10^7.) `IDYLL_MACRO_STEPS` says
/// otherwise.
const STEPS: u64 = FUEL;

/// How long, in seconds, a package's macros, or its derives, may run in
/// all: what they are given is compiled as a program, each time, and run,
/// and the steps are not all there is to that. The editor runs them again
/// as the package is edited, and answers nothing meanwhile, so it gives
/// them less ([`editing`]). `IDYLL_MACRO_SECONDS` says otherwise, in both.
const SECONDS: u64 = 60;
pub const EDITOR_SECONDS: u64 = 10;

/// What the environment variable `name` says a budget is, or `default`.
fn budget<T: std::str::FromStr>(name: &str, default: T) -> T {
    std::env::var(name).ok().and_then(|n| n.parse().ok()).unwrap_or(default)
}

thread_local! {
    /// Whether the compiler is run for an editor on this thread ([`editing`]).
    static EDITING: Cell<bool> = const { Cell::new(false) };
}

/// `f`, with what runs while a package is compiled (its macros, its
/// derives) given the editor's time, [`EDITOR_SECONDS`], rather than a
/// build's: as the language server runs it.
pub fn editing<R>(f: impl FnOnce() -> R) -> R {
    let outer = EDITING.with(|e| e.replace(true));
    let out = f();
    EDITING.with(|e| e.set(outer));
    out
}

/// When a package's macros, or its derives, have run as long as they may.
#[derive(Clone, Copy)]
pub(crate) struct Deadline {
    at: Instant,
    seconds: u64,
}

impl Deadline {
    /// From now.
    pub(crate) fn start() -> Deadline {
        let default = if EDITING.with(Cell::get) { EDITOR_SECONDS } else { SECONDS };
        let seconds = budget("IDYLL_MACRO_SECONDS", default);
        Deadline { at: Instant::now() + Duration::from_secs(seconds), seconds }
    }

    pub(crate) fn passed(&self) -> bool {
        Instant::now() >= self.at
    }

    /// What is said of a run stopped by it.
    pub(crate) fn why(&self) -> String {
        format!("ran for more than {} seconds", self.seconds)
    }
}

/// How much more memory a macro's or a derive's run may take than the
/// process held when it started, before it is stopped, where that can be
/// read (it is the whole process's, so it is generous).
const MEMORY: u64 = 2 << 30;

/// What watches a compile-time run (see `idyll_eval::evaluate_watched`):
/// it is stopped once it has taken [`MEMORY`] more than there was when it
/// started, or `deadline` has passed; and `stopped` is set if it was.
pub(crate) fn watch<'s>(deadline: Deadline, stopped: &'s Cell<bool>) -> impl FnMut(u64) -> Option<String> + 's {
    let start = resident();
    move |_| {
        let why = if deadline.passed() {
            Some(format!("it {}", deadline.why()))
        } else {
            let (Some(start), Some(now)) = (start, resident()) else { return None };
            (now > start + MEMORY).then(|| format!("it took more than {} MiB of memory", MEMORY >> 20))
        };
        stopped.set(why.is_some());
        why
    }
}

/// How much memory the process holds, in bytes, where that can be read.
fn resident() -> Option<u64> {
    if cfg!(target_os = "linux") {
        let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
        let pages: u64 = statm.split_whitespace().nth(1)?.parse().ok()?;
        Some(pages * 4096)
    } else {
        None
    }
}

/// How deep expansions may nest: a macro's answer may call macros, whose
/// answers may too, up to here.
const DEPTH: usize = 64;

#[doc(hidden)]
pub type Tok = Spanned<Token>;

/// Expand every macro call in `files`, the package's modules as laid out.
pub(crate) fn expand(
    package: &PackageSource,
    deps: Deps<'_>,
    opts: &Options,
    files: &mut [Lexed],
    sources: &mut SourceMap,
    diagnostics: &mut Vec<Diagnostic>,
) {
    expand_noting(package, deps, opts, files, sources, diagnostics, &mut Vec::new());
}

/// What a package's expansion came to (see [`expanded`]): each file it
/// wrote, with where it starts and what it says; what the expansion said
/// itself (not what the lexer said of a file a macro wrote); and each
/// module's tokens, expanded.
#[doc(hidden)]
pub struct Expanded {
    pub files: Vec<(String, usize, String)>,
    pub diagnostics: Vec<Diagnostic>,
    pub modules: Vec<Vec<Tok>>,
}

/// The macros of `package` expanded against `deps`, as the front of the
/// pipeline expands them, and what that came to; nothing if it has none.
/// What the bootstrap compiler's expansion is held to (`tests/boot.rs`).
#[doc(hidden)]
pub fn expanded(package: &PackageSource, deps: Deps<'_>) -> Option<Expanded> {
    pipeline::with_std(&package.name, deps, |deps| {
        let mut diagnostics = Vec::new();
        let mut sources = SourceMap::default();
        let mut files: Vec<Lexed> = package.modules.iter().map(|m| pipeline::lex(&mut sources, &m.file, &m.text, &mut diagnostics)).collect();
        let (written, before) = (sources.files().len(), diagnostics.len());
        let mut foreign = Vec::new();
        if !expand_noting(package, deps, &pipeline::MACRO_OPTIONS, &mut files, &mut sources, &mut diagnostics, &mut foreign) {
            return None;
        }
        let files_written = sources.files()[written..].iter().map(|f| (f.name.clone(), f.base, f.text.clone())).collect();
        let said = diagnostics.into_iter().enumerate().skip(before).filter(|(k, _)| !foreign.contains(k)).map(|(_, d)| d).collect();
        Some(Expanded { files: files_written, diagnostics: said, modules: files.into_iter().map(|f| f.tokens).collect() })
    })
}

/// [`expand`], noting in `foreign` which of `diagnostics` the lexer said of
/// a file a macro wrote; whether there was anything to expand.
fn expand_noting(
    package: &PackageSource,
    deps: Deps<'_>,
    opts: &Options,
    files: &mut [Lexed],
    sources: &mut SourceMap,
    diagnostics: &mut Vec<Diagnostic>,
    foreign: &mut Vec<usize>,
) -> bool {
    if !files.iter().any(|f| !calls_in(&f.tokens).is_empty() || f.tokens.iter().any(|t| matches!(&t.node, Token::LowerIdent(m) if m == Soft::Macro.word()))) {
        return false;
    }
    let mut run = Expander {
        foreign,
        package,
        deps,
        opts,
        sources,
        diagnostics,
        fresh: 0,
        scope: Vec::new(),
        patterns: Vec::new(),
        calls: 0,
        tokens: 0,
        steps: 0,
        deadline: Deadline::start(),
        spent: None,
    };
    // the package's pattern macros, each taken out of its module: a call to
    // one is answered by its rules, wherever in the package it is
    for f in files.iter_mut() {
        run.take_patterns(&mut f.tokens);
    }
    // every call of every module, run in rounds until none waits on a name
    // that could still be defined
    let uses: Vec<String> = files.iter().map(|f| run.uses_in(&f.tokens)).collect();
    let mut pending: Vec<(usize, Call)> = Vec::new();
    for (i, f) in files.iter().enumerate() {
        pending.extend(calls_in(&f.tokens).into_iter().map(|c| (i, c)));
    }
    let mut done: Vec<(usize, Call, Vec<Tok>)> = Vec::new();
    let mut settled = false;
    loop {
        let before = (run.scope.len(), run.patterns.len());
        let mut waiting = Vec::new();
        for (i, call) in pending {
            let (name, at) = (call.name.clone(), call.at);
            match run.call(&files[i].tokens, &call, &uses[i], settled, 0) {
                Ran::Written(tokens) => done.push((i, call, tokens)),
                Ran::Waiting => waiting.push((i, call)),
                Ran::Failed => done.push((i, call, Vec::new())),
            }
            // the budget spent, said once, at the call written in the
            // package that spent the last of it
            if let Some(Some(why)) = run.spent.as_mut().map(Option::take) {
                run.diagnostics.push(
                    Diagnostic::error(format!("expanding {name}! {why}"))
                        .label(at, "this call")
                        .help(format!(
                            "a package's macros may make {} calls, those their answers make included, be given and write {} tokens, \
                             and take {} steps and {} seconds in all: one whose answer calls it again more than once, or doubles what it is given, \
                             never stops (docs/MACROS.md)",
                            budget("IDYLL_MACRO_CALLS", CALLS),
                            budget("IDYLL_MACRO_TOKENS", TOKENS),
                            budget("IDYLL_MACRO_STEPS", STEPS),
                            run.deadline.seconds
                        )),
                );
            }
        }
        if waiting.is_empty() {
            break;
        }
        // nothing new was defined: what is waited on never will be
        if (run.scope.len(), run.patterns.len()) == before {
            settled = true;
        }
        pending = waiting;
    }
    // each file's calls put in, from its end, so that what is before a call
    // stays where it is
    done.sort_by_key(|(i, c, _)| (*i, std::cmp::Reverse(c.start)));
    for (i, call, written) in done {
        splice(&mut files[i].tokens, &call, written);
    }
    true
}

/// A call: the name's token, the `!`, and the bracketed run, `start..end`
/// in the module's tokens; the name as written; and whether it stands where
/// a declaration does.
#[derive(Clone, Debug)]
struct Call {
    start: usize,
    end: usize,
    name: String,
    at: Span,
    item: bool,
}

/// The calls in `tokens`, outermost: one inside another's brackets is the
/// outer macro's to pass on.
/// Where the `@cfg(..)`s right before the item at `i` start, a line of their
/// own each or on its line, if there are any.
fn cfg_before(tokens: &[Tok], i: usize) -> Option<usize> {
    let mut start = None;
    let mut j = i;
    loop {
        // past the `;` that ended the attribute's line
        let mut k = j;
        if k > 0 && matches!(tokens[k - 1].node, Token::VSemi | Token::Semi) {
            k -= 1;
        }
        if k == 0 || tokens[k - 1].node != Token::RParen {
            return start;
        }
        let mut depth = 0usize;
        let mut open = k - 1;
        loop {
            match tokens[open].node {
                Token::RParen => depth += 1,
                Token::LParen => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
            if open == 0 {
                return start;
            }
            open -= 1;
        }
        let is_cfg = open >= 2 && tokens[open - 2].node == Token::At && matches!(&tokens[open - 1].node, Token::LowerIdent(w) if w == "cfg");
        if !is_cfg {
            return start;
        }
        start = Some(open - 2);
        j = open - 2;
    }
}

fn calls_in(tokens: &[Tok]) -> Vec<Call> {
    let mut calls = Vec::new();
    let mut i = 0;
    while i + 2 < tokens.len() {
        let name = match &tokens[i].node {
            Token::LowerIdent(s) | Token::QualLower(s) => s.clone(),
            _ => {
                i += 1;
                continue;
            }
        };
        let touching = tokens[i + 1].node == Token::Bang && tokens[i + 1].span.start == tokens[i].span.end;
        let opens = matches!(tokens[i + 2].node, Token::LParen | Token::LBracket | Token::LBrace);
        if !(touching && opens) {
            i += 1;
            continue;
        }
        let Some(close) = matching(tokens, i + 2) else {
            i += 1;
            continue;
        };
        let item = i == 0 || matches!(tokens[i - 1].node, Token::VSemi | Token::Semi | Token::VLBrace);
        let at = Span::new(tokens[i].span.start, tokens[close].span.end);
        calls.push(Call { start: i, end: close + 1, name, at, item });
        i = close + 1;
    }
    calls
}

/// The token that closes the bracket at `open`.
fn matching(tokens: &[Tok], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (j, t) in tokens.iter().enumerate().skip(open) {
        match t.node {
            Token::LParen | Token::LBracket | Token::LBrace => depth += 1,
            Token::RParen | Token::RBracket | Token::RBrace => {
                depth -= 1;
                if depth == 0 {
                    return Some(j);
                }
            }
            _ => {}
        }
    }
    None
}

/// Put what a call wrote in its place.
fn splice(tokens: &mut Vec<Tok>, call: &Call, written: Vec<Tok>) {
    let mut end = call.end;
    // a declaration that wrote nothing leaves no empty item behind
    if call.item && written.is_empty() && matches!(tokens.get(end).map(|t| &t.node), Some(Token::VSemi | Token::Semi)) {
        end += 1;
    }
    let written = if call.item {
        written
    } else {
        let mut wrapped = vec![Spanned::new(Token::LParen, Span::at(call.at.start))];
        wrapped.extend(written);
        wrapped.push(Spanned::new(Token::RParen, Span::at(call.at.end)));
        wrapped
    };
    tokens.splice(call.start..end, written);
}

enum Ran {
    Written(Vec<Tok>),
    Waiting,
    Failed,
}

struct Expander<'a, 'd> {
    /// which of `diagnostics` the lexer said of a file a macro wrote
    foreign: &'a mut Vec<usize>,
    package: &'a PackageSource,
    deps: Deps<'d>,
    opts: &'a Options,
    sources: &'a mut SourceMap,
    diagnostics: &'a mut Vec<Diagnostic>,
    /// where the next expansion's `fresh` names are numbered from
    fresh: i64,
    /// the package's compile-time bindings so far: each name, and the Idyll
    /// that builds its datum
    scope: Vec<(String, String)>,
    /// the package's pattern macros: each name, and the Idyll that builds
    /// its rules as tokens
    patterns: Vec<(String, String)>,
    /// how many calls have been run, how many tokens they were given and
    /// wrote, and how many steps they took
    calls: usize,
    tokens: usize,
    steps: u64,
    /// when the package's macros have run as long as they may
    deadline: Deadline,
    /// once one of those is more than a package may spend, why (until it
    /// is said)
    spent: Option<Option<String>>,
}

impl Expander<'_, '_> {
    /// Take each `macro name where …` declaration out of `tokens`, keeping
    /// its rules.
    fn take_patterns(&mut self, tokens: &mut Vec<Tok>) {
        let mut i = 0;
        while i + 3 < tokens.len() {
            let starts = i == 0 || matches!(tokens[i - 1].node, Token::VSemi | Token::VLBrace | Token::Semi);
            let is_macro = matches!(&tokens[i].node, Token::LowerIdent(m) if m == Soft::Macro.word());
            let name = match &tokens[i + 1].node {
                Token::LowerIdent(n) => Some(n.clone()),
                _ => None,
            };
            let (true, true, Some(name)) = (starts, is_macro, name) else {
                i += 1;
                continue;
            };
            if tokens[i + 2].node != Token::Where || tokens[i + 3].node != Token::VLBrace {
                self.diagnostics.push(
                    Diagnostic::error(format!("macro {name} is written `macro {name} where` and its rules, one to a line"))
                        .label(Span::new(tokens[i].span.start, tokens[i + 1].span.end), "this macro"),
                );
                i += 1;
                continue;
            }
            // a `@cfg` is read by the parser, after every macro is taken
            // out: on a macro it would be left on what comes next
            if let Some(at) = cfg_before(tokens, i) {
                self.diagnostics.push(
                    Diagnostic::error("@cfg goes on a declaration, not a macro: macros are expanded before any condition is read")
                        .label(Span::new(tokens[at].span.start, tokens[i + 1].span.end), format!("on macro {name}")),
                );
                tokens.drain(at..i);
                i = at;
            }
            // the block, to its closing brace
            let mut depth = 0usize;
            let mut end = i + 3;
            while end < tokens.len() {
                match tokens[end].node {
                    Token::VLBrace => depth += 1,
                    Token::VRBrace => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
                end += 1;
            }
            let end = end.min(tokens.len() - 1);
            match self.reflect(&tokens[i + 3..=end]) {
                Ok(block) => match self.patterns.iter().find(|(n, _)| *n == name) {
                    // (the same declaration, written again by a call that was
                    // run again)
                    Some((_, b)) if *b == block => {}
                    Some(_) => self.diagnostics.push(Diagnostic::error(format!("macro {name} is declared twice")).label(tokens[i + 1].span, "again here")),
                    None => self.patterns.push((name, block)),
                },
                Err((span, why)) => self.diagnostics.push(Diagnostic::error(why.clone()).label(span, why)),
            }
            // and the `;` that ended it, so no empty declaration is left
            let mut cut = end + 1;
            if matches!(tokens.get(cut).map(|t| &t.node), Some(Token::VSemi | Token::Semi)) {
                cut += 1;
            }
            tokens.drain(i..cut.min(tokens.len()));
        }
    }

    /// The text of the module's `use`s of other packages, which is what the
    /// program that runs a macro can see.
    fn uses_in(&self, tokens: &[Tok]) -> String {
        // (the standard library's macros, `quote!` among them, are every
        // package's to call)
        let mut heads: Vec<String> = self.deps.direct.iter().map(|(n, _)| n.to_string()).collect();
        heads.push("Std".into());
        let mut out = String::new();
        let mut i = 0;
        while i < tokens.len() {
            let starts = i == 0 || matches!(tokens[i - 1].node, Token::VSemi | Token::VLBrace);
            if !(starts && tokens[i].node == Token::Use) {
                i += 1;
                continue;
            }
            let mut j = i + 1;
            while j < tokens.len() && !matches!(tokens[j].node, Token::VSemi | Token::VRBrace | Token::Semi) {
                j += 1;
            }
            let text = self.text_of(tokens[i].span.start, tokens[j - 1].span.end);
            // `use A.B as C (..)`: kept if it starts at a package, or at a
            // name one kept before gave
            let words: Vec<&str> = text.split_whitespace().collect();
            let head = words.get(1).map(|p| p.split('.').next().unwrap_or("").to_string()).unwrap_or_default();
            if heads.contains(&head) {
                let alias = words.iter().position(|w| *w == Soft::As.word()).and_then(|k| words.get(k + 1));
                let last = words.get(1).and_then(|p| p.split('.').last()).map(|s| s.trim_end_matches(".*").to_string());
                if let Some(a) = alias {
                    heads.push(a.trim_end_matches(|c: char| !c.is_alphanumeric()).to_string());
                } else if let Some(l) = last {
                    heads.push(l);
                }
                out.push_str(&text);
                out.push('\n');
            }
            i = j;
        }
        out
    }

    fn text_of(&self, start: usize, end: usize) -> String {
        match self.sources.locate(start) {
            Some((file, at)) => {
                let f = self.sources.file(file);
                f.text.get(at..at + (end - start)).unwrap_or("").to_string()
            }
            None => String::new(),
        }
    }

    /// Run one call, and anything its answer calls in turn.
    fn call(&mut self, tokens: &[Tok], call: &Call, uses: &str, settled: bool, depth: usize) -> Ran {
        // (what is left once the budget is spent expands to nothing)
        if self.spent.is_some() {
            return Ran::Failed;
        }
        if self.deadline.passed() {
            self.spent = Some(Some(self.deadline.why()));
            return Ran::Failed;
        }
        self.calls += 1;
        if self.calls > budget("IDYLL_MACRO_CALLS", CALLS) {
            self.spent = Some(Some(format!("made more than {} macro calls", budget("IDYLL_MACRO_CALLS", CALLS))));
            return Ran::Failed;
        }
        if depth > DEPTH {
            self.diagnostics.push(Diagnostic::error(format!("{}! expands into itself more than {DEPTH} deep", call.name)).label(call.at, "this call"));
            return Ran::Failed;
        }
        self.tokens += call.end - call.start;
        if self.tokens > budget("IDYLL_MACRO_TOKENS", TOKENS) {
            self.spent = Some(Some(format!("was given and wrote more than {} tokens", budget("IDYLL_MACRO_TOKENS", TOKENS))));
            return Ran::Failed;
        }
        let input = match self.reflect(&tokens[call.start + 3..call.end - 1]) {
            Ok(input) => input,
            Err((span, why)) => {
                self.diagnostics.push(Diagnostic::error(why.clone()).label(span, why));
                return Ran::Failed;
            }
        };
        let scope = list(self.scope.iter().map(|(n, d)| format!("({}, {d})", crate::derive::quote(n))).collect());
        // a pattern macro of the package is its rules; anything else, a
        // function its `use`s bring in
        let run = match self.patterns.iter().find(|(n, _)| *n == call.name) {
            Some((n, block)) => format!("Std.Macro.rules {} {block}", crate::derive::quote(n)),
            None => call.name.clone(),
        };
        let text = format!(
            "{uses}\nStd.Macro.expanding {} {scope} {} ({run}) {input}\n",
            if settled { "True" } else { "False" },
            self.fresh,
        );
        let source = PackageSource::single(&format!("{}'macro", self.package.name), "<macro>", &text);
        let checked = pipeline::build(&source, self.deps, self.opts, false, Stage::Link);
        if let Some(problem) = checked.diagnostics.iter().find(|d| d.is_error()) {
            let simple = call.name.rsplit('.').next().unwrap_or(&call.name);
            let not_found = problem.message.contains("not in scope") && problem.message.contains(simple);
            // a macro's answer may still declare a pattern macro of that name
            if not_found && !settled {
                return Ran::Waiting;
            }
            let report = if not_found {
                Diagnostic::error(format!("no macro {} in scope", call.name))
                    .label(call.at, format!("this runs {}, which is not in scope here", call.name))
                    .help("a macro is a function List Std.Macro.TokenTree -> List Std.Macro.TokenTree ! Std.Macro.Expand, brought in with a `use` from a package this one depends on (docs/MACROS.md)")
            } else {
                Diagnostic::error(format!("{}! could not be run: {}", call.name, problem.message))
                    .label(call.at, format!("{} should be a List Std.Macro.TokenTree -> List Std.Macro.TokenTree ! Std.Macro.Expand", call.name))
                    .help(problem.labels.first().map(|l| l.message.clone()).unwrap_or_default())
            };
            self.diagnostics.push(report);
            return Ran::Failed;
        }
        let Some(checked) = checked.checked else { return Ran::Failed };
        let mut world = idyllic_world::World::captured();
        // what the package has left, if that is less than a call may take
        let steps = budget("IDYLL_MACRO_STEPS", STEPS);
        let fuel = FUEL.min(steps.saturating_sub(self.steps));
        let stopped = Cell::new(false);
        let ran = idyll_eval::evaluate_watched(&checked, fuel, &mut world, &mut watch(self.deadline, &stopped));
        self.steps += match &ran {
            Some(Ok(outcome)) => outcome.steps,
            _ => fuel,
        };
        let outcome = match ran {
            Some(Ok(outcome)) => outcome,
            Some(Err(idyll_eval::EvalError::OutOfFuel)) if fuel < FUEL => {
                self.spent = Some(Some(format!("took more than {steps} steps in all")));
                return Ran::Failed;
            }
            Some(Err(e)) => {
                let ran_away = stopped.get() || e == idyll_eval::EvalError::OutOfFuel;
                let why = match e {
                    idyll_eval::EvalError::OutOfFuel => format!("it took more than {FUEL} steps"),
                    e => e.to_string(),
                };
                self.diagnostics.push(Diagnostic::error(format!("{}! did not finish: {why}", call.name)).label(call.at, "this call"));
                // (one that ran away has spent what the package had: no
                // call after it runs, each to run away in turn)
                if ran_away {
                    self.spent = Some(None);
                }
                return Ran::Failed;
            }
            None => return Ran::Failed,
        };
        match read_expansion(&outcome.value) {
            Some(Expansion::Waiting) => Ran::Waiting,
            Some(Expansion::Failed(at, why)) => {
                let span = at.map(|(a, b)| Span::new(a, b)).unwrap_or(call.at);
                let mut d = Diagnostic::error(format!("{}!: {why}", call.name)).label(span, why);
                if span != call.at {
                    d = d.label(call.at, "the call that said so");
                }
                self.diagnostics.push(d);
                Ran::Failed
            }
            Some(Expansion::Answered(trees, defined, warnings, next)) => {
                self.fresh = next;
                for (name, datum) in defined {
                    self.scope.retain(|(n, _)| *n != name);
                    self.scope.push((name, datum));
                }
                for w in warnings {
                    self.diagnostics.push(Diagnostic::warning(format!("{}!: {w}", call.name)).label(call.at, w));
                }
                self.write(&trees, call, uses, settled, depth)
            }
            None => {
                self.diagnostics.push(Diagnostic::error(format!("{}! answered something that is not tokens", call.name)).label(call.at, "this call"));
                Ran::Failed
            }
        }
    }

    /// What a macro answered, as the tokens that go in the call's place.
    fn write(&mut self, trees: &[Tree], call: &Call, uses: &str, settled: bool, depth: usize) -> Ran {
        // (counted before it is written out: a doubling one's last answer
        // is most of what it wrote)
        self.tokens += count(trees);
        if self.tokens > budget("IDYLL_MACRO_TOKENS", TOKENS) {
            self.spent = Some(Some(format!("was given and wrote more than {} tokens", budget("IDYLL_MACRO_TOKENS", TOKENS))));
            return Ran::Failed;
        }
        let mut out = Rendered::default();
        out.trees(trees, call.item);
        // a place counts only if it is a place in what is being compiled:
        // one a macro made up, or kept from the file it was compiled in,
        // is no place here
        let sources = &*self.sources;
        out.places.retain(|(_, span)| match (sources.locate(span.start), sources.locate(span.end)) {
            (Some((a, _)), Some((b, _))) => a == b,
            _ => false,
        });
        let (line, _) = self
            .sources
            .locate(call.at.start)
            .map(|(f, at)| {
                let file = self.sources.file(f);
                (file.text[..at.min(file.text.len())].matches('\n').count() + 1, file.name.clone())
            })
            .unwrap_or((0, String::new()));
        let file_name = self.sources.locate(call.at.start).map(|(f, _)| self.sources.file(f).name.clone()).unwrap_or_default();
        let name = format!("<expanded {}! at {}:{line}>", call.name, short(&file_name));
        let before = self.diagnostics.len();
        let lexed = pipeline::lex(self.sources, &name, &out.text, self.diagnostics);
        self.foreign.extend(before..self.diagnostics.len());
        if self.diagnostics.len() > before {
            self.diagnostics.push(Diagnostic::error(format!("what {}! wrote is not Idyll", call.name)).label(call.at, format!("it wrote {name}")));
            return Ran::Failed;
        }
        // each token the macro passed through, where it was written
        let mut tokens: Vec<Tok> = lexed.tokens;
        for t in tokens.iter_mut() {
            let local = (t.span.start - lexed.base, t.span.end - lexed.base);
            if let Ok(k) = out.places.binary_search_by_key(&local, |p| p.0) {
                t.span = out.places[k].1;
            }
        }
        // the file's own block, which the call's place already has
        if matches!(tokens.first().map(|t| &t.node), Some(Token::VLBrace)) {
            tokens.remove(0);
        }
        if matches!(tokens.last().map(|t| &t.node), Some(Token::VRBrace)) {
            tokens.pop();
        }
        // no empty declarations: a `;` at either end, or one after another
        // (comments and blank lines a macro wrote leave nothing between)
        let semi = |t: &Tok| matches!(t.node, Token::VSemi | Token::Semi);
        tokens.dedup_by(|b, a| semi(a) && semi(b));
        while tokens.first().is_some_and(semi) {
            tokens.remove(0);
        }
        while tokens.last().is_some_and(semi) {
            tokens.pop();
        }
        // pattern macros it declared, for every call in the package
        if call.item {
            self.take_patterns(&mut tokens);
        }
        // calls in what it wrote, expanded in turn
        let inner = calls_in(&tokens);
        if inner.is_empty() {
            return Ran::Written(tokens);
        }
        let mut results = Vec::new();
        for c in inner {
            match self.call(&tokens, &c, uses, settled, depth + 1) {
                Ran::Written(ts) => results.push((c, ts)),
                Ran::Failed => results.push((c, Vec::new())),
                Ran::Waiting => return Ran::Waiting,
            }
        }
        results.sort_by_key(|(c, _)| std::cmp::Reverse(c.start));
        for (c, ts) in results {
            splice(&mut tokens, &c, ts);
        }
        Ran::Written(tokens)
    }

    /// Tokens, as the Idyll expression that builds their `List TokenTree`.
    fn reflect(&self, tokens: &[Tok]) -> Result<String, (Span, String)> {
        let mut i = 0;
        let trees = self.trees(tokens, &mut i, None)?;
        Ok(list(trees))
    }

    /// The trees from `i` up to the token that closes what is open, `close`.
    fn trees(&self, tokens: &[Tok], i: &mut usize, close: Option<&Token>) -> Result<Vec<String>, (Span, String)> {
        let mut out = Vec::new();
        while *i < tokens.len() {
            let t = &tokens[*i];
            if close.is_some_and(|c| *c == t.node) {
                return Ok(out);
            }
            let loc = format!("(Std.Macro.Loc.At {} {})", t.span.start, t.span.end);
            *i += 1;
            let tree = match &t.node {
                Token::LParen | Token::LBracket | Token::LBrace => {
                    let (delim, closer) = match t.node {
                        Token::LParen => ("Paren", Token::RParen),
                        Token::LBracket => ("Bracket", Token::RBracket),
                        _ => ("Brace", Token::RBrace),
                    };
                    let inner = self.trees(tokens, i, Some(&closer))?;
                    let end = tokens.get(*i).map_or(t.span.end, |c| c.span.end);
                    *i += 1;
                    format!("Std.Macro.TokenTree.Group Std.Macro.Delim.{delim} {} (Std.Macro.Loc.At {} {end})", list(inner), t.span.start)
                }
                Token::VLBrace => {
                    // a laid-out block: its items, at each `VSemi`
                    let mut items = Vec::new();
                    let mut item = Vec::new();
                    let start = t.span.start;
                    let mut end = t.span.end;
                    while *i < tokens.len() && tokens[*i].node != Token::VRBrace {
                        if tokens[*i].node == Token::VSemi {
                            items.push(list(std::mem::take(&mut item)));
                            *i += 1;
                            continue;
                        }
                        let mut one = self.trees_one(tokens, i)?;
                        item.append(&mut one);
                    }
                    if !item.is_empty() {
                        items.push(list(item));
                    }
                    if let Some(c) = tokens.get(*i) {
                        end = end.max(c.span.end);
                    }
                    *i += 1;
                    format!("Std.Macro.TokenTree.Laid {} (Std.Macro.Loc.At {start} {end})", list(items))
                }
                Token::RParen | Token::RBracket | Token::RBrace | Token::VRBrace => {
                    return Err((t.span, "a closing bracket with no opening one".into()));
                }
                Token::VSemi => format!("Std.Macro.TokenTree.Punct \";\" {loc}"),
                Token::Str(s) => format!("Std.Macro.TokenTree.Str {} {loc}", crate::derive::quote(s)),
                Token::Char(c) => format!("Std.Macro.TokenTree.Chr {} {loc}", idyllic_ast::show_char(*c)),
                Token::Int(_) => {
                    let text = self.text_of(t.span.start, t.span.end);
                    match parse_int(&text) {
                        Some(n) => format!("Std.Macro.TokenTree.Num {n} {loc}"),
                        None => format!("Std.Macro.TokenTree.Code {}", crate::derive::quote(&text)),
                    }
                }
                Token::Float(bits) => format!("Std.Macro.TokenTree.Real ({}) {loc}", float_text(f64::from_bits(*bits))),
                Token::InterpStart(_) => {
                    // a string with holes, whole, as text: what is in its
                    // holes is the string's
                    let mut depth = 1;
                    let mut end = t.span.end;
                    while *i < tokens.len() && depth > 0 {
                        match tokens[*i].node {
                            Token::InterpStart(_) => depth += 1,
                            Token::InterpEnd(_) => depth -= 1,
                            _ => {}
                        }
                        end = tokens[*i].span.end;
                        *i += 1;
                    }
                    format!("Std.Macro.TokenTree.Code {}", crate::derive::quote(&self.text_of(t.span.start, end)))
                }
                _ => {
                    let text = self.text_of(t.span.start, t.span.end);
                    let word = text.starts_with(|c: char| c.is_alphabetic() || c == '_');
                    let kind = if word { "Word" } else { "Punct" };
                    format!("Std.Macro.TokenTree.{kind} {} {loc}", crate::derive::quote(&text))
                }
            };
            out.push(tree);
        }
        if close.is_some() {
            return Err((tokens.last().map_or(Span::at(0), |t| t.span), "a bracket that is not closed".into()));
        }
        Ok(out)
    }

    /// One tree at `i` (inside a laid-out block, up to its next item).
    fn trees_one(&self, tokens: &[Tok], i: &mut usize) -> Result<Vec<String>, (Span, String)> {
        let mut j = *i + 1;
        // a bracket takes the whole bracketed run with it
        if matches!(tokens[*i].node, Token::LParen | Token::LBracket | Token::LBrace | Token::VLBrace) {
            let mut depth = 0i32;
            j = *i;
            while j < tokens.len() {
                match tokens[j].node {
                    Token::LParen | Token::LBracket | Token::LBrace | Token::VLBrace => depth += 1,
                    Token::RParen | Token::RBracket | Token::RBrace | Token::VRBrace => {
                        depth -= 1;
                        if depth == 0 {
                            j += 1;
                            break;
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
        } else if matches!(tokens[*i].node, Token::InterpStart(_)) {
            let mut depth = 0i32;
            j = *i;
            while j < tokens.len() {
                match tokens[j].node {
                    Token::InterpStart(_) => depth += 1,
                    Token::InterpEnd(_) => {
                        depth -= 1;
                        if depth == 0 {
                            j += 1;
                            break;
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
        }
        let mut k = 0;
        let out = self.trees(&tokens[*i..j.min(tokens.len())], &mut k, None)?;
        *i = j.min(tokens.len());
        Ok(out)
    }
}

fn short(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn list(items: Vec<String>) -> String {
    let mut s = String::from("(");
    for item in items {
        s.push('(');
        s.push_str(&item);
        s.push_str(") :: ");
    }
    s.push_str("Nil)");
    s
}

fn parse_int(text: &str) -> Option<i64> {
    let t = text.replace('_', "");
    if let Some(h) = t.strip_prefix("0x") {
        i64::from_str_radix(h, 16).ok()
    } else if let Some(o) = t.strip_prefix("0o") {
        i64::from_str_radix(o, 8).ok()
    } else if let Some(b) = t.strip_prefix("0b") {
        i64::from_str_radix(b, 2).ok()
    } else {
        t.parse().ok()
    }
}

fn float_text(x: f64) -> String {
    let s = format!("{x}");
    if s.contains('.') || !x.is_finite() { s } else { format!("{s}.0") }
}

// ---------------------------------------------------------------------------
// What a macro answered
// ---------------------------------------------------------------------------

/// A token a macro answered, and where it was written if it was.
#[derive(Debug)]
enum Tree {
    Word(String, Option<(usize, usize)>),
    Punct(String, Option<(usize, usize)>),
    Str(String, Option<(usize, usize)>),
    Chr(char, Option<(usize, usize)>),
    Num(i64, Option<(usize, usize)>),
    Real(f64, Option<(usize, usize)>),
    Group(&'static str, Vec<Tree>),
    Laid(Vec<Vec<Tree>>),
    Code(String),
}

/// How many tokens `trees` are, about: a piece of code a word each.
fn count(trees: &[Tree]) -> usize {
    let mut n = 0;
    let mut todo: Vec<&Tree> = trees.iter().collect();
    while let Some(t) = todo.pop() {
        match t {
            Tree::Group(_, inside) => {
                n += 2;
                todo.extend(inside);
            }
            Tree::Laid(lines) => todo.extend(lines.iter().flatten()),
            Tree::Code(code) => n += code.split_whitespace().count().max(1),
            _ => n += 1,
        }
    }
    n
}

enum Expansion {
    Answered(Vec<Tree>, Vec<(String, String)>, Vec<String>, i64),
    Waiting,
    Failed(Option<(usize, usize)>, String),
}

use idyll_eval::Value;

fn con(v: &Value) -> Option<(&str, &[Rc<Value>])> {
    match v {
        Value::Con { name, fields, .. } => Some((name.rsplit('.').next().unwrap_or(name), &fields[..])),
        _ => None,
    }
}

fn read_expansion(v: &Value) -> Option<Expansion> {
    match con(v)? {
        ("Answered", [ts, ds, ws, n]) => {
            let trees = read_list(ts)?.iter().map(|t| read_tree(t)).collect::<Option<Vec<_>>>()?;
            let defined = read_list(ds)?
                .iter()
                .map(|p| match con(p)? {
                    (_, [a, b]) => Some((read_str(a)?, read_str(b)?)),
                    _ => None,
                })
                .collect::<Option<Vec<_>>>()?;
            let warnings = read_list(ws)?.iter().map(|w| read_str(w)).collect::<Option<Vec<_>>>()?;
            let Value::Int(n) = &**n else { return None };
            Some(Expansion::Answered(trees, defined, warnings, *n))
        }
        ("Waiting", [_]) => Some(Expansion::Waiting),
        ("Failed", [at, why]) => Some(Expansion::Failed(read_loc(at)?, read_str(why)?)),
        _ => None,
    }
}

fn read_tree(v: &Value) -> Option<Tree> {
    Some(match con(v)? {
        ("Word", [w, at]) => Tree::Word(read_str(w)?, read_loc(at)?),
        ("Punct", [p, at]) => Tree::Punct(read_str(p)?, read_loc(at)?),
        ("Str", [s, at]) => Tree::Str(read_str(s)?, read_loc(at)?),
        ("Chr", [c, at]) => match &**c {
            Value::Char(c) => Tree::Chr(*c, read_loc(at)?),
            _ => return None,
        },
        ("Num", [n, at]) => match &**n {
            Value::Int(n) => Tree::Num(*n, read_loc(at)?),
            _ => return None,
        },
        ("Real", [x, at]) => {
            let text = idyll_eval::show(x)?;
            Tree::Real(text.parse().ok()?, read_loc(at)?)
        }
        ("Group", [d, ts, _]) => {
            let delim = match con(d)?.0 {
                "Paren" => "()",
                "Bracket" => "[]",
                _ => "{}",
            };
            Tree::Group(delim, read_list(ts)?.iter().map(|t| read_tree(t)).collect::<Option<Vec<_>>>()?)
        }
        ("Laid", [items, _]) => Tree::Laid(
            read_list(items)?
                .iter()
                .map(|item| read_list(item)?.iter().map(|t| read_tree(t)).collect::<Option<Vec<_>>>())
                .collect::<Option<Vec<_>>>()?,
        ),
        ("Code", [s]) => Tree::Code(read_str(s)?),
        // (a `Fail` was turned into `Failed` before the answer came back)
        _ => return None,
    })
}

fn read_loc(v: &Value) -> Option<Option<(usize, usize)>> {
    match con(v)? {
        ("At", [a, b]) => match (&**a, &**b) {
            (Value::Int(a), Value::Int(b)) if *a >= 0 && *b >= *a => Some(Some((*a as usize, *b as usize))),
            _ => Some(None),
        },
        _ => Some(None),
    }
}

fn read_str(v: &Value) -> Option<String> {
    match v {
        Value::Str(s) => Some(s.to_string()),
        _ => None,
    }
}

fn read_list(v: &Value) -> Option<Vec<Rc<Value>>> {
    let mut out = Vec::new();
    let mut at = v;
    loop {
        match at {
            Value::Con { fields, .. } if fields.is_empty() => return Some(out),
            Value::Con { fields, .. } if fields.len() == 2 => {
                out.push(fields[0].clone());
                at = &fields[1];
            }
            _ => return None,
        }
    }
}

/// Tokens written as text: what they say, and where in it each token that
/// was written somewhere is, with where that was.
#[derive(Default)]
struct Rendered {
    text: String,
    /// whether the last thing written was a piece of code
    after_code: bool,
    places: Vec<((usize, usize), Span)>,
}

impl Rendered {
    /// At the top of a call that stands where declarations do, a `;` and a
    /// piece of `Code` each end a declaration, so each goes on a line of its
    /// own; anywhere else, everything is on one line.
    fn trees(&mut self, trees: &[Tree], items: bool) {
        for t in trees {
            match t {
                Tree::Punct(p, _) if items && p == ";" => {
                    self.text.push('\n');
                    self.after_code = false;
                }
                // a piece of code among declarations: on a line of its own
                // after another piece of code, and otherwise where it falls,
                // so that code a macro made up and tokens it passed through
                // can make one declaration
                Tree::Code(c) if items => {
                    if self.after_code && !self.text.ends_with('\n') {
                        self.text.push('\n');
                    } else if !self.text.is_empty() && !self.text.ends_with(['\n', ' ']) {
                        self.text.push(' ');
                    }
                    self.text.push_str(c);
                    self.after_code = true;
                }
                t => {
                    if !self.text.is_empty() && !self.text.ends_with(['\n', ' ']) && !self.tight(t) {
                        self.text.push(' ');
                    }
                    self.tree(t);
                    self.after_code = false;
                }
            }
        }
        self.places.sort_by_key(|p| p.0);
    }

    fn token(&mut self, text: &str, at: &Option<(usize, usize)>) {
        let start = self.text.len();
        self.text.push_str(text);
        if let Some((a, b)) = at {
            self.places.push(((start, self.text.len()), Span::new(*a, *b)));
        }
    }

    fn tree(&mut self, t: &Tree) {
        match t {
            Tree::Word(w, at) => self.token(w, at),
            Tree::Punct(p, at) => self.token(p, at),
            Tree::Str(s, at) => self.token(&crate::derive::quote(s), at),
            Tree::Chr(c, at) => self.token(&idyllic_ast::show_char(*c), at),
            Tree::Num(n, at) => self.token(&n.to_string(), at),
            Tree::Real(x, at) => self.token(&float_text(*x), at),
            Tree::Code(c) => self.text.push_str(c),
            Tree::Group(delim, ts) => {
                self.text.push_str(&delim[..1]);
                self.inline(ts);
                self.text.push_str(&delim[1..]);
            }
            Tree::Laid(items) => {
                self.text.push_str("{ ");
                for (k, item) in items.iter().enumerate() {
                    if k > 0 {
                        self.text.push_str("; ");
                    }
                    self.inline(item);
                }
                self.text.push_str(" }");
            }
        }
    }

    fn inline(&mut self, ts: &[Tree]) {
        for (k, t) in ts.iter().enumerate() {
            if k > 0 && !self.tight(t) {
                self.text.push(' ');
            }
            self.tree(t);
        }
    }

    /// Whether `t` is written touching what is before it: the `!` of a
    /// macro call after its name, and the brackets after that `!`.
    fn tight(&self, t: &Tree) -> bool {
        let after_name = self.text.ends_with(|c: char| c.is_alphanumeric() || c == '_' || c == '\'');
        match t {
            Tree::Punct(p, _) => p == "!" && after_name,
            // an attribute's name, after its `@`
            Tree::Word(..) => self.text.ends_with('@'),
            Tree::Group(..) => self.text.ends_with('!') && self.text[..self.text.len() - 1].ends_with(|c: char| c.is_alphanumeric() || c == '_' || c == '\''),
            _ => false,
        }
    }
}
