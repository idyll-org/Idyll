//! The compiler pipeline: lex → layout → parse → rename → SCC → type check,
//! and then — for a program that checks — lower to Cut, and run it on
//! Idyll's runtimes, Glade and Silo ([`crate::runtime`]).
//!
//! Every pass reports plain [`Diagnostic`]s, collected here in pass order.  A
//! parse failure does not short-circuit the report: whatever the lexer and
//! layout already found is still shown.

use idyllic_diagnostics::{self as diagnostics, Diagnostic, OutputStyle};
use idyllic_span::{LineIndex, SourceMap, Span, Spanned};
use crate::runtime::{self, Outcome, Running};
use {
    idyllic_layout as layout, idyllic_lexer as lexer, idyllic_parser as parser,
    idyllic_rename as rename, idyllic_scc as scc, idyllic_typecheck as typecheck,
};

#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// Dump the HIR after the SCC pass.
    pub debug: bool,
    pub style: OutputStyle,
    /// Whether a program talks to the real standard streams as it runs (the
    /// REPL, the compiler run on a file), or to a captured world whose output
    /// is kept in [`Output::printed`] and whose input is empty (tests).
    pub live: bool,
}

pub struct Output {
    /// Every diagnostic, in pass order.
    pub diagnostics: Vec<Diagnostic>,
    /// The type of the program's trailing expression, if it has one and
    /// checking got that far.
    pub body_type: Option<String>,
    /// Each top-level definition and its type, in source order.
    pub decls: Vec<(String, String)>,
    /// The HIR dump, when [`Options::debug`] is set.
    pub hir: Option<String>,
    /// The program as Cut, which Idyll's runtimes run, if it checked and
    /// was lowered.
    pub cut: Option<String>,
    /// What lowering it said, if it could not be lowered.
    pub not_lowered: Vec<String>,
    /// What running it came to.
    pub evaluation: Option<Evaluation>,
    /// What running it wrote to the console, if its world was captured (see
    /// [`Options::live`]); a live one has written it already.
    pub printed: String,
    /// What it wrote as errors (standard error), likewise.
    pub errors: String,
    /// Whether what was run is `main ()`, for a program with a `main` and no
    /// expression of its own.  Its value, `()`, is not shown.
    pub ran_main: bool,
    /// The elaborated program, if checking got that far: what is lowered,
    /// and what the reference interpreter (`idyll-eval`) runs.
    pub checked: Option<typecheck::TypeCheckResult>,
    /// Every file the program was read from, its own first and the
    /// prelude's last, in the one address space their spans share.
    pub sources: SourceMap,
    /// Every name the program and the prelude declare, if checking got that
    /// far: what the REPL lists and searches.
    pub declarations: Vec<Declaration>,
}

/// A name a program can use, with what a person looking for it wants to
/// know.
#[derive(Clone, Debug)]
pub struct Declaration {
    /// as a program writes it: `double`, `Nat.Z`, `Math.double`
    pub name: String,
    pub kind: typecheck::DeclKind,
    /// its type (a data type's or an effect's kind), and that as written
    pub ty: std::rc::Rc<typecheck::core::Core>,
    pub shown: String,
    pub prelude: bool,
    /// where it is declared, in the program's address space
    pub span: Span,
    /// the file, and the one-based line and column there
    pub file: String,
    pub line: usize,
    pub column: usize,
    /// the `--` comment on the lines just above it, if there is one
    pub doc: Option<String>,
    /// the package it comes from, if a dependency (`Std`) declares it
    pub package: Option<String>,
}

/// What a package is compiled against: every package it depends on,
/// directly or not, compiled, in an order where each follows those it
/// depends on; the ones it depends on directly, by the names it calls them;
/// and the first unique it may name its own things with, so that no two
/// packages of a build share one.
#[derive(Clone, Copy, Default)]
pub struct Deps<'a> {
    pub all: &'a [&'a CompiledPackage],
    pub direct: &'a [(&'a str, &'a CompiledPackage)],
    pub first_unique: usize,
    /// where the package's parts compiled before are kept, if anywhere: a
    /// part whose inputs have not changed is read back rather than checked
    /// again (see [`PartStore`])
    pub parts: Option<&'a dyn PartStore>,
    /// the tests to run, as the program, rather than its expression or
    /// `main` (`idyll test`); the package is then checked whole, not in parts
    pub tests: Option<&'a TestSelection>,
    /// whether the package is checked to make C of its `@extract` functions
    /// (`idyllic --extract`): then it is checked whole, and is a program
    /// with nothing of its own to run if it has no `main`
    pub extracting: bool,
    /// whether the package is built to be debugged, and where its files
    /// are: the directory its modules' files are named from (a lone file's
    /// own). Its Cut then says where each step of it was written and what
    /// its names are (see [`idyllic_typecheck::core::Note::At`]); a build
    /// with none is the same program, to the byte, without them. The
    /// packages it depends on keep what they were compiled with: Std, which
    /// the compiler carries and has no file of, has none.
    pub debug_info: Option<&'a std::path::Path>,
    /// whether the package's parts (see [`crate::parts`]) that do not import
    /// each other are checked at the same time, each on a thread of its own,
    /// rather than one after another. Each part then names its things in a
    /// window of its own, [`PART_WINDOW`] uniques after the part before it,
    /// so that what it is named does not wait on how big the parts before it
    /// came out: the same program whichever part finishes first, but not, to
    /// the unique, the program the parts checked one after another make.
    pub parallel_parts: bool,
}

/// Which of a package's `@test` definitions `idyll test` runs: those whose
/// name, `Module.test` (a bare `test` in the root module), contains
/// `filter`, or with `exact` is it; all of them with no filter.
#[derive(Clone, Debug, Default)]
pub struct TestSelection {
    pub filter: Option<String>,
    pub exact: bool,
}

impl TestSelection {
    pub fn selects(&self, name: &str) -> bool {
        match &self.filter {
            None => true,
            Some(f) if self.exact => name == f,
            Some(f) => name.contains(f.as_str()),
        }
    }
}

/// A test's name, as `idyll test` shows and selects it: `Module.test`, or
/// the bare name in the root module.
pub fn test_name(module: &idyllic_hir::Module, u: usize) -> String {
    let text = module.groups.iter().flat_map(idyllic_hir::BindGroup::binds).find(|b| b.name.unique == Some(u)).map_or("?", |b| b.name.text.as_str());
    match module.qualifiers.get(&u) {
        Some(m) => format!("{m}.{text}"),
        None => text.to_string(),
    }
}

/// Where a build keeps the parts of a package (see [`crate::parts`]) it
/// compiled, for the next build to read back the ones whose inputs it
/// finds unchanged. A part is known by its modules' paths (`id`), and kept
/// with a fingerprint of everything it was compiled from (`key`): its
/// modules, the parts it imports, where it starts naming things, and
/// [`PartStore::salt`]. Only a part that compiled with no diagnostic is
/// kept. The root's part is always compiled, since the program is its.
pub trait PartStore {
    /// what the parts are compiled from outside the package: the compiler
    /// and the packages it depends on
    fn salt(&self) -> u64;
    fn load(&self, id: &str, key: u64) -> Option<CompiledPackage>;
    fn store(&self, id: &str, key: u64, part: &CompiledPackage);
}


pub use typecheck::packages::CompiledPackage;

/// A package to compile: its name, and its modules' files, the root module
/// first.
#[derive(Clone, Debug)]
pub struct PackageSource {
    pub name: String,
    /// its manifest's version, which the symbols a back end is given carry
    /// (`idyll:Util@0.1.0/double`); none for a lone file, the REPL or `Std`
    pub version: Option<String>,
    /// whether every module of it is linear, as if each said `@linear`:
    /// `idyllic --linear`
    pub linear: bool,
    pub modules: Vec<ModuleFile>,
    /// the directory its modules' `file`s are written relative to, where
    /// that is not the working directory (`load_package` writes them from
    /// the package's own): where a path `includeStr` is given is looked for
    pub root: Option<std::path::PathBuf>,
    /// What its `@cfg(..)` conditions are tested against: the platform, the
    /// profile, the flags and the package's features turned on (see
    /// [`parser::cfg`])
    pub cfg: parser::Cfg,
}

/// One module of a package: where it is in the package (the root is the
/// empty path), what file it was read from, and what that says.
#[derive(Clone, Debug)]
pub struct ModuleFile {
    pub path: Vec<String>,
    pub file: String,
    pub text: String,
}

impl PackageSource {
    /// A package of one module, the text given.
    pub fn single(name: &str, file: &str, text: &str) -> PackageSource {
        let root = ModuleFile { path: Vec::new(), file: file.to_string(), text: text.to_string() };
        PackageSource { name: name.to_string(), version: None, linear: false, modules: vec![root], cfg: parser::Cfg::default(), root: None }
    }

    /// The directory of module `i`'s file, which a path its `includeStr` is
    /// given is taken in; none for a file with no directory (the REPL's
    /// entries, `<input>`), whose paths are the working directory's.
    pub fn module_dir(&self, i: usize) -> Option<std::path::PathBuf> {
        let file = std::path::Path::new(&self.modules[i].file);
        let file = match &self.root {
            Some(root) => root.join(file),
            None => file.to_path_buf(),
        };
        file.parent().filter(|d| !d.as_os_str().is_empty()).map(std::path::Path::to_path_buf)
    }
}

/// Whether every file `package` embedded with `includeStr` still reads as
/// it did when it was compiled: a cache of it is to be compiled over if not
/// (a file that cannot be read any more included), as if one of its own
/// files had changed.
pub fn embedded_unchanged(package: &CompiledPackage) -> bool {
    package
        .embedded
        .iter()
        .all(|(file, digest)| {
            rename::read_embedded(std::path::Path::new(file), None).is_ok_and(|(_, text)| rename::embedded_digest(&text) == *digest)
        })
}

