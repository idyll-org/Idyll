//! `idyll lsp`: Idyll's language server, on standard input and output.
//!
//! It holds the files the editor has open as the editor has them, reads each
//! as a module of its package (as `idyll names` does: the package's other
//! modules with it, its dependencies compiled, nothing fetched), and answers
//! from the package analysed as it is now, analysing it again only once
//! something in it has changed, and only once the editor has been quiet for
//! a moment. What is wrong with a package is published for each of its
//! modules, at the place it is about.
//!
//! What it serves, and what each answer is made from, is in docs/EDITOR.md
//! (`idyll lsp`). Of its own, beside the protocol, it answers `idyll/ir`:
//! the definition under the cursor in one of the compiler's IRs.

pub mod colours;
pub mod features;
pub mod state;
pub mod text;

use crate::editor::names;
use features::At;
use idyllic::compile_time;
use lsp_server::{Connection, Message, Notification, Request, RequestId, Response};
use serde_json::{json, Value};
use state::{guarded, Facts, State};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;
use text::{path_of, uri_of, Encoding, Lines, Shift};

/// How long the editor is to be quiet before a changed package is analysed
/// again and what is wrong with it published.
const QUIET: Duration = Duration::from_millis(150);

/// Serve the protocol on standard input and output until the editor says to
/// stop, or goes. An editor that goes before it starts the server (as the
/// VS Code extension's probe does: `idyll lsp --stdio`, with nothing to read)
/// is no failure.
pub fn serve() -> Result<(), String> {
    let (connection, io) = stdio();
    let (id, params) = match connection.initialize_start() {
        Ok(started) => started,
        Err(_) => {
            drop(connection);
            let _ = io.join();
            return Ok(());
        }
    };
    let encoding = negotiated(&params);
    let result = json!({
        "capabilities": capabilities(encoding),
        "serverInfo": { "name": "idyll", "version": env!("CARGO_PKG_VERSION") },
    });
    // (and on to serving: what comes before the editor says it is
    // `initialized` -- a request, `$/setTrace` -- is answered as anything
    // after it is, rather than taken for a broken handshake)
    let _ = connection.sender.send(Message::Response(Response::new_ok(id, result)));
    compile_time::keep_runs();
    let mut server = Server { state: State::default(), encoding, connection: &connection, backlog: VecDeque::new(), changed: HashMap::new() };
    let outcome = server.run();
    drop(server);
    drop(connection);
    let _ = io.join();
    outcome
}

/// The connection over standard input and output, as `lsp-server`'s
/// `Connection::stdio` makes it, but reading messages as the debug adapter
/// does (see [`crate::framing`]): a header line, or a body, longer than any
/// an editor sends is not taken into memory, and a message that is not one
/// is passed over. Its threads, to join once the connection is dropped.
fn stdio() -> (Connection, Io) {
    let (to_writer, from_server) = crossbeam_channel::bounded::<Message>(0);
    let writer = std::thread::Builder::new()
        .name("LspServerWriter".to_owned())
        .spawn(move || {
            let stdout = std::io::stdout();
            let mut stdout = stdout.lock();
            from_server.into_iter().try_for_each(|m| m.write(&mut stdout))
        })
        .expect("the writer starts");
    // (a channel that holds none is always empty, and what runs while nothing
    // is asked looks whether it is)
    let (to_server, from_reader) = crossbeam_channel::bounded::<Message>(64);
    let reader = std::thread::Builder::new()
        .name("LspServerReader".to_owned())
        .spawn(move || {
            let stdin = std::io::stdin();
            let mut stdin = stdin.lock();
            while let Some(frame) = crate::framing::read_frame(&mut stdin) {
                let crate::framing::Frame::Body(body) = frame else { continue };
                let Ok(msg) = serde_json::from_slice::<Message>(&body) else { continue };
                let exit = matches!(&msg, Message::Notification(n) if n.method == "exit");
                if to_server.send(msg).is_err() || exit {
                    break;
                }
            }
        })
        .expect("the reader starts");
    (Connection { sender: to_writer, receiver: from_reader }, Io { reader, writer })
}

/// The threads of a connection [`stdio`] made.
struct Io {
    reader: std::thread::JoinHandle<()>,
    writer: std::thread::JoinHandle<std::io::Result<()>>,
}

impl Io {
    /// Wait for the writer to have written everything sent (and the reader
    /// to have stopped, if it has: one waiting on an editor that is still
    /// there is left to end with the process).
    fn join(self) -> std::io::Result<()> {
        if self.reader.is_finished() {
            let _ = self.reader.join();
        }
        self.writer.join().unwrap_or(Ok(()))
    }
}

/// UTF-8 positions where the editor can take them; UTF-16, the protocol's
/// own, otherwise.
fn negotiated(params: &Value) -> Encoding {
    let offered = params.pointer("/capabilities/general/positionEncodings").and_then(Value::as_array);
    if offered.is_some_and(|o| o.iter().any(|e| e == "utf-8")) { Encoding::Utf8 } else { Encoding::Utf16 }
}

