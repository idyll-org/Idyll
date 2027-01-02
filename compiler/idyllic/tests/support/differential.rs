//! The differential harness: another compiler -- `IdyllBoot/`, the compiler
//! written in Idyll -- run on every program of the corpus, its dumps
//! compared with what this compiler makes of the same programs, written the
//! same way (`tokens`, `parsed`, `renamed` below). Shared by IdyllBoot/'s
//! pass-by-pass tests (`tests/boot.rs`) and by `tests/closing.rs`, which
//! reads the corpus; each declares the `tutorial_examples` module this reads
//! the tutorial with.

use idyllic_lexer::token::Token;
use idyllic_span::LineIndex;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::tutorial_examples;

/// The repository: the nearest directory up from the test's package with
/// the tutorial in it.
pub fn repo() -> PathBuf {
    let here = Path::new(env!("CARGO_MANIFEST_DIR")).canonicalize().expect("the package");
    let found = here.ancestors().find(|d| d.join("TUTORIAL.md").is_file()).expect("the repository").to_path_buf();
    // not Windows' verbatim form (`\\?\C:\..`), in which a `/` written onto
    // the path is no separator, as the compiler compared writes them
    match found.to_string_lossy().strip_prefix(r"\\?\") {
        Some(plain) => PathBuf::from(plain),
        None => found,
    }
}


/// Every program of the corpora, with a name for it; and every
/// `.idl` file of the repository (the standard library, the examples, the
/// benchmarks).
pub fn corpus() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (name, text) in [
        ("handwritten", include_str!("../corpus/handwritten.txt")),
        ("families", include_str!("../corpus/families.txt")),
        ("idioms", include_str!("../corpus/idioms.txt")),
        ("exhaustive", include_str!("../corpus/exhaustive.txt")),
        ("tutorial", include_str!("../corpus/tutorial.txt")),
    ] {
        for (i, src) in text.replace("\r\n", "\n").split("\n%%%\n").enumerate() {
            out.push((format!("{name}-{i:04}"), src.to_string()));
        }
    }
    // every entry of the tutorial's sessions, as the program the session has
    // made by then
    let markdown = include_str!("../../../../TUTORIAL.md").replace("\r\n", "\n");
    let opts = idyllic::pipeline::Options { debug: false, style: idyllic_diagnostics::OutputStyle::PLAIN, live: false };
    let mut session = idyllic::pipeline::Session::default();
    let mut block = 0;
    for ex in tutorial_examples::examples(&markdown) {
        if ex.block != block {
            session.reset();
            block = ex.block;
        }
        let entered = session.enter_in(&ex.source, &opts, idyllic::pipeline::Mode::Lower);
        out.push((format!("tutorial-md-{:04}", ex.line), entered.source));
    }
    let repo = repo();
    let mut files = Vec::new();
    for dir in ["lib", "examples", "bench"] {
        idl_files(&repo.join(dir), &mut files);
    }
    files.sort();
    for f in files {
        let name = f.strip_prefix(&repo).unwrap_or(&f).to_string_lossy().replace(['/', '\\'], "-");
        let text = std::fs::read_to_string(&f).expect("a source file").replace("\r\n", "\n");
        out.push((name.trim_end_matches(".idl").to_string(), text));
    }
    out
}

pub fn idl_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let path = e.path();
        if path.is_dir() {
            // (not what is built, nor `IdyllBoot/vendor/`, packages of their
            // own that are not IdyllBoot/'s modules: IdyllBoot/vendor/README.md)
            if path.file_name().is_some_and(|n| n != "target" && n != "build" && n != "vendor") {
                idl_files(&path, out);
            }
        } else if path.extension().is_some_and(|x| x == "idl") {
            out.push(path);
        }
    }
}

