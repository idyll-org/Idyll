//! The compiler pipeline: lex → layout → parse → rename → SCC → type check,
//! and then — for a program that checks — lower to Cut, and run it on
//! Idyll's runtimes, Glade and Silo ([`crate::runtime`]).
//!
//! Every pass reports plain [`Diagnostic`]s, collected here in pass order.  A
//! parse failure does not short-circuit the report: whatever the lexer and
//! layout already found is still shown.

use idyllic_diagnostics::{self as diagnostics, Diagnostic, OutputStyle};
use idyllic_span::{LineIndex, SourceMap, Span, Spanned};
use crate::order;
pub use crate::order::ordered_and_checked;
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
    /// Every file the program was read from, in the one address space their
    /// spans share.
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
    /// the package it comes from, if a dependency (`Std`) declares it and a
    /// program reaches it with a `use`
    pub package: Option<String>,
    /// the module that declares it, in full (`Std.Num.Int`), if a
    /// dependency's does: the prelude's names have one too
    pub home: Option<String>,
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
/// `Lib.idl` is the root and `src/Math.idl` is the module `Math`.  A module
/// may be literate, `src/Math.lidl` ([`crate::literate`]), but not both.
/// Module files, and directories under `src/`, are PascalCase, since each is
/// a name in a `use` path.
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
    for (i, (path, file)) in files.iter().enumerate() {
        if let Some((_, other)) = files[..i].iter().find(|(p, _)| p == path) {
            let shown = |f: &std::path::Path| f.strip_prefix(dir).unwrap_or(f).display().to_string();
            return Err(format!("{} and {} would both be the module {}; keep one", shown(other), shown(file), path.join(".")));
        }
    }
    let roots: Vec<usize> = files.iter().enumerate().filter(|(_, (p, _))| matches!(&p[..], [r] if r == "Main" || r == "Lib")).map(|(i, _)| i).collect();
    let root = match roots.as_slice() {
        [i] => *i,
        [] => return Err(format!("{} has no src/Main.idl or src/Lib.idl (or .lidl)", dir.display())),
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

/// The module files under `dir`, `.idl` and `.lidl`, each with its module
/// path.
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
        if crate::naming::is_module_name(name) {
            return Ok(());
        }
        let fixed = crate::naming::pascal_case(name).unwrap_or_else(|| "a name such as Main".to_string());
        Err(format!("{} is a {what}, and so a name in a use path, which is PascalCase: rename it to {fixed}", file.display()))
    };
    for entry in entries {
        let stem = entry.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if entry.is_dir() {
            pascal(&stem, "module directory", &entry)?;
            path.push(stem);
            collect_modules(&entry, path, out)?;
            path.pop();
        } else if crate::literate::is_module_file(&entry) {
            pascal(&stem, "module file", &entry)?;
            let mut module = path.clone();
            module.push(stem);
            out.push((module, entry));
        }
    }
    Ok(())
}

/// One file lexed and laid out, added to `map`, so that its spans are where
/// it is there: what is parsed once every file's fixities are known.
pub(crate) struct Lexed {
    pub(crate) base: usize,
    end: usize,
    pub(crate) tokens: Vec<Spanned<idyllic_lexer::token::Token>>,
}

/// How a macro's program is checked: quietly, its errors read by the macro
/// pass rather than printed.
pub(crate) const MACRO_OPTIONS: Options = Options { debug: false, style: diagnostics::OutputStyle::PLAIN, live: false };

pub(crate) fn lex(map: &mut SourceMap, name: &str, text: &str, diagnostics: &mut Vec<Diagnostic>) -> Lexed {
    let file = map.add(name, text);
    lexed(map, file, diagnostics)
}

