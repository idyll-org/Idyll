//! `idyll dap`: an editor's debugging session, end to end. A package is
//! launched by its directory, built to be debugged and handed to Glade's
//! debugger (`glade dap`), which stops at a breakpoint in an Idyll file,
//! shows its stack and locals by their Idyll names and types, steps, and runs
//! to the end; one function is debugged on its own, with arguments written
//! as Idyll writes them; and a program that does not compile is a launch
//! that fails with what the compiler said.
//!
//! Glade is found as `idyll run` finds it (`IDYLL_GLADE`, beside `idyll`,
//! the path); a session that needs it says so and passes where there is
//! none to be found, as on a machine with no runtimes installed.

use serde_json::{Value as Json, json};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

/// How long any one answer may take: a build of the package and Std's
/// lowering come before the first.
const PATIENCE: Duration = Duration::from_secs(120);

/// Glade, if there is one to be found, as `idyll` would find it.
fn glade() -> Option<PathBuf> {
    let named = std::env::var_os("IDYLL_GLADE").filter(|v| !v.is_empty()).map(PathBuf::from);
    let found = named.or_else(|| {
        let beside = Path::new(env!("CARGO_BIN_EXE_idyll")).with_file_name(format!("glade{}", std::env::consts::EXE_SUFFIX));
        let path = std::env::var_os("PATH").unwrap_or_default();
        std::iter::once(beside).chain(std::env::split_paths(&path).map(|d| d.join(format!("glade{}", std::env::consts::EXE_SUFFIX)))).find(|p| p.is_file())
    })?;
    found.is_file().then_some(found)
}