/// What another compiler writes for each program, run as `<exe> <args>
/// <files>` -- IdyllBoot/'s executable, or why there is none: its programs
/// written to files of a directory of the test's own (with `extra` files
/// beside them, which `args` may name), and the compiler run on them a few
/// hundred at a time, its output cut at each `== <file>` line.
pub fn dumps_of(
    exe: Result<PathBuf, String>,
    args: &[&str],
    extra: &[(&str, &str)],
    programs: &[(String, String)],
) -> Result<Vec<String>, String> {
    let exe = exe?;
    // a directory of this call's own: two tests of one run may dump with the
    // same pass at once, and each removes its directory when done
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("idyll-differential-{}-{}-{call}", args[0], std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    for (name, text) in extra {
        std::fs::write(dir.join(name), text).map_err(|e| e.to_string())?;
    }
    let files: Vec<String> = programs
        .iter()
        .map(|(name, src)| {
            let f = format!("{name}.idl");
            std::fs::write(dir.join(&f), src).map(|()| f)
        })
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    // run where the files are, a few hundred at a time: a command line has a
    // length it may not pass. (Checked with a package, in as many batches as
    // are worth it, all at once: the package is checked first in each, which
    // takes a minute, as long as a few hundred programs do. And builds whose
    // derives are run, each of which takes most of a minute, in as many as a
    // machine of CI's has processors.)
    let with = args.contains(&"--with");
    let derive = args[0] == "derive";
    let size = if with {
        files.len().div_ceil((files.len() / 300).clamp(1, 3)).max(1)
    } else if derive {
        files.len().div_ceil(4).max(1)
    } else {
        200
    };
    let run = |batch: &[String]| Command::new(&exe).args(args).args(batch).current_dir(&dir).output().map_err(|e| e.to_string());
    let batches: Vec<&[String]> = files.chunks(size).collect();
    let mut text = String::new();
    for at_once in batches.chunks(if with || derive { 4 } else { 1 }) {
        let outs: Vec<_> = std::thread::scope(|s| {
            let runs: Vec<_> = at_once.iter().map(|batch| s.spawn(|| run(batch))).collect();
            runs.into_iter().map(|r| r.join().expect("a run")).collect()
        });
        for (batch, out) in at_once.iter().zip(outs) {
            let out = out?;
            if !out.status.success() {
                // `IDYLL_DIFFERENTIAL_KEEP` keeps the files, to run the compiler on them again
                if std::env::var_os("IDYLL_DIFFERENTIAL_KEEP").is_none() {
                    let _ = std::fs::remove_dir_all(&dir);
                } else {
                    eprintln!("kept {} (batch {})", dir.display(), batch.join(" ").len());
                }
                // the program it was on: the last one it named
                let stdout = String::from_utf8_lossy(&out.stdout);
                let last = stdout.lines().filter(|l| l.starts_with("== ")).last().unwrap_or("(none)").to_string();
                return Err(format!(
                    "{} failed ({}) on {last}:\n{}",
                    exe.display(),
                    out.status,
                    String::from_utf8_lossy(&out.stderr)
                ));
            }
            text.push_str(&String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"));
        }
    }
    if std::env::var_os("IDYLL_DIFFERENTIAL_KEEP").is_none() {
        let _ = std::fs::remove_dir_all(&dir);
    } else {
        eprintln!("kept {}", dir.display());
    }
    dumps_in(&text, programs)
}

/// The dump of each of `programs` in `text`, what the other compiler wrote.
pub fn dumps_in(text: &str, programs: &[(String, String)]) -> Result<Vec<String>, String> {
    // A program's own text can have `== ` in it, so a dump starts only at the
    // line that names the next program's file.
    let mut parts: Vec<String> = Vec::new();
    for line in text.lines() {
        let next = programs.get(parts.len()).map(|(name, _)| format!("{name}.idl"));
        if line.starts_with("== ") && next.is_some_and(|f| line.ends_with(&f)) {
            parts.push(String::new());
        } else if let Some(part) = parts.last_mut() {
            if !part.is_empty() {
                part.push('\n');
            }
            part.push_str(line);
        }
    }
    if parts.len() != programs.len() {
        return Err(format!("the compiler wrote {} dumps for {} programs", parts.len(), programs.len()));
    }
    Ok(parts)
}

/// Where two dumps first differ, for a report: the line, for a dump of
/// several, or the token.
pub fn first_difference(ours: &str, theirs: &str) -> String {
    if ours.contains('\n') || theirs.contains('\n') {
        let (a, b): (Vec<&str>, Vec<&str>) = (ours.lines().collect(), theirs.lines().collect());
        let at = a.iter().zip(&b).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
        let line = |v: &[&str]| v.get(at).copied().unwrap_or("(nothing)").to_string();
        return format!("at line {at}:\n    here    {}\n    theirs  {}", line(&a), line(&b));
    }
    let (a, b): (Vec<&str>, Vec<&str>) = (ours.split(' ').collect(), theirs.split(' ').collect());
    let at = a.iter().zip(&b).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
    let around = |v: &[&str]| v[at.saturating_sub(4)..(at + 4).min(v.len())].join(" ");
    format!("at token {at}: here `{}`, theirs `{}`", around(&a), around(&b))
}

/// Compare another compiler's dump of each program (`exe`, run as `<exe>
/// <args>`, with `extra` files beside the programs) with this compiler's
/// (`ours`), both put through `canon`. A program the other compiler cannot
/// handle yet, `(unsupported ..)`, is counted, not compared.
pub fn agree_on(
    exe: Result<PathBuf, String>,
    args: &[&str],
    extra: &[(&str, &str)],
    programs: &[(String, String)],
    ours: impl Fn(&str) -> String,
    canon: impl Fn(&str) -> String,
) {
    agree_with(args[0], dumps_of(exe, args, extra, programs), programs, ours, canon)
}

/// [`agree_on`], of dumps the other compiler has made already (or why it has
/// not).
pub fn agree_with(
    pass: &str,
    theirs: Result<Vec<String>, String>,
    programs: &[(String, String)],
    ours: impl Fn(&str) -> String,
    canon: impl Fn(&str) -> String,
) {
    let theirs = match theirs {
        Ok(d) => d,
        // On CI the runtimes are installed, so their absence is a failure,
        // not a reason to compare nothing and pass
        Err(why)
            if why.starts_with("no runtime")
                && (std::env::var_os("CI").is_none() || std::env::var_os("IDYLL_BOOT_SKIP").is_some()) =>
        {
            eprintln!("{why}: nothing was compared");
            return;
        }
        Err(why) => panic!("{why}"),
    };
    // a program that uses what the other compiler does not handle yet is
    // counted, not compared
    let unsupported = theirs.iter().filter(|d| d.starts_with("(unsupported")).count();
    let differ: Vec<String> = programs
        .iter()
        .zip(&theirs)
        .filter(|(_, theirs)| !theirs.starts_with("(unsupported"))
        .filter_map(|((name, src), theirs)| {
            let (ours, theirs) = (canon(&ours(src)), canon(theirs));
            // `IDYLL_DIFFERENTIAL_SHOW=handwritten-0003` shows both dumps of a
            // program (several, separated by commas)
            if std::env::var("IDYLL_DIFFERENTIAL_SHOW").is_ok_and(|v| v.split(',').any(|n| n == name)) {
                eprintln!("--- {name}, {pass}, here:\n{ours}\n--- theirs:\n{theirs}");
            }
            (ours != theirs).then(|| format!("{name}: {}", first_difference(&ours, &theirs)))
        })
        .collect();
    let errors = theirs.iter().filter(|d| *d == "(error)").count();
    let idle = theirs.iter().filter(|d| *d == "(no expression)").count();
    let idle = if idle > 0 { format!(", {idle} with nothing to run") } else { String::new() };
    let unlowered = theirs.iter().filter(|d| d.starts_with("(not lowered")).count();
    let idle = if unlowered > 0 { format!("{idle}, {unlowered} not lowered by either") } else { idle };
    eprintln!("{pass}: {} programs, {errors} of them an error to both, {unsupported} not handled by the other yet{idle}", programs.len());
    assert!(
        differ.is_empty(),
        "{} of {} programs differ:\n{}",
        differ.len(),
        programs.len(),
        differ.iter().take(20).cloned().collect::<Vec<_>>().join("\n")
    );
}

/// What every program is parsed with, on both sides, unless a test says
/// otherwise: not this machine's (`Cfg::host()`), so that what a `@cfg`
/// leaves out is the same wherever the tests run, but IdyllBoot/'s fixed one
/// (`Cfg.fixed`): Linux on x86_64, a debug build on Glade, not a test, no
/// flags. IdyllBoot/ is given it as `--cfg <key>`.
pub fn harness_cfg() -> idyllic_parser::Cfg {
    idyllic_parser::Cfg { os: "linux".to_string(), arch: "x86_64".to_string(), ..idyllic_parser::Cfg::host() }
}

/// `src` parsed, if the lexer, the layout and the parser have nothing to say.
pub fn program(src: &str) -> Option<idyllic_ast::Program> {
    program_cfg(src, &harness_cfg())
}

/// The same, its `@cfg`s tested against `cfg`.
pub fn program_cfg(src: &str, cfg: &idyllic_parser::Cfg) -> Option<idyllic_ast::Program> {
    let lexed = idyllic_lexer::tokenize(src);
    let laid = idyllic_layout::layout(&LineIndex::new(src), &lexed.tokens);
    if !lexed.diagnostics.is_empty() || !laid.errors.is_empty() {
        return None;
    }
    parse_cfg(src, &laid.tokens, cfg).ok()
}

/// What `idyllic_parser::parse` does, with `cfg` rather than the host's.
fn parse_cfg(
    src: &str,
    tokens: &[idyllic_span::Spanned<Token>],
    cfg: &idyllic_parser::Cfg,
) -> Result<idyllic_ast::Program, Vec<idyllic_diagnostics::Diagnostic>> {
    let (fixities, _) = idyllic_parser::fixity::table(&idyllic_parser::fixity::declared(tokens));
    idyllic_parser::parse_file_cfg(0, src.len(), tokens, &fixities, cfg)
}

/// Each `@123` numbered by where its number first appears: `@0`, `@1`, ...
pub fn renumbered(dump: &str) -> String {
    renumbered_by(dump, '@')
}

/// The same, for the numbers after `mark`.
pub fn renumbered_by(dump: &str, mark: char) -> String {
    let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut out = String::with_capacity(dump.len());
    let mut chars = dump.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == mark {
            let mut digits = String::new();
            while let Some(d) = chars.peek().copied().filter(char::is_ascii_digit) {
                digits.push(d);
                chars.next();
            }
            if !digits.is_empty() {
                let n = seen.len();
                out.push_str(&seen.entry(digits).or_insert(n).to_string());
            }
        }
    }
    out
}

/// The tokens this compiler's lexer and layout make of `src`, as IdyllBoot/
/// writes them: each as the text it covers, the virtual ones as «{» «;» «}»,
/// a space between each two.
pub fn tokens(src: &str) -> String {
    let lexed = idyllic_lexer::tokenize(src);
    let laid = idyllic_layout::layout(&LineIndex::new(src), &lexed.tokens);
    laid.tokens
        .iter()
        .map(|t| match t.node {
            Token::VLBrace => "«{»".to_string(),
            Token::VSemi => "«;»".to_string(),
            Token::VRBrace => "«}»".to_string(),
            _ => src[t.span.start..t.span.end].to_string(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The tokens of `src` as the lexer reads them, not laid out: each as the
/// bytes it covers and its kind, `start-stop:Kind`, by the name `IdyllBoot/`'s
/// `Token.Kind` gives it (`IdyllBoot kinds`). Bytes, not text: a newline's
/// text would end the dump's line.
pub fn kinds(src: &str) -> String {
    idyllic_lexer::tokenize(src)
        .tokens
        .iter()
        .map(|t| format!("{}-{}:{}", t.span.start, t.span.end, kind_name(&t.node)))
        .collect::<Vec<_>>()
        .join(" ")
}

/// A token's kind, by the name of `IdyllBoot/`'s `Token.Kind` for it.
pub fn kind_name(t: &Token) -> &'static str {
    match t {
        Token::Error => "Error",
        Token::Newline => "Newline",
        Token::UpperIdent(_) => "Upper",
        Token::QualUpper(_) => "QualUpper",
        Token::QualLower(_) => "QualLower",
        Token::LowerIdent(_) => "Lower",
        Token::OpIdent(_) => "Op",
        Token::BacktickIdent(_) => "Backtick",
        Token::Goal(_) => "Goal",
        Token::ConOpIdent(_) => "ConOp",
        Token::Int(_) => "Int",
        Token::Float(_) => "Float",
        Token::Str(_) => "Str",
        Token::InterpStart(_) => "InterpStart",
        Token::InterpMid(_) => "InterpMid",
        Token::InterpEnd(_) => "InterpEnd",
        Token::Char(_) => "Char",
        Token::LParen => "LParen",
        Token::RParen => "RParen",
        Token::LBrace => "LBrace",
        Token::RBrace => "RBrace",
        Token::LBracket => "LBracket",
        Token::RBracket => "RBracket",
        Token::VLBrace => "VLBrace",
        Token::VRBrace => "VRBrace",
        Token::VSemi => "VSemi",
        Token::Bang => "Bang",
        Token::Hash => "Hash",
        Token::BackSlash => "BackSlash",
        Token::Colon => "Colon",
        Token::Semi => "Semi",
        Token::Comma => "Comma",
        Token::Period => "Period",
        Token::Eq => "Eq",
        Token::LArrow => "LArrow",
        Token::RArrow => "RArrow",
        Token::RFatArrow => "RFatArrow",
        Token::Bar => "Bar",
        Token::Underscore => "Underscore",
        Token::At => "At",
        Token::Infinity => "Infinity",
        Token::Mod => "Mod",
        Token::Module => "Module",
        Token::Use => "Use",
        Token::Data => "Data",
        Token::Codata => "Codata",
        Token::Type => "TypeKeyword",
        Token::Let => "Let",
        Token::In => "In",
        Token::Where => "Where",
        Token::Effect => "Effect",
        Token::Handle => "Handle",
        Token::With => "With",
        Token::Case => "Case",
        Token::Cocase => "Cocase",
        Token::And => "And",
        Token::Or => "Or",
        Token::Of => "Of",
        Token::If => "If",
        Token::Then => "Then",
        Token::Else => "Else",
    }
}

/// What this compiler's parser makes of `src`, written out.
pub fn parsed(src: &str) -> String {
    parsed_cfg(src, &harness_cfg())
}

/// The same, its `@cfg`s tested against `cfg`.
pub fn parsed_cfg(src: &str, cfg: &idyllic_parser::Cfg) -> String {
    let lexed = idyllic_lexer::tokenize(src);
    let laid = idyllic_layout::layout(&LineIndex::new(src), &lexed.tokens);
    if !lexed.diagnostics.is_empty() || !laid.errors.is_empty() {
        return "(error)".to_string();
    }
    match parse_cfg(src, &laid.tokens, cfg) {
        Ok(p) => w::program(&p),
        Err(_) => "(error)".to_string(),
    }
}

pub mod w {
    use idyllic_ast::*;

    fn sx<S: AsRef<str>>(parts: impl IntoIterator<Item = S>) -> String {
        let parts: Vec<String> = parts.into_iter().map(|s| s.as_ref().to_string()).collect();
        format!("({})", parts.join(" "))
    }

    fn opt<T>(m: &Option<T>, f: impl Fn(&T) -> String) -> String {
        m.as_ref().map_or("-".to_string(), f)
    }

    fn flag(yes: &str, b: bool) -> String {
        if b { yes } else { "-" }.to_string()
    }

    /// In quotes, with `\`, `"` and the control characters escaped; any other
    /// byte is itself.
    fn quoted(s: &str) -> String {
        let mut out = vec![b'"'];
        for &b in s.as_bytes() {
            match b {
                b'\\' => out.extend_from_slice(b"\\\\"),
                b'"' => out.extend_from_slice(b"\\\""),
                b'\n' => out.extend_from_slice(b"\\n"),
                b'\t' => out.extend_from_slice(b"\\t"),
                b'\r' => out.extend_from_slice(b"\\r"),
                b if b < 32 || b == 127 => out.extend_from_slice(format!("\\u{{{b:x}}}").as_bytes()),
                b => out.push(b),
            }
        }
        out.push(b'"');
        String::from_utf8(out).expect("escaping keeps UTF-8 whole")
    }

    pub fn literal(l: &Lit) -> String {
        match l {
            Lit::Unit => "(lit ())".into(),
            Lit::Int(n) => format!("(lit {n})"),
            Lit::Bool(b) => format!("(lit {})", if *b { "True" } else { "False" }),
            Lit::Str(s) => format!("(lit {})", quoted(s)),
            Lit::Char(c) => format!("(lit {})", idyllic_ast::show_char(*c)),
            Lit::Float(_) | Lit::Float32(_) | Lit::Word(..) => format!("(lit {l})"),
        }
    }

    fn grade(g: &GradeAnn) -> String {
        sx(["grade".into(), term(&g.subject), opt(&g.in_type, |t| term(t))])
    }

    fn param(p: &Param) -> String {
        sx(["param".into(), p.name.node.clone(), flag("unbox", p.unbox), opt(&p.grade, grade), opt(&p.ty, term)])
    }

    fn fields<T>(fs: &[(Ident, T)], f: impl Fn(&T) -> String) -> Vec<String> {
        fs.iter().map(|(x, e)| sx([x.node.clone(), f(e)])).collect()
    }

    fn with<S: Into<String>>(head: impl IntoIterator<Item = S>, rest: Vec<String>) -> String {
        sx(head.into_iter().map(Into::into).chain(rest))
    }

    pub fn term(t: &LTerm) -> String {
        match &t.node {
            Term::Type => "Type".into(),
            Term::Var(x) => x.node.clone(),
            Term::Lit(l) => literal(l),
            Term::Pi(x, icit, g, dom, cod) => sx([
                "pi".into(),
                opt(x, |x| x.node.clone()),
                match icit {
                    Icit::Explicit => "e",
                    Icit::Implicit => "i",
                    Icit::Auto => "a",
                }
                .into(),
                opt(g, grade),
                term(dom),
                term(cod),
            ]),
            Term::Lam(p, body) => sx(["lam".into(), param(&p.node), term(body)]),
            Term::App(f, a) => sx(["app".into(), term(f), term(a)]),
            Term::ImplicitApp(f, a) => sx(["iapp".into(), term(f), term(a)]),
            Term::AutoApp(f, a) => sx(["aapp".into(), term(f), term(a)]),
            Term::Resolved(u, x) => format!("{x}@{u}"),
            Term::RecordOf(r, args, fields, me) => with(
                ["recordof".to_string(), r.node.clone(), sx(args.iter().map(term)), me.node.clone()],
                fields.iter().map(|(f, e)| sx([f.node.clone(), term(e)])).collect(),
            ),
            Term::Search => "search".into(),
            Term::Equations(eqs) => with(["equations"], eqs.iter().map(|(ps, r)| sx([sx(ps.iter().map(pat)), rhs(r)])).collect()),
            Term::Ann(e, ty) => sx(["ann".into(), term(e), term(ty)]),
            Term::Hole => "_".into(),
            Term::Goal(n) => format!("?{n}"),
            Term::BoxIntro(e) => sx(["box".into(), term(e)]),
            Term::Inf => "inf".into(),
            Term::Range(a, b) => sx(["range".into(), term(a), term(b)]),
            Term::LetBox(x, e, body) => sx(["letbox".into(), x.node.clone(), term(e), term(body)]),
            // (with the names `@terminating` is on only where there are
            // any: IdyllBoot writes no such list)
            Term::Let(ds, vouched, body) if vouched.is_empty() => sx(["let".into(), sx(ds.iter().map(decl)), term(body)]),
            Term::Let(ds, vouched, body) => sx([
                "let".into(),
                sx(ds.iter().map(decl)),
                sx(std::iter::once("terminating".to_string()).chain(vouched.iter().map(|x| x.node.clone()))),
                term(body),
            ]),
            Term::Case(e, alts) => with(["case".to_string(), term(e)], alts.iter().map(alt).collect()),
            Term::Eff(b, e) => sx(["eff".into(), term(b), term(e)]),
            Term::Row(ls, tail) => sx(["row".into(), sx(ls.iter().map(term)), opt(tail, |t| term(t))]),
            Term::Handle(e, cs) => with(["handle".to_string(), term(e)], cs.iter().map(clause).collect()),
            Term::Seq(es) => with(["seq"], es.iter().map(term).collect()),
            Term::ArrayLit(es) => with(["array"], es.iter().map(term).collect()),
            Term::RecordLit(r, fs) => with(["record".to_string(), r.node.clone()], fields(fs, term)),
            Term::Proj(e, f) => sx(["proj".into(), term(e), f.node.clone()]),
            Term::Update(e, fs) => with(["update".to_string(), term(e)], fields(fs, term)),
            Term::Cocase(alts) => with(
                ["cocase"],
                alts.iter().map(|a| sx([a.dtor.node.clone(), sx(a.pats.iter().map(pat)), rhs(&a.rhs)])).collect(),
            ),
        }
    }

    fn pat(p: &LPat) -> String {
        match &p.node {
            Pat::Bind(x) => param(x),
            Pat::Wild => "_".into(),
            Pat::Lit(l) => literal(l),
            Pat::Con(c, ps) => with(["con".to_string(), c.node.clone()], ps.iter().map(pat).collect()),
            Pat::As(x, q) => sx(["as".into(), x.node.clone(), pat(q)]),
            Pat::Dot(e) => sx(["dot".into(), term(e)]),
            Pat::Seq(ps) => with(["pseq"], ps.iter().map(pat).collect()),
            Pat::Record(r, fs) => with(["precord".to_string(), r.node.clone()], fields(fs, pat)),
            Pat::Implicit(i, q) => sx(["pimplicit".into(), icit(*i).into(), pat(q)]),
            Pat::Proj(d) => sx(["pproj".into(), d.node.clone()]),
        }
    }

    pub fn icit(icit: Icit) -> &'static str {
        match icit {
            Icit::Explicit => "e",
            Icit::Implicit => "i",
            Icit::Auto => "a",
        }
    }

    fn rhs(r: &Rhs) -> String {
        match r {
            Rhs::Plain(e) => sx(["=".into(), term(e)]),
            Rhs::Guarded(gs) => with(["guards"], gs.iter().map(|(c, e)| sx([term(c), term(e)])).collect()),
            Rhs::Impossible => "impossible".into(),
            // `(with e (wclause ... p rhs) (wclause (f ps) p rhs))`
            Rhs::With(e, clauses) => {
                let clause = |c: &idyllic_ast::WithClause| {
                    let lhs = match &c.lhs {
                        None => "...".to_string(),
                        Some((f, ps)) => sx([f.node.clone(), sx(ps.iter().map(pat))]),
                    };
                    sx(["wclause".into(), lhs, pat(&c.with), rhs(&c.rhs)])
                };
                with(["with".to_string(), term(e)], clauses.iter().map(|c| clause(&c.node)).collect())
            }
        }
    }

    fn alt(a: &Alt) -> String {
        sx(["alt".into(), pat(&a.pat), rhs(&a.rhs)])
    }

    fn clause(c: &HandleClause) -> String {
        sx(["clause".into(), c.op.node.clone(), sx(c.params.iter().map(|p| param(&p.node))), term(&c.body)])
    }

    fn decl(d: &LDecl) -> String {
        match &d.node {
            Decl::Sig(f, ty) => sx(["sig".into(), f.node.clone(), term(ty)]),
            Decl::Def(f, ps, ty, r) => {
                sx(["def".into(), f.node.clone(), sx(ps.iter().map(pat)), opt(ty, term), rhs(r)])
            }
            Decl::Native(f, ty) => sx(["native".into(), f.node.clone(), term(ty)]),
        }
    }

    fn visibility(v: Visibility) -> String {
        match v {
            Visibility::Private => "private",
            Visibility::Super => "super",
            Visibility::Package => "package",
            Visibility::Public => "public",
        }
        .into()
    }

    fn type_param((x, k): &(Ident, Option<LTerm>)) -> String {
        sx([x.node.clone(), opt(k, term)])
    }

    fn data(d: &Data) -> String {
        let ctor = |(name, c): &(Ident, Ctor)| match c {
            Ctor::Fields(ts) => sx([name.node.clone(), with(["fields"], ts.iter().map(term).collect())]),
            Ctor::Sig(ty) => sx([name.node.clone(), sx(["sig".into(), term(ty)])]),
        };
        sx([
            "data".into(),
            d.name.node.clone(),
            sx(d.params.iter().map(type_param)),
            opt(&d.kind, term),
            sx(d.ctors.iter().map(ctor)),
            opt(&d.seq, |s| sx(["seq".into(), s.nil.node.clone(), s.cons.node.clone()])),
            visibility(d.visibility),
            opt(&d.fields, |fs| sx(fs.iter().map(|f| f.node.clone()))),
            flag("trait", d.is_trait),
            sx(d.defaults.iter().map(|(m, name, function)| sx([m.node.clone(), name.clone(), flag("function", *function)]))),
        ])
    }

    fn effect(e: &EffectDecl) -> String {
        let op = |o: &OpSig| sx(["op".into(), o.name.node.clone(), flag("many", o.many), term(&o.ty)]);
        sx([
            "effect".into(),
            e.name.node.clone(),
            sx(e.params.iter().map(type_param)),
            sx(e.ops.iter().map(op)),
            visibility(e.visibility),
        ])
    }

    fn use_decl(u: &Use) -> String {
        sx([
            "use".into(),
            flag("pub", u.public),
            sx(u.path.iter().map(|x| x.node.clone())),
            flag("glob", u.glob),
            opt(&u.alias, |a| a.node.clone()),
            opt(&u.names, |ns| sx(ns.iter().map(|x| x.node.clone()))),
        ])
    }

    /// A line for each part: whether it is linear, then its uses, data types,
    /// effects, declarations, visibilities, `@terminating`s, hints,
    /// `@match_pattern`s and body.
    pub fn program(p: &Program) -> String {
        let mut lines = vec![sx(["linear", if p.linear { "true" } else { "false" }])];
        lines.extend(p.uses.iter().map(|u| use_decl(&u.node)));
        lines.extend(p.datas.iter().map(|d| data(&d.node)));
        lines.extend(p.effects.iter().map(|e| effect(&e.node)));
        lines.extend(p.decls.iter().map(decl));
        lines.extend(p.visibility.iter().map(|(x, v)| sx(["vis".into(), x.node.clone(), visibility(*v)])));
        lines.extend(p.terminating.iter().map(|x| sx(["terminating".into(), x.node.clone()])));
        lines.extend(p.hints.iter().map(|x| sx(["hint".into(), x.node.clone()])));
        lines.extend(p.match_patterns.iter().map(|x| sx(["match_pattern".into(), x.node.clone()])));
        lines.extend(p.body.iter().map(|e| sx(["body".into(), term(e)])));
        // a module inside the file, its own program indented under it
        for (name, inner) in &p.modules {
            lines.push(sx(["module".into(), name.node.clone()]));
            lines.extend(program(inner).lines().map(|l| format!("  {l}")));
        }
        lines.join("\n")
    }
}

// --- the rename, written out --------------------------------------------------
//
// As IdyllBoot/'s `Hir.idl` writes it: the program's own part of the module, a line
// for each declaration, every name `text@unique`. `renumbered` then numbers
// the uniques in the order they first appear, on both sides, so that what is
// compared is which use is of which binder, not how each renamer counts.

/// Where a program is read as from: what its `@cfg`s are tested against,
/// and the directory its file is in, which `includeStr` reads beside
/// (`ModuleSource.dir`; none, as the harness's programs have, reads from
/// where the test runs). IdyllBoot/ is given them as `--cfg` and `--dir`.
#[derive(Clone)]
pub struct Reading {
    pub cfg: idyllic_parser::Cfg,
    pub dir: Option<PathBuf>,
}

impl Default for Reading {
    fn default() -> Reading {
        Reading { cfg: harness_cfg(), dir: None }
    }
}

impl Reading {
    /// The arguments that tell IdyllBoot/ the same, after the pass.
    pub fn args(&self) -> Vec<String> {
        let mut args = vec!["--cfg".to_string(), self.cfg.key()];
        if let Some(dir) = &self.dir {
            args.extend(["--dir".to_string(), dir.to_string_lossy().into_owned()]);
        }
        args
    }

    /// `src` renamed as the root of package `Main`, which depends on Std
    /// (whose prelude is in its scope) as every program does.
    fn rename(&self, p: &idyllic_ast::Program) -> idyllic_rename::RenameResult {
        let std = std_package();
        let source = idyllic_rename::ModuleSource { path: Vec::new(), program: p, dir: self.dir.as_deref() };
        idyllic_rename::rename_package("Main", &[source], &[("Std", &std.names)], after(&[&*std]), false)
    }
}

/// What this compiler's renamer makes of `src`, written out.
pub fn renamed(src: &str) -> String {
    renamed_in(&Reading::default(), src)
}

/// The same, read as from `from`.
pub fn renamed_in(from: &Reading, src: &str) -> String {
    let Some(p) = program_cfg(src, &from.cfg) else { return "(error)".to_string() };
    let result = from.rename(&p);
    if !result.errors.is_empty() {
        return "(error)".to_string();
    }
    h::module(&result.module)
}

/// The names a package of `modules` (each with its path in it) called `name`,
/// depending on nothing, gives, read with `cfg`.
pub fn package_names(name: &str, modules: &[(Vec<String>, String)], cfg: &idyllic_parser::Cfg) -> idyllic_hir::PackageNames {
    let programs: Vec<idyllic_ast::Program> = modules.iter().map(|(_, text)| program_cfg(text, cfg).expect("a module parses")).collect();
    let sources: Vec<idyllic_rename::ModuleSource<'_>> =
        modules.iter().zip(&programs).map(|((path, _), p)| idyllic_rename::ModuleSource { path: path.clone(), program: p, dir: None }).collect();
    let result = idyllic_rename::rename_package(name, &sources, &[], idyllic_builtins::FIRST_USER_UNIQUE, false);
    assert!(result.errors.is_empty(), "{name} does not rename");
    result.module.names
}

/// `src` renamed after a Std that gives `std`'s names, read with `cfg`, and
/// written out as [`renamed`] writes it.
pub fn renamed_after(std: &idyllic_hir::PackageNames, cfg: &idyllic_parser::Cfg, src: &str) -> String {
    let Some(p) = program_cfg(src, cfg) else { return "(error)".to_string() };
    let source = idyllic_rename::ModuleSource { path: Vec::new(), program: &p, dir: None };
    // (its uniques after any such package's)
    let result = idyllic_rename::rename_package("Main", &[source], &[("Std", std)], idyllic_builtins::FIRST_USER_UNIQUE + 1000, false);
    if !result.errors.is_empty() {
        return "(error)".to_string();
    }
    h::module(&result.module)
}

/// What this compiler makes of `src`, renamed and then put in dependency
/// order (`idyllic-scc`), written out with its groups.
pub fn scced(src: &str) -> String {
    scced_in(&Reading::default(), src)
}

/// The same, read as from `from`.
pub fn scced_in(from: &Reading, src: &str) -> String {
    let Some(p) = program_cfg(src, &from.cfg) else { return "(error)".to_string() };
    let result = from.rename(&p);
    if !result.errors.is_empty() {
        return "(error)".to_string();
    }
    h::ordered(&idyllic_scc::scc_module(result.module))
}

// --- the types, written out ---------------------------------------------------
//
// As front/'s `Check.mw` wrote them, and IdyllBoot/'s `Check.idl` does: a line
// each, sorted, for each of the program's declarations with its type (`name :
// type`), the type of its expression (`body : type`), and each error, by the
// name of its kind (`error: Mismatch`). Metavariables are numbered by first
// appearance on both sides (`renumbered_by(d, '?')`).

/// What this compiler's checker makes of `src`, written out: checked with
/// Std ([`std_package`]) as its dependency, as the driver checks a program.
pub fn typed(src: &str) -> String {
    typed_in(&Reading::default(), src)
}

/// The same, read as from `from`.
pub fn typed_in(from: &Reading, src: &str) -> String {
    let Some(p) = program_cfg(src, &from.cfg) else { return "(error)".to_string() };
    checked_after(from.rename(&p), false, &[&*std_package()]).map_or_else(|| "(error)".to_string(), |c| checked_dump(&c))
}

/// What has been renamed, checked against `deps`, or `None` if it did not
/// rename. (Put in order again if a search took a hint before it was
/// checked, as the pipeline does.)
fn checked_after(
    renamed: idyllic_rename::RenameResult,
    entry: bool,
    deps: &[&idyllic_typecheck::packages::CompiledPackage],
) -> Option<idyllic_typecheck::TypeCheckResult> {
    if !renamed.errors.is_empty() {
        return None;
    }
    let node_count = renamed.spans.len();
    let check = |module: &idyllic_hir::Module| idyllic_typecheck::check_module(module, node_count, entry, deps);
    Some(idyllic::pipeline::ordered_and_checked(renamed.module, |_| (), check, None).checked)
}

/// The first unique a program that depends on `deps` may take.
fn after(deps: &[&idyllic_typecheck::packages::CompiledPackage]) -> usize {
    deps.iter().map(|d| d.uniques.end).fold(idyllic_builtins::FIRST_USER_UNIQUE, usize::max)
}

/// Std's modules (`idyllic::stdlib::MODULES`), each with its path in the
/// package (the root's empty): the root first, then each after those it
/// uses, as the driver's parts have them (`idyllic::parts`), so that a
/// module's instances are there for the searches of the modules that use it.
pub fn std_modules() -> Vec<(Vec<String>, String)> {
    let modules: Vec<(Vec<String>, String)> = idyllic::stdlib::MODULES
        .iter()
        .map(|(path, text)| {
            let path = if path.is_empty() { Vec::new() } else { path.split('.').map(String::from).collect() };
            (path, text.replace("\r\n", "\n"))
        })
        .collect();
    let paths: Vec<Vec<String>> = modules.iter().map(|(p, _)| p.clone()).collect();
    let texts: Vec<&str> = modules.iter().map(|(_, t)| t.as_str()).collect();
    let parts = idyllic::parts::parts("Std", &paths, &texts);
    let order = std::iter::once(0).chain(parts.iter().flat_map(|p| p.modules.iter().copied()).filter(|&m| m != 0));
    order.map(|m| modules[m].clone()).collect()
}

/// Std checked whole, as one package called `Std` that depends on nothing:
/// every module renamed together, in [`std_modules`]'s order, and checked.
/// What the harness checks a program that uses Std against. (The driver
/// checks Std in parts, with macros run, and merges them: what a dependent
/// is checked against is the same interface.) Read with the platform alone,
/// as the driver reads Std (`Cfg::platform`), as IdyllBoot/ reads a package
/// named `Std`.
pub fn std_checked() -> Option<idyllic_typecheck::TypeCheckResult> {
    let modules = std_modules();
    let platform = harness_cfg().platform();
    let programs: Vec<idyllic_ast::Program> = modules.iter().map(|(_, text)| program_cfg(text, &platform)).collect::<Option<_>>()?;
    let sources: Vec<idyllic_rename::ModuleSource<'_>> =
        modules.iter().zip(&programs).map(|((path, _), p)| idyllic_rename::ModuleSource { path: path.clone(), program: p, dir: None }).collect();
    checked_after(idyllic_rename::rename_package("Std", &sources, &[], idyllic_builtins::FIRST_USER_UNIQUE, false), false, &[])
}

/// A package of the files given, each module with its path in the package
/// (the root's empty, first), its file, and that file's text, read with
/// `cfg`: renamed together, each beside its own file (`module_dir`), and
/// checked, written out as [`typed`] writes a program. What IdyllBoot/'s
/// `package` makes of a manifest that names those files.
pub fn typed_package(
    name: &str,
    modules: &[(Vec<String>, PathBuf, String)],
    cfg: &idyllic_parser::Cfg,
) -> String {
    let Some(programs) = modules.iter().map(|(_, _, text)| program_cfg(text, cfg)).collect::<Option<Vec<_>>>() else {
        return "(error)".to_string();
    };
    let sources: Vec<idyllic_rename::ModuleSource<'_>> = modules
        .iter()
        .zip(&programs)
        .map(|((path, file, _), p)| idyllic_rename::ModuleSource {
            path: path.clone(),
            program: p,
            dir: file.parent().filter(|d| !d.as_os_str().is_empty()),
        })
        .collect();
    let std = std_package();
    let renamed = idyllic_rename::rename_package(name, &sources, &[("Std", &std.names)], after(&[&*std]), false);
    checked_after(renamed, false, &[&*std]).map_or_else(|| "(error)".to_string(), |c| checked_dump(&c))
}

/// A package of `modules` (each with its path in it, the root's empty and
/// first) called `name`, depending on Std, renamed together and checked
/// as [`std_checked`] checks Std, and compiled: its interface, for
/// [`typed_with`]. `None` if it does not rename. What IdyllBoot/'s `types
/// --with` makes of a manifest that names those modules
/// ([`manifest`]).
pub fn package_compiled(
    name: &str,
    modules: &[(Vec<String>, String)],
) -> Option<idyllic_typecheck::packages::CompiledPackage> {
    let programs: Vec<idyllic_ast::Program> = modules.iter().map(|(_, text)| program(text)).collect::<Option<_>>()?;
    let sources: Vec<idyllic_rename::ModuleSource<'_>> =
        modules.iter().zip(&programs).map(|((path, _), p)| idyllic_rename::ModuleSource { path: path.clone(), program: p, dir: None }).collect();
    let std = std_package();
    let renamed = idyllic_rename::rename_package(name, &sources, &[("Std", &std.names)], after(&[&*std]), false);
    checked_after(renamed, false, &[&*std])?.compiled
}

/// `src` checked as [`typed`] checks it, but with the package `dep` (as
/// [`package_compiled`] compiled it, and called `name`) as a dependency
/// beside Std.
pub fn typed_with(name: &str, dep: &idyllic_typecheck::packages::CompiledPackage, src: &str) -> String {
    let Some(p) = program(src) else { return "(error)".to_string() };
    let std = std_package();
    let deps = [&*std, dep];
    let source = idyllic_rename::ModuleSource { path: Vec::new(), program: &p, dir: None };
    let renamed = idyllic_rename::rename_package("Main", &[source], &[("Std", &std.names), (name, &dep.names)], after(&deps), false);
    checked_after(renamed, false, &deps).map_or_else(|| "(error)".to_string(), |c| checked_dump(&c))
}

/// What [`std_checked`] compiled Std to, once a thread: its interface, for
/// its dependents.
pub fn std_package() -> std::rc::Rc<idyllic_typecheck::packages::CompiledPackage> {
    std::thread_local! {
        static STD: std::cell::OnceCell<std::rc::Rc<idyllic_typecheck::packages::CompiledPackage>> = const { std::cell::OnceCell::new() };
    }
    STD.with(|cell| cell.get_or_init(|| std::rc::Rc::new(std_checked().and_then(|c| c.compiled).expect("Std checks"))).clone())
}

/// Std checked whole ([`std_checked`]), written out as [`typed`] writes a
/// program.
pub fn typed_std_package() -> String {
    match std_checked() {
        Some(checked) => checked_dump(&checked),
        None => "(error)".to_string(),
    }
}

/// The manifest IdyllBoot/ reads a package from (`IdyllBoot package`, `types
/// --with`): its name on the first line, then each module's path (`-` for
/// the root) and file, a line each; and the files, named after the paths.
pub fn manifest(name: &str, modules: &[(Vec<String>, String)]) -> (String, Vec<(String, String)>) {
    let mut text = format!("{name}\n");
    let mut files = Vec::new();
    for (path, src) in modules {
        let shown = if path.is_empty() { "-".to_string() } else { path.join(".") };
        let file = format!("_{name}-{shown}.idl");
        text.push_str(&format!("{shown} {file}\n"));
        files.push((file, src.clone()));
    }
    (text, files)
}

/// `src` checked as `typed` checks it, but as a module of a package called
/// Std, the one package that may declare natives (`MArray` and its
/// operations, say).
pub fn typed_std(src: &str) -> String {
    let Some(p) = program(src) else { return "(error)".to_string() };
    let std = std_package();
    let source = idyllic_rename::ModuleSource { path: Vec::new(), program: &p, dir: None };
    let renamed = idyllic_rename::rename_package("Std", &[source], &[("Std", &std.names)], after(&[&*std]), false);
    checked_after(renamed, false, &[&*std]).map_or_else(|| "(error)".to_string(), |c| checked_dump(&c))
}

/// A checked module written out: its own declarations with their types, its
/// expression's type, and its errors by kind, a line each, sorted.
pub fn checked_dump(checked: &idyllic_typecheck::TypeCheckResult) -> String {
    let mut lines: Vec<String> =
        checked.catalog.iter().map(|d| format!("{} : {}", d.name, d.ty)).collect();
    lines.extend(checked.body_type.iter().map(|ty| format!("body : {ty}")));
    for e in &checked.errors {
        let kind = format!("{:?}", e.kind);
        let name = kind.split(|c: char| !c.is_alphanumeric()).next().unwrap_or("").to_string();
        lines.push(format!("error: {name}"));
    }
    lines.sort();
    lines.join("\n")
}

pub mod h {
    use idyllic_hir::*;

    std::thread_local! {
        /// the module's overloaded names, by node, while it is written out:
        /// each as IdyllBoot/'s HIR has it, `(overload x@u x@v)`
        static OVERLOADS: std::cell::RefCell<std::collections::HashMap<NodeId, Vec<usize>>> = Default::default();
    }

    /// The name at `node`, with every meaning it has there.
    fn ident_at(node: NodeId, x: &Ident) -> String {
        match OVERLOADS.with(|o| o.borrow().get(&node).cloned()) {
            Some(us) => sx(std::iter::once("overload".to_string()).chain(us.iter().map(|u| format!("{}@{u}", x.text)))),
            None => ident(x),
        }
    }

    fn sx<S: AsRef<str>>(parts: impl IntoIterator<Item = S>) -> String {
        let parts: Vec<String> = parts.into_iter().map(|s| s.as_ref().to_string()).collect();
        format!("({})", parts.join(" "))
    }

    fn opt<T>(m: &Option<T>, f: impl Fn(&T) -> String) -> String {
        m.as_ref().map_or("-".to_string(), f)
    }

    fn flag(yes: &str, b: bool) -> String {
        if b { yes } else { "-" }.to_string()
    }

    fn with<S: Into<String>>(head: impl IntoIterator<Item = S>, rest: Vec<String>) -> String {
        sx(head.into_iter().map(Into::into).chain(rest))
    }

    fn ident(x: &Ident) -> String {
        match x.unique {
            Some(u) => format!("{}@{u}", x.text),
            None => format!("{}@?", x.text),
        }
    }

    fn grade(g: &GradeAnn) -> String {
        sx(["grade".into(), term(&g.subject), opt(&g.in_type, |t| term(t))])
    }

    fn term(t: &Term) -> String {
        match &t.kind {
            TermKind::Type => "Type".into(),
            TermKind::Var(x) => ident_at(t.id, x),
            TermKind::Lit(l) => super::w::literal(l),
            TermKind::Pi(x, icit, g, dom, cod) => sx([
                "pi".into(),
                opt(x, ident),
                match icit {
                    Icit::Explicit => "e",
                    Icit::Implicit => "i",
                    Icit::Auto => "a",
                }
                .into(),
                opt(g, grade),
                term(dom),
                term(cod),
            ]),
            TermKind::Lam(x, g, ty, body) => sx(["lam".into(), ident(x), opt(g, grade), opt(ty, |t| term(t)), term(body)]),
            TermKind::App(f, a) => sx(["app".into(), term(f), term(a)]),
            TermKind::ImplicitApp(f, a) => sx(["iapp".into(), term(f), term(a)]),
            TermKind::AutoApp(f, a) => sx(["aapp".into(), term(f), term(a)]),
            TermKind::Search => "search".into(),
            TermKind::Ann(e, ty) => sx(["ann".into(), term(e), term(ty)]),
            TermKind::Hole => "_".into(),
            TermKind::Goal(n) => format!("?{n}"),
            TermKind::BoxIntro(e) => sx(["box".into(), term(e)]),
            TermKind::Inf => "inf".into(),
            TermKind::Range(a, b) => sx(["range".into(), term(a), term(b)]),
            TermKind::LetBox(x, e, body) => sx(["letbox".into(), ident(x), term(e), term(body)]),
            TermKind::Let(gs, body) => sx(["let".into(), sx(gs.iter().map(group)), term(body)]),
            TermKind::Case(e, cs) => with(["case".to_string(), term(e)], cs.iter().map(clause).collect()),
            TermKind::Match(cs) => with(["match"], cs.iter().map(clause).collect()),
            TermKind::Omitted => "?".into(),
            TermKind::Eff(b, e) => sx(["eff".into(), term(b), term(e)]),
            TermKind::Row(ls, tail) => sx(["row".into(), sx(ls.iter().map(term)), opt(tail, |t| term(t))]),
            TermKind::Handle(e, cs) => with(["handle".to_string(), term(e)], cs.iter().map(handle_clause).collect()),
            TermKind::SeqNil => "nil".into(),
            TermKind::SeqCons(h, tl) => sx(["cons".into(), term(h), term(tl)]),
            TermKind::ArrayLit(es) => with(["array"], es.iter().map(term).collect()),
            TermKind::Update(e, alts) => {
                with(["update".to_string(), term(e)], alts.iter().map(|(r, alt)| sx([ident(r), term(alt)])).collect())
            }
        }
    }

    fn handle_clause(c: &HandleClause) -> String {
        let param = |p: &ClauseParam| sx([ident(&p.name), opt(&p.grade, grade), opt(&p.ty, |t| term(t))]);
        sx(["clause".into(), opt(&c.op, ident), sx(c.params.iter().map(param)), term(&c.body)])
    }

    fn clause(c: &Clause) -> String {
        sx(["clause".into(), sx(c.pats.iter().map(pattern)), rhs(&c.rhs)])
    }

    fn rhs(r: &Rhs) -> String {
        match r {
            Rhs::Plain(e) => sx(["=".into(), term(e)]),
            Rhs::Guarded(gs) => with(["guards"], gs.iter().map(|(c, e)| sx([term(c), term(e)])).collect()),
            Rhs::Impossible => "impossible".into(),
            // `(with e clause..)`, each clause's patterns all of them
            Rhs::With(e, clauses) => with(["with".to_string(), term(e)], clauses.iter().map(clause).collect()),
        }
    }

    fn pattern(p: &Pattern) -> String {
        match &p.kind {
            PatKind::Var(x) => ident(x),
            PatKind::Wild => "_".into(),
            PatKind::Lit(l) => super::w::literal(l),
            PatKind::Con(c, ps) => with(["con".to_string(), ident_at(p.id, c)], ps.iter().map(pattern).collect()),
            PatKind::As(x, q) => sx(["as".into(), ident(x), pattern(q)]),
            PatKind::Dot(e) => sx(["dot".into(), term(e)]),
            PatKind::SeqNil => "pnil".into(),
            PatKind::SeqCons(ps) => with(["pcons"], ps.iter().map(pattern).collect()),
            PatKind::Implicit(icit, q) => sx(["pimplicit".into(), super::w::icit(*icit).into(), pattern(q)]),
            PatKind::Proj(d) => sx(["pproj".into(), ident_at(p.id, d)]),
        }
    }

    fn bind(b: &Bind, terminating: &std::collections::HashSet<usize>, hints: &std::collections::HashSet<usize>) -> String {
        let vouched = b.name.unique.is_some_and(|u| terminating.contains(&u));
        let hinted = b.name.unique.is_some_and(|u| hints.contains(&u));
        sx([
            "bind".into(),
            ident(&b.name),
            opt(&b.ty, term),
            term(&b.rhs),
            flag("linear", b.linear),
            flag("terminating", vouched),
            flag("hint", hinted),
        ])
    }

    fn group(g: &BindGroup) -> String {
        let none = Default::default();
        match g {
            BindGroup::NonRec(b) => sx(["nonrec".into(), bind(b, &none, &none)]),
            BindGroup::Rec(bs) => with(["rec"], bs.iter().map(|b| bind(b, &none, &none)).collect()),
        }
    }

    fn type_param((x, k): &(Ident, Option<Term>)) -> String {
        sx([ident(x), opt(k, term)])
    }

    fn data(d: &DataDecl) -> String {
        let ctor = |c: &CtorDecl| match &c.shape {
            CtorShape::Fields(ts) => sx([ident(&c.name), with(["fields"], ts.iter().map(term).collect())]),
            CtorShape::Sig(ty) => sx([ident(&c.name), sx(["sig".into(), term(ty)])]),
        };
        sx([
            "data".into(),
            ident(&d.name),
            sx(d.params.iter().map(type_param)),
            opt(&d.kind, term),
            sx(d.ctors.iter().map(ctor)),
            opt(&d.seq, |(n, c)| sx(["seq".into(), ident(n), ident(c)])),
            flag("linear", d.linear),
            flag("trait", d.is_trait),
        ])
    }

    /// A trait's superclass projections and its methods, in their fields'
    /// order: each method with its field and how many parameters the trait
    /// has.
    fn trait_line(m: &Module, d: &DataDecl) -> String {
        let u = d.name.unique.unwrap_or(usize::MAX);
        let supers = m.supers.get(&u).cloned().unwrap_or_default();
        let mut methods: Vec<(usize, (usize, usize, usize))> = m.methods.iter().filter(|(_, (t, ..))| *t == u).map(|(m, i)| (*m, *i)).collect();
        methods.sort_by_key(|(_, (_, i, _))| *i);
        sx([
            "trait".into(),
            ident(&d.name),
            sx(supers.iter().map(|p| format!("super@{p}"))),
            sx(methods.iter().map(|(mu, (_, i, n))| sx([format!("method@{mu}"), i.to_string(), n.to_string()]))),
        ])
    }

    fn effect(e: &EffectDecl) -> String {
        let op = |o: &OpDecl| sx(["op".into(), ident(&o.name), flag("many", o.many), term(&o.ty)]);
        sx(["effect".into(), ident(&e.name), sx(e.params.iter().map(type_param)), sx(e.ops.iter().map(op))])
    }

    /// The program's own part of a module, a line each: data types, effects,
    /// natives, bindings, then the body, `main` and whether it is linear.
    pub fn module(m: &Module) -> String {
        lines(m, false)
    }

    /// The same, after dependency order: each data type with how many of
    /// the program's groups come before it, and the bindings a line per
    /// group, in their order.
    pub fn ordered(m: &Module) -> String {
        lines(m, true)
    }

    fn lines(m: &Module, grouped: bool) -> String {
        OVERLOADS.with(|o| *o.borrow_mut() = m.overloads.clone());
        let own = |x: &Ident| x.unique.is_some_and(|u| u >= m.uniques.0);
        let own_group = |g: &BindGroup| g.binds().iter().any(|b| own(&b.name));
        let mut lines: Vec<String> = Vec::new();
        for (i, d) in m.datas.iter().enumerate().filter(|(_, d)| own(&d.name)) {
            if grouped {
                let after = m.data_after.get(i).copied().unwrap_or(0);
                let before = m.groups[..after.min(m.groups.len())].iter().filter(|g| own_group(g)).count();
                let line = data(d);
                lines.push(format!("{} (after {before}))", &line[..line.len() - 1]));
            } else {
                lines.push(data(d));
            }
        }
        lines.extend(m.datas.iter().filter(|d| own(&d.name) && d.is_trait).map(|d| trait_line(m, d)));
        lines.extend(m.effects.iter().filter(|e| own(&e.name)).map(effect));
        lines.extend(m.natives.iter().filter(|n| own(&n.name)).map(|n| sx(["native".into(), ident(&n.name), term(&n.ty)])));
        if grouped {
            let line = |g: &BindGroup| match g {
                BindGroup::NonRec(b) => sx(["nonrec".into(), bind(b, &m.terminating, &m.hints)]),
                BindGroup::Rec(bs) => with(["rec"], bs.iter().map(|b| bind(b, &m.terminating, &m.hints)).collect()),
            };
            lines.extend(m.groups.iter().filter(|g| own_group(g)).map(line));
        } else {
            let binds = m.groups.iter().flat_map(|g| g.binds());
            lines.extend(binds.filter(|b| own(&b.name)).map(|b| bind(b, &m.terminating, &m.hints)));
        }
        lines.extend(m.body.iter().map(|e| sx(["body".into(), term(e)])));
        lines.extend(m.main.iter().map(|u| sx(["main".to_string(), format!("main@{u}")])));
        lines.push(sx(["linear", if m.linear_body { "true" } else { "false" }]));
        lines.join("\n")
    }
}

/// `src` checked as the program to run (`check_module`'s `entry`, as the
/// pipeline checks one: a module with a `main` and no expression runs
/// `main ()`), with Std as its dependency (as [`typed`] checks it), and
/// linked with it (`pipeline::to_link`): what is lowered. `Err` is the dump
/// of one that is not: `(error)` for one that does not check, `(no
/// expression)` for one with nothing to run.
pub fn checked_to_run(src: &str) -> Result<idyllic_typecheck::TypeCheckResult, String> {
    let from = Reading::default();
    let Some(p) = program_cfg(src, &from.cfg) else { return Err("(error)".to_string()) };
    let std = std_package();
    let Some(mut checked) = checked_after(from.rename(&p), true, &[&*std]) else { return Err("(error)".to_string()) };
    if !checked.errors.is_empty() {
        return Err("(error)".to_string());
    }
    if checked.program.is_none() {
        return Err("(no expression)".to_string());
    }
    if !checked.ran_main || idyllic_typecheck::packages::uses(&checked, &std) {
        idyllic_typecheck::packages::link(&mut checked, &[&*std]);
    }
    Ok(checked)
}

/// What is lowered of `src` ([`checked_to_run`]) as Core, before it is
/// lowered: as `idyllic_cut::lower` takes it, its metavariables solved
/// away and what it never uses left out (`prune`), the prelude's `showInt`
/// kept where the answer is shown. Each top-level definition a line, `-`
/// for one left out, then the expression, then each recursive definition
/// kept, by unique.
pub fn linked_core(src: &str) -> String {
    let mut tc = match checked_to_run(src) {
        Ok(tc) => tc,
        Err(dump) => return dump,
    };
    let show_int = tc.symbols.iter().find(|(_, (p, path))| p == "Prelude" && path == "showInt").map(|(u, _)| *u);
    if !tc.ran_main {
        tc.roots.extend(show_int);
    }
    let solutions = tc.meta_solutions.clone();
    tc.program = tc.program.as_ref().map(|p| p.zonked(&solutions));
    for d in &mut tc.rec_defs {
        d.core = d.core.zonked(&solutions);
    }
    let Some((program, live)) = idyllic_typecheck::prune::prune(&tc) else { return "(no expression)".to_string() };
    let mut lines = Vec::new();
    let mut c = program;
    for u in &tc.toplevel {
        let idyllic_typecheck::core::Core::Let(x, rhs, rest) = &*c.clone() else { break };
        let shown = match &**rhs {
            idyllic_typecheck::core::Core::Type(0) => "-".to_string(),
            _ => k::core(rhs),
        };
        lines.push(format!("let #{u} {} {shown}", k::quoted(x)));
        c = rest.clone();
    }
    lines.push(format!("body {}", k::core(&c)));
    let mut recs: Vec<&idyllic_typecheck::RecDef> = tc.rec_defs.iter().filter(|d| live.contains(&d.unique)).collect();
    recs.sort_by_key(|d| d.unique);
    for d in recs {
        lines.push(format!("rec #{} {} {} {} {}", d.unique, k::quoted(&d.name), d.lvl, if d.local { "local" } else { "top" }, k::core(&d.core)));
    }
    lines.join("\n")
}

/// The steps [`evaluated`] gives each program on the reference interpreter.
pub const EVAL_FUEL: u64 = 1_000_000;

/// What `src` ([`checked_to_run`]) does run on the reference interpreter,
/// `idyll_eval`, as the compiler runs what it runs at compile time (a
/// macro's call, a derive written in Idyll), in a captured world, with
/// [`EVAL_FUEL`] steps: what it printed, and printed as errors, a line
/// each, quoted as [`plain_quoted`] writes them; then its answer as the
/// REPL shows it (`-` for one that has nothing to show) and how many steps
/// it took, or why it stopped (`EvalError`'s words). A program whose first
/// line is `-- fuel N` is given `N` steps.
pub fn evaluated(src: &str) -> String {
    let fuel = src.strip_prefix("-- fuel ").and_then(|rest| rest.lines().next()).and_then(|n| n.trim().parse().ok());
    evaluated_with(src, fuel.unwrap_or(EVAL_FUEL))
}

/// [`evaluated`], with `fuel` steps.
pub fn evaluated_with(src: &str, fuel: u64) -> String {
    let tc = match checked_to_run(src) {
        Ok(tc) => tc,
        Err(dump) => return dump,
    };
    let mut world = idyllic_world::World::captured();
    let Some(result) = idyll_eval::evaluate_in(&tc, fuel, &mut world) else { return "(no expression)".to_string() };
    let (out, err) = world.into_streams();
    let mut lines = vec![format!("printed {}", plain_quoted(&out)), format!("errors {}", plain_quoted(&err))];
    match result {
        Ok(o) => {
            lines.push(format!("answer {}", o.answer.as_deref().unwrap_or("-")));
            lines.push(format!("steps {}", o.steps));
        }
        Err(e) => lines.push(format!("stopped {e}")),
    }
    lines.join("\n")
}

/// Text in quotes, with `\`, `"` and the control characters escaped (`\n`,
/// `\t`, `\r`, and any other below 32, and 127, as `\u{..}` in hex); every
/// other character as itself.
pub fn plain_quoted(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if (c as u32) < 32 || c as u32 == 127 => out.push_str(&format!("\\u{{{:x}}}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// What `src` ([`checked_to_run`]) is lowered to, as Cut's text; or `(not
/// lowered)` and each reason, a line each.
pub fn lowered(src: &str) -> String {
    let mut tc = match checked_to_run(src) {
        Ok(tc) => tc,
        Err(dump) => return dump,
    };
    match idyllic_cut::lower::lower(&mut tc, "Main") {
        Ok(p) => p.to_string(),
        Err(why) => format!("(not lowered)\n{}", why.join("\n")),
    }
}

/// What the checks of Cut find of what `src` is lowered to (`lowered`):
/// [`findings`], or what `lowered` says where there is no Cut.
pub fn held(src: &str) -> String {
    let mut tc = match checked_to_run(src) {
        Ok(tc) => tc,
        Err(dump) => return dump,
    };
    match idyllic_cut::lower::lower(&mut tc, "Main") {
        Ok(p) => findings(&p),
        Err(why) => format!("(not lowered)\n{}", why.join("\n")),
    }
}

/// What the checks of Cut find of the Cut `text` is, read back
/// (`idyllic_cut::parse`): [`findings`], or `(not read)` (what is wrong
/// with it is not said: the parser says it as Rust's `Debug` writes its
/// tokens).
pub fn cut_held(text: &str) -> String {
    match idyllic_cut::parse::program(text) {
        Ok(p) => findings(&p),
        Err(_) => "(not read)".to_string(),
    }
}

/// Each check of Cut's findings, after a line with its name and how many:
/// `check` (each place by itself, then where functions go), `each_place`
/// alone, `certain` (what a build refuses), and `copies` (a word given to
/// `any` in a copy the back end makes).
pub fn findings(p: &idyllic_cut::Program) -> String {
    use idyllic_cut::{check, copies};
    let mut out = Vec::new();
    for (name, found) in [("check", check::check(p)), ("each place", check::each_place(p)), ("certain", check::certain(p)), ("copies", copies::check(p))] {
        out.push(format!("{name}: {}", found.len()));
        out.extend(found.iter().map(|f| format!("  {f}")));
    }
    out.join("\n")
}

/// Core written out whole, every note and name in it, as IdyllBoot/ writes it
/// (`Link.idl`): what a lowering reads.
pub mod k {
    use idyllic_typecheck::core::{Core, Head, Note};

    pub fn quoted(s: &str) -> String {
        let mut out = vec![b'"'];
        for &b in s.as_bytes() {
            match b {
                b'\\' => out.extend_from_slice(b"\\\\"),
                b'"' => out.extend_from_slice(b"\\\""),
                b'\n' => out.extend_from_slice(b"\\n"),
                b'\t' => out.extend_from_slice(b"\\t"),
                b'\r' => out.extend_from_slice(b"\\r"),
                b if b < 32 || b == 127 => out.extend_from_slice(format!("\\u{{{b:x}}}").as_bytes()),
                b => out.push(b),
            }
        }
        out.push(b'"');
        String::from_utf8(out).expect("escaping keeps UTF-8 whole")
    }

    fn opt(c: &Option<std::rc::Rc<Core>>) -> String {
        c.as_ref().map_or("-".to_string(), |c| core(c))
    }

    pub fn core(c: &Core) -> String {
        match c {
            Core::Type(n) => format!("(type {n})"),
            Core::LitTy(b) => format!("(litty {})", b.name()),
            Core::Lit(l) => super::w::literal(l),
            Core::Prim(p) => format!("(prim {})", p.unique()),
            Core::Var(i, x) => format!("(var {i} {})", quoted(x)),
            Core::Opaque(u, x) => format!("(opaque #{u} {})", quoted(x)),
            Core::Meta(m) => format!("(meta ?{m})"),
            Core::Pi { name, icit, grade, in_type, dom, cod } => {
                format!("(pi {} {} {} {} {} {})", quoted(name), super::w::icit(*icit), core(grade), core(in_type), core(dom), core(cod))
            }
            Core::Lam(x, b) => format!("(lam {} {})", quoted(x), core(b)),
            Core::App(f, a) => format!("(app {} {})", core(f), core(a)),
            Core::BoxTy(g, a) => format!("(boxty {} {})", core(g), core(a)),
            // (never written, and IdyllBoot has none: the function it is)
            Core::Once(a) => core(a),
            Core::BoxIntro(e) => format!("(box {})", core(e)),
            Core::Unbox(e) => format!("(unbox {})", core(e)),
            Core::Let(x, r, b) => format!("(let {} {} {})", quoted(x), core(r), core(b)),
            Core::GradeLit(g) => format!("(grade {g})"),
            Core::GradeAdd(a, b) => format!("(gradd {} {})", core(a), core(b)),
            Core::GradeMul(a, b) => format!("(grmul {} {})", core(a), core(b)),
            Core::GradeRange(a, b) => format!("(grrange {} {})", core(a), core(b)),
            Core::Case(s, alts) => {
                let alts: Vec<String> = alts
                    .iter()
                    .map(|a| {
                        let head = match a.head {
                            Head::Con(u) => format!("#{u}"),
                            Head::Bool(b) => format!("{b}"),
                        };
                        let vars: Vec<String> = a.vars.iter().map(|v| quoted(v)).collect();
                        format!("(alt {head} {} ({}) {})", quoted(&a.name), vars.join(" "), core(&a.body))
                    })
                    .collect();
                format!("(case {}{})", core(s), alts.iter().map(|a| format!(" {a}")).collect::<String>())
            }
            Core::Runtime(note, e) => match note {
                Note::Erased => format!("(erased {})", core(e)),
                Note::Binds { grade, ty } => {
                    format!("(binds {} {} {})", grade.map_or("-".to_string(), |g| g.to_string()), opt(ty), core(e))
                }
                Note::Forced => format!("(forced {})", core(e)),
                Note::Goal(x) => format!("(goal {} {})", quoted(x), core(e)),
                Note::Has(t) => format!("(has {} {})", core(t), core(e)),
                Note::At(_) => format!("(at {})", core(e)),
            },
            Core::Comp(t, e) => format!("(comp {} {})", core(t), core(e)),
            Core::Row(ls, ts) => {
                let ls: Vec<String> = ls.iter().map(|c| core(c)).collect();
                let ts: Vec<String> = ts.iter().map(|c| core(c)).collect();
                format!("(row ({}) ({}))", ls.join(" "), ts.join(" "))
            }
            Core::Handle(b, r, ops) => {
                let ops: Vec<String> =
                    ops.iter().map(|o| format!("(op #{} {} {} {})", o.op, quoted(&o.name), o.erased, core(&o.body))).collect();
                format!("(handle {} {}{})", core(b), core(r), ops.iter().map(|o| format!(" {o}")).collect::<String>())
            }
            Core::Cocase(ms) => {
                let ms: Vec<String> = ms.iter().map(|m| format!(" (method #{} {} {})", m.dtor, quoted(&m.name), core(&m.body))).collect();
                format!("(cocase{})", ms.concat())
            }
            Core::Proj(e, d, x) => format!("(proj {} #{d} {})", core(e), quoted(x)),
            Core::Error => "(error)".to_string(),
        }
    }
}