/// [`lex`], of a file already added to `map`.
pub(crate) fn lexed(map: &SourceMap, file: usize, diagnostics: &mut Vec<Diagnostic>) -> Lexed {
    let base = map.file(file).base;
    let (name, text) = (map.file(file).name.as_str(), map.file(file).text.as_str());
    // a literate module is read as its code cells, blanked around, so that
    // its spans are the file's own, and the map keeps the file as written
    let literate = crate::literate::is_literate(name).then(|| crate::literate::read(text));
    if let Some(literate) = &literate {
        diagnostics.extend(literate_problems(literate).into_iter().map(|d| d.shifted(base)));
    }
    let text = literate.as_ref().map_or(text, |l| l.code.as_str());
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

/// What is wrong with a literate module's Markdown, as diagnostics: the
/// reader's problems, and front matter of its own `[dependencies]`, which a
/// module of a package has in the package's `Idyll.toml`.
fn literate_problems(literate: &crate::literate::Literate) -> Vec<Diagnostic> {
    let mut out: Vec<Diagnostic> = literate
        .problems
        .iter()
        .map(|p| {
            let d = if p.error { Diagnostic::error(&p.message) } else { Diagnostic::warning(&p.message) };
            d.label(Span::new(p.span.start, p.span.end), &p.label)
        })
        .collect();
    if let Some(deps) = literate.front.as_ref().and_then(|f| f.dependencies.clone()) {
        out.push(
            Diagnostic::error("a module of a package takes its dependencies from the package's Idyll.toml, not its own front matter")
                .label(Span::new(deps.start, deps.end), "a notebook's own dependencies")
                .help("move them to [dependencies] in Idyll.toml"),
        );
    }
    out
}

/// Parse a file lexed, its operators grouped by `fixities`, and what its
/// `@cfg`s leave out under `cfg` gone.
pub(crate) fn parse(lexed: &Lexed, fixities: &parser::Fixities, cfg: &parser::Cfg, diagnostics: &mut Vec<Diagnostic>) -> Option<idyllic_ast::Program> {
    reported(parser::parse_file_cfg(lexed.base, lexed.end, &lexed.tokens, fixities, cfg), diagnostics)
}

/// The same, for what a derive wrote (see [`parser::parse_derived`]).
pub(crate) fn parse_derived(within: &str, lexed: &Lexed, fixities: &parser::Fixities, cfg: &parser::Cfg, diagnostics: &mut Vec<Diagnostic>) -> Option<idyllic_ast::Program> {
    reported(parser::parse_derived(within, lexed.base, lexed.end, &lexed.tokens, fixities, cfg), diagnostics)
}

fn reported(parsed: Result<idyllic_ast::Program, Vec<Diagnostic>>, diagnostics: &mut Vec<Diagnostic>) -> Option<idyllic_ast::Program> {
    parsed.map_err(|errs| diagnostics.extend(errs)).ok()
}

/// How a package's operators group (see `idyllic_parser::fixity`): a
/// fixity holds in the module that declares it, the modules of its package
/// that import it, and the packages that depend on its package. So a file
/// is parsed with what the packages it depends on (Std's pipes among them)
/// and the modules of its part and of the parts that part imports declare (as
/// front/, which builds a part from its own files, sees them); a package
/// read whole, with what all its modules do. Its own, once each, go with it
/// to the packages that depend on it. Two that disagree are an error, where
/// the later is declared.
pub(crate) struct PackageFixities {
    pub(crate) whole: parser::Fixities,
    pub(crate) parts: Vec<parser::Fixities>,
    pub(crate) own: Vec<(String, idyllic_ast::Fixity)>,
}

pub(crate) fn fixities(deps: &[&CompiledPackage], files: &[Lexed], parts: &[crate::parts::Part], diagnostics: &mut Vec<Diagnostic>) -> PackageFixities {
    let nowhere = Span::new(0, 0);
    let elsewhere: Vec<(idyllic_ast::Ident, idyllic_ast::Fixity)> =
        deps.iter().flat_map(|p| p.fixities.iter().map(|(op, f)| (Spanned::new(op.clone(), nowhere), *f))).collect();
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
pub(crate) fn fixity_salt(table: &parser::Fixities) -> u64 {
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
        // (the program's own first file is the one called `name`, unless
        // one is already: a REPL inside a package has its entries in a file
        // of their own, after the root module's)
        let _ = src;
        let mut sources = self.sources.clone();
        if !sources.files().is_empty() && !sources.files().iter().any(|f| f.name == name) {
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
    extract_package_with(package, opts, &idyllic_extract::Config::default())
}

/// [`extract_package`], made as `config` says (a prefix on the C names).
pub fn extract_package_with(package: &PackageSource, opts: &Options, config: &idyllic_extract::Config) -> Result<idyllic_extract::Extracted, String> {
    let deps = Deps { extracting: true, ..Deps::default() };
    let mut out = build(package, deps, opts, true, Stage::Link);
    if out.has_errors() {
        return Err(idyllic_diagnostics::render_map(&out.diagnostics, &out.sources, opts.style));
    }
    let Some(checked) = out.checked.as_mut() else { return Err("the package did not check".into()) };
    idyllic_extract::extract_with(checked, config).map_err(|why| why.iter().map(|w| format!("error: {w}\n")).collect())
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
    // a program of nothing, for the packages to be linked into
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
    // (an answer is shown with its `showInt`)
    let shown = checked.program.is_some() && !checked.ran_main;
    deps.iter()
        .copied()
        .filter(|p| p.name != crate::stdlib::NAME || others || shown || typecheck::packages::uses(checked, p))
        .collect()
}

fn build_with(package: &PackageSource, deps: Deps<'_>, opts: &Options, entry: bool, stage: Stage) -> Output {
    // (what a compile-time run, a derive's or a macro's, links is read, not
    // shown)
    let shown = !matches!(stage, Stage::Link);
    let Front { diagnostics, sources, module, mut checked, decls, mut declarations, parted, .. } = match front(package, deps, opts, entry, shown) {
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
/// is to say about it. With `shown`, its expression's value is shown, though
/// it is not the entry (see [`idyllic_hir::Module::shown`]).
pub(crate) fn front(package: &PackageSource, deps: Deps<'_>, opts: &Options, entry: bool, shown: bool) -> Result<Front, Output> {
    let _ = opts;
    let mut diagnostics = Vec::new();
    let mut sources = SourceMap::default();
    let mut files: Vec<Lexed> = package.modules.iter().map(|m| lex(&mut sources, &m.file, &m.text, &mut diagnostics)).collect();
    // the macros written in Idyll, run, and what they wrote put in their
    // calls' places (docs/MACROS.md)
    crate::macros::expand(package, deps, &MACRO_OPTIONS, &mut files, &mut sources, &mut diagnostics);
    let paths: Vec<Vec<String>> = package.modules.iter().map(|m| m.path.clone()).collect();
    let code: Vec<std::borrow::Cow<'_, str>> = package.modules.iter().map(|m| crate::literate::code(&m.file, &m.text)).collect();
    let texts: Vec<&str> = code.iter().map(|c| c.as_ref()).collect();
    let parts = crate::parts::parts(&package.name, &paths, &texts);
    let before = diagnostics.len();
    let fixity = fixities(deps.all, &files, &parts, &mut diagnostics);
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
    // (a module written inside a file whose path another module has is
    // the renamer's to report, which it can only with both in one part)
    if parts.len() > 1 && deps.tests.is_none() && !deps.extracting && !crate::parts::clash(&paths, &asts) {
        // the derives written in Idyll, run, and what they wrote added to
        // their modules (docs/ELAB.md)
        let found = crate::derive::find(package, deps, &asts.iter().collect::<Vec<_>>());
        crate::derive::expand(package, deps, opts, &found, &mut asts, &fixity.whole, &mut sources, &mut diagnostics);
        let salts = fixity.parts.iter().map(fixity_salt).collect();
        return Ok(parted(package, deps, &asts, &parts, entry, diagnostics, sources, (salts, fixity.own)));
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
    let found = crate::derive::find(package, deps, &asts.iter().collect::<Vec<_>>());
    crate::derive::expand(package, deps, opts, &found, &mut asts, &fixity.whole, &mut sources, &mut diagnostics);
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
    let mut renamed = rename::rename_package(&package.name, &modules, &direct, first_unique, package.linear);
    renamed.module.version = package.version.clone();
    diagnostics.extend(
        renamed
            .errors
            .iter()
            .chain(&renamed.warnings)
            .map(rename::RenameError::to_diagnostic),
    );
    let prepare = |module: &mut idyllic_hir::Module| {
        module.extracting = deps.extracting;
        module.shown = shown;
        // `idyll test`: the tests asked for are the program
        if let Some(selection) = deps.tests {
            module.testing = true;
            let chosen: Vec<usize> = module.tests.iter().copied().filter(|&u| selection.selects(&test_name(module, u))).collect();
            module.tests = chosen;
        }
    };
    let node_count = renamed.spans.len();
    let placed = places(package, deps.debug_info, &sources, &renamed.spans);
    let check = |module: &idyllic_hir::Module| typecheck::check_module_placed(module, node_count, entry, deps.all, placed.clone());
    let order::Checked { module, mut checked, .. } = ordered_and_checked(renamed.module, prepare, check, None);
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

/// A package as an editor reads it: every module renamed together, in one
/// batch, whatever its parts (see [`crate::parts`]), so that every name
/// written anywhere in it is resolved against one table; and, if asked,
/// checked. A module that does not parse is read as if it were empty, so
/// that the others still say what they can.
pub struct Analysis {
    /// Every diagnostic, in pass order.
    pub diagnostics: Vec<Diagnostic>,
    /// Every file read, the package's modules first.
    pub sources: SourceMap,
    pub module: idyllic_hir::Module,
    pub spans: idyllic_hir::SpanTable,
    /// Every name written, bound or used, where it is (see
    /// [`rename::Occurrence`]).
    pub occurrences: Vec<rename::Occurrence>,
    /// The package checked, if that was asked for.
    pub checked: Option<typecheck::TypeCheckResult>,
    /// What it was checked against besides its dependencies: for a part
    /// of a package read a part at a time (see [`crate::editing`]), the
    /// parts of its own package it imports, compiled. None for a package
    /// read whole.
    pub imported: Vec<std::rc::Rc<CompiledPackage>>,
}

impl Analysis {
    /// Whether the grade `[]` written at `span` (among [`Self::sources`])
    /// could have been left out, its binder having the grade anyway. `None`
    /// where the checker says nothing: there is no such grade there, or the
    /// package was not checked.
    pub fn grade_unneeded(&self, span: idyllic_span::Span) -> Option<bool> {
        let judged = &self.checked.as_ref()?.unneeded_grades;
        // (`(x y : [] a)` is two binders, whose grades are written once)
        let here: Vec<bool> = judged.iter().filter(|(id, _)| self.spans.get(**id) == Some(span)).map(|(_, &unneeded)| unneeded).collect();
        (!here.is_empty()).then(|| here.iter().all(|&u| u))
    }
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
    // the macros written in Idyll, run, and what they wrote put in their
    // calls' places (docs/MACROS.md)
    crate::macros::expand(package, deps, &MACRO_OPTIONS, &mut files, &mut sources, &mut diagnostics);
    let expanded = diagnostics.len();
    let paths: Vec<Vec<String>> = package.modules.iter().map(|m| m.path.clone()).collect();
    let code: Vec<std::borrow::Cow<'_, str>> = package.modules.iter().map(|m| crate::literate::code(&m.file, &m.text)).collect();
    let texts: Vec<&str> = code.iter().map(|c| c.as_ref()).collect();
    let parts = crate::parts::parts(&package.name, &paths, &texts);
    let fixity = fixities(deps.all, &files, &parts, &mut diagnostics);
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
                judged: Vec::new(),
                tests: Vec::new(),
                exports: Vec::new(),
                extracts: Vec::new(),
                hints: Vec::new(),
                match_patterns: Vec::new(),
                derive_macros: Vec::new(),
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
    let found = crate::derive::find(package, deps, &asts.iter().collect::<Vec<_>>());
    crate::derive::expand(package, deps, &opts, &found, &mut asts, &fixity.whole, &mut sources, &mut diagnostics);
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
    let mut renamed = rename::rename_package(&package.name, &modules, &direct, first_unique, package.linear);
    renamed.module.version = package.version.clone();
    diagnostics.extend(renamed.errors.iter().chain(&renamed.warnings).map(rename::RenameError::to_diagnostic));
    let node_count = renamed.spans.len();
    let (module, checked) = match check {
        true => {
            let check = |module: &idyllic_hir::Module| typecheck::check_module_judged(module, node_count, entry, deps.all);
            let order::Checked { module, checked, .. } = ordered_and_checked(renamed.module, |_| (), check, None);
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
    let mut said = diagnostics.split_off(expanded);
    crate::editing::drop_follow_ons(&mut said);
    diagnostics.extend(said);
    Analysis { diagnostics, sources, module, spans: renamed.spans, occurrences, checked, imported: Vec::new() }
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
pub(crate) fn part_key(package: &PackageSource, part: &crate::parts::Part, first: usize, visibility: bool, imported: &[u64], salt: u64) -> (String, u64) {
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
pub(crate) fn embedded_key(key: u64, embedded: &[(String, u64)]) -> u64 {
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
    parts: &[crate::parts::Part],
    entry: bool,
    mut diagnostics: Vec<Diagnostic>,
    sources: SourceMap,
    // how each part's operators group is part of what it is read with
    (fixity_salts, own_fixities): (Vec<u64>, Vec<(String, idyllic_ast::Fixity)>),
) -> Front {
    let programs: Vec<&idyllic_ast::Program> = asts.iter().collect();
    let visibility_mentioned = rename::package_mentions_visibility(&programs);
    let inputs = PartInputs { package, asts, sources: &sources, visibility_mentioned, entry, debug_info: deps.debug_info, judge: false, prelude: None, order: None };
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
pub(crate) struct PartInputs<'a> {
    pub(crate) package: &'a PackageSource,
    pub(crate) asts: &'a [idyllic_ast::Program],
    pub(crate) sources: &'a SourceMap,
    pub(crate) visibility_mentioned: bool,
    pub(crate) entry: bool,
    pub(crate) debug_info: Option<&'a std::path::Path>,
    /// whether to say which grades `[]` were not needed (see
    /// [`Analysis::grade_unneeded`])
    pub(crate) judge: bool,
    /// Std's `Prelude`, for a part of Std read without it (see
    /// [`rename::PartOf::prelude`])
    pub(crate) prelude: Option<&'a idyllic_ast::Program>,
    /// what the last check of the part found of the order it is checked in
    pub(crate) order: Option<&'a order::Found>,
}

/// A part of a package, checked.
pub(crate) struct PartChecked {
    pub(crate) module: idyllic_hir::Module,
    pub(crate) spans: idyllic_hir::SpanTable,
    pub(crate) checked: typecheck::TypeCheckResult,
    /// what renaming and checking it said
    pub(crate) said: Vec<Diagnostic>,
    /// the files it embedded with `includeStr`, and their digests
    pub(crate) embedded: Vec<(String, u64)>,
    declared: Vec<Declaration>,
    /// its definitions' types, each by where in the sources it is
    decls: Vec<(usize, String, String)>,
    /// the unique after the last it named anything with
    pub(crate) end: usize,
    /// what there is for the next check to start from, and how many times
    /// this one checked the part (see [`order::ordered_and_checked`])
    pub(crate) found: Option<order::Found>,
    pub(crate) times: usize,
    /// every name written in it, bound or used (see [`Analysis::occurrences`])
    pub(crate) occurrences: Vec<rename::Occurrence>,
}

/// A part of a package renamed and checked, its own things named from
/// `first` on, against `all`, every package the package depends on, and
/// `imported`, the compiled parts it imports.
pub(crate) fn check_part(
    inputs: &PartInputs<'_>,
    part: &crate::parts::Part,
    all: &[&CompiledPackage],
    direct: &[(&str, &idyllic_hir::PackageNames)],
    imported: &[&CompiledPackage],
    first: usize,
) -> PartChecked {
    let PartInputs { package, asts, sources, visibility_mentioned, entry, debug_info, judge, prelude, order } = *inputs;
    let dirs: Vec<Option<std::path::PathBuf>> = part.modules.iter().map(|&i| package.module_dir(i)).collect();
    let modules: Vec<rename::ModuleSource<'_>> = part
        .modules
        .iter()
        .zip(&dirs)
        .map(|(&i, dir)| rename::ModuleSource { path: package.modules[i].path.clone(), program: &asts[i], dir: dir.as_deref() })
        .collect();
    let siblings: Vec<&idyllic_hir::PackageNames> = imported.iter().map(|p| &p.names).collect();
    let at = rename::PartOf { siblings: &siblings, root: part.root, visibility_mentioned, prelude };
    let mut renamed = rename::rename_part(&package.name, &modules, direct, first, package.linear, at);
    renamed.module.version = package.version.clone();
    let mut said: Vec<Diagnostic> = renamed.errors.iter().chain(&renamed.warnings).map(rename::RenameError::to_diagnostic).collect();
    let all: Vec<&CompiledPackage> = all.iter().copied().chain(imported.iter().copied()).collect();
    let node_count = renamed.spans.len();
    let placed = places(package, debug_info, sources, &renamed.spans);
    let check = |module: &idyllic_hir::Module| match judge {
        true => typecheck::check_module_judged(module, node_count, entry && part.root, &all),
        false => typecheck::check_module_placed(module, node_count, entry && part.root, &all, placed.clone()),
    };
    let order::Checked { module, mut checked, found, times } = ordered_and_checked(renamed.module, |_| (), check, order);
    if let Some(compiled) = checked.compiled.as_mut() {
        compiled.embedded = renamed.embedded.clone();
    }
    said.extend(typecheck::diagnostics(&checked.errors, &renamed.spans));
    let end = checked.compiled.as_ref().map_or(module.uniques.1, |cp| cp.uniques.end);
    let declared = declarations(&checked, &renamed.spans, sources);
    let decls = checked.decl_types.iter().map(|(id, x, ty)| (renamed.spans.get(*id).map_or(usize::MAX, |s| s.start), x.clone(), ty.to_string())).collect();
    let mut occurrences = renamed.occurrences;
    occurrences.retain(|o| o.choice.is_none_or(|(node, meant)| checked.choices.get(&node).is_none_or(|&c| c == meant)));
    PartChecked { module, spans: renamed.spans, checked, said, embedded: renamed.embedded, declared, decls, end, found, times, occurrences }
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
    home: Option<String>,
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
            home: d.home.clone(),
        }
    }
}

impl SentDeclaration {
    fn into_declaration(self) -> Declaration {
        let SentDeclaration { name, kind, ty, shown, prelude, span, file, line, column, doc, package, home } = self;
        let ty = std::rc::Rc::new(postcard::from_bytes(&ty).expect("a type reads back"));
        Declaration { name, kind, ty, shown, prelude, span, file, line, column, doc, package, home }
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
            let (index, lines) = indexed.entry(id).or_insert_with(|| (LineIndex::new(&file.text), idyllic_span::lines(&file.text)));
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
                prelude: false,
                span,
                file: file.name.clone(),
                line: line + 1,
                column: column + 1,
                doc: doc_above(lines, line),
                package: None,
                home: None,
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
/// What Std's `Prelude` gives is written as every module has it, `showInt`,
/// a constructor under its type as anywhere, `Maybe.Just`, and not in full
/// besides.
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
    // (the prelude's before the rest, being what is in scope; a record it
    // gives with its fields)
    let from_prelude = |path: &[String]| package == rename::STD && path.first().is_some_and(|m| m == rename::PRELUDE);
    let (mut public, rest): (Vec<_>, Vec<_>) = public.into_iter().partition(|(path, ..)| from_prelude(path));
    let fields: Vec<_> = public
        .iter()
        .filter_map(|(path, name, u)| {
            let (_, members) = p.names.fields.iter().find(|(t, _)| t == u && !p.traits.contains(t))?;
            let under: Vec<String> = path.iter().cloned().chain(std::iter::once(name.clone())).collect();
            Some(members.iter().map(move |(field, u)| (under.clone(), field.clone(), *u)))
        })
        .flatten()
        .collect();
    public.extend(fields);
    public.extend(rest);
    let given: std::collections::HashSet<usize> = public.iter().filter(|(path, ..)| from_prelude(path)).map(|(.., u)| *u).collect();
    let homes = p.names.homes();
    let dotted = |path: &[String]| std::iter::once(package).chain(path.iter().map(String::as_str)).collect::<Vec<_>>().join(".");
    let mut out = Vec::new();
    for (path, name, u) in &public {
        let Some(ty) = types.get(u) else { continue };
        let prelude = from_prelude(path);
        // (each once; and a constructor the prelude has bare, under its type)
        if given.contains(u) && !prelude || prelude && path.len() == 1 && ctors.contains(u) {
            continue;
        }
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
        let within = if prelude { path[1..].join(".") } else { dotted(path) };
        out.push(Declaration {
            name: if within.is_empty() { name.clone() } else { format!("{within}.{name}") },
            kind,
            ty: (*ty).clone(),
            shown: ty.to_string(),
            prelude,
            span: Span::new(0, 0),
            file: format!("<{package}>"),
            line: 0,
            column: 0,
            doc: None,
            package: (!prelude).then(|| package.to_string()),
            home: homes.get(u).map(|path| dotted(path)),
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

/// An interactive session, the REPL's: every entry is a package of its own,
/// one module, compiled against what came before it as against any
/// dependency -- the definitions entered earlier, each kept as the package
/// it was compiled to, and the package the session is inside, if any -- so
/// that an entry costs what it is, however long the session has been.
///
/// Each entry is written after a few `use` lines that bring what came before
/// into scope, unqualified: every kept entry's names, but those a later
/// entry (or the one being entered) defines again, which a definition
/// entered again replaces; the `use` lines entered so far; and inside a
/// package, its root module's names (all of them, as if the entry were
/// written in the root: the package is compiled for the session with every
/// name visible), its modules by name, `Syntax.Expr`, and what the root
/// `use`s.
#[derive(Default)]
pub struct Session {
    /// the entries kept, each compiled, in the order they were made
    kept: Vec<Kept>,
    /// the package the session is inside, if any
    package: Option<std::rc::Rc<Loaded>>,
}

/// An entry kept: one that only declares, and checked.
struct Kept {
    /// what it is called as a package: `Repl3`
    name: String,
    /// what was typed
    text: String,
    compiled: CompiledPackage,
    /// the names it gives, as a `use` brings them
    names: Vec<String>,
    /// the `use` lines in it, which every later entry has too
    uses: Vec<idyllic_ast::Use>,
    /// what it defines, with each one's type, as `decls` has them
    decls: Vec<(String, String)>,
    /// the goals (`?name`) left in it
    goals: Vec<Diagnostic>,
    /// whether it said `@linear`, which, as in a file, every entry after it
    /// is then too
    linear: bool,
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

/// The result of one entry.  Spans in `output` index `output.sources`,
/// where the entry is a file of its own, `<interactive>`.  `source` is the
/// program the session has made with it, as one text: the entries kept,
/// and it, one after another (what a test that compiles the session's
/// programs some other way wants; the entry was not compiled after them).
pub struct Entered {
    pub output: Output,
    pub source: String,
}

/// What a file of `use` lines written before an entry is called.
const SCOPE: &str = "<scope>";

/// What every entry is compiled as a package of, and what the package a
/// session is inside is called once compiled for it: one package's parts,
/// to the checker, so that an instance may be declared at the prompt of a
/// trait (or for a type) declared earlier, or in the package.  Each entry
/// has a version of its own, its number, which the symbols a back end is
/// given carry: two entries defining one name are two things.  A later
/// entry names an earlier one by its own name ([`Kept::name`]).
const ENTRIES: &str = "Repl";

/// A package a session is inside: its modules as read, what it depends on,
/// compiled, and itself compiled, with every name it declares visible to
/// the entries.
pub struct Loaded {
    /// its modules, the root first
    pub package: PackageSource,
    /// everything it depends on, directly or not, compiled, each after those
    /// it depends on (Std is added if it is not among them)
    pub all: Vec<CompiledPackage>,
    /// what it depends on directly, by the name it calls each, with where
    /// that is in `all`
    pub direct: Vec<(String, usize)>,
    /// the first unique the package may name its own things with
    pub first_unique: usize,
    /// where the root module's text is cut: before the expression it ends
    /// in, if it ends in one, which an entry cannot follow as a dependency
    /// of it
    cut: usize,
    /// the package compiled, everything in it visible, if it checked
    opened: Option<CompiledPackage>,
    /// what it declares, with where (the finder's), if it checked
    declared: Vec<Declaration>,
}

impl Loaded {
    /// A package with what it depends on, compiled, and what compiling it
    /// said: one with errors is no package a session can be inside.
    pub fn new(package: PackageSource, all: Vec<CompiledPackage>, direct: Vec<(String, usize)>, first_unique: usize, opts: &Options) -> (Loaded, Output) {
        let cut = package.modules.first().map_or(0, |root| body_start(&crate::literate::code(&root.file, &root.text), &package.cfg).unwrap_or(root.text.len()));
        let mut loaded = Loaded { package, all, direct, first_unique, cut, opened: None, declared: Vec::new() };
        let mut compiled = loaded.root_cut();
        compiled.version = loaded.package.version.clone();
        // (a goal in the package worked on is kept, as an entry's is; one in
        // what it depends on has been refused already)
        let mut out = typecheck::keeping_goals(|| loaded.deps(|deps| build(&compiled, deps, opts, false, Stage::Check)));
        if !out.has_errors() {
            if let Some(mut cp) = out.checked.as_ref().and_then(|c| c.compiled.clone()) {
                cp.name = ENTRIES.to_string();
                loaded.opened = Some(opened(cp));
                let mine = |d: &&Declaration| d.package.is_none() && !d.prelude;
                loaded.declared = out.declarations.iter().filter(mine).cloned().collect();
            }
        }
        // (what it is as a program is no business of the REPL's)
        out.body_type = None;
        (loaded, out)
    }

    /// The package, its root without the expression it ends in, if any.
    fn root_cut(&self) -> PackageSource {
        let mut package = self.package.clone();
        if let Some(root) = package.modules.first_mut() {
            root.text = format!("{}\n", self.root_text());
        }
        package
    }

    /// The root module's own text, without the expression it ends in, if
    /// it ends in one, and the line breaks after that.
    pub fn root_text(&self) -> std::borrow::Cow<'_, str> {
        let Some(m) = self.package.modules.first() else { return "".into() };
        let cut = self.cut.min(m.text.len());
        if !crate::literate::is_literate(&m.file) {
            return m.text[..cut].trim_end().into();
        }
        // a literate root keeps its prose and fences, and the expression is
        // blanked out of the cell it is in
        let mut text = m.text.clone().into_bytes();
        let read = crate::literate::read(&m.text);
        let end = read.cells.iter().find(|c| c.body.contains(&cut)).map_or(cut, |c| c.body.end);
        for b in &mut text[cut..end] {
            if *b != b'\n' && *b != b'\r' {
                *b = b' ';
            }
        }
        String::from_utf8(text).map_or_else(|_| m.text.clone().into(), Into::into)
    }

    /// [`Loaded::root_text`] as Idyll: a literate root's code cells, blanked
    /// around.
    pub fn root_code(&self) -> String {
        let text = self.root_text();
        let file = self.package.modules.first().map_or("", |m| m.file.as_str());
        crate::literate::code(file, &text).into_owned()
    }

    /// The expression the root module ends in, which the session leaves
    /// out, if it ends in one.
    pub fn left_out(&self) -> Option<String> {
        let root = self.package.modules.first()?;
        let code = crate::literate::code(&root.file, &root.text);
        let rest = code.get(self.cut..)?.trim();
        (!rest.is_empty()).then(|| rest.to_string())
    }

    /// Whether it checked: a session can be inside it.
    pub fn checks(&self) -> bool {
        self.opened.is_some()
    }

    /// `f`, given what the package depends on.
    pub fn deps<R>(&self, f: impl FnOnce(Deps<'_>) -> R) -> R {
        let all: Vec<&CompiledPackage> = self.all.iter().collect();
        let direct: Vec<(&str, &CompiledPackage)> = self.direct.iter().map(|(n, i)| (n.as_str(), &self.all[*i])).collect();
        f(Deps { all: &all, direct: &direct, first_unique: self.first_unique, ..Deps::default() })
    }

    /// The names its root module gives.
    fn root_names(&self) -> Vec<String> {
        self.opened.as_ref().map_or_else(Vec::new, names_of)
    }

    /// Its modules just under the root, by name: what an entry reaches as
    /// the root does, `Syntax.Expr`.
    fn children(&self) -> Vec<String> {
        let mut children: Vec<String> = self.package.modules.iter().filter(|m| m.path.len() == 1).map(|m| m.path[0].clone()).collect();
        children.dedup();
        children
    }

    /// The root's own `use` lines, as an entry writes them: a path into the
    /// package from the package's name.
    fn root_uses(&self) -> Vec<idyllic_ast::Use> {
        let children = self.children();
        let mut uses = parsed(&self.root_code(), &self.package.cfg).map_or_else(Vec::new, |p| p.uses.into_iter().map(|u| u.node).collect());
        for u in &mut uses {
            if u.path.first().is_some_and(|first| children.contains(&first.node)) {
                u.path.insert(0, Spanned::new(self.package.name.clone(), Span::new(0, 0)));
            }
        }
        uses
    }
}

/// A package compiled for the REPL: every name it declares made `@pub`, so
/// that an entry after it can use them as it could in the package itself.
fn opened(mut compiled: CompiledPackage) -> CompiledPackage {
    for export in &mut compiled.names.exports {
        export.3 = idyllic_ast::Visibility::Public;
    }
    compiled
}

/// The names a compiled package's root module gives, as `use` brings them:
/// not the checker's own (instances, defaults), which come with any `use`.
/// A derive is there as it is bound, `#derive@Lexer`, apart from a type of
/// its name.
fn names_of(compiled: &CompiledPackage) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for (path, name, u, _) in &compiled.names.exports {
        let derive = compiled.names.derives.iter().any(|(d, ..)| d == u);
        if path.is_empty() && (derive || !name.starts_with('#')) && !name.starts_with("__") && !names.contains(name) {
            names.push(name.clone());
        }
    }
    names
}

/// A source text read with no operators of its own: enough to tell what it
/// declares and `use`s, and where an expression it ends in starts.
fn parsed(text: &str, cfg: &parser::Cfg) -> Option<idyllic_ast::Program> {
    let lexed = lexer::tokenize(text);
    let laid_out = layout::layout(&LineIndex::new(text), &lexed.tokens);
    parser::parse_file_cfg(0, text.len(), &laid_out.tokens, &parser::Fixities::default(), cfg).ok()
}

/// Where the expression a root module's `text` ends in starts, if it ends in
/// one (and is not only `let ... in` it, whose declarations it would take
/// with it).
fn body_start(text: &str, cfg: &parser::Cfg) -> Option<usize> {
    let program = parsed(text, cfg)?;
    let body = program.body.as_ref()?;
    let only_a_let = program.decls.is_empty() && matches!(body.node, idyllic_ast::Term::Let(..));
    (!only_a_let).then_some(body.span.start)
}

/// The names an entry defines, as far as reading it tells: its
/// definitions', data types', effects' and derives'.
fn defined_in(program: &idyllic_ast::Program) -> Vec<String> {
    use idyllic_ast::Decl;
    let mut names: Vec<String> = Vec::new();
    let mut add = |name: &str| {
        if !names.iter().any(|n| n == name) {
            names.push(name.to_string());
        }
    };
    for d in &program.datas {
        add(&d.node.name.node);
    }
    for e in &program.effects {
        add(&e.node.name.node);
    }
    for d in &program.decls {
        match &d.node {
            Decl::Sig(x, _) | Decl::Def(x, ..) | Decl::Native(x, _) => add(&x.node),
        }
    }
    for (_, x) in &program.derive_macros {
        add(&rename::derive_key(&x.node));
    }
    names
}

/// A `use` line, written out.
fn use_line(u: &idyllic_ast::Use) -> String {
    let name = |x: &str| {
        if x.chars().next().is_some_and(|c| c.is_alphanumeric() || c == '_') { x.to_string() } else { format!("({x})") }
    };
    let mut line = format!("use {}", u.path.iter().map(|p| p.node.as_str()).collect::<Vec<_>>().join("."));
    if u.glob {
        line.push_str(".*");
    }
    if let Some(alias) = &u.alias {
        line.push_str(&format!(" as {}", alias.node));
    }
    if let Some(names) = &u.names {
        line.push_str(&format!(" ({})", names.iter().map(|n| name(&n.node)).collect::<Vec<_>>().join(", ")));
    }
    line
}

/// `use` of `package`'s `names`, but those in `hidden`: all of them, `use
/// P`, when none is hidden; none, when all are. (A type and a derive of one
/// name are one name to a `use`: both, or neither.)
fn use_some(package: &str, names: &[String], hidden: &[String]) -> Option<String> {
    let plain = |x: &String| x.strip_prefix(rename::DERIVE).unwrap_or(x).to_string();
    let gone: Vec<String> = names.iter().filter(|n| hidden.contains(n)).map(plain).collect();
    let mut left: Vec<String> = names.iter().map(plain).filter(|n| !gone.contains(n)).collect();
    left.dedup();
    if gone.is_empty() {
        return Some(format!("use {package}"));
    }
    if left.is_empty() {
        return None;
    }
    let shown = |x: &str| {
        if x.chars().next().is_some_and(|c| c.is_alphanumeric() || c == '_') { x.to_string() } else { format!("({x})") }
    };
    Some(format!("use {package} ({})", left.iter().map(|n| shown(n)).collect::<Vec<_>>().join(", ")))
}

/// A `use` line of an earlier entry, without the names a later one (or
/// the one being entered) defines again; none if that leaves it nothing.
fn use_without(u: &idyllic_ast::Use, hidden: &[String]) -> Option<String> {
    match &u.names {
        Some(names) => {
            let left: Vec<idyllic_ast::Ident> = names.iter().filter(|n| !hidden.contains(&n.node)).cloned().collect();
            (!left.is_empty()).then(|| use_line(&idyllic_ast::Use { names: Some(left), ..u.clone() }))
        }
        None => Some(use_line(u)),
    }
}

/// An entry [`Session::reload`] could not keep, with why.
pub struct Dropped {
    pub entry: String,
    pub output: Output,
}

impl Session {
    /// A session inside `package`; outside any, if it did not check (see
    /// [`Loaded::checks`]).
    pub fn in_package(package: std::rc::Rc<Loaded>) -> Session {
        Session { kept: Vec::new(), package: package.checks().then_some(package) }
    }

    /// The package the session is inside, if any.
    pub fn package(&self) -> Option<&std::rc::Rc<Loaded>> {
        self.package.as_ref()
    }

    /// The `use` lines an entry defining `defining` is written after.
    fn scope(&self, defining: &[String]) -> String {
        let mut lines: Vec<String> = Vec::new();
        // what each kept entry gives, but what a later one gives again
        let hidden_after = |k: usize| -> Vec<String> {
            let mut hidden: Vec<String> = defining.to_vec();
            for later in &self.kept[k..] {
                hidden.extend(later.names.iter().cloned());
            }
            hidden
        };
        if let Some(p) = &self.package {
            lines.extend(use_some(&p.package.name, &p.root_names(), &hidden_after(0)));
            for child in p.children() {
                lines.push(format!("use {}.{child} as {child}", p.package.name));
            }
            lines.extend(p.root_uses().iter().filter_map(|u| use_without(u, &hidden_after(0))));
        }
        for (k, kept) in self.kept.iter().enumerate() {
            lines.extend(use_some(&kept.name, &kept.names, &hidden_after(k + 1)));
        }
        for (k, kept) in self.kept.iter().enumerate() {
            lines.extend(kept.uses.iter().filter_map(|u| use_without(u, &hidden_after(k + 1))));
        }
        lines.join("\n")
    }

    /// `f`, given everything an entry is compiled against: the package's
    /// dependencies, the package, and the entries kept.
    fn deps<R>(&self, f: impl FnOnce(Deps<'_>) -> R) -> R {
        let mut all: Vec<&CompiledPackage> = Vec::new();
        let mut direct: Vec<(&str, &CompiledPackage)> = Vec::new();
        let mut first_unique = 0;
        if let Some(p) = &self.package {
            all.extend(p.all.iter());
            direct.extend(p.direct.iter().map(|(n, i)| (n.as_str(), &p.all[*i])));
            first_unique = p.first_unique;
            if let Some(opened) = &p.opened {
                all.push(opened);
                direct.push((p.package.name.as_str(), opened));
            }
        }
        for kept in &self.kept {
            all.push(&kept.compiled);
            direct.push((kept.name.as_str(), &kept.compiled));
        }
        let first_unique = all.iter().map(|p| p.uniques.end).fold(first_unique, usize::max);
        f(Deps { all: &all, direct: &direct, first_unique, ..Deps::default() })
    }

    /// Compile an entry, after what came before it, as far as `stage`: the
    /// output, the text compiled, where the entry starts in it, and the
    /// package's name.
    fn compile(&self, entry: &str, opts: &Options, stage: Stage) -> (Output, String, usize, String) {
        let cfg = self.package.as_ref().map_or_else(parser::Cfg::default, |p| p.package.cfg.clone());
        let program = parsed(entry, &cfg);
        let defining = program.as_ref().map_or_else(Vec::new, defined_in);
        let scope = self.scope(&defining);
        let (source, start) = if scope.is_empty() {
            (format!("{}\n", entry.trim_end()), 0)
        } else {
            (format!("{scope}\n{}\n", entry.trim_end()), scope.len() + 1)
        };
        let number = self.kept.len() + 1;
        let name = format!("{ENTRIES}{number}");
        let mut package = PackageSource::single(ENTRIES, "<interactive>", &source);
        package.version = Some(number.to_string());
        package.cfg = cfg;
        package.linear = self.kept.iter().any(|k| k.linear);
        // (a goal is kept, to be worked on: see [`typecheck::keeping_goals`])
        let output = typecheck::keeping_goals(|| self.deps(|deps| build(&package, deps, opts, false, stage)));
        (output, source, start, name)
    }

    /// What an entry being typed means, for colouring it as it is typed:
    /// renamed, and with `check` checked, after what came before it, as
    /// [`Session::enter_in`] would, but nothing lowered, run or kept.  The
    /// analysis's first file is the entry after the session's `use` lines;
    /// where the entry starts in that file is given with it.
    pub fn analyse(&self, entry: &str, check: bool) -> (Analysis, usize) {
        let cfg = self.package.as_ref().map_or_else(parser::Cfg::default, |p| p.package.cfg.clone());
        let program = parsed(entry, &cfg);
        let defining = program.as_ref().map_or_else(Vec::new, defined_in);
        let scope = self.scope(&defining);
        let (source, start) = if scope.is_empty() { (entry.to_string(), 0) } else { (format!("{scope}\n{entry}"), scope.len() + 1) };
        let mut package = PackageSource::single(ENTRIES, "<interactive>", &source);
        package.version = Some((self.kept.len() + 1).to_string());
        package.cfg = cfg;
        package.linear = self.kept.iter().any(|k| k.linear);
        (typecheck::keeping_goals(|| self.deps(|deps| analyse_package(&package, deps, check))), start)
    }

    /// `f`, given every package an entry is compiled against, directly or
    /// not, each by the name the entry calls it where it names it, and by
    /// its own where not.  Std is among them only inside a package that has
    /// it: every package has Std, whether or not it is named.
    pub fn compiled<R>(&self, f: impl FnOnce(&[(&str, &CompiledPackage)]) -> R) -> R {
        self.deps(|deps| {
            let named: Vec<(&str, &CompiledPackage)> = deps
                .all
                .iter()
                .map(|p| (deps.direct.iter().find(|(_, d)| std::ptr::eq(*d, *p)).map_or(p.name.as_str(), |(n, _)| *n), *p))
                .collect();
            f(&named)
        })
    }

    /// Run one entry.  Only what is new is reported: the earlier entries'
    /// diagnostics and definitions have been shown already.  An entry made
    /// of declarations alone, with no errors, extends the session.
    pub fn enter(&mut self, entry: &str, opts: &Options) -> Entered {
        self.enter_in(entry, opts, Mode::Run)
    }

    /// The same, taken as far as `mode` says.
    pub fn enter_in(&mut self, entry: &str, opts: &Options, mode: Mode) -> Entered {
        let stage = match mode {
            Mode::Check => Stage::Check,
            Mode::Lower => Stage::Lower,
            // stopped if it runs on: an entry that does not end must give
            // the prompt back, though it prints as it goes
            Mode::Run => Stage::Run(Running { timeout: Some(timeout()), ..running(opts, Vec::new()) }),
        };
        let (mut output, _, start, name) = self.compile(entry, opts, stage);
        let source = format!("{}{}\n", self.source(), entry.trim_end());
        if start > 0 {
            // what is said of the `use` lines alone is the session's
            // business, not the entry's
            let sources = output.sources.clone();
            output.diagnostics.retain(|d| {
                d.labels.is_empty() || d.labels.iter().any(|l| !matches!(sources.locate(l.span.start), Some((0, at)) if at < start))
            });
            output.sources = split(&sources, start);
        }
        // (an entry of declarations is kept even if it defines nothing new:
        // `use Nat.*` is one)
        let compiled = output.checked.as_ref().and_then(|c| c.compiled.clone());
        if let (true, Some(compiled)) = (output.body_type.is_none() && !output.has_errors() && mode != Mode::Check, compiled) {
            let program = parsed(entry, &compiled_cfg(&self.package));
            let linear = program.as_ref().is_some_and(|p| p.linear);
            let uses = program.map_or_else(Vec::new, |p| p.uses.into_iter().map(|u| u.node).collect());
            let compiled = opened(compiled);
            self.kept.push(Kept {
                name,
                text: entry.trim_end().to_string(),
                names: names_of(&compiled),
                compiled,
                uses,
                decls: output.decls.clone(),
                goals: output.diagnostics.iter().filter(|d| d.message.starts_with("goal ?")).cloned().collect(),
                linear,
            });
        }
        Entered { output, source }
    }

    /// Everything in scope at the prompt, checked: what the REPL lists and
    /// searches.  Its declarations are every name an entry can use, those
    /// the entries and the package made written as an entry writes them.
    pub fn check(&self, opts: &Options) -> Output {
        let (mut output, _, start, _) = self.compile("", opts, Stage::Check);
        output.sources = split(&output.sources, start);
        // shadowed or the checker's own, or named as a dependency's
        let visible: Vec<(String, Vec<String>)> =
            self.kept.iter().enumerate().map(|(k, kept)| {
                let later: Vec<String> = self.kept[k + 1..].iter().flat_map(|l| l.names.iter().cloned()).collect();
                (kept.name.clone(), kept.names.iter().filter(|n| !later.contains(n)).cloned().collect())
            }).collect();
        let package = self.package.as_ref().map(|p| p.package.name.clone());
        let mut declarations: Vec<Declaration> = Vec::new();
        if let Some(p) = &self.package {
            let shadowed: Vec<String> = self.kept.iter().flat_map(|k| k.names.iter().cloned()).collect();
            declarations.extend(p.declared.iter().filter(|d| !shadowed.contains(&d.name)).cloned());
        }
        for mut d in std::mem::take(&mut output.declarations) {
            let Some(from) = d.package.clone() else {
                // the prelude's
                declarations.push(d);
                continue;
            };
            if Some(&from) == package.as_ref() {
                // (the package's own are those it was read with)
                continue;
            }
            if let Some((_, names)) = visible.iter().find(|(n, _)| *n == from) {
                let Some(bare) = d.name.strip_prefix(&format!("{from}.")).map(str::to_string) else { continue };
                let top = bare.split('.').next().unwrap_or("").to_string();
                if !names.contains(&top) {
                    continue;
                }
                d.name = bare;
                d.package = None;
                d.file = "<interactive>".into();
            } else if from.starts_with("Repl") && from[4..].chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            declarations.push(d);
        }
        output.declarations = declarations;
        output.decls = self.own();
        output
    }

    /// The definitions made at the prompt and still in scope, with their
    /// types, in the order they were made.
    pub fn own(&self) -> Vec<(String, String)> {
        let mut own: Vec<(String, String)> = Vec::new();
        for (k, kept) in self.kept.iter().enumerate() {
            let later: Vec<&String> = self.kept[k + 1..].iter().flat_map(|l| l.names.iter()).collect();
            own.extend(kept.decls.iter().filter(|(x, _)| !later.contains(&x)).cloned());
        }
        own
    }

    /// The goals (`?name`) left in the definitions kept.
    pub fn goals(&self) -> Vec<Diagnostic> {
        self.kept.iter().flat_map(|k| k.goals.iter().cloned()).collect()
    }

    /// The declarations entered so far, as one source text: what was typed,
    /// entry after entry (a definition entered again is there twice).
    pub fn source(&self) -> String {
        self.kept.iter().map(|k| format!("{}\n", k.text)).collect()
    }

    /// The entries kept so far, in the order they were made.
    pub fn entries(&self) -> Vec<String> {
        self.kept.iter().map(|k| k.text.clone()).collect()
    }

    /// Forget every declaration (but not the package).
    pub fn reset(&mut self) {
        self.kept.clear();
    }

    /// The same session in `package` -- a package read again, after its
    /// files changed, or none -- with the entries kept so far entered
    /// again, in order.  An entry that no longer checks is dropped, with
    /// what it said, and the rest go on without it.
    pub fn reload(&mut self, package: Option<std::rc::Rc<Loaded>>, opts: &Options) -> Vec<Dropped> {
        let entries = self.entries();
        *self = match package {
            Some(package) => Session::in_package(package),
            None => Session::default(),
        };
        let quiet = Options { live: false, ..*opts };
        let mut dropped = Vec::new();
        for entry in entries {
            // (only declarations were kept, and they have nothing to run)
            let entered = self.enter_in(&entry, &quiet, Mode::Lower);
            if entered.output.has_errors() {
                dropped.push(Dropped { entry, output: entered.output });
            }
        }
        dropped
    }
}

/// What the `@cfg`s of a session's entries are tested against: its
/// package's, or this system's.
fn compiled_cfg(package: &Option<std::rc::Rc<Loaded>>) -> parser::Cfg {
    package.as_ref().map_or_else(parser::Cfg::default, |p| p.package.cfg.clone())
}

/// `sources` with the entry's file cut in two where the entry starts: the
/// `use` lines before it, [`SCOPE`], and the entry, `<interactive>`, by its
/// own lines. Every span stays where it was: a file starts one byte after
/// the one before it ends, and the byte between the two is the line break
/// the entry was written after.
fn split(sources: &SourceMap, start: usize) -> SourceMap {
    if start == 0 {
        return sources.clone();
    }
    let mut split = SourceMap::default();
    for (i, f) in sources.files().iter().enumerate() {
        if i == 0 && f.text.len() >= start {
            split.add(SCOPE, &f.text[..start - 1]);
            split.add(f.name.clone(), &f.text[start..]);
        } else {
            split.add(f.name.clone(), f.text.clone());
        }
    }
    split
}
