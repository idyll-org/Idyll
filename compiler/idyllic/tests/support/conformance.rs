//! The conformance programs of the specification (`spec/conformance/`), and
//! what each says it must come to: its header, read. Shared by the Rust
//! compiler's runner (`tests/spec_conformance.rs`) and IdyllBoot/'s
//! comparisons (`tests/boot.rs`). `spec/conformance/README.md` gives the
//! header's grammar, which [`header`] reads.

use std::path::{Path, PathBuf};

/// Where the compiler refuses a program: a pass of the front end, or, for
/// the checker, what kind of thing it found wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stage {
    Lex,
    Layout,
    Parse,
    Rename,
    Type,
    Grade,
    Effect,
    Termination,
    Coverage,
    Macro,
}

impl Stage {
    pub const ALL: [Stage; 10] = [
        Stage::Lex,
        Stage::Layout,
        Stage::Parse,
        Stage::Rename,
        Stage::Type,
        Stage::Grade,
        Stage::Effect,
        Stage::Termination,
        Stage::Coverage,
        Stage::Macro,
    ];

    /// As a header writes it.
    pub fn name(self) -> &'static str {
        match self {
            Stage::Lex => "lex",
            Stage::Layout => "layout",
            Stage::Parse => "parse",
            Stage::Rename => "rename",
            Stage::Type => "type",
            Stage::Grade => "grade",
            Stage::Effect => "effect",
            Stage::Termination => "termination",
            Stage::Coverage => "coverage",
            Stage::Macro => "macro",
        }
    }

    pub fn named(name: &str) -> Option<Stage> {
        Stage::ALL.into_iter().find(|s| s.name() == name)
    }

    /// Whether it is the checker's: `type`, which names them all, or what
    /// the checker found wrong.
    pub fn checker(self) -> bool {
        matches!(self, Stage::Type | Stage::Grade | Stage::Effect | Stage::Termination | Stage::Coverage)
    }
}

/// What a program must come to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expect {
    /// checks, and its answer, as the REPL shows it, is this: the value
    /// alone (`42`), the value and its type (`42 : Int`), or for a value with
    /// nothing to show, its type alone (`: Int -> Int`)
    Value(String),
    /// checks, and runs, writing exactly these lines to standard output
    Output(Vec<String>),
    /// checks, and runs until an error of its own stops it (dividing by
    /// zero, an index past the end, a failed test); having written these
    /// lines to standard output first, if they are given
    Stop(Option<Vec<String>>),
    /// checks, and runs until it ends itself with `exit` and this status;
    /// having written these lines first, if they are given
    Exit(i32, Option<Vec<String>>),
    /// checks
    Accept,
    /// is refused at compile time; with a stage, there
    Reject(Option<Stage>),
}

/// A program's header, read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    /// what it tests: each `-- spec:` line's text
    pub spec: Vec<String>,
    pub expect: Expect,
    /// the divergences it is known to fail by (`D-7.3`), if any
    pub divergences: Vec<String>,
    /// the divergences are IdyllBoot's alone (`-- divergence: D-10.2 (IdyllBoot)`):
    /// the Rust compiler is held to the program as if it named none
    pub boot_only: bool,
}

/// One conformance program.
pub struct Program {
    /// its path under `spec/conformance/`, with `/`: `07-types/t-app.idl`
    pub name: String,
    /// where it is: what `includeStr` reads beside
    pub path: PathBuf,
    pub source: String,
    /// its header, or what is wrong with it
    pub header: Result<Header, String>,
}

