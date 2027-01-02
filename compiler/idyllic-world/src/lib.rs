//! The world, as a running program meets it: the effects in the prelude's
//! `Eff` that the runtime handles itself.  An operation of one of them that
//! no handler of the program's own takes is done here, and the program goes
//! on with what it gives back.
//!
//! The reference interpreter (`idyll-eval`) does the world's operations
//! through this crate, turning [`Answer`]s into values of its own. A
//! compiled program does them on Idyll's runtimes, Glade and Silo, each as
//! the runtime operation it is declared to be.
//!
//! A [`World`] is *live*, reading and writing the real standard streams as
//! the program goes, or *captured*: its output kept to be looked at later,
//! its input empty, and its randomness seeded the same way every time, which
//! is what tests want.  Files, the environment and the clock are the real
//! ones either way.

use std::collections::VecDeque;
use std::io::{BufRead, Write};
use std::rc::Rc;

/// The world's operations, with how many arguments each takes: what native
/// code has a function in the runtime for, `idyll_op_NAME`.
pub const OPERATIONS: &[(&str, usize)] = &[
    ("writeOutput", 1),
    ("writeError", 1),
    ("readLine", 1),
    ("readExact", 1),
    ("readToString", 1),
    ("readBytes", 1),
    ("writeString", 2),
    ("writeBytes", 2),
    ("appendString", 2),
    ("removeFile", 1),
    ("createDir", 1),
    ("createDirAll", 1),
    ("removeDir", 1),
    ("removeDirAll", 1),
    ("rename", 2),
    ("copy", 2),
    ("listDir", 1),
    ("exists", 1),
    ("isFile", 1),
    ("isDir", 1),
    ("metadata", 1),
    ("exit", 1),
    ("currentPid", 1),
    ("currentExe", 1),
    ("currentDir", 1),
    ("argv", 1),
    ("getEnv", 1),
    ("setEnv", 2),
    ("removeEnv", 1),
    ("isTerminal", 1),
    ("ffiOpen", 1),
    ("ffiSymbol", 2),
    ("ffiAlloc", 1),
    ("ffiFree", 1),
    ("ffiWriteInts", 3),
    ("ffiReadInts", 4),
    ("ffiWriteFloats", 3),
    ("ffiReadFloats", 3),
    ("ffiReadText", 2),
    ("ffiFailure", 1),
    ("ffiCall", 3),
    ("spawnCaptured", 4),
    ("spawnInherited", 4),
    ("nextInt", 1),
    ("intBetween", 2),
    ("nextSeed", 1),
    ("secureBytes", 1),
    ("now", 1),
    ("monotonic", 1),
    ("sleep", 1),
    ("fail", 1),
    ("abort", 1),
    ("logAt", 2),
];

/// What an operation is given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Arg {
    Int(i64),
    Str(Rc<str>),
    /// An array, or a value the runtime has as a tuple (`Process`'s
    /// `EnvVar`, a name and a value): its parts.
    Seq(Vec<Arg>),
    /// A `Maybe`.
    Opt(Option<Box<Arg>>),
}

/// What an operation gives back: a value of one of the prelude's types.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Unit,
    Int(i64),
    Bool(bool),
    Str(Rc<str>),
    /// A constructor of the prelude's, with its tag among its type's
    /// constructors: `Maybe`'s `Nothing` (0) and `Just` (1), `Result`'s
    /// `Err` (0) and `Ok` (1), `List`'s `Nil` (0) and `::` (1).
    Con(&'static str, usize, Vec<Answer>),
    /// An array (the prelude's `Array`).
    Array(Vec<Answer>),
    /// An array of bytes (`Array UInt8`).
    Bytes(Vec<u8>),
}

impl Answer {
    fn nothing() -> Answer {
        Answer::Con("Nothing", 0, Vec::new())
    }

    fn just(a: Answer) -> Answer {
        Answer::Con("Just", 1, vec![a])
    }

    fn str(s: impl Into<Rc<str>>) -> Answer {
        Answer::Str(s.into())
    }

    /// `Ok a`, or `Err` with what went wrong, as text.
    fn result<T>(r: std::io::Result<T>, ok: impl FnOnce(T) -> Answer) -> Answer {
        match r {
            Ok(v) => Answer::Con("Ok", 1, vec![ok(v)]),
            Err(e) => Answer::Con("Err", 0, vec![Answer::str(e.to_string())]),
        }
    }
}

