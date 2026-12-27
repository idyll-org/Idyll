//! `idyll names FILE`: every name a file binds, every name it uses, and the
//! type of each, for an editor: Mira's Script panel shows a definition's
//! uses, and types the wires between its boxes by what they carry.
//!
//! The file is read as a module of its package (the package whose
//! `Idyll.toml` is above it), against the package's other modules and its
//! dependencies, compiled, as a build has them, never fetched; a file in no
//! package is read alone, with Std. The package is renamed whole, in one
//! batch, and checked, but nothing is lowered or run. What the renamer
//! resolved is said of the file even where it, or the checker, found
//! errors: those go in `errors`, and a type the checker could not work out
//! is `null`.
//!
//! The renamer says where each name it bound or resolved was written
//! (`idyllic_rename::Occurrence`). Some of those are names the parser made
//! for what it desugared -- a record's projections, a trait's methods and
//! defaults, an instance -- written where what they were made from is; only
//! those whose text there is the name they bind or mean are kept. Where
//! several things are bound at one place, as a trait's method and the
//! projection of its record are, they are one definition, the one an
//! editor would call it: the method.

use crate::pipeline::Dependencies;
use idyllic::pipeline::{self as compiler, Analysis, CompiledPackage, Deps, ModuleFile, PackageSource};
use idyllic_ast::Icit;
use idyllic_hir::{self as hir, NodeId};
use idyllic_lexer::token::Token;
use idyllic_typecheck::core::Core;
use idyllic_typecheck::TypeCheckResult;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// What `idyll names --json` writes: its `format`.
pub const FORMAT: &str = "idyll-names/1";

/// A file, and the package it is read as a module of.
pub struct Read {
    /// the file, as it was named
    pub file: String,
    /// the package's name: `Main` for a file read alone
    pub package: String,
    pub version: Option<String>,
    /// the package's modules, the root first; the file alone, if it is in
    /// no package
    pub modules: Vec<Module>,
    /// which of them the file is
    pub this: usize,
    /// what the package depends on, compiled; none for a file read alone
    deps: Option<Dependencies>,
    /// why the file is read alone when it is in a package
    pub problems: Vec<String>,
    /// the standard library, which every package has
    std: Rc<CompiledPackage>,
    /// what its `@cfg`s are tested against: a debug build's, with the
    /// package's default features
    cfg: idyllic_parser::Cfg,
}

/// One module of the package read.
pub struct Module {
    /// where it is in the package: empty for the root
    pub path: Vec<String>,
    /// its file, as a path from the root of the file system
    pub disk: PathBuf,
    pub text: String,
}

impl Module {
    /// Its text as Idyll: a literate module's code cells, blanked around
    /// (see [`idyllic::literate`]), at the same offsets as in its file.
    pub fn code(&self) -> std::borrow::Cow<'_, str> {
        idyllic::literate::code(&self.disk.to_string_lossy(), &self.text)
    }
}

/// Read `file`, and find the package it is a module of, with its
/// dependencies compiled. Fails only when the file cannot be read.
pub fn read(file: &Path) -> Result<Read, String> {
    read_as(file, None)
}

/// Read `file` as [`read`] does, but as `text` says it is, where that is
/// given: an editor's buffer, not yet saved.
pub fn read_as(file: &Path, text: Option<String>) -> Result<Read, String> {
    // (a file an editor has and has not saved yet is read as it says)
    let given = text.is_some();
    let text = match text {
        Some(text) => text,
        None => std::fs::read_to_string(file).map_err(|e| format!("cannot read {}: {e}", file.display()))?,
    };
    let disk = match file.canonicalize() {
        Ok(d) => d,
        Err(_) if given => file.to_path_buf(),
        Err(e) => return Err(format!("cannot read {}: {e}", file.display())),
    };
    let shown = file.display().to_string();
    let alone = |problems: Vec<String>| Read {
        file: shown.clone(),
        package: "Main".into(),
        version: None,
        modules: vec![Module { path: Vec::new(), disk: disk.clone(), text: text.clone() }],
        this: 0,
        deps: None,
        problems,
        std: idyllic::stdlib::compiled(),
        cfg: idyllic_parser::Cfg::default(),
    };
    if let Some(mut modules) = crate::std_copy::modules(&disk) {
        let this = modules.iter().position(|m| m.disk == disk).unwrap_or(0);
        modules[this].text = text.clone();
        return Ok(Read { package: idyllic::stdlib::NAME.into(), modules, this, ..alone(Vec::new()) });
    }
    let misnamed = || idyllic::naming::refused(file).into_iter().collect();
    let Some(root) = crate::package::enclosing_root(&disk) else { return Ok(alone(misnamed())) };
    let deps = match crate::pipeline::dependencies(&root, crate::Profile::Debug) {
        Ok(deps) => deps,
        Err(d) => {
            let problem = format!("{}: {}; the file is read on its own, with Std", d.filename, d.msg);
            return Ok(alone(vec![problem]));
        }
    };
    let mut modules: Vec<Module> = deps
        .package
        .modules
        .iter()
        .map(|m| {
            let path = Path::new(&m.file);
            Module { path: m.path.clone(), disk: path.canonicalize().unwrap_or_else(|_| path.to_path_buf()), text: m.text.clone() }
        })
        .collect();
    // the root first, as the compiler takes them
    modules.sort_by_key(|m| !m.path.is_empty());
    let Some(this) = modules.iter().position(|m| m.disk == disk) else {
        // (a file under the package that is none of its modules: a script
        // beside it, say)
        return Ok(alone(misnamed()));
    };
    // the file as it is now, which is what the spans are in
    modules[this].text = text;
    Ok(Read {
        file: shown,
        cfg: deps.package.cfg.clone(),
        package: deps.package.name.clone(),
        version: deps.package.version.clone(),
        modules,
        this,
        deps: Some(deps),
        problems: Vec::new(),
        std: idyllic::stdlib::compiled(),
    })
}

impl Read {
    /// The package renamed whole, and with `check`, checked: its modules'
    /// texts as read, or `texts` in their place.
    pub fn analyse(&self, texts: Option<&[String]>, check: bool) -> Analysis {
        self.analysed(texts, check, false)
    }

    /// The package checked as a program is, so that it can be lowered: see
    /// [`compiler::analyse_program`].
    pub fn analyse_program(&self, texts: Option<&[String]>) -> Analysis {
        self.analysed(texts, true, true)
    }

    fn analysed(&self, texts: Option<&[String]>, check: bool, program: bool) -> Analysis {
        self.with_source(texts, |source, deps| if program { compiler::analyse_program(source, deps) } else { compiler::analyse_package(source, deps, check) })
    }

    /// Module `module` checked with the rest of its part, the parts it
    /// imports taken from `memory` where they have not changed (see
    /// [`idyllic::editing::focus`]): what an editor asks about the module
    /// is answered from it.
    /// With `texts`, the modules' texts are those rather than as read.
    pub fn focus(&self, memory: &mut idyllic::editing::Memory, module: usize, texts: Option<&[String]>) -> idyllic::editing::Focused {
        self.with_source(texts, |source, deps| idyllic::editing::focus(source, deps, memory, module))
    }

