//! Derives written in Idyll: `@derive(Lexer)` on a data type runs the
//! function that `@derive_macro(Lexer)` makes the derive `Lexer`, an
//! ordinary Idyll function from a package this one depends on, while the
//! package is compiled (docs/ELAB.md).
//!
//! It happens between parsing and renaming. For each data type with such a
//! derive:
//!
//! 1. the derive is found as the renamer finds any name, through the
//!    module's `use`s or by its path ([`find`]);
//! 2. the declaration is written as an Idyll expression that builds its
//!    `Std.Elab.Data` value ([`reflect_data`]);
//! 3. a program of one expression, `Std.Elab.runDerive f (..) n`, is checked
//!    against the package's dependencies and linked with them, `f` being the
//!    derive's function;
//! 4. it is run on the reference interpreter (`idyll-eval`), which answers
//!    the declarations the derive wrote, rendered as source by
//!    `Std.Elab.render`, or how the derive gave up;
//! 5. that source is read as a file of its own, `<derived Lexer for Token>`,
//!    and its declarations are added to the module, beside the data type.
//!
//! Renaming and type checking then see one module, and hold what a derive
//! wrote to every rule that what is written by hand is held to.

use crate::pipeline::{self, Deps, Options, PackageSource, Stage};
use idyllic_ast::{Ctor, Data, Ident, Icit, LAttr, LData, LTerm, Lit, Program, Term, Visibility};
use idyllic_diagnostics::Diagnostic;
use idyllic_parser::Fixities;
use idyllic_rename::{self as rename, DerivesUsed as Found, NoDerive};
use idyllic_span::{SourceMap, Span};
use idyllic_typecheck::packages::CompiledPackage;

/// The steps a derive may take before it is taken to have run away (it runs
/// in every build and in the editor, as a macro does). Scythe's lexer
/// derive, which builds a minimised automaton, takes about 3 · 10^8.
pub const FUEL: u64 = 2_000_000_000;

/// What the derives of a package mean: `programs` are its modules, as
/// parsed, all of them, since one may give on with `@pub use` what another
/// brings in.
/// What a package's derives wrote and said, as the front of the pipeline
/// ran them: each file they wrote, its name, where it starts and its text,
/// and what they said, but for what the lexer and the parser said of what
/// they wrote. What the bootstrap compiler's derives are held to
/// (`tests/boot.rs`).
#[doc(hidden)]
pub struct Derived {
    pub files: Vec<(String, usize, String)>,
    pub diagnostics: Vec<Diagnostic>,
}

thread_local! {
    /// Where [`recording`] keeps what the derives run under it came to.
    static RECORDED: std::cell::RefCell<Option<Vec<Derived>>> = const { std::cell::RefCell::new(None) };
}

/// What `f` comes to, and what the derives it runs wrote and said, the
/// last package's that had any; nothing if none had.
#[doc(hidden)]
pub fn recording<R>(f: impl FnOnce() -> R) -> (R, Option<Derived>) {
    let outer = RECORDED.with(|r| r.replace(Some(Vec::new())));
    let out = f();
    let recorded = RECORDED.with(|r| r.replace(outer)).and_then(|mut all| all.pop());
    (out, recorded)
}

pub(crate) fn find(package: &PackageSource, deps: Deps<'_>, programs: &[&Program]) -> Found {
    if !programs.iter().any(|p| has_derives(p)) {
        return Found::new();
    }
    let modules: Vec<rename::ModuleSource<'_>> =
        package.modules.iter().zip(programs).map(|(m, program)| rename::ModuleSource { path: m.path.clone(), program, dir: None }).collect();
    let direct: Vec<(&str, &idyllic_hir::PackageNames)> = deps.direct.iter().map(|(n, p)| (*n, &p.names)).collect();
    rename::find_derives(&package.name, &modules, &direct, deps.first_unique.max(idyllic_builtins::FIRST_USER_UNIQUE))
}

