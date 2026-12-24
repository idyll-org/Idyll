//! Derives written in Idyll: `@derive(Lexer)` on a data type runs
//! `deriveLexer`, an ordinary Idyll function from a package this one depends
//! on, while the package is compiled (docs/ELAB.md).
//!
//! It happens between parsing and renaming. For each data type with such a
//! derive:
//!
//! 1. the declaration is written as an Idyll expression that builds its
//!    `Std.Elab.Data` value ([`reflect_data`]);
//! 2. a program of one expression, `Std.Elab.runDerive deriveLexer (..) n`,
//!    with the module's `use`s of other packages in front of it, is checked
//!    against the package's dependencies and linked with them;
//! 3. it is run on the reference interpreter (`idyll-eval`), which answers
//!    the declarations the derive wrote, rendered as source by
//!    `Std.Elab.render`, or how the derive gave up;
//! 4. that source is read as a file of its own, `<derived Lexer for Token>`,
//!    and its declarations are added to the module, beside the data type.
//!
//! Renaming and type checking then see one module, and hold what a derive
//! wrote to every rule that what is written by hand is held to.

use crate::pipeline::{self, Deps, Options, PackageSource, Stage};
use idyllic_ast::{Ctor, Data, Decl, Ident, Icit, LAttr, LData, LDecl, LTerm, Lit, Program, Rhs, Term, Use, Visibility};
use idyllic_diagnostics::Diagnostic;
use idyllic_parser::Fixities;
use idyllic_span::{SourceMap, Span};

/// The steps a derive may take before it is taken to have run away (it runs
/// in every build and in the editor, as a macro does). Scythe's lexer
/// derive, which builds a minimised automaton, takes about 3 · 10^8.
const FUEL: u64 = 2_000_000_000;

/// Run every derive in `programs` (the package's modules, as parsed), adding
/// what each writes to its module. What goes wrong is reported in
/// `diagnostics`, and what the derives wrote is in `sources`.
pub(crate) fn expand(
    package: &PackageSource,
    deps: Deps<'_>,
    opts: &Options,
    programs: &mut [Program],
    fixities: &Fixities,
    sources: &mut SourceMap,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !programs.iter().any(has_derives) {
        return;
    }
    let mut run = Runner { package, deps, opts, fixities, sources, diagnostics, fresh: 0 };
    for program in programs.iter_mut() {
        run.module(program, &[]);
    }
}

fn has_derives(p: &Program) -> bool {
    p.datas.iter().any(|d| !d.node.derives.is_empty()) || p.modules.iter().any(|(_, m)| has_derives(m))
}

struct Runner<'a, 'd> {
    package: &'a PackageSource,
    deps: Deps<'d>,
    opts: &'a Options,
    fixities: &'a Fixities,
    sources: &'a mut SourceMap,
    diagnostics: &'a mut Vec<Diagnostic>,
    /// where the next derive's `fresh` names are numbered from, so that no
    /// two derives in the package make the same one
    fresh: i64,
}

impl Runner<'_, '_> {
    /// The derives of a module and of the modules written inside it, with
    /// `outer` the `use`s of the modules around it.
    fn module(&mut self, program: &mut Program, outer: &[Use]) {
        let mut uses: Vec<Use> = outer.to_vec();
        uses.extend(program.uses.iter().map(|u| u.node.clone()));
        let datas: Vec<LData> = program.datas.iter().filter(|d| !d.node.derives.is_empty()).cloned().collect();
        for data in &datas {
            for derive in &data.node.derives {
                if let Some(written) = self.derive(data, derive, &uses) {
                    add(program, written, derive.span, self.diagnostics);
                }
            }
        }
        for (_, inner) in program.modules.iter_mut() {
            self.module(inner, &uses);
        }
    }

