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
squares : Bool
squares = area 3 == 9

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
        let dir = scratch(who);
        std::fs::write(dir.join("Idyll.toml"), MANIFEST).unwrap();
        std::fs::write(dir.join("src/Main.idl"), MAIN).unwrap();
        std::fs::write(dir.join("src/Geometry.idl"), GEOMETRY).unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_idyll"))
            .args(["lsp", "--stdio"])
            .current_dir(&dir)
            .env("IDYLL_HOME", dir.join("home"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("idyll lsp starts");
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
        for (name, text) in [("Main", MAIN), ("Geometry", GEOMETRY)] {
            let uri = s.uri(name);
            s.tell("textDocument/didOpen", json!({ "textDocument": { "uri": uri, "languageId": "idyll", "version": 1, "text": text } }));
        }
        s
    }

    fn uri(&self, module: &str) -> String {
        uri(&self.dir.join(format!("src/{module}.idl")))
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
        let uri = self.uri(module);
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

    let lenses = s.ask("textDocument/codeLens", json!({ "textDocument": { "uri": main } }));
    assert_eq!(lenses[0]["command"]["command"], "idyll.testFunction");
    assert_eq!(lenses[0]["command"]["arguments"][0]["test"], "squares");
    assert_eq!(lenses[0]["range"]["start"]["line"], 11);

    let hints = s.ask(
        "textDocument/inlayHint",
        json!({ "textDocument": { "uri": main }, "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 99, "character": 0 } } }),
    );
    let labels: Vec<(u64, &str)> =
        hints.as_array().unwrap().iter().map(|h| (h["position"]["line"].as_u64().unwrap(), h["label"].as_str().unwrap())).collect();
    assert_eq!(labels, [(5, ": Int"), (15, ": ()"), (15, ": Int")]);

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
    assert_eq!(edits[0]["newText"], MAIN);
    s.stop();
}
