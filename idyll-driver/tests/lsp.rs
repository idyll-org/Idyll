//! `idyll lsp`: the language server, driven as an editor drives it, over
//! its standard streams, on a package of two modules.

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

fn scratch(who: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("idyll-lsp-{}-{who}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    dir.canonicalize().unwrap()
}

const MANIFEST: &str = "[package]\nname = \"Demo\"\nversion = \"0.1.0\"\n";

const MAIN: &str = "\
use Std.Collections.List as L
use Geometry (area)

-- Twice a number.
double : Int -> Int
double n = n * 2

all : List Int
all = L.map double #[1, 2]

@test
squares : () -> ()
squares u = let fits = area 3 == 9 in ()

main : () -> ()
main u = let total = area 2 in ()
";

const GEOMETRY: &str = "\
-- The area of a square.
@pub
area : Int -> Int
area s = s * s
";

/// A server, started on a package of `Main` and `Geometry`.
struct Server {
    child: Child,
    stdin: ChildStdin,
    from: Receiver<Value>,
    /// what came that was not yet asked for
    kept: Vec<Value>,
    next: i64,
    dir: PathBuf,
}

fn uri(path: &Path) -> String {
    format!("file://{}", path.display())
}

impl Server {
    fn start(who: &str) -> Server {
        Server::start_with(who, &[])
    }

    /// The same, with `env` set for the server.
    fn start_with(who: &str, env: &[(&str, &Path)]) -> Server {
        Server::start_files(who, env, &[])
    }

    /// The same, with more files in `src/`, each opened too: a name and
    /// what it says.
    fn start_files(who: &str, env: &[(&str, &Path)], more: &[(&str, &str)]) -> Server {
        Server::start_in(scratch(who), env, more, true)
    }

    /// [`Server::start_files`], but on the stacks an editor starts it with:
    /// not the one `cargo test` asks every thread for (`RUST_MIN_STACK` in
    /// .cargo/config.toml), which hides a thread that is given too little.
    fn start_plain(who: &str, more: &[(&str, &str)]) -> Server {
        Server::start_in(scratch(who), &[], more, false)
    }

    /// The same, with the package in `dir`, which has a `src/`.
    fn start_in(dir: PathBuf, env: &[(&str, &Path)], more: &[(&str, &str)], test_stack: bool) -> Server {
        std::fs::write(dir.join("Idyll.toml"), MANIFEST).unwrap();
        std::fs::write(dir.join("src/Main.idl"), MAIN).unwrap();
        std::fs::write(dir.join("src/Geometry.idl"), GEOMETRY).unwrap();
        for (name, text) in more {
            let file = dir.join("src").join(name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        let mut command = Command::new(env!("CARGO_BIN_EXE_idyll"));
        command.args(["lsp", "--stdio"]).current_dir(&dir).env("IDYLL_HOME", dir.join("home")).envs(env.iter().copied());
        if !test_stack {
            command.env_remove("RUST_MIN_STACK");
        }
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn().expect("idyll lsp starts");
        let stdin = child.stdin.take().unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let (to, from) = channel();
        std::thread::spawn(move || {
            loop {
                let mut length = None;
                loop {
                    let mut line = String::new();
                    if out.read_line(&mut line).unwrap_or(0) == 0 {
                        return;
                    }
                    let line = line.trim_end();
                    if line.is_empty() {
                        break;
                    }
                    if let Some(n) = line.strip_prefix("Content-Length: ") {
                        length = n.parse::<usize>().ok();
                    }
                }
                let mut body = vec![0; length.expect("a length")];
                out.read_exact(&mut body).unwrap();
                if to.send(serde_json::from_slice(&body).unwrap()).is_err() {
                    return;
                }
            }
        });
        let mut s = Server { child, stdin, from, kept: Vec::new(), next: 1, dir };
        s.ask("initialize", json!({ "capabilities": {} }));
        s.tell("initialized", json!({}));
        for (name, text) in [("Main", MAIN), ("Geometry", GEOMETRY)].iter().chain(more) {
            let uri = s.uri(name);
            s.tell("textDocument/didOpen", json!({ "textDocument": { "uri": uri, "languageId": "idyll", "version": 1, "text": text } }));
        }
        s
    }

    /// A module's file: `Main`'s is `src/Main.idl`; one given with its
    /// extension, `Notes.lidl`, is `src/Notes.lidl`.
    fn uri(&self, module: &str) -> String {
        let file = if module.contains('.') { module.to_string() } else { format!("{module}.idl") };
        uri(&self.dir.join("src").join(file))
    }

    fn send(&mut self, message: Value) {
        let body = message.to_string();
        write!(self.stdin, "Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        self.stdin.flush().unwrap();
    }

    fn tell(&mut self, method: &str, params: Value) {
        self.send(json!({ "jsonrpc": "2.0", "method": method, "params": params }));
    }

    fn ask(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        loop {
            let m = self.from.recv_timeout(Duration::from_secs(120)).expect("an answer");
            if m.get("id") == Some(&json!(id)) {
                if let Some(e) = m.get("error") {
                    return json!({ "error": e["message"] });
                }
                return m["result"].clone();
            }
            self.kept.push(m);
        }
    }

    /// Ask about `module` at a line and column.
    fn at(&mut self, method: &str, module: &str, line: u32, character: u32, more: Value) -> Value {
        let mut params = json!({ "textDocument": { "uri": self.uri(module) }, "position": { "line": line, "character": character } });
        if let (Some(p), Some(m)) = (params.as_object_mut(), more.as_object()) {
            p.extend(m.clone());
        }
        self.ask(method, params)
    }

    /// The diagnostics published for `module`, waiting until there are
    /// some that `wanted` says are the ones looked for.
    fn diagnostics(&mut self, module: &str, wanted: impl Fn(&[Value]) -> bool) -> Vec<Value> {
        self.published(&self.uri(module), wanted)
    }

    /// The file at `path` opened and closed, and what the compiler says is
    /// wrong with it (not what the linter would have otherwise).
    fn opened(&mut self, path: &Path) -> Vec<Value> {
        let text = std::fs::read_to_string(path).expect("the file reads");
        self.tell("textDocument/didOpen", json!({ "textDocument": { "uri": uri(path), "languageId": "idyll", "version": 1, "text": text } }));
        let said = self.published(&uri(path), |_| true);
        self.tell("textDocument/didClose", json!({ "textDocument": { "uri": uri(path) } }));
        self.kept.clear();
        said.into_iter().filter(|d| d["source"] != "idyll lint").collect()
    }

    /// [`Server::diagnostics`], for a file by its URI.
    fn published(&mut self, uri: &str, wanted: impl Fn(&[Value]) -> bool) -> Vec<Value> {
        let deadline = std::time::Instant::now() + Duration::from_secs(120);
        loop {
            let found: Option<Vec<Value>> = self
                .kept
                .iter()
                .rev()
                .find(|m| m["method"] == "textDocument/publishDiagnostics" && m["params"]["uri"] == uri)
                .map(|m| m["params"]["diagnostics"].as_array().cloned().unwrap_or_default());
            if let Some(f) = found.filter(|f| wanted(f)) {
                return f;
            }
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            let m = self.from.recv_timeout(left).expect("diagnostics");
            self.kept.push(m);
        }
    }

    fn edit(&mut self, module: &str, text: &str) {
        let uri = self.uri(module);
        self.kept.clear();
        self.tell("textDocument/didChange", json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": text }] }));
    }

    fn stop(mut self) {
        self.ask("shutdown", Value::Null);
        self.tell("exit", Value::Null);
        let status = self.child.wait().unwrap();
        assert!(status.success());
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn range(line: u32, from: u32, to: u32) -> Value {
    json!({ "start": { "line": line, "character": from }, "end": { "line": line, "character": to } })
}

#[test]
fn an_editor_that_goes_before_it_starts_is_no_failure() {
    // (the VS Code extension's probe: `idyll lsp --stdio`, with nothing to read)
    let out = Command::new(env!("CARGO_BIN_EXE_idyll")).args(["lsp", "--stdio"]).stdin(Stdio::null()).output().unwrap();
    assert!(out.status.success());
}

#[test]
fn it_answers_about_names() {
    let mut s = Server::start("names");
    let main = s.uri("Main");
    let geometry = s.uri("Geometry");

    // hover: the type, where it is from, and the comment above it
    let h = s.at("textDocument/hover", "Main", 15, 22, json!({}));
    let shown = h["contents"]["value"].as_str().unwrap();
    assert!(shown.contains("area : Int -> Int"), "{shown}");
    assert!(shown.contains("in `Geometry`"), "{shown}");
    assert!(shown.contains("The area of a square."), "{shown}");
    assert_eq!(h["range"], range(15, 21, 25));
    // a parameter's type, and no comment of the definition it is in
    let h = s.at("textDocument/hover", "Main", 5, 11, json!({}));
    let shown = h["contents"]["value"].as_str().unwrap();
    assert!(shown.contains("n : Int") && !shown.contains("Twice"), "{shown}");

    // to a definition in another module, and in Std
    let d = s.at("textDocument/definition", "Main", 15, 22, json!({}));
    assert_eq!(d, json!([{ "uri": geometry, "range": range(3, 0, 4) }]));
    let d = s.at("textDocument/definition", "Main", 8, 9, json!({}));
    let std = d[0]["uri"].as_str().unwrap();
    assert!(std.ends_with("Collections/List.idl"), "{d}");
    let file = std.strip_prefix("file://").unwrap();
    let line = d[0]["range"]["start"]["line"].as_u64().unwrap() as usize;
    assert!(std::fs::read_to_string(file).unwrap().lines().nth(line).unwrap().starts_with("map"), "{d}");

    // every use, in each module
    let r = s.at("textDocument/references", "Geometry", 3, 1, json!({ "context": { "includeDeclaration": false } }));
    let mut places: Vec<(String, u64)> =
        r.as_array().unwrap().iter().map(|l| (l["uri"].as_str().unwrap().to_string(), l["range"]["start"]["line"].as_u64().unwrap())).collect();
    places.sort();
    assert_eq!(places, vec![(geometry.clone(), 2), (main.clone(), 1), (main.clone(), 12), (main.clone(), 15)]);

    // a rename, everywhere it is meant
    let p = s.at("textDocument/prepareRename", "Main", 5, 2, json!({}));
    assert_eq!(p["placeholder"], "double");
    let e = s.at("textDocument/rename", "Main", 15, 22, json!({ "newName": "size" }));
    assert_eq!(e["changes"][&geometry].as_array().unwrap().len(), 2, "{e}");
    assert_eq!(e["changes"][&main].as_array().unwrap().len(), 3, "{e}");
    let refused = s.at("textDocument/rename", "Main", 15, 22, json!({ "newName": "Size" }));
    assert!(refused["error"].as_str().unwrap().contains("not a lower-case name"), "{refused}");
    let refused = s.at("textDocument/prepareRename", "Main", 8, 9, json!({}));
    assert!(refused["error"].as_str().unwrap().contains("outside the package"), "{refused}");
    s.stop();
}

/// Std's sources, for going to a definition in them, are written to the
/// user's own cache -- not the shared temporary directory -- and a file
/// there is replaced, never written through.
#[test]
fn stds_sources_are_written_to_the_users_cache() {
    let cache = std::env::temp_dir().join(format!("idyll-lsp-{}-cache", std::process::id()));
    let _ = std::fs::remove_dir_all(&cache);
    std::fs::create_dir_all(&cache).unwrap();
    let cache = cache.canonicalize().unwrap();
    let mut s = Server::start_with("cache", &[("XDG_CACHE_HOME", &cache), ("HOME", &cache)]);
    let d = s.at("textDocument/definition", "Main", 8, 9, json!({}));
    let file = PathBuf::from(d[0]["uri"].as_str().unwrap().strip_prefix("file://").unwrap());
    if cfg!(target_os = "macos") {
        assert!(file.starts_with(cache.join("Library/Caches/idyll")), "{}", file.display());
    } else if cfg!(unix) {
        assert!(file.starts_with(cache.join("idyll")), "{}", file.display());
    }
    #[cfg(unix)]
    {
        let victim = cache.join("victim.txt");
        std::fs::write(&victim, "untouched").unwrap();
        std::fs::remove_file(&file).unwrap();
        std::os::unix::fs::symlink(&victim, &file).unwrap();
        let again = s.at("textDocument/definition", "Main", 8, 9, json!({}));
        assert_eq!(again, d);
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "untouched");
        assert!(std::fs::symlink_metadata(&file).unwrap().is_file(), "the link was replaced");
    }
    s.stop();
    let _ = std::fs::remove_dir_all(&cache);
}

#[test]
fn it_says_what_is_wrong_where_it_is() {
    let mut s = Server::start("diagnostics");
    // nothing wrong
    assert_eq!(s.diagnostics("Main", |_| true), Vec::<Value>::new());
    // a mistake in one module is said there, and not in the other
    s.edit("Geometry", &GEOMETRY.replace("s * s", "s * nope"));
    let g = s.diagnostics("Geometry", |d| !d.is_empty());
    assert_eq!(g.len(), 1, "{g:?}");
    assert_eq!(g[0]["message"], "name not in scope: nope");
    assert_eq!(g[0]["range"], range(3, 13, 17));
    assert!(s.kept.iter().all(|m| m["params"]["uri"] != s.uri("Main") || m["params"]["diagnostics"] == json!([])));
    // and cleared once it is put right
    s.edit("Geometry", GEOMETRY);
    assert_eq!(s.diagnostics("Geometry", <[Value]>::is_empty), Vec::<Value>::new());
    s.stop();
}

/// A module that embeds what is not a file of its package -- the server's
/// own input among them -- is told so, and the server goes on answering.
#[test]
fn embedding_what_is_not_the_packages_is_said_and_answered() {
    let mut s = Server::start("embed");
    for path in ["/dev/stdin", "/dev/zero", "../../../../../../../../../../../etc/hostname"] {
        s.edit("Geometry", &format!("{GEOMETRY}\nnote : String\nnote = includeStr \"{path}\"\n"));
        let g = s.diagnostics("Geometry", |d| !d.is_empty());
        assert!(g.iter().any(|d| d["message"].as_str().is_some_and(|m| m.starts_with("cannot embed"))), "{path}: {g:?}");
        let h = s.at("textDocument/hover", "Main", 15, 22, json!({}));
        assert!(h["contents"]["value"].as_str().is_some_and(|v| v.contains("area : Int -> Int")), "{path}: {h}");
    }
    s.stop();
}

/// A git repository around the package is not the package's: what it holds
/// outside the package is not embedded, and the server says so (ED-04).
#[test]
fn a_repository_around_the_package_is_not_embedded_from() {
    let outer = scratch("embed-repository");
    std::fs::create_dir_all(outer.join(".git")).unwrap();
    std::fs::write(outer.join("victim.txt"), "not the package's").unwrap();
    let pkg = outer.join("Pkg");
    std::fs::create_dir_all(pkg.join("src")).unwrap();
    std::fs::write(pkg.join("note.txt"), "the package's").unwrap();
    let mut s = Server::start_in(pkg, &[], &[], true);
    s.edit("Geometry", &format!("{GEOMETRY}\nnote : String\nnote = includeStr \"../../victim.txt\"\n"));
    let g = s.diagnostics("Geometry", |d| !d.is_empty());
    assert!(g.iter().any(|d| d["message"].as_str().is_some_and(|m| m.starts_with("cannot embed") && m.contains("is outside"))), "{g:?}");
    s.edit("Geometry", &format!("{GEOMETRY}\nnote : String\nnote = includeStr \"../note.txt\"\n"));
    assert_eq!(s.diagnostics("Geometry", <[Value]>::is_empty), Vec::<Value>::new());
    s.stop();
    let _ = std::fs::remove_dir_all(&outer);
}

#[test]
fn it_completes_what_is_in_scope() {
    let mut s = Server::start("completion");
    let labels = |v: &Value| -> Vec<String> {
        let mut items = v["items"].as_array().unwrap().clone();
        items.sort_by_key(|i| i["sortText"].as_str().unwrap_or("").to_string());
        items.iter().map(|i| i["label"].as_str().unwrap().to_string()).collect()
    };
    // the definition's locals first, then the file's own, then the rest
    let text = MAIN.replace("let total = area 2 in ()", "let total = area 2 in to");
    s.edit("Main", &text);
    let c = s.at("textDocument/completion", "Main", 15, 24, json!({}));
    let l = labels(&c);
    assert_eq!(&l[..2], ["total", "u"], "{l:?}");
    assert!(l.contains(&"double".to_string()) && l.contains(&"area".to_string()) && l.contains(&"Just".to_string()), "{l:?}");
    // what a module gives, after its alias
    let text = MAIN.replace("L.map double", "L.");
    s.edit("Main", &text);
    let c = s.at("textDocument/completion", "Main", 8, 8, json!({}));
    let l = labels(&c);
    assert!(l.contains(&"map".to_string()) && l.contains(&"foldl".to_string()), "{l:?}");
    // a definition half written, which does not parse
    let text = format!("{MAIN}\nextra : Int -> Int\nextra count = count + \n");
    s.edit("Main", &text);
    let c = s.at("textDocument/completion", "Main", 18, 22, json!({}));
    let l = labels(&c);
    assert!(l[..2].contains(&"count".to_string()) && l.contains(&"double".to_string()), "{l:?}");
    // and what it says of the rest still holds
    let h = s.at("textDocument/hover", "Main", 5, 1, json!({}));
    assert!(h["contents"]["value"].as_str().unwrap().contains("double : "), "{h}");
    s.stop();
}

#[test]
fn it_sets_out_and_outlines_a_file() {
    let mut s = Server::start("outline");
    let main = s.uri("Main");
    let symbols = s.ask("textDocument/documentSymbol", json!({ "textDocument": { "uri": main } }));
    let names: Vec<&str> = symbols.as_array().unwrap().iter().map(|x| x["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["double", "all", "squares", "main"]);
    assert_eq!(symbols[0]["selectionRange"], range(4, 0, 6));
    // each the whole of its declaration, from its attributes to the end of its
    // last equation: an editor finds what the cursor is in by it
    let lines = |x: &Value| (x["range"]["start"]["line"].as_u64().unwrap(), x["range"]["end"]["line"].as_u64().unwrap());
    assert_eq!(symbols.as_array().unwrap().iter().map(lines).collect::<Vec<_>>(), [(4, 5), (7, 8), (10, 12), (14, 15)]);

    // a Test lens on the test, before its Debug lens; a Debug lens on each
    // function
    let lenses = s.ask("textDocument/codeLens", json!({ "textDocument": { "uri": main } }));
    let shown: Vec<(u64, &str)> = lenses
        .as_array()
        .unwrap()
        .iter()
        .map(|l| (l["range"]["start"]["line"].as_u64().unwrap(), l["command"]["command"].as_str().unwrap()))
        .collect();
    assert_eq!(
        shown,
        [(4, "idyll.debugFunction"), (11, "idyll.testFunction"), (11, "idyll.debugFunction"), (14, "idyll.debugFunction")]
    );
    assert_eq!(lenses[1]["command"]["arguments"][0]["test"], "squares");
    assert_eq!(
        lenses[0]["command"]["arguments"][0],
        json!({ "uri": main, "name": "double", "params": ["n"], "signature": "(_ : [1] Int) -> Int", "line": 4 })
    );

    let hints = s.ask(
        "textDocument/inlayHint",
        json!({ "textDocument": { "uri": main }, "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 99, "character": 0 } } }),
    );
    // (each a label of parts, a type declared somewhere a part of its own)
    let labels: Vec<(u64, String)> = hints
        .as_array()
        .unwrap()
        .iter()
        .map(|h| {
            let text: String = h["label"].as_array().unwrap().iter().map(|p| p["value"].as_str().unwrap()).collect();
            (h["position"]["line"].as_u64().unwrap(), text)
        })
        .collect();
    let labels: Vec<(u64, &str)> = labels.iter().map(|(l, t)| (*l, t.as_str())).collect();
    assert_eq!(labels, [(5, ": Int"), (12, ": ()"), (12, ": Bool"), (15, ": ()"), (15, ": Int")]);

    let tokens = s.ask("textDocument/semanticTokens/full", json!({ "textDocument": { "uri": main } }));
    let data = tokens["data"].as_array().unwrap();
    assert_eq!(data.len() % 5, 0);
    // the first, `use`, a keyword
    assert_eq!(&data[..5], &[json!(0), json!(0), json!(3), json!(10), json!(0)]);

    s.edit("Main", &MAIN.replace("double n = n * 2", "double n   =   n * 2"));
    let edits = s.ask(
        "textDocument/formatting",
        json!({ "textDocument": { "uri": main }, "options": { "tabSize": 2, "insertSpaces": true } }),
    );
    // only the line that changes
    assert_eq!(edits, json!([{ "range": { "start": { "line": 5, "character": 0 }, "end": { "line": 6, "character": 0 } }, "newText": "double n = n * 2\n" }]));
    s.stop();
}

/// A type alias is in the outline, as `idyll names` has it: a value, its
/// signature and its equation one symbol.
#[test]
fn the_outline_has_a_type_alias() {
    let mut s = Server::start("outline-alias");
    let main = s.uri("Main");
    s.edit("Main", "Player : Type\nPlayer = (String, Int)\n\nscore : Player -> Int\nscore p = 0\n");
    let symbols = s.ask("textDocument/documentSymbol", json!({ "textDocument": { "uri": main } }));
    let names: Vec<&str> = symbols.as_array().unwrap().iter().map(|x| x["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Player", "score"]);
    assert_eq!(symbols[0]["selectionRange"], range(0, 0, 6));
    assert_eq!(symbols[0]["range"]["end"]["line"], 1);
    s.stop();
}

/// A message that is not JSON, or too long to be one an editor sends, is
/// passed over, and the next answered.
#[test]
fn a_message_that_is_not_one_is_passed_over() {
    let mut s = Server::start("not-a-message");
    write!(s.stdin, "Content-Length: 5\r\n\r\nhello").unwrap();
    let long = (64 << 20) + 1;
    write!(s.stdin, "Content-Length: {long}\r\n\r\n").unwrap();
    s.stdin.write_all(&vec![b' '; long]).unwrap();
    let hover = s.at("textDocument/hover", "Main", 5, 1, json!({}));
    assert!(hover["contents"].is_object(), "{hover}");
    s.stop();
}

/// A long file's semantic tokens are found in time about linear in it: each
/// name looked up among those resolved in order, not by trying them all
/// (8,000 definitions took 15 s, and the server answered nothing else).
#[test]
fn semantic_tokens_of_a_long_file_take_little_time() {
    let mut s = Server::start("semantic-long");
    let mut text = MAIN.to_string();
    for i in 0..8_000 {
        text.push_str(&format!("\nf{i} : Int -> Int\nf{i} x = double x + {i}\n"));
    }
    s.edit("Main", &text);
    let main = s.uri("Main");
    // (analysed first, which is not what is timed)
    s.at("textDocument/hover", "Main", 5, 1, json!({}));
    let started = std::time::Instant::now();
    let tokens = s.ask("textDocument/semanticTokens/full", json!({ "textDocument": { "uri": main } }));
    let took = started.elapsed();
    let data = tokens["data"].as_array().unwrap();
    // each definition's name twice, its type, `x` twice, `double` and its number
    assert!(data.len() / 5 > 8_000 * 6, "{}", data.len() / 5);
    assert!(took < Duration::from_secs(10), "took {took:?}");
    s.stop();
}

/// After `x |>`, the offers are ranked by how they take `x`: what takes its
/// own type alone or last first, then what takes it first of several, then
/// what takes any type; the module of `x`'s type is offered under the
/// file's alias for it (`V.map` after a `Vector`), filtered by its last
/// segment; implicit and `auto` binders, grades and effects don't hide a
/// function that fits; and after `x |> V.`, `V`'s functions are ranked the
/// same way.
#[test]
fn it_completes_after_a_pipe_by_the_values_type() {
    let mut s = Server::start("completion-pipe-types");
    let items = |v: &Value| -> Vec<Value> {
        let mut items = v["items"].as_array().unwrap().clone();
        items.sort_by_key(|i| i["sortText"].as_str().unwrap_or("").to_string());
        items
    };
    let labels = |v: &Value| -> Vec<String> { items(v).iter().map(|i| i["label"].as_str().unwrap().to_string()).collect() };
    let at = |l: &[String], x: &str| l.iter().position(|y| y == x).unwrap_or_else(|| panic!("{x} not in {l:?}"));
    let head = "\
use Std.Collections.Vector (Vector)
use Std.Collections.Vector as V
use Std.Collections.List (map, foldl)

vs : Vector Int
vs = V.fromList #[1, 2]

xs : List Int
xs = #[1, 2]

shown : {a : Type} -> {auto d : Display a} -> (x : a) -> String
shown x = show x

loud : (s : String) -> () ! Console
loud s = putStrLn s

firstOf : (xs : List Int) -> (n : Int) -> Int
firstOf xs n = n

";
    let line = head.lines().count() as u32;
    // a Vector: its module's functions, under the file's alias, before what
    // takes any type
    s.edit("Main", &format!("{head}demo = vs |> "));
    let c = s.at("textDocument/completion", "Main", line, 13, json!({}));
    assert_eq!(c["isIncomplete"], true);
    let l = labels(&c);
    assert!(at(&l, "V.length") < at(&l, "shown") && at(&l, "V.map") < at(&l, "shown"), "{l:?}");
    // (a function of a List is not offered for a Vector, nor one that takes
    // a Vector nowhere)
    assert!(!l.contains(&"V.fromList".to_string()) && !l.contains(&"foldl".to_string()) && !l.contains(&"loud".to_string()), "{l:?}");
    // (nor what the module keeps to itself, which is not `@pub`)
    assert!(!l.contains(&"V.nodeUpdate".to_string()), "{l:?}");
    let vmap = items(&c).into_iter().find(|i| i["label"] == "V.map").unwrap();
    assert_eq!(vmap["filterText"], "map");
    assert_eq!(vmap["textEdit"]["newText"], "V.map");
    // a List: what takes it last (`map f`), or alone, before what takes it
    // first of several (`firstOf`, still to be given `n`), before `shown`,
    // which takes any type and asks for `Display` by an `auto` binder
    s.edit("Main", &format!("{head}demo = xs |> "));
    let l = labels(&s.at("textDocument/completion", "Main", line, 13, json!({})));
    assert!(at(&l, "map") < at(&l, "firstOf") && at(&l, "foldl") < at(&l, "firstOf") && at(&l, "firstOf") < at(&l, "shown"), "{l:?}");
    // a String: an effectful step fits as a pure one does
    s.edit("Main", &format!("{head}demo = \"hi\" |> "));
    let l = labels(&s.at("textDocument/completion", "Main", line, 15, json!({})));
    assert!(at(&l, "loud") < at(&l, "shown"), "{l:?}");
    // after `vs |> V.`: what of `V` takes a Vector, by its last segment
    s.edit("Main", &format!("{head}demo = vs |> V."));
    let c = s.at("textDocument/completion", "Main", line, 15, json!({}));
    assert_eq!(c["isIncomplete"], true);
    let l = labels(&c);
    assert!(l.contains(&"map".to_string()) && l.contains(&"length".to_string()) && !l.contains(&"fromList".to_string()), "{l:?}");
    assert!(!l.contains(&"nodeUpdate".to_string()), "{l:?}");
    let map = items(&c).into_iter().find(|i| i["label"] == "map").unwrap();
    assert_eq!(map["textEdit"]["range"], range(line, 15, 15));
    s.stop();
}

/// `Std.Macro` gives a trait and a derive of one name, `Reflect`.
#[test]
fn a_derive_is_completed_and_gone_to() {
    let mut s = Server::start("derives");
    let labels = |v: &Value| -> Vec<String> { v["items"].as_array().unwrap().iter().map(|i| i["label"].as_str().unwrap().to_string()).collect() };
    let text = "use Std.Macro (Reflect)\nuse Std.Macro as M\n\n@derive(Reflect)\ndata Shape = Dot | Circle Int\n";
    s.edit("Main", text);
    // to the attribute that names the derive
    let to = s.at("textDocument/definition", "Main", 3, 10, json!({}));
    assert_eq!(to.as_array().unwrap().len(), 1, "{to}");
    assert!(to[0]["uri"].as_str().unwrap().ends_with("/Macro.idl"), "{to}");
    let line = |at: &Value| -> String {
        let file = at["uri"].as_str().unwrap().strip_prefix("file://").unwrap().to_string();
        std::fs::read_to_string(file).unwrap().lines().nth(at["range"]["start"]["line"].as_u64().unwrap() as usize).unwrap().to_string()
    };
    assert_eq!(line(&to[0]), "@derive_macro(Reflect)");
    // from the `use`, to both that it brings
    let both = s.at("textDocument/definition", "Main", 0, 16, json!({}));
    let mut lines: Vec<String> = both.as_array().unwrap().iter().map(line).collect();
    lines.sort();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0] == "@derive_macro(Reflect)" && lines[1].starts_with("trait Reflect"), "{lines:?}");
    let hover = s.at("textDocument/hover", "Main", 3, 10, json!({}));
    let said = hover["contents"]["value"].as_str().unwrap().to_string();
    assert!(said.contains("*derive* in `Std.Macro`") && said.contains("a type's values as data a macro can leave behind"), "{said}");
    // inside a `@derive`: the compiler's own, and those in scope
    s.edit("Main", "use Std.Macro (Reflect)\nuse Std.Macro as M\n\n@derive(PartialEq, Re)\ndata Shape = Dot\n");
    assert_eq!(labels(&s.at("textDocument/completion", "Main", 3, 21, json!({}))), ["Debug", "Display", "PartialEq", "PartialOrd", "Reflect"]);
    s.edit("Main", "use Std.Macro as M\n\n@derive(M.R)\ndata Shape = Dot\n");
    assert_eq!(labels(&s.at("textDocument/completion", "Main", 2, 11, json!({}))), ["Reflect"]);
    // and nowhere else
    s.edit("Main", "use Std.Macro as M\n\nx : Int\nx = Ref\n");
    assert!(!labels(&s.at("textDocument/completion", "Main", 3, 7, json!({}))).contains(&"Reflect".to_string()));
}

/// A derive a package gives at its root, written in a module of its own.
#[test]
fn a_derive_given_on_is_completed_where_it_is_given() {
    let kit = [
        ("../Idyll.toml", format!("{MANIFEST}\n[dependencies]\nKit = {{ path = \"Kit\" }}\n")),
        ("../Kit/Idyll.toml", "[package]\nname = \"Kit\"\nversion = \"0.1.0\"\n".to_string()),
        ("../Kit/src/Lib.idl", "@pub\nuse Kit.Derive (Count)\n".to_string()),
        ("../Kit/src/Derive.idl", "use Std.Elab (Data, Decl, Elab)\n\n@pub\n@derive_macro(Count)\ncount : Data -> List Decl ! Elab\ncount d = Nil\n".to_string()),
    ];
    let files: Vec<(&str, &str)> = kit.iter().map(|(name, text)| (*name, text.as_str())).collect();
    let mut s = Server::start_files("derives-given-on", &[], &files);
    let labels = |v: &Value| -> Vec<String> { v["items"].as_array().unwrap().iter().map(|i| i["label"].as_str().unwrap().to_string()).collect() };
    s.edit("Main", "use Kit\n\n@derive()\ndata Shape = Dot\n");
    assert!(labels(&s.at("textDocument/completion", "Main", 2, 8, json!({}))).contains(&"Count".to_string()));
    s.edit("Main", "use Kit as K\n\n@derive(K.C)\ndata Shape = Dot\n");
    assert_eq!(labels(&s.at("textDocument/completion", "Main", 2, 11, json!({}))), ["Count"]);
    s.edit("Main", "use Kit (C)\n\nx = 1\n");
    assert_eq!(labels(&s.at("textDocument/completion", "Main", 0, 10, json!({}))), ["Count"]);
}

#[test]
fn it_completes_after_a_pipe_a_use_and_a_type() {
    let mut s = Server::start("completion-kinds");
    let labels = |v: &Value| -> Vec<String> {
        let mut items = v["items"].as_array().unwrap().clone();
        items.sort_by_key(|i| i["sortText"].as_str().unwrap_or("").to_string());
        items.iter().map(|i| i["label"].as_str().unwrap().to_string()).collect()
    };
    let at = |l: &[String], x: &str| l.iter().position(|y| y == x).unwrap_or_else(|| panic!("{x} not in {l:?}"));
    let head = "use Std.Collections.List (foldl, map)\nuse Geometry (area)\n\ndata Shape = Circle Int | Square Int\n\nxs : List Int\nxs = #[1, 2]\n\n";
    // after a pipe, what the value can be piped into: taking it first
    // (`area` takes an Int, not a list), then taking it last
    s.edit("Main", &format!("{head}demo = xs |> fo"));
    let c = s.at("textDocument/completion", "Main", 8, 15, json!({}));
    assert_eq!(c["isIncomplete"], true);
    let l = labels(&c);
    assert!(l.contains(&"foldl".to_string()) && !l.contains(&"area".to_string()) && !l.iter().any(|x| x.starts_with('(')), "{l:?}");
    let foldl = c["items"].as_array().unwrap().iter().find(|i| i["label"] == "foldl").unwrap().clone();
    // it replaces what is written of the name, and nothing else
    assert_eq!(foldl["textEdit"]["range"], range(8, 13, 15));
    assert_eq!(foldl["filterText"], "foldl");
    // what is in scope before what the list's module gives under its whole
    // path, which the file has no shorter name for
    s.edit("Main", &format!("{head}demo = xs |> "));
    let l = labels(&s.at("textDocument/completion", "Main", 8, 13, json!({})));
    let whole = l.iter().position(|x| x.starts_with("Std.Collections.List.")).unwrap_or_else(|| panic!("the module's others: {l:?}"));
    assert!(at(&l, "map") < whole && at(&l, "foldl") < whole, "{l:?}");
    // and `area` after an Int
    s.edit("Main", &format!("{head}demo = 3 |> "));
    let l = labels(&s.at("textDocument/completion", "Main", 8, 12, json!({})));
    assert!(l[..3].contains(&"area".to_string()) && l[..3].contains(&"Circle".to_string()), "{l:?}");
    // a type's constructors
    s.edit("Main", &format!("{head}demo = Shape.Ci"));
    let l = labels(&s.at("textDocument/completion", "Main", 8, 15, json!({})));
    assert_eq!(l, ["Circle", "Square"]);
    // the modules under a `use`'s path, and what one gives in its `( )`
    s.edit("Main", "use Std.\n");
    let l = labels(&s.at("textDocument/completion", "Main", 0, 8, json!({})));
    assert!(l.contains(&"Collections".to_string()) && l.contains(&"Maybe".to_string()), "{l:?}");
    s.edit("Main", "use Std.Maybe (wi\n");
    let l = labels(&s.at("textDocument/completion", "Main", 0, 17, json!({})));
    assert!(l.contains(&"withDefault".to_string()), "{l:?}");
    // a space asks for nothing but after a pipe
    s.edit("Main", MAIN);
    let c = s.at("textDocument/completion", "Main", 5, 11, json!({ "context": { "triggerKind": 2, "triggerCharacter": " " } }));
    assert_eq!(c["items"], json!([]));
    s.stop();
}

#[test]
fn it_finds_any_declaration_by_name_or_type() {
    let mut s = Server::start("symbols");
    let found = |s: &mut Server, query: &str| -> Vec<(String, String, String)> {
        let r = s.ask("workspace/symbol", json!({ "query": query }));
        r.as_array()
            .unwrap()
            .iter()
            .map(|x| {
                let uri = x["location"]["uri"].as_str().unwrap();
                (x["name"].as_str().unwrap().to_string(), x["containerName"].as_str().unwrap().to_string(), uri.rsplit('/').next().unwrap().to_string())
            })
            .collect()
    };
    let f = found(&mut s, "double");
    assert_eq!(f[0], ("double".to_string(), String::new(), "Main.idl".to_string()), "{f:?}");
    let f = found(&mut s, "foldl");
    assert!(f.contains(&("foldl".to_string(), "Std.Collections.List".to_string(), "List.idl".to_string())), "{f:?}");
    // by type: a Std function from Int to String
    let f = found(&mut s, "Int -> String");
    assert!(f.iter().any(|(n, _, _)| n == "showInt" || n == "fromInt" || n == "show"), "{f:?}");
    // and the place is the name itself
    let r = s.ask("workspace/symbol", json!({ "query": "area" }));
    let area = r.as_array().unwrap().iter().find(|x| x["name"] == "area").unwrap();
    assert_eq!(area["location"]["range"], range(2, 0, 4));
    s.stop();
}

#[test]
fn it_shows_a_module_in_each_ir_in_its_package() {
    let mut s = Server::start("ir");
    let ir = |s: &mut Server, which: &str| -> String {
        let a = s.at("idyll/ir", "Main", 5, 11, json!({ "ir": which }));
        a["text"].as_str().unwrap().to_string()
    };
    // `double`, in a module that uses another of its package
    let hir = ir(&mut s, "hir");
    assert!(hir.contains("name: double#") && !hir.contains("name: all#"), "{hir}");
    let core = ir(&mut s, "core");
    assert!(core.starts_with("double : "), "{core}");
    let cut = ir(&mut s, "cut");
    assert!(cut.starts_with("def ") && cut.contains("/double "), "{cut}");
    // and the name at the cursor, marked in it
    let a = s.at("idyll/ir", "Main", 5, 11, json!({ "ir": "cut" }));
    assert!(!a["focus"].as_array().unwrap().is_empty(), "{a}");
    s.stop();
}

#[test]
fn it_says_a_test_of_the_wrong_type_is_one() {
    let mut s = Server::start("tests");
    s.edit("Main", &MAIN.replace("squares : () -> ()\nsquares u = let fits = area 3 == 9 in ()", "squares : Bool\nsquares = area 3 == 9"));
    let d = s.diagnostics("Main", |d| !d.is_empty());
    assert_eq!(d.len(), 1, "{d:?}");
    assert!(d[0]["message"].as_str().unwrap().starts_with("a test has the wrong type: squares is Bool"), "{d:?}");
    assert_eq!(d[0]["range"], range(12, 0, 7));
    s.stop();
}

#[test]
fn it_answers_as_the_protocol_asks() {
    let mut s = Server::start("protocol");
    // over a space or a comment, no hover
    assert_eq!(s.at("textDocument/hover", "Main", 2, 0, json!({})), Value::Null);
    assert_eq!(s.at("textDocument/hover", "Main", 3, 4, json!({})), Value::Null);
    // what it does not serve is the protocol's MethodNotFound
    let id = 9999;
    s.send(json!({ "jsonrpc": "2.0", "id": id, "method": "textDocument/nope", "params": {} }));
    let answer = loop {
        let m = s.from.recv_timeout(Duration::from_secs(60)).unwrap();
        if m["id"] == id {
            break m;
        }
    };
    assert_eq!(answer["error"]["code"], -32601);
    // a type in a hint is a link to it
    s.edit("Main", &format!("{MAIN}\nmore : List Int -> Int\nmore xs = let m = L.map double xs in 0\n"));
    let hints = s.ask(
        "textDocument/inlayHint",
        json!({ "textDocument": { "uri": s.uri("Main") }, "range": { "start": { "line": 17, "character": 0 }, "end": { "line": 19, "character": 0 } } }),
    );
    let m = hints.as_array().unwrap().iter().find(|h| h["position"]["character"] == 15).unwrap().clone();
    assert_eq!(m["label"][1]["value"], "List", "{m}");
    assert!(m["label"][1]["location"]["uri"].as_str().unwrap().ends_with("Collections/List.idl"), "{m}");
    s.stop();
}

#[test]
fn a_request_before_initialized_is_answered() {
    let dir = scratch("early");
    std::fs::write(dir.join("Idyll.toml"), MANIFEST).unwrap();
    std::fs::write(dir.join("src/Main.idl"), MAIN).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_idyll"))
        .args(["lsp"])
        .env("IDYLL_HOME", dir.join("home"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let send = |stdin: &mut ChildStdin, m: Value| {
        let body = m.to_string();
        write!(stdin, "Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
    };
    send(&mut stdin, json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "capabilities": {} } }));
    // VS Code's own chatter, and a request, before `initialized`
    send(&mut stdin, json!({ "jsonrpc": "2.0", "method": "$/setTrace", "params": { "value": "off" } }));
    send(&mut stdin, json!({ "jsonrpc": "2.0", "id": 2, "method": "workspace/symbol", "params": { "query": "zzzzzz" } }));
    send(&mut stdin, json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} }));
    send(&mut stdin, json!({ "jsonrpc": "2.0", "id": 3, "method": "shutdown" }));
    send(&mut stdin, json!({ "jsonrpc": "2.0", "method": "exit" }));
    drop(stdin);
    let mut out = String::new();
    child.stdout.take().unwrap().read_to_string(&mut out).unwrap();
    assert!(child.wait().unwrap().success());
    assert!(out.contains(r#""id":2,"result":[]"#) || out.contains(r#""id":2"#) && !out.contains("-32002"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn it_colours_the_words_that_are_keywords_only_where_they_stand() {
    let mut s = Server::start("contextual-keywords");
    let text = "\
use Std.Collections.List as L

biggest : {a : Type} -> {auto o : Ord a} -> a -> a -> a
biggest x y = x

both : Bool -> Bool -> Bool
both p q = p and q

effect Log where
  log : String -> ()

quiet : {a : Type} -> (() -> a ! {Log}) -> a
quiet body =
  handle body () with
    return x -> x
    log m k -> k ()
";
    s.edit("Main", text);
    let main = s.uri("Main");
    let tokens = s.ask("textDocument/semanticTokens/full", json!({ "textDocument": { "uri": main } }));
    let data: Vec<u64> = tokens["data"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
    // each token's text and type, its place undone from the one before
    let lines: Vec<&str> = text.lines().collect();
    let (mut line, mut col) = (0usize, 0usize);
    let mut seen = Vec::new();
    for t in data.chunks(5) {
        line += t[0] as usize;
        col = if t[0] == 0 { col + t[1] as usize } else { t[1] as usize };
        seen.push((lines[line][col..col + t[2] as usize].to_string(), t[3]));
    }
    let keyword = 10;
    for word in ["use", "as", "auto", "and", "handle", "with", "return"] {
        assert!(seen.contains(&(word.to_string(), keyword)), "`{word}` is a keyword: {seen:?}");
    }
    s.stop();
}

#[test]
fn it_says_what_idyll_lint_finds_and_answers_for_code_actions() {
    let mut s = Server::start("lint");
    s.edit("Main", &MAIN.replace("-- Twice a number.\n", "-- Twice a number.\n@allow(\"gaurds\")\n"));
    let found = s.diagnostics("Main", |d| !d.is_empty());
    assert_eq!(found.len(), 1, "{found:?}");
    let d = &found[0];
    assert_eq!(d["source"], "idyll lint");
    assert_eq!(d["code"], "unknown-lint");
    assert_eq!(d["severity"], 2);
    assert_eq!(d["range"], range(4, 7, 15));
    assert!(d["message"].as_str().unwrap().starts_with("no lint is called `gaurds`"), "{d}");
    // nothing to fix, and an answer that says so
    let main = s.uri("Main");
    let actions = s.ask(
        "textDocument/codeAction",
        json!({ "textDocument": { "uri": main }, "range": range(4, 0, 16), "context": { "diagnostics": found } }),
    );
    assert_eq!(actions, json!([]));
    // and once the name is right, nothing to say
    s.edit("Main", &MAIN.replace("-- Twice a number.\n", "-- Twice a number.\n@allow(\"guards\")\n"));
    assert_eq!(s.diagnostics("Main", <[Value]>::is_empty), Vec::<Value>::new());
    s.stop();
}

#[test]
fn a_lint_with_a_fix_is_a_quick_fix() {
    let mut s = Server::start("quickfix");
    let text = format!("{MAIN}\nclamp : Int -> Int\nclamp n = if n < 0 then 0 else if n > 9 then 9 else n\n");
    s.edit("Main", &text);
    let found = s.diagnostics("Main", |d| !d.is_empty());
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0]["code"], "guards");
    assert_eq!(found[0]["codeDescription"]["href"], "https://github.com/idyll-org/Idyll/blob/master/docs/STYLE.md#guards-over-if-and-case");
    let main = s.uri("Main");
    let actions = s.ask("textDocument/codeAction", json!({ "textDocument": { "uri": main }, "range": range(18, 10, 12), "context": { "diagnostics": found } }));
    let actions = actions.as_array().unwrap();
    assert_eq!(actions.len(), 2, "{actions:?}");
    assert_eq!(actions[0]["kind"], "quickfix");
    assert_eq!(actions[0]["isPreferred"], true);
    let edit = &actions[0]["edit"]["changes"][&main][0];
    assert_eq!(edit["newText"], "\n  | n < 0 = 0\n  | n > 9 = 9\n  | otherwise = n");
    assert_eq!(actions[1]["kind"], "source.fixAll.idyll");
    // asked only for what fixes the whole file
    let all = s.ask("textDocument/codeAction", json!({ "textDocument": { "uri": main }, "range": range(0, 0, 0), "context": { "diagnostics": [], "only": ["source.fixAll"] } }));
    assert_eq!(all.as_array().unwrap().len(), 1, "{all}");
    assert!(all[0]["edit"]["changes"][&main][0]["newText"].as_str().unwrap().contains("  | otherwise = n\n"), "{all}");
    s.stop();
}

#[test]
fn a_lint_that_asks_for_types_has_the_checkers() {
    let mut s = Server::start("typed-lint");
    let text = format!("{MAIN}\nnear : Int -> Int -> Bool\nnear a b = a < b + 1\n\nnearly : Float -> Float -> Bool\nnearly a b = a < b + 1.0\n");
    s.edit("Main", &text);
    let found = s.diagnostics("Main", |d| !d.is_empty());
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0]["code"], "compare-plus-one");
    assert_eq!(found[0]["range"], range(18, 11, 20));
    let main = s.uri("Main");
    let actions = s.ask("textDocument/codeAction", json!({ "textDocument": { "uri": main }, "range": range(18, 11, 12), "context": { "diagnostics": found } }));
    assert_eq!(actions[0]["title"], "Write `a <= b` (unsafe: check what it does)", "{actions}");
    assert_eq!(actions[0]["isPreferred"], false);
    s.stop();
}

#[test]
fn a_grade_that_says_nothing_is_a_lint() {
    let mut s = Server::start("default-grade-lint");
    // (`x` is used twice, and has `[]` anyway; `y` once, and needs it)
    let text = format!("{MAIN}\ngraded : (x : [] Int) -> (y : [] Int) -> Int\ngraded x y = x + x + y\n");
    s.edit("Main", &text);
    let found: Vec<Value> = s.diagnostics("Main", |d| !d.is_empty()).into_iter().filter(|d| d["code"] == "default-grade").collect();
    assert_eq!(found.len(), 1, "{found:?}");
    let line = MAIN.matches('\n').count() as u32 + 1;
    assert_eq!(found[0]["range"], range(line, 14, 16));
    s.stop();
}

/// Files that nest as deep as the command reads them are read by the server
/// too, and are not the end of it: the threads that read a package's modules
/// had Rust's default stack of 2 MB, which a file of 8 KB, nested 4,000 deep,
/// overflowed (FZ2-01). One deeper than the compiler goes is said to be.
#[test]
fn a_deeply_nested_file_does_not_end_the_server() {
    let nested = |n: usize| format!("x : Int\nx = {}1{}\n", "(".repeat(n), ")".repeat(n));
    let mut s = Server::start_plain("deep", &[("Deep.idl", &nested(4_000)), ("TooDeep.idl", &nested(300_000))]);
    for file in ["Deep", "TooDeep"] {
        let uri = s.uri(file);
        let symbols = s.ask("textDocument/documentSymbol", json!({ "textDocument": { "uri": uri } }));
        assert!(symbols.as_array().is_some_and(|s| s.iter().any(|s| s["name"] == "x")), "{file}: {symbols}");
    }
    let said = s.diagnostics("TooDeep", |d| !d.is_empty());
    assert!(said.iter().any(|d| d["message"].as_str().is_some_and(|m| m.contains("nests more than 24000 deep"))), "{said:?}");
    s.stop();
}

/// What the editor sent after a request it is not worth answering: a
/// cancel, or a change to the file the request is about. Typed a key at a
/// time, a file is analysed once for the last key, not once for each.
#[test]
fn a_request_overtaken_is_not_analysed_for() {
    let mut s = Server::start("overtaken");
    let main = s.uri("Main");
    let answer = |s: &mut Server, id: u64| loop {
        let m = s.from.recv_timeout(Duration::from_secs(120)).expect("an answer");
        if m["id"] == id {
            break m;
        }
    };
    // typing: each key a change and a request for the highlighting, the
    // one before it cancelled
    let typed = "\nfoo = True";
    for (k, version) in (1..=typed.len()).zip(2..) {
        s.tell("textDocument/didChange", json!({ "textDocument": { "uri": main, "version": version }, "contentChanges": [{ "text": format!("{MAIN}{}", &typed[..k]) }] }));
        let id = 1000 + k as u64;
        s.send(json!({ "jsonrpc": "2.0", "id": id, "method": "textDocument/semanticTokens/full", "params": { "textDocument": { "uri": main } } }));
        if k == typed.len() {
            break;
        }
        // the next key comes before it is answered: it is not answered
        // with tokens of a text gone
        if k % 2 == 0 {
            s.tell("$/cancelRequest", json!({ "id": id }));
        }
    }
    for k in 1..typed.len() {
        let m = answer(&mut s, 1000 + k as u64);
        let code = &m["error"]["code"];
        // RequestCancelled, or ContentModified
        assert!(*code == -32800 || *code == -32801, "key {k}: {m}");
    }
    // the last is answered, of the text as it is now
    let last = answer(&mut s, 1000 + typed.len() as u64);
    assert!(last["result"]["data"].as_array().is_some_and(|d| !d.is_empty()), "{last}");
    let line = format!("{MAIN}{typed}").lines().count() as u32 - 1;
    let h = s.at("textDocument/hover", "Main", line, 1, json!({}));
    assert!(h["contents"]["value"].as_str().is_some_and(|v| v.contains("foo : Bool")), "{h}");
    s.stop();
}

const NOTES: &str = "\
# Notes

Prose that names `area`, and a use Geometry line, which are not code.

```idyll
use Geometry (area)

-- The area, twice.
twiceArea : Int -> Int
twiceArea s = area s * 2
```

A sketch:

```idyll skip
nope =
```
";

/// A literate module is answered about as a `.idl` one is, at its own lines
/// and columns, and its prose is no Idyll: not coloured, not outlined, not
/// set out.
#[test]
fn it_answers_about_a_literate_module_where_its_code_is() {
    let mut s = Server::start_files("literate", &[], &[("Notes.lidl", NOTES)]);
    let notes = s.uri("Notes.lidl");
    assert_eq!(s.diagnostics("Notes.lidl", |_| true), Vec::<Value>::new());

    // hover, in a cell
    let h = s.at("textDocument/hover", "Notes.lidl", 9, 15, json!({}));
    let shown = h["contents"]["value"].as_str().unwrap();
    assert!(shown.contains("area : Int -> Int"), "{shown}");
    assert_eq!(h["range"], range(9, 14, 18));
    // and nothing in the prose that names it
    let h = s.at("textDocument/hover", "Notes.lidl", 2, 20, json!({}));
    assert_eq!(h, Value::Null, "{h}");

    // the outline is of the code
    let symbols = s.ask("textDocument/documentSymbol", json!({ "textDocument": { "uri": notes } }));
    let names: Vec<&str> = symbols.as_array().unwrap().iter().map(|x| x["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["twiceArea"]);

    // every coloured token is in a cell: the code, lines 5 to 9, or the
    // sketch, line 15
    let tokens = s.ask("textDocument/semanticTokens/full", json!({ "textDocument": { "uri": notes } }));
    let data: Vec<u64> = tokens["data"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
    assert!(!data.is_empty());
    let mut line = 0;
    for t in data.chunks(5) {
        line += t[0];
        assert!((5..=9).contains(&line) || line == 15, "a token on line {line}: {data:?}");
    }

    // a mistake, where it is
    s.edit("Notes.lidl", &NOTES.replace("area s * 2", "area s * nope"));
    let d = s.diagnostics("Notes.lidl", |d| !d.is_empty());
    assert_eq!(d[0]["message"], "name not in scope: nope");
    assert_eq!(d[0]["range"], range(9, 23, 27));
    // and what is wrong with the Markdown
    s.edit("Notes.lidl", &NOTES.replace("```idyll skip", "```idyll run"));
    let d = s.diagnostics("Notes.lidl", |d| !d.is_empty());
    assert!(d[0]["message"].as_str().unwrap().contains("`run` is not a kind of cell"), "{d:?}");
    assert_eq!(d[0]["range"], range(14, 9, 12));

    // set out: the code, and the prose left as it is
    s.edit("Notes.lidl", &NOTES.replace("twiceArea s = area s * 2", "twiceArea s   =   area s * 2").replace("Prose that", "Prose   that"));
    let edits = s.ask("textDocument/formatting", json!({ "textDocument": { "uri": notes }, "options": { "tabSize": 2, "insertSpaces": true } }));
    assert_eq!(edits, json!([{ "range": range_lines(9, 10), "newText": "twiceArea s = area s * 2\n" }]));
    s.stop();
}

fn range_lines(from: u32, to: u32) -> Value {
    json!({ "start": { "line": from, "character": 0 }, "end": { "line": to, "character": 0 } })
}

#[test]
fn it_colours_otherwise_as_the_prelude_value_it_is() {
    // `| otherwise` names `Prelude.otherwise`, so it is coloured as any value
    // from the prelude is, also after a comment between guards; one defined
    // here is coloured as this module's own
    let mut s = Server::start("otherwise");
    let text = "\
sign : (n : Int) -> Int
sign n
  | n == 0 = 0
  -- a comment between the guards
  | otherwise = 1
";
    let defined = "\
otherwise : Bool
otherwise = False

pick : Int -> Int
pick n
  | otherwise = 0
  | True = n
";
    let seen = |s: &mut Server, text: &str| {
        s.edit("Main", text);
        let main = s.uri("Main");
        let tokens = s.ask("textDocument/semanticTokens/full", json!({ "textDocument": { "uri": main } }));
        let data: Vec<u64> = tokens["data"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
        let lines: Vec<&str> = text.lines().collect();
        let (mut line, mut col) = (0usize, 0usize);
        let mut seen = Vec::new();
        for t in data.chunks(5) {
            line += t[0] as usize;
            col = if t[0] == 0 { col + t[1] as usize } else { t[1] as usize };
            seen.push((line, lines[line][col..col + t[2] as usize].to_string(), t[3], t[4]));
        }
        seen
    };
    let (variable, default_library) = (5, 2);
    let prelude = seen(&mut s, text);
    assert!(prelude.contains(&(4, "otherwise".to_string(), variable, default_library)), "{prelude:?}");
    let own = seen(&mut s, defined);
    assert!(own.contains(&(5, "otherwise".to_string(), variable, 0)), "{own:?}");
    s.stop();
}

/// A module with every way to write the name of a type.
const KINDS: &str = "\
use Std.Collections.Vector (Vector)
use Std.Exn (Exn)

data Tree a = Leaf | Node (Tree a) a (Tree a)

record Point = { x : Float, y : Float }

Count : Type
Count = Int

Pair : Type -> Type
Pair a = (a, a)

trait Draw (a : Type) where
  draw : a -> String

effect Log where
  log : String -> ()

builtins : Int -> String -> Bool -> UInt8 -> ()
builtins a b c d = ()

given : Vector Int -> List Int -> Array Int -> Int64 -> ()
given a b c d = ()

own : Draw b => Tree b -> Point -> Count -> Pair Int -> ()
own a b c d = ()

rows : {e : Effect} -> (() -> () ! {Log, Exn String, Div | e}) -> ()
rows f = ()

graded : {t : Type} -> {r : Grade} -> ((x : [r] t) -> Int) -> ()
graded f = ()
";

/// What hovering over `name` says, where it is first a whole word after
/// `after` in [`KINDS`]: the code of the hover, and the line under it.
fn said_of(s: &mut Server, after: &str, name: &str) -> (String, String) {
    let from = KINDS.find(after).unwrap_or_else(|| panic!("no {after}")) + after.len();
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let at = KINDS[from..]
        .match_indices(name)
        .map(|(i, _)| from + i)
        .find(|&i| !KINDS[..i].ends_with(word) && !KINDS[i + name.len()..].starts_with(word))
        .unwrap_or_else(|| panic!("no {name} after {after}"));
    let line = KINDS[..at].matches('\n').count();
    let column = at - KINDS[..at].rfind('\n').map_or(0, |i| i + 1);
    let h = s.at("textDocument/hover", "Kinds", line as u32, column as u32, json!({}));
    let shown = h["contents"]["value"].as_str().unwrap_or_else(|| panic!("nothing over {name} after {after}: {h}")).to_string();
    let (code, rest) = shown.strip_prefix("```idyll\n").and_then(|t| t.split_once("\n```")).unwrap_or_else(|| panic!("{shown}"));
    (code.to_string(), rest.trim().lines().next().unwrap_or_default().to_string())
}

#[test]
fn hovering_over_a_type_says_its_kind() {
    let mut s = Server::start_files("kinds", &[], &[("Kinds.idl", KINDS)]);
    let problems = s.diagnostics("Kinds", |_| true);
    assert!(problems.iter().all(|d| d["severity"] != 1), "{problems:?}");

    // the compiler's own, which no module declares
    for name in ["Int", "String", "Bool", "UInt8"] {
        let (code, what) = said_of(&mut s, "builtins : ", name);
        assert_eq!((code, what.as_str()), (format!("{name} : Type"), "*built-in type*"));
    }
    assert_eq!(said_of(&mut s, "{ x : ", "Float").0, "Float : Type");
    assert_eq!(said_of(&mut s, "{e : ", "Effect").0, "Effect : Type");
    assert_eq!(said_of(&mut s, "{r : ", "Grade").0, "Grade : Type");
    assert_eq!(said_of(&mut s, "Exn String, ", "Div"), ("Div : Effect".into(), "*built-in effect*".into()));
    assert_eq!(said_of(&mut s, "Count : ", "Type").0, "Type : Type 1");

    // Std's and the prelude's
    for name in ["Vector", "List"] {
        assert_eq!(said_of(&mut s, "given : ", name).0, format!("{name} : (a : Type) -> Type"));
    }
    assert!(said_of(&mut s, "given : ", "Array").0.ends_with("-> Type"));
    assert_eq!(said_of(&mut s, "given : ", "Int64").0, "Int64 : Type");
    assert_eq!(said_of(&mut s, "{Log, ", "Exn").0, "Exn : (e : Type) -> Effect");

    // the package's
    assert_eq!(said_of(&mut s, "own : ", "Draw").0, "Draw : (a : Type) -> Type");
    assert_eq!(said_of(&mut s, "own : ", "Tree").0, "Tree : (a : Type) -> Type");
    assert_eq!(said_of(&mut s, "own : ", "Point").0, "Point : Type");
    assert_eq!(said_of(&mut s, "own : ", "Count").0, "Count : Type");
    assert_eq!(said_of(&mut s, "own : ", "Pair").0, "Pair : Type -> Type");
    assert_eq!(said_of(&mut s, "! {", "Log").0, "Log : Effect");
    s.stop();
}

#[test]
fn hovering_over_a_type_variable_says_its_kind() {
    let mut s = Server::start_files("variables", &[], &[("Kinds.idl", KINDS)]);
    // bound in a signature, where it is bound and where it is used
    assert_eq!(said_of(&mut s, "graded : ", "t").0, "t : Type");
    assert_eq!(said_of(&mut s, "(x : [r] ", "t").0, "t : Type");
    assert_eq!(said_of(&mut s, "(x : [", "r").0, "r : Grade");
    assert_eq!(said_of(&mut s, "Div | ", "e").0, "e : Effect");
    // one a signature mentions and does not bind
    assert_eq!(said_of(&mut s, "own : Draw b => Tree ", "b").0, "b : Type");
    // a data type's, a trait's
    assert_eq!(said_of(&mut s, "Node (Tree a) ", "a").0, "a : Type");
    assert_eq!(said_of(&mut s, "trait Draw (", "a").0, "a : Type");

    // and none is hinted where it is bound: `data Tree a` has room for no more
    let kinds = s.uri("Kinds");
    let whole = json!({ "start": { "line": 0, "character": 0 }, "end": { "line": 99, "character": 0 } });
    let hints = s.ask("textDocument/inlayHint", json!({ "textDocument": { "uri": kinds }, "range": whole }));
    let on: Vec<u64> = hints.as_array().unwrap().iter().map(|h| h["position"]["line"].as_u64().unwrap()).collect();
    let signature = |l: &u64| {
        let line = KINDS.lines().nth(*l as usize).unwrap();
        line.contains(" : ") || line.starts_with("data") || line.starts_with("trait")
    };
    assert!(!on.iter().any(signature), "{hints}");
    s.stop();
}

/// The tokens of `Main`, each its text and its type's name.
fn coloured(s: &mut Server, text: &str) -> Vec<(String, &'static str)> {
    let main = s.uri("Main");
    let tokens = s.ask("textDocument/semanticTokens/full", json!({ "textDocument": { "uri": main } }));
    let data: Vec<usize> = tokens["data"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as usize).collect();
    let lines: Vec<&str> = text.lines().collect();
    let (mut line, mut col) = (0, 0);
    let mut out = Vec::new();
    for t in data.chunks(5) {
        line += t[0];
        col = if t[0] == 0 { col + t[1] } else { t[1] };
        out.push((lines[line][col..col + t[2]].to_string(), idyll::lsp::colours::TOKEN_TYPES[t[3]]));
    }
    out
}

#[test]
fn it_colours_a_file_that_never_parsed_as_it_would_one_that_does() {
    let start = "\
use Std.Collections.List as L
use Geometry (area)

data Shape = Circle Int | Square Int

all : List Int
all = L.map area #[1, 2]

size : Shape -> Int
size s = area 3";
    // (a parameter is a variable where nothing says it is one)
    let plain = |tokens: Vec<(String, &'static str)>| -> Vec<(String, &'static str)> {
        tokens.into_iter().map(|(t, ty)| (t, if ty == "parameter" { "variable" } else { ty })).collect()
    };
    let mut s = Server::start("never-parsed");
    let whole = format!("{start}\n");
    s.edit("Main", &whole);
    let parsed = plain(coloured(&mut s, &whole));
    for (name, ty) in [("L", "namespace"), ("map", "function"), ("area", "function"), ("Circle", "enumMember"), ("all", "variable")] {
        assert!(parsed.contains(&(name.to_string(), ty)), "{name}: {parsed:?}");
    }
    s.stop();
    let broken = format!("{start} + (\n");
    let mut s = Server::start_files("never-parsed-2", &[], &[]);
    s.edit("Main", &broken);
    let unparsed = plain(coloured(&mut s, &broken));
    assert_eq!(unparsed[..parsed.len()], parsed[..]);
    s.stop();
}

#[test]
fn it_colours_a_local_function_as_a_function() {
    let text = "\
plus : Int -> Int
plus n = helper n
  where
    helper m = m + 1

nine : Int
nine =
  let triple x = x * 3
      start = 1
  in triple (triple start)
";
    let mut s = Server::start("local-functions");
    s.edit("Main", text);
    let got = coloured(&mut s, text);
    let of = |name: &str| -> Vec<&str> { got.iter().filter(|(t, _)| t == name).map(|(_, ty)| *ty).collect() };
    assert_eq!(of("helper"), ["function"; 2]);
    assert_eq!(of("triple"), ["function"; 3]);
    assert_eq!(of("start"), ["variable"; 2]);
    s.stop();
}

/// Every `.idl` file under `dir`.
fn modules_in(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).expect("a directory").filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            out.extend(modules_in(&path));
        } else if path.extension().is_some_and(|e| e == "idl") {
            out.push(path);
        }
    }
    out.sort();
    out
}

#[test]
fn nothing_is_wrong_with_std_opened_in_the_repository() {
    let mut s = Server::start("std-repo");
    let std = Path::new(env!("CARGO_MANIFEST_DIR")).join("../lib/Std/src").canonicalize().unwrap();
    let files = modules_in(&std);
    assert!(files.iter().any(|f| f.ends_with("Prelude.idl")), "{files:?}");
    for file in files {
        assert_eq!(s.opened(&file), Vec::<Value>::new(), "{}", file.display());
    }
    s.stop();
}

/// The prelude is in scope in each module of Std, though a module is read
/// with what it uses of the prelude alone.
#[test]
fn a_module_of_std_completes_the_preludes_names() {
    let mut s = Server::start("std-complete");
    let void = Path::new(env!("CARGO_MANIFEST_DIR")).join("../lib/Std/src/Void.idl").canonicalize().unwrap();
    // (which is all of Std read once)
    assert_eq!(s.opened(&void), Vec::<Value>::new());
    let text = std::fs::read_to_string(&void).unwrap();
    let at = json!({ "line": text.lines().count() + 1, "character": 8 });
    let doc = json!({ "uri": uri(&void), "languageId": "idyll", "version": 2, "text": format!("{text}\nzz = put") });
    s.tell("textDocument/didOpen", json!({ "textDocument": doc }));
    let c = s.ask("textDocument/completion", json!({ "textDocument": { "uri": uri(&void) }, "position": at }));
    let item = |name: &str| c["items"].as_array().unwrap().iter().filter(|i| i["label"] == name).collect::<Vec<_>>();
    assert_eq!(item("putStrLn").len(), 1, "{c}");
    assert!(item("putStrLn")[0]["detail"].as_str().is_some_and(|t| t.contains("String")), "{c}");
    assert_eq!((item("Just").len(), item("Terminal").len()), (1, 1));
    s.stop();
}

/// Going to what Std defines lands in a copy of Std's source, which is one
/// of Std's modules as much as the original is: read as a program of its
/// own, each `@native` in it was an error.
#[cfg(unix)]
#[test]
fn nothing_is_wrong_with_std_where_going_to_a_definition_lands() {
    let cache = scratch("std-copy-cache");
    let mut s = Server::start_with("std-copy", &[("XDG_CACHE_HOME", &cache), ("HOME", &cache)]);
    s.edit("Main", "f : Int -> Bool\nf n = intNe n 2\n");
    let place = s.at("textDocument/definition", "Main", 1, 7, json!({}));
    let first = PathBuf::from(place[0]["uri"].as_str().expect("a file").trim_start_matches("file://"));
    assert!(first.ends_with("Num/Int.idl"), "{place}");
    assert_eq!(s.opened(&first), Vec::<Value>::new());
    // and with every other module, which one may go on to from there
    let dir = first.ancestors().nth(2).expect("the copy").to_path_buf();
    let files = modules_in(&dir);
    assert!(files.iter().any(|f| f.ends_with("Prelude.idl")), "{files:?}");
    for file in files {
        assert_eq!(s.opened(&file), Vec::<Value>::new(), "{}", file.display());
    }
    // a copy that an earlier `idyll` made, and an editor still has open
    let old = dir.with_file_name("std-0123456789abcdef").join("prelude.idl");
    std::fs::create_dir_all(old.parent().unwrap()).unwrap();
    std::fs::write(&old, "@native\nintNe : Int -> Int -> Bool\n").unwrap();
    assert_eq!(s.opened(&old), Vec::<Value>::new());
    s.stop();
    let _ = std::fs::remove_dir_all(&cache);
}

#[test]
fn a_module_with_a_lower_case_name_is_said_to_have_one() {
    let mut s = Server::start("lower-case");
    let alone = scratch("lower-case-alone");
    let places = [
        (s.dir.join("src/helpers.idl"), "must be PascalCase, since each is a name in a `use` path — rename `helpers.idl` to `Helpers.idl`"),
        (alone.join("helpers.idl"), "a module's name is PascalCase: rename it to Helpers.idl"),
    ];
    for (file, wanted) in places {
        std::fs::write(&file, "x : Int\nx = 1\n").unwrap();
        let said = s.opened(&file);
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(said[0]["message"].as_str().unwrap().contains(wanted), "{said:?}");
        assert_eq!((&said[0]["severity"], &said[0]["range"]["start"]), (&json!(1), &json!({ "line": 0, "character": 0 })));
    }
    let _ = std::fs::remove_dir_all(&alone);
    s.stop();
}

#[test]
fn going_to_a_name_given_on_lands_where_it_is_declared() {
    // whatever the modules are called and whichever comes first: a package's
    // own `Prelude` declares what it gives, as only Std's does not
    let prelude = "@pub\nshowIt : Int -> String\nshowIt n = display n\n\n@pub\ndata Colour = Red | Blue\n";
    let facade = "@pub use Prelude (showIt, Colour)\n@pub use Prelude.Colour.*\n\n@pub\none : Int\none = 1\n";
    let zoo = "use Facade (showIt, Colour, Red)\n\nshown : String\nshown = showIt 1\n\nred : Colour\nred = Red\n";
    // `Facade` in no cycle with `Prelude`, and then in one, which is
    // compiled as one
    for (who, prelude) in [("given-on", prelude.to_string()), ("given-on-cycle", format!("use Facade (one)\n{prelude}\n@pub\ntwo : Int\ntwo = one + one\n"))] {
        let mut s = Server::start_files(who, &[], &[("Prelude.idl", &prelude), ("Facade.idl", facade), ("Zoo.idl", zoo)]);
        let line = |text: &str| prelude.lines().position(|l| l.starts_with(text)).unwrap() as u64;
        for (at, declared) in [((3, 9), "showIt n"), ((5, 6), "data Colour"), ((6, 6), "data Colour")] {
            let d = s.at("textDocument/definition", "Zoo", at.0, at.1, json!({}));
            assert_eq!(d[0]["uri"], json!(s.uri("Prelude")), "{who} {declared}: {d}");
            assert_eq!(d[0]["range"]["start"]["line"], json!(line(declared)), "{who}: {d}");
        }
        s.stop();
    }
}

/// Each inlay hint of a file: the text it is at the end of, and its label.
fn hints_of(s: &mut Server, uri: &str, text: &str) -> Vec<(String, String)> {
    let whole = json!({ "start": { "line": 0, "character": 0 }, "end": { "line": 99999, "character": 0 } });
    let hints = s.ask("textDocument/inlayHint", json!({ "textDocument": { "uri": uri }, "range": whole }));
    let lines: Vec<&str> = text.lines().collect();
    let hints = hints.as_array().unwrap_or_else(|| panic!("{hints}"));
    hints
        .iter()
        .map(|h| {
            let line = lines[h["position"]["line"].as_u64().unwrap() as usize];
            let at = h["position"]["character"].as_u64().unwrap() as usize;
            let label: String = h["label"].as_array().unwrap().iter().map(|p| p["value"].as_str().unwrap()).collect();
            (line[..at].to_string(), label)
        })
        .collect()
}

const EQUATIONS: &str = "\
withDefault : {a : Type} -> a -> Maybe a -> a
withDefault d Nothing = d
withDefault d (Just x) = x

@terminating
factorial : {n : Type} -> Integer n => n -> n
factorial k = if k == 0 then 1 else k * factorial (k - 1)

trait Shout (a : Type) where
  shout : a -> String

instance Shout Int where
  shout n = \"!\"
";

/// A parameter of a definition written as equations is hinted as one
/// written `f x = ..` is: each equation's, and not what a pattern takes
/// apart. (Std is written that way nearly everywhere.)
#[test]
fn the_parameters_of_equations_are_hinted() {
    let mut s = Server::start_files("equation-hints", &[], &[("Equations.idl", EQUATIONS)]);
    let uri = s.uri("Equations");
    let got = hints_of(&mut s, &uri, EQUATIONS);
    assert!(got.contains(&("withDefault d".to_string(), ": a".to_string())), "{got:?}");
    assert_eq!(got.iter().filter(|(at, _)| at.starts_with("withDefault d")).count(), 2, "{got:?}");
    assert!(!got.iter().any(|(at, _)| at.ends_with("(Just x")), "{got:?}");
    // a parameter after a constraint has the type after it, not the constraint
    assert!(got.contains(&("factorial k".to_string(), ": n".to_string())), "{got:?}");
    // an instance's method is written as equations too
    assert!(got.contains(&("  shout n".to_string(), ": Int".to_string())), "{got:?}");
    s.stop();
}

const THUNKS: &str = "\
use Std.Thunk (Thunk)

data Stream a = Cons a (Thunk (Stream a))
use Stream.*

nats : Int -> Stream Int
nats n = Cons n (nats (n + 1))

rest : Stream a -> Stream a
rest (Cons x t) = t
";

/// Where the checker put a `delay` or a `force` in, it says so before the
/// term: what is put off stays in sight.
#[test]
fn a_delay_or_force_the_checker_put_in_is_hinted() {
    let mut s = Server::start_files("thunk-hints", &[], &[("Thunks.idl", THUNKS)]);
    let uri = s.uri("Thunks");
    let got = hints_of(&mut s, &uri, THUNKS);
    assert!(got.contains(&("nats n = Cons n (".to_string(), "delay".to_string())), "{got:?}");
    assert!(got.contains(&("rest (Cons x t) = ".to_string(), "force".to_string())), "{got:?}");
    assert_eq!(got.iter().filter(|(_, l)| l == "delay" || l == "force").count(), 2, "{got:?}");
    s.stop();
}

#[test]
fn a_module_of_std_has_inlay_hints() {
    let mut s = Server::start("std-hints");
    let maybe = Path::new(env!("CARGO_MANIFEST_DIR")).join("../lib/Std/src/Maybe.idl").canonicalize().unwrap();
    let text = std::fs::read_to_string(&maybe).unwrap();
    s.tell("textDocument/didOpen", json!({ "textDocument": { "uri": uri(&maybe), "languageId": "idyll", "version": 1, "text": text } }));
    let got = hints_of(&mut s, &uri(&maybe), &text);
    assert!(got.contains(&("withDefault d".to_string(), ": a".to_string())), "{got:?}");
    assert!(got.contains(&("map f".to_string(), ": a -> b ! e".to_string())), "{got:?}");
    s.stop();
}

const SIEVE: &str = "\
use Std.St as St
use Std.St (StArray)

marked : Int -> Int
marked n =
  let marks = St.newArray n True
  in n

crossed : Int -> StArray Bool -> StArray Bool
crossed i marks = marks
";

const QUALIFIED: &str = "\
use Std.Collections.Mut.Array as M

zeros : Int -> Int
zeros n =
  let made = M.new n 0
  in n
";

/// A type alias that only renames a type, `StArray a = M.Array a`, is
/// unfolded by the checker, down to the runtime's `MArray`; a hint and a
/// hover show it as the file writes it instead: the alias it writes, or
/// else the alias under the name it uses for the alias's module.
#[test]
fn a_type_an_alias_renames_is_shown_as_the_file_writes_it() {
    let mut s = Server::start_files("aliases", &[], &[("Sieve.idl", SIEVE), ("Qualified.idl", QUALIFIED)]);
    let sieve = s.uri("Sieve");
    let got = hints_of(&mut s, &sieve, SIEVE);
    assert!(got.contains(&("  let marks".to_string(), ": StArray Bool".to_string())), "{got:?}");
    assert!(!got.iter().any(|(_, label)| label.contains("MArray")), "{got:?}");
    let hover = s.at("textDocument/hover", "Sieve", 5, 19, json!({}));
    let shown = hover["contents"]["value"].as_str().unwrap();
    assert!(shown.contains("-> StArray a"), "{shown}");
    let hover = s.at("textDocument/hover", "Sieve", 9, 11, json!({}));
    assert!(hover["contents"]["value"].as_str().unwrap().contains("marks : StArray Bool"), "{hover}");
    // the name in the hint goes to the alias, not to the prelude's `Array`
    let whole = json!({ "start": { "line": 0, "character": 0 }, "end": { "line": 99, "character": 0 } });
    let hints = s.ask("textDocument/inlayHint", json!({ "textDocument": { "uri": sieve }, "range": whole }));
    let part = hints.as_array().unwrap().iter().flat_map(|h| h["label"].as_array().unwrap().clone()).find(|p| p["value"] == "StArray");
    let home = part.as_ref().and_then(|p| p["location"]["uri"].as_str()).unwrap_or_default().to_string();
    assert!(home.ends_with("St.idl"), "{hints}");

    let qualified = s.uri("Qualified");
    let got = hints_of(&mut s, &qualified, QUALIFIED);
    assert!(got.contains(&("  let made".to_string(), ": M.Array Int".to_string())), "{got:?}");
    let hints = s.ask("textDocument/inlayHint", json!({ "textDocument": { "uri": qualified }, "range": whole }));
    let part = hints.as_array().unwrap().iter().flat_map(|h| h["label"].as_array().unwrap().clone()).find(|p| p["value"] == "M.Array");
    let home = part.as_ref().and_then(|p| p["location"]["uri"].as_str()).unwrap_or_default().to_string();
    assert!(home.ends_with("Mut/Array.idl"), "{hints}");
    s.stop();
}

/// Where going to the definition of `word`, as it is first written on the
/// first line of `path` that has `line_has`, lands: each place's file, and
/// the line there, trimmed.
fn gone_to(s: &mut Server, path: &Path, line_has: &str, word: &str) -> Vec<(PathBuf, String)> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let (line, at) = text.lines().enumerate().find(|(_, l)| l.contains(line_has)).unwrap_or_else(|| panic!("{line_has:?} in {}", path.display()));
    // (the word as a whole: `map` in `mapped = L.map` is the second)
    let name = |c: char| c.is_alphanumeric() || c == '_' || c == '\'';
    let whole = |i: usize| {
        let before = line_has[..i].chars().next_back();
        let after = line_has[i + word.len()..].chars().next();
        !(word.starts_with(name) && before.is_some_and(name)) && !(word.ends_with(name) && after.is_some_and(name))
    };
    let i = line_has.match_indices(word).map(|(i, _)| i).find(|&i| whole(i)).unwrap_or_else(|| panic!("{word:?} in {line_has:?}"));
    let column = at.find(line_has).unwrap() + i;
    s.tell("textDocument/didOpen", json!({ "textDocument": { "uri": uri(path), "languageId": "idyll", "version": 1, "text": text } }));
    let places = s.ask("textDocument/definition", json!({ "textDocument": { "uri": uri(path) }, "position": { "line": line, "character": column } }));
    s.tell("textDocument/didClose", json!({ "textDocument": { "uri": uri(path) } }));
    s.kept.clear();
    places
        .as_array()
        .map(|ps| {
            ps.iter()
                .map(|p| {
                    let file = PathBuf::from(p["uri"].as_str().expect("a file").trim_start_matches("file://"));
                    let to = p["range"]["start"]["line"].as_u64().expect("a line") as usize;
                    let there = std::fs::read_to_string(&file).expect("the place reads");
                    (file, there.lines().nth(to).unwrap_or("").trim().to_string())
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Each of `cases` gone to from a file under `from`: (the file, the line,
/// the word) and where it lands, under `to` (the file, and what the line
/// there starts with).
fn goes_where_declared(s: &mut Server, from: &Path, to: &Path, cases: &[(&str, &str, &str, &str, &str)]) {
    for &(file, line_has, word, home, starts) in cases {
        let places = gone_to(s, &from.join(file), line_has, word);
        let found = places.iter().any(|(f, l)| f.ends_with(to.join(home).strip_prefix("/").unwrap_or(&to.join(home))) && l.starts_with(starts));
        assert!(found, "`{word}` in {file} ({line_has:?}) should go to {home}, at {starts:?}: went to {places:?}");
    }
}

/// What a module of Std uses from the others, as it is in each place a
/// module of Std is opened from: the copy going to a definition lands in,
/// and the repository. (A name another module of Std gave was taken for
/// whatever Std, read as a dependency of itself, had at its number.)
#[cfg(unix)]
#[test]
fn going_to_a_definition_from_inside_std_lands_where_std_declares_it() {
    let cache = scratch("std-inside-cache");
    let mut s = Server::start_with("std-inside", &[("XDG_CACHE_HOME", &cache), ("HOME", &cache)]);
    s.edit("Main", "f : Int -> Bool\nf n = intNe n 2\n");
    let place = s.at("textDocument/definition", "Main", 1, 7, json!({}));
    let first = PathBuf::from(place[0]["uri"].as_str().expect("a file").trim_start_matches("file://"));
    // (opening one writes them all)
    assert_eq!(s.opened(&first), Vec::<Value>::new());
    let copy = first.ancestors().nth(2).expect("the copy").to_path_buf();
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../lib/Std/src").canonicalize().unwrap();
    let cases = [
        // a type, a constructor and a function of another module
        ("Collections/Mut/Vector.idl", "last : {a : Type} -> Vector a -> (Maybe", "Maybe", "Maybe.idl", "data Maybe"),
        ("Collections/Mut/Vector.idl", "| otherwise = Buffer", "Buffer", "Collections/Mut/Vector.idl", "data Vector"),
        ("Collections/HashMap.idl", "if fst (arrayAt", "fst", "Tuple.idl", "fst"),
        ("Collections/HashMap.idl", "use Std.Tuple (fst", "fst", "Tuple.idl", "fst"),
        // what the prelude gives on
        ("Char.idl", "use Std.Bool (not)", "not", "Bool.idl", "not"),
        // a native
        ("Collections/Mut/Vector.idl", "fromArray xs = Buffer (M.thaw xs) (arrayLen", "arrayLen", "Collections/Array.idl", "arrayLen"),
        ("Collections/Mut/Array.idl", "thaw xs = marrayThaw", "marrayThaw", "Collections/Mut/Array.idl", "marrayThaw"),
        // a trait, and its method
        ("Char.idl", "use Std.Ordering (Ordering)", "Ordering)", "Ordering.idl", "data Ordering"),
        // what is built in
        ("Char.idl", "charLt x y = intLt", "intLt", "Prelude.idl", "--"),
        ("Char.idl", "charLe x y = if intLt (charCode y) (charCode x) then False", "False", "Prelude.idl", "--"),
        // a guard's `otherwise`, and the type a constructor is written with
        ("Char.idl", "| otherwise = Nothing", "otherwise", "Bool.idl", "otherwise"),
        ("Collections/Mut/HashMap.idl", "withCapacity n = HashMap.Table (M.new (capacityFor n) Slot.Empty", "Slot", "Collections/Mut/HashMap.idl", "data Slot"),
        ("Collections/Mut/HashMap.idl", "withCapacity n = HashMap.Table (M.new (capacityFor n) Slot.Empty", "Empty", "Collections/Mut/HashMap.idl", "data Slot"),
        // a method an instance gives, and a field a record is made with
        ("Collections/Graph.idl", "hash g = combine", "hash", "Hash.idl", "hash :"),
        ("Test/Fuzz.idl", "thorough = Config { runs = 1000, seed = 20261013, shrinks", "shrinks", "Test/Property.idl", "record Config"),
        // a module, by its path and by what it is called
        ("Collections/Mut/Vector.idl", "use Std.Collections.Mut.Array as M", "Array", "Collections/Mut/Array.idl", "-- Mutable arrays"),
        ("Collections/Mut/Vector.idl", "data Vector (a : Type) = Buffer (M.Array", "M.", "Collections/Mut/Array.idl", "-- Mutable arrays"),
    ];
    for dir in [&copy, &repository] {
        goes_where_declared(&mut s, dir, dir, &cases);
    }
    s.stop();
    let _ = std::fs::remove_dir_all(&cache);
}

/// Every kind of name Std gives, gone to from a package of the user's,
/// outside the repository.
#[cfg(unix)]
#[test]
fn going_to_a_definition_std_gives_lands_where_it_is_declared() {
    let cache = scratch("std-kinds-cache");
    let kinds = "\
use Std.Collections.List as L
use Std.Collections.Mut.Array as M
use Std.Ref (Ref, newRef)
use Std.Cmp (Ord, compare)
use Std.Ordering (Ordering)
use Ordering.*

maybe : Maybe Int
maybe = Just 1

mapped : List Int
mapped = L.map (\\x -> x + 1) #[1, 2]

ordered : {a : Type} -> Ord a => a -> a -> Ordering
ordered x y = compare x y

same : Ordering
same = Equal

made : Int -> Ref Int ! Mut
made n = newRef n

fresh : Int -> M.Array Int
fresh n = M.marrayNew n 0

good : Bool
good = otherwise and True

lt : Bool
lt = intLt 1 2
";
    let mut s = Server::start_files("std-kinds", &[("XDG_CACHE_HOME", &cache), ("HOME", &cache)], &[("Kinds.idl", kinds)]);
    let src = s.dir.join("src");
    let mut copy = None;
    for _ in 0..2 {
        let place = gone_to(&mut s, &src.join("Kinds.idl"), "maybe = Just 1", "Just");
        copy = place.first().map(|(f, _)| f.parent().expect("the copy").to_path_buf());
    }
    let copy = copy.expect("Std is gone to");
    let cases = [
        ("Kinds.idl", "maybe : Maybe Int", "Maybe", "Maybe.idl", "data Maybe"),
        ("Kinds.idl", "maybe = Just 1", "Just", "Maybe.idl", "data Maybe"),
        ("Kinds.idl", "mapped : List Int", "List", "Collections/List.idl", "data List"),
        ("Kinds.idl", "mapped = L.map", "map", "Collections/List.idl", "map"),
        ("Kinds.idl", "mapped = L.map (\\x -> x + 1)", "+", "Ops.idl", "(+)"),
        ("Kinds.idl", "ordered : {a : Type} -> Ord a", "Ord", "Cmp.idl", "trait PartialOrd a => Ord"),
        ("Kinds.idl", "ordered x y = compare", "compare", "Cmp.idl", "compare"),
        ("Kinds.idl", "same = Equal", "Equal", "Ordering.idl", "data Ordering"),
        ("Kinds.idl", "made : Int -> Ref Int", "Ref", "Ref.idl", "Ref"),
        ("Kinds.idl", "made n = newRef", "newRef", "Ref.idl", "newRef"),
        ("Kinds.idl", "fresh n = M.marrayNew", "marrayNew", "Collections/Mut/Array.idl", "marrayNew"),
        ("Kinds.idl", "good = otherwise and", "otherwise", "Bool.idl", "otherwise"),
        ("Kinds.idl", "good = otherwise and True", "and", "Prelude.idl", "--"),
        ("Kinds.idl", "good = otherwise and True", "True", "Prelude.idl", "--"),
        ("Kinds.idl", "lt = intLt", "intLt", "Prelude.idl", "--"),
        ("Kinds.idl", "good : Bool", "Bool", "Prelude.idl", "--"),
        ("Kinds.idl", "maybe : Maybe Int", "Int", "Prelude.idl", "--"),
        ("Kinds.idl", "use Std.Collections.List as L", "List", "Collections/List.idl", "--"),
        ("Kinds.idl", "use Std.Collections.List as L", "Std", "Lib.idl", "--"),
        ("Kinds.idl", "mapped = L.map", "L.", "Collections/List.idl", "--"),
    ];
    goes_where_declared(&mut s, &src, &copy, &cases);
    s.stop();
    let _ = std::fs::remove_dir_all(&cache);
}

/// A macro that never ends, in a package this one depends on, holds up no
/// answer for longer than the editor waits for macros: what is asked is
/// answered without what it would have written, and with no error for want
/// of it; and while nothing is asked it is run until a build would stop it,
/// which is then said.
#[test]
fn a_macro_that_never_ends_holds_up_no_answer() {
    let mut s = Server::start("endless");
    let app = s.dir.join("App");
    std::fs::create_dir_all(app.join("src")).unwrap();
    std::fs::create_dir_all(app.join("Mac/src")).unwrap();
    std::fs::write(app.join("Idyll.toml"), "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n[dependencies]\nMac = { path = \"Mac\" }\n").unwrap();
    std::fs::write(app.join("Mac/Idyll.toml"), "[package]\nname = \"Mac\"\nversion = \"0.1.0\"\n").unwrap();
    let mac = "use Std.Macro (TokenTree, Expand)\n\n@terminating\nspin : Int -> Int\nspin n = spin (n + 1)\n\n@pub\nloop : List TokenTree -> List TokenTree ! Expand\nloop ts = if spin 0 == 0 then ts else ts\n";
    std::fs::write(app.join("Mac/src/Lib.idl"), mac).unwrap();
    let main = "use Mac (loop)\n\nloop! { limit }\n\ndouble : Int -> Int\ndouble n = n * limit\n\nmain : () -> () ! Eff\nmain () = printInt (double 3)\n";
    let file = app.join("src/Main.idl");
    std::fs::write(&file, main).unwrap();
    let uri = uri(&file);
    s.tell("textDocument/didOpen", json!({ "textDocument": { "uri": uri, "languageId": "idyll", "version": 1, "text": main } }));
    // (the first answer waits for the dependency to be compiled)
    let hover = json!({ "textDocument": { "uri": uri }, "position": { "line": 8, "character": 21 } });
    let first = s.ask("textDocument/hover", hover.clone());
    assert!(first.to_string().contains("Int -> Int"), "{first}");
    // what is published at once: the call, and nothing about `limit`, which
    // it may yet write
    let said = s.published(&uri, |d| !d.is_empty());
    assert!(said.iter().all(|d| d["severity"] != 1), "{said:#?}");
    assert!(said.iter().any(|d| d["severity"] == 2 && d["message"].as_str().unwrap().starts_with("loop! has not been run to its end in the editor")), "{said:#?}");
    // (now it is being run while nothing is asked: what is asked stops it)
    std::thread::sleep(Duration::from_millis(500));
    for _ in 0..3 {
        let asked = std::time::Instant::now();
        let hovered = s.ask("textDocument/hover", hover.clone());
        assert!(hovered.to_string().contains("Int -> Int"), "{hovered}");
        // (well under what its steps take, whatever else the machine does)
        assert!(asked.elapsed() < Duration::from_secs(10), "{:?}", asked.elapsed());
    }
    // left alone, it is run until a build would stop it
    let said = s.published(&uri, |d| d.iter().any(|d| d["severity"] == 1));
    assert!(said.iter().any(|d| d["message"].as_str().unwrap().starts_with("loop! did not finish: it took more than 200000000 steps")), "{said:#?}");
    s.stop();
}

/// A call that the editor has run is not run again for what is asked next,
/// and what it wrote is known: a package's macros that finish are as they
/// are in a build.
#[test]
fn what_a_macro_wrote_is_known_in_the_editor() {
    let main = "macro constant where\n  ($name:ident $value:tt) => $name : Int; $name = $value\n\nconstant! { limit 7 }\n\nsmall : Bool\nsmall = limit < 8\n";
    let mut s = Server::start_files("macros", &[], &[("Limits.idl", main)]);
    let said = s.diagnostics("Limits", |_| true);
    assert!(said.iter().all(|d| d["source"] == "idyll lint"), "{said:#?}");
    let hover = s.at("textDocument/hover", "Limits", 6, 9, json!({}));
    assert!(hover.to_string().contains("limit : Int"), "{hover}");
    s.stop();
}
