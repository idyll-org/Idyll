//! `idyll dap` -- the debugger, for an editor, over the Debug Adapter
//! Protocol on standard input and output (`docs/DEBUGGER.md`).
//!
//! Debugging itself is Glade's (`glade dap`): it runs a program of Cut a
//! step at a time and shows what it sees by the names and types the Cut
//! gives it. This end only speaks the protocol as far as `launch`: it
//! answers `initialize`, keeps whatever else comes before the launch, builds
//! the program the launch names with positions and names
//! ([`crate::pipeline::build_debuggable`]), writes its Cut, starts `glade
//! dap` (found as `idyll run` finds `glade`), and hands it the session:
//! `initialize` again (its answer swallowed, since the editor has had one),
//! the launch, rewritten to name the Cut, then what was kept. From there it
//! passes every message through, both ways, until either side ends.
//!
//! # Launching
//!
//! ```json
//! {
//!   "program": "path/to/package or File.idl",
//!   "args": ["what", "the", "program", "is", "given"],
//!   "stopOnEntry": false,
//!   "entry": { "function": "double", "args": ["21"] },
//!   "cwd": "/where/it/runs",
//!   "env": { "NAME": "value" },
//!   "package": "member"
//! }
//! ```
//!
//! `program` is a package's directory, a `.idl` file, or left out for the
//! current directory (`cwd`, if given). `entry` debugs one function rather
//! than `main`: its arguments may be written as Idyll writes them, and
//! those that are simple literals (`21`, `-1.5`, `"text"`, `'c'`, `True`,
//! `()`) are written as Cut for Glade, as the function's parameters want
//! them; anything else goes as it is, as Cut. `entry.file`, if given, is the
//! file the function is in, to tell one `double` from another; its
//! `result` (how what it answers is represented) is worked out from its
//! type where that is simple, and otherwise left to Glade. A build error is
//! the launch's error, with what the compiler said.

use crate::package::ProfileConfig;
use crate::{Backend, Profile, Resolved};
use idyllic::pipeline::{CompiledPackage, Options};
use idyllic_typecheck::core::Core;
use serde_json::{Value as Json, json};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};

/// Serve one debugging session on standard input and output.
pub fn serve() -> Result<(), String> {
    let mut input = BufReader::new(std::io::stdin());
    let mut out = std::io::stdout();
    let mut front = Front::default();
    loop {
        let Some(msg) = read_message(&mut input) else { return Ok(()) };
        match front.take(msg, &mut out) {
            Next::More => {}
            Next::Done => return Ok(()),
            Next::Launch(launched) => return hand_over(launched, front, input, out),
        }
    }
}

/// What the editor said before the program was launched.
#[derive(Default)]
pub struct Front {
    /// its `initialize`, to say again to Glade
    initialize: Option<Json>,
    /// everything else it asked before `launch`, to ask Glade
    kept: Vec<Json>,
    /// the sequence number of the next message this end sends
    seq: i64,
}

/// What to do after a message.
pub enum Next {
    More,
    Done,
    Launch(Launched),
}

/// A program built to be debugged, and how Glade is to be told to launch it.
pub struct Launched {
    /// the launch request, rewritten to name the Cut
    pub launch: Json,
    /// where the program runs
    pub cwd: Option<PathBuf>,
    pub env: Vec<(String, String)>,
    /// the directory made for the Cut of a file that is no package's, to
    /// be removed when the session ends
    pub scratch: Option<PathBuf>,
}

impl Front {
    fn send(&mut self, out: &mut impl Write, mut msg: Json) {
        self.seq += 1;
        msg["seq"] = json!(self.seq);
        let _ = write_message(out, &msg);
    }

    fn respond(&mut self, out: &mut impl Write, req: &Json, body: Json) {
        let msg = json!({ "type": "response", "request_seq": req["seq"], "command": req["command"], "success": true, "body": body });
        self.send(out, msg);
    }

    fn fail(&mut self, out: &mut impl Write, req: &Json, message: &str) {
        let msg = json!({
            "type": "response",
            "request_seq": req["seq"],
            "command": req["command"],
            "success": false,
            "message": message,
            "body": { "error": { "id": 1, "format": message, "showUser": true } },
        });
        self.send(out, msg);
    }