/// Read a package from a directory: its name from `Idyll.toml`'s `[package]`
/// (or the directory's), and its modules from `src/`, where `Main.idl` or
/// `Lib.idl` is the root and `src/Math.idl` is the module `Math`.  Module
/// files, and directories under `src/`, are PascalCase, since each is a name
/// in a `use` path.
pub fn load_package(dir: &std::path::Path) -> Result<PackageSource, String> {
    let manifest = dir.join("Idyll.toml");
    let version = std::fs::read_to_string(&manifest).ok().and_then(|text| manifest_field(&text, "version"));
    let name = match std::fs::read_to_string(&manifest) {
        Ok(text) => manifest_name(&text).ok_or_else(|| format!("{} has no [package] name", manifest.display()))?,
        Err(_) => dir
            .canonicalize()
            .ok()
            .and_then(|d| d.file_name().map(|n| n.to_string_lossy().into_owned()))
            .ok_or_else(|| format!("cannot tell what {} is called", dir.display()))?,
    };
    crate::stdlib::named(&name, dir, true).map_err(|why| format!("{}: {why}", dir.display()))?;
    let src = dir.join("src");
    let mut files = Vec::new();
    collect_modules(&src, &mut Vec::new(), &mut files)?;
    let roots: Vec<usize> = files.iter().enumerate().filter(|(_, (p, _))| matches!(&p[..], [r] if r == "Main" || r == "Lib")).map(|(i, _)| i).collect();
    let root = match roots.as_slice() {
        [i] => *i,
        [] => return Err(format!("{} has no src/Main.idl or src/Lib.idl", dir.display())),
        _ => return Err(format!("{} has both src/Main.idl and src/Lib.idl; a package has one root", dir.display())),
    };
    let mut modules = Vec::new();
    for (i, (path, file)) in files.into_iter().enumerate() {
        let text = std::fs::read_to_string(&file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
        let shown = file.strip_prefix(dir).unwrap_or(&file).to_string_lossy().replace('\\', "/");
        let path = if i == root { Vec::new() } else { path };
        modules.push(ModuleFile { path, file: shown, text });
    }
    modules.swap(0, root);
    Ok(PackageSource { name, version, linear: false, modules, cfg: parser::Cfg::default(), root: Some(dir.to_path_buf()) })
}

/// `name = "..."` under `[package]`, from an `Idyll.toml`.  (The build system
/// will read the rest.)
fn manifest_name(text: &str) -> Option<String> {
    manifest_field(text, "name")
}

/// A `[package]` field of a manifest, as a string: `name`, `version`.
fn manifest_field(text: &str, field: &str) -> Option<String> {
    let mut in_package = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_package = line == "[package]";
        } else if let (true, Some(rest)) = (in_package, line.strip_prefix(field)) {
            let Some(value) = rest.trim_start().strip_prefix('=') else { continue };
            return Some(value.trim().trim_matches('"').to_string());
        }
    }
    None
}

/// The `.idl` files under `dir`, each with its module path.
fn collect_modules(
    dir: &std::path::Path,
    path: &mut Vec<String>,
    out: &mut Vec<(Vec<String>, std::path::PathBuf)>,
) -> Result<(), String> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .map_err(|e| format!("cannot read {}: {e}", dir.display()))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .collect();
    entries.sort();
    let pascal = |name: &str, what: &str, file: &std::path::Path| {
        if name.starts_with(|c: char| c.is_ascii_uppercase()) {
            return Ok(());
        }
        let mut fixed = name.to_string();
        if let Some(first) = fixed.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        Err(format!("{} is a {what}, and so a name in a use path, which is PascalCase: rename it to {fixed}", file.display()))
    };
    for entry in entries {
        let stem = entry.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if entry.is_dir() {
            pascal(&stem, "module directory", &entry)?;
            path.push(stem);
            collect_modules(&entry, path, out)?;
            path.pop();
        } else if entry.extension().is_some_and(|e| e == "idl") {
            pascal(&stem, "module file", &entry)?;
            let mut module = path.clone();
            module.push(stem);
            out.push((module, entry));
        }
    }
    Ok(())
}

/// What every program starts with: `prelude.idl`, beside this file, which
/// boot/ reads too.
///
/// Lists are an ordinary data type; what is built in is only the spelling of
/// the constructor, an infix `::`, and that a sequence literal with nothing
/// to say otherwise is one.  Constructors live under their types, and the
/// prelude's `use`s are what put `Nil`, `::`, `Nothing`, `Just`, `Err` and
/// `Ok` in every program's scope bare.
///
/// `Eff` is the effects the runtime handles, which are what a program's top
/// level, and so its `main`, may have: the runtimes', less the ones Idyll has
/// no means for yet (`Mut`'s references and `Thread`'s threads).  An operation
/// of one of them that no handler of the program's own takes is done by
/// the runtime, as the operation of its own it is declared `native` to be
/// (`docs/CUT.md` in Glade).
pub const PRELUDE: &str = include_str!("prelude.idl");

/// One file lexed and laid out, added to `map`, so that its spans are where
/// it is there: what is parsed once every file's fixities are known.
pub(crate) struct Lexed {
    pub(crate) base: usize,
    end: usize,
    pub(crate) tokens: Vec<Spanned<idyllic_lexer::token::Token>>,
}

/// How a macro's program is checked: quietly, its errors read by the macro
/// pass rather than printed.
const MACRO_OPTIONS: Options = Options { debug: false, style: diagnostics::OutputStyle::PLAIN, live: false };

pub(crate) fn lex(map: &mut SourceMap, name: &str, text: &str, diagnostics: &mut Vec<Diagnostic>) -> Lexed {
    let file = map.add(name, text);
    let base = map.file(file).base;
    let lexed = lexer::tokenize(text);
    diagnostics.extend(lexed.diagnostics.into_iter().map(|d| d.shifted(base)));
    let laid_out = layout::layout(&LineIndex::new(text), &lexed.tokens);
    diagnostics.extend(laid_out.errors.iter().map(|e| e.to_diagnostic().shifted(base)));
    let tokens: Vec<Spanned<idyllic_lexer::token::Token>> = laid_out
        .tokens
        .into_iter()
        .map(|t| Spanned::new(t.node, Span::new(t.span.start + base, t.span.end + base)))
        .collect();
    Lexed { base, end: base + text.len(), tokens }
}

/// Parse a file lexed, its operators grouped by `fixities`, and what its
/// `@cfg`s leave out under `cfg` gone.
pub(crate) fn parse(lexed: &Lexed, fixities: &parser::Fixities, cfg: &parser::Cfg, diagnostics: &mut Vec<Diagnostic>) -> Option<idyllic_ast::Program> {
    match parser::parse_file_cfg(lexed.base, lexed.end, &lexed.tokens, fixities, cfg) {
        Ok(program) => Some(program),
        Err(errs) => {
            diagnostics.extend(errs);
            None
        }
    }
}

/// How a package's operators group (see `idyllic_parser::fixity`): a
/// fixity holds in the module that declares it, the modules of its package
/// that import it, and the packages that depend on its package. So a file
/// is parsed with what the packages it depends on, the prelude, and the
/// modules of its part and of the parts that part imports declare (as
/// front/, which builds a part from its own files, sees them); a package
/// read whole, with what all its modules do. Its own, once each, go with it
/// to the packages that depend on it. Two that disagree are an error, where
/// the later is declared.
struct PackageFixities {
    whole: parser::Fixities,
    parts: Vec<parser::Fixities>,
    own: Vec<(String, idyllic_ast::Fixity)>,
}

fn fixities(deps: &[&CompiledPackage], prelude: &Lexed, files: &[Lexed], parts: &[crate::parts::Part], diagnostics: &mut Vec<Diagnostic>) -> PackageFixities {
    let nowhere = Span::new(0, 0);
    let mut elsewhere: Vec<(idyllic_ast::Ident, idyllic_ast::Fixity)> =
        deps.iter().flat_map(|p| p.fixities.iter().map(|(op, f)| (Spanned::new(op.clone(), nowhere), *f))).collect();
    elsewhere.extend(parser::fixity::declared(&prelude.tokens));
    let declared: Vec<Vec<(idyllic_ast::Ident, idyllic_ast::Fixity)>> = files.iter().map(|f| parser::fixity::declared(&f.tokens)).collect();
    let all = |modules: &mut dyn Iterator<Item = usize>| {
        let mut ds = elsewhere.clone();
        for i in modules {
            ds.extend(declared[i].iter().cloned());
        }
        ds
    };
    let (whole, errors) = parser::fixity::table(&all(&mut (0..files.len())));
    diagnostics.extend(errors);
    // each part, with every part it imports, near or far
    let parts = (0..parts.len())
        .map(|p| {
            let mut reached = vec![p];
            let mut i = 0;
            while i < reached.len() {
                for &j in &parts[reached[i]].imports {
                    if !reached.contains(&j) {
                        reached.push(j);
                    }
                }
                i += 1;
            }
            reached.sort();
            parser::fixity::table(&all(&mut reached.iter().flat_map(|&q| parts[q].modules.iter().copied()))).0
        })
        .collect();
    let mut own: Vec<(String, idyllic_ast::Fixity)> = Vec::new();
    for (op, f) in declared.into_iter().flatten() {
        if parser::fixity::builtin(&op.node).is_none() && !own.iter().any(|(o, _)| *o == op.node) {
            own.push((op.node, f));
        }
    }
    PackageFixities { whole, parts, own }
}

/// A fingerprint of a fixity table, for what a part is compiled from.
fn fixity_salt(table: &parser::Fixities) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut entries: Vec<_> = table.iter().collect();
    entries.sort_by(|a, b| a.0.cmp(b.0));
    let mut h = std::collections::hash_map::DefaultHasher::new();
    entries.hash(&mut h);
    h.finish()
}

/// How long a program run with its output kept (a test's), or a REPL
/// entry, may run before it is stopped: `IDYLL_TIMEOUT` seconds, or 20.
/// Nothing checks that a recursion ends. A program run live (`idyll run`)
/// has as long as it likes.
pub fn timeout() -> std::time::Duration {
    let secs = std::env::var("IDYLL_TIMEOUT").ok().and_then(|s| s.parse().ok()).unwrap_or(20);
    std::time::Duration::from_secs(secs)
}

/// What running a program came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Evaluation {
    /// A value that can be shown: a number, a string, a box of one, ...
    Value(String),
    /// A value with nothing to show: a function, a type.
    Opaque,
    /// Still running when its time was up.
    TimedOut(std::time::Duration),
    /// Stopped by an error of the program's own: dividing by zero, a failed
    /// test.
    Stopped(String),
    /// Ended by the program itself, with `exit`, and this exit code.
    Exited(i32),
    /// The program could not be run: the compiler made Cut the runtime would not
    /// take, or there is no runtime to run it. Never the program's fault.
    Failed(String),
}

/// What [`evaluate`] comes to: the program as Cut, what running it came to,
/// and what it printed.
struct Ran {
    cut: Option<String>,
    not_lowered: Vec<String>,
    evaluation: Option<Evaluation>,
    printed: String,
    errors: String,
}

/// Lower to Cut, and run it as `running` says; with nothing to say, only
/// lower.
fn evaluate(checked: &mut typecheck::TypeCheckResult, running: Option<&Running>) -> Ran {
    let cut = match lower_checked(checked, running.is_some()) {
        Ok(cut) => cut,
        Err(why) => {
            let evaluation = running.map(|_| Evaluation::Failed(format!("not lowered to Cut: {}", why.join("; "))));
            return Ran { cut: None, not_lowered: why, evaluation, printed: String::new(), errors: String::new() };
        }
    };
    let Some(running) = running else {
        return Ran { cut: Some(cut), not_lowered: Vec::new(), evaluation: None, printed: String::new(), errors: String::new() };
    };
    let (evaluation, printed, errors) = run_lowered(&cut, running);
    Ran { cut: Some(cut), not_lowered: Vec::new(), evaluation: Some(evaluation), printed, errors }
}