/// Run every derive in `programs` (the package's modules, as parsed), adding
/// what each writes to its module. What goes wrong is reported in
/// `diagnostics`, and what the derives wrote is in `sources`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn expand(
    package: &PackageSource,
    deps: Deps<'_>,
    opts: &Options,
    found: &Found,
    programs: &mut [Program],
    fixities: &Fixities,
    sources: &mut SourceMap,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !programs.iter().any(has_derives) {
        return;
    }
    let (written, before) = (sources.files().len(), diagnostics.len());
    let deadline = crate::macros::Deadline::start();
    let mut run = Runner { package, deps, opts, found, fixities, sources, diagnostics, fresh: 0, foreign: Vec::new(), deadline, out_of_time: false };
    for (m, program) in package.modules.iter().zip(programs.iter_mut()) {
        run.module(&mut m.path.clone(), program);
    }
    let Runner { sources, diagnostics, foreign, .. } = run;
    RECORDED.with(|r| {
        if let Some(all) = r.borrow_mut().as_mut() {
            let files = sources.files()[written..].iter().map(|f| (f.name.clone(), f.base, f.text.clone())).collect();
            let said = diagnostics.iter().enumerate().skip(before).filter(|(k, _)| !foreign.contains(k)).map(|(_, d)| d.clone()).collect();
            all.push(Derived { files, diagnostics: said });
        }
    });
}

pub(crate) fn has_derives(p: &Program) -> bool {
    p.datas.iter().any(|d| !d.node.derives.is_empty()) || p.modules.iter().any(|(_, m)| has_derives(m))
}

struct Runner<'a, 'd> {
    package: &'a PackageSource,
    deps: Deps<'d>,
    opts: &'a Options,
    found: &'a Found,
    fixities: &'a Fixities,
    sources: &'a mut SourceMap,
    diagnostics: &'a mut Vec<Diagnostic>,
    /// where the next derive's `fresh` names are numbered from, so that no
    /// two derives in the package make the same one
    fresh: i64,
    /// which of `diagnostics` the lexer and the parser said of what a
    /// derive wrote (for [`recording`])
    foreign: Vec<usize>,
    /// when the package's derives have run as long as they may, and whether
    /// they have (and that has been said)
    deadline: crate::macros::Deadline,
    out_of_time: bool,
}

/// The package the program that runs a derive finds its function in, which
/// has a name no package can: `Derive'.run`.
const RUN: &str = "Derive'";

impl Runner<'_, '_> {
    /// The derives of the module at `path` and of the modules written
    /// inside it.
    fn module(&mut self, path: &mut Vec<String>, program: &mut Program) {
        let datas: Vec<LData> = program.datas.iter().filter(|d| !d.node.derives.is_empty()).cloned().collect();
        for data in &datas {
            for (i, derive) in data.node.derives.iter().enumerate() {
                if let Some(written) = self.derive(path, data, derive, i) {
                    add(program, written, derive.span, self.diagnostics);
                }
            }
        }
        for (name, inner) in program.modules.iter_mut() {
            path.push(name.node.clone());
            self.module(path, inner);
            path.pop();
        }
    }

    /// The function `@derive(name)` runs, and its name; or nothing, and why
    /// there is none is reported.
    fn function(&mut self, module: &[String], name: &Ident) -> Option<(usize, String)> {
        let short = short(&name.node);
        let missing = NoDerive::NotInScope { from: Vec::new() };
        let report = match self.found.get(&(module.to_vec(), name.span)).cloned().unwrap_or(Err(missing)) {
            Ok(f) => {
                let symbol = self.deps.all.iter().find_map(|p| p.symbols.iter().find(|(u, ..)| *u == f));
                let called = symbol.map_or(short, |(_, _, path)| path.rsplit('.').next().unwrap_or(path));
                return Some((f, called.to_string()));
            }
            Err(NoDerive::NotInScope { from }) => Diagnostic::error(format!("no derive {} in scope", name.node)).label(name.span, "used here").help(match from.first() {
                Some(module) => format!("bring it in by its name: use {module} ({short})"),
                None => format!(
                    "a derive is a function marked @derive_macro({short}), of type Std.Elab.Data -> List Std.Elab.Decl ! Std.Elab.Elab, in a package this one depends on (docs/ELAB.md)"
                ),
            }),
            Err(NoDerive::Private { name: x, module }) => {
                Diagnostic::error(format!("{x} is private to {module}")).label(name.span, "used here").help("a derive is as visible as the function that it runs: @pub, for another package to use it")
            }
            Err(NoDerive::Ambiguous { paths }) => Diagnostic::error(format!("two derives named {short} are in scope"))
                .label(name.span, paths.join(" or "))
                .help(format!("write the one meant with its path: @derive({})", paths.first().map_or(short, String::as_str))),
            Err(NoDerive::Own) => Diagnostic::error(format!("the derive {short} is defined in this package"))
                .label(name.span, "a derive is run while the package using it is compiled, so it comes from another"),
        };
        self.diagnostics.push(report);
        None
    }