    fn event(&mut self, out: &mut impl Write, event: &str, body: Json) {
        self.send(out, json!({ "type": "event", "event": event, "body": body }));
    }

    /// Take one message from the editor, before the program is launched.
    pub fn take(&mut self, msg: Json, out: &mut impl Write) -> Next {
        if msg["type"] != "request" {
            return Next::More;
        }
        match msg["command"].as_str().unwrap_or("") {
            "initialize" => {
                // what Glade answers, which is what it does
                let body = json!({
                    "supportsConfigurationDoneRequest": true,
                    "supportsFunctionBreakpoints": true,
                    "supportsEvaluateForHovers": true,
                    "supportsTerminateRequest": true,
                });
                self.respond(out, &msg, body);
                self.initialize = Some(msg);
                Next::More
            }
            "launch" => match launch(&msg) {
                Ok(launched) => Next::Launch(launched),
                Err(Refused { message, said }) => {
                    if !said.is_empty() {
                        self.event(out, "output", json!({ "category": "stderr", "output": said }));
                    }
                    self.fail(out, &msg, &message);
                    Next::More
                }
            },
            "attach" => {
                self.fail(out, &msg, "`idyll dap` cannot attach to a program that is running: launch one");
                Next::More
            }
            "disconnect" | "terminate" => {
                self.respond(out, &msg, json!({}));
                Next::Done
            }
            _ => {
                self.kept.push(msg);
                Next::More
            }
        }
    }
}

/// Why a launch did not start: its message, and what to show on the
/// debug console with it (what the compiler said).
pub struct Refused {
    pub message: String,
    pub said: String,
}

impl From<String> for Refused {
    fn from(message: String) -> Refused {
        Refused { message, said: String::new() }
    }
}