fn capabilities(encoding: Encoding) -> Value {
    json!({
        "positionEncoding": encoding.name(),
        "textDocumentSync": { "openClose": true, "change": 1, "save": { "includeText": false } },
        "hoverProvider": true,
        "definitionProvider": true,
        "referencesProvider": true,
        "documentHighlightProvider": true,
        "renameProvider": { "prepareProvider": true },
        "completionProvider": { "triggerCharacters": [".", ">", " "], "resolveProvider": false },
        "documentSymbolProvider": true,
        "workspaceSymbolProvider": true,
        "documentFormattingProvider": true,
        "inlayHintProvider": true,
        "codeLensProvider": { "resolveProvider": false },
        "codeActionProvider": { "codeActionKinds": ["quickfix", FIX_ALL] },
        "semanticTokensProvider": {
            "legend": { "tokenTypes": colours::TOKEN_TYPES, "tokenModifiers": colours::TOKEN_MODIFIERS },
            "full": true,
        },
    })
}

struct Server<'c> {
    state: State,
    encoding: Encoding,
    connection: &'c Connection,
    /// what the editor sent that has been read, not yet handled
    backlog: VecDeque<Message>,
    /// when each file the editor has open was last changed
    changed: HashMap<String, std::time::Instant>,
}

impl Server<'_> {
    fn run(&mut self) -> Result<(), String> {
        let receiver = self.connection.receiver.clone();
        loop {
            let message = match self.backlog.pop_front() {
                Some(m) => m,
                None if self.state.stale.is_empty() && self.state.cleared.is_empty() && self.state.unfinished.is_empty() => match receiver.recv() {
                    Ok(m) => m,
                    Err(_) => return Ok(()),
                },
                None => match receiver.recv_timeout(QUIET) {
                    Ok(m) => m,
                    Err(crossbeam_channel::RecvTimeoutError::Timeout) => {
                        match self.state.stale.is_empty() && self.state.cleared.is_empty() {
                            true => self.finish(),
                            false => self.publish(),
                        }
                        continue;
                    }
                    Err(crossbeam_channel::RecvTimeoutError::Disconnected) => return Ok(()),
                },
            };
            match message {
                Message::Request(req) => {
                    // (the `exit` that follows, which the connection would
                    // wait for, may have been read already)
                    if req.method == "shutdown" && self.backlog.iter().any(|m| matches!(m, Message::Notification(n) if n.method == "exit")) {
                        self.send(Message::Response(Response::new_ok(req.id, ())));
                        return Ok(());
                    }
                    if self.connection.handle_shutdown(&req).map_err(|e| e.to_string())? {
                        return Ok(());
                    }
                    // what the editor has sent since: a request it has
                    // since cancelled, or about a file it has since
                    // changed, is not worth analysing for (it asks again)
                    self.backlog.extend(receiver.try_iter());
                    // and one about a file changed a moment ago waits a
                    // moment for the next keystroke, which would overtake it
                    if let Some(at) = self.settling(&req) {
                        while self.overtaken(&req).is_none() {
                            let Some(left) = (at + QUIET).checked_duration_since(std::time::Instant::now()) else { break };
                            match receiver.recv_timeout(left) {
                                Ok(m) => self.backlog.push_back(m),
                                Err(_) => break,
                            }
                        }
                    }
                    if let Some(gone) = self.overtaken(&req) {
                        self.send(Message::Response(gone));
                        continue;
                    }
                    let response = self.request(req);
                    self.send(Message::Response(response));
                }
                Message::Notification(n) => {
                    if n.method == "exit" {
                        return Ok(());
                    }
                    self.notification(n);
                }
                Message::Response(_) => {}
            }
        }
    }

    /// When the file `req` is about was last changed, if it was less than
    /// [`QUIET`] ago and `req` is one a change overtakes.
    fn settling(&self, req: &Request) -> Option<std::time::Instant> {
        let uri = req.params.pointer("/textDocument/uri").and_then(Value::as_str)?;
        let at = *self.changed.get(uri)?;
        (OVERTAKEN.contains(&req.method.as_str()) && at.elapsed() < QUIET).then_some(at)
    }

    /// What `req` is answered with if it is not worth answering, as what
    /// the editor sent after it says: it was cancelled
    /// (`$/cancelRequest`), or the file it is about was changed since
    /// (and a request for semantic tokens or the like is sent again for
    /// the new text). A request about anything else is answered.
    fn overtaken(&self, req: &Request) -> Option<Response> {
        let cancelled = self.backlog.iter().any(|m| {
            matches!(m, Message::Notification(n) if n.method == "$/cancelRequest" && n.params.get("id").is_some_and(|id| request_id(id) == Some(req.id.clone())))
        });
        if cancelled {
            return Some(Response::new_err(req.id.clone(), REQUEST_CANCELLED, "cancelled".into()));
        }
        let uri = req.params.pointer("/textDocument/uri").and_then(Value::as_str)?;
        if !OVERTAKEN.contains(&req.method.as_str()) {
            return None;
        }
        let changed = self.backlog.iter().any(|m| {
            matches!(m, Message::Notification(n) if n.method == "textDocument/didChange" && n.params.pointer("/textDocument/uri").and_then(Value::as_str) == Some(uri))
        });
        changed.then(|| Response::new_err(req.id.clone(), CONTENT_MODIFIED, "the file has changed since".into()))
    }

    fn send(&self, message: Message) {
        let _ = self.connection.sender.send(message);
    }

    fn notification(&mut self, n: Notification) {
        let p = &n.params;
        let uri = p.pointer("/textDocument/uri").and_then(Value::as_str).unwrap_or("").to_string();
        match n.method.as_str() {
            "textDocument/didOpen" => {
                let Some(path) = path_of(&uri) else { return };
                let text = p.pointer("/textDocument/text").and_then(Value::as_str).unwrap_or("").to_string();
                self.state.open(&uri, path.clone(), text);
                let path = state::canonical(&path);
                self.state.package_of(&path);
            }
            "textDocument/didChange" => {
                self.changed.insert(uri.clone(), std::time::Instant::now());
                // (the whole text, as the server asked for it)
                if let Some(text) = p.get("contentChanges").and_then(Value::as_array).and_then(|c| c.last()).and_then(|c| c.get("text")).and_then(Value::as_str) {
                    self.state.edit(&uri, text.to_string());
                }
            }
            "textDocument/didClose" => {
                self.changed.remove(&uri);
                self.state.close(&uri);
            }
            "workspace/didChangeWatchedFiles" => {
                let changes = p.get("changes").and_then(Value::as_array).cloned().unwrap_or_default();
                for c in changes {
                    if let Some(path) = c.get("uri").and_then(Value::as_str).and_then(path_of) {
                        self.state.disk_changed(&path);
                    }
                }
            }
            _ => {}
        }
    }

    /// Publish what is wrong with each package that changed, for each of its
    /// modules, and clear what was published for a file that no longer has
    /// anything wrong (or that no package holds).
    fn publish(&mut self) {
        let mut stale: Vec<usize> = self.state.stale.drain().collect();
        stale.sort_unstable();
        let mut cleared: HashSet<PathBuf> = self.state.cleared.drain().collect();
        let open: HashMap<PathBuf, String> = self.open_uris();
        let receiver = self.connection.receiver.clone();
        while let Some(p) = stale.pop() {
            let encoding = self.encoding;
            // a part at a time, and not while the editor waits for an
            // answer: what is left is published once it is quiet again
            let mut stop = || !receiver.is_empty();
            compile_time::answering();
            let Some((pkg, mut found)) = self.found(p, encoding, &mut stop) else {
                if self.state.packages.get(p).is_some_and(Option::is_some) && stop() {
                    self.state.stale.insert(p);
                    self.state.stale.extend(stale);
                    self.state.cleared.extend(cleared);
                    return;
                }
                continue;
            };
            // the open files, to lint and to tell
            let opened: Vec<(usize, PathBuf, String)> = pkg.read.modules.iter().enumerate().filter(|(_, m)| open.contains_key(&m.disk)).map(|(i, m)| (i, m.disk.clone(), m.text.clone())).collect();
            // and the lints of each file the editor has open (docs/LINT.md),
            // once the checker is done with the package, with the facts its
            // features are answered from (its part, or the package whole)
            for (index, disk, text) in &opened {
                // (only while the file is as it was when they were worked out)
                let said = match self.state.focused(p, *index) {
                    Some((pkg, f)) if f.analysis.sources.file(*index).text == *text && !compile_time::put_off() => {
                        let checked = crate::lint::Checked { read: &pkg.read, analysis: &f.analysis, index: &f.index, module: *index };
                        lints(disk, text, Some(&checked))
                    }
                    _ => lints(disk, text, None),
                };
                let lints: Vec<Value> = said.iter().map(|d| lint_diagnostic(d, text, encoding)).collect();
                if lints.is_empty() {
                    continue;
                }
                match found.iter_mut().find(|(p, _)| p == disk) {
                    Some((_, list)) => list.extend(lints),
                    None => found.push((disk.clone(), lints)),
                }
            }
            // (each open file is told, if only that nothing is wrong)
            for (_, disk, _) in &opened {
                if !found.iter().any(|(p, _)| p == disk) {
                    found.push((disk.clone(), Vec::new()));
                }
            }
            // (nothing is wrong with Std as another `idyll` has it, though
            // this one may not make sense of it)
            for (disk, list) in &mut found {
                if crate::std_copy::of_another(disk) {
                    list.clear();
                }
            }
            let mut now: HashSet<PathBuf> = HashSet::new();
            let mut messages = Vec::new();
            for (path, list) in found {
                if !list.is_empty() {
                    now.insert(path.clone());
                }
                let uri = open.get(&path).cloned().unwrap_or_else(|| uri_of(&path));
                messages.push(publish_message(&uri, list));
            }
            let pkg = self.state.packages[p].as_mut().expect("analysed");
            // (once they have been run to their end they are not run again
            // for the same modules, whatever they come to)
            match compile_time::put_off() && !pkg.finished {
                true => self.state.unfinished.insert(p),
                false => self.state.unfinished.remove(&p),
            };
            for gone in pkg.published.difference(&now) {
                cleared.insert(gone.clone());
            }
            for path in &now {
                cleared.remove(path);
            }
            pkg.published = now;
            for m in messages {
                self.send(m);
            }
        }
        for path in cleared {
            let uri = open.get(&path).cloned().unwrap_or_else(|| uri_of(&path));
            self.send(publish_message(&uri, Vec::new()));
        }
    }

    /// Run to its end what a package's macros and derives had still to do,
    /// unless the editor sends something, which stops it until it is quiet
    /// again; and then have what is wrong with the package told again.
    fn finish(&mut self) {
        let Some(&p) = self.state.unfinished.iter().next() else { return };
        let receiver = self.connection.receiver.clone();
        let asked = receiver.clone();
        compile_time::quietly(move || !asked.is_empty());
        let encoding = self.encoding;
        self.found(p, encoding, &mut || !receiver.is_empty());
        if compile_time::put_off() || !receiver.is_empty() {
            return;
        }
        self.state.unfinished.remove(&p);
        if let Some(Some(pkg)) = self.state.packages.get_mut(p) {
            pkg.finished = true;
            self.state.stale.insert(p);
        }
    }

    /// What is wrong with package `p`, by file: its parts checked where
    /// they changed (see [`idyllic::editing::diagnose`]), or, if it is not
    /// read in parts, the package analysed whole. `None` if it could not be
    /// read, or `stop` stopped it.
    fn found(&mut self, p: usize, encoding: Encoding, stop: &mut dyn FnMut() -> bool) -> Option<(&state::Package, Vec<(PathBuf, Vec<Value>)>)> {
        let pkg = self.state.packages.get_mut(p)?.as_mut()?;
        if pkg.parted {
            let (read, memory) = (&pkg.read, &pkg.memory);
            match guarded(|| read.diagnose(&mut memory.borrow_mut(), stop)) {
                Ok(Some(Some(d))) => {
                    let pkg = self.state.packages[p].as_ref()?;
                    let mut found = placed(pkg, &d.diagnostics, &d.sources, None, encoding);
                    for (at, ty) in &d.tests {
                        let Some((m, start)) = d.sources.locate(at.start).filter(|(m, _)| *m < pkg.read.modules.len()) else { continue };
                        let file = d.sources.file(m);
                        let end = at.end.saturating_sub(file.base).min(file.text.len());
                        let Some((a, b)) = names::name_part(&file.text[start..end]) else { continue };
                        test_of_type(&file.text, (start + a, start + b), ty, encoding, &mut found[m]);
                    }
                    return Some((pkg, by_file(pkg, found)));
                }
                Ok(Some(None)) => return None,
                Ok(None) => pkg.parted = false,
                Err(_) => {
                    pkg.memory.borrow_mut().clear();
                    pkg.parted = false;
                }
            }
        }
        let (pkg, facts) = self.state.analysed(p)?;
        Some((pkg, diagnostics(pkg, &facts, encoding)))
    }

    /// The URI each open file is known by in the editor, by its path.
    fn open_uris(&self) -> HashMap<PathBuf, String> {
        self.state.docs.values().map(|d| (d.path.clone(), d.uri.clone())).collect()
    }

    fn request(&mut self, req: Request) -> Response {
        let id = req.id.clone();
        let method = req.method.clone();
        compile_time::answering();
        match guarded(|| self.answer(&req)) {
            Ok(Ok(value)) => Response::new_ok(id, value),
            Ok(Err(why)) if why == UNKNOWN => Response::new_err(id, -32601, format!("{method}: {why}")),
            Ok(Err(why)) => error(id, &why),
            Err(panic) => error(id, &format!("{method}: the compiler stopped: {panic}")),
        }
    }

    fn answer(&mut self, req: &Request) -> Result<Value, String> {
        let p = &req.params;
        let uri = p.pointer("/textDocument/uri").and_then(Value::as_str).unwrap_or("").to_string();
        let encoding = self.encoding;
        if !SERVED.contains(&req.method.as_str()) {
            return Err(UNKNOWN.to_string());
        }
        // what needs only the text
        let doc_text = self.state.docs.get(&uri).map(|d| d.text.clone());
        // a literate file is answered about from its code cells, blanked
        // around, which are where they are in the file (idyllic::literate)
        let literate = self.state.docs.get(&uri).is_some_and(|d| idyllic::literate::is_literate(&d.path));
        let code = |t: &str| if literate { idyllic::literate::read(t).code } else { t.to_string() };
        match req.method.as_str() {
            "textDocument/formatting" => return Ok(doc_text.map_or(json!([]), |t| features::formatting(&t, literate, encoding))),
            "textDocument/documentSymbol" => return Ok(doc_text.map_or(json!([]), |t| features::document_symbols(&code(&t), encoding))),
            "textDocument/codeAction" => {
                let path = self.state.docs.get(&uri).map(|d| d.path.clone());
                // the checker's facts, if the package is analysed as the file is now
                let at = path.as_ref().and_then(|path| self.state.package_of(path));
                let analysed = at.and_then(|(i, m)| self.state.analysed(i).map(|(_, f)| (i, f, m)));
                return Ok(match (doc_text, path) {
                    (Some(t), Some(path)) => {
                        let checked = analysed.as_ref().filter(|(_, f, m)| !compile_time::put_off() && f.analysis.sources.file(*m).text == t).and_then(|(i, f, m)| {
                            let read = &self.state.packages.get(*i)?.as_ref()?.read;
                            Some(crate::lint::Checked { read, analysis: &f.analysis, index: &f.index, module: *m })
                        });
                        code_actions(&uri, &path, &t, p, encoding, checked.as_ref())
                    }
                    _ => json!([]),
                });
            }
            "workspace/symbol" => {
                let query = p.get("query").and_then(Value::as_str).unwrap_or("").to_string();
                let open = self.open_uris();
                let ids: Vec<usize> = (0..self.state.packages.len()).collect();
                let mut analysed: Vec<(usize, Rc<Facts>)> = Vec::new();
                for i in ids {
                    if let Some((_, f)) = self.state.analysed(i) {
                        analysed.push((i, f));
                    }
                }
                let pairs: Vec<(&state::Package, &Facts)> =
                    analysed.iter().filter_map(|(i, f)| self.state.packages[*i].as_ref().map(|p| (p, &**f))).collect();
                return Ok(features::workspace_symbols(&pairs, &query, encoding, &open));
            }
            _ => {}
        }
        let Some(text) = doc_text else { return Ok(empty(&req.method)) };
        let Some(path) = self.state.docs.get(&uri).map(|d| d.path.clone()) else { return Ok(empty(&req.method)) };
        let Some((p_ix, module)) = self.state.package_of(&path) else { return Ok(empty(&req.method)) };
        let open: HashMap<PathBuf, String> = self.open_uris();
        let whole = WHOLE.contains(&req.method.as_str());
        let answered = if whole { self.state.analysed(p_ix) } else { self.state.focused(p_ix, module) };
        let Some((pkg, facts)) = answered else { return Ok(empty(&req.method)) };
        // (a name may be used in what a macro has still to write)
        if compile_time::put_off() && req.method == "textDocument/rename" {
            return Err("the package's macros have not all been run yet: rename once they have".into());
        }
        let new_lines = Lines::new(&text, encoding);
        let offset = p.get("position").map_or(0, |pos| new_lines.offset_of(pos));
        // A file that does not parse is known as it was when it last did:
        // what is outside the edit since is where it was, moved by it.
        let (facts, shift): (Rc<Facts>, Option<Shift>) = match pkg.parsed.get(&module) {
            Some(then) if !features::current(pkg, &facts, module) || !state::parses(&code(&text)) => {
                let old = &then.analysis.sources.file(module).text;
                if *old == text { (then.clone(), None) } else { (then.clone(), Some(Shift::between(old, &text))) }
            }
            _ => (facts, None),
        };
        let old_text = facts.analysis.sources.file(module).text.clone();
        let old_lines = Lines::new(&old_text, encoding);
        // from here on, what the requests read is Idyll: the same text for a
        // `.idl` file, and for a literate one its code at the same offsets
        // (the cells of a literate file that are no part of its module, a run
        // cell's and a sketch's, are coloured as code all the same)
        let beside = if literate && req.method == "textDocument/semanticTokens/full" { colours::cells_beside(&text) } else { Vec::new() };
        let written = &text;
        let (text, old_text) = (code(&text), code(&old_text));
        // the cursor in the text analysed
        let old_offset = match &shift {
            None => Some(offset),
            Some(s) => s.to_old(offset),
        };
        let at_old = |o: usize| At { pkg, facts: &facts, module, text: &old_text, offset: o, encoding };
        // an answer about the text analysed, about the text as it is now
        let moved = |mut v: Value| -> Value {
            if let Some(s) = &shift {
                remap(&mut v, &uri, &old_lines, &new_lines, s);
            }
            v
        };
        let nothing = empty(&req.method);
        Ok(match req.method.as_str() {
            "textDocument/hover" => old_offset.map_or(nothing, |o| moved(features::hover(&at_old(o)))),
            "textDocument/definition" => old_offset.map_or(nothing, |o| moved(features::definition(&at_old(o), &open))),
            "textDocument/references" => {
                let declaration = p.pointer("/context/includeDeclaration").and_then(Value::as_bool).unwrap_or(true);
                old_offset.map_or(nothing, |o| moved(features::references(&at_old(o), declaration, &open)))
            }
            "textDocument/documentHighlight" => old_offset.map_or(nothing, |o| moved(features::highlights(&at_old(o)))),
            "textDocument/prepareRename" | "textDocument/rename" if shift.is_some() => {
                return Err("the file does not parse as it is: rename once it does".into());
            }
            "textDocument/prepareRename" => features::prepare_rename(&at_old(offset))?,
            "textDocument/rename" => {
                let to = p.get("newName").and_then(Value::as_str).unwrap_or("");
                features::rename(&at_old(offset), to, &open)?
            }
            "textDocument/completion" => {
                let at = At { pkg, facts: &facts, module, text: &text, offset, encoding };
                // (`>` and a space ask only after a pipe: elsewhere they are
                // typing, not asking)
                let trigger = p.pointer("/context/triggerCharacter").and_then(Value::as_str);
                let piping = text[..offset].trim_end().ends_with("|>");
                if matches!(trigger, Some(">" | " ")) && !piping {
                    json!({ "isIncomplete": false, "items": [] })
                } else {
                    features::completion(&at)
                }
            }
            "textDocument/inlayHint" => {
                let range = p.get("range").map_or((0, text.len()), |r| {
                    (r.get("start").map_or(0, |s| new_lines.offset_of(s)), r.get("end").map_or(text.len(), |e| new_lines.offset_of(e)))
                });
                features::inlay_hints(&at_old(0), &text, shift.as_ref(), range, &open)
            }
            "textDocument/semanticTokens/full" => colours::semantic_tokens(pkg, &facts, module, &text, shift.as_ref(), &beside, written, encoding),
            "idyll/ir" => {
                let ir = p.get("ir").and_then(Value::as_str).unwrap_or("cut");
                features::ir(pkg, module, &text, offset, ir, encoding)
            }
            "textDocument/codeLens" => {
                let at = At { pkg, facts: &facts, module, text: &text, offset, encoding };
                features::code_lenses(&uri, &pkg.read.modules[module].path, &text, shift.is_none().then_some(&at), encoding)
            }
            _ => return Err(UNKNOWN.to_string()),
        })
    }
}