    /// Run `@derive(name)` on `data`: the declarations it wrote, read, or
    /// nothing if it gave up (and that is reported).
    fn derive(&mut self, data: &LData, name: &Ident, uses: &[Use]) -> Option<Program> {
        let function = format!("derive{}", name.node);
        let at = name.span;
        let reflected = match reflect_data(&data.node, self.sources) {
            Ok(r) => r,
            Err((span, why)) => {
                self.diagnostics.push(Diagnostic::error(format!("@derive({}) cannot be given this declaration: {why}", name.node)).label(span, why));
                return None;
            }
        };
        // the program that runs it: the module's `use`s of other packages,
        // so that the derive is found as the module would find it
        let mut text = String::new();
        for u in self.from_dependencies(uses) {
            text.push_str(&render_use(u));
            text.push('\n');
        }
        text.push_str(&format!("\nStd.Elab.runDerive {function} ({reflected}) {}\n", self.fresh));
        let source = PackageSource::single(&format!("{}'derive", self.package.name), "<derive>", &text);
        let checked = pipeline::build(&source, self.deps, self.opts, false, Stage::Link);
        if let Some(problem) = checked.diagnostics.iter().find(|d| d.is_error()) {
            let not_found = problem.message.contains("not in scope") && checked.diagnostics.iter().any(|d| mentions(d, &function));
            let report = if not_found {
                Diagnostic::error(format!("no derive {function} in scope for @derive({})", name.node))
                    .label(at, format!("this runs {function}, which is not in scope here"))
                    .help(format!("a derive is a function {function} : Std.Elab.Data -> List Std.Elab.Decl ! Std.Elab.Elab, brought in with a `use` from a package this one depends on (docs/ELAB.md)"))
            } else {
                Diagnostic::error(format!("@derive({}) could not run {function}: {}", name.node, problem.message))
                    .label(at, format!("{function} should be a Std.Elab.Data -> List Std.Elab.Decl ! Std.Elab.Elab"))
                    .help(problem.labels.first().map(|l| l.message.clone()).unwrap_or_default())
            };
            self.diagnostics.push(report);
            return None;
        }
        let checked = checked.checked?;
        let mut world = idyllic_world::World::captured();
        let outcome = match idyll_eval::evaluate_watched(&checked, FUEL, &mut world, &mut crate::macros::watch()) {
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
                let file = format!("<derived {} for {}>", name.node, data.node.name.node);
                let lexed = pipeline::lex(self.sources, &file, &written, self.diagnostics);
                let before = self.diagnostics.len();
                let program = pipeline::parse(&lexed, self.fixities, &self.package.cfg, self.diagnostics);
                if self.diagnostics.len() > before || program.is_none() {
                    self.diagnostics.push(
                        Diagnostic::error(format!("what @derive({}) wrote is not Idyll", name.node)).label(at, format!("{function} wrote {file}")),
                    );
                }
                program
            }
        }
    }

    /// The `use`s that bring in something of another package, which is all
    /// the program that runs a derive can see: those whose path starts at a
    /// package this one depends on, or at a name one of those gave (`use
    /// Derives as D` and then `use D (deriveNames)`).
    fn from_dependencies<'u>(&self, uses: &'u [Use]) -> Vec<&'u Use> {
        // (the standard library's derives, `deriveReflect` among them, are
        // every package's)
        let mut heads: Vec<String> = self.deps.direct.iter().map(|(n, _)| n.to_string()).collect();
        heads.push("Std".into());
        let mut kept = Vec::new();
        for u in uses {
            if u.path.first().is_some_and(|head| heads.contains(&head.node)) {
                if let Some(alias) = &u.alias {
                    heads.push(alias.node.clone());
                } else if let Some(last) = u.path.last() {
                    heads.push(last.node.clone());
                }
                kept.push(u);
            }
        }
        kept
    }
}

fn mentions(d: &Diagnostic, name: &str) -> bool {
    d.message.contains(name) || d.labels.iter().any(|l| l.message.contains(name))
}

/// Take the instances a derive wrote to end, as those the compiler writes
/// for `@derive` itself are.
fn vouch(written: &mut Program) {
    let instance = |d: &LDecl| match &d.node {
        Decl::Def(name, _, _, Rhs::Plain(body)) if matches!(body.node, Term::RecordOf(..)) => Some(name.clone()),
        _ => None,
    };
    written.terminating.extend(written.decls.iter().filter_map(instance));
    written.modules.iter_mut().for_each(|(_, m)| vouch(m));
}

/// Add what a derive wrote to the module.
fn add(program: &mut Program, mut written: Program, at: Span, diagnostics: &mut Vec<Diagnostic>) {
    vouch(&mut written);
    let Program { datas, effects, decls, uses, visibility, terminating, tests, exports, extracts, hints, match_patterns, linear: _, body, modules } = written;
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
    program.modules.extend(modules);
}

/// `use A.B (x, y)`, as written.
fn render_use(u: &Use) -> String {
    let mut s = String::from("use ");
    s.push_str(&u.path.iter().map(|p| p.node.as_str()).collect::<Vec<_>>().join("."));
    if u.glob {
        s.push_str(".*");
    }
    if let Some(alias) = &u.alias {
        s.push_str(" as ");
        s.push_str(&alias.node);
    }
    if let Some(names) = &u.names {
        let names: Vec<String> = names.iter().map(|n| binder(&n.node)).collect();
        s.push_str(&format!(" ({})", names.join(", ")));
    }
    s
}

fn binder(name: &str) -> String {
    if name.starts_with(|c: char| c.is_alphabetic() || c == '_') { name.to_string() } else { format!("({name})") }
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