/// A package `App`, in a directory of the test's own.
fn package(test: &str, main: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("idyll-dap-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).expect("a scratch directory");
    std::fs::write(dir.join("Idyll.toml"), "[package]\nname = \"App\"\nversion = \"0.1.0\"\n").unwrap();
    std::fs::write(dir.join("src/Main.idl"), main).unwrap();
    dir.canonicalize().unwrap()
}

/// `idyll dap`, as an editor talks to it.
struct Session {
    child: Child,
    to: ChildStdin,
    from: mpsc::Receiver<Json>,
    seq: i64,
    /// everything it said, for a failure to show
    heard: Vec<Json>,
}

impl Session {
    fn start(dir: &Path) -> Session {
        Session::start_with(dir, Command::new(env!("CARGO_BIN_EXE_idyll")))
    }

    /// The same, with what `command` (an `idyll`) has set already.
    fn start_with(dir: &Path, mut command: Command) -> Session {
        let mut child = command
            .arg("dap")
            .current_dir(dir)
            .env("IDYLL_HOME", dir.join("home"))
            .env("NO_COLOR", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("idyll dap starts");
        let to = child.stdin.take().unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let (tx, from) = mpsc::channel();
        std::thread::spawn(move || {
            while let Some(msg) = read(&mut out) {
                if tx.send(msg).is_err() {
                    break;
                }
            }
        });
        Session { child, to, from, seq: 0, heard: Vec::new() }
    }

    fn send(&mut self, command: &str, arguments: Json) -> i64 {
        self.seq += 1;
        let msg = json!({ "type": "request", "seq": self.seq, "command": command, "arguments": arguments });
        let body = msg.to_string();
        write!(self.to, "Content-Length: {}\r\n\r\n{}", body.len(), body).unwrap();
        self.to.flush().unwrap();
        self.seq
    }

    /// The next message `wanted` is true of, after any that come before it.
    fn until(&mut self, what: &str, wanted: impl Fn(&Json) -> bool) -> Json {
        loop {
            match self.from.recv_timeout(PATIENCE) {
                Ok(msg) => {
                    self.heard.push(msg.clone());
                    if wanted(&msg) {
                        return msg;
                    }
                }
                Err(_) => panic!("no {what} came; it said:\n{}", self.said()),
            }
        }
    }

    fn said(&self) -> String {
        self.heard.iter().map(|m| format!("{m}\n")).collect()
    }

    /// Ask, and wait for the answer, which has to be a success.
    fn ask(&mut self, command: &str, arguments: Json) -> Json {
        let seq = self.send(command, arguments);
        let answer = self.until(command, |m| m["type"] == "response" && m["request_seq"] == seq);
        assert_eq!(answer["success"], true, "{command} failed: {answer}\n{}", self.said());
        answer
    }

    fn event(&mut self, event: &str) -> Json {
        self.until(event, |m| m["type"] == "event" && m["event"] == event)
    }

    fn initialize(&mut self) {
        let answer = self.ask("initialize", json!({ "adapterID": "idyll", "linesStartAt1": true, "columnsStartAt1": true }));
        assert_eq!(answer["body"]["supportsFunctionBreakpoints"], true, "{answer}");
        assert_eq!(answer["body"]["supportsConfigurationDoneRequest"], true, "{answer}");
    }

    /// The locals of the frame on top, each as `name: Type = value`.
    fn locals(&mut self) -> Vec<String> {
        let scopes = self.ask("scopes", json!({ "frameId": 0 }));
        let locals = scopes["body"]["scopes"].as_array().unwrap().iter().find(|s| s["name"] == "Locals").cloned().expect("a Locals scope");
        let vars = self.ask("variables", json!({ "variablesReference": locals["variablesReference"] }));
        vars["body"]["variables"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| format!("{}: {} = {}", v["name"].as_str().unwrap(), v["type"].as_str().unwrap_or("?"), v["value"].as_str().unwrap()))
            .collect()
    }

    /// The frame on top: its name and line.
    fn top(&mut self) -> (String, u64, Json) {
        let trace = self.ask("stackTrace", json!({ "threadId": 1 }));
        let top = trace["body"]["stackFrames"][0].clone();
        (top["name"].as_str().unwrap_or_default().to_string(), top["line"].as_u64().unwrap_or(0), top)
    }

    /// Everything the program printed, up to its end.
    fn printed_to_the_end(&mut self) -> String {
        let mut printed = String::new();
        loop {
            let m = self.until("the end", |m| m["type"] == "event" && (m["event"] == "output" || m["event"] == "terminated"));
            if m["event"] == "terminated" {
                return printed;
            }
            printed.push_str(m["body"]["output"].as_str().unwrap_or_default());
        }
    }

    fn end(mut self) {
        self.ask("disconnect", json!({}));
        drop(self.to);
        let _ = self.child.wait();
    }
}

fn read(input: &mut impl BufRead) -> Option<Json> {
    let mut length = None;
    loop {
        let mut line = String::new();
        if input.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim_end();
        if line.is_empty() {
            if length.is_some() {
                break;
            }
            continue;
        }
        if let Some(v) = line.strip_prefix("Content-Length:") {
            length = v.trim().parse::<usize>().ok();
        }
    }
    let mut body = vec![0; length?];
    input.read_exact(&mut body).ok()?;
    serde_json::from_slice(&body).ok()
}

const PROGRAM: &str = "\
double : Int -> Int
double x =
  let y = x + x in
  let shown = showInt y in
  y + 1

greet : String -> Int -> String
greet name n = name ++ showInt n

main : () -> () ! Console
main u = writeLine (showInt (double 21))
";

#[test]
fn a_breakpoint_in_an_idyll_file_stops_there_and_shows_its_locals() {
    let Some(glade) = glade() else {
        eprintln!("note: no `glade` was found (IDYLL_GLADE, beside idyll, or on the path), so the debugger was not tried");
        return;
    };
    let dir = package("breakpoint", PROGRAM);
    let main = dir.join("src/Main.idl");
    let mut s = Session::start(&dir);
    s.initialize();
    // (where an editor's breakpoints come from, before or after the launch)
    s.ask("launch", json!({ "program": dir, "stopOnEntry": false }));
    s.event("initialized");
    let set = s.ask("setBreakpoints", json!({ "source": { "path": main }, "breakpoints": [{ "line": 3 }] }));
    assert_eq!(set["body"]["breakpoints"][0]["verified"], true, "{set}\nglade: {}", glade.display());
    assert_eq!(set["body"]["breakpoints"][0]["line"], 3, "{set}");
    s.ask("configurationDone", json!({}));

    let stopped = s.event("stopped");
    assert_eq!(stopped["body"]["reason"], "breakpoint", "{stopped}");
    let (name, line, top) = s.top();
    assert_eq!((name.as_str(), line), ("double", 3), "{top}");
    assert_eq!(top["source"]["path"], json!(main.display().to_string()), "{top}");
    // and below it, what called it
    let trace = s.ask("stackTrace", json!({ "threadId": 1 }));
    assert_eq!(trace["body"]["stackFrames"][1]["name"], "main", "{trace}");
    assert_eq!(s.locals(), ["x: Int = 21"]);

    // over the `let`, to the next line, where `y` has its value
    s.ask("next", json!({ "threadId": 1 }));
    let stepped = s.event("stopped");
    assert_eq!(stepped["body"]["reason"], "step", "{stepped}");
    let (name, line, top) = s.top();
    assert_eq!((name.as_str(), line), ("double", 4), "{top}");
    assert!(s.locals().contains(&"y: Int = 42".to_string()), "{}", s.said());

    s.ask("continue", json!({ "threadId": 1 }));
    assert_eq!(s.printed_to_the_end(), "43\n");
    s.end();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn one_function_is_debugged_with_arguments_written_as_idyll() {
    if glade().is_none() {
        eprintln!("note: no `glade` was found (IDYLL_GLADE, beside idyll, or on the path), so the debugger was not tried");
        return;
    }
    let dir = package("entry", PROGRAM);
    let mut s = Session::start(&dir);
    s.initialize();
    // `greet`, which `main` never calls, so is in the Cut only for this
    let entry = json!({ "function": "greet", "args": ["\"n = \"", "-5"], "file": dir.join("src/Main.idl") });
    s.ask("launch", json!({ "program": dir, "stopOnEntry": true, "entry": entry }));
    s.event("initialized");
    s.ask("configurationDone", json!({}));
    let stopped = s.event("stopped");
    assert_eq!(stopped["body"]["reason"], "entry", "{stopped}");
    let (name, line, top) = s.top();
    assert_eq!((name.as_str(), line), ("greet", 8), "{top}");
    assert_eq!(s.locals(), ["name: String = \"n = \"", "n: Int = -5"]);
    s.ask("continue", json!({ "threadId": 1 }));
    // what it answered, shown as a `String` is
    assert_eq!(s.printed_to_the_end(), "=> \"n = -5\"\n");
    s.end();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_function_of_a_library_is_debugged_though_it_has_nothing_to_run() {
    if glade().is_none() {
        eprintln!("note: no `glade` was found (IDYLL_GLADE, beside idyll, or on the path), so the debugger was not tried");
        return;
    }
    let dir = package("library", "");
    std::fs::remove_file(dir.join("src/Main.idl")).unwrap();
    std::fs::write(dir.join("src/Lib.idl"), "pick : Float -> Bool -> Float\npick x b = if b then x * 2.0 else 0.0\n").unwrap();
    let mut s = Session::start(&dir);
    s.initialize();
    // (an `Int` where a `Float` is wanted is written as one)
    s.ask("launch", json!({ "program": dir, "stopOnEntry": true, "entry": { "function": "pick", "args": ["2", "True"] } }));
    s.event("initialized");
    s.ask("configurationDone", json!({}));
    s.event("stopped");
    assert_eq!(s.locals(), ["x: Float = 2.0", "b: Bool = True"]);
    s.ask("continue", json!({ "threadId": 1 }));
    assert_eq!(s.printed_to_the_end(), "=> 4.0\n");
    s.end();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_program_that_does_not_compile_is_a_launch_that_fails_with_what_the_compiler_said() {
    // (Glade is never started: the build stops first)
    let dir = package("broken", "main : () -> () ! Console\nmain u = writeLine (1 + True)\n");
    let mut s = Session::start(&dir);
    s.initialize();
    let seq = s.send("launch", json!({ "program": "." }));
    let answer = s.until("launch", |m| m["type"] == "response" && m["request_seq"] == seq);
    assert_eq!(answer["success"], false, "{answer}");
    let message = answer["message"].as_str().unwrap();
    assert!(message.starts_with("could not compile `App`"), "{message}");
    assert!(message.contains("expected Bool, but this has type Int"), "{message}");
    // and on the debug console, before the answer
    let console = s.heard.iter().find(|m| m["event"] == "output").cloned().expect("an output event");
    assert_eq!(console["body"]["category"], "stderr");
    assert!(console["body"]["output"].as_str().unwrap().contains("src/Main.idl:2:"), "{console}");
    s.end();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file that is no package's is built into a directory made for it
/// alone, under the temporary one: nothing is written beside it, and the
/// directory is this user's and is not one another process could name.
#[test]
fn a_lone_file_is_built_into_a_directory_of_its_own() {
    let dir = std::env::temp_dir().join(format!("idyll-dap-lone-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let file = dir.join("One.idl");
    std::fs::write(&file, PROGRAM).unwrap();
    let launched = match idyll::dap::launch(&json!({ "command": "launch", "arguments": { "program": file.display().to_string() } })) {
        Ok(l) => l,
        Err(e) => panic!("{}", e.message),
    };
    let names: Vec<String> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(names, ["One.idl"], "nothing beside the source");
    let scratch = launched.scratch.clone().expect("a directory of its own");
    let program = PathBuf::from(launched.launch["arguments"]["program"].as_str().unwrap());
    assert!(program.starts_with(scratch.canonicalize().unwrap()), "{}", program.display());
    assert!(program.ends_with("One.cut"), "{}", program.display());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&scratch).unwrap().permissions().mode() & 0o777, 0o700);
    }
    let again = idyll::dap::launch(&json!({ "command": "launch", "arguments": { "program": file.display().to_string() } }))
        .unwrap_or_else(|e| panic!("{}", e.message));
    assert_ne!(again.scratch, launched.scratch, "a new one each launch");
    for d in [launched.scratch, again.scratch].into_iter().flatten() {
        let _ = std::fs::remove_dir_all(d);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_release_build_is_refused_as_one_that_cannot_be_debugged() {
    let dir = package("release", PROGRAM);
    let mut s = Session::start(&dir);
    s.initialize();
    let seq = s.send("launch", json!({ "program": dir, "release": true }));
    let answer = s.until("launch", |m| m["type"] == "response" && m["request_seq"] == seq);
    assert_eq!(answer["success"], false, "{answer}");
    assert!(answer["message"].as_str().unwrap().contains("debugs on Glade"), "{answer}");
    std::fs::write(dir.join("Idyll.toml"), "[package]\nname = \"App\"\nversion = \"0.1.0\"\n\n[profile.debug]\nbackend = \"silo\"\n").unwrap();
    let seq = s.send("launch", json!({ "program": dir }));
    let answer = s.until("launch", |m| m["type"] == "response" && m["request_seq"] == seq);
    assert_eq!(answer["success"], false, "{answer}");
    assert!(answer["message"].as_str().unwrap().contains("on Silo"), "{answer}");
    s.end();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A `glade` from before its debugger, which refuses `dap` as the nightly
/// before Glade's debugger does: the launch fails, saying so, rather than
/// the session ending with no answer.
#[cfg(unix)]
#[test]
fn a_glade_with_no_debugger_is_a_launch_that_fails_saying_so() {
    use std::os::unix::fs::PermissionsExt;
    let dir = package("old-glade", PROGRAM);
    let fake = dir.join("glade");
    std::fs::write(&fake, "#!/bin/sh\necho \"error: unrecognized subcommand '$1'\" >&2\nexit 2\n").unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_idyll"));
    child.env("IDYLL_GLADE", &fake);
    let mut s = Session::start_with(&dir, child);
    s.initialize();
    let seq = s.send("launch", json!({ "program": dir }));
    let answer = s.until("launch", |m| m["type"] == "response" && m["request_seq"] == seq);
    assert_eq!(answer["success"], false, "{answer}");
    assert!(answer["message"].as_str().unwrap().contains("has no `dap`"), "{answer}");
    s.event("terminated");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn simple_idyll_literals_are_written_as_cut() {
    use idyll::dap::cut_literal;
    use idyllic_cut::Rep;
    assert_eq!(cut_literal("21", Some(&Rep::I64)).as_deref(), Some("21"));
    assert_eq!(cut_literal("-21", Some(&Rep::I64)).as_deref(), Some("-21"));
    assert_eq!(cut_literal("2", Some(&Rep::F64)).as_deref(), Some("2.0"));
    assert_eq!(cut_literal("-1.5", Some(&Rep::F64)).as_deref(), Some("-1.5"));
    assert_eq!(cut_literal(r#""a\"b\n""#, Some(&Rep::Str)).as_deref(), Some(r#""a\"b\n""#));
    assert_eq!(cut_literal("'x'", Some(&Rep::Char)).as_deref(), Some("'x'"));
    assert_eq!(cut_literal("True", Some(&Rep::Bool)).as_deref(), Some("true"));
    assert_eq!(cut_literal("False", None).as_deref(), Some("false"));
    assert_eq!(cut_literal("()", Some(&Rep::Unit)).as_deref(), Some("unit"));
    // what is not a simple literal of what the parameter takes is left as it is
    assert_eq!(cut_literal("Just 1", Some(&Rep::Ptr)), None);
    assert_eq!(cut_literal("\"text\"", Some(&Rep::I64)), None);
    assert_eq!(cut_literal("-\"text\"", None), None);
}