    /// Run `@derive(name)`, the `i`th of `data`'s derives, on it: the
    /// declarations it wrote, read, or nothing if it gave up (and that is
    /// reported).
    fn derive(&mut self, module: &[String], data: &LData, name: &Ident, i: usize) -> Option<Program> {
        let (unique, function) = self.function(module, name)?;
        let at = name.span;
        // (once the package's derives have run as long as they may, the
        // rest are not run, said once)
        if self.out_of_time {
            return None;
        }
        if self.deadline.passed() {
            self.out_of_time = true;
            self.diagnostics.push(Diagnostic::error(format!("@derive({}) was not run: the package's derives {}", name.node, self.deadline.why())).label(at, "this derive"));
            return None;
        }
        let reflected = match reflect_data(&data.node, self.sources) {
            Ok(r) => r,
            Err((span, why)) => {
                self.diagnostics.push(Diagnostic::error(format!("@derive({}) cannot be given this declaration: {why}", name.node)).label(span, why));
                return None;
            }
        };
        // the program that runs it, which names the derive's function by a
        // package of its own: the derive may be one its package only gives
        // on, or its function's name one the module has another meaning for
        let text = format!("Std.Elab.runDerive {RUN}.run ({reflected}) {}\n", self.fresh);
        let source = PackageSource::single(&format!("{}'derive", self.package.name), "<derive>", &text);
        let runs = running(unique);
        let direct: Vec<(&str, &CompiledPackage)> = self.deps.direct.iter().copied().chain([(RUN, &runs)]).collect();
        let checked = pipeline::build(&source, Deps { direct: &direct, ..self.deps }, self.opts, false, Stage::Link);
        if let Some(problem) = checked.diagnostics.iter().find(|d| d.is_error()) {
            self.diagnostics.push(
                Diagnostic::error(format!("@derive({}) could not run {function}: {}", name.node, problem.message))
                    .label(at, format!("{function} should be a Std.Elab.Data -> List Std.Elab.Decl ! Std.Elab.Elab"))
                    .help(problem.labels.first().map(|l| l.message.clone()).unwrap_or_default()),
            );
            return None;
        }
        let checked = checked.checked?;
        let mut world = idyllic_world::World::captured();
        let stopped = std::cell::Cell::new(false);
        let ran = idyll_eval::evaluate_watched(&checked, FUEL, &mut world, &mut crate::macros::watch(self.deadline, &stopped));
        self.out_of_time = stopped.get() && self.deadline.passed();
        let outcome = match ran {
            Some(Ok(outcome)) => outcome,
            Some(Err(e)) => {
                let why = match e {
                    idyll_eval::EvalError::OutOfFuel => format!("it took more than {FUEL} steps"),
                    e => e.to_string(),
                };
                self.diagnostics.push(Diagnostic::error(format!("@derive({}) did not finish: {why}", name.node)).label(at, format!("{function} stopped here")));
                return None;
            }
            None => return None,
        };
        match read_result(&outcome.value) {
            Err(Answer::Failed(None, why)) => {
                self.diagnostics.push(Diagnostic::error(format!("derive {}: {why}", name.node)).label(at, why));
                None
            }
            Err(Answer::Failed(Some(ctor), why)) => {
                let span = data.node.ctors.iter().find(|(c, _)| c.node == ctor).map_or(at, |(c, _)| c.span);
                let span = if ctor == data.node.name.node { data.node.name.span } else { span };
                self.diagnostics.push(Diagnostic::error(format!("derive {}: {why}", name.node)).label(span, why).label(at, "the derive that said so"));
                None
            }
            Err(Answer::Unreadable) => {
                self.diagnostics.push(Diagnostic::error(format!("@derive({}) answered something that is not a derive's answer", name.node)).label(at, "here"));
                None
            }
            Ok((warnings, written, next)) => {
                self.fresh = next;
                for w in warnings {
                    self.diagnostics.push(Diagnostic::warning(format!("derive {}: {w}", name.node)).label(at, w));
                }
                let file = format!("<derived {} for {}>", short(&name.node), data.node.name.node);
                let lexing = self.diagnostics.len();
                let lexed = pipeline::lex(self.sources, &file, &written, self.diagnostics);
                let before = self.diagnostics.len();
                // a module has one type of this name, with one `i`th derive
                let within = format!("{}:{i}", data.node.name.node);
                let program = pipeline::parse_derived(&within, &lexed, self.fixities, &self.package.cfg, self.diagnostics);
                self.foreign.extend(lexing..self.diagnostics.len());
                if self.diagnostics.len() > before || program.is_none() {
                    self.diagnostics.push(
                        Diagnostic::error(format!("what @derive({}) wrote is not Idyll", name.node)).label(at, format!("{function} wrote {file}")),
                    );
                }
                program
            }
        }
    }
}