    /// What is wrong with the package, a part at a time (see
    /// [`idyllic::editing::diagnose`]).
    pub fn diagnose(
        &self,
        memory: &mut idyllic::editing::Memory,
        stop: &mut dyn FnMut() -> bool,
    ) -> Option<Option<idyllic::editing::Diagnosed>> {
        self.with_source(None, |source, deps| idyllic::editing::diagnose(source, deps, memory, stop))
    }

    /// `f` given the package to compile, its modules' texts as read or
    /// `texts` in their place, and what it depends on.
    fn with_source<R>(&self, texts: Option<&[String]>, f: impl FnOnce(&PackageSource, Deps<'_>) -> R) -> R {
        let source = PackageSource {
            name: self.package.clone(),
            version: self.version.clone(),
            linear: false,
            modules: self
                .modules
                .iter()
                .enumerate()
                .map(|(i, m)| ModuleFile {
                    path: m.path.clone(),
                    file: m.disk.display().to_string(),
                    text: texts.map_or_else(|| m.text.clone(), |t| t[i].clone()),
                })
                .collect(),
            cfg: self.cfg.clone(),
            root: None,
        };
        match &self.deps {
            None => f(&source, Deps::default()),
            Some(d) => {
                let all: Vec<&CompiledPackage> = d.all.iter().collect();
                let direct: Vec<(&str, &CompiledPackage)> = d.direct.iter().map(|(n, i)| (n.as_str(), &d.all[*i])).collect();
                f(&source, Deps { all: &all, direct: &direct, first_unique: d.first_unique, ..Deps::default() })
            }
        }
    }

    /// What `analysis` was checked against, by the names they are called:
    /// the packages the package depends on (see [`Read::compiled`]), and
    /// the parts of its own it imports, for a part read alone (by the
    /// package's name).
    pub fn compiled_in<'a>(&'a self, analysis: &'a Analysis) -> Vec<(&'a str, &'a CompiledPackage)> {
        let mut all = self.compiled();
        all.extend(analysis.imported.iter().map(|p| (self.package.as_str(), &**p)));
        all
    }

    /// The packages it depends on, compiled, Std among them, each by the
    /// name it calls it.
    pub fn compiled(&self) -> Vec<(&str, &CompiledPackage)> {
        let mut all: Vec<(&str, &CompiledPackage)> = match &self.deps {
            None => Vec::new(),
            Some(d) => d
                .all
                .iter()
                .enumerate()
                .map(|(i, p)| (d.direct.iter().find(|(_, j)| *j == i).map_or(p.name.as_str(), |(n, _)| n.as_str()), p))
                .collect(),
        };
        // (Std itself is read with none: it is not one of its own
        // dependencies, as the compiler has it, and its uniques would be
        // taken for those of the parts of it a module imports)
        if self.package != idyllic::stdlib::NAME && !all.iter().any(|(_, p)| p.name == idyllic::stdlib::NAME) {
            all.insert(0, (idyllic::stdlib::NAME, &*self.std));
        }
        all
    }
}

/// What [`Index`] and [`names_in`] need of where a file was read: a
/// [`Read`]'s, or the REPL's for an entry being typed.
pub struct Context<'a> {
    /// the packages the file was read against, each by the name it is
    /// called by (see [`Read::compiled`])
    pub compiled: Vec<(&'a str, &'a CompiledPackage)>,
    /// the package's name
    pub package: &'a str,
    /// its modules, the root first: each one's path in the package and its
    /// file, as a name says where it is
    pub modules: Vec<(&'a [String], String)>,
    /// which of them is the file, as it was named, and what was wrong with
    /// reading it
    pub this: usize,
    pub file: &'a str,
    pub problems: &'a [String],
}

impl Context<'_> {
    /// What `analysis` was checked against: [`Context::compiled`], and the
    /// parts of the package's own it imports, for a part read alone (by the
    /// package's name; see [`Read::compiled_in`]).
    pub fn compiled_in<'b>(&'b self, analysis: &'b Analysis) -> Vec<(&'b str, &'b CompiledPackage)> {
        let mut all = self.compiled.clone();
        all.extend(analysis.imported.iter().map(|p| (self.package, &**p)));
        all
    }
}

impl Read {
    pub fn context(&self) -> Context<'_> {
        Context {
            compiled: self.compiled(),
            package: &self.package,
            modules: self.modules.iter().map(|m| (m.path.as_slice(), m.disk.display().to_string())).collect(),
            this: self.this,
            file: &self.file,
            problems: &self.problems,
        }
    }
}

/// What a name is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Parameter,
    Pattern,
    Let,
    Value,
    Instance,
    Operation,
    Constructor,
    Field,
    Method,
    Effect,
    Type,
    Trait,
    /// a derive, `@derive_macro(Lexer)`, which is in a namespace of its own
    Derive,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Parameter => "parameter",
            Kind::Pattern => "pattern",
            Kind::Let => "let",
            Kind::Value => "value",
            Kind::Instance => "instance",
            Kind::Operation => "operation",
            Kind::Constructor => "constructor",
            Kind::Field => "field",
            Kind::Method => "method",
            Kind::Effect => "effect",
            Kind::Type => "type",
            Kind::Trait => "trait",
            Kind::Derive => "derive",
        }
    }

    /// Whether it is bound inside a definition, rather than at the top.
    pub fn local(self) -> bool {
        matches!(self, Kind::Parameter | Kind::Pattern | Kind::Let)
    }
}

/// Where the checker keeps a binder's type: the node it is bound at, or the
/// domain of the function type of a lambda that binds it; or, for a binder of
/// a signature or a parameter of a declared type, the domain of that many
/// arrows into the type of what is declared, `a` in `id : {a : Type} -> a -> a`.
#[derive(Clone, Copy, Debug)]
enum TypeAt {
    Node(NodeId),
    Domain(NodeId),
    Nth(NodeId, usize),
    Nowhere,
}

/// What the HIR says of a name it binds.
#[derive(Clone, Debug)]
pub struct Info {
    pub kind: Kind,
    /// as it is bound: `area`, `Shape`, the parser's `Point.x`
    pub text: String,
    at: TypeAt,
    /// the type, effect or trait a member is of
    pub parent: Option<usize>,
}

/// A name written in one of the package's modules, as the renamer found
/// it: just the name, its path and any parentheses left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Occ {
    /// which module
    pub module: usize,
    /// where in its file
    pub span: (usize, usize),
    pub unique: usize,
    pub binds: bool,
}