/// What a request the server does not serve is answered with: the
/// protocol's MethodNotFound, rather than nothing.
const UNKNOWN: &str = "the Idyll language server does not serve this request";

/// `v`, an answer about the old text of a file, about the new: each place
/// in that file (a `range`, `selectionRange` or `position`, but in a
/// location of another file) moved by `shift`, and one inside what
/// changed to where the change starts.
fn remap(v: &mut Value, uri: &str, old: &Lines, new: &Lines, shift: &Shift) {
    let place = |p: &mut Value| {
        let at = old.offset_of(p);
        let to = shift.to_new(at).unwrap_or(shift.start());
        *p = new.position(to);
    };
    match v {
        Value::Object(map) => {
            if let Some(other) = map.get("uri").and_then(Value::as_str)
                && other != uri
            {
                return;
            }
            for (k, x) in map.iter_mut() {
                match k.as_str() {
                    "range" | "selectionRange" => {
                        if let Some(s) = x.get_mut("start") {
                            place(s);
                        }
                        if let Some(e) = x.get_mut("end") {
                            place(e);
                        }
                    }
                    "position" => place(x),
                    _ => remap(x, uri, old, new, shift),
                }
            }
        }
        Value::Array(items) => {
            for x in items {
                remap(x, uri, old, new, shift);
            }
        }
        _ => {}
    }
}