/// A checked program as Cut; `marked` for a run, its answer marked to be
/// told from what it printed. `Err` is what lowering said.
fn lower_checked(checked: &mut typecheck::TypeCheckResult, marked: bool) -> Result<String, Vec<String>> {
    let lowered = if marked {
        idyllic_cut::lower::lower_marked(checked, "Main", &runtime::ANSWER_MARK.to_string())
    } else {
        idyllic_cut::lower::lower(checked, "Main")
    };
    lowered.map(|program| program.to_string())
}

/// Run a program of Cut lowered marked (see [`lower_checked`]): what it came
/// to, what it printed and what it wrote as errors.
fn run_lowered(cut: &str, running: &Running) -> (Evaluation, String, String) {
    ran_lowered(runtime::run(cut, running))
}

/// What a run of a program of Cut came to, what it printed and what it
/// wrote as errors.
fn ran_lowered(ran: runtime::Ran) -> (Evaluation, String, String) {
    let evaluation = match ran.outcome {
        Outcome::Answered(Some(answer)) => Evaluation::Value(answer),
        Outcome::Answered(None) => Evaluation::Opaque,
        Outcome::Exited(code) => Evaluation::Exited(code),
        Outcome::Stopped(why) => Evaluation::Stopped(why),
        Outcome::TimedOut(after) => Evaluation::TimedOut(after),
        Outcome::Failed(why) => Evaluation::Failed(why),
    };
    (evaluation, ran.printed, ran.errors)
}

impl Output {
    pub fn has_errors(&self) -> bool {
        self.diagnostics.iter().any(Diagnostic::is_error)
    }

    /// The program as it was lowered to Cut, for `--cut`; `None` if it
    /// never got as far as lowering.
    pub fn cut_report(&self) -> Option<String> {
        self.cut.as_ref().map(|cut| format!("{cut}\n"))
    }

    /// Everything a user should see: rendered diagnostics, then what the
    /// program printed, then the result — the value and type of the trailing
    /// expression (`3 : Int`; just `: Int -> Int` when the value is nothing
    /// that can be shown), or failing one, the types of the definitions.  A
    /// run of `main` shows only what it printed.
    pub fn display(&self, name: &str, src: &str, style: OutputStyle) -> String {
        // (the program's own first file is the one called `name`)
        let _ = src;
        let mut sources = self.sources.clone();
        if !sources.files().is_empty() {
            sources.set_name(0, name);
        }
        let mut out = diagnostics::render_map(&self.diagnostics, &sources, style);
        if let Some(hir) = &self.hir {
            out.push_str(hir);
            out.push('\n');
        }
        out.push_str(&self.printed);
        match &self.body_type {
            Some(ty) => {
                if !self.ran_main {
                    if let Some(Evaluation::Value(v)) = &self.evaluation {
                        out.push_str(v);
                        out.push(' ');
                    }
                    out.push_str(": ");
                    out.push_str(ty);
                    out.push('\n');
                }
                match &self.evaluation {
                    Some(Evaluation::TimedOut(after)) => {
                        out.push_str(&format!("(still running after {} seconds; stopped)\n", after.as_secs()));
                    }
                    Some(Evaluation::Stopped(why)) => out.push_str(&format!("(stopped: {why})\n")),
                    // (a program run for its `main` says nothing of it)
                    Some(Evaluation::Exited(code)) if !self.ran_main => {
                        out.push_str(&format!("(exited with {code})\n"));
                    }
                    Some(Evaluation::Failed(why)) => {
                        out.push_str(&format!("(could not be run: {why})\n"));
                    }
                    _ => {}
                }
                // as before: no newline of its own at the end
                if out.ends_with('\n') {
                    out.pop();
                }
            }
            None => {
                let decls: Vec<String> = self
                    .decls
                    .iter()
                    .map(|(x, ty)| format!("{x} : {ty}"))
                    .collect();
                out.push_str(&decls.join("\n"));
            }
        }
        out
    }
}

/// Run the whole pipeline over one source text.  Never fails.  A program
/// with a `main` and no expression of its own runs `main ()`.
pub fn run(src: &str, opts: &Options) -> Output {
    run_with(src, opts, true, Stage::Run(running(opts, Vec::new())))
}

/// The same, stopped if it is still running after `timeout`, rather than
/// [`timeout()`]'s.
pub fn run_within(src: &str, opts: &Options, timeout: std::time::Duration) -> Output {
    run_with(src, opts, true, Stage::Run(Running { timeout: Some(timeout), ..running(opts, Vec::new()) }))
}

/// The same, for a program given command-line arguments: what `args ()`
/// gives it.
pub fn run_program(src: &str, opts: &Options, args: Vec<String>) -> Output {
    run_with(src, opts, true, Stage::Run(running(opts, args)))
}

/// Everything short of running: what the native compiler wants.  (Running
/// a program to compile it would do what the program does, to the world.)
pub fn compile(src: &str, opts: &Options) -> Output {
    run_with(src, opts, true, Stage::Lower)
}

/// A package, run (with these arguments for its `main`).
pub fn run_package(package: &PackageSource, opts: &Options, args: Vec<String>) -> Output {
    build(package, Deps::default(), opts, true, Stage::Run(running(opts, args)))
}

/// The same, on `runtime`: Silo, for native code.
pub fn run_package_on(package: &PackageSource, opts: &Options, args: Vec<String>, runtime: runtime::Runtime) -> Output {
    let running = Running { runtime, ..running(opts, args) };
    build(package, Deps::default(), opts, true, Stage::Run(running))
}

/// A package, everything short of running it.
pub fn compile_package(package: &PackageSource, opts: &Options) -> Output {
    build(package, Deps::default(), opts, true, Stage::Lower)
}

/// A package built to be debugged, its files named from `dir` (see
/// [`Deps::debug_info`]), everything short of running it: what a debugger
/// is given is [`Output::cut`], which says where each step was written and
/// what the source calls its names.
pub fn compile_debuggable(package: &PackageSource, dir: &std::path::Path, opts: &Options) -> Output {
    build(package, Deps { debug_info: Some(dir), ..Deps::default() }, opts, true, Stage::Lower)
}

/// The same, run on `runtime` (with these arguments for its `main`): as it
/// runs without being built to be debugged.
pub fn run_debuggable(package: &PackageSource, dir: &std::path::Path, opts: &Options, args: Vec<String>, runtime: runtime::Runtime) -> Output {
    let running = Running { runtime, ..running(opts, args) };
    build(package, Deps { debug_info: Some(dir), ..Deps::default() }, opts, true, Stage::Run(running))
}

/// A package compiled against what it depends on, and run (with these
/// arguments for its `main`): it is linked with them first.
pub fn run_package_with(package: &PackageSource, deps: Deps<'_>, opts: &Options, args: Vec<String>) -> Output {
    build(package, deps, opts, true, Stage::Run(running(opts, args)))
}

/// A package compiled against what it depends on, and linked with them if
/// it is a program, but not run: what a build keeps, and what native code
/// is made from.
pub fn compile_package_with(package: &PackageSource, deps: Deps<'_>, opts: &Options) -> Output {
    build(package, deps, opts, true, Stage::Lower)
}

/// Only check a program: no lowering, no running.  (With no `main` run,
/// either.)
/// Make C of a package's `@extract` functions (docs/LOW.md): the package
/// checked whole and linked, then extracted. `Err` is what is wrong: the
/// diagnostics, written out, or why the extraction refused.
pub fn extract_package(package: &PackageSource, opts: &Options) -> Result<idyllic_extract::Extracted, String> {
    let deps = Deps { extracting: true, ..Deps::default() };
    let mut out = build(package, deps, opts, true, Stage::Link);
    if out.has_errors() {
        return Err(idyllic_diagnostics::render_map(&out.diagnostics, &out.sources, opts.style));
    }
    let Some(checked) = out.checked.as_mut() else { return Err("the package did not check".into()) };
    idyllic_extract::extract(checked).map_err(|why| why.iter().map(|w| format!("error: {w}\n")).collect())
}

pub fn check(src: &str, opts: &Options) -> Output {
    run_with(src, opts, false, Stage::Check)
}

/// How a program is run: on Glade, with these arguments for it, talking to
/// the real streams or kept (see [`Options::live`]), and, kept, for as long
/// as [`timeout`] allows.
pub fn running(opts: &Options, args: Vec<String>) -> Running {
    let timeout = (!opts.live).then(timeout);
    Running { runtime: runtime::Runtime::Glade, args, live: opts.live, timeout, flags: Vec::new() }
}

/// A package checked against what it depends on, and no more: neither
/// linked nor lowered.  What a build compiles each package of its graph
/// with, keeping `checked.compiled`; `entry` says whether a `main` of its
/// own is to be run.
pub fn check_package_with(package: &PackageSource, deps: Deps<'_>, opts: &Options, entry: bool) -> Output {
    build(package, deps, opts, entry, Stage::Check)
}

/// A program linked from compiled packages alone, and run (with these
/// arguments for its `main`): every package it uses, in an order where each
/// follows those it depends on, the program's own last.  What a build runs
/// when nothing needed compiling.
pub fn run_compiled(packages: &[&CompiledPackage], opts: &Options, args: Vec<String>) -> Output {
    run_compiled_with(packages, opts, args, Vec::new())
}

/// [`run_compiled`], with `flags` for the runtime besides (see
/// [`Running::flags`]): what `idyll run --profile-to` asks Glade for.
pub fn run_compiled_with(packages: &[&CompiledPackage], opts: &Options, args: Vec<String>, flags: Vec<String>) -> Output {
    linked(packages, opts, Stage::Run(Running { flags, ..running(opts, args) }))
}

/// The same, everything short of running it: what native code is made from.
pub fn link_compiled(packages: &[&CompiledPackage], opts: &Options) -> Output {
    linked_keeping(packages, opts, Stage::Lower, &[])
}

/// [`link_compiled`], keeping the definitions `keep` names (by unique) in the
/// Cut whether or not the program uses them: what `idyll dap` builds to
/// debug one function, which `main` may never call.
pub fn link_compiled_keeping(packages: &[&CompiledPackage], opts: &Options, keep: &[usize]) -> Output {
    linked_keeping(packages, opts, Stage::Lower, keep)
}

/// [`link_compiled`], and with `marked`, lowered as [`run_compiled`] would
/// lower it to run on Glade: what [`run_cut`] takes. A build keeps this, with
/// the output's `ran_main` and `body_type`, to run the program again without
/// linking or lowering it.
pub fn lower_compiled(packages: &[&CompiledPackage], opts: &Options, marked: bool) -> Output {
    linked(packages, opts, if marked { Stage::LowerMarked } else { Stage::Lower })
}

/// Run the Cut [`lower_compiled`] made, marked, on Glade (with these
/// arguments for its `main`): what [`run_compiled`] would have come to, given
/// what that lowering said of the program -- whether it runs `main`, and the
/// type of its expression -- for [`Output::display`] to show the answer as.
pub fn run_cut(cut: &str, opts: &Options, args: Vec<String>, ran_main: bool, body_type: Option<String>) -> Output {
    run_cut_with(cut, opts, args, Vec::new(), ran_main, body_type)
}