/// The header of a conformance program: the lines it starts with that
/// start with `--`.
pub fn header(source: &str) -> Result<Header, String> {
    let mut spec = Vec::new();
    let mut expect: Option<Expect> = None;
    let mut output: Option<Vec<String>> = None;
    let mut divergences = Vec::new();
    let mut boot_only = false;
    // (a byte order mark, as some editors begin a file with, is no token)
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    for line in source.lines().take_while(|l| l.starts_with("--")) {
        let line = line.trim_end();
        if let Some(rest) = line.strip_prefix("-- spec:") {
            let text = rest.trim();
            if text.is_empty() {
                return Err("`-- spec:` names no section".into());
            }
            spec.push(text.to_string());
        } else if let Some(rest) = line.strip_prefix("-- expect:") {
            if expect.is_some() {
                return Err("more than one `-- expect:` line".into());
            }
            expect = Some(expectation(rest.trim())?);
        } else if let Some(rest) = line.strip_prefix("-- |") {
            let text = match rest.strip_prefix(' ') {
                Some(text) => text,
                None if rest.is_empty() => "",
                None => return Err(format!("an output line is `-- | ` and the line, not `{line}`")),
            };
            output.get_or_insert_with(Vec::new).push(text.to_string());
        } else if let Some(rest) = line.strip_prefix("-- divergence:") {
            let (rest, only) = match rest.trim_end().strip_suffix("(IdyllBoot)") {
                Some(rest) => (rest, true),
                None => (rest, false),
            };
            boot_only |= only;
            let tags: Vec<&str> = rest.split([',', ' ']).filter(|t| !t.is_empty()).collect();
            if tags.is_empty() {
                return Err("`-- divergence:` names no divergence".into());
            }
            for tag in tags {
                if !is_divergence(tag) {
                    return Err(format!("`{tag}` is no divergence: they are written D-N.k"));
                }
                divergences.push(tag.to_string());
            }
        } else if ["-- spec", "-- expect", "-- divergence"].iter().any(|d| line.starts_with(d)) {
            return Err(format!("`{line}`: a header line is `-- spec:`, `-- expect:` or `-- divergence:`, with the colon"));
        }
    }
    if spec.is_empty() {
        return Err("no `-- spec:` line".into());
    }
    let expect = match (expect, output) {
        (None, _) => return Err("no `-- expect:` line".into()),
        (Some(Expect::Output(_)), lines) => Expect::Output(lines.unwrap_or_default()),
        (Some(Expect::Stop(_)), lines) => Expect::Stop(lines),
        (Some(Expect::Exit(code, _)), lines) => Expect::Exit(code, lines),
        (Some(_), Some(_)) => return Err("`-- | ` output lines, but the expectation is not `output`, `stop` or `exit`".into()),
        (Some(e), None) => e,
    };
    Ok(Header { spec, expect, divergences, boot_only })
}

fn expectation(text: &str) -> Result<Expect, String> {
    let (word, rest) = text.split_once(' ').map_or((text, ""), |(w, r)| (w, r.trim()));
    match (word, rest) {
        ("value", "") => Err("`value` and no value".into()),
        ("value", v) => Ok(Expect::Value(v.to_string())),
        ("output", "") => Ok(Expect::Output(Vec::new())),
        ("accept", "") => Ok(Expect::Accept),
        ("stop", "") => Ok(Expect::Stop(None)),
        ("exit", code) => code.parse().map(|c| Expect::Exit(c, None)).map_err(|_| format!("`exit {code}`: an exit status is a number")),
        ("reject", "") => Ok(Expect::Reject(None)),
        ("reject", stage) => Stage::named(stage).map(|s| Expect::Reject(Some(s))).ok_or_else(|| {
            let all: Vec<&str> = Stage::ALL.iter().map(|s| s.name()).collect();
            format!("`{stage}` is no stage: one of {}", all.join(", "))
        }),
        _ => Err(format!("`-- expect: {text}`: an expectation is `value V`, `output`, `stop`, `exit N`, `accept` or `reject [stage]`")),
    }
}

/// `D-N.k`: chapter N's k-th divergence.
fn is_divergence(tag: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    tag.strip_prefix("D-").and_then(|rest| rest.split_once('.')).is_some_and(|(n, k)| digits(n) && digits(k))
}

/// The repository: the nearest directory up from the test's package with
/// the tutorial in it.
fn repository() -> PathBuf {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    here.ancestors().find(|d| d.join("TUTORIAL.md").is_file()).expect("the repository").to_path_buf()
}

/// `spec/conformance/`.
pub fn directory() -> PathBuf {
    repository().join("spec").join("conformance")
}

/// Every conformance program, by name, those whose name contains
/// `IDYLL_SPEC` if it is set.
pub fn programs() -> Vec<Program> {
    let root = directory();
    let mut files = Vec::new();
    collect(&root, &mut files);
    files.sort();
    let only = std::env::var("IDYLL_SPEC").ok().filter(|s| !s.is_empty());
    files
        .into_iter()
        .map(|f| {
            let name = f.strip_prefix(&root).unwrap_or(&f).to_string_lossy().replace('\\', "/");
            let source = std::fs::read_to_string(&f).unwrap_or_else(|e| panic!("{}: {e}", f.display())).replace("\r\n", "\n");
            let header = header(&source);
            Program { name, path: f, source, header }
        })
        .filter(|p| only.as_deref().map_or(true, |o| p.name.contains(o)))
        .collect()
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let path = e.path();
        if path.is_dir() {
            collect(&path, out);
        } else if path.extension().is_some_and(|x| x == "idl") {
            out.push(path);
        }
    }
}