/// Build what a `launch` names, and rewrite it for Glade.
pub fn launch(req: &Json) -> Result<Launched, Refused> {
    let args = &req["arguments"];
    let cwd = args["cwd"].as_str().filter(|c| !c.is_empty()).map(PathBuf::from);
    let here = match &cwd {
        Some(c) => c.clone(),
        None => std::env::current_dir().map_err(|e| format!("cannot tell the current directory: {e}"))?,
    };
    let path = match args["program"].as_str().filter(|p| !p.is_empty()) {
        Some(p) if Path::new(p).is_absolute() => PathBuf::from(p),
        Some(p) => here.join(p),
        None => here.clone(),
    };
    if !path.exists() {
        return Err(format!("{} does not exist: `program` is a package's directory or a `.idl` file", path.display()).into());
    }
    if args["release"].as_bool() == Some(true) {
        return Err(Refused::from(
            "a release build runs as native code, which cannot be debugged: \
             `idyll dap` debugs on Glade, with the `debug` profile"
                .to_string(),
        ));
    }
    let flags = ProfileConfig { backend: args["backend"].as_str().and_then(Backend::parse), ..ProfileConfig::default() };
    let resolved = Resolved::resolve(Profile::Debug, &path, flags);
    if resolved.backend == Backend::Silo {
        return Err(Refused::from(format!(
            "{} runs its `debug` profile on Silo (`backend = \"silo\"`), as native code, which \
             cannot be debugged: `idyll dap` debugs on Glade (give the launch `\"backend\": \"glade\"`)",
            crate::workspace::shown(&path)
        )));
    }
    let selection = crate::workspace::Selection {
        packages: args["package"].as_str().map(str::to_string).into_iter().collect(),
        ..Default::default()
    };
    let selected = selection.select(&path)?;
    let one = selected.one("dap")?.to_path_buf();
    let wants = args["entry"]["function"].as_str().filter(|f| !f.is_empty());

    let opts = Options { debug: false, style: idyllic_diagnostics::OutputStyle::PLAIN, live: false };
    let out = crate::pipeline::build_debuggable(&one, resolved.profile, &opts);
    let mut said = String::new();
    if let Some(p) = &out.problem {
        said.push_str(&format!("error: {}: {}\n", p.filename, p.msg));
    }
    for r in &out.reported {
        if !r.diagnostics.is_empty() {
            let style = idyllic_diagnostics::OutputStyle { unicode: true, color: false };
            said.push_str(idyllic_diagnostics::render_map(&r.diagnostics, &r.sources, style).trim_end());
            said.push('\n');
        }
    }
    let name = out.package.as_ref().map_or_else(|| crate::workspace::shown(&one), |(_, n)| n.clone());
    if out.errors() > 0 {
        let n = out.errors();
        let summary = format!("could not compile `{name}` due to {n} error{}", if n == 1 { "" } else { "s" });
        return Err(Refused { message: format!("{summary}:\n{}", said.trim_end()), said });
    }
    if !out.runnable() && wants.is_none() {
        return Err(format!("`{name}` has nothing to run: give it a `main`, or debug one of its functions (`entry`)").into());
    }

    // the function to debug, kept in the Cut whether `main` calls it or not
    let root = out.program.last();
    let found = match (root, wants) {
        (Some(root), Some(f)) => {
            let file = args["entry"]["file"].as_str().map(PathBuf::from);
            function(root, f, module_of(&one, file.as_deref()).as_deref())?
        }
        _ => None,
    };
    let keep: Vec<usize> = found.iter().map(|f| f.unique).collect();
    // A library has nothing of its own to run, which a program to debug one
    // of its functions needs only to have: `()`, which the entry replaces.
    let mut packages = out.packages();
    let with_body;
    if !out.runnable() {
        let mut root = out.program.last().expect("a package that compiled").clone();
        let unit = std::rc::Rc::new(Core::Lit(idyllic_ast::Lit::Unit));
        root.body = Some((unit, std::rc::Rc::new(Core::LitTy(idyllic_builtins::Builtin::Unit))));
        root.main = false;
        with_body = root;
        packages.pop();
        packages.push(&with_body);
    }
    let linked = idyllic::pipeline::link_compiled_keeping(&packages, &opts, &keep);
    if !linked.not_lowered.is_empty() {
        return Err(format!("`{name}` could not be lowered to Cut -- this is a bug in idyll: {}", linked.not_lowered.join("; ")).into());
    }
    let Some(cut) = linked.cut.as_deref() else {
        return Err(format!("`{name}` has nothing to run: give it a `main`, or debug one of its functions (`entry`)").into());
    };
    // A package's Cut goes in its `target`; a lone file's in a directory
    // made for it alone (and named by the file's stem, not its path, so
    // nothing is written beside the source).
    let (file, scratch) = match &out.package {
        Some((dir, _)) => (crate::artifacts::cut_path(dir, resolved.profile, &name), None),
        None => {
            let dir = idyllic::runtime::private_dir("idyll-dap").map_err(|e| format!("could not make a directory for the Cut: {e}"))?;
            let stem = one.file_stem().map_or_else(|| "program".to_string(), |s| s.to_string_lossy().into_owned());
            (dir.join(format!("{stem}.cut")), Some(dir))
        }
    };
    if let Err(e) = crate::artifacts::write_text(&file, cut) {
        if let Some(dir) = &scratch {
            let _ = std::fs::remove_dir_all(dir);
        }
        return Err(e.into());
    }
    let file = file.canonicalize().unwrap_or(file);

    let mut launch = req.clone();
    launch["arguments"]["program"] = json!(file.display().to_string());
    if wants.is_some() {
        launch["arguments"]["entry"] = entry_for(cut, found.as_ref(), root, &args["entry"]);
    }
    let env = args["env"]
        .as_object()
        .map(|vars| vars.iter().filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_string()))).collect())
        .unwrap_or_default();
    Ok(Launched { launch, cwd, env, scratch })
}

/// A function of the package being debugged, found by the name a launch
/// gave it.
pub struct Function {
    pub unique: usize,
    /// its path in its package: `double`, `Math.double`
    pub path: String,
    /// the package it is of
    pub package: String,
}

impl Function {
    /// Whether `symbol`, of a definition in the Cut, is this function's.
    fn is(&self, symbol: &idyllic_cut::Symbol) -> bool {
        let package = symbol.package.split('@').next().unwrap_or_default();
        symbol.lang == "idyll" && package == self.package && symbol.path.join(".") == self.path
    }
}