/// The program `Process`'s `spawnCaptured` and `spawnInherited` run: its
/// name, its arguments, the directory it runs in, if one is given, and the
/// variables set for it, each a name and a value. `None` (no operation of
/// the world's) if it is given anything else.
fn command(program: &Arg, args: &Arg, dir: &Arg, vars: &Arg) -> Option<std::process::Command> {
    let (Arg::Str(program), Arg::Seq(args), Arg::Opt(dir), Arg::Seq(vars)) = (program, args, dir, vars) else { return None };
    let mut command = std::process::Command::new(&**program);
    for a in args {
        let Arg::Str(a) = a else { return None };
        command.arg(&**a);
    }
    match dir.as_deref() {
        None => {}
        Some(Arg::Str(dir)) => {
            command.current_dir(&**dir);
        }
        Some(_) => return None,
    }
    for v in vars {
        let Arg::Seq(kv) = v else { return None };
        let [Arg::Str(name), Arg::Str(value)] = kv.as_slice() else { return None };
        command.env(&**name, &**value);
    }
    Some(command)
}

/// An operation that does not give back at all: the program ends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    /// `exit n`
    Exit(i32),
    /// `fail message`, the `Test` effect's
    Failed(String),
    /// The runtime refused the operation, saying why: as an error of the
    /// program's own (dividing by zero) stops it.
    Refused(String),
}

/// The world's side of a running program.
pub struct World {
    live: bool,
    /// what a captured world was given to print, and to print as an error
    output: String,
    errors: String,
    /// what a captured world has to read, line by line
    input: VecDeque<String>,
    /// the state of the random generator
    seed: u64,
    /// the program's command-line arguments
    args: Vec<String>,
}

/// The seed a captured world's randomness starts from.
const TEST_SEED: u64 = 0x5EED_1D71;