/// [`run_cut`], with `flags` for the runtime besides (see
/// [`Running::flags`]): what `idyll run --profile-to` asks Glade for.
pub fn run_cut_with(cut: &str, opts: &Options, args: Vec<String>, flags: Vec<String>, ran_main: bool, body_type: Option<String>) -> Output {
    let ran = run_lowered(cut, &Running { flags, ..running(opts, args) });
    cut_ran(cut, ran, ran_main, body_type)
}

/// [`run_cut_with`], of the Cut `cut` already kept in `file`, which Glade
/// is given as it is: Glade keeps the bytecode it compiles a file to beside
/// it, so a run of a file it has run before starts at once.
pub fn run_cut_file(
    file: &std::path::Path,
    cut: &str,
    opts: &Options,
    args: Vec<String>,
    flags: Vec<String>,
    ran_main: bool,
    body_type: Option<String>,
) -> Output {
    let ran = ran_lowered(runtime::run_file(file, &Running { flags, ..running(opts, args) }));
    cut_ran(cut, ran, ran_main, body_type)
}

/// What running `cut` came to, as an [`Output`].
fn cut_ran(cut: &str, (evaluation, printed, errors): (Evaluation, String, String), ran_main: bool, body_type: Option<String>) -> Output {
    Output {
        diagnostics: Vec::new(),
        body_type,
        decls: Vec::new(),
        hir: None,
        cut: Some(cut.to_string()),
        not_lowered: Vec::new(),
        evaluation: Some(evaluation),
        printed,
        errors,
        ran_main,
        checked: None,
        sources: SourceMap::default(),
        declarations: Vec::new(),
    }
}

fn linked(packages: &[&CompiledPackage], opts: &Options, stage: Stage) -> Output {
    linked_keeping(packages, opts, stage, &[])
}

fn linked_keeping(packages: &[&CompiledPackage], opts: &Options, stage: Stage, keep: &[usize]) -> Output {
    let (root, deps) = packages.split_last().expect("a program has a package of its own");
    // Std, which every package has, first, unless it is among them already
    let std_package = crate::stdlib::compiled();
    let mut with_std: Vec<&CompiledPackage> = Vec::new();
    if !deps.iter().any(|p| p.name == crate::stdlib::NAME) {
        with_std.push(&std_package);
    }
    with_std.extend(deps.iter().copied());
    let deps = &with_std[..];
    // the prelude, as every package has it: its definitions are the
    // outermost of the program, and its tables are everyone's
    let mut out = build(&PackageSource::single("Main", "<link>", ""), Deps::default(), opts, false, Stage::Check);
    let Some(mut checked) = out.checked.take() else { return out };
    checked.compiled = Some((*root).clone());
    typecheck::packages::link(&mut checked, deps);
    checked.roots.extend(keep.iter().copied());
    finish(checked, out.diagnostics, out.sources, Vec::new(), None, stage)
}

/// How far to take a program.
pub(crate) enum Stage {
    /// check it
    Check,
    /// and link it with the packages it uses, for a back end of its own
    /// (`@extract`'s, which makes C)
    Link,
    /// and lower it, to Cut
    Lower,
    /// the same, marked as a run is (see [`lower_compiled`])
    LowerMarked,
    /// and run it, as this says
    Run(Running),
}

fn run_with(src: &str, opts: &Options, entry: bool, stage: Stage) -> Output {
    build(&PackageSource::single("Main", "<input>", src), Deps::default(), opts, entry, stage)
}

pub(crate) fn build(package: &PackageSource, deps: Deps<'_>, opts: &Options, entry: bool, stage: Stage) -> Output {
    with_std(&package.name, deps, |deps| build_with(package, deps, opts, entry, stage))
}

/// `deps`, with the standard library among them, as every package has it,
/// for `f`: unless the package is the standard library, or already depends
/// on it by that name. What the package names its own things with starts
/// after what Std named its with.
pub(crate) fn with_std<R>(package: &str, deps: Deps<'_>, f: impl FnOnce(Deps<'_>) -> R) -> R {
    use crate::stdlib::{self, NAME};
    if package == NAME || deps.direct.iter().any(|(n, _)| *n == NAME) {
        return f(deps);
    }
    let std_package = stdlib::compiled();
    let all: Vec<&CompiledPackage> = std::iter::once(&*std_package).chain(deps.all.iter().copied()).collect();
    let direct: Vec<(&str, &CompiledPackage)> = std::iter::once((NAME, &*std_package)).chain(deps.direct.iter().copied()).collect();
    f(Deps {
        all: &all,
        direct: &direct,
        first_unique: deps.first_unique.max(std_package.uniques.end),
        parts: deps.parts,
        tests: deps.tests,
        extracting: deps.extracting,
        debug_info: deps.debug_info,
        parallel_parts: deps.parallel_parts,
    })
}

/// The packages a checked program is to be linked with: all of `deps`,
/// but Std only if something uses it -- the program itself, when Std is all
/// there is, or any other package, which may.
pub(crate) fn to_link<'a>(checked: &typecheck::TypeCheckResult, deps: &[&'a CompiledPackage]) -> Vec<&'a CompiledPackage> {
    let others = deps.iter().any(|p| p.name != crate::stdlib::NAME);
    deps.iter()
        .copied()
        .filter(|p| p.name != crate::stdlib::NAME || others || typecheck::packages::uses(checked, p))
        .collect()
}

fn build_with(package: &PackageSource, deps: Deps<'_>, opts: &Options, entry: bool, stage: Stage) -> Output {
    let Front { diagnostics, sources, module, mut checked, decls, mut declarations, parted, .. } = match front(package, deps, opts, entry) {
        Ok(front) => front,
        Err(unread) => return unread,
    };
    let hir = opts.debug.then(|| format!("{module:#?}"));
    declarations.extend(deps.direct.iter().flat_map(|(name, p)| exported(name, p)));

    // a program that uses other packages is put together with them
    let checks = !diagnostics.iter().any(Diagnostic::is_error);
    if !matches!(stage, Stage::Check) && checks && checked.program.is_some() {
        let linking = to_link(&checked, deps.all);
        if !linking.is_empty() || parted {
            typecheck::packages::link(&mut checked, &linking);
        }
    }
    let mut out = finish(checked, diagnostics, sources, decls, hir, stage);
    out.declarations = declarations;
    out
}

/// A package read, renamed and checked: the front of the pipeline.
pub(crate) struct Front {
    pub diagnostics: Vec<Diagnostic>,
    pub sources: SourceMap,
    pub module: idyllic_hir::Module,
    pub spans: idyllic_hir::SpanTable,
    pub checked: typecheck::TypeCheckResult,
    /// the program's own definitions and their types, as written
    pub decls: Vec<(String, String)>,
    /// what it declares, for the finder and the like
    pub declarations: Vec<Declaration>,
    /// whether it was compiled in several parts, which a program is then
    /// linked from even when it depends on nothing
    pub parted: bool,
}

/// Read, rename and check a package; or, if it cannot be read, what there
/// is to say about it.
pub(crate) fn front(package: &PackageSource, deps: Deps<'_>, opts: &Options, entry: bool) -> Result<Front, Output> {
    let _ = opts;
    let mut diagnostics = Vec::new();
    let mut sources = SourceMap::default();
    let mut files: Vec<Lexed> = package.modules.iter().map(|m| lex(&mut sources, &m.file, &m.text, &mut diagnostics)).collect();
    let prelude_file = lex(&mut sources, "<prelude>", PRELUDE, &mut diagnostics);
    // the macros written in Idyll, run, and what they wrote put in their
    // calls' places (docs/MACROS.md)
    crate::macros::expand(package, deps, &MACRO_OPTIONS, &mut files, &mut sources, &mut diagnostics);
    let paths: Vec<Vec<String>> = package.modules.iter().map(|m| m.path.clone()).collect();
    let texts: Vec<&str> = package.modules.iter().map(|m| m.text.as_str()).collect();
    let parts = crate::parts::parts(&package.name, &paths, &texts);
    let before = diagnostics.len();
    let fixity = fixities(deps.all, &prelude_file, &files, &parts, &mut diagnostics);
    let fixities_wrong = diagnostics.len() > before;
    // each module with its part's fixities, as it is read if the package is
    // built in parts
    let part_of: Vec<usize> = (0..files.len()).map(|i| parts.iter().position(|p| p.modules.contains(&i)).unwrap_or(0)).collect();
    let programs: Vec<Option<idyllic_ast::Program>> =
        files.iter().enumerate().map(|(i, f)| parse(f, fixity.parts.get(part_of[i]).unwrap_or(&fixity.whole), &package.cfg, &mut diagnostics)).collect();
    let programs: Option<Vec<idyllic_ast::Program>> = if fixities_wrong { None } else { programs.into_iter().collect() };
    let mut asts = match programs {
        Some(asts) => asts,
        None => {
            return Err(Output {
                sources,
                diagnostics,
                body_type: None,
                decls: Vec::new(),
                hir: None,
                cut: None,
                not_lowered: Vec::new(),
                evaluation: None,
                printed: String::new(),
                errors: String::new(),
                ran_main: false,
                checked: None,
                declarations: Vec::new(),
            });
        }
    };

    // name resolution -> HIR, then SCC / retopologize, then type check
    let Some(prelude) = parse(&prelude_file, &fixity.whole, &package.cfg.platform(), &mut diagnostics) else {
        panic!("the prelude does not parse: {diagnostics:#?}")
    };
    // (a module written inside a file whose path another module has is
    // the renamer's to report, which it can only with both in one part)
    if parts.len() > 1 && deps.tests.is_none() && !deps.extracting && !crate::parts::clash(&paths, &asts) {
        // the derives written in Idyll, run, and what they wrote added to
        // their modules (docs/ELAB.md)
        crate::derive::expand(package, deps, opts, &mut asts, &fixity.whole, &mut sources, &mut diagnostics);
        let salts = fixity.parts.iter().map(fixity_salt).collect();
        return Ok(parted(package, deps, &asts, &prelude, &parts, entry, diagnostics, sources, (salts, fixity.own)));
    }
    // read whole: every module with every module's fixities
    let asts: Vec<idyllic_ast::Program> = if parts.len() > 1 {
        match files.iter().map(|f| parse(f, &fixity.whole, &package.cfg, &mut diagnostics)).collect::<Option<Vec<_>>>() {
            Some(whole) => whole,
            None => asts,
        }
    } else {
        asts
    };
    let mut asts = asts;
    crate::derive::expand(package, deps, opts, &mut asts, &fixity.whole, &mut sources, &mut diagnostics);
    let own_fixities = fixity.own;
    // (in the one part's order: each module after those it uses)
    let order: Vec<usize> = match &parts[..] {
        [one] if one.modules.len() == package.modules.len() => one.modules.clone(),
        _ => (0..package.modules.len()).collect(),
    };
    let dirs: Vec<Option<std::path::PathBuf>> = (0..package.modules.len()).map(|i| package.module_dir(i)).collect();
    let modules: Vec<rename::ModuleSource<'_>> = order
        .iter()
        .map(|&i| rename::ModuleSource { path: package.modules[i].path.clone(), program: &asts[i], dir: dirs[i].as_deref() })
        .collect();
    let direct: Vec<(&str, &idyllic_hir::PackageNames)> = deps.direct.iter().map(|(n, p)| (*n, &p.names)).collect();
    let first_unique = deps.first_unique.max(idyllic_builtins::FIRST_USER_UNIQUE);
    let mut renamed = rename::rename_package(&package.name, &modules, &prelude, &direct, first_unique, package.linear);
    renamed.module.version = package.version.clone();
    diagnostics.extend(
        renamed
            .errors
            .iter()
            .map(rename::RenameError::to_diagnostic),
    );
    let prepare = |module: &mut idyllic_hir::Module| {
        module.extracting = deps.extracting;
        // `idyll test`: the tests asked for are the program
        if let Some(selection) = deps.tests {
            module.testing = true;
            let chosen: Vec<usize> = module.tests.iter().copied().filter(|&u| selection.selects(&test_name(module, u))).collect();
            module.tests = chosen;
        }
    };
    let node_count = renamed.spans.len();
    let placed = places(package, deps.debug_info, &sources, &renamed.spans);
    let (module, mut checked) = ordered_and_checked(renamed.module, prepare, |module| {
        typecheck::check_module_placed(module, node_count, entry, deps.all, placed.clone())
    });
    if let Some(compiled) = checked.compiled.as_mut() {
        compiled.fixities = own_fixities;
        compiled.embedded = renamed.embedded.clone();
    }
    diagnostics.extend(typecheck::diagnostics(&checked.errors, &renamed.spans));
    let decls = {
        // in the order they were written
        let mut decls: Vec<_> = checked.decl_types.iter().collect();
        decls.sort_by_key(|(id, ..)| renamed.spans.get(*id).map(|s| s.start));
        decls.into_iter().map(|(_, x, ty)| (x.clone(), ty.to_string())).collect()
    };
    let declarations = declarations(&checked, &renamed.spans, &sources);
    Ok(Front { diagnostics, sources, module, spans: renamed.spans, checked, decls, declarations, parted: false })
}