/// The protocol's `RequestCancelled` and `ContentModified`.
const REQUEST_CANCELLED: i32 = -32800;
const CONTENT_MODIFIED: i32 = -32801;

/// The requests about a file that are not answered once the file has
/// changed after them: what the editor asks again of the new text, or
/// asked of where the cursor was.
const OVERTAKEN: &[&str] = &[
    "textDocument/semanticTokens/full",
    "textDocument/inlayHint",
    "textDocument/codeLens",
    "textDocument/documentHighlight",
    "textDocument/hover",
];

/// A request's id, as a `$/cancelRequest` names it.
fn request_id(id: &Value) -> Option<RequestId> {
    match id {
        Value::Number(n) => n.as_i64().and_then(|n| i32::try_from(n).ok()).map(RequestId::from),
        Value::String(s) => Some(RequestId::from(s.clone())),
        _ => None,
    }
}

/// The requests answered from the package analysed whole, rather than from
/// the part of it the file is in: those about every place a name is.
const WHOLE: &[&str] = &["textDocument/references", "textDocument/prepareRename", "textDocument/rename"];

/// Every request the server answers.
const SERVED: &[&str] = &[
    "textDocument/hover",
    "textDocument/definition",
    "textDocument/references",
    "textDocument/documentHighlight",
    "textDocument/prepareRename",
    "textDocument/rename",
    "textDocument/completion",
    "textDocument/documentSymbol",
    "textDocument/formatting",
    "textDocument/inlayHint",
    "textDocument/codeLens",
    "textDocument/codeAction",
    "textDocument/semanticTokens/full",
    "workspace/symbol",
    "idyll/ir",
];

