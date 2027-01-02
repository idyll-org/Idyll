//! An SMT solver, run as a process: Z3 (`z3 -in -smt2`) or cvc5 (`cvc5
//! --lang smt2`), given a [`Script`] on its input, with a time limit, and
//! its answer read back: `sat` with a model, `unsat`, or `unknown`.

use crate::smt::{Model, Script, Value};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Which solver a program is: how it is asked, and how it answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Z3,
    Cvc5,
}

/// A solver to run.
#[derive(Clone, Debug)]
pub struct Solver {
    pub kind: Kind,
    /// the program
    pub program: PathBuf,
}

/// What a solver said of a script's `check-sat`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// the assertions can all hold: here is how
    Sat(Model),
    /// they cannot
    Unsat,
    /// it could not tell, and why, as far as it is known
    Unknown(String),
}

/// Why a solver gave no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SolverError(pub String);

impl std::fmt::Display for SolverError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl Solver {
    /// The solver `IDYLL_SOLVER` names (a path or a command; `cvc5` in its
    /// name makes it cvc5), or else `z3`, or else `cvc5`, whichever runs.
    pub fn find() -> Option<Solver> {
        if let Some(named) = std::env::var_os("IDYLL_SOLVER").filter(|s| !s.is_empty()) {
            return Solver::named(&named.to_string_lossy());
        }
        Solver::named("z3").or_else(|| Solver::named("cvc5"))
    }

    /// The solver `program` is, if it runs: cvc5 if its file name says so,
    /// Z3 otherwise.
    pub fn named(program: &str) -> Option<Solver> {
        let path = PathBuf::from(program);
        let stem = path.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        let kind = if stem.contains("cvc5") { Kind::Cvc5 } else { Kind::Z3 };
        let runs = Command::new(&path).arg("--version").stdin(Stdio::null()).output().is_ok_and(|o| o.status.success());
        runs.then_some(Solver { kind, program: path })
    }

    /// What it calls itself, for messages: `z3 (Z3 version 4.8.12 - 64 bit)`.
    pub fn describe(&self) -> String {
        let version = Command::new(&self.program)
            .arg("--version")
            .output()
            .ok()
            .and_then(|o| String::from_utf8_lossy(&o.stdout).lines().next().map(str::trim).map(str::to_string))
            .unwrap_or_default();
        format!("{} ({version})", self.program.display())
    }

    /// Run `script`, allowing it `limit`: past that the solver is stopped,
    /// and the answer is `unknown`.
    pub fn run(&self, script: &Script, limit: Duration) -> Result<Answer, SolverError> {
        let ms = limit.as_millis().max(1);
        let mut cmd = Command::new(&self.program);
        match self.kind {
            Kind::Z3 => cmd.args(["-in", "-smt2", &format!("-t:{ms}")]),
            Kind::Cvc5 => cmd.args(["--lang", "smt2", &format!("--tlimit-per={ms}")]),
        };
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| SolverError(format!("cannot run {}: {e}", self.program.display())))?;
        let text = script.to_string();
        let mut stdin = child.stdin.take().expect("piped");
        let writer = std::thread::spawn(move || {
            let _ = stdin.write_all(text.as_bytes());
        });
        let mut stdout = child.stdout.take().expect("piped");
        let mut stderr = child.stderr.take().expect("piped");
        let out = std::thread::spawn(move || {
            let mut s = String::new();
            let _ = stdout.read_to_string(&mut s);
            s
        });
        let err = std::thread::spawn(move || {
            let mut s = String::new();
            let _ = stderr.read_to_string(&mut s);
            s
        });
        // its own limit is soft: a second more, then it is stopped
        let deadline = Instant::now() + limit + Duration::from_secs(1);
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) if Instant::now() >= deadline => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(2)),
                Err(e) => return Err(SolverError(format!("waiting for {}: {e}", self.program.display()))),
            }
        };
        let _ = writer.join();
        let out = out.join().unwrap_or_default();
        let err = err.join().unwrap_or_default();
        let Some(status) = status else {
            return Ok(Answer::Unknown(format!("stopped after {ms} ms")));
        };
        parse_answer(&out).map_err(|why| {
            let more = if err.trim().is_empty() { String::new() } else { format!("; it said on stderr: {}", err.trim()) };
            SolverError(format!("{} (exit {}): {why}{more}", self.program.display(), status.code().map_or("by signal".into(), |c| c.to_string())))
        })
    }
}

/// A solver's output, read: the answer to the one `check-sat`, then, for
/// `sat`, the model `get-model` printed.
pub fn parse_answer(out: &str) -> Result<Answer, String> {
    let exprs = parse_sexprs(out)?;
    let mut it = exprs.into_iter();
    let first = loop {
        match it.next() {
            None => return Err("no answer to check-sat".into()),
            Some(Sexp::Atom(a)) if a == "success" => continue,
            Some(e) => break e,
        }
    };
    match first {
        Sexp::Atom(a) if a == "unsat" => Ok(Answer::Unsat),
        Sexp::Atom(a) if a == "unknown" => Ok(Answer::Unknown("the solver could not tell (it may have run out of time)".into())),
        Sexp::Atom(a) if a == "sat" => match it.next() {
            Some(m) => model(&m).map(Answer::Sat),
            None => Ok(Answer::Sat(Model::new())),
        },
        Sexp::List(l) if matches!(l.first(), Some(Sexp::Atom(e)) if e == "error") => {
            let why = l.get(1).map(Sexp::text).unwrap_or_default();
            Err(format!("an error: {why}"))
        }
        other => Err(format!("an answer it should not give: {}", other.text())),
    }
}