impl World {
    /// The standard streams, as the program goes, and randomness seeded from
    /// the clock.
    pub fn live(args: Vec<String>) -> World {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64);
        World { live: true, output: String::new(), errors: String::new(), input: VecDeque::new(), seed: nanos ^ TEST_SEED, args }
    }

    /// Output kept, no input, no arguments, and the same random numbers
    /// every time.
    pub fn captured() -> World {
        World {
            live: false,
            output: String::new(),
            errors: String::new(),
            input: VecDeque::new(),
            seed: TEST_SEED,
            args: Vec::new(),
        }
    }

    /// A captured world with these lines to read.
    pub fn with_input(mut self, lines: &[&str]) -> World {
        self.input = lines.iter().map(|l| l.to_string()).collect();
        self
    }

    /// What a captured world printed; nothing, for a live one.
    pub fn output(&self) -> &str {
        &self.output
    }

    pub fn into_output(self) -> String {
        self.output
    }

    /// What a captured world printed, and printed as errors (standard
    /// error); nothing, for a live one.
    pub fn into_streams(self) -> (String, String) {
        (self.output, self.errors)
    }

    /// `Log`'s line at `level`, as the runtimes write it: a live world
    /// writes it to standard error with the time, if `IDYLL_LOG` lets it;
    /// a captured one keeps it without the time, at `info` and above, so
    /// that a run is the same every time.
    fn log(&mut self, level: i64, message: &str) {
        let threshold = if self.live { log_threshold() } else { 1 };
        if level < threshold {
            return;
        }
        let name = LOG_LEVELS[level.clamp(0, 3) as usize];
        let line = if self.live {
            format!("{} {name} {message}\n", rfc3339(std::time::SystemTime::now()))
        } else {
            format!("{name} {message}\n")
        };
        self.print_error(&line);
    }

    fn print_error(&mut self, s: &str) {
        if self.live {
            let _ = std::io::stdout().flush();
            let mut err = std::io::stderr().lock();
            let _ = err.write_all(s.as_bytes());
            let _ = err.flush();
        } else {
            self.errors.push_str(s);
        }
    }

    fn print(&mut self, s: &str) {
        if self.live {
            let mut out = std::io::stdout().lock();
            let _ = out.write_all(s.as_bytes());
            let _ = out.flush();
        } else {
            self.output.push_str(s);
        }
    }

    fn read_line(&mut self) -> Option<String> {
        if !self.live {
            return self.input.pop_front();
        }
        let mut line = String::new();
        match std::io::stdin().lock().read_line(&mut line) {
            Ok(0) | Err(_) => None,
            Ok(_) => {
                let trimmed = line.trim_end_matches(['\n', '\r']).len();
                line.truncate(trimmed);
                Some(line)
            }
        }
    }

    /// Exactly `n` bytes of input, or `None` if it ends first (what was read
    /// of it gone), as the runtimes' `Console.readExact` does. A captured
    /// world's lines are its input, each with a newline after it.
    fn read_exact(&mut self, n: i64) -> Option<String> {
        let n = usize::try_from(n).unwrap_or(0);
        if self.live {
            use std::io::Read;
            let _ = std::io::stdout().flush();
            let mut bytes = Vec::new();
            let got = std::io::stdin().lock().take(n as u64).read_to_end(&mut bytes);
            return (got.is_ok() && bytes.len() == n).then(|| String::from_utf8_lossy(&bytes).into_owned());
        }
        let mut all: Vec<u8> = Vec::new();
        for line in self.input.drain(..) {
            all.extend_from_slice(line.as_bytes());
            all.push(b'\n');
        }
        if all.len() < n {
            return None;
        }
        let rest = all.split_off(n);
        let rest = String::from_utf8_lossy(&rest).into_owned();
        if let Some(rest) = rest.strip_suffix('\n') {
            self.input = rest.split('\n').map(str::to_string).collect();
        }
        Some(String::from_utf8_lossy(&all).into_owned())
    }

    /// SplitMix64, as the runtimes' `Random` has it.
    fn next_random(&mut self) -> u64 {
        self.seed = self.seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Do the operation `op` with `args`, if it is one of the world's.
    /// `None` if it is not (or is given the wrong arguments), which is a
    /// compiler bug: the type checker lets no other operation get here.
    pub fn perform(&mut self, op: &str, args: &[Arg]) -> Option<Result<Answer, Stop>> {
        use Arg::{Int, Str};
        let unit = |()| Answer::Unit;
        let answer = match (op, args) {
            // Console
            ("writeOutput", [Str(s)]) => {
                self.print(s);
                Answer::Unit
            }
            ("writeError", [Str(s)]) => {
                self.print_error(s);
                Answer::Unit
            }
            ("readLine", [_]) => self.read_line().map_or_else(Answer::nothing, |l| Answer::just(Answer::str(l))),
            ("readExact", [Int(n)]) => self.read_exact(*n).map_or_else(Answer::nothing, |l| Answer::just(Answer::str(l))),
            // Log
            ("logAt", [Int(level), Str(message)]) => {
                self.log(*level, message);
                Answer::Unit
            }
            // Time
            ("now", [_]) => {
                let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
                Answer::Int(since.map_or(0, |d| d.as_millis() as i64))
            }
            ("monotonic", [_]) => Answer::Int(monotonic_nanos() as i64),
            ("sleep", [Int(ms)]) => {
                if let Ok(ms) = u64::try_from(*ms) {
                    std::thread::sleep(std::time::Duration::from_millis(ms));
                }
                Answer::Unit
            }
            // Random
            ("nextInt", [_]) | ("nextSeed", [_]) => Answer::Int(self.next_random() as i64),
            ("intBetween", [Int(lo), Int(hi)]) => {
                // as the native runtime does it, in unsigned arithmetic
                if hi <= lo {
                    Answer::Int(*lo)
                } else {
                    let span = hi.wrapping_sub(*lo) as u64;
                    Answer::Int((*lo as u64).wrapping_add(self.next_random() % span) as i64)
                }
            }
            // Entropy: the operating system's, never the seeded generator's,
            // in a captured world too
            ("secureBytes", [Int(n)]) => match secure_bytes(*n) {
                Ok(bytes) => Answer::Bytes(bytes),
                Err(why) => return Some(Err(Stop::Refused(why))),
            },
            // Process
            ("exit", [Int(code)]) => {
                if self.live {
                    let _ = std::io::stdout().flush();
                }
                return Some(Err(Stop::Exit(i32::try_from(*code).unwrap_or(1))));
            }
            ("currentPid", [_]) => Answer::Int(i64::from(std::process::id())),
            // the reference interpreter's own executable, as Glade answers
            // its own
            ("currentExe", [_]) => Answer::str(std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default()),
            ("currentDir", [_]) => Answer::str(std::env::current_dir().map(|p| p.display().to_string()).unwrap_or_default()),
            ("argv", [_]) => Answer::Array(self.args.iter().map(|a| Answer::str(a.as_str())).collect()),
            ("getEnv", [Str(name)]) => {
                std::env::var(&**name).map_or_else(|_| Answer::nothing(), |v| Answer::just(Answer::str(v)))
            }
            ("setEnv", [Str(name), Str(value)]) => {
                if !name.is_empty() && !name.contains(['=', '\0']) && !value.contains('\0') {
                    std::env::set_var(&**name, &**value);
                }
                Answer::Unit
            }
            ("removeEnv", [Str(name)]) => {
                if !name.is_empty() && !name.contains(['=', '\0']) {
                    std::env::remove_var(&**name);
                }
                Answer::Unit
            }
            ("isTerminal", [Int(fd)]) => {
                use std::io::IsTerminal;
                let fd = *fd;
                Answer::Bool(self.live && match fd {
                    0 => std::io::stdin().is_terminal(),
                    1 => std::io::stdout().is_terminal(),
                    2 => std::io::stderr().is_terminal(),
                    _ => false,
                })
            }
            // Running a program (`Std.Process`), as the runtimes do: its
            // output kept, or written where this program's is
            ("spawnCaptured", [program, args, dir, vars]) => {
                // (its input is empty, as `output` leaves it)
                let mut command = command(program, args, dir, vars)?;
                Answer::result(command.output(), |out| {
                    Answer::Array(vec![
                        Answer::Int(out.status.code().map_or(-1, i64::from)),
                        Answer::str(String::from_utf8_lossy(&out.stdout).into_owned()),
                        Answer::str(String::from_utf8_lossy(&out.stderr).into_owned()),
                    ])
                })
            }
            ("spawnInherited", [program, args, dir, vars]) => {
                let mut command = command(program, args, dir, vars)?;
                if !self.live {
                    // (a captured world keeps what is written, so the program
                    // writes it here too, and reads nothing)
                    command.stdin(std::process::Stdio::null());
                    match command.output() {
                        Ok(out) => {
                            self.print(&String::from_utf8_lossy(&out.stdout));
                            self.print_error(&String::from_utf8_lossy(&out.stderr));
                            Answer::Con("Ok", 1, vec![Answer::Int(out.status.code().map_or(-1, i64::from))])
                        }
                        Err(e) => Answer::Con("Err", 0, vec![Answer::str(e.to_string())]),
                    }
                } else {
                    let _ = std::io::stdout().flush();
                    Answer::result(command.status(), |st| Answer::Int(st.code().map_or(-1, i64::from)))
                }
            }
            // Calling C (`Std.Ffi`), which only Glade and Silo do: here a
            // library is never found, and memory never had
            ("ffiOpen" | "ffiSymbol" | "ffiWriteInts" | "ffiReadInts" | "ffiWriteFloats" | "ffiReadFloats" | "ffiCall", _) => {
                Answer::Con("Err", 0, vec![Answer::str("the reference interpreter calls no C")])
            }
            ("ffiAlloc", _) => Answer::Int(0),
            ("ffiFree", _) => Answer::Unit,
            ("ffiReadText" | "ffiFailure", _) => Answer::str(""),
            // Fs
            ("readToString", [Str(path)]) => Answer::result(std::fs::read_to_string(&**path), Answer::str),
            ("readBytes", [Str(path)]) => Answer::result(std::fs::read(&**path), Answer::Bytes),
            ("writeString", [Str(path), Str(text)]) => Answer::result(std::fs::write(&**path, text.as_bytes()), unit),
            ("writeBytes", [Str(path), Arg::Seq(bytes)]) => {
                let mut out = Vec::with_capacity(bytes.len());
                for b in bytes {
                    let Int(b) = b else { return None };
                    out.push(*b as u8);
                }
                Answer::result(std::fs::write(&**path, out), unit)
            }
            ("appendString", [Str(path), Str(text)]) => {
                let appended = std::fs::OpenOptions::new()
                    .append(true)
                    .create(true)
                    .open(&**path)
                    .and_then(|mut f| f.write_all(text.as_bytes()));
                Answer::result(appended, unit)
            }
            ("removeFile", [Str(path)]) => Answer::result(std::fs::remove_file(&**path), unit),
            ("createDir", [Str(path)]) => Answer::result(std::fs::create_dir(&**path), unit),
            ("createDirAll", [Str(path)]) => Answer::result(std::fs::create_dir_all(&**path), unit),
            ("removeDir", [Str(path)]) => Answer::result(std::fs::remove_dir(&**path), unit),
            ("removeDirAll", [Str(path)]) => Answer::result(std::fs::remove_dir_all(&**path), unit),
            ("rename", [Str(from), Str(to)]) => Answer::result(std::fs::rename(&**from, &**to), unit),
            // how many bytes were copied, as the runtime's Fs.copy answers
            ("copy", [Str(from), Str(to)]) => Answer::result(std::fs::copy(&**from, &**to), |n| Answer::Int(n as i64)),
            ("listDir", [Str(path)]) => {
                let names = std::fs::read_dir(&**path).and_then(|entries| {
                    let mut names = entries
                        .map(|e| e.map(|e| e.file_name().to_string_lossy().into_owned()))
                        .collect::<std::io::Result<Vec<String>>>()?;
                    names.sort();
                    Ok(names)
                });
                Answer::result(names, |names| Answer::Array(names.into_iter().map(Answer::str).collect()))
            }
            ("exists", [Str(path)]) => Answer::Bool(std::path::Path::new(&**path).exists()),
            ("isFile", [Str(path)]) => Answer::Bool(std::path::Path::new(&**path).is_file()),
            ("isDir", [Str(path)]) => Answer::Bool(std::path::Path::new(&**path).is_dir()),
            // a `FileMeta`, its fields in the order the prelude declares them,
            // as the runtimes' `file-meta` has them
            ("metadata", [Str(path)]) => Answer::result(std::fs::metadata(&**path), |md| {
                let modified = md
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_millis() as i64);
                Answer::Con(
                    "FileMeta",
                    0,
                    vec![
                        Answer::Bool(md.is_file()),
                        Answer::Bool(md.is_dir()),
                        Answer::Int(md.len() as i64),
                        Answer::Bool(md.permissions().readonly()),
                        Answer::Int(modified),
                    ],
                )
            }),
            // Test
            ("fail", [Str(message)]) => return Some(Err(Stop::Failed(message.to_string()))),
            // what the prelude's `Abort` does unhandled: the message, as an
            // error, and exit status 1 (on the shared back end, a handler of
            // the front end's over `writeError` and `exit`)
            ("abort", [Str(message)]) => {
                self.print_error(&format!("{message}\n"));
                return Some(Err(Stop::Exit(1)));
            }
            _ => return None,
        };
        Some(Ok(answer))
    }
}