/// The module a file is of, as a path: none for the root (`src/Main.idl`,
/// `src/Lib.idl`), `Math.Vec` for `src/Math/Vec.idl`.
fn module_of(package: &Path, file: Option<&Path>) -> Option<String> {
    let file = file?.canonicalize().ok()?;
    let dir = if package.is_dir() { package.canonicalize().ok()? } else { return Some(String::new()) };
    let rest = file.strip_prefix(dir.join("src")).ok()?.with_extension("");
    let parts: Vec<String> = rest.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    match parts.as_slice() {
        [one] if one == "Main" || one == "Lib" => Some(String::new()),
        _ => Some(parts.join(".")),
    }
}

/// The package's own definition `name` names: by its whole path
/// (`Math.double`), or by its last part where only one has it or `module`
/// says which. `None` where it has none of that name, which may still be
/// one of another package's (and Glade says if it is not).
pub fn function(root: &CompiledPackage, name: &str, module: Option<&str>) -> Result<Option<Function>, Refused> {
    let own = |u: usize| root.uniques.contains(&u);
    let mut found: Vec<&(usize, String, String)> = root.symbols.iter().filter(|(u, _, path)| path == name && own(*u)).collect();
    if found.is_empty() {
        let tail = format!(".{name}");
        found = root.symbols.iter().filter(|(u, _, path)| path.ends_with(&tail) && own(*u)).collect();
    }
    if found.len() > 1
        && let Some(m) = module
    {
        let at = if m.is_empty() { name.to_string() } else { format!("{m}.{name}") };
        found.retain(|(_, _, path)| *path == at);
    }
    match found.as_slice() {
        [] => Ok(None),
        [(u, _, path)] => Ok(Some(Function { unique: *u, path: path.clone(), package: root.name.clone() })),
        many => Err(format!(
            "more than one function is called `{name}`: name one by its module, as {}",
            many.iter().map(|(_, _, p)| format!("`{p}`")).collect::<Vec<_>>().join(" or ")
        )
        .into()),
    }
}

/// The `entry` Glade is given: the function by its symbol, its arguments
/// written as Cut where they are simple literals, and how what it answers is
/// represented where its type says simply.
fn entry_for(cut: &str, found: Option<&Function>, root: Option<&CompiledPackage>, given: &Json) -> Json {
    let mut entry = given.clone();
    if let Some(o) = entry.as_object_mut() {
        o.remove("file");
    }
    let Some(f) = found else { return entry };
    let program = idyllic_cut::parse::program(cut).ok();
    let def = program.as_ref().and_then(|p| p.defs.iter().find(|d| f.is(&d.symbol)));
    if let Some(def) = def {
        // (by its symbol, which no other definition has)
        entry["function"] = json!(def.symbol.to_string());
    }
    let args: Vec<String> = given["args"]
        .as_array()
        .map(|xs| xs.iter().map(|x| x.as_str().map_or_else(|| x.to_string(), str::to_string)).collect())
        .unwrap_or_default();
    if let Some(def) = def {
        let reps: Vec<Option<&idyllic_cut::Rep>> = if def.rep_vars.is_empty() && def.params.len() == args.len() {
            def.params.iter().map(|b| Some(&b.rep)).collect()
        } else {
            vec![None; args.len()]
        };
        let written: Vec<String> = args.iter().zip(reps).map(|(a, rep)| cut_literal(a, rep).unwrap_or_else(|| a.clone())).collect();
        entry["args"] = json!(written);
        if entry["result"].as_str().is_none_or(str::is_empty)
            && def.rep_vars.is_empty()
            && let Some(rep) = root.and_then(|r| result_rep(r, f.unique, def.params.len()))
        {
            entry["result"] = json!(rep);
        }
    }
    entry
}

