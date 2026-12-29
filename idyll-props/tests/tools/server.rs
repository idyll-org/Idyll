//! The language server, asked over its own protocol: a file that has been
//! through a series of edits is answered about as the same text just opened.
//!
//! The server is `idyll lsp`'s own, [`idyll::lsp::serve`], in a process of
//! its own: this test binary, run again for [`the_server_the_others_ask`].

use crate::{colours, scratch, write};
use idyll::lsp::state::parses;
use idyll::lsp::text::{uri_of, Encoding, Lines};
use idyll_props::check::holds;
use idyll_props::mutate::{edit, Edit};
use idyll_props::seeds;
use proptest::prelude::*;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Mutex;
use std::time::Duration;

const SERVE: &str = "IDYLL_PROPS_SERVE";

#[test]
#[ignore = "no test: the language server the others start"]
fn the_server_the_others_ask() {
    if std::env::var_os(SERVE).is_some() {
        idyll::lsp::serve().expect("served");
    }
}

/// An editor, and the server it talks to.
pub struct Editor {
    child: Child,
    stdin: ChildStdin,
    from: Receiver<Value>,
    asked: i64,
    version: i64,
    /// what was last published of each file since it last changed
    published: Vec<(String, Value)>,
}

/// (a server left here ends when we do, and it has no more to read)
static FREE: Mutex<Vec<Editor>> = Mutex::new(Vec::new());

impl Editor {
    /// One that no other test is using, started if there is none: a server
    /// reads Std first, which is most of what a short test takes. A test
    /// that is done with it gives it back; one that fails does not.
    pub fn take() -> Editor {
        let free = FREE.lock().expect("the editors").pop();
        free.unwrap_or_else(Editor::start)
    }

    pub fn give_back(self) {
        FREE.lock().expect("the editors").push(self);
    }