/// A model, as `get-model` prints it: `(define-fun x () Sort value)` for
/// each constant, in a list (which Z3 before 4.8.13 starts with `model`).
fn model(m: &Sexp) -> Result<Model, String> {
    let Sexp::List(items) = m else { return Err(format!("a model that is no list: {}", m.text())) };
    let mut out = Model::new();
    for d in items {
        let Sexp::List(parts) = d else { continue };
        match parts.as_slice() {
            [Sexp::Atom(df), Sexp::Atom(name), Sexp::List(args), sort, value] if df == "define-fun" && args.is_empty() => {
                if let Some(v) = value_of(sort, value) {
                    out.insert(unquote(name), v);
                }
            }
            [Sexp::Atom(e), ..] if e == "error" => return Err(format!("an error: {}", parts.get(1).map(Sexp::text).unwrap_or_default())),
            _ => {}
        }
    }
    Ok(out)
}

fn unquote(s: &str) -> String {
    s.strip_prefix('|').and_then(|t| t.strip_suffix('|')).unwrap_or(s).to_string()
}

/// A value of a sort, as a model writes it.
fn value_of(sort: &Sexp, v: &Sexp) -> Option<Value> {
    match v {
        Sexp::Atom(a) if a == "true" => Some(Value::Bool(true)),
        Sexp::Atom(a) if a == "false" => Some(Value::Bool(false)),
        Sexp::Atom(a) if a.starts_with("#x") => {
            let bits = u128::from_str_radix(&a[2..], 16).ok()?;
            Some(Value::Bv { width: (a.len() as u32 - 2) * 4, bits })
        }
        Sexp::Atom(a) if a.starts_with("#b") => {
            let bits = u128::from_str_radix(&a[2..], 2).ok()?;
            Some(Value::Bv { width: a.len() as u32 - 2, bits })
        }
        Sexp::Atom(a) => a.parse::<i128>().ok().map(Value::Int),
        Sexp::List(l) => match l.as_slice() {
            // (- 5)
            [Sexp::Atom(m), Sexp::Atom(n)] if m == "-" => n.parse::<i128>().ok().map(|n| Value::Int(-n)),
            // (_ bv5 32)
            [Sexp::Atom(u), Sexp::Atom(bv), Sexp::Atom(w)] if u == "_" && bv.starts_with("bv") => {
                Some(Value::Bv { width: w.parse().ok()?, bits: bv[2..].parse().ok()? })
            }
            _ => {
                let _ = sort;
                None
            }
        },
    }
}

/// An S-expression.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sexp {
    Atom(String),
    List(Vec<Sexp>),
}

impl Sexp {
    fn text(&self) -> String {
        match self {
            Sexp::Atom(a) => a.clone(),
            Sexp::List(l) => format!("({})", l.iter().map(Sexp::text).collect::<Vec<_>>().join(" ")),
        }
    }
}

/// Every S-expression in `s`, in order: atoms, `|quoted|` symbols,
/// `"strings"` (with `""` for a quote in one), and lists; `;` comments
/// skipped.
pub fn parse_sexprs(s: &str) -> Result<Vec<Sexp>, String> {
    let cs: Vec<char> = s.chars().collect();
    let mut i = 0;
    let mut stack: Vec<Vec<Sexp>> = vec![Vec::new()];
    while i < cs.len() {
        let c = cs[i];
        match c {
            ';' => {
                while i < cs.len() && cs[i] != '\n' {
                    i += 1;
                }
            }
            '(' => {
                stack.push(Vec::new());
                i += 1;
            }
            ')' => {
                let done = stack.pop().expect("a list");
                let Some(top) = stack.last_mut() else { return Err("a ')' with no '('".into()) };
                top.push(Sexp::List(done));
                i += 1;
            }
            c if c.is_whitespace() => i += 1,
            '"' => {
                let mut t = String::from("\"");
                i += 1;
                loop {
                    match cs.get(i) {
                        None => return Err("a string with no end".into()),
                        Some('"') if cs.get(i + 1) == Some(&'"') => {
                            t.push('"');
                            i += 2;
                        }
                        Some('"') => {
                            t.push('"');
                            i += 1;
                            break;
                        }
                        Some(ch) => {
                            t.push(*ch);
                            i += 1;
                        }
                    }
                }
                stack.last_mut().expect("a list").push(Sexp::Atom(t));
            }
            '|' => {
                let start = i;
                i += 1;
                while i < cs.len() && cs[i] != '|' {
                    i += 1;
                }
                i += 1;
                let t: String = cs[start..i.min(cs.len())].iter().collect();
                stack.last_mut().expect("a list").push(Sexp::Atom(t));
            }
            _ => {
                let start = i;
                while i < cs.len() && !cs[i].is_whitespace() && !"()\";".contains(cs[i]) {
                    i += 1;
                }
                let t: String = cs[start..i].iter().collect();
                stack.last_mut().expect("a list").push(Sexp::Atom(t));
            }
        }
        if stack.is_empty() {
            return Err("a ')' with no '('".into());
        }
    }
    if stack.len() != 1 {
        return Err("a '(' with no ')'".into());
    }
    Ok(stack.pop().expect("the top"))
}