/// `Lexer` of `Scythe.Lexer`.
fn short(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

/// A package that has nothing and gives one name, `run`, which is the
/// function `unique` of some other.
fn running(unique: usize) -> CompiledPackage {
    CompiledPackage {
        name: RUN.into(),
        uniques: 0..0,
        names: idyllic_hir::PackageNames { modules: vec![Vec::new()], exports: vec![(Vec::new(), "run".into(), unique, Visibility::Public)], ..Default::default() },
        ..Default::default()
    }
}

/// Take the instances a derive wrote to end, as those the compiler writes
/// for `@derive` itself are.
fn vouch(written: &mut Program) {
    written.judged.clear();
    written.modules.iter_mut().for_each(|(_, m)| vouch(m));
}

/// Add what a derive wrote to the module.
fn add(program: &mut Program, mut written: Program, at: Span, diagnostics: &mut Vec<Diagnostic>) {
    vouch(&mut written);
    let Program { datas, effects, decls, uses, visibility, terminating, judged: _, tests, exports, extracts, hints, match_patterns, derive_macros, linear: _, body, modules } = written;
    if body.is_some() {
        diagnostics.push(Diagnostic::error("a derive wrote an expression; it may only write declarations").label(at, "this derive"));
    }
    program.datas.extend(datas);
    program.effects.extend(effects);
    program.decls.extend(decls);
    program.uses.extend(uses);
    program.visibility.extend(visibility);
    program.terminating.extend(terminating);
    program.tests.extend(tests);
    program.exports.extend(exports);
    program.extracts.extend(extracts);
    program.hints.extend(hints);
    program.match_patterns.extend(match_patterns);
    program.derive_macros.extend(derive_macros);
    program.modules.extend(modules);
}

// ---------------------------------------------------------------------------
// The declaration, as an expression that builds its `Std.Elab.Data`
// ---------------------------------------------------------------------------

type Reflected = Result<String, (Span, String)>;

fn elab(ctor: &str) -> String {
    format!("Std.Elab.{ctor}")
}

fn list(items: Vec<String>) -> String {
    let mut s = String::from("(");
    for item in items {
        s.push('(');
        s.push_str(&item);
        s.push_str(") :: ");
    }
    s.push_str("Nil)");
    s
}

fn maybe(x: Option<String>) -> String {
    match x {
        Some(x) => format!("(Just ({x}))"),
        None => "Nothing".into(),
    }
}

/// A string literal as Idyll reads it.
pub(crate) fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            // (not the start of a hole)
            '$' => out.push_str("\\$"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 32 || c as u32 == 127 => out.push_str(&format!("\\x{:02X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn reflect_data(d: &Data, sources: &SourceMap) -> Reflected {
    let attrs = reflect_attrs(&d.attrs)?;
    let vis = elab(match d.visibility {
        Visibility::Private => "Visibility.Private",
        Visibility::Super => "Visibility.Super",
        Visibility::Package => "Visibility.Package",
        Visibility::Public => "Visibility.Public",
    });
    let params = d
        .params
        .iter()
        .map(|(p, k)| Ok(format!("{} {} {}", elab("Param.Param"), quote(&p.node), maybe(k.as_ref().map(|k| reflect_term(k, sources)).transpose()?))))
        .collect::<Result<Vec<_>, _>>()?;
    let mut ctors = Vec::new();
    for (i, (name, shape)) in d.ctors.iter().enumerate() {
        let attrs = reflect_attrs(d.ctor_attrs.get(i).map_or(&[][..], |a| &a[..]))?;
        ctors.push(match shape {
            Ctor::Fields(fields) => {
                let fields = fields.iter().map(|f| reflect_term(f, sources)).collect::<Result<Vec<_>, _>>()?;
                format!("{} {attrs} {} {}", elab("Ctor.Ctor"), quote(&name.node), list(fields))
            }
            Ctor::Sig(ty) => format!("{} {attrs} {} ({})", elab("Ctor.Sig"), quote(&name.node), reflect_term(ty, sources)?),
        });
    }
    Ok(format!("{} {attrs} {vis} {} {} {}", elab("Data.Data"), quote(&d.name.node), list(params), list(ctors)))
}

fn reflect_attrs(attrs: &[LAttr]) -> Reflected {
    let attrs = attrs
        .iter()
        .map(|a| {
            let args = a.node.args.iter().map(|l| reflect_lit(l).ok_or_else(|| (a.span, format!("@{} has an argument a derive cannot be given: a derive's attributes take strings, characters, whole numbers and True or False", a.node.name.node)))).collect::<Result<Vec<_>, _>>()?;
            Ok(format!("{} {} {}", elab("Attr.Attr"), quote(&a.node.name.node), list(args)))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(list(attrs))
}

fn reflect_lit(l: &Lit) -> Option<String> {
    Some(match l {
        Lit::Unit => elab("Lit.Unit"),
        Lit::Int(n) if *n < 0 => format!("{} (0 - {})", elab("Lit.Int"), n.unsigned_abs()),
        Lit::Int(n) => format!("{} {n}", elab("Lit.Int")),
        Lit::Bool(b) => format!("{} {}", elab("Lit.Bool"), if *b { "True" } else { "False" }),
        Lit::Str(s) => format!("{} {}", elab("Lit.Str"), quote(s)),
        Lit::Char(c) => format!("{} {}", elab("Lit.Char"), idyllic_ast::show_char(*c)),
        Lit::Float(_) | Lit::Float32(_) | Lit::Word(..) => return None,
    })
}

/// A term, reflected; what `Std.Elab.Term` has no constructor for is given
/// as its source text, `Raw`.
fn reflect_term(t: &LTerm, sources: &SourceMap) -> Reflected {
    let go = |t: &LTerm| reflect_term(t, sources);
    let raw = || {
        let text = sources
            .locate(t.span.start)
            .map(|(file, at)| {
                let f = sources.file(file);
                f.text.get(at..at + t.span.len()).unwrap_or("_").to_string()
            })
            .unwrap_or_else(|| "_".into());
        format!("{} {}", elab("Term.Raw"), quote(&text))
    };
    Ok(match &t.node {
        Term::Type => elab("Term.Universe"),
        Term::Var(x) => format!("{} ({} {})", elab("Term.Var"), elab("Name.Local"), quote(&x.node)),
        Term::Lit(l) => match reflect_lit(l) {
            Some(l) => format!("{} ({l})", elab("Term.Lit")),
            None => raw(),
        },
        Term::Pi(binder, icit, grade, dom, cod) => {
            let icit = elab(match icit {
                Icit::Explicit => "Icit.Explicit",
                Icit::Implicit => "Icit.Implicit",
                Icit::Auto => "Icit.Auto",
            });
            let binder = maybe(binder.as_ref().map(|b| quote(&b.node)));
            let grade = maybe(grade.as_ref().map(|g| go(&g.subject)).transpose()?);
            format!("{} {binder} {icit} {grade} ({}) ({})", elab("Term.Pi"), go(dom)?, go(cod)?)
        }
        Term::Lam(p, body) if !p.node.unbox && p.node.grade.is_none() => {
            let ty = maybe(p.node.ty.as_ref().map(go).transpose()?);
            format!("{} {} {ty} ({})", elab("Term.Lam"), quote(&p.node.name.node), go(body)?)
        }
        Term::App(f, a) => format!("{} ({}) ({})", elab("Term.App"), go(f)?, go(a)?),
        Term::ImplicitApp(f, a) => format!("{} ({}) ({})", elab("Term.ImplicitApp"), go(f)?, go(a)?),
        Term::Ann(e, ty) => format!("{} ({}) ({})", elab("Term.Ann"), go(e)?, go(ty)?),
        Term::Hole => elab("Term.Hole"),
        Term::BoxIntro(e) => format!("{} ({})", elab("Term.Boxed"), go(e)?),
        Term::Inf => elab("Term.Inf"),
        Term::Range(a, b) => format!("{} ({}) ({})", elab("Term.Range"), go(a)?, go(b)?),
        Term::Eff(a, e) => format!("{} ({}) ({})", elab("Term.Eff"), go(a)?, go(e)?),
        Term::Row(labels, tail) => {
            let labels = labels.iter().map(go).collect::<Result<Vec<_>, _>>()?;
            format!("{} {} {}", elab("Term.Row"), list(labels), maybe(tail.as_ref().map(|t| go(t)).transpose()?))
        }
        Term::ArrayLit(items) => format!("{} {}", elab("Term.Array"), list(items.iter().map(go).collect::<Result<Vec<_>, _>>()?)),
        _ => raw(),
    })
}

// ---------------------------------------------------------------------------
// What the derive answered
// ---------------------------------------------------------------------------

enum Answer {
    Failed(Option<String>, String),
    Unreadable,
}

/// `runDerive`'s answer: `Ok (warnings, source, next)`, or `Err (Failure at
/// why)`.
fn read_result(v: &idyll_eval::Value) -> Result<(Vec<String>, String, i64), Answer> {
    use idyll_eval::Value;
    let Value::Con { name, fields, .. } = v else { return Err(Answer::Unreadable) };
    match (ctor_name(name), &fields[..]) {
        ("Ok", [triple]) => {
            // (a triple is a pair of a value and a pair)
            let Value::Con { fields, .. } = &**triple else { return Err(Answer::Unreadable) };
            let [warnings, rest] = &fields[..] else { return Err(Answer::Unreadable) };
            let Value::Con { fields, .. } = &**rest else { return Err(Answer::Unreadable) };
            let [source, next] = &fields[..] else { return Err(Answer::Unreadable) };
            let warnings = read_list(warnings)?.iter().map(|w| read_str(w)).collect::<Result<Vec<_>, _>>()?;
            let Value::Int(next) = &**next else { return Err(Answer::Unreadable) };
            Ok((warnings, read_str(source)?, *next))
        }
        ("Err", [failure]) => {
            let Value::Con { fields, .. } = &**failure else { return Err(Answer::Unreadable) };
            let [at, why] = &fields[..] else { return Err(Answer::Unreadable) };
            let at = match &**at {
                Value::Con { fields, .. } if fields.len() == 1 => Some(read_str(&fields[0])?),
                _ => None,
            };
            Err(Answer::Failed(at, read_str(why)?))
        }
        _ => Err(Answer::Unreadable),
    }
}

fn ctor_name(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

fn read_str(v: &idyll_eval::Value) -> Result<String, Answer> {
    match v {
        idyll_eval::Value::Str(s) => Ok(s.to_string()),
        _ => Err(Answer::Unreadable),
    }
}

fn read_list(v: &idyll_eval::Value) -> Result<Vec<std::rc::Rc<idyll_eval::Value>>, Answer> {
    let mut out = Vec::new();
    let mut at = v;
    loop {
        match at {
            idyll_eval::Value::Con { fields, .. } if fields.is_empty() => return Ok(out),
            idyll_eval::Value::Con { fields, .. } if fields.len() == 2 => {
                out.push(fields[0].clone());
                at = &fields[1];
            }
            _ => return Err(Answer::Unreadable),
        }
    }
}