/// The most bytes one `secureBytes` gives, as the runtimes have it: a
/// mebibyte. A key, a nonce or a token is tens of bytes; a count past this is
/// a mistake, and refusing it is better than an allocation that aborts.
pub const SECURE_BYTES_MOST: i64 = 1 << 20;

/// `n` bytes from the operating system's secure generator, or why not, in
/// the runtimes' words: `n` is negative or past [`SECURE_BYTES_MOST`], or the
/// system could not answer. Nothing here is seeded or cached, so no two
/// answers repeat but by chance.
pub fn secure_bytes(n: i64) -> Result<Vec<u8>, String> {
    if n < 0 {
        return Err(format!("Random.secureBytes: a count of bytes cannot be negative, and {n} is"));
    }
    if n > SECURE_BYTES_MOST {
        return Err(format!("Random.secureBytes: {n} bytes is more than one call gives ({SECURE_BYTES_MOST})"));
    }
    let mut out = vec![0u8; n as usize];
    getrandom::getrandom(&mut out)
        .map_err(|e| format!("Random.secureBytes: the operating system's random source failed: {e}"))?;
    Ok(out)
}

/// Nanoseconds since some fixed point in this process's life; only the
/// differences mean anything.
fn monotonic_nanos() -> u128 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_nanos()
}