/// What a request gets when there is nothing to say: what the protocol says
/// an answer of nothing is for it.
fn empty(method: &str) -> Value {
    match method {
        "textDocument/completion" => json!({ "isIncomplete": false, "items": [] }),
        "textDocument/semanticTokens/full" => json!({ "data": [] }),
        "textDocument/references" | "textDocument/documentHighlight" | "textDocument/inlayHint" | "textDocument/codeLens"
        | "textDocument/documentSymbol" | "textDocument/formatting" | "textDocument/codeAction" => json!([]),
        _ => Value::Null,
    }
}

fn error(id: RequestId, why: &str) -> Response {
    // (RequestFailed: the editor says it to the person)
    Response::new_err(id, -32803, why.to_string())
}

/// The kind of the action that makes every safe fix in a file.
const FIX_ALL: &str = "source.fixAll.idyll";

/// What `idyll lint` finds in `text`, the file at `path`, with its
/// package's `[lint]` table.
/// The checker's facts are used where `checked` gives them, for the text
/// as it was analysed.
fn lints(path: &std::path::Path, text: &str, checked: Option<&crate::lint::Checked<'_>>) -> Vec<idyllic_diagnostics::Diagnostic> {
    let (config, _) = crate::lint::config_for(path);
    match checked {
        Some(c) => idyllic_lint::lint(text, c, &config).diagnostics,
        None => idyllic_lint::lint(text, &idyllic_lint::NoFacts, &config).diagnostics,
    }
}