/// A renamed module put in dependency order, given what `prepare` says of
/// it, and checked with `check`. If a search there took one of the
/// package's hints before that hint was checked (see the checker's
/// `TypeCheckResult::ahead`), the order missed a dependency, which a search
/// finds where nothing names it: the module is put in order again with
/// those as dependencies, each hint before what needs it (or with it, if
/// they need each other), and checked again, as what was checked first
/// cannot be trusted to end or to run. Only a module whose hints are
/// written after what needs them is checked twice.
pub fn ordered_and_checked(
    renamed: idyllic_hir::Module,
    prepare: impl Fn(&mut idyllic_hir::Module),
    check: impl Fn(&idyllic_hir::Module) -> typecheck::TypeCheckResult,
) -> (idyllic_hir::Module, typecheck::TypeCheckResult) {
    let again = renamed.clone();
    let mut module = scc::scc_module(renamed);
    prepare(&mut module);
    let checked = check(&module);
    if checked.ahead.is_empty() {
        return (module, checked);
    }
    let mut module = scc::scc_module_with(again, &checked.ahead);
    prepare(&mut module);
    let checked = check(&module);
    (module, checked)
}

/// A package as an editor reads it: every module renamed together, in one
/// batch, whatever its parts (see [`crate::parts`]), so that every name
/// written anywhere in it is resolved against one table; and, if asked,
/// checked. A module that does not parse is read as if it were empty, so
/// that the others still say what they can.
pub struct Analysis {
    /// Every diagnostic, in pass order.
    pub diagnostics: Vec<Diagnostic>,
    /// Every file read, the package's modules first and the prelude's last.
    pub sources: SourceMap,
    pub module: idyllic_hir::Module,
    pub spans: idyllic_hir::SpanTable,
    /// Every name written, bound or used, where it is (see
    /// [`rename::Occurrence`]).
    pub occurrences: Vec<rename::Occurrence>,
    /// The package checked, if that was asked for.
    pub checked: Option<typecheck::TypeCheckResult>,
}

/// Read and rename a package whole, against `deps` and Std, and with
/// `check`, type check it: see [`Analysis`]. Nothing is lowered or run.
pub fn analyse_package(package: &PackageSource, deps: Deps<'_>, check: bool) -> Analysis {
    with_std(&package.name, deps, |deps| analyse_with(package, deps, check, false))
}

/// [`analyse_package`], checked as a program is: its expression, or `main ()`,
/// is [`typecheck::TypeCheckResult::program`], and so it can be lowered.
pub fn analyse_program(package: &PackageSource, deps: Deps<'_>) -> Analysis {
    with_std(&package.name, deps, |deps| analyse_with(package, deps, true, true))
}

fn analyse_with(package: &PackageSource, deps: Deps<'_>, check: bool, entry: bool) -> Analysis {
    let mut diagnostics = Vec::new();
    let mut sources = SourceMap::default();
    let mut files: Vec<Lexed> = package.modules.iter().map(|m| lex(&mut sources, &m.file, &m.text, &mut diagnostics)).collect();
    let prelude_file = lex(&mut sources, "<prelude>", PRELUDE, &mut diagnostics);
    // the macros written in Idyll, run, and what they wrote put in their
    // calls' places (docs/MACROS.md)
    crate::macros::expand(package, deps, &MACRO_OPTIONS, &mut files, &mut sources, &mut diagnostics);
    let paths: Vec<Vec<String>> = package.modules.iter().map(|m| m.path.clone()).collect();
    let texts: Vec<&str> = package.modules.iter().map(|m| m.text.as_str()).collect();
    let parts = crate::parts::parts(&package.name, &paths, &texts);
    let fixity = fixities(deps.all, &prelude_file, &files, &parts, &mut diagnostics);
    // every module with every module's fixities, as a package read whole is
    let asts: Vec<idyllic_ast::Program> = files
        .iter()
        .map(|f| match parse(f, &fixity.whole, &package.cfg, &mut diagnostics) {
            Some(program) => program,
            None => idyllic_ast::Program {
                datas: Vec::new(),
                effects: Vec::new(),
                decls: Vec::new(),
                uses: Vec::new(),
                visibility: Vec::new(),
                terminating: Vec::new(),
                tests: Vec::new(),
                exports: Vec::new(),
                extracts: Vec::new(),
                hints: Vec::new(),
                match_patterns: Vec::new(),
                linear: false,
                body: None,
                modules: Vec::new(),
            },
        })
        .collect();
    // what derives write, as the package is compiled with it (docs/ELAB.md):
    // its names are bound in files of their own, never in the package's
    let mut asts = asts;
    let opts = Options { debug: false, style: diagnostics::OutputStyle::PLAIN, live: false };
    crate::derive::expand(package, deps, &opts, &mut asts, &fixity.whole, &mut sources, &mut diagnostics);
    let Some(prelude) = parse(&prelude_file, &fixity.whole, &package.cfg.platform(), &mut diagnostics) else {
        panic!("the prelude does not parse: {diagnostics:#?}")
    };
    // the root first, then each module after those it uses, as the parts
    // come
    let mut order: Vec<usize> = parts.iter().flat_map(|p| p.modules.iter().copied()).collect();
    order.retain(|&i| i != 0);
    order.insert(0, 0);
    let dirs: Vec<Option<std::path::PathBuf>> = (0..package.modules.len()).map(|i| package.module_dir(i)).collect();
    let modules: Vec<rename::ModuleSource<'_>> = order
        .iter()
        .map(|&i| rename::ModuleSource { path: package.modules[i].path.clone(), program: &asts[i], dir: dirs[i].as_deref() })
        .collect();
    let direct: Vec<(&str, &idyllic_hir::PackageNames)> = deps.direct.iter().map(|(n, p)| (*n, &p.names)).collect();
    let first_unique = deps.first_unique.max(idyllic_builtins::FIRST_USER_UNIQUE);
    let mut renamed = rename::rename_package(&package.name, &modules, &prelude, &direct, first_unique, package.linear);
    renamed.module.version = package.version.clone();
    diagnostics.extend(renamed.errors.iter().map(rename::RenameError::to_diagnostic));
    let node_count = renamed.spans.len();
    let (module, checked) = match check {
        true => {
            let (module, checked) = ordered_and_checked(renamed.module, |_| (), |module| typecheck::check_module(module, node_count, entry, deps.all));
            diagnostics.extend(typecheck::diagnostics(&checked.errors, &renamed.spans));
            (module, Some(checked))
        }
        false => (scc::scc_module(renamed.module), None),
    };
    // of the things a field read or updated may be, the one the checker
    // took; all of them, where it took none or was not asked
    let mut occurrences = renamed.occurrences;
    if let Some(checked) = &checked {
        occurrences.retain(|o| o.choice.is_none_or(|(node, meant)| checked.choices.get(&node).is_none_or(|&c| c == meant)));
    }
    Analysis { diagnostics, sources, module, spans: renamed.spans, occurrences, checked }
}

/// Where a package built to be debugged was written (see
/// [`Deps::debug_info`]): each of its modules' files, by where its text is
/// among `sources` (its modules', in order, come first), and the span of
/// each node of it. `None` for a build not to be debugged.
fn places(package: &PackageSource, debug_info: Option<&std::path::Path>, sources: &SourceMap, spans: &idyllic_hir::SpanTable) -> Option<std::rc::Rc<typecheck::Places>> {
    let dir = debug_info?;
    let symbol = match &package.version {
        Some(v) => format!("{}@{v}", package.name),
        None => package.name.clone(),
    };
    let dir = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    let files = package
        .modules
        .iter()
        .zip(sources.files())
        .map(|(m, f)| {
            let written = std::path::Path::new(&m.file);
            // (named from the package's directory, or, a lone file, from
            // where the compiler was asked to read it)
            let path = match written.is_absolute() {
                true => written.to_path_buf(),
                false => [dir.join(written), written.to_path_buf()].into_iter().find(|p| p.is_file()).unwrap_or_else(|| dir.join(written)),
            };
            let path = path.canonicalize().unwrap_or(path);
            let name = path.strip_prefix(&dir).map_or_else(|_| m.file.clone(), |p| p.to_string_lossy().replace('\\', "/"));
            let file = typecheck::core::SourceFile { package: symbol.clone(), name, path: path.to_string_lossy().into_owned() };
            (f.base, f.end(), std::rc::Rc::new(file))
        })
        .collect();
    Some(std::rc::Rc::new(typecheck::Places { spans: spans.clone(), files }))
}