/// Every name of a package, bound and used, in every module: what both
/// commands work from.
pub struct Index {
    /// in order of module, then of where they are
    pub occs: Vec<Occ>,
    /// every name the package binds, by unique
    pub info: HashMap<usize, Info>,
    /// where each name is bound in the package: its first binding
    /// occurrence
    pub binder: HashMap<usize, (usize, (usize, usize))>,
    /// the uniques the package named its own things with: see [`Index::own`]
    own: std::ops::Range<usize>,
    /// the names other packages give, by unique: the module, as a `use`
    /// writes it, the name, and what it is
    pub external: HashMap<usize, (String, String, Kind)>,
    /// what is bound at each place: see [`Index::defined_at`]
    first: HashMap<(usize, (usize, usize)), usize>,
}

impl Index {
    pub fn new(read: &Read, analysis: &Analysis) -> Index {
        Index::in_context(&read.context(), analysis)
    }

    /// Whether the package names this itself, a derive by its function.
    pub fn own(&self, unique: usize) -> bool {
        self.own.contains(&hir::numbered(unique))
    }

    pub fn in_context(context: &Context<'_>, analysis: &Analysis) -> Index {
        let module = &analysis.module;
        let own = module.uniques.0..module.uniques.1;
        let compiled = context.compiled_in(analysis);
        let info = infos(module, &compiled);
        let external = externals(&compiled);
        let expected = |u: usize| info.get(&u).map(|i| i.text.as_str()).or_else(|| external.get(&u).map(|e| e.1.as_str()));
        let files = analysis.sources.files();
        let mut occs = Vec::new();
        for o in &analysis.occurrences {
            let Some((file, start)) = analysis.sources.locate(o.span.start) else { continue };
            if file >= context.modules.len() {
                continue;
            }
            let text = &files[file].text;
            let end = o.span.end.saturating_sub(files[file].base);
            if end > text.len() || start > end {
                continue;
            }
            // an instance with no name of its own is known by its head
            let unnamed = info.get(&o.unique).is_some_and(|i| i.kind == Kind::Instance && i.text.starts_with('#'));
            let span = if unnamed {
                (start, end)
            } else {
                let Some((a, b)) = name_part(&text[start..end]) else { continue };
                let span = (start + a, start + b);
                if expected(o.unique).is_some_and(|x| short(x) != &text[span.0..span.1]) {
                    continue;
                }
                span
            };
            occs.push(Occ { module: file, span, unique: o.unique, binds: o.binds });
        }
        occs.sort();
        occs.dedup();
        // a use where something is bound is the parser's, made for what it
        // desugared
        let bound: HashSet<(usize, (usize, usize))> = occs.iter().filter(|o| o.binds).map(|o| (o.module, o.span)).collect();
        occs.retain(|o| o.binds || !bound.contains(&(o.module, o.span)));
        let mut binder = HashMap::new();
        let mut first: HashMap<(usize, (usize, usize)), usize> = HashMap::new();
        let rank = |u: usize| (info.get(&u).map(|i| i.kind), std::cmp::Reverse(u));
        for o in occs.iter().filter(|o| o.binds) {
            binder.entry(o.unique).or_insert((o.module, o.span));
            let best = first.entry((o.module, o.span)).or_insert(o.unique);
            if rank(o.unique) > rank(*best) {
                *best = o.unique;
            }
        }
        Index { occs, info, binder, own, external, first }
    }

    /// The occurrences in module `m`.
    pub fn in_module(&self, m: usize) -> impl Iterator<Item = &Occ> {
        self.occs.iter().filter(move |o| o.module == m)
    }

    /// What is bound at a place, the one an editor would call it first: the
    /// method, rather than the projection of its trait's record.
    pub fn defined_at(&self, module: usize, span: (usize, usize)) -> Option<usize> {
        self.first.get(&(module, span)).copied()
    }
}

/// Where the name is in what was written for it: `double` of `M.double`,
/// `+` of `(+)`, `div` of `` `div` ``; or nothing, if it is no name.
pub fn name_part(written: &str) -> Option<(usize, usize)> {
    let lexed = idyllic_lexer::tokenize(written);
    let tokens: Vec<_> = lexed.tokens.iter().filter(|t| t.node != Token::Newline).collect();
    match &tokens[..] {
        [t] => match &t.node {
            Token::LowerIdent(_) | Token::UpperIdent(_) | Token::OpIdent(_) | Token::ConOpIdent(_) => {
                (t.span.start == 0 && t.span.end == written.len()).then_some((0, written.len()))
            }
            Token::QualUpper(_) | Token::QualLower(_) => written.rfind('.').map(|i| (i + 1, written.len())),
            Token::BacktickIdent(_) => {
                let inner = &written[1..written.len() - 1];
                Some((inner.rfind('.').map_or(1, |i| i + 2), written.len() - 1))
            }
            _ => None,
        },
        [l, op, r] if l.node == Token::LParen && r.node == Token::RParen => match &op.node {
            Token::OpIdent(_) | Token::ConOpIdent(_) => Some((op.span.start, op.span.end)),
            _ => None,
        },
        _ => None,
    }
}

/// A name without the path the parser gave it: `x` of a record's
/// projection `Point.x`, `describe` of a trait's default `Describe.#describe`.
pub fn short(text: &str) -> &str {
    let last = match text.chars().next() {
        Some(c) if c.is_uppercase() => text.rfind('.').map_or(text, |i| &text[i + 1..]),
        _ => text,
    };
    if last.len() > 1 { last.trim_start_matches('#') } else { last }
}