    fn start() -> Editor {
        // (where Std's sources are written, to go to a definition in them)
        let home = Path::new(env!("CARGO_TARGET_TMPDIR")).join("tools-home");
        let mut child = Command::new(std::env::current_exe().expect("this binary"))
            .args(["--exact", "server::the_server_the_others_ask", "--ignored", "--nocapture"])
            .env(SERVE, "1")
            .envs(["IDYLL_HOME", "XDG_CACHE_HOME", "HOME"].map(|k| (k, &home)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // (a panic the server outlives is told there, and to us as an error)
            .stderr(Stdio::null())
            .spawn()
            .expect("the server starts");
        let stdin = child.stdin.take().expect("its input");
        let mut out = BufReader::new(child.stdout.take().expect("its output"));
        let (to, from) = channel();
        std::thread::spawn(move || {
            let mut length = 0;
            let mut line = String::new();
            // (first is what a test binary says of itself)
            while { line.clear(); out.read_line(&mut line).unwrap_or(0) > 0 } {
                if let Some(n) = line.trim_end().strip_prefix("Content-Length: ") {
                    length = n.parse().expect("a length");
                } else if line.trim_end().is_empty() && length > 0 {
                    let mut body = vec![0; std::mem::take(&mut length)];
                    if out.read_exact(&mut body).is_err() || to.send(serde_json::from_slice(&body).expect("a message")).is_err() {
                        return;
                    }
                }
            }
        });
        let mut editor = Editor { child, stdin, from, asked: 0, version: 0, published: Vec::new() };
        editor.ask("initialize", json!({ "capabilities": {} }));
        editor.tell("initialized", json!({}));
        editor
    }

    fn send(&mut self, message: Value) {
        let body = message.to_string();
        write!(self.stdin, "Content-Length: {}\r\n\r\n{body}", body.len()).and_then(|()| self.stdin.flush()).expect("the server reads");
    }

    fn tell(&mut self, method: &str, params: Value) {
        self.send(json!({ "jsonrpc": "2.0", "method": method, "params": params }));
    }

    /// The next thing the server says, while we wait for `what`. One that
    /// says nothing for ten minutes is stuck, and the cases after this one
    /// are asked of another. (On a machine with much else to do, it has
    /// taken more than two.)
    fn next(&mut self, what: &str) -> Value {
        let m = self.from.recv_timeout(Duration::from_secs(600)).unwrap_or_else(|why| {
            let status = self.child.try_wait();
            *self = Editor::start();
            panic!("no {what} from the server: {why} ({status:?})")
        });
        if m["method"] == "textDocument/publishDiagnostics" {
            let uri = m["params"]["uri"].as_str().expect("a file").to_string();
            self.published.retain(|(u, _)| *u != uri);
            self.published.push((uri, m["params"]["diagnostics"].clone()));
        }
        m
    }

    fn ask(&mut self, method: &str, params: Value) -> Value {
        self.asked += 1;
        let id = self.asked;
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        loop {
            let m = self.next(method);
            if m["id"] == id {
                return m.get("result").cloned().unwrap_or_else(|| json!({ "error": m["error"]["message"] }));
            }
        }
    }

    pub fn open(&mut self, uri: &str, text: &str) {
        self.version += 1;
        self.tell("textDocument/didOpen", json!({ "textDocument": { "uri": uri, "languageId": "idyll", "version": self.version, "text": text } }));
    }

    fn change(&mut self, uri: &str, text: &str) {
        self.version += 1;
        self.tell("textDocument/didChange", json!({ "textDocument": { "uri": uri, "version": self.version }, "contentChanges": [{ "text": text }] }));
    }

    pub fn close(&mut self, uri: &str) {
        self.tell("textDocument/didClose", json!({ "textDocument": { "uri": uri } }));
    }

    /// The file made `text`, without the `$` in it: the name and the detail
    /// of each thing offered where that is, in the order an editor shows
    /// them, and of those, as it does, the ones that start as the word there.
    pub fn completions(&mut self, uri: &str, text: &str) -> Vec<String> {
        let at = text.find('$').expect("a cursor");
        let text = text.replacen('$', "", 1);
        self.change(uri, &text);
        let place = Lines::new(&text, Encoding::Utf16).position(at);
        let offered = self.ask("textDocument/completion", json!({ "textDocument": { "uri": uri }, "position": place }));
        let begun = text[..at].rsplit(|c: char| !c.is_alphanumeric()).next().unwrap_or("").to_lowercase();
        let starts = |i: &&Value| i["label"].as_str().is_some_and(|l| l.to_lowercase().starts_with(&begun));
        let mut items: Vec<&Value> = offered["items"].as_array().expect("a list").iter().filter(starts).collect();
        let word = |i: &Value, k: &str| i[k].as_str().unwrap_or("").to_string();
        items.sort_by_key(|i| if i["sortText"].is_null() { word(i, "label") } else { word(i, "sortText") });
        items.iter().map(|i| format!("{}  {}", word(i, "label"), word(i, "detail")).trim_end().to_string()).collect()
    }

    /// What is wrong with each of `files`, each with the text it has, once the
    /// server has been told nothing for a while and has said it of them as
    /// they are now.
    fn diagnostics(&mut self, files: &[(&str, &str)]) -> Vec<Value> {
        // Whatever it said before it had read this far may be of the text
        // before. It says a thing once, and may just have said this: a change
        // to the same text makes it say it again, and look at nothing again.
        self.ask("textDocument/formatting", json!({ "textDocument": { "uri": "file:///nothing.idl" } }));
        self.published.clear();
        files.iter().for_each(|(f, text)| self.change(f, text));
        while !files.iter().all(|(f, _)| self.published.iter().any(|(u, _)| u == f)) {
            self.next("diagnostics");
        }
        files.iter().map(|(f, _)| self.published.iter().find(|(u, _)| u == f).expect("published").1.clone()).collect()
    }

    /// Have the server forget what it has read of every package, the one with
    /// this manifest among them: one that is closed it keeps, 31 MB of it.
    fn forget(&mut self, manifest: &str) {
        self.tell("workspace/didChangeWatchedFiles", json!({ "changes": [{ "uri": manifest, "type": 3 }] }));
    }

    /// Everything an editor asks of a file, with the cursor at each of `at`,
    /// by what was asked. What names the file or its directory names it
    /// `<file>`.
    fn everything(&mut self, uri: &str, text: &str, at: &[usize]) -> Vec<(String, Value)> {
        let file = json!({ "uri": uri });
        let lines = Lines::new(text, Encoding::Utf16);
        let mut out = Vec::new();
        for method in ["documentSymbol", "formatting", "semanticTokens/full", "codeLens"] {
            out.push((method.to_string(), self.ask(&format!("textDocument/{method}"), json!({ "textDocument": file }))));
        }
        let whole = json!({ "start": lines.position(0), "end": lines.position(text.len()) });
        // (but for where the types in them are declared:
        // `known_bug_a_type_in_a_hint_goes_to_its_own_declaration`)
        let mut hints = self.ask("textDocument/inlayHint", json!({ "textDocument": file, "range": whole }));
        for part in hints.as_array_mut().into_iter().flatten().filter_map(|h| h["label"].as_array_mut()).flatten() {
            part.as_object_mut().map(|part| part.remove("location"));
        }
        out.push(("inlayHint".into(), hints));
        for &i in at {
            for method in ["hover", "definition", "documentHighlight"] {
                let answer = self.ask(&format!("textDocument/{method}"), json!({ "textDocument": file, "position": lines.position(i) }));
                let word: String = text[i..].chars().take(12).collect();
                out.push((format!("{method} at {i}, {word:?}"), answer));
            }
        }
        let directory = uri.rsplit_once('/').expect("a directory").0;
        let unnamed = |v: &Value| serde_json::from_str(&v.to_string().replace(directory, "<directory>")).expect("json");
        out.into_iter().map(|(what, v)| (what, unnamed(&v))).collect()
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// --- a series of edits ------------------------------------------------------

/// One thing done to a file: an edit, or going back to what it was.
#[derive(Debug, Clone)]
enum Step {
    Edit(Edit),
    /// A definition more, in front, where a program that ends in an
    /// expression can have one; or, one time in four, at the end.
    Define(u8),
    /// A comment more, on a line of its own at the top: everything moves.
    Comment,
    /// Back to the text of so many steps ago.
    Undo(usize),
}

/// The texts a file has, one after another, the first of them a program's.
fn series(start: &str, steps: &[Step]) -> Vec<String> {
    let mut texts = vec![start.to_string()];
    for step in steps {
        let last = texts.last().expect("a text");
        let next = match step {
            Step::Edit(e) => e.apply(last),
            Step::Define(n) if n % 4 == 0 => format!("{}\n\nmore{n} : Int -> Int\nmore{n} n = n + {n}\n", last.trim_end()),
            Step::Define(n) => format!("more{n} : Int -> Int\nmore{n} n = n + {n}\n\n{last}"),
            Step::Comment => format!("-- é𝟙\n{last}"),
            Step::Undo(n) => texts[texts.len() - 1 - n % texts.len()].clone(),
        };
        texts.push(next);
    }
    texts
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![2 => edit().prop_map(Step::Edit), 4 => any::<u8>().prop_map(Step::Define), 3 => Just(Step::Comment), 3 => (1usize..4).prop_map(Step::Undo)]
}

/// A program, what is done to it, and where the cursor is after it.
type Case = (u64, Vec<Step>, Vec<usize>);

fn case() -> impl Strategy<Value = Case> {
    (any::<u64>(), prop::collection::vec(step(), 1..5), prop::collection::vec(0..100_000usize, 4))
}

/// `at`, each the start of a name of `text`'s code.
fn cursors(code: &str, at: &[usize]) -> Vec<usize> {
    use idyllic_lexer::token::Token::*;
    let named = |t: &idyllic_lexer::token::Token| matches!(t, LowerIdent(_) | UpperIdent(_) | QualLower(_) | QualUpper(_) | OpIdent(_));
    let names: Vec<usize> = idyllic_lexer::tokenize(code).tokens.iter().filter(|t| named(&t.node)).map(|t| t.span.start).collect();
    at.iter().filter_map(|i| Some(names[i.checked_rem(names.len())?])).collect()
}

/// Where an answer's semantic tokens are, whatever they are coloured.
fn places(tokens: &Value) -> Vec<(u64, u64, u64)> {
    let data: Vec<u64> = tokens["data"].as_array().into_iter().flatten().map(|n| n.as_u64().expect("a number")).collect();
    let (mut line, mut col) = (0, 0);
    let next = |t: &[u64]| {
        (line, col) = if t[0] == 0 { (line, col + t[1]) } else { (line + t[0], t[1]) };
        (line, col, t[2])
    };
    data.chunks(5).map(next).collect()
}

/// The same, with those that only a character is between made one: what a
/// path's last name means decides whether the path is one token, `A.B.C`, or
/// that name has its own.
fn joined(tokens: &Value) -> Vec<(u64, u64, u64)> {
    let mut out: Vec<(u64, u64, u64)> = Vec::new();
    for (line, col, len) in places(tokens) {
        match out.last_mut() {
            Some((l, c, n)) if *l == line && *c + *n + 1 == col => *n = col + len - *c,
            _ => out.push((line, col, len)),
        }
    }
    out
}

/// Whether semantic tokens are pieces of the lines of `text`, in order, each
/// in the file's code, and none cuts a name: of a literate file, `code` is
/// its cells, the ones that are no part of its module too, each with where
/// it is; of another, all of it.
fn well_placed(text: &str, code: &[(usize, String)], tokens: &Value) -> Result<(), String> {
    use idyllic_lexer::token::Token::*;
    let lines = Lines::new(text, Encoding::Utf16);
    // where each name of the code starts and ends
    let mut names = Vec::new();
    for (at, cell) in code {
        let named = |t: &idyllic_lexer::token::Token| matches!(t, LowerIdent(_) | UpperIdent(_) | QualLower(_) | QualUpper(_));
        names.extend(idyllic_lexer::tokenize(cell).tokens.iter().filter(|t| named(&t.node)).map(|t| (at + t.span.start, at + t.span.end)));
    }
    names.sort_unstable();
    let cuts = |i: usize| {
        let name = names[..names.partition_point(|(s, _)| *s < i)].last();
        // (but for a path, at a dot)
        name.is_some_and(|(_, e)| i < *e) && !text[..i].ends_with('.') && !text[i..].starts_with('.')
    };
    let mut last = (0, 0);
    for (line, col, len) in places(tokens) {
        let (from, to) = (lines.offset(line as usize, col as usize), lines.offset(line as usize, (col + len) as usize));
        let written = &text[from..to];
        let wrong = |what: &str| Err(format!("a coloured token {what}\nline {line}, column {col}, {len} long: {written:?}"));
        // (past the end of its line, or in a character, it is another piece)
        if written.is_empty() || written.encode_utf16().count() as u64 != len || lines.line_col(from) != (line as usize, col as usize) {
            return wrong("is no piece of its line");
        }
        if (line, col) < last {
            return wrong("overlaps the one before it");
        }
        if !code.iter().any(|(at, cell)| *at <= from && to <= at + cell.len()) || cuts(from) || cuts(to) {
            return wrong("is no piece of the code");
        }
        last = (line, col + len);
    }
    Ok(())
}

/// The cells of a literate file, each with where it is ([`well_placed`]).
fn cells(text: &str) -> Vec<(usize, String)> {
    let read = idyllic::literate::read(text);
    read.cells.iter().map(|c| (c.body.start, text[c.body.clone()].to_string())).collect()
}

/// How often a property got to what it is for.
#[derive(Default)]
struct Reached {
    cases: Cell<usize>,
    /// the last text parsed, and was not the first
    parsed: Cell<usize>,
    /// it did not
    broken: Cell<usize>,
    /// a hover said something
    hovered: Cell<usize>,
}

/// One file through `texts`, and another, beside it in the same way, opened
/// on the last of them: whether the server says the same of the two.
/// `between` is what the editor asks after each edit.
fn edited_is_fresh(
    editor: &mut Editor,
    (edited, fresh): (&str, &str),
    texts: &[String],
    at: &[usize],
    reached: &Reached,
    between: impl Fn(&mut Editor, &str, usize),
) -> Result<(), String> {
    let literate = idyllic::literate::is_literate(edited);
    let code = |t: &str| if literate { idyllic::literate::read(t).code } else { t.to_string() };
    let last = texts.last().expect("a text");
    editor.open(edited, &texts[0]);
    between(editor, edited, 0);
    for (i, t) in texts.iter().enumerate().skip(1) {
        editor.change(edited, t);
        between(editor, edited, i);
    }
    editor.open(fresh, last);
    let wrong = editor.diagnostics(&[(edited, last), (fresh, last)]);
    let last_code = code(last);
    let at = cursors(&last_code, at);
    let (was, is) = (editor.everything(edited, last, &at), editor.everything(fresh, last, &at));
    editor.close(edited);
    editor.close(fresh);

    let whole = parses(&last_code);
    reached.cases.set(reached.cases.get() + 1);
    let count = if whole { &reached.parsed } else { &reached.broken };
    count.set(count.get() + usize::from(texts[0] != *last));
    reached.hovered.set(reached.hovered.get() + usize::from(is.iter().any(|(what, v)| what.starts_with("hover") && !v.is_null())));

    let differ = |what: &str, a: &Value, b: &Value| Err(format!("{what} is not what it is of the file just opened\nedited: {a:#}\nopened: {b:#}"));
    let directory = |uri: &str| uri.rsplit_once('/').expect("a directory").0.to_string();
    let named = |v: &Value, uri: &str| v.to_string().replace(&directory(uri), "<directory>");
    if named(&wrong[0], edited) != named(&wrong[1], fresh) {
        return differ("what is wrong", &wrong[0], &wrong[1]);
    }
    for ((what, a), (_, b)) in was.iter().zip(&is) {
        if what.starts_with("semanticTokens") {
            for tokens in [a, b] {
                well_placed(last, &if literate { cells(last) } else { vec![(0, last.clone())] }, tokens)?;
            }
            // what a name means, in a file that does not parse, is as it was
            // when it did: one just opened has no such time
            if joined(a) != joined(b) {
                return differ("where the colours are", a, b);
            }
        }
        // the outline and the formatting are of the text alone
        let of_the_text = matches!(what.as_str(), "documentSymbol" | "formatting");
        if (whole || of_the_text) && a != b {
            return differ(what.split(" at ").next().unwrap_or(what), a, b).map_err(|e: String| format!("{e}\n({what})"));
        }
    }
    Ok(())
}

fn shown(texts: &[String], at: &[usize]) -> String {
    let texts: Vec<String> = texts.iter().map(|t| format!("--------\n{t}")).collect();
    format!("the texts, in turn:\n{}\n--------\n{:?}\n(cursors {at:?})", texts.join("\n"), texts.last())
}

/// Two directories, `edited` and `fresh`, under one of `who`'s own.
fn two(who: &str) -> (PathBuf, PathBuf, PathBuf) {
    let dir = scratch(who);
    let (a, b) = (dir.join("edited"), dir.join("fresh"));
    std::fs::create_dir_all(&a).and_then(|()| std::fs::create_dir_all(&b)).expect("directories");
    (dir, a, b)
}

/// Asked after each edit: the first makes the server check the file, which
/// is what it may keep too long, and which one that is asked decides what it
/// keeps.
fn asked(editor: &mut Editor, uri: &str, i: usize) {
    let file = json!({ "uri": uri });
    let start = json!({ "line": 0, "character": 0 });
    match i % 3 {
        0 => editor.ask("textDocument/definition", json!({ "textDocument": file, "position": start })),
        1 => editor.ask("textDocument/completion", json!({ "textDocument": file, "position": start })),
        _ => editor.ask("textDocument/codeAction", json!({ "textDocument": file, "range": { "start": start, "end": start }, "context": { "diagnostics": [] } })),
    };
}

/// A file of its own, of any program.
#[test]
fn an_edited_file_is_answered_about_as_one_just_opened() {
    let test = "an_edited_file_is_answered_about_as_one_just_opened";
    let (dir, a, b) = two("edited");
    let editor = RefCell::new(Editor::take());
    let uris = (uri_of(&a.join("File.idl")), uri_of(&b.join("File.idl")));
    let of = |(seed, steps, _): &Case| series(&seeds::pick(*seed).text, steps);
    let reached = Reached::default();
    holds(test, 40, case(), |c| shown(&of(c), &c.2), |c| edited_is_fresh(&mut editor.borrow_mut(), (&uris.0, &uris.1), &of(c), &c.2, &reached, asked));
    editor.into_inner().give_back();
    let (cases, parsed, broken, hovered) = (reached.cases.get(), reached.parsed.get(), reached.broken.get(), reached.hovered.get());
    assert!(parsed * 5 >= cases && broken * 6 >= cases && hovered * 5 >= cases, "{test}: of {cases}, {parsed} parsed, {broken} did not, {hovered} had a hover");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `program` in a literate file: in two cells, among prose that is wider in
/// bytes than in characters.
fn literate(program: &str) -> String {
    let (first, rest) = program.split_once("\n\n").unwrap_or((program, ""));
    format!("# Zwei λ 𝟙\n\nSo `x` é:\n\n```idyll\n{first}\n```\n\nund 𝟙:\n\n```idyll\n{rest}\n```\n\n```idyll skip\nnope = 𝟙\n```\n")
}

/// The same of a literate file, whose code is at its own places in it.
#[test]
fn an_edited_literate_file_is_answered_about_as_one_just_opened() {
    let test = "an_edited_literate_file_is_answered_about_as_one_just_opened";
    let (dir, a, b) = two("literate");
    let editor = RefCell::new(Editor::take());
    let uris = (uri_of(&a.join("File.lidl")), uri_of(&b.join("File.lidl")));
    let of = |(seed, steps, _): &Case| -> Vec<String> {
        // (a program with a fence in it would end its cell)
        let fit = seeds::short().iter().filter(|s| !s.text.contains("```"));
        series(&seeds::pick_of(fit, |s| &s.name, *seed).text, steps).iter().map(|t| literate(t)).collect()
    };
    let reached = Reached::default();
    // The file is analysed whole after each edit, as VS Code has it done by
    // asking for its actions: without that, the bug below.
    let asked = |editor: &mut Editor, uri: &str, _: usize| asked(editor, uri, 2);
    holds(test, 20, case(), |c| shown(&of(c), &c.2), |c| edited_is_fresh(&mut editor.borrow_mut(), (&uris.0, &uris.1), &of(c), &c.2, &reached, asked));
    editor.into_inner().give_back();
    let (cases, parsed, broken, hovered) = (reached.cases.get(), reached.parsed.get(), reached.broken.get(), reached.hovered.get());
    assert!(parsed * 6 >= cases && broken * 6 >= cases && hovered * 5 >= cases, "{test}: of {cases}, {parsed} parsed, {broken} did not, {hovered} had a hover");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The server asks whether the file parses of its Markdown, which never
/// does, so once it has been analysed, each later edit is answered from
/// before it.
#[test]
#[ignore = "known bug: a literate file is answered about as it was before the edit"]
fn known_bug_a_literate_files_hover_is_of_the_file_as_it_is() {
    let (_, a, _) = two("known-literate");
    let mut editor = Editor::take();
    let uri = uri_of(&a.join("File.lidl"));
    let hover = |editor: &mut Editor, line: u32| editor.ask("textDocument/hover", json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": 0 } }));
    let text = |more: &str| format!("A\n\n```idyll\none : Int\none = 1\n{more}```\n");
    editor.open(&uri, &text(""));
    let before = hover(&mut editor, 4);
    assert!(before.to_string().contains("one : Int"), "{before}");
    editor.change(&uri, &text("\ntwo : Int\ntwo = 2\n"));
    let after = hover(&mut editor, 7);
    assert!(after.to_string().contains("two : Int"), "after an edit that adds `two`, the hover at it is {after}");
}

/// Two types of one name are two: each goes to where it is declared itself.
#[test]
#[ignore = "known bug: a type in a hint goes to any type of its name: both here to one `Vector`"]
fn known_bug_a_type_in_a_hint_goes_to_its_own_declaration() {
    let (_, a, _) = two("known-hints");
    let mut editor = Editor::take();
    let uri = uri_of(&a.join("File.idl"));
    let text = "use Std.Collections.Vector as V\nuse Std.Collections.Mut.Vector as M\n\nkept = let v = V.fromList (1 :: Nil) in V.size v\n\nchanged () = let m = M.fromList (1 :: Nil) in M.toList m\n";
    editor.open(&uri, text);
    let whole = json!({ "start": { "line": 0, "character": 0 }, "end": { "line": 9, "character": 0 } });
    let hints = editor.ask("textDocument/inlayHint", json!({ "textDocument": { "uri": uri }, "range": whole }));
    let parts = hints.as_array().into_iter().flatten().filter_map(|h| h["label"].as_array()).flatten();
    let homes: Vec<&str> = parts.filter(|p| p["value"].as_str().is_some_and(|v| v.ends_with("Vector"))).filter_map(|p| p["location"]["uri"].as_str()).collect();
    assert_eq!(homes.len(), 2, "{hints:#}");
    assert!(homes[0].ends_with("Collections/Vector.idl") && homes[1].ends_with("Mut/Vector.idl"), "they go to\n{homes:#?}");
}

/// A package of two modules, either of them edited, the other one as the
/// edits before left it.
#[test]
fn an_edited_package_is_answered_about_as_one_just_opened() {
    let test = "an_edited_package_is_answered_about_as_one_just_opened";
    const MANIFEST: &str = "[package]\nname = \"Demo\"\n";
    const SHAPES: &[&str] = &[
        "@pub\ndata Shape = Circle Int | Square Int\n\n@pub\narea : Shape -> Int\narea (Shape.Circle r) = r * 3\narea (Shape.Square n) = n * n\n",
        "@pub\ndata Shape = Square Int | Circle Int\n\n-- The area.\n@pub\narea : Shape -> Int\narea s = 1\n",
        "@pub\ndata Shape = Circle Int | Square Int | Dot\n\n@pub\narea : Shape -> String\narea s = \"\"\n",
        "@pub\ndata Shape = Circle Int | Square Int\n\narea : Shape -> Int\narea s = 1\n",
        "@pub\ndata Shape = Circle Int |\n\narea : Shape ->",
        "",
    ];
    const MAINS: &[&str] = &[
        "use Shapes (Shape, area)\nuse Shapes.Shape.*\n\ntotal : Int\ntotal = area (Circle 1) + area (Square 2)\n\nmain : () -> ()\nmain () = ()\n",
        "use Shapes (Shape, area)\n\nname : Shape -> String\nname (Shape.Circle _) = \"circle\"\nname (Shape.Square _) = \"square\"\n\ntotal = area (Shape.Square 2)\n",
        "use Shapes (Shape, area)\n\ntotal = area (Shape.Square\n",
        "-- é\ntotal : Int\ntotal = 1\n",
    ];
    let (dir, a, b) = two("package");
    let editor = RefCell::new(Editor::take());
    // which of the two is edited, and what it is then
    let edits = prop::collection::vec((any::<bool>(), 0..60usize), 1..6);
    let show = |(edits, at): &(Vec<(bool, usize)>, Vec<usize>)| {
        let line = |(main, n): &(bool, usize)| if *main { format!("Main.idl:\n{}", MAINS[n % MAINS.len()]) } else { format!("Shapes.idl:\n{}", SHAPES[n % SHAPES.len()]) };
        format!("on\nMain.idl:\n{}\nShapes.idl:\n{}\nthese edits, in turn:\n{}\n(cursors {at:?})", MAINS[0], SHAPES[0], edits.iter().map(line).collect::<Vec<_>>().join("\n"))
    };
    let (round, both) = (Cell::new(0), Cell::new(0));
    let case = |editor: &mut Editor, roots: &[PathBuf; 2], edits: &[(bool, usize)], at: &[usize]| {
        let mut files = Vec::new();
        for root in roots {
            write(&root.join("Idyll.toml"), MANIFEST);
            write(&root.join("src/Main.idl"), MAINS[0]);
            write(&root.join("src/Shapes.idl"), SHAPES[0]);
            files.push([uri_of(&root.join("src/Main.idl")), uri_of(&root.join("src/Shapes.idl"))]);
        }
        let mut now = [MAINS[0], SHAPES[0]];
        for (uri, text) in files[0].iter().zip(now) {
            editor.open(uri, text);
        }
        asked(editor, &files[0][0], 0);
        // (never for the actions of a file: the bug below)
        for (i, &(main, n)) in edits.iter().enumerate() {
            let which = usize::from(!main);
            now[which] = if main { MAINS[n % MAINS.len()] } else { SHAPES[n % SHAPES.len()] };
            editor.change(&files[0][which], now[which]);
            // (not always of the file just edited)
            asked(editor, &files[0][n % 2], i % 2);
        }
        for (uri, text) in files[1].iter().zip(now) {
            editor.open(uri, text);
        }
        let all: Vec<(&str, &str)> = files.iter().flatten().map(String::as_str).zip(now.into_iter().chain(now)).collect();
        let wrong = editor.diagnostics(&all);
        let whole = now.iter().all(|t| parses(t));
        both.set(both.get() + usize::from(whole));
        for which in [0, 1] {
            let text = now[which];
            let named = |v: &Value, root: usize| v.to_string().replace(files[root][which].rsplit_once('/').expect("a directory").0, "<directory>");
            let (x, y) = (named(&wrong[which], 0), named(&wrong[2 + which], 1));
            // (while one of the two is half written, the other is known as it
            // was; one just opened has no such time)
            if x != y && (whole || !parses(text)) {
                return Err(format!("what is wrong is not what it is of the package just opened\nedited: {x}\nopened: {y}"));
            }
            if !whole {
                continue;
            }
            let at = cursors(text, at);
            let (x, y) = (editor.everything(&files[0][which], text, &at), editor.everything(&files[1][which], text, &at));
            if let Some((x, y)) = x.iter().zip(&y).find(|(x, y)| x != y) {
                return Err(format!("{} is not what it is of the package just opened\nedited: {:#}\nopened: {:#}", x.0, x.1, y.1));
            }
        }
        Ok(())
    };
    holds(test, 24, (edits, prop::collection::vec(0..100_000usize, 3)), show, |(edits, at)| {
        let editor = &mut *editor.borrow_mut();
        // a package is kept once read: one of its own for each case
        round.set(round.get() + 1);
        let roots = [&a, &b].map(|of| of.join(format!("r{}", round.get())));
        let held = case(editor, &roots, edits, at);
        for root in &roots {
            for file in ["src/Main.idl", "src/Shapes.idl"] {
                editor.close(&uri_of(&root.join(file)));
            }
        }
        editor.forget(&uri_of(&roots[0].join("Idyll.toml")));
        for root in &roots {
            let _ = std::fs::remove_dir_all(root);
        }
        held
    });
    editor.into_inner().give_back();
    assert!(both.get() * 4 >= round.get(), "{test}: only {} of {} parsed", both.get(), round.get());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The lessons of the notebook's course and the widest file there is, as the
/// server colours them: at places of their code, whatever is in the prose.
#[test]
fn a_literate_files_colours_are_where_its_code_is() {
    let (dir, a, _) = two("lessons");
    let mut editor = Editor::take();
    let mut coloured = 0;
    for s in colours::literate() {
        let uri = uri_of(&a.join(&s.name));
        editor.open(&uri, &s.text);
        let tokens = editor.ask("textDocument/semanticTokens/full", json!({ "textDocument": { "uri": uri } }));
        if let Err(why) = well_placed(&s.text, &cells(&s.text), &tokens) {
            panic!("{}: {why}", s.name);
        }
        coloured += places(&tokens).len();
        editor.close(&uri);
    }
    editor.give_back();
    assert!(coloured > 1_000, "only {coloured} tokens");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file is answered about from its part of the package or, once something
/// has had the package analysed whole (VS Code asks for a file's actions as
/// the cursor moves), from that. Of a name whose own type does not check,
/// the first says what there is of it, and the second nothing.
#[test]
#[ignore = "known bug: once a file's actions are asked for, the hover of a name with a mistake in its type loses the type"]
fn known_bug_asking_for_actions_changes_no_hover() {
    let (_, a, _) = two("known-actions");
    let main = "use Shapes (area)\n\ntotal : Int\ntotal = area 2\n";
    write(&a.join("Idyll.toml"), "[package]\nname = \"Demo\"\n");
    write(&a.join("src/Main.idl"), main);
    write(&a.join("src/Shapes.idl"), "@pub\narea : Int -> Missing\narea s = s * s\n");
    let uri = uri_of(&a.join("src/Main.idl"));
    let hover = json!({ "textDocument": { "uri": uri }, "position": { "line": 3, "character": 8 } });
    let mut said = Vec::new();
    // (from its part first, and then in another server the package whole)
    for first in [0, 2] {
        let mut editor = Editor::take();
        editor.open(&uri, main);
        asked(&mut editor, &uri, first);
        said.push(editor.ask("textDocument/hover", hover.clone())["contents"]["value"].clone());
    }
    assert_eq!(said[1], said[0], "with the file's actions asked for, and without");
}