/// What a part is known by, its modules' paths, and a fingerprint of what it
/// is compiled from (see [`PartStore`]): `imported` are the keys of the
/// parts before it, of which it imports those its [`crate::parts::Part`]
/// says.
fn part_key(package: &PackageSource, part: &crate::parts::Part, first: usize, visibility: bool, imported: &[u64], salt: u64) -> (String, u64) {
    use std::hash::Hasher;
    let mut h = std::hash::DefaultHasher::new();
    let text = |h: &mut std::hash::DefaultHasher, s: &str| {
        h.write_usize(s.len());
        h.write(s.as_bytes());
    };
    h.write_u64(salt);
    text(&mut h, &package.name);
    text(&mut h, package.version.as_deref().unwrap_or(""));
    h.write_u8(u8::from(package.linear) | u8::from(visibility) << 1);
    text(&mut h, &package.cfg.key());
    h.write_usize(first);
    let mut paths = Vec::new();
    for &i in &part.modules {
        let m = &package.modules[i];
        paths.push(m.path.join("."));
        text(&mut h, &m.path.join("."));
        text(&mut h, &m.file);
        text(&mut h, &m.text);
    }
    for &j in &part.imports {
        h.write_u64(imported[j]);
    }
    (paths.join("+"), h.finish())
}

/// `key`, a part's (see [`part_key`]), with the files it embedded with
/// `includeStr` and their digests: what the parts that import it are keyed
/// by, so that a file edited is a change to them too. The same `key` for a
/// part that embeds nothing.
fn embedded_key(key: u64, embedded: &[(String, u64)]) -> u64 {
    use std::hash::Hasher;
    if embedded.is_empty() {
        return key;
    }
    let mut h = std::hash::DefaultHasher::new();
    h.write_u64(key);
    for (file, digest) in embedded {
        h.write_usize(file.len());
        h.write(file.as_bytes());
        h.write_u64(*digest);
    }
    h.finish()
}

/// Where each part of a package starts naming its things: on a boundary of
/// this many uniques after the part before it, so that a part that grows
/// moves the parts after it only once it passes one.
const PART_CHUNK: usize = 1 << 12;

/// A package of several parts (see [`crate::parts`]), compiled a part at a
/// time, each against the packages it depends on and its own parts that it
/// imports: the root's part checked last, its result the package's, with
/// the parts made one compiled package. A part that does not check stops
/// the parts that import it, and its result is the package's.
///
/// With [`Deps::parallel_parts`], the parts that do not import each other
/// are checked at the same time (see [`parted_at_once`]).
#[allow(clippy::too_many_arguments)]
fn parted(
    package: &PackageSource,
    deps: Deps<'_>,
    asts: &[idyllic_ast::Program],
    prelude: &idyllic_ast::Program,
    parts: &[crate::parts::Part],
    entry: bool,
    mut diagnostics: Vec<Diagnostic>,
    sources: SourceMap,
    // how each part's operators group is part of what it is read with
    (fixity_salts, own_fixities): (Vec<u64>, Vec<(String, idyllic_ast::Fixity)>),
) -> Front {
    let programs: Vec<&idyllic_ast::Program> = asts.iter().collect();
    let visibility_mentioned = rename::package_mentions_visibility(&programs);
    let inputs = PartInputs { package, asts, prelude, sources: &sources, visibility_mentioned, entry, debug_info: deps.debug_info };
    if deps.parallel_parts && parts.len() * PART_WINDOW <= PACKAGE_SLOT {
        let salts = PartSalts { fixity: &fixity_salts, debugged: debugged_salt(deps), store: deps.parts.map_or(0, |s| s.salt()) };
        if let Some(done) = parted_at_once(&inputs, deps, parts, &salts) {
            return finish_parted(done, &inputs, deps, parts, diagnostics, sources.clone(), own_fixities);
        }
        // (a part outgrew its window: checked one after another instead)
    }
    let direct: Vec<(&str, &idyllic_hir::PackageNames)> = deps.direct.iter().map(|(n, p)| (*n, &p.names)).collect();
    let mut compiled: Vec<Option<CompiledPackage>> = Vec::new();
    let mut declared = Vec::new();
    let mut decls: Vec<(usize, String, String)> = Vec::new();
    let mut failed = None;
    let mut next = deps.first_unique.max(idyllic_builtins::FIRST_USER_UNIQUE);
    let mut last = None;
    let mut keys: Vec<u64> = Vec::new();
    for (index, part) in parts.iter().enumerate() {
        let fixity_salt = fixity_salts.get(index).copied().unwrap_or(0);
        // a part that imports one that did not check is not checked
        let imported: Option<Vec<&CompiledPackage>> = part.imports.iter().map(|&j| compiled[j].as_ref()).collect();
        let Some(imported) = imported else {
            compiled.push(None);
            keys.push(0);
            continue;
        };
        // one compiled before from just these inputs is read back
        // (a part built to be debugged is another part than one that is not)
        let (id, key) = part_key(package, part, next, visibility_mentioned, &keys, deps.parts.map_or(0, |s| s.salt()) ^ fixity_salt ^ debugged_salt(deps));
        keys.push(key);
        let kept = if part.root { None } else { deps.parts.and_then(|s| s.load(&id, key)) };
        if let Some(kept) = kept {
            next = kept.uniques.end.div_ceil(PART_CHUNK) * PART_CHUNK;
            keys[index] = embedded_key(key, &kept.embedded);
            compiled.push(Some(kept));
            continue;
        }
        let done = check_part(&inputs, part, deps.all, &direct, &imported, next);
        // (what imports it is compiled from what it embedded too)
        keys[index] = embedded_key(key, &done.embedded);
        // (checking may have made more: see `Checker::declare_recursive`)
        next = done.end.div_ceil(PART_CHUNK) * PART_CHUNK;
        declared.extend(done.declared);
        // (where in the sources each is: the order they were written, all
        // parts together, below)
        decls.extend(done.decls);
        let checked = done.checked;
        let wrong = done.said.iter().any(Diagnostic::is_error);
        if let (true, Some(store), Some(cp)) = (done.said.is_empty() && !part.root, deps.parts, &checked.compiled) {
            store.store(&id, key, cp);
        }
        diagnostics.extend(done.said);
        compiled.push(if wrong { None } else { checked.compiled.clone() });
        if wrong {
            if failed.is_none() {
                failed = Some((done.module, done.spans, checked));
            }
        } else if part.root {
            last = Some((done.module, done.spans, checked));
        }
    }
    let ((module, spans, mut checked), whole) = match (failed, last) {
        (Some(f), _) => (f, false),
        (None, Some(root)) => (root, true),
        (None, None) => unreachable!("the root's part is checked once every part before it is"),
    };
    if whole {
        // the package, whole: what is stored, imported and linked
        let parts = compiled.into_iter().map(|c| c.expect("every part checked")).collect();
        let mut merged = typecheck::packages::merge(parts);
        merged.fixities = own_fixities;
        checked.compiled = Some(merged);
    }
    decls.sort_by_key(|(at, ..)| *at);
    let decls = decls.into_iter().map(|(_, x, ty)| (x, ty)).collect();
    Front { diagnostics, sources, module, spans, checked, decls, declarations: declared, parted: true }
}

/// What a part of a package is checked from, besides the packages and the
/// parts it is checked against.
struct PartInputs<'a> {
    package: &'a PackageSource,
    asts: &'a [idyllic_ast::Program],
    prelude: &'a idyllic_ast::Program,
    sources: &'a SourceMap,
    visibility_mentioned: bool,
    entry: bool,
    debug_info: Option<&'a std::path::Path>,
}

/// A part of a package, checked.
struct PartChecked {
    module: idyllic_hir::Module,
    spans: idyllic_hir::SpanTable,
    checked: typecheck::TypeCheckResult,
    /// what renaming and checking it said
    said: Vec<Diagnostic>,
    /// the files it embedded with `includeStr`, and their digests
    embedded: Vec<(String, u64)>,
    declared: Vec<Declaration>,
    /// its definitions' types, each by where in the sources it is
    decls: Vec<(usize, String, String)>,
    /// the unique after the last it named anything with
    end: usize,
}

/// A part of a package renamed and checked, its own things named from
/// `first` on, against `all`, every package the package depends on, and
/// `imported`, the compiled parts it imports.
fn check_part(
    inputs: &PartInputs<'_>,
    part: &crate::parts::Part,
    all: &[&CompiledPackage],
    direct: &[(&str, &idyllic_hir::PackageNames)],
    imported: &[&CompiledPackage],
    first: usize,
) -> PartChecked {
    let PartInputs { package, asts, prelude, sources, visibility_mentioned, entry, debug_info } = *inputs;
    let dirs: Vec<Option<std::path::PathBuf>> = part.modules.iter().map(|&i| package.module_dir(i)).collect();
    let modules: Vec<rename::ModuleSource<'_>> = part
        .modules
        .iter()
        .zip(&dirs)
        .map(|(&i, dir)| rename::ModuleSource { path: package.modules[i].path.clone(), program: &asts[i], dir: dir.as_deref() })
        .collect();
    let siblings: Vec<&idyllic_hir::PackageNames> = imported.iter().map(|p| &p.names).collect();
    let at = rename::PartOf { siblings: &siblings, root: part.root, visibility_mentioned };
    let mut renamed = rename::rename_part(&package.name, &modules, prelude, direct, first, package.linear, at);
    renamed.module.version = package.version.clone();
    let mut said: Vec<Diagnostic> = renamed.errors.iter().map(rename::RenameError::to_diagnostic).collect();
    let all: Vec<&CompiledPackage> = all.iter().copied().chain(imported.iter().copied()).collect();
    let node_count = renamed.spans.len();
    let placed = places(package, debug_info, sources, &renamed.spans);
    let (module, mut checked) = ordered_and_checked(renamed.module, |_| (), |module| {
        typecheck::check_module_placed(module, node_count, entry && part.root, &all, placed.clone())
    });
    if let Some(compiled) = checked.compiled.as_mut() {
        compiled.embedded = renamed.embedded.clone();
    }
    said.extend(typecheck::diagnostics(&checked.errors, &renamed.spans));
    let end = checked.compiled.as_ref().map_or(module.uniques.1, |cp| cp.uniques.end);
    let declared = declarations(&checked, &renamed.spans, sources);
    let decls = checked.decl_types.iter().map(|(id, x, ty)| (renamed.spans.get(*id).map_or(usize::MAX, |s| s.start), x.clone(), ty.to_string())).collect();
    PartChecked { module, spans: renamed.spans, checked, said, embedded: renamed.embedded, declared, decls, end }
}

/// What a part built to be debugged is keyed by besides (see
/// [`part_key`]): it is another part than one that is not.
fn debugged_salt(deps: Deps<'_>) -> u64 {
    deps.debug_info.map_or(0, |d| {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        d.hash(&mut h);
        h.finish() | 1
    })
}

/// How many uniques each part of a package has to name its things with when
/// its parts are checked at the same time (see [`Deps::parallel_parts`]): the
/// root's part, last, has the rest of the package's.
pub const PART_WINDOW: usize = 1 << 20;

/// How many uniques a build gives each package: room for 4,096 parts'
/// windows. A package of more parts than that is checked a part at a time.
pub const PACKAGE_SLOT: usize = 1 << 32;

/// What a part's key is salted with (see [`part_key`]).
struct PartSalts<'a> {
    fixity: &'a [u64],
    debugged: u64,
    store: u64,
}