/// What the HIR binds, with what
/// each is and where its type is kept.
fn infos(module: &hir::Module, compiled: &[(&str, &CompiledPackage)]) -> HashMap<usize, Info> {
    let mut info = HashMap::new();
    let traits: HashSet<usize> = module
        .datas
        .iter()
        .filter(|d| d.is_trait)
        .filter_map(|d| d.name.unique)
        .chain(compiled.iter().flat_map(|(_, p)| p.traits.iter().copied()))
        .collect();
    let put = |info: &mut HashMap<usize, Info>, x: &hir::Ident, kind: Kind, at: TypeAt, parent: Option<usize>| {
        if let Some(u) = x.unique {
            info.entry(u).or_insert(Info { kind, text: x.text.clone(), at, parent });
        }
    };
    // each record's projections, by the projection
    let mut fields: HashMap<usize, usize> = HashMap::new();
    for (ty, members) in &module.names.fields {
        for (_, p) in members {
            fields.insert(*p, *ty);
        }
    }
    let names: HashMap<&str, usize> = module.datas.iter().filter_map(|d| Some((d.name.text.as_str(), d.name.unique?))).collect();
    for d in &module.datas {
        let kind = if d.is_trait { Kind::Trait } else { Kind::Type };
        put(&mut info, &d.name, kind, TypeAt::Node(d.id), None);
        for c in &d.ctors {
            put(&mut info, &c.name, Kind::Constructor, TypeAt::Node(c.id), d.name.unique);
        }
    }
    for e in &module.effects {
        put(&mut info, &e.name, Kind::Effect, TypeAt::Node(e.id), None);
        for op in &e.ops {
            put(&mut info, &op.name, Kind::Operation, TypeAt::Node(op.id), e.name.unique);
        }
    }
    for n in &module.natives {
        put(&mut info, &n.name, Kind::Value, TypeAt::Node(n.id), None);
    }
    for b in module.groups.iter().flat_map(hir::BindGroup::binds) {
        let Some(u) = b.name.unique else { continue };
        let (kind, parent) = if let Some(&(record, ..)) = module.methods.get(&u) {
            (Kind::Method, Some(record))
        } else if let Some((ty, _)) = b.name.text.split_once(".#") {
            (Kind::Method, names.get(ty).copied())
        } else if let Some(&record) = fields.get(&u) {
            (Kind::Field, Some(record))
        } else if b.name.text.starts_with("#instance@") || b.ty.as_ref().and_then(head).is_some_and(|h| traits.contains(&h)) {
            (Kind::Instance, None)
        } else {
            (Kind::Value, None)
        };
        put(&mut info, &b.name, kind, TypeAt::Node(b.id), parent);
    }
    // a derive, whose type is that of the function it runs
    for (d, x, f) in module.names.derives.iter().filter(|(.., f)| (module.uniques.0..module.uniques.1).contains(f)) {
        let at = info.get(f).map_or(TypeAt::Nowhere, |i| i.at);
        info.insert(*d, Info { kind: Kind::Derive, text: x.clone(), at, parent: None });
    }
    // what is bound inside them
    let mut walker = Walker { info: &mut info };
    for d in &module.datas {
        for (i, (x, k)) in d.params.iter().enumerate() {
            walker.bind(x, Kind::Parameter, TypeAt::Nth(d.id, i));
            if let Some(k) = k {
                walker.term(k);
            }
        }
        if let Some(k) = &d.kind {
            walker.term(k);
        }
        for c in &d.ctors {
            match &c.shape {
                hir::CtorShape::Fields(ts) => ts.iter().for_each(|t| walker.term(t)),
                // (a constructor takes its type's parameters first)
                hir::CtorShape::Sig(t) => walker.signature(t, c.id, d.params.len()),
            }
        }
    }
    for e in &module.effects {
        for (i, (x, k)) in e.params.iter().enumerate() {
            walker.bind(x, Kind::Parameter, TypeAt::Nth(e.id, i));
            if let Some(k) = k {
                walker.term(k);
            }
        }
        for op in &e.ops {
            walker.signature(&op.ty, op.id, e.params.len());
        }
    }
    for n in &module.natives {
        walker.signature(&n.ty, n.id, 0);
    }
    for b in module.groups.iter().flat_map(hir::BindGroup::binds) {
        if let Some(t) = &b.ty {
            walker.signature(t, b.id, 0);
        }
        walker.term(&b.rhs);
    }
    if let Some(body) = &module.body {
        walker.term(body);
    }
    info
}

/// What a type's result is made of: the unique at its head, past its
/// binders, `Describe` of `{auto d : Describe a} -> Describe (List a)`.
fn head(t: &hir::Term) -> Option<usize> {
    match &t.kind {
        hir::TermKind::Pi(_, _, _, _, cod) => head(cod),
        hir::TermKind::App(f, _) | hir::TermKind::ImplicitApp(f, _) => head(f),
        hir::TermKind::Var(x) => x.unique,
        _ => None,
    }
}

/// Every name bound inside a term.
struct Walker<'a> {
    info: &'a mut HashMap<usize, Info>,
}

impl Walker<'_> {
    fn bind(&mut self, x: &hir::Ident, kind: Kind, at: TypeAt) {
        if let Some(u) = x.unique {
            self.info.entry(u).or_insert(Info { kind, text: x.text.clone(), at, parent: None });
        }
    }

    /// The signature `t` of what is declared at `id`, whose type starts with
    /// `before` arrows that `t` does not write.
    fn signature(&mut self, t: &hir::Term, id: NodeId, before: usize) {
        let (mut rest, mut n) = (t, before);
        while let hir::TermKind::Pi(x, _, _, _, cod) = &rest.kind {
            if let Some(x) = x {
                self.bind(x, Kind::Parameter, TypeAt::Nth(id, n));
            }
            (rest, n) = (cod, n + 1);
        }
        self.term(t);
    }

    /// The parameters of a function written as equations, `withDefault d
    /// Nothing = d` or an instance's method: a variable an equation takes
    /// whole is a parameter as much as `f x = ..`'s is, and not a pattern's
    /// (what a constructor's pattern takes apart, `(Just x)`, stays one).
    fn equations(&mut self, clauses: &[hir::Clause]) {
        for p in clauses.iter().flat_map(|c| &c.pats) {
            if let hir::PatKind::Var(x) | hir::PatKind::As(x, _) = &p.kind {
                self.bind(x, Kind::Parameter, TypeAt::Node(p.id));
            }
        }
    }

    fn grade(&mut self, g: &Option<hir::GradeAnn>) {
        if let Some(g) = g {
            self.term(&g.subject);
            if let Some(t) = &g.in_type {
                self.term(t);
            }
        }
    }

    fn term(&mut self, t: &hir::Term) {
        use hir::TermKind as T;
        match &t.kind {
            T::Type | T::Var(_) | T::Lit(_) | T::Search | T::Hole | T::Goal(_) | T::Inf | T::Omitted | T::SeqNil => {}
            T::Pi(x, _, g, dom, cod) => {
                if let Some(x) = x {
                    self.bind(x, Kind::Parameter, TypeAt::Nowhere);
                }
                self.grade(g);
                self.term(dom);
                self.term(cod);
            }
            T::Lam(x, g, ann, body) => {
                self.bind(x, Kind::Parameter, TypeAt::Domain(t.id));
                self.grade(g);
                if let Some(a) = ann {
                    self.term(a);
                }
                self.term(body);
            }
            T::App(a, b)
            | T::ImplicitApp(a, b)
            | T::AutoApp(a, b)
            | T::Ann(a, b)
            | T::Range(a, b)
            | T::Eff(a, b)
            | T::SeqCons(a, b) => {
                self.term(a);
                self.term(b);
            }
            T::BoxIntro(e) => self.term(e),
            T::LetBox(x, e, body) => {
                self.bind(x, Kind::Let, TypeAt::Nowhere);
                self.term(e);
                self.term(body);
            }
            T::Let(groups, body) => {
                for b in groups.iter().flat_map(hir::BindGroup::binds) {
                    self.bind(&b.name, Kind::Let, TypeAt::Node(b.id));
                    if let Some(ty) = &b.ty {
                        self.signature(ty, b.id, 0);
                    }
                    self.term(&b.rhs);
                }
                self.term(body);
            }
            T::Case(e, clauses) => {
                self.term(e);
                clauses.iter().for_each(|c| self.clause(c));
            }
            T::Match(clauses) => {
                self.equations(clauses);
                clauses.iter().for_each(|c| self.clause(c));
            }
            T::Row(labels, tail) => {
                labels.iter().for_each(|l| self.term(l));
                if let Some(t) = tail {
                    self.term(t);
                }
            }
            T::Handle(body, clauses) => {
                self.term(body);
                for c in clauses {
                    for p in &c.params {
                        self.bind(&p.name, Kind::Parameter, TypeAt::Nowhere);
                        self.grade(&p.grade);
                        if let Some(a) = &p.ty {
                            self.term(a);
                        }
                    }
                    self.term(&c.body);
                }
            }
            T::ArrayLit(items) => items.iter().for_each(|e| self.term(e)),
            // (what is updated is in each record's update)
            T::Update(_, updates) => updates.iter().for_each(|(_, u)| self.term(u)),
        }
    }

    fn clause(&mut self, c: &hir::Clause) {
        c.pats.iter().for_each(|p| self.pattern(p));
        match &c.rhs {
            hir::Rhs::Plain(e) => self.term(e),
            hir::Rhs::Guarded(gs) => {
                for (g, e) in gs {
                    self.term(g);
                    self.term(e);
                }
            }
            hir::Rhs::Impossible => {}
            hir::Rhs::With(e, clauses) => {
                self.term(e);
                clauses.iter().for_each(|c| self.clause(c));
            }
        }
    }

    fn pattern(&mut self, p: &hir::Pattern) {
        use hir::PatKind as P;
        match &p.kind {
            P::Var(x) => self.bind(x, Kind::Pattern, TypeAt::Node(p.id)),
            P::As(x, q) => {
                self.bind(x, Kind::Pattern, TypeAt::Node(p.id));
                self.pattern(q);
            }
            P::Con(_, ps) | P::SeqCons(ps) => ps.iter().for_each(|q| self.pattern(q)),
            P::Implicit(_, q) => self.pattern(q),
            P::Dot(t) => self.term(t),
            P::Wild | P::Lit(_) | P::SeqNil | P::Proj(_) => {}
        }
    }
}