/// An argument written as Idyll writes a literal, written as Cut writes it,
/// for a parameter of `rep` where that is known: `None` where it is not a
/// simple literal, or not one of what the parameter takes.
pub fn cut_literal(arg: &str, rep: Option<&idyllic_cut::Rep>) -> Option<String> {
    use idyllic_cut::Rep;
    use idyllic_lexer::token::Token;
    let lexed = idyllic_lexer::tokenize(arg.trim());
    if !lexed.diagnostics.is_empty() {
        return None;
    }
    let tokens: Vec<&Token> = lexed.tokens.iter().map(|t| &t.node).collect();
    let (negative, tokens) = match tokens.as_slice() {
        [Token::OpIdent(minus), rest @ ..] if minus == "-" && !rest.is_empty() => (true, rest),
        all => (false, all),
    };
    let sign = if negative { "-" } else { "" };
    let float = |x: f64| -> Option<String> {
        if !x.is_finite() {
            return None;
        }
        let shown = format!("{x:?}");
        Some(match shown.find('e') {
            Some(at) if !shown[..at].contains('.') => format!("{}.0{}", &shown[..at], &shown[at..]),
            _ => shown,
        })
    };
    match (tokens, rep) {
        ([Token::Int(n)], Some(Rep::F64 | Rep::F32)) => float(n.to_string().parse::<f64>().ok()?).map(|x| format!("{sign}{x}")),
        ([Token::Int(n)], None | Some(Rep::I64 | Rep::Word(_))) => {
            let n: i128 = format!("{sign}{n}").parse().ok()?;
            (i64::MIN as i128..=u64::MAX as i128).contains(&n).then(|| n.to_string())
        }
        ([Token::Float(bits)], None | Some(Rep::F64 | Rep::F32)) => float(f64::from_bits(*bits)).map(|x| format!("{sign}{x}")),
        _ if negative => None,
        ([Token::Str(s)], None | Some(Rep::Str)) => Some(quoted(s, '"')),
        ([Token::Char(c)], None | Some(Rep::Char)) => Some(quoted(&c.to_string(), '\'')),
        ([Token::UpperIdent(b)], None | Some(Rep::Bool)) if b == "True" => Some("true".into()),
        ([Token::UpperIdent(b)], None | Some(Rep::Bool)) if b == "False" => Some("false".into()),
        ([Token::LParen, Token::RParen], None | Some(Rep::Unit)) => Some("unit".into()),
        _ => None,
    }
}