/// `Log`'s level names, by rank, padded to one width so messages line up.
const LOG_LEVELS: [&str; 4] = ["DEBUG", "INFO ", "WARN ", "ERROR"];

/// The least level a live world writes, as `IDYLL_LOG` names it (`debug`,
/// `info`, `warn`, `error` or `off`), `info` otherwise; read once.
fn log_threshold() -> i64 {
    static AT: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *AT.get_or_init(|| match std::env::var("IDYLL_LOG").ok().map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("debug" | "trace" | "all") => 0,
        Some("warn" | "warning") => 2,
        Some("error") => 3,
        Some("off" | "none") => 4,
        _ => 1,
    })
}

/// `when` in UTC as RFC 3339, to the millisecond, as the runtimes
/// write it: `2026-10-17T19:12:04.512Z`.
fn rfc3339(when: std::time::SystemTime) -> String {
    let since = when.duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let secs = since.as_secs() as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Howard Hinnant's civil_from_days
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z", rem / 3600, rem % 3600 / 60, rem % 60, since.subsec_millis())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_captured_world_keeps_what_is_printed_and_reads_what_it_is_given() {
        let mut w = World::captured().with_input(&["first"]);
        assert_eq!(w.perform("writeOutput", &[Arg::Str("hi\n".into())]), Some(Ok(Answer::Unit)));
        assert_eq!(w.perform("readLine", &[Arg::Int(0)]), Some(Ok(Answer::just(Answer::str("first")))));
        assert_eq!(w.perform("readLine", &[Arg::Int(0)]), Some(Ok(Answer::nothing())));
        assert_eq!(w.output(), "hi\n");
    }

    #[test]
    fn a_captured_worlds_randomness_is_the_same_every_time() {
        let draw = || {
            let mut w = World::captured();
            (0..5).map(|_| w.perform("intBetween", &[Arg::Int(10), Arg::Int(20)])).collect::<Vec<_>>()
        };
        let first = draw();
        assert_eq!(first, draw());
        for a in first {
            let Some(Ok(Answer::Int(n))) = a else { panic!("{a:?}") };
            assert!((10..20).contains(&n));
        }
    }

    #[test]
    fn secure_bytes_are_the_systems_even_in_a_captured_world() {
        let draw = |n: i64| match World::captured().perform("secureBytes", &[Arg::Int(n)]) {
            Some(Ok(Answer::Bytes(b))) => b,
            other => panic!("{other:?}"),
        };
        assert_eq!(draw(0).len(), 0);
        assert_eq!(draw(16).len(), 16);
        assert_eq!(draw(SECURE_BYTES_MOST).len(), SECURE_BYTES_MOST as usize);
        // two captured worlds start their `Random` from one seed, but 32
        // secure bytes agreeing by chance is a 2^-256 event
        assert_ne!(draw(32), draw(32));
    }

    #[test]
    fn a_negative_or_huge_count_of_secure_bytes_is_refused() {
        let refused = |n: i64| matches!(World::captured().perform("secureBytes", &[Arg::Int(n)]), Some(Err(Stop::Refused(_))));
        assert!(refused(-1));
        assert!(refused(i64::MIN));
        assert!(refused(SECURE_BYTES_MOST + 1));
    }

    #[test]
    fn files_can_be_written_read_and_listed() {
        let dir = std::env::temp_dir().join(format!("idyllic-world-{}", std::process::id()));
        let d = |p: &str| Arg::Str(dir.join(p).to_string_lossy().into_owned().into());
        let mut w = World::captured();
        let ok = |a| Some(Ok(Answer::Con("Ok", 1, vec![a])));
        assert_eq!(w.perform("createDirAll", &[d("")]), ok(Answer::Unit));
        assert_eq!(w.perform("writeString", &[d("a.txt"), Arg::Str("one".into())]), ok(Answer::Unit));
        assert_eq!(w.perform("appendString", &[d("a.txt"), Arg::Str(" two".into())]), ok(Answer::Unit));
        assert_eq!(w.perform("readToString", &[d("a.txt")]), ok(Answer::str("one two")));
        assert_eq!(w.perform("listDir", &[d("")]), ok(Answer::Array(vec![Answer::str("a.txt")])));
        // a copy answers how many bytes it copied, as the runtime's
        // `Fs.copy` does
        assert_eq!(w.perform("copy", &[d("a.txt"), d("b.txt")]), ok(Answer::Int(7)));
        assert_eq!(w.perform("readToString", &[d("b.txt")]), ok(Answer::str("one two")));
        assert!(matches!(w.perform("copy", &[d("missing"), d("c.txt")]), Some(Ok(Answer::Con("Err", 0, _)))));
        assert_eq!(w.perform("isFile", &[d("a.txt")]), Some(Ok(Answer::Bool(true))));
        assert!(matches!(w.perform("readToString", &[d("missing")]), Some(Ok(Answer::Con("Err", 0, _)))));
        assert_eq!(w.perform("removeDirAll", &[d("")]), ok(Answer::Unit));
        assert_eq!(w.perform("exists", &[d("")]), Some(Ok(Answer::Bool(false))));
    }

    #[test]
    fn exit_and_fail_stop_the_program() {
        let mut w = World::captured();
        assert_eq!(w.perform("exit", &[Arg::Int(3)]), Some(Err(Stop::Exit(3))));
        assert_eq!(w.perform("fail", &[Arg::Str("no".into())]), Some(Err(Stop::Failed("no".into()))));
        assert_eq!(w.perform("nothing", &[]), None);
    }
}