/// A lint as the protocol has it: from `idyll lint`, with its rule as its
/// code and the style guide's rule as where to read about it.
fn lint_diagnostic(d: &idyllic_diagnostics::Diagnostic, text: &str, encoding: Encoding) -> Value {
    let span = d.primary_span();
    let severity = match d.severity {
        idyllic_diagnostics::Severity::Error => 1,
        idyllic_diagnostics::Severity::Warning => 2,
        idyllic_diagnostics::Severity::Hint => 4,
    };
    let mut message = d.message.clone();
    for h in &d.help {
        message.push('\n');
        message.push_str(h);
    }
    let end = span.end.clamp(span.start, text.len());
    let mut diag = json!({
        "range": Lines::new(text, encoding).range((span.start.min(text.len()), end)),
        "severity": severity,
        "source": "idyll lint",
        "message": message,
    });
    if let Some(code) = &d.code {
        diag["code"] = json!(code);
        if let Some(rule) = idyllic_lint::rules::rule(code) {
            diag["codeDescription"] = json!({ "href": rule.url() });
        }
    }
    diag
}

/// The quick fixes for the lints in the range asked about, each its own
/// action, and one that makes every safe fix in the file.
fn code_actions(uri: &str, path: &std::path::Path, text: &str, p: &Value, encoding: Encoding, checked: Option<&crate::lint::Checked<'_>>) -> Value {
    let lines = Lines::new(text, encoding);
    let (from, to) = p.get("range").map_or((0, text.len()), |r| {
        (r.get("start").map_or(0, |s| lines.offset_of(s)), r.get("end").map_or(text.len(), |e| lines.offset_of(e)))
    });
    let only: Option<Vec<String>> = p.pointer("/context/only").and_then(Value::as_array).map(|o| o.iter().filter_map(Value::as_str).map(str::to_string).collect());
    let wants = |kind: &str| only.as_ref().is_none_or(|o| o.iter().any(|k| kind == k || kind.starts_with(&format!("{k}."))));
    let found = lints(path, text, checked);
    let mut actions = Vec::new();
    if wants("quickfix") {
        for d in &found {
            let span = d.primary_span();
            // (a lint the range touches, or the range is in)
            if span.end < from || span.start > to {
                continue;
            }
            for fix in &d.fixes {
                let edits: Vec<Value> = fix
                    .edits
                    .iter()
                    .map(|e| json!({ "range": lines.range((e.span.start, e.span.end)), "newText": e.text }))
                    .collect();
                let safe = fix.applicability == idyllic_diagnostics::Applicability::Safe;
                let title = if safe { fix.title.clone() } else { format!("{} (unsafe: check what it does)", fix.title) };
                actions.push(json!({
                    "title": title,
                    "kind": "quickfix",
                    "diagnostics": [lint_diagnostic(d, text, encoding)],
                    "isPreferred": safe,
                    "edit": { "changes": { uri: edits } },
                }));
            }
        }
    }
    if wants(FIX_ALL) {
        let fixes = idyllic_lint::fix::chosen(&found, false);
        if let Ok(fixed) = idyllic_lint::fixed(text, &fixes)
            && fixed.applied > 0
            && fixed.text != text
        {
            let whole = lines.range((0, text.len()));
            actions.push(json!({
                "title": "Fix all safe lints in the file",
                "kind": FIX_ALL,
                "edit": { "changes": { uri: [{ "range": whole, "newText": fixed.text }] } },
            }));
        }
    }
    Value::Array(actions)
}