/// What checking a part said, the types of its definitions (each by where
/// it is in the sources) and what it declares.
type PartSaid = (Vec<Diagnostic>, Vec<(usize, String, String)>, Vec<Declaration>);

/// A package's parts checked at the same time: what [`finish_parted`] makes
/// the package from.
struct AtOnce {
    compiled: Vec<Option<CompiledPackage>>,
    /// what each part said, the types of its definitions and what it
    /// declares, by part
    said: Vec<PartSaid>,
    /// the first part that did not check
    failed: Option<usize>,
    /// the root's part, checked, if every part it imports checked
    root: Option<PartChecked>,
    /// where each part starts naming its things
    firsts: Vec<usize>,
}

/// The parts of a package but the root's, each checked on a thread of its
/// own once the parts it imports are, as many at a time as the computer
/// has cores; `None` if one named more things than its window has room for
/// (see [`PART_WINDOW`]).
///
/// The compiler's values are not shared between threads (they are counted
/// with `Rc`): a thread is given the packages and the parts it is checked
/// against as bytes, which it reads back once, as the standard library is
/// (see [`crate::stdlib::compiled`]).
fn parted_at_once(inputs: &PartInputs<'_>, deps: Deps<'_>, parts: &[crate::parts::Part], salts: &PartSalts<'_>) -> Option<AtOnce> {
    use std::sync::{mpsc, Arc, Mutex};
    let n = parts.len();
    let root = n - 1;
    debug_assert!(parts[root].root, "the root's part is last");
    let base = deps.first_unique.max(idyllic_builtins::FIRST_USER_UNIQUE);
    let first = |k: usize| base + k * PART_WINDOW;
    // the packages it is checked against, as the threads are given them:
    // the standard library they have of their own
    let std_package = crate::stdlib::compiled();
    let dep_bytes: Vec<Option<Vec<u8>>> = deps
        .all
        .iter()
        .map(|p| (!std::ptr::eq(*p, &*std_package)).then(|| postcard::to_allocvec(*p).expect("a compiled package serializes")))
        .collect();
    let direct: Option<Vec<(String, usize)>> =
        deps.direct.iter().map(|(name, p)| deps.all.iter().position(|q| std::ptr::eq(*q, *p)).map(|i| (name.to_string(), i))).collect();
    let direct = direct?;

    struct Job {
        index: usize,
        first: usize,
        imported: Vec<(usize, Arc<Vec<u8>>)>,
    }
    struct Done {
        index: usize,
        compiled: Option<Vec<u8>>,
        said: Vec<Diagnostic>,
        embedded: Vec<(String, u64)>,
        decls: Vec<(usize, String, String)>,
        declared: Vec<SentDeclaration>,
        end: usize,
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum State {
        Waiting,
        Running,
        /// checked, or read back: whether it can be imported
        Done(bool),
    }
    let mut state = vec![State::Waiting; root];
    let mut compiled: Vec<Option<CompiledPackage>> = (0..n).map(|_| None).collect();
    let mut bytes: Vec<Option<Arc<Vec<u8>>>> = vec![None; root];
    let mut keys = vec![0u64; n];
    let mut ids: Vec<String> = vec![String::new(); n];
    let mut said: Vec<PartSaid> = (0..n).map(|_| Default::default()).collect();
    let mut wrong = vec![false; n];
    let mut overflowed = false;
    let workers = std::thread::available_parallelism().map_or(1, |c| c.get()).min(root).max(1);
    let dep_bytes = &dep_bytes;
    let direct = &direct;
    std::thread::scope(|s| {
        let (jobs, taken) = mpsc::channel::<Job>();
        let taken = Arc::new(Mutex::new(taken));
        let (finished, results) = mpsc::channel::<std::thread::Result<Done>>();
        for _ in 0..workers {
            let taken = Arc::clone(&taken);
            let finished = finished.clone();
            std::thread::Builder::new()
                .stack_size(WORKER_STACK)
                .spawn_scoped(s, move || {
                    // what it is checked against, read back once
                    let std_package = crate::stdlib::compiled();
                    let mine: Vec<Option<CompiledPackage>> =
                        dep_bytes.iter().map(|b| b.as_ref().map(|b| postcard::from_bytes(b).expect("a compiled package reads back"))).collect();
                    let all: Vec<&CompiledPackage> = mine.iter().map(|p| p.as_ref().unwrap_or(&*std_package)).collect();
                    let direct: Vec<(&str, &idyllic_hir::PackageNames)> = direct.iter().map(|(name, i)| (name.as_str(), &all[*i].names)).collect();
                    let mut have: std::collections::HashMap<usize, CompiledPackage> = std::collections::HashMap::new();
                    loop {
                        let job = taken.lock().expect("no thread panics holding the jobs").recv();
                        let Ok(job) = job else { break };
                        for (j, b) in &job.imported {
                            have.entry(*j).or_insert_with(|| postcard::from_bytes(b).expect("a compiled part reads back"));
                        }
                        let part = &parts[job.index];
                        let imported: Vec<&CompiledPackage> = part.imports.iter().map(|j| &have[j]).collect();
                        let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            let done = check_part(inputs, part, &all, &direct, &imported, job.first);
                            let wrong = done.said.iter().any(Diagnostic::is_error);
                            Done {
                                index: job.index,
                                compiled: done
                                    .checked
                                    .compiled
                                    .as_ref()
                                    .filter(|_| !wrong)
                                    .map(|cp| postcard::to_allocvec(cp).expect("a compiled part serializes")),
                                said: done.said,
                                embedded: done.embedded,
                                decls: done.decls,
                                declared: done.declared.iter().map(SentDeclaration::from).collect(),
                                end: done.end,
                            }
                        }));
                        if finished.send(ran).is_err() {
                            break;
                        }
                    }
                })
                .expect("a thread starts");
        }
        drop(finished);
        let mut running = 0;
        loop {
            // every part whose imports are done: not checked if one of them
            // did not check, read back if it was kept, or else handed out
            let mut moved = true;
            while moved && !overflowed {
                moved = false;
                for k in 0..root {
                    if state[k] != State::Waiting || parts[k].imports.iter().any(|&j| matches!(state[j], State::Waiting | State::Running)) {
                        continue;
                    }
                    moved = true;
                    if parts[k].imports.iter().any(|&j| state[j] == State::Done(false)) {
                        state[k] = State::Done(false);
                        continue;
                    }
                    let salt = salts.store ^ salts.fixity.get(k).copied().unwrap_or(0) ^ salts.debugged;
                    let (id, key) = part_key(inputs.package, &parts[k], first(k), inputs.visibility_mentioned, &keys, salt);
                    keys[k] = key;
                    if let Some(kept) = deps.parts.and_then(|s| s.load(&id, key)) {
                        keys[k] = embedded_key(key, &kept.embedded);
                        bytes[k] = Some(Arc::new(postcard::to_allocvec(&kept).expect("a compiled part serializes")));
                        compiled[k] = Some(kept);
                        state[k] = State::Done(true);
                        continue;
                    }
                    ids[k] = id;
                    let imported = parts[k].imports.iter().map(|&j| (j, Arc::clone(bytes[j].as_ref().expect("an imported part checked")))).collect();
                    jobs.send(Job { index: k, first: first(k), imported }).expect("the threads wait for parts");
                    state[k] = State::Running;
                    running += 1;
                }
            }
            if running == 0 {
                break;
            }
            let done = match results.recv().expect("a thread answers") {
                Ok(done) => done,
                Err(panicked) => std::panic::resume_unwind(panicked),
            };
            running -= 1;
            let k = done.index;
            overflowed |= done.end > first(k) + PART_WINDOW;
            // (kept by the key it was checked by; what imports it is keyed by
            // what it embedded too)
            let key = keys[k];
            keys[k] = embedded_key(key, &done.embedded);
            wrong[k] = done.said.iter().any(Diagnostic::is_error);
            if let Some(b) = done.compiled {
                let cp: CompiledPackage = postcard::from_bytes(&b).expect("a compiled part reads back");
                if let (true, Some(store)) = (done.said.is_empty(), deps.parts) {
                    store.store(&ids[k], key, &cp);
                }
                compiled[k] = Some(cp);
                bytes[k] = Some(Arc::new(b));
            }
            state[k] = State::Done(!wrong[k]);
            let declared = done.declared.into_iter().map(SentDeclaration::into_declaration).collect();
            said[k] = (done.said, done.decls, declared);
        }
        drop(jobs);
    });
    if overflowed {
        return None;
    }
    // the root's part, here, last, as when the parts are checked one after
    // another
    let root_imports: Option<Vec<&CompiledPackage>> = parts[root].imports.iter().map(|&j| compiled[j].as_ref()).collect();
    let mut failed = (0..root).find(|&k| wrong[k]);
    let mut root_checked = None;
    if let Some(imported) = root_imports {
        let direct: Vec<(&str, &idyllic_hir::PackageNames)> = deps.direct.iter().map(|(n, p)| (*n, &p.names)).collect();
        let mut done = check_part(inputs, &parts[root], deps.all, &direct, &imported, first(root));
        let wrong = done.said.iter().any(Diagnostic::is_error);
        if wrong && failed.is_none() {
            failed = Some(root);
        }
        if !wrong {
            compiled[root] = done.checked.compiled.clone();
        }
        said[root] = (std::mem::take(&mut done.said), std::mem::take(&mut done.decls), std::mem::take(&mut done.declared));
        root_checked = Some(done);
    }
    Some(AtOnce { compiled, said, failed, root: root_checked, firsts: (0..n).map(first).collect() })
}

/// The package [`parted_at_once`] checked, made as [`parted`] makes it: its
/// result that of the first part that did not check, checked again here for
/// it, or else of the root's part.
fn finish_parted(
    done: AtOnce,
    inputs: &PartInputs<'_>,
    deps: Deps<'_>,
    parts: &[crate::parts::Part],
    mut diagnostics: Vec<Diagnostic>,
    sources: SourceMap,
    own_fixities: Vec<(String, idyllic_ast::Fixity)>,
) -> Front {
    let AtOnce { compiled, said, failed, root, firsts } = done;
    let mut declared = Vec::new();
    let mut decls: Vec<(usize, String, String)> = Vec::new();
    for (s, d, dl) in said {
        diagnostics.extend(s);
        decls.extend(d);
        declared.extend(dl);
    }
    let last = parts.len() - 1;
    let (PartChecked { module, spans, mut checked, .. }, whole) = match failed {
        Some(k) if k == last => (root.expect("the root's part was checked"), false),
        Some(k) => {
            let imported: Vec<&CompiledPackage> = parts[k].imports.iter().map(|&j| compiled[j].as_ref().expect("a part checked is checked against parts that checked")).collect();
            let direct: Vec<(&str, &idyllic_hir::PackageNames)> = deps.direct.iter().map(|(n, p)| (*n, &p.names)).collect();
            (check_part(inputs, &parts[k], deps.all, &direct, &imported, firsts[k]), false)
        }
        None => (root.expect("the root's part is checked once every part before it is"), true),
    };
    if whole {
        // the package, whole: what is stored, imported and linked
        let parts = compiled.into_iter().map(|c| c.expect("every part checked")).collect();
        let mut merged = typecheck::packages::merge(parts);
        merged.fixities = own_fixities;
        checked.compiled = Some(merged);
    }
    decls.sort_by_key(|(at, ..)| *at);
    let decls = decls.into_iter().map(|(_, x, ty)| (x, ty)).collect();
    Front { diagnostics, sources, module, spans, checked, decls, declarations: declared, parted: true }
}