/// `s` between `quote`s, escaped as Cut reads it.
fn quoted(s: &str, quote: char) -> String {
    let mut out = String::from(quote);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\0' => out.push_str("\\0"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if c.is_control() => out.push_str(&format!("\\u{{{:x}}}", c as u32)),
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// How what the definition `unique` answers is represented, from its type,
/// where that is plain: a function of `arity` explicit arguments that the
/// program has at run time, to a type of the language's own (`Int`,
/// `String`), a data type or a function. `None` where anything about it is
/// less plain (an implicit argument, a type variable), which Glade then
/// works out from a call of it, if it can.
pub fn result_rep(root: &CompiledPackage, unique: usize, arity: usize) -> Option<String> {
    let ty = &root.constants.iter().find(|c| c.unique == unique)?.ty;
    let mut t = ty.clone();
    let mut explicit = 0;
    loop {
        let next = match &*t {
            Core::Pi { icit, grade, cod, .. } => {
                if *icit != idyllic_ast::Icit::Explicit {
                    return None;
                }
                if matches!(&**grade, Core::GradeLit(g) if g.is_zero()) {
                    return None;
                }
                explicit += 1;
                cod.clone()
            }
            Core::Comp(a, _) | Core::Runtime(_, a) => a.clone(),
            _ => break,
        };
        t = next;
    }
    if explicit != arity {
        return None;
    }
    use idyllic_builtins::Builtin;
    let mut head = t;
    while let Core::App(f, _) = &*head {
        let f = f.clone();
        head = f;
    }
    let rep = match &*head {
        Core::LitTy(Builtin::Int) => "i64".to_string(),
        Core::LitTy(Builtin::Bool) => "bool".into(),
        Core::LitTy(Builtin::Unit) => "unit".into(),
        Core::LitTy(Builtin::Str) => "str".into(),
        Core::LitTy(Builtin::Char) => "char".into(),
        Core::LitTy(Builtin::Float) => "f64".into(),
        Core::LitTy(Builtin::Float32) => "f32".into(),
        Core::LitTy(b) => idyllic_cut::Rep::Word(b.width()?).to_string(),
        Core::Pi { .. } | Core::BoxTy(..) => "ptr".into(),
        _ => return None,
    };
    Some(rep)
}

/// Start Glade's debugger, tell it what the editor has, and pass messages
/// between them until either ends.
fn hand_over(launched: Launched, front: Front, input: BufReader<std::io::Stdin>, out: std::io::Stdout) -> Result<(), String> {
    let scratch = launched.scratch.clone();
    let done = debug_on_glade(launched, front, input, out);
    if let Some(dir) = scratch {
        let _ = std::fs::remove_dir_all(dir);
    }
    done
}

fn debug_on_glade(launched: Launched, front: Front, input: BufReader<std::io::Stdin>, out: std::io::Stdout) -> Result<(), String> {
    let glade = idyllic::runtime::executable(idyllic::runtime::Runtime::Glade);
    let mut command = Command::new(&glade);
    command.arg("dap").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit());
    if let Some(dir) = &launched.cwd {
        command.current_dir(dir);
    }
    command.envs(launched.env.iter().map(|(k, v)| (k, v)));
    let mut out = out;
    let mut front = front;
    let mut child: Child = match command.spawn() {
        Ok(c) => c,
        Err(e) => {
            let message = format!(
                "cannot start Glade's debugger ({} dap): {e}; set IDYLL_GLADE to the `glade` to use, or install it beside idyll",
                glade.display()
            );
            front.event(&mut out, "output", json!({ "category": "stderr", "output": format!("{message}\n") }));
            front.fail(&mut out, &launched.launch, &message);
            return Err(message);
        }
    };
    let mut to_glade: ChildStdin = child.stdin.take().expect("piped");
    let from_glade = child.stdout.take().expect("piped");
    // (what this end has sent beyond its answer to `initialize`, which
    // Glade's own numbering, from where its answer to it was, would repeat)
    let offset = (front.seq - 1).max(0);
    let initialize = front.initialize.clone().unwrap_or_else(|| json!({ "type": "request", "seq": 0, "command": "initialize", "arguments": {} }));
    let replayed = initialize["seq"].clone();
    let _ = write_message(&mut to_glade, &initialize);
    let _ = write_message(&mut to_glade, &launched.launch);
    for msg in &front.kept {
        let _ = write_message(&mut to_glade, msg);
    }
    // the editor's, to Glade
    std::thread::spawn(move || {
        let mut input = input;
        while let Some(msg) = read_message(&mut input) {
            if write_message(&mut to_glade, &msg).is_err() {
                break;
            }
        }
        // (the editor has gone: Glade's input ends, and so does it)
        drop(to_glade);
    });
    // Glade's, to the editor
    let mut from_glade = BufReader::new(from_glade);
    let mut swallowed = false;
    let mut answered = false;
    while let Some(mut msg) = read_message(&mut from_glade) {
        if !swallowed && msg["type"] == "response" && msg["command"] == "initialize" && msg["request_seq"] == replayed {
            swallowed = true;
            continue;
        }
        answered |= msg["type"] == "response" && msg["command"] == "launch";
        if offset > 0
            && let Some(n) = msg["seq"].as_i64()
        {
            msg["seq"] = json!(n + offset);
        }
        if write_message(&mut out, &msg).is_err() {
            break;
        }
    }
    let _ = child.kill();
    let status = child.wait();
    if !answered {
        // It ended without a word about the launch: a `glade` from before
        // its debugger, which refuses `dap`, or one that failed.
        let how = match status {
            Ok(s) => format!("it ended ({s})"),
            Err(e) => format!("it could not be waited for: {e}"),
        };
        let message = format!(
            "`{} dap` did not start a debugger: {how} without answering. A `glade` older than its \
             debugger has no `dap`: install a newer one (`idyllup update`), or name one with IDYLL_GLADE",
            glade.display()
        );
        front.event(&mut out, "output", json!({ "category": "stderr", "output": format!("{message}\n") }));
        front.fail(&mut out, &launched.launch, &message);
        front.event(&mut out, "terminated", json!({}));
        return Err(message);
    }
    Ok(())
}

/// Read one `Content-Length`-framed message: `None` at the end of the input.
pub fn read_message(input: &mut impl BufRead) -> Option<Json> {
    loop {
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
        // (a message that is not JSON is passed over, not the end)
        if let Ok(msg) = serde_json::from_slice(&body) {
            return Some(msg);
        }
    }
}

/// Write one message, framed.
pub fn write_message(out: &mut impl Write, msg: &Json) -> std::io::Result<()> {
    let body = msg.to_string();
    write!(out, "Content-Length: {}\r\n\r\n{}", body.len(), body)?;
    out.flush()
}