/// The names other packages give that anyone who depends on them may use:
/// those declared `@pub`, by unique. ([`Index::external`] holds every name
/// a package's modules bind, its private ones too.)
pub fn public_externals(read: &Read) -> HashSet<usize> {
    read.compiled()
        .iter()
        .flat_map(|(_, p)| &p.names.exports)
        .filter(|(.., v)| *v == idyllic_ast::Visibility::Public)
        .map(|(_, _, u, _)| *u)
        .collect()
}

/// What each module of the packages depended on gives anyone, its own and
/// what it gives on with `@pub use`: the module, as a `use` writes it, and
/// the unique of each thing.
pub fn given_by(read: &Read) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    for (alias, p) in read.compiled() {
        for (path, _, u, _) in p.names.exports.iter().filter(|(.., v)| *v == idyllic_ast::Visibility::Public) {
            out.push((if path.is_empty() { alias.to_string() } else { format!("{alias}.{}", path.join(".")) }, *u));
        }
    }
    out
}

/// What Std's prelude gives, from the parts of Std that `memory` keeps: each
/// name, what it is, and its type. A module of Std is read with what it uses
/// of the prelude alone (see [`idyllic::editing`]), and may yet use the rest.
pub fn prelude_kept(memory: &idyllic::editing::Memory) -> Vec<(String, Kind, Option<String>)> {
    use idyllic_rename::{PRELUDE, STD};
    let kept = memory.compiled();
    let compiled: Vec<(&str, &CompiledPackage)> = kept.iter().map(|p| (STD, &**p)).collect();
    let external = externals(&compiled);
    let given = kept.iter().flat_map(|p| &p.names.exports);
    let mut out: Vec<(String, Kind, Option<String>)> = given
        .filter(|(path, _, _, v)| *path == [PRELUDE] && *v == idyllic_ast::Visibility::Public)
        .filter_map(|(_, name, u, _)| Some((name.clone(), external.get(u)?.2, imported_type(&compiled, *u).map(|t| t.to_string()))))
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// What the packages depended on give, by unique: the module each name is
/// in, as a `use` writes it, its name, and what it is.
fn externals(compiled: &[(&str, &CompiledPackage)]) -> HashMap<usize, (String, String, Kind)> {
    let mut out = HashMap::new();
    for (alias, p) in compiled {
        let module = |path: &[String]| if path.is_empty() { alias.to_string() } else { format!("{alias}.{}", path.join(".")) };
        let types: HashSet<usize> = p.names.types.iter().map(|(u, ..)| *u).collect();
        let traits: HashSet<usize> = p.traits.iter().copied().collect();
        let effects: HashSet<usize> = p.names.effect_ops.iter().map(|(u, _)| *u).collect();
        let methods: HashSet<usize> = p.names.methods.iter().map(|(u, _)| *u).collect();
        let derives: HashMap<usize, &str> = p.names.derives.iter().map(|(d, x, _)| (*d, x.as_str())).collect();
        let constructors: HashSet<usize> = p.names.types.iter().flat_map(|(_, _, ms)| ms).map(|(_, u)| *u).collect();
        let operations: HashSet<usize> = p.names.effect_ops.iter().flat_map(|(_, ms)| ms).map(|(_, u)| *u).collect();
        let homes = p.names.homes();
        for (_, name, u, _) in &p.names.exports {
            let name = derives.get(u).copied().unwrap_or(name);
            let kind = if derives.contains_key(u) {
                Kind::Derive
            } else if traits.contains(u) {
                Kind::Trait
            } else if types.contains(u) {
                Kind::Type
            } else if effects.contains(u) {
                Kind::Effect
            } else if methods.contains(u) {
                Kind::Method
            } else if constructors.contains(u) {
                Kind::Constructor
            } else if operations.contains(u) {
                Kind::Operation
            } else {
                Kind::Value
            };
            // (where it is declared, whichever module gives it on)
            out.entry(*u).or_insert_with(|| (module(homes[u]), name.to_string(), kind));
        }
        let members = [(&p.names.types.iter().map(|(u, _, m)| (*u, m.clone())).collect::<Vec<_>>(), Kind::Constructor), (&p.names.effect_ops, Kind::Operation), (&p.names.fields, Kind::Field)];
        for (owners, kind) in members {
            for (owner, ms) in owners {
                let at = homes.get(owner).map_or_else(|| alias.to_string(), |path| module(path));
                for (name, u) in ms {
                    out.entry(*u).or_insert((at.clone(), name.clone(), kind));
                }
            }
        }
    }
    out
}

/// The type of what `info` is of, as the checker kept it; none where it
/// could not work it out.
fn kept(checked: &TypeCheckResult, info: &Info) -> Option<Rc<Core>> {
    let node = |id: NodeId| checked.node_types.get(id.0)?.clone();
    let ty = match info.at {
        TypeAt::Node(id) => node(id)?,
        // (a lambda is explicit: the binders the checker put before it, a
        // constraint's `Integer n =>` or `{n : Type}`, are not its domain)
        TypeAt::Domain(id) => {
            let mut ty = node(id)?;
            loop {
                ty = match &*ty {
                    Core::Pi { icit: Icit::Explicit, dom, .. } => break dom.clone(),
                    Core::Pi { cod, .. } => cod.clone(),
                    _ => return None,
                };
            }
        }
        TypeAt::Nth(id, n) => {
            let mut ty = node(id)?;
            for _ in 0..n {
                ty = match &*ty {
                    Core::Pi { cod, .. } => cod.clone(),
                    _ => return None,
                };
            }
            match &*ty {
                // (by its name too, as what is declared may have a type
                // with more arrows than its signature writes)
                Core::Pi { name, dom, .. } if *name == info.text => dom.clone(),
                _ => return None,
            }
        }
        TypeAt::Nowhere => return None,
    };
    let ty = ty.zonked(&checked.meta_solutions);
    (!ty.mentions_error()).then_some(ty)
}

/// The type of a name another package gives, from what it compiled, or of
/// one of the compiler's own.
fn imported_type(compiled: &[(&str, &CompiledPackage)], u: usize) -> Option<Rc<Core>> {
    // (a derive's is that of the function it runs)
    let u = compiled.iter().flat_map(|(_, p)| &p.names.derives).find(|(d, ..)| *d == u).map_or(u, |(_, _, f)| *f);
    compiled.iter().flat_map(|(_, p)| &p.constants).find(|c| c.unique == u).map(|c| c.ty.clone()).or_else(|| builtin(u).map(|b| b.2))
}

/// What a type alias that only renames a type renames, and how many
/// parameters it passes on: `Array a = MArray a` renames `MArray`, by one.
/// (The checker unfolds an alias, so a type it worked out names what the
/// alias renames, which may be a name no program writes.)
fn renaming(rhs: &Core) -> Option<(usize, usize)> {
    let (mut body, mut n) = (rhs, 0);
    loop {
        body = match body {
            // (what it notes for the back ends is no part of it)
            Core::Runtime(_, b) => b,
            Core::Lam(_, b) => {
                n += 1;
                b
            }
            _ => break,
        };
    }
    let mut args = 0;
    while let Core::App(f, a) = body {
        // (each parameter in order, the last innermost)
        if !matches!(&**a, Core::Var(i, _) if *i == args) {
            return None;
        }
        (body, args) = (f, args + 1);
    }
    match body {
        Core::Opaque(u, _) if args == n => Some((*u, n)),
        _ => None,
    }
}

/// The same, of an alias in the HIR, by the unique of what it renames.
fn renaming_hir(rhs: &hir::Term) -> Option<(usize, usize)> {
    let (mut body, mut params) = (rhs, Vec::new());
    while let hir::TermKind::Lam(x, _, None, b) = &body.kind {
        params.push(x.unique?);
        body = b;
    }
    let mut args = Vec::new();
    while let hir::TermKind::App(f, a) = &body.kind {
        let hir::TermKind::Var(x) = &a.kind else { return None };
        args.push(x.unique?);
        body = f;
    }
    args.reverse();
    match &body.kind {
        hir::TermKind::Var(h) if args == params => Some((h.unique?, params.len())),
        _ => None,
    }
}

/// For each type an alias that only renames it can be written as in file
/// `this`, by the type's unique: how the file writes that alias (`StArray`,
/// `M.Array`), or else the alias under the name the file uses for the
/// alias's module; and the alias. A type the checker worked out is shown
/// with these.
fn renamed_in(analysis: &Analysis, index: &Index, compiled: &[(&str, &CompiledPackage)], this: usize) -> HashMap<usize, (String, usize)> {
    let module = &analysis.module;
    let text = &analysis.sources.file(this).text;
    // every alias that renames, by what it renames
    let mut renames: HashMap<usize, usize> = HashMap::new();
    for c in compiled.iter().flat_map(|(_, p)| &p.constants) {
        if let Some((target, _)) = c.value.as_ref().and_then(|v| renaming(v)) {
            renames.insert(c.unique, target);
        }
    }
    for b in module.groups.iter().flat_map(hir::BindGroup::binds) {
        if let (Some(u), Some((target, _))) = (b.name.unique, renaming_hir(&b.rhs)) {
            renames.insert(u, target);
        }
    }
    // what each one comes to, past the aliases it renames
    let last = |mut u: usize| {
        for _ in 0..renames.len() {
            match renames.get(&u) {
                Some(&t) => u = t,
                None => break,
            }
        }
        u
    };
    // how the file writes a name: with what qualifies it, `M.` of `M.Array`
    let written = |o: &Occ| -> String {
        let before = &text[..o.span.0];
        let path = &before[before.trim_end_matches(|c: char| c.is_alphanumeric() || c == '_' || c == '.' || c == '\'').len()..];
        let path = if path.ends_with('.') { path.trim_start_matches(|c: char| !c.is_ascii_uppercase()) } else { "" };
        format!("{path}{}", &text[o.span.0..o.span.1])
    };
    let mut out: HashMap<usize, (String, usize)> = HashMap::new();
    let prefer = |alias: usize, shown: String, out: &mut HashMap<usize, (String, usize)>| {
        // (one written bare over one qualified, then the first)
        let better = |(old, _): &(String, usize)| !shown.contains('.') && old.contains('.');
        match out.get(&last(alias)) {
            Some(old) if !better(old) => {}
            _ => {
                out.insert(last(alias), (shown, alias));
            }
        }
    };
    let uses: Vec<&Occ> = index.in_module(this).filter(|o| !o.binds).collect();
    for o in uses.iter().filter(|o| renames.contains_key(&o.unique)) {
        prefer(o.unique, written(o), &mut out);
    }
    // an alias the file does not write, under how it writes its module
    let module_of = |u: usize| index.external.get(&u).map(|(m, ..)| m.clone());
    let mut qualifiers: HashMap<String, String> = HashMap::new();
    for o in &uses {
        let w = written(o);
        if let (Some((q, _)), Some(m)) = (w.rsplit_once('.'), module_of(o.unique)) {
            qualifiers.entry(m).or_insert_with(|| q.to_string());
        }
    }
    let mut unwritten: Vec<usize> = renames.keys().copied().filter(|a| !out.contains_key(&last(*a))).collect();
    unwritten.sort();
    for alias in unwritten {
        let shown = match index.external.get(&alias) {
            Some((m, name, _)) => qualifiers.get(m).map(|q| format!("{q}.{name}")),
            // the file's own
            None => index.binder.get(&alias).filter(|(m, _)| *m == this).and_then(|_| index.info.get(&alias)).map(|i| short(&i.text).to_string()),
        };
        if let Some(shown) = shown {
            prefer(alias, shown, &mut out);
        }
    }
    out
}

/// A type as the file would write it: each type an alias renames under
/// that alias (see [`renamed_in`]).
fn as_written(ty: &Rc<Core>, renamed: &HashMap<usize, (String, usize)>) -> Rc<Core> {
    if renamed.is_empty() {
        return ty.clone();
    }
    ty.transform(0, &|c, _| match &**c {
        Core::Opaque(u, _) => renamed.get(u).map(|(x, _)| Rc::new(Core::Opaque(*u, x.clone()))),
        _ => None,
    })
}

/// One name the file binds.
pub struct Definition {
    pub name: String,
    pub kind: Kind,
    pub span: (usize, usize),
    /// Mira's id for a top-level one
    pub declaration: Option<String>,
    pub ty: Option<String>,
}

/// One use of a name in the file: of a definition of its own, by index, or
/// of a name from another module.
pub enum Target {
    Here(usize),
    External { module: String, name: String, kind: Kind, ty: Option<String> },
}

pub struct Reference {
    pub span: (usize, usize),
    pub target: Target,
}

/// What `idyll names` says of a file.
pub struct Names {
    pub file: String,
    pub errors: Vec<((usize, usize), String)>,
    pub definitions: Vec<Definition>,
    pub references: Vec<Reference>,
    /// how the file writes the types an alias renames (see [`renamed_in`])
    pub renamed: HashMap<usize, (String, usize)>,
}

/// Every name `read`'s file binds and uses.
pub fn names(read: &Read) -> Names {
    let analysis = read.analyse(None, true);
    let index = Index::new(read, &analysis);
    names_in(read, &analysis, &index, read.this)
}

/// The type of the name `u`, as the compiler's diagnostics print one: see
/// [`core_type_of`].
pub fn type_of(read: &Read, analysis: &Analysis, index: &Index, u: usize) -> Option<String> {
    core_type_of(read, analysis, index, u).map(|t| t.to_string())
}

/// The type of the name `u`, as the checker worked it out (for a name the
/// package binds) or as the package that gives it compiled it.
pub fn core_type_of(read: &Read, analysis: &Analysis, index: &Index, u: usize) -> Option<Rc<Core>> {
    match index.info.get(&u) {
        Some(i) => kept(analysis.checked.as_ref()?, i),
        None => imported_type(&read.compiled_in(analysis), u),
    }
}

/// Every name module `this` of `read`'s package binds and uses, from the
/// package as `analysis` read it.
pub fn names_in(read: &Read, analysis: &Analysis, index: &Index, this: usize) -> Names {
    names_in_context(&read.context(), analysis, index, this)
}

/// [`names_in`], from what `context` says of where the file was read.
pub fn names_in_context(read: &Context<'_>, analysis: &Analysis, index: &Index, this: usize) -> Names {
    let compiled = &read.compiled_in(analysis);
    let module = &analysis.module;
    let text = &analysis.sources.file(this).text;
    let base = analysis.sources.file(this).base;
    let checked = analysis.checked.as_ref();
    let as_file_writes = renamed_in(analysis, index, compiled, this);
    let renamed = &as_file_writes;
    let type_of = |u: usize| -> Option<String> {
        let ty = match index.info.get(&u) {
            // (a signature's binder is left without one: it has its type
            // written beside it, or, `data Tree a`, wants no hint of it)
            Some(Info { at: TypeAt::Nth(..), .. }) => None,
            Some(i) => checked.and_then(|c| kept(c, i)),
            None => imported_type(&compiled, u),
        };
        ty.map(|t| as_written(&t, renamed).to_string())
    };

    // the file's errors
    let mut errors: Vec<((usize, usize), String)> =
        if this == read.this { read.problems.iter().map(|p| ((0, 0), p.clone())).collect() } else { Vec::new() };
    for d in analysis.diagnostics.iter().filter(|d| d.is_error()) {
        let here = |s: &idyllic_span::Span| s.start >= base && s.end <= base + text.len();
        match d.labels.iter().find(|l| here(&l.span)) {
            Some(l) => {
                // (what the label says, where it says more than where)
                let message = match l.message.as_str() {
                    "" | "used here" => d.message.clone(),
                    label => format!("{}: {label}", d.message),
                };
                errors.push(((l.span.start - base, l.span.end - base), message));
            }
            None if d.labels.is_empty() => errors.push(((0, 0), d.message.clone())),
            None => {}
        }
    }

    // its definitions: one for each place something is bound
    let mut definitions = Vec::new();
    let mut at: HashMap<(usize, usize), usize> = HashMap::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mine = |q: &str| -> String {
        // a name of a module written inside this file is under that module
        let own = read.modules[this].0.join(".");
        let q = if own.is_empty() { q } else { q.strip_prefix(&own).map_or(q, |r| r.trim_start_matches('.')) };
        q.to_string()
    };
    for o in index.in_module(this).filter(|o| o.binds) {
        if at.contains_key(&o.span) {
            continue;
        }
        let Some(u) = index.defined_at(this, o.span) else { continue };
        let Some(info) = index.info.get(&u) else { continue };
        let name = text[o.span.0..o.span.1].split_whitespace().collect::<Vec<_>>().join(" ");
        let declaration = (!info.kind.local()).then(|| {
            let qualifier = |u: usize| module.qualifiers.get(&u).map(|q| mine(q)).filter(|q| !q.is_empty());
            let under = |u: usize, x: &str| match qualifier(u) {
                Some(q) => format!("{q}.{x}"),
                None => x.to_string(),
            };
            let shown = |x: &str| if is_operator(x) { format!("({x})") } else { x.to_string() };
            let parent = info.parent.and_then(|p| index.info.get(&p).map(|i| (p, i)));
            let id = match (info.kind, parent) {
                (Kind::Constructor | Kind::Field, Some((p, pi))) if pi.kind == Kind::Trait => format!("trait:{}/{}", under(p, short(&pi.text)), shown(&name)),
                (Kind::Constructor | Kind::Field, Some((p, pi))) => format!("type:{}/{}", under(p, short(&pi.text)), shown(&name)),
                (Kind::Method, Some((p, pi))) => format!("trait:{}/{}", under(p, short(&pi.text)), shown(&name)),
                (Kind::Operation, Some((p, pi))) => format!("effect:{}/{}", under(p, short(&pi.text)), shown(&name)),
                (Kind::Type, _) => format!("type:{}", under(u, &name)),
                (Kind::Trait, _) => format!("trait:{}", under(u, &name)),
                (Kind::Effect, _) => format!("effect:{}", under(u, &name)),
                (Kind::Derive, _) => format!("derive:{}", under(u, &name)),
                (Kind::Instance, _) => format!("instance:{}", under(u, &name)),
                _ => format!("value:{}", under(u, &shown(&name))),
            };
            let n = seen.entry(id.clone()).or_insert(0);
            *n += 1;
            if *n > 1 { format!("{id}#{n}") } else { id }
        });
        at.insert(o.span, definitions.len());
        definitions.push(Definition { name, kind: info.kind, span: o.span, declaration, ty: type_of(u) });
    }

    // its references
    let mut references = Vec::new();
    for o in index.in_module(this).filter(|o| !o.binds) {
        let target = match index.binder.get(&o.unique) {
            Some(&(m, span)) if m == this => match at.get(&span) {
                Some(&d) => Target::Here(d),
                None => continue,
            },
            Some(&(m, _)) => {
                let Some(info) = index.info.get(&o.unique) else { continue };
                let path = read.modules[m].0;
                let home = if path.is_empty() { read.package.to_string() } else { path.join(".") };
                let home = match module.qualifiers.get(&o.unique) {
                    Some(q) if !q.is_empty() => q.clone(),
                    _ => home,
                };
                Target::External { module: home, name: short(&info.text).to_string(), kind: info.kind, ty: type_of(o.unique) }
            }
            None => {
                let (module_name, name, kind) = match (index.external.get(&o.unique), index.info.get(&o.unique)) {
                    (Some((m, x, k)), _) => (m.clone(), x.clone(), *k),
                    // (bound nowhere it is written: the parser's)
                    (None, Some(_)) => continue,
                    (None, None) => match builtin(o.unique) {
                        Some((x, k, _)) => ("Prelude".to_string(), x, k),
                        None => continue,
                    },
                };
                Target::External { module: module_name, name, kind, ty: type_of(o.unique) }
            }
        };
        references.push(Reference { span: o.span, target });
    }
    // (one for each thing a place means: a record's name is its type and
    // its constructor, which are one definition)
    let mut kept: Vec<Reference> = Vec::new();
    for r in references {
        if !kept.iter().rev().take_while(|k| k.span == r.span).any(|k| same(&k.target, &r.target)) {
            kept.push(r);
        }
    }
    let references = kept;
    let file = if this == read.this { read.file.to_string() } else { read.modules[this].1.clone() };
    Names { file, errors, definitions, references, renamed: as_file_writes }
}

/// Whether two references say the same.
fn same(a: &Target, b: &Target) -> bool {
    match (a, b) {
        (Target::Here(x), Target::Here(y)) => x == y,
        (Target::External { module: m, name: x, kind: j, .. }, Target::External { module: n, name: y, kind: k, .. }) => {
            // (a type and the derive of its name are two)
            m == n && x == y && (*j == Kind::Derive) == (*k == Kind::Derive)
        }
        _ => false,
    }
}

/// One of the compiler's own types, effects or primitives, by its unique:
/// its name, what it is and its type.
pub fn builtin(u: usize) -> Option<(String, Kind, Rc<Core>)> {
    use idyllic_builtins::{Builtin, Prim};
    use idyllic_typecheck::{builtin_type, prim_type};
    if let Some(b) = Builtin::ALL.into_iter().find(|b| b.unique() == u) {
        let kind = if b == Builtin::Div { Kind::Effect } else { Kind::Type };
        return Some((b.name().to_string(), kind, builtin_type(b)));
    }
    Prim::ALL.into_iter().find(|p| p.unique() == u).map(|p| (p.name().to_string(), Kind::Value, prim_type(p)))
}

/// Whether a name is an operator: written between its arguments, and in
/// parentheses on its own.
pub fn is_operator(x: &str) -> bool {
    x.chars().next().is_some_and(|c| !(c.is_alphanumeric() || c == '_' || c == '#'))
}

/// `s` as a JSON string, quoted.
pub fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn json_span((s, e): (usize, usize)) -> String {
    format!("[{s}, {e}]")
}

fn json_opt(s: &Option<String>) -> String {
    s.as_deref().map_or_else(|| "null".to_string(), json_string)
}

impl Names {
    /// A type the checker worked out, as the file would write it: under
    /// the alias the file writes for what the checker unfolded it to.
    pub fn shown(&self, ty: &Rc<Core>) -> String {
        as_written(ty, &self.renamed).to_string()
    }

    /// As JSON: see docs/EDITOR.md.
    pub fn json(&self) -> String {
        let mut out = String::new();
        let _ = write!(out, "{{\"format\": {}, \"file\": {},\n \"errors\": [", json_string(FORMAT), json_string(&self.file));
        for (i, (span, message)) in self.errors.iter().enumerate() {
            let sep = if i == 0 { "" } else { "," };
            let _ = write!(out, "{sep}\n  {{\"span\": {}, \"message\": {}}}", json_span(*span), json_string(message));
        }
        out.push_str("],\n \"definitions\": [");
        for (i, d) in self.definitions.iter().enumerate() {
            let sep = if i == 0 { "" } else { "," };
            let _ = write!(
                out,
                "{sep}\n  {{\"id\": {i}, \"name\": {}, \"kind\": {}, \"span\": {}, \"declaration\": {}, \"type\": {}, \"local\": {}}}",
                json_string(&d.name),
                json_string(d.kind.as_str()),
                json_span(d.span),
                json_opt(&d.declaration),
                json_opt(&d.ty),
                d.kind.local()
            );
        }
        out.push_str("],\n \"references\": [");
        for (i, r) in self.references.iter().enumerate() {
            let sep = if i == 0 { "" } else { "," };
            match &r.target {
                Target::Here(d) => {
                    let _ = write!(out, "{sep}\n  {{\"span\": {}, \"definition\": {d}}}", json_span(r.span));
                }
                Target::External { module, name, kind, ty } => {
                    let _ = write!(
                        out,
                        "{sep}\n  {{\"span\": {}, \"external\": {{\"module\": {}, \"name\": {}, \"kind\": {}, \"type\": {}}}}}",
                        json_span(r.span),
                        json_string(module),
                        json_string(name),
                        json_string(kind.as_str()),
                        json_opt(ty)
                    );
                }
            }
        }
        out.push_str("]}\n");
        out
    }

    /// As a person reads it: a line each, by where it is in the file.
    pub fn text(&self, source: &str) -> String {
        let lines = idyllic_span::LineIndex::new(source);
        let place = |at: usize| {
            let (l, c) = lines.line_col(at);
            format!("{l}:{c}")
        };
        let mut out = format!("== {}\n", self.file);
        for (span, message) in &self.errors {
            let _ = writeln!(out, "error at {}: {message}", place(span.0));
        }
        for d in &self.definitions {
            let ty = d.ty.as_deref().map(|t| format!(" : {t}")).unwrap_or_default();
            let decl = d.declaration.as_deref().map(|x| format!("  [{x}]")).unwrap_or_default();
            let uses = self.references.iter().filter(|r| matches!(r.target, Target::Here(x) if std::ptr::eq(&self.definitions[x], d))).count();
            let uses = if uses == 1 { "1 use".to_string() } else { format!("{uses} uses") };
            let _ = writeln!(out, "{} {} {}{ty}{decl}, {uses}", place(d.span.0), d.kind.as_str(), d.name);
        }
        for r in &self.references {
            if let Target::External { module, name, kind, ty } = &r.target {
                let ty = ty.as_deref().map(|t| format!(" : {t}")).unwrap_or_default();
                let _ = writeln!(out, "{} uses {kind} {module}.{name}{ty}", place(r.span.0), kind = kind.as_str());
            }
        }
        out
    }
}