fn publish_message(uri: &str, list: Vec<Value>) -> Message {
    Message::Notification(Notification::new("textDocument/publishDiagnostics".into(), json!({ "uri": uri, "diagnostics": list })))
}

/// The name a diagnostic with no place of its own is about, where it is
/// written in the package: the name it quotes (`` `x` ``), or the one it ends
/// with (`name not in scope: x`); bound there, if it is bound in the
/// package, or else used.
fn named_in_message(facts: &Facts, message: &str) -> Option<(usize, (usize, usize))> {
    let quoted = message.split('`').nth(1).filter(|_| message.matches('`').count() >= 2);
    let last = message.rsplit(": ").next().filter(|w| !w.is_empty() && !w.contains(char::is_whitespace));
    let name = quoted.or(last)?;
    let index = &facts.index;
    let text_of = |o: &names::Occ| &facts.analysis.sources.file(o.module).text[o.span.0..o.span.1];
    let found = index.occs.iter().find(|o| o.binds && text_of(o) == name).or_else(|| index.occs.iter().find(|o| text_of(o) == name))?;
    Some((found.module, found.span))
}

/// What is wrong with the package, by the file it is in: each diagnostic at
/// its first label in a module of the package, the rest of its labels there
/// as related places. One with no place of its own is put on the name it
/// is about, where it can be told; one about the package and no name in it
/// (a dependency that is not there) is at the top of its root module; and
/// one about a place outside the package (the prelude's) is not said.
fn diagnostics(pkg: &state::Package, facts: &Facts, encoding: Encoding) -> Vec<(PathBuf, Vec<Value>)> {
    let analysis = &facts.analysis;
    let mut by = placed(pkg, &analysis.diagnostics, &analysis.sources, Some(facts), encoding);
    wrong_tests(pkg, facts, encoding, &mut by);
    by_file(pkg, by)
}