/// How big a stack a thread that checks a part has: what the commands run
/// on (see `STACK` in `main.rs`), as the compiler walks a program's
/// structure recursively.
const WORKER_STACK: usize = 256 << 20;

/// A [`Declaration`] as it is sent between threads: its type as bytes,
/// read back on the thread it is sent to.
struct SentDeclaration {
    name: String,
    kind: typecheck::DeclKind,
    ty: Vec<u8>,
    shown: String,
    prelude: bool,
    span: Span,
    file: String,
    line: usize,
    column: usize,
    doc: Option<String>,
    package: Option<String>,
}

impl From<&Declaration> for SentDeclaration {
    fn from(d: &Declaration) -> SentDeclaration {
        SentDeclaration {
            name: d.name.clone(),
            kind: d.kind,
            ty: postcard::to_allocvec(&*d.ty).expect("a type serializes"),
            shown: d.shown.clone(),
            prelude: d.prelude,
            span: d.span,
            file: d.file.clone(),
            line: d.line,
            column: d.column,
            doc: d.doc.clone(),
            package: d.package.clone(),
        }
    }
}

impl SentDeclaration {
    fn into_declaration(self) -> Declaration {
        let SentDeclaration { name, kind, ty, shown, prelude, span, file, line, column, doc, package } = self;
        let ty = std::rc::Rc::new(postcard::from_bytes(&ty).expect("a type reads back"));
        Declaration { name, kind, ty, shown, prelude, span, file, line, column, doc, package }
    }
}

pub fn declarations(checked: &typecheck::TypeCheckResult, spans: &idyllic_hir::SpanTable, sources: &SourceMap) -> Vec<Declaration> {
    // (each file's lines, found once: a file declares many things)
    let mut indexed: std::collections::HashMap<usize, (LineIndex, Vec<&str>)> = std::collections::HashMap::new();
    checked
        .catalog
        .iter()
        .filter_map(|d| {
            let span = spans.get(d.node)?;
            let (id, offset) = sources.locate(span.start)?;
            let file = sources.file(id);
            let (index, lines) = indexed.entry(id).or_insert_with(|| (LineIndex::new(&file.text), file.text.lines().collect()));
            let (line, column) = index.line_col(offset);
            // a definition's signature and equations are all its own: it is
            // written where the first of them is, under its comment
            let last = d.name.rsplit('.').next().unwrap_or(&d.name);
            let line = own_lines_from(lines, line, last);
            Some(Declaration {
                name: d.name.clone(),
                kind: d.kind,
                ty: d.ty.clone(),
                shown: d.ty.to_string(),
                prelude: d.prelude,
                span,
                file: file.name.clone(),
                line: line + 1,
                column: column + 1,
                doc: doc_above(lines, line),
                package: None,
            })
        })
        .collect()
}

/// The first of the lines, ending at line `line` (zero-based), that a
/// definition of `name` is written on: its signature and equations each
/// start with it.
fn own_lines_from(lines: &[&str], line: usize, name: &str) -> usize {
    let own = |l: &str| {
        let rest = l.strip_prefix(name).or_else(|| l.strip_prefix(&format!("({name})")));
        rest.is_some_and(|r| r.starts_with([' ', ':']))
    };
    let mut first = line.min(lines.len());
    while first > 0 && own(lines[first - 1]) {
        first -= 1;
    }
    first
}

/// What a package depended on gives its dependents, as declarations: each
/// public name, written in full (`Std.Collections.List.map`), with its type.
pub fn exported(package: &str, p: &CompiledPackage) -> Vec<Declaration> {
    use typecheck::DeclKind;
    let types: std::collections::HashMap<usize, &std::rc::Rc<typecheck::core::Core>> =
        p.constants.iter().map(|c| (c.unique, &c.ty)).collect();
    let datas: std::collections::HashSet<usize> = p.datas.iter().map(|(u, _)| *u).collect();
    let ctors: std::collections::HashSet<usize> = p.ctors.iter().map(|(u, _)| *u).collect();
    let effects: std::collections::HashSet<usize> = p.effects.iter().map(|(u, _)| *u).collect();
    let ops: std::collections::HashSet<usize> = p.ops.iter().map(|(u, _)| *u).collect();
    // each public name, with what a dependent writes before it: its
    // module's path, and for a constructor its type's
    let mut public: Vec<(Vec<String>, String, usize)> = Vec::new();
    for (path, name, u, vis) in &p.names.exports {
        if *vis != idyllic_ast::Visibility::Public {
            continue;
        }
        public.push((path.clone(), name.clone(), *u));
        if let Some((_, _, members)) = p.names.types.iter().find(|(t, ..)| t == u) {
            let under: Vec<String> = path.iter().cloned().chain(std::iter::once(name.clone())).collect();
            public.extend(members.iter().map(|(c, cu)| (under.clone(), c.clone(), *cu)));
        }
    }
    let mut seen = std::collections::HashSet::new();
    public.retain(|(path, name, u)| seen.insert((path.clone(), name.clone(), *u)));
    let mut out = Vec::new();
    for (path, name, u) in &public {
        let Some(ty) = types.get(u) else { continue };
        let kind = if datas.contains(u) {
            DeclKind::Type
        } else if ctors.contains(u) {
            DeclKind::Constructor
        } else if effects.contains(u) {
            DeclKind::Effect
        } else if ops.contains(u) {
            DeclKind::Operation
        } else {
            DeclKind::Value
        };
        let full = std::iter::once(package.to_string()).chain(path.iter().cloned()).chain(std::iter::once(name.clone()));
        out.push(Declaration {
            name: full.collect::<Vec<_>>().join("."),
            kind,
            ty: (*ty).clone(),
            shown: ty.to_string(),
            prelude: false,
            span: Span::new(0, 0),
            file: format!("<{package}>"),
            line: 0,
            column: 0,
            doc: None,
            package: Some(package.to_string()),
        });
    }
    out
}

/// The `--` comment on the lines just above line `line` (zero-based) of
/// `lines`, without its dashes.
fn doc_above(lines: &[&str], line: usize) -> Option<String> {
    let mut doc: Vec<&str> = lines[..line.min(lines.len())]
        .iter()
        .rev()
        .map(|l| l.trim())
        .take_while(|l| l.starts_with("--"))
        .map(|l| {
            let text = l.trim_start_matches('-');
            text.strip_prefix(' ').unwrap_or(text)
        })
        .collect();
    doc.reverse();
    (!doc.is_empty()).then(|| doc.join("\n"))
}

/// The rest of the pipeline, for a program checked (and linked).
pub(crate) fn finish(
    mut checked: typecheck::TypeCheckResult,
    diagnostics: Vec<Diagnostic>,
    sources: SourceMap,
    decls: Vec<(String, String)>,
    hir: Option<String>,
    stage: Stage,
) -> Output {
    let ran_main = checked.ran_main;
    // only a program that checks is lowered and run, and only one with a
    // program: what only declares has nothing to run
    let runs = !diagnostics.iter().any(Diagnostic::is_error) && checked.program.is_some();
    let ran = match stage {
        _ if !runs => None,
        Stage::Check | Stage::Link => None,
        Stage::Lower => Some(evaluate(&mut checked, None)),
        Stage::LowerMarked => Some(match lower_checked(&mut checked, true) {
            Ok(cut) => Ran { cut: Some(cut), not_lowered: Vec::new(), evaluation: None, printed: String::new(), errors: String::new() },
            Err(why) => Ran { cut: None, not_lowered: why, evaluation: None, printed: String::new(), errors: String::new() },
        }),
        Stage::Run(running) => Some(evaluate(&mut checked, Some(&running))),
    };
    let (cut, not_lowered, evaluation, printed, errors) = match ran {
        Some(r) => (r.cut, r.not_lowered, r.evaluation, r.printed, r.errors),
        None => (None, Vec::new(), None, String::new(), String::new()),
    };

    Output {
        diagnostics,
        cut,
        not_lowered,
        evaluation,
        printed,
        errors,
        ran_main,
        body_type: checked.body_type.as_ref().map(|ty| idyllic_typecheck::number_metas(&mut Default::default(), &ty.to_string())),
        decls,
        hir,
        checked: Some(checked),
        sources,
        declarations: Vec::new(),
    }
}

/// An interactive session: the declarations entered so far stay in scope for
/// later entries.
///
/// They are kept as source, and checked again in front of each new entry.
/// That is slower than keeping the checker's state, but it cannot get out of
/// step with it, and a REPL's worth of declarations checks in no time.
#[derive(Default)]
pub struct Session {
    source: String,
    /// how many definitions `source` makes
    seen: usize,
}

/// How far [`Session::enter_in`] takes an entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// check it, and no more; nor does it extend the session
    Check,
    /// and lower it, for whoever runs it some other way
    Lower,
    /// and run it on Glade
    Run,
}

/// The result of one entry.  Spans in `output` index `source`, which is the
/// session's declarations followed by the entry.
pub struct Entered {
    pub output: Output,
    pub source: String,
}

impl Session {
    /// Run one entry.  Only what is new is reported: the earlier entries'
    /// diagnostics and definitions have been shown already.  An entry made
    /// of declarations alone, with no errors, extends the session.
    pub fn enter(&mut self, entry: &str, opts: &Options) -> Entered {
        self.enter_in(entry, opts, Mode::Run)
    }

    /// The same, taken as far as `mode` says.
    pub fn enter_in(&mut self, entry: &str, opts: &Options, mode: Mode) -> Entered {
        let source = format!("{}{}\n", self.source, entry.trim_end());
        let stage = match mode {
            Mode::Check => Stage::Check,
            Mode::Lower => Stage::Lower,
            // stopped if it runs on: an entry that does not end must give
            // the prompt back, though it prints as it goes
            Mode::Run => Stage::Run(Running { timeout: Some(timeout()), ..running(opts, Vec::new()) }),
        };
        // defining `main` is not running it: that is `main ()`
        let mut output = run_with(&source, opts, false, stage);
        let earlier = self.source.len();
        output
            .diagnostics
            .retain(|d| d.labels.is_empty() || d.labels.iter().any(|l| l.span.start >= earlier));
        let defined = output.decls.len();
        output.decls.drain(..self.seen.min(defined));
        // (an entry of declarations is kept even if it defines nothing new:
        // `use Nat.*` is one)
        if output.body_type.is_none() && !output.has_errors() && mode != Mode::Check {
            self.seen = defined;
            self.source = source.clone();
        }
        Entered { output, source }
    }

    /// The declarations entered so far, as one source text.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Forget every declaration.
    pub fn reset(&mut self) {
        *self = Session::default();
    }
}