/// Each of `found`, a diagnostic pointing into `sources`, in the module of
/// the package it is about (see [`diagnostics`]); one about no place, on
/// the name it is about where `facts` can say where that is.
fn placed(pkg: &state::Package, found: &[idyllic_diagnostics::Diagnostic], sources: &idyllic_span::SourceMap, facts: Option<&Facts>, encoding: Encoding) -> Vec<Vec<Value>> {
    let modules = pkg.read.modules.len();
    let mut by: Vec<Vec<Value>> = vec![Vec::new(); modules];
    let place = |offset: usize| sources.locate(offset).filter(|(m, _)| *m < modules);
    for d in found {
        let severity = match d.severity {
            idyllic_diagnostics::Severity::Error => 1,
            idyllic_diagnostics::Severity::Warning => 2,
            idyllic_diagnostics::Severity::Hint => 4,
        };
        let mut message = d.message.clone();
        let primary = d.labels.iter().find(|l| place(l.span.start).is_some());
        let (module, range) = match primary {
            Some(l) => {
                let (m, s) = place(l.span.start).expect("found");
                let file = sources.file(m);
                let e = l.span.end.saturating_sub(file.base).clamp(s, file.text.len());
                if !matches!(l.message.as_str(), "" | "used here") {
                    message = format!("{message}: {}", l.message);
                }
                (m, Lines::new(&file.text, encoding).range((s, e)))
            }
            None if d.labels.is_empty() => match facts.and_then(|f| named_in_message(f, &d.message)) {
                Some((m, span)) => (m, Lines::new(&sources.file(m).text, encoding).range(span)),
                None => (0, Lines::new(&sources.file(0).text, encoding).range((0, 0))),
            },
            None => continue,
        };
        for h in &d.help {
            message.push('\n');
            message.push_str(h);
        }
        let related: Vec<Value> = d
            .labels
            .iter()
            .filter(|l| !std::ptr::eq(*l, primary.expect("a primary label")) && !l.message.is_empty())
            .filter_map(|l| {
                let (m, s) = place(l.span.start)?;
                let file = sources.file(m);
                let e = l.span.end.saturating_sub(file.base).clamp(s, file.text.len());
                Some(json!({
                    "location": { "uri": uri_of(&pkg.read.modules[m].disk), "range": Lines::new(&file.text, encoding).range((s, e)) },
                    "message": l.message,
                }))
            })
            .collect();
        let mut diag = json!({ "range": range, "severity": severity, "source": "idyll", "message": message });
        if !related.is_empty() {
            diag["relatedInformation"] = Value::Array(related);
        }
        by[module].push(diag);
    }
    // what kept the package from being read whole, in the file opened
    for problem in &pkg.read.problems {
        let this = &sources.file(pkg.read.this).text;
        by[pkg.read.this].push(json!({
            "range": Lines::new(this, encoding).range((0, 0)),
            "severity": 1,
            "source": "idyll",
            "message": problem,
        }));
    }
    by
}

/// A test that is not `() -> ()`, which `idyll test` refuses, though
/// checking a package as a library does not look: of the tests `facts`
/// checked, added to `by`, by module.
fn wrong_tests(pkg: &state::Package, facts: &Facts, encoding: Encoding, by: &mut [Vec<Value>]) {
    let analysis = &facts.analysis;
    for &u in &analysis.module.tests {
        let Some(&(m, span)) = facts.index.binder.get(&u) else { continue };
        let Some(ty) = names::core_type_of(&pkg.read, analysis, &facts.index, u) else { continue };
        test_of_type(&analysis.sources.file(m).text, span, &ty, encoding, &mut by[m]);
    }
}

/// What is said of the test whose name is at `span` of `text`, of type
/// `ty`, if that is not `() -> ()`, added to `out`.
fn test_of_type(text: &str, span: (usize, usize), ty: &idyllic_typecheck::core::Core, encoding: Encoding, out: &mut Vec<Value>) {
    let sig = crate::find::shape::Sig::of_core(ty);
    let unit = crate::find::shape::Ty::Con("()".into(), Vec::new());
    if sig.args == [unit.clone()] && sig.result == unit {
        return;
    }
    let name = &text[span.0..span.1];
    let message = format!("a test has the wrong type: {name} is {ty}\na test takes () and gives (), with at most the effects the runtime handles, as main does: t : () -> () ! Eff");
    out.push(json!({ "range": Lines::new(text, encoding).range(span), "severity": 1, "source": "idyll", "message": message }));
}

/// `by`, a list for each module, as the files that have anything in theirs.
fn by_file(pkg: &state::Package, by: Vec<Vec<Value>>) -> Vec<(PathBuf, Vec<Value>)> {
    by.into_iter().enumerate().filter(|(_, l)| !l.is_empty()).map(|(m, l)| (pkg.read.modules[m].disk.clone(), l)).collect()
}
